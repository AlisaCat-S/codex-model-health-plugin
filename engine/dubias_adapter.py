"""Dubias (lmfpd) 离线适配，模型调用仍由宿主管理。"""
from __future__ import annotations

import collections.abc  # noqa: F401 - 确保 PyInstaller 静态收集 lmfpd 所需标准库。
import concurrent.futures  # noqa: F401
import concurrent.futures.thread  # noqa: F401 - Python 3.12 通过 __getattr__ 懒加载 ThreadPoolExecutor。
import dataclasses  # noqa: F401
import functools  # noqa: F401
import hashlib
import importlib
import importlib.resources  # noqa: F401
import itertools  # noqa: F401
import json
import math  # noqa: F401
import queue  # noqa: F401
import re  # noqa: F401
import secrets  # noqa: F401
import struct  # noqa: F401
import sys
import threading  # noqa: F401
import typing  # noqa: F401
import uuid  # noqa: F401
import weakref  # noqa: F401
from concurrent.futures import ThreadPoolExecutor  # noqa: F401
from pathlib import Path

import numpy as np  # noqa: F401
from numpy.lib.stride_tricks import sliding_window_view  # noqa: F401

ROOT = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parents[1]))
MEOW_VENDOR = ROOT / "vendor/meow"
if str(MEOW_VENDOR) not in sys.path:
    sys.path.insert(0, str(MEOW_VENDOR))
VENDOR = ROOT / "vendor/dubias"
if str(VENDOR) not in sys.path:
    sys.path.insert(0, str(VENDOR))

# lmfpd 源码通过 Dockerfile --add-data 打入包内；启动时显式加载全部子模块提前暴露缺失依赖。
_analysis = importlib.import_module("lmfpd._analysis")
_challenge = importlib.import_module("lmfpd._challenge")
_codec = importlib.import_module("lmfpd._codec")
_context = importlib.import_module("lmfpd._context")  # noqa: F401
_features = importlib.import_module("lmfpd._features")
_ranker = importlib.import_module("lmfpd._ranker")  # noqa: F401
_rerank = importlib.import_module("lmfpd._rerank")  # noqa: F401
_sequence = importlib.import_module("lmfpd._sequence")  # noqa: F401
_types = importlib.import_module("lmfpd._types")  # noqa: F401

from gpt56_vnext.errors import AppError

SOURCE = json.loads((VENDOR / "SOURCE.json").read_text(encoding="utf-8"))
BANK_META = json.loads((VENDOR / "data/bank_meta.json").read_text(encoding="utf-8"))
DETECTOR_PATH = VENDOR / "data/shared_detector.bin"
_DETECTOR_BYTES = DETECTOR_PATH.read_bytes()
DETECTOR_HASH = hashlib.sha256(_DETECTOR_BYTES).hexdigest()
DETECTOR = _codec.decode_detector(_DETECTOR_BYTES)


def _supports(bank: dict, detector: dict) -> bool:
    models = bank.get("models") if isinstance(bank, dict) else None
    if not isinstance(models, list) or not isinstance(detector, dict):
        return False
    ids, counts = detector.get("model_ids"), detector.get("response_counts")
    if (
        detector.get("schema") != "shared-detector-v2"
        or bank.get("built_at") != detector.get("bank_built_at")
        or not isinstance(ids, list)
        or not isinstance(counts, (list, np.ndarray))
        or len(models) != len(ids)
        or len(counts) < len(ids)
    ):
        return False
    for model, model_id, count in zip(models, ids, counts):
        response_count = model.get("response_count") if isinstance(model, dict) else None
        if (
            not isinstance(model, dict)
            or model.get("id") != model_id
            or isinstance(response_count, bool)
            or response_count != count
        ):
            return False
    return True


if not _supports(BANK_META, DETECTOR):
    raise ValueError("Dubias bank_meta.json does not match shared_detector.bin")

SCORER = _analysis.Scorer(BANK_META, DETECTOR)
MAX_NUMBERS = 4096


def catalog():
    return {
        "method": "dubias",
        "label": "Dubias",
        "id": "dubias-shared-v2",
        "engine_version": SOURCE["commit"][:7],
        "version": BANK_META["built_at"][:10],
        "hash": DETECTOR_HASH,
        "models": [{"id": m["id"], "label": m["display_name"]} for m in BANK_META["models"]],
        "family_count": len({m["family"] for m in BANK_META["models"]}),
        "tiers": [{"id": "fixed", "count": 3}],
    }


def check_plan(plan):
    if plan["hash"] != DETECTOR_HASH or plan["engine_version"] != SOURCE["commit"][:7]:
        raise AppError("baseline_changed")
    if plan["tier"] != "fixed" or plan["claimed_model"] != "unified":
        raise AppError("invalid_dubias_plan")
    jobs = plan["jobs"]
    if len(jobs) != 3 or len({j["job_id"] for j in jobs}) != 3:
        raise AppError("invalid_dubias_plan")
    for job in jobs:
        if type(job["expected_count"]) is not int or not 292 <= job["expected_count"] <= 332:
            raise AppError("invalid_dubias_plan")
        if not isinstance(job["prompt"], str) or not 1 <= len(job["prompt"].encode("utf-8")) <= 4096:
            raise AppError("invalid_dubias_plan")


def prepare(data):
    if data["tier"] != "fixed" or data["claimed_model"] != "unified":
        raise AppError("invalid_dubias_plan")
    if not isinstance(data["request_model"], str) or not 1 <= len(data["request_model"].strip()) <= 256:
        raise AppError("invalid_request_model")
    meta = catalog()
    # 随机题目只生成一次，重开进程和失败续测均复用已持久化的题目。
    return {
        k: v
        for k, v in {
            **meta,
            "tier": "fixed",
            "claimed_model": "unified",
            "request_model": data["request_model"],
            "jobs": [
                {"job_id": c["id"], "prompt": c["prompt"], "expected_count": c["expected_count"]}
                for c in _challenge.generate_challenges(3)
            ],
            "retry_budget": 2,
        }.items()
        if k not in {"models", "tiers", "family_count", "label"}
    }


def evaluate(answer, job):
    numbers = _features.parse_numbers(answer)
    if len(numbers) > MAX_NUMBERS:
        return {"status": "error", "error": "too_many_numbers"}
    minimum = _analysis.minimum_numbers(job["expected_count"])
    out_of_range = _features.raw_out_of_range_count(answer)
    if len(numbers) < minimum:
        return {
            "status": "error",
            "error": "insufficient_numbers",
            "parsed_numbers": len(numbers),
            "minimum_numbers": minimum,
            "raw_out_of_range_count": out_of_range,
        }
    return {
        "status": "ok",
        "error": None,
        "numbers": numbers,
        "parsed_numbers": len(numbers),
        "minimum_numbers": minimum,
        "raw_out_of_range_count": out_of_range,
    }


def _family_probabilities(analysis):
    if not analysis or analysis.get("probability_status") != "reference_calibrated":
        return []
    totals = {}
    names = {}
    for entry in analysis.get("results") or []:
        prob = entry.get("probability")
        if prob is None:
            continue
        family = entry["family"]
        totals[family] = totals.get(family, 0.0) + prob
        names[family] = entry.get("family_name") or family
    ordered = sorted(totals.items(), key=lambda item: (-item[1], item[0]))
    return [{"family": fam, "display_name": names[fam], "probability": prob} for fam, prob in ordered]


def score(plan, results):
    check_plan(plan)
    jobs = {j["job_id"]: j for j in plan["jobs"]}
    outputs, seen = [], set()
    for result in results:
        if result["status"] != "ok":
            continue
        identity = result["job_id"]
        if identity not in jobs or identity in seen:
            raise AppError("duplicate_or_unknown_sample")
        seen.add(identity)
        numbers = result["numbers"]
        if (
            not isinstance(numbers, list)
            or len(numbers) > MAX_NUMBERS
            or any(type(n) is not int or not 1 <= n <= 355 for n in numbers)
        ):
            raise AppError("invalid_number_sample")
        outputs.append({"text": ",".join(map(str, numbers)), "expected_count": jobs[identity]["expected_count"]})
    analysis = SCORER.analyze(outputs, strict=False) if outputs else None
    valid = analysis["used_outputs"] if analysis else 0
    complete = valid == len(jobs)
    if not complete:
        verdict = "insufficient"
        if analysis and analysis.get("decision") == "not_model":
            reasons = ["not_model_reply", "samples_incomplete"]
        else:
            reasons = ["samples_incomplete" if valid else "no_valid_samples"]
    elif analysis and analysis.get("decision") == "not_model":
        verdict = "insufficient"
        reasons = ["not_model_reply"]
    elif analysis and analysis.get("decision") == "scored" and analysis.get("results"):
        if analysis.get("probability_status") == "reference_calibrated":
            verdict = "attributed"
            reasons = []
        else:
            verdict = "insufficient"
            reasons = ["uncalibrated"]
    else:
        verdict = "insufficient"
        reasons = ["unscorable"]
    return {
        "method": "dubias",
        "verdict": verdict,
        "valid_samples": valid,
        "planned_samples": len(jobs),
        "reasons": reasons,
        "family_probabilities": _family_probabilities(analysis),
        "analysis": analysis,
    }

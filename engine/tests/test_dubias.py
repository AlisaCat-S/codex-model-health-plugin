import copy
import hashlib
import json
import math
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import dubias_adapter as adapter
import worker


def sse(text):
    return "data: " + json.dumps({
        "type": "response.completed",
        "response": {
            "id": "fixture",
            "status": "completed",
            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
        },
    }) + "\n\n"


ENROLLED_GPT6_ASTRA = [
    "247,83,319,14,176,291,52,338,125,203,67,354,159,28,232,104,307,191,46,268,117,342,75,221,9,286,164,331,58,198,143,24,312,95,254,181,37,349,130,216,302,61,170,11,239,88,326,152,277,43,209,119,351,72,194,263,18,335,146,225,97,284,56,173,323,35,248,111,299,162,7,218,340,81,257,134,26,188,315,69,231,149,348,102,274,49,183,320,16,242,91,167,293,64,355,121,206,31,281,155,336,78,227,12,305,139,266,54,197,344,108,251,39,178,314,86,235,160,22,289,128,347,73,214,300,45,185,259,6,153,329,99,244,59,280,116,201,33,352,171,90,267,145,308,21,223,335,65,192,252,110,296,48,179,324,84,237,13,158,275,41,211,343,126,287,70,196,318,29,246,101,165,353,55,228,137,304,19,261,187,76,332,120,249,44,294,163,8,217,310,93,272,151,36,341,205,62,283,132,234,17,177,321,107,258,47,199,350,82,240,144,298,25,213,327,68,182,269",
    "274,19,338,107,56,221,143,309,82,195,47,326,168,12,251,94,287,133,354,61,204,117,298,36,173,242,89,315,151,8,267,64,186,345,124,29,213,98,302,159,73,231,14,280,192,52,341,110,257,165,320,41,146,224,77,293,18,179,332,103,238,69,311,155,26,201,349,87,264,128,54,282,171,9,216,137,305,93,247,184,31,329,115,263,72,198,353,148,45,229,163,296,21,252,101,337,58,189,276,132,307,84,240,16,177,323,109,66,218,291,38,154,344,203,91,269,122,6,235,181,299,49,212,141,352,80,258,24,194,316,113,281,57,227,174,335,96,11,249,160,70,304,136,219,34,288,183,104,346,246,153,27,262,88,197,321,119,50,233,295,13,167,340,75,206,127,278,43,185,312,99,244,55,330,145,22,270,178,308,116,236,81,351,162,35,290,208,62,254,139,317,102,225,17,193,283,76,342,150,48,260,125,7,214,334,90,172,300,59,228,147,273,33,188,319,106,241,68,355,134,286,20,202,158,327,79,250,112,39,297,176,53,223",
    "284,17,139,352,66,211,98,307,43,175,326,8,247,119,301,54,193,331,82,155,24,268,103,344,71,229,14,187,312,95,258,36,146,320,63,204,277,121,338,49,163,293,5,234,88,351,126,215,57,179,304,21,260,111,340,76,198,30,242,157,318,93,283,12,171,346,68,223,132,299,45,185,324,107,253,9,209,61,335,148,275,33,196,310,84,239,18,167,354,102,288,52,218,141,265,79,327,25,182,296,115,248,4,159,342,91,227,64,302,137,273,40,201,316,123,286,16,235,350,73,190,256,47,164,309,99,221,7,280,152,337,58,207,269,108,32,321,177,245,86,353,134,213,55,291,20,161,332,97,250,69,184,315,42,230,118,278,11,199,345,81,263,150,306,27,174,241,104,329,60,216,143,294,6,252,188,74,333,127,219,48,282,165,23,308,94,237,349,112,203,35,272,158,322,87,244,15,180,300,65,225,136,355,51,266,194,109,317,29,233,83,347,145,261,3,206,290,120,339,56,169,255,92,313,38,222,154,281,70,325,19,197,274,114,246,46,334,160,212,89,298,26,231,140,305,59,178",
]


class DubiasTests(unittest.TestCase):
    def setUp(self):
        self.plan = worker.handle({
            "op": "prepare",
            "method": "dubias",
            "tier": "fixed",
            "claimed_model": "unified",
            "request_model": "gpt-6-astra",
        })

    def sample(self, job, text):
        return {
            "job_id": job["job_id"],
            **worker.handle({"op": "evaluate", "plan": self.plan, "job_id": job["job_id"], "sse": sse(text)}),
        }

    def score(self, samples):
        return worker.handle({"op": "score", "plan": self.plan, "results": samples})

    def test_vendor_hashes_and_catalog_metadata(self):
        for name, digest in adapter.SOURCE["files"].items():
            self.assertEqual(hashlib.sha256((adapter.VENDOR / name).read_bytes()).hexdigest(), digest, name)
        for name, digest in adapter.SOURCE["derived_files"].items():
            self.assertEqual(hashlib.sha256((adapter.VENDOR / name).read_bytes()).hexdigest(), digest, name)
        catalogs = worker.handle({"op": "catalog"})["methods"]
        self.assertEqual([c["method"] for c in catalogs], ["meow", "modeltrace", "dubias"])
        dubias = catalogs[2]
        self.assertEqual(adapter.SOURCE["commit"], "faad7e4c3a79715b81864e075ca0a0aa17c3681a")
        self.assertEqual(dubias["engine_version"], "faad7e4")
        self.assertEqual(dubias["id"], "dubias-shared-v2")
        self.assertEqual(len(dubias["models"]), 90)
        self.assertEqual(dubias["family_count"], 17)
        self.assertEqual(dubias["tiers"], [{"id": "fixed", "count": 3}])
        self.assertIsNotNone(adapter.SCORER.ranker.shortlist)
        self.assertTrue(adapter.SCORER.ranker.shortlist.transitions)

    def test_frozen_challenges_and_payload_use_provider_defaults(self):
        restored = json.loads(json.dumps(self.plan))
        self.assertEqual(len(restored["jobs"]), 3)
        self.assertEqual(restored["retry_budget"], 2)
        self.assertEqual(len({j["expected_count"] for j in restored["jobs"]}), 3)
        for job in restored["jobs"]:
            self.assertTrue(292 <= job["expected_count"] <= 332)
            self.assertIn(str(job["expected_count"]), job["prompt"])
            query = {"op": "payload", "plan": restored, "job_id": job["job_id"]}
            payload = worker.handle(query)
            self.assertEqual(
                payload,
                {
                    "model": "gpt-6-astra",
                    "stream": True,
                    "store": False,
                    "input": [{"role": "user", "content": job["prompt"]}],
                },
            )
            self.assertEqual(worker.handle(query), payload)

    def test_real_enrolled_samples_partial_and_calibrated_scoring(self):
        samples, outputs = [], []
        for index, (job, text) in enumerate(zip(self.plan["jobs"], ENROLLED_GPT6_ASTRA)):
            samples.append(self.sample(job, text))
            outputs.append({"text": text, "expected_count": job["expected_count"]})
            report = self.score(samples)
            self.assertEqual(report["analysis"], adapter.SCORER.analyze(outputs, strict=False))
            self.assertEqual(report["valid_samples"], index + 1)
            if index < 2:
                self.assertEqual(report["verdict"], "insufficient")
                self.assertEqual(report["reasons"], ["samples_incomplete"])
                self.assertEqual(report["analysis"]["decision"], "partial")
                self.assertIsNone(report["analysis"]["probability"])
                self.assertEqual(report["family_probabilities"], [])
            else:
                self.assertEqual(report["verdict"], "attributed")
                self.assertEqual(report["reasons"], [])
                self.assertEqual(report["analysis"]["decision"], "scored")
                self.assertEqual(report["analysis"]["probability_status"], "reference_calibrated")
                self.assertEqual(report["analysis"]["prediction"], "gpt-6-astra")
                self.assertGreater(report["analysis"]["probability"], 0.9)
                self.assertEqual(len(report["family_probabilities"]), 17)
                self.assertAlmostEqual(sum(f["probability"] for f in report["family_probabilities"]), 1.0)
            self.assertTrue(samples[-1]["answer_truncated"])
            self.assertLessEqual(len(samples[-1]["answer"].encode()), 256)
        self.assertLess(len(json.dumps({"plan": self.plan, "attempts": samples, "report": report}).encode()), 262144)

    def test_monotonic_sequence_triggers_not_model_reply(self):
        samples = [
            self.sample(job, ",".join(str((i % 355) + 1) for i in range(job["expected_count"])))
            for job in self.plan["jobs"]
        ]
        report = self.score(samples)
        self.assertEqual(report["verdict"], "insufficient")
        self.assertEqual(report["reasons"], ["not_model_reply"])
        self.assertEqual(report["analysis"]["decision"], "not_model")
        self.assertEqual(report["analysis"]["results"], [])
        self.assertEqual(report["family_probabilities"], [])
        partial_report = self.score(samples[:1])
        self.assertEqual(partial_report["verdict"], "insufficient")
        self.assertEqual(partial_report["reasons"], ["not_model_reply", "samples_incomplete"])
        self.assertEqual(partial_report["analysis"]["decision"], "not_model")

    def test_length_threshold_overlong_and_preserved_order(self):
        job = self.plan["jobs"][0]
        minimum = max(80, math.ceil(job["expected_count"] * 0.55))
        short = self.sample(job, "7," * (minimum - 1))
        self.assertEqual(short["status"], "error")
        self.assertEqual(short["error"], "insufficient_numbers")
        accepted = self.sample(job, "7," * minimum)
        self.assertEqual(accepted["status"], "ok")
        self.assertEqual(accepted["numbers"], [7] * minimum)
        self.assertEqual(accepted["minimum_numbers"], minimum)
        # 超出 expected_count 50 个仍在上限内，应被保留并在评分时只使用前 expected_count 个。
        overlong = [((i * 29 + 3) % 355) + 1 for i in range(job["expected_count"] + 50)]
        over_text = ",".join(map(str, overlong))
        over_sample = self.sample(job, over_text)
        self.assertEqual(over_sample["status"], "ok")
        self.assertEqual(over_sample["numbers"], overlong)
        self.assertEqual(
            self.score([over_sample])["analysis"],
            adapter.SCORER.analyze([{"text": over_text, "expected_count": job["expected_count"]}], strict=False),
        )
        answer = "说明 2 项文字\n" + ",".join(str(i % 355 + 1) for i in range(333))
        self.assertEqual(self.sample(job, answer)["numbers"], adapter._features.parse_numbers(answer))

    def test_error_refusal_truncation_and_empty_samples(self):
        job = self.plan["jobs"][0]
        for stream in [
            'data: {"type":"response.refusal.done"}\n\n',
            'data: {"type":"response.output_text.delta","delta":"1,2"}\n\n',
            'data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}\n\n',
        ]:
            result = worker.handle({"op": "evaluate", "plan": self.plan, "job_id": job["job_id"], "sse": stream})
            self.assertEqual(result["status"], "error")
        no_answer = self.sample(job, "I will not produce a sequence")
        self.assertEqual(no_answer["status"], "error")
        empty_report = self.score([])
        self.assertEqual(self.score([no_answer]), empty_report)
        self.assertIsNone(empty_report["analysis"])
        self.assertEqual(empty_report["family_probabilities"], [])

    def test_duplicate_unknown_corrupt_and_tampered_plans_rejected(self):
        job = self.plan["jobs"][0]
        result = self.sample(job, "7," * 333)
        for samples in [[result, result], [{**result, "job_id": "missing"}], [{**result, "numbers": [True] * 333}], [{**result, "numbers": [0] * 333}]]:
            with self.assertRaises(worker.AppError):
                self.score(samples)
        for field in ["hash", "engine_version"]:
            altered = copy.deepcopy(self.plan)
            altered[field] = "changed"
            with self.assertRaises(worker.AppError):
                worker.handle({"op": "score", "plan": altered, "results": []})
        for bad_count in (291, 333):
            altered = copy.deepcopy(self.plan)
            altered["jobs"][0]["expected_count"] = bad_count
            with self.assertRaises(worker.AppError):
                adapter.check_plan(altered)
        self.assertEqual(self.sample(job, "7," * 4097)["error"], "too_many_numbers")

    def test_offline_without_zstandard_or_httpx(self):
        engine_dir = str(Path(__file__).resolve().parents[1])
        script = (
            "import sys;"
            "sys.modules['zstandard']=None;"
            "sys.modules['httpx']=None;"
            f"sys.path.insert(0,{engine_dir!r});"
            "import dubias_adapter as da;"
            "plan=da.prepare({'tier':'fixed','claimed_model':'unified','request_model':'gpt-6-astra'});"
            "assert len(plan['jobs'])==3;"
            "res=da.score(plan,[]);"
            "assert res['verdict']=='insufficient' and res['analysis'] is None"
        )
        proc = subprocess.run([sys.executable, "-X", "utf8", "-B", "-c", script], capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_adapter_statically_imports_all_vendored_lmfpd_dependencies(self):
        import ast

        def collect_modules(path: Path) -> set[str]:
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            found: set[str] = set()
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    for alias in node.names:
                        found.add(alias.name)
                elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
                    found.add(node.module)
                    if node.module == "concurrent.futures" and any(a.name == "ThreadPoolExecutor" for a in node.names):
                        found.add("concurrent.futures.thread")
            found.discard("__future__")
            return found

        adapter_path = Path(__file__).resolve().parents[1] / "dubias_adapter.py"
        adapter_imports = collect_modules(adapter_path)
        vendor_imports: set[str] = set()
        for py_file in (adapter.VENDOR / "lmfpd").glob("*.py"):
            vendor_imports |= collect_modules(py_file)
        missing = sorted(vendor_imports - adapter_imports)
        self.assertEqual(missing, [], f"dubias_adapter.py 缺少 PyInstaller 静态导入: {missing}")


if __name__ == "__main__":
    unittest.main()

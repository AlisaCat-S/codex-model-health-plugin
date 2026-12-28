import copy
import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import worker
import modeltrace_adapter as adapter


def sse(text):
    return 'data: ' + json.dumps({"type": "response.completed", "response": {
        "id": "fixture", "status": "completed", "output": [{"type": "message", "role": "assistant",
        "content": [{"type": "output_text", "text": text}]}]}}) + '\n\n'


class ModelTraceTests(unittest.TestCase):
    def setUp(self):
        self.plan = worker.handle({"op": "prepare", "method": "modeltrace", "tier": "fixed",
                                   "claimed_model": "unified", "request_model": "gpt-6-astra"})

    def sample(self, job, text):
        return {"job_id": job["job_id"], **worker.handle({"op": "evaluate", "plan": self.plan,
                "job_id": job["job_id"], "sse": sse(text)})}

    def score(self, samples):
        return worker.handle({"op": "score", "plan": self.plan, "results": samples})

    def test_vendor_is_exact_and_catalog_has_three_methods(self):
        for name, digest in adapter.SOURCE["files"].items():
            self.assertEqual(hashlib.sha256((adapter.VENDOR / name).read_bytes()).hexdigest(), digest)
        catalogs = worker.handle({"op": "catalog"})["methods"]
        self.assertEqual([c["method"] for c in catalogs], ["meow", "modeltrace", "dubias"])
        self.assertEqual(len(catalogs[1]["models"]), 23)
        self.assertIn("gpt-6.3-astra", [m["id"] for m in catalogs[1]["models"]])
        self.assertEqual(catalogs[1]["family_count"], 2)
        self.assertIn("v6_portable.py", adapter.SOURCE["files"])

    def test_frozen_challenges_and_payload_use_provider_defaults(self):
        restored = json.loads(json.dumps(self.plan))
        self.assertEqual(len(restored["jobs"]), 3)
        self.assertEqual(restored["retry_budget"], 2)
        for job in restored["jobs"]:
            self.assertIn(str(job["expected_count"]), job["prompt"])
            query = {"op": "payload", "plan": restored, "job_id": job["job_id"]}
            payload = worker.handle(query)
            self.assertEqual(payload, {"model": "gpt-6-astra", "stream": True, "store": False,
                                      "input": [{"role": "user", "content": job["prompt"]}]})
            self.assertEqual(worker.handle(query), payload)

    def test_exact_original_score_for_one_two_three_answers(self):
        samples, outputs = [], []
        for index, job in enumerate(self.plan["jobs"]):
            text = ', '.join(str(1 + (i * (37 + index) + 13) % 355) for i in range(job["expected_count"]))
            samples.append(self.sample(job, text))
            outputs.append({"text": text, "expected_count": job["expected_count"]})
            report = self.score(samples)
            self.assertEqual(report["analysis"], adapter.fingerprint.analyze_global_outputs(outputs, adapter.BANK))
            self.assertEqual(report["valid_samples"], index + 1)
            self.assertEqual(report["verdict"], "insufficient")
            self.assertEqual(report["analysis"]["decision"], "reject")
            if index == 2:
                self.assertEqual(report["reasons"], ["outside_library_or_incompatible"])
                self.assertGreater(report["analysis"]["unknown_probability"], 0.9)
                checks = report["analysis"]["decision_checks"]
                self.assertEqual(set(checks.keys()), {"tau_abs", "dom_rival", "dom_u"})
                self.assertFalse(checks["tau_abs"])
                self.assertFalse(checks["dom_u"])
                self.assertIn("未达到", report["analysis"]["reject_reason_zh"])
            else:
                self.assertEqual(report["reasons"], ["samples_incomplete"])
            known_sum = sum(r["probability"] for r in report["analysis"]["results"])
            self.assertAlmostEqual(known_sum + report["analysis"]["unknown_probability"], 1)
            self.assertAlmostEqual(sum(r["in_library_probability"] for r in report["analysis"]["results"]), 1)
            self.assertTrue(samples[-1]["answer_truncated"])
            self.assertLessEqual(len(samples[-1]["answer"].encode()), 256)
        self.assertLess(len(json.dumps({"plan": self.plan, "attempts": samples, "report": report}).encode()), 262144)

    def test_in_library_samples_accept_attribution_and_bounds_match_v6(self):
        enrolled = [
            "247,83,319,146,28,204,337,112,59,271,164,352,91,223,17,308,135,76,289,192,43,258,121,334,68,215,301,154,9,237,178,325,54,109,283,196,31,342,87,261,143,22,310,185,73,229,348,116,294,48,203,157,331,95,266,12,181,316,64,240,127,354,39,218,172,298,81,251,106,323,56,189,274,14,139,345,207,93,232,167,305,46,119,287,211,34,253,176,329,72,224,151,8,313,98,269,184,51,341,130,291,66,235,159,322,24,198,277,113,350,85,243,161,37,302,124,280,19,216,146,333,61,194,256,102,317,44,170,288,79,226,355,138,11,264,187,314,97,205,53,275,149,326,32,118,238,69,296,163,221,90,347,179,26,250,132,309,57,201,284,114,339,74,228,155,4,273,193,320,41,245,107,299,182,63,212,351,129,16,267,158,306,88,234,47,328,174,101,286,209,35,252,141,315,77,197,343,120,260,58,231,168,292,21,136,304,94,219,65,336,183,242,7,278,153,324,108,202",
            "287,43,196,321,78,154,9,242,113,335,62,219,174,28,303,141,87,264,350,106,183,51,298,127,14,231,92,316,168,74,256,119,342,37,205,83,279,152,6,224,97,331,46,188,273,135,59,310,162,21,245,108,294,71,199,353,32,146,267,90,177,12,238,324,65,158,282,103,49,213,138,305,81,252,19,190,347,116,228,57,314,171,95,260,41,208,133,337,76,185,24,291,149,63,234,101,319,172,8,276,122,344,54,201,86,249,165,30,307,112,223,69,181,328,17,144,271,98,352,47,194,125,286,73,216,4,156,302,89,241,333,58,179,263,109,26,197,340,151,84,229,15,312,137,68,254,187,38,295,120,163,348,93,211,52,281,130,7,237,176,304,114,45,259,182,326,99,22,148,274,61,204,339,128,80,246,11,193,317,155,284,35,221,104,354,167,72,299,143,48,233,91,266,18,189,323,117,55,207,345,132,278,66,244,153,3,309,178,96,225,341,42,160,293,111,77,251,198,29,315,88,236,145,351,53,202,124,269,16,184,308,139,64",
            "284,17,193,342,76,228,119,305,44,261,138,9,317,65,204,351,126,83,273,32,168,294,107,239,51,182,331,94,216,7,149,308,58,253,174,23,337,112,290,136,48,265,199,354,81,222,15,301,157,69,244,103,326,178,39,287,121,346,54,211,98,269,4,163,234,72,313,145,26,257,188,339,116,47,280,201,86,321,152,11,230,297,63,181,349,105,274,36,219,132,306,91,246,171,53,334,20,196,282,125,67,311,159,241,34,176,353,109,263,79,203,18,328,143,295,57,224,97,316,42,185,270,130,6,248,166,344,74,213,299,118,31,258,147,335,88,194,12,281,61,232,154,323,46,207,101,276,24,189,350,135,71,251,162,309,93,217,40,286,114,3,237,179,329,55,202,148,266,84,319,27,173,243,110,352,68,292,155,14,226,340,99,260,43,184,303,122,77,214,333,29,167,288,52,235,104,347,192,8,279,141,64,255,315,87,209,37,150,298,113,272,21,230,175,324,59,197,345,128,45,264,90,312,161,5,249,183,302,75,218,134,355,33,291,106,240,19,170,327,56,205,283,92,146,268,10,223,338,124,49,307,195,80,254",
        ]
        samples = [self.sample(job, text) for job, text in zip(self.plan["jobs"], enrolled)]
        report = self.score(samples)
        self.assertEqual(report["verdict"], "attributed")
        self.assertEqual(report["reasons"], [])
        self.assertEqual(report["analysis"]["decision"], "accept")
        self.assertEqual(report["analysis"]["accepted_model"], "gpt-6-astra")
        self.assertEqual(
            report["analysis"]["decision_checks"],
            {"tau_abs": True, "dom_rival": True, "dom_u": True},
        )
        self.assertLess(report["analysis"]["unknown_probability"], 0.1)
        for bad_count in (307, 343):
            altered = copy.deepcopy(self.plan)
            altered["jobs"][0]["expected_count"] = bad_count
            with self.assertRaises(worker.AppError):
                adapter.check_plan(altered)

    def test_length_threshold_and_preserved_order(self):
        import math
        job = self.plan["jobs"][0]
        minimum = max(80, math.ceil(job["expected_count"] * .55))
        short = self.sample(job, '7,' * (minimum - 1))
        self.assertEqual(short["error"], "insufficient_numbers")
        accepted = self.sample(job, '7,' * minimum)
        self.assertEqual(accepted["status"], "ok")
        self.assertEqual(accepted["numbers"], [7] * minimum)
        self.assertEqual(accepted["minimum_numbers"], minimum)
        answer = '说明 2 项文字\n' + ','.join(str(i % 355 + 1) for i in range(333))
        self.assertEqual(self.sample(job, answer)["numbers"], adapter.fingerprint.parse_numbers(answer))

    def test_error_refusal_truncation_and_no_samples_do_not_attribute(self):
        job = self.plan["jobs"][0]
        for stream in ['data: {"type":"response.refusal.done"}\n\n',
                       'data: {"type":"response.output_text.delta","delta":"1,2"}\n\n',
                       'data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}\n\n']:
            result = worker.handle({"op": "evaluate", "plan": self.plan, "job_id": job["job_id"], "sse": stream})
            self.assertEqual(result["status"], "error")
        no_answer = self.sample(job, 'I will not produce a sequence')
        self.assertEqual(no_answer["status"], "error")
        self.assertEqual(self.score([no_answer]), self.score([]))
        self.assertIsNone(self.score([])["analysis"])

    def test_duplicate_unknown_stale_and_corrupt_samples_rejected(self):
        job = self.plan["jobs"][0]
        result = self.sample(job, '7,' * 333)
        for samples in [[result, result], [{**result, "job_id": "missing"}], [{**result, "numbers": [True] * 333}]]:
            with self.assertRaises(worker.AppError):
                self.score(samples)
        for field in ['hash', 'engine_version']:
            altered = copy.deepcopy(self.plan)
            altered[field] = 'changed'
            with self.assertRaises(worker.AppError):
                worker.handle({"op": "score", "plan": altered, "results": []})
        self.assertEqual(self.sample(job, '7,' * 4097)["error"], "too_many_numbers")

    def test_legacy_meow_has_unchanged_results(self):
        plan = worker.prepare({"tier": "low", "claimed_model": "gpt-6-astra", "request_model": "gpt-6-astra"})
        del plan["method"]
        self.assertEqual(worker.handle({"op": "score", "plan": plan, "results": []}), worker.score(plan, []))
        for method in ['unknown', None]:
            with self.assertRaises(worker.AppError):
                worker.handle({"op": "prepare", "method": method})

    def test_scoring_fault_is_not_disguised_as_a_short_answer(self):
        from unittest.mock import patch
        with patch.object(adapter.fingerprint, 'analyze_global_outputs', side_effect=ValueError('broken bank')):
            with self.assertRaisesRegex(ValueError, 'broken bank'):
                self.sample(self.plan["jobs"][0], '7,' * 333)


if __name__ == '__main__':
    unittest.main()

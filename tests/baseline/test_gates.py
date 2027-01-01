"""Negative controls for checks outside libtest. Run with python3 -B tests/baseline/test_gates.py."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from measure import inputs
from verify import JOBS, counts, features, compare, check_saved, checkout


class GateTests(unittest.TestCase):
    def test_empty_selection(self):
        with self.assertRaisesRegex(ValueError, "zero tests"):
            counts("test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 273 filtered out", [])

    def test_missing_release_case(self):
        with self.assertRaisesRegex(ValueError, "missing test"):
            counts("test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out",
                   ["check_rule_matching_browserlike"])

    def test_unified_features(self):
        with self.assertRaises(ValueError):
            features("diagnostic", JOBS["diagnostic"],
                     "adblock v0.14.0 (.) addr,debug-info,embedded-domain-resolver,"
                     "full-regex-handling,single-thread")

    def test_missing_or_changed_fixture(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "tests/baseline").mkdir(parents=True)
            (root / "data").mkdir()
            digest = hashlib.sha256(b"original").hexdigest()
            (root / "tests/baseline/inputs.sha256").write_text(f"{digest}  data/requests.json\n")
            with self.assertRaises(FileNotFoundError):
                inputs(root)
            (root / "data/requests.json").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "changed digest"):
                inputs(root)

    def test_peer_rejects_stale_or_incomplete_inputs(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "state").write_text("complete")
            (root / "inputs.json").write_text('{"live": "original"}')
            (root / "features.json").write_text('[]')
            (root / "Cargo.toml").write_text("")
            (root / "src").mkdir()
            (root / "tests").mkdir()
            before = checkout(root)
            (root / "checkout.json").write_text(json.dumps(before))
            for path in ["src/matcher.rs", "tests/replay.rs", "tests/parity/replay.lock",
                         "tests/parity/observations/current.jsonl", "tools/ubo-reference/capture.mjs"]:
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("// changed")
                with self.assertRaisesRegex(ValueError, "stale engine"):
                    check_saved(root, {"live": "original"}, [], checkout(root))
                (root / path).unlink()
            with self.assertRaisesRegex(ValueError, "stale input"):
                check_saved(root, {"live": "replacement"}, [], before)
            with self.assertRaisesRegex(ValueError, "stale feature"):
                check_saved(root, {"live": "original"}, ["single-thread"], before)
            (root / "state").write_text("running")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                check_saved(root, {"live": "original"}, [], before)

    def test_different_lists_and_row_decisions(self):
        with TemporaryDirectory() as left, TemporaryDirectory() as right:
            a, b = Path(left), Path(right)
            for root, value in [(a, "true"), (b, "false")]:
                (root / "state").write_text("complete")
                log = "     Running tests/live.rs (target)\ntest case ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
                stats = {}
                for mode in ["debug", "release"]:
                    (root / (mode + ".log")).write_text(log)
                    stats[mode] = counts(log, [])
                (root / "counts.json").write_text(json.dumps(stats))
                (root / "inputs.json").write_text(value)
                (root / "features.json").write_text("[]")
                (root / "browser.jsonl").write_text(f"[1,{value}]\n")
            with self.assertRaisesRegex(ValueError, "inputs differ"):
                compare(a,b)
            (b / "inputs.json").write_text("true")
            with patch("verify.STREAMS", {"browser":1}), self.assertRaisesRegex(ValueError, "#1"):
                compare(a,b)
            with self.assertRaisesRegex(ValueError, "inventory"):
                compare(a,b,added=["missing"])
            (a / "release.log").write_text(log.replace("test case", "test other"))
            with self.assertRaisesRegex(ValueError, "inventory"):
                compare(a,b)


if __name__ == "__main__":
    unittest.main()

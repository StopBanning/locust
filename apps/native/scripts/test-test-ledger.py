#!/usr/bin/env python3
"""The add command must not rewrite unreadable handwritten ledger entries."""
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("test-ledger.py")
HEADER = "file\tround\tstatus\trust\tnote\n"
KEPT = "apps/old.test.ts\t1\twaiting\t\tkeep my note\n"
NEW = "apps/new.test.ts"


class LedgerAddTests(unittest.TestCase):
    def add(self, text):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            native = root / "native"
            (native / "scripts").mkdir(parents=True)
            (native / "parity").mkdir()
            script = native / "scripts" / SCRIPT.name
            shutil.copyfile(SCRIPT, script)
            ledger = native / "parity" / "tests.tsv"
            original = text.encode()
            ledger.write_bytes(original)
            (root / "apps").mkdir()
            (root / NEW).write_text("// fixture\n")
            result = subprocess.run([sys.executable, str(script), "--add", "--electron", str(root)],
                                    capture_output=True, text=True)
            return result, original, ledger.read_bytes()

    def test_malformed_row_is_diagnosed_without_losing_note(self):
        result, original, actual = self.add(HEADER + KEPT.rstrip("\n") + "\textra note text\n")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("6 fields, expected 5", result.stdout)
        self.assertEqual(actual, original, "a refused add leaves the exact handwritten ledger")

    def test_duplicate_row_is_diagnosed_without_losing_either_note(self):
        result, original, actual = self.add(HEADER + KEPT + KEPT.replace("keep my note", "another note"))
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("is listed twice", result.stdout)
        self.assertEqual(actual, original, "a refused add leaves both handwritten rows")

    def test_valid_ledger_adds_new_waiting_line_and_keeps_old_note(self):
        result, _, actual = self.add(HEADER + KEPT)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("added 1 waiting lines", result.stdout)
        self.assertEqual(actual, (HEADER + NEW + "\t\twaiting\t\t\n" + KEPT).encode())


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
import importlib.util
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("scrub", Path(__file__).with_name("scrub-ledger.py"))
scrubber = importlib.util.module_from_spec(spec)
spec.loader.exec_module(scrubber)


class ScrubLedgerTests(unittest.TestCase):
    def test_text_words_and_shape(self):
        original = "# Unique heading\r\n- Human **words**\n3. Numbered list\n```py\ncode(19)\n```\n"
        masked = scrubber.filler(original)
        self.assertEqual(len(original), len(masked))
        self.assertEqual(re.findall(r"[^\w]", original), re.findall(r"[^\w]", masked))
        self.assertTrue(masked.splitlines()[2].startswith("3. "))
        self.assertFalse(set(re.findall(r"[^\W\d]+", original)) & set(re.findall(r"[^\W\d]+", masked)))

    def test_records_keep_identity_and_replace_nested_text(self):
        rows = [
            {"recordType": "mission.created", "occurredAt": "2026-11-29T12:00:00Z",
             "metadata": {"missionId": "mission_1", "prompt": "Human prompt"}},
            {"recordType": "mission.event", "occurredAt": "2026-11-29T12:00:01Z",
             "event": {"id": "event_1", "type": "tool.started", "payload": {
                 "name": "Bash", "command": "echo private", "plan": [{"content": "Private plan"}],
                 "evidence": {"raw": {"name": "Private", "type": "Private"}}}}},
        ]
        result = list(map(scrubber.scrub, rows))
        self.assertEqual(len(result), len(rows))
        for original, masked in zip(rows, result):
            for field in ("recordType", "occurredAt"):
                self.assertEqual(original[field], masked[field])
        self.assertEqual(result[0]["metadata"]["missionId"], "mission_1")
        event = result[1]["event"]
        self.assertEqual((event["id"], event["type"], event["payload"]["name"]),
                         ("event_1", "tool.started", "Bash"))
        self.assertNotRegex(str(result), r"(?i)human|private|echo")


    def test_file_io_preserves_record_order_and_enforces_the_copy_roots(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path).resolve()
            source = root / "input"
            source.mkdir()
            output = root / "scrubbed"
            ledger = source / "mission.jsonl"
            ledger.write_text(
                '{"recordType":"mission.created","occurredAt":"2026-11-29T12:00:00Z",'
                '"metadata":{"prompt":"Private prompt"}}\n'
                '{"recordType":"mission.event","occurredAt":"2026-11-29T12:00:01Z",'
                '"event":{"type":"message.delta","occurredAt":"2026-11-29T12:00:01Z",'
                '"payload":{"text":"Private reply"}}}\n', encoding="utf-8"
            )
            destination = output / ledger.name
            with patch.object(scrubber, "SOURCE", source), patch.object(scrubber, "OUTPUT", output):
                rows = scrubber.read(ledger)
                scrubber.write(destination, map(scrubber.scrub, rows))
                contents = destination.read_text(encoding="utf-8")
                self.assertEqual(len(contents.splitlines()), 2)
                self.assertIn('"type": "message.delta"', contents)
                for row in rows:
                    self.assertIn(row["occurredAt"], contents)
                self.assertNotIn("Private", contents)
                alias = source / "alias.jsonl"
                alias.symlink_to(destination)
                with self.assertRaises(ValueError):
                    scrubber.read(alias)
                with self.assertRaises(ValueError):
                    scrubber.write(ledger, rows)


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Narrow tests for extracting real Vitest registrations into the parity ledger."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("case_map", Path(__file__).with_name("case-map.py"))
case_map = importlib.util.module_from_spec(spec)
spec.loader.exec_module(case_map)


class CaseExtraction(unittest.TestCase):
    # case: apps/desktop/src/main/the-changes-panel-reads-every-change.test.ts:11–20,41
    def test_comments_that_quote_git_paths_are_not_vitest_registrations(self):
        text = r"""
/* git quoted it ("b/caf\303\251.txt") */
// it("a second comment, not a test")
it("the real git test", () => {})
"""
        self.assertEqual(case_map.ts_case_titles(text), ["the real git test"])

    # case: apps/desktop/src/main/the-rail-can-be-used.test.ts:71
    def test_escaped_curly_apostrophe_is_the_literal_title(self):
        text = r"it('the rail\u2019s flyout // not a comment /* in a title */', () => {})"
        self.assertEqual(case_map.ts_case_titles(text), ["the rail’s flyout // not a comment /* in a title */"])

    # case: apps/desktop/src/main/codex-mission.test.ts and native/codex_mission_tests.rs:798
    def test_the_old_explicit_escape_marker_still_identifies_the_same_case(self):
        title = "runs two teammates’ missions at once, and stops each by its own run id"
        named = {case_map.words(title.replace("’", "u2019"))}
        self.assertTrue(case_map.carried(title, set(), named))
        self.assertFalse(case_map.carried("runs one teammate’s mission", set(), named))


if __name__ == "__main__":
    unittest.main()

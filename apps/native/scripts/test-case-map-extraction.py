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


    # case: apps/desktop/src/main/runtime-updates.test.ts:105,109
    def test_platform_wrappers_count_their_own_cases(self):
        text = """
it.skipIf(process.platform !== 'win32')("a platform case", () => {})
it.runIf(ready(inWorkspace('a folder with a )')) )('a host case', () => {})
test.skip('a directly skipped case', () => {})
"""
        self.assertEqual(case_map.ts_case_titles(text), ["a platform case", "a host case", "a directly skipped case"])

    # case: apps/desktop/src/main/torn-ledger.test.ts:198,211; a-cloud-task-uses-the-organizations-environment.test.ts:29
    def test_table_wrappers_balance_calls_and_keep_each_title_template(self):
        text = """
it.each(shapes.filter((shape) => shape.surviving !== null))('$name keeps its prefix', async () => {})
it.each(['ccpool', `ccpool_${'x'.repeat(81)}`, 'a ) inside a value'])('refuses %j', () => {})
it.each([1, 2])('one more declaration', () => {})
"""
        self.assertEqual(case_map.ts_case_titles(text), ["$name keeps its prefix", "refuses %j", "one more declaration"])

    # case: apps/desktop/src/renderer/src/every-runtime-keeps-its-output.test.tsx:232
    def test_both_literal_branches_of_a_conditional_title_get_rows(self):
        text = "it(ending === 'run.failed' ? 'says why it failed' : 'does not read as failed', () => {})"
        self.assertEqual(case_map.ts_case_titles(text), ["says why it failed", "does not read as failed"])

    def test_quoted_source_and_non_vitest_methods_do_not_register_cases(self):
        text = """
const fixture = "it.runIf(true)('a quoted example', () => {})"
someOther.it.runIf(true)('not a Vitest case', () => {})
test.unknown('not a Vitest modifier', () => {})
it('the real test', () => {})
"""
        self.assertEqual(case_map.ts_case_titles(text), ["the real test"])

if __name__ == "__main__":
    unittest.main()

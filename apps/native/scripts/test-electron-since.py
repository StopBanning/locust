#!/usr/bin/env python3
"""scripts/electron-since.py against a small git history of its own (fixed dates, no network)."""
import contextlib
import importlib.util
import io
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("electron_since", Path(__file__).with_name("electron-since.py"))
since = importlib.util.module_from_spec(spec)
spec.loader.exec_module(since)


class History:
    """A repo whose commits touch apps/desktop/src or not, each on a date of its own."""

    def __init__(self, root):
        self.root = root
        self.git("init", "-q", "-b", "main")

    def git(self, *args, date=None):
        env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t",
                   GIT_COMMITTER_EMAIL="t@t", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        if date is not None:
            env.update(GIT_AUTHOR_DATE=date, GIT_COMMITTER_DATE=date)
        return subprocess.run(["git", "-C", str(self.root), *args], capture_output=True, text=True, check=True, env=env).stdout

    def commit(self, path, subject, date):
        f = self.root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(f.read_text() + subject + "\n" if f.exists() else subject + "\n")
        self.git("add", path)
        self.git("commit", "-q", "-m", subject, date=date)
        return self.git("rev-parse", "--short=9", "HEAD").strip()


def doc(through, rows):
    lines = [f"<!-- electron-since: path=apps/desktop/src since=2026-11-09T00:00:00Z through={through} -->", "",
             "| # | Date | Commit | Subject |", "| ---: | --- | --- | --- |"]
    lines += [f"| {i} | 2026-11-10 | {h} | s |" for i, h in enumerate(rows, 1)]
    return "\n".join(lines) + "\n"


class ElectronSinceTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = History(Path(self.tmp.name))
        r = self.repo
        self.before = r.commit("apps/desktop/src/a.ts", "Before the list", "2026-11-08T12:00:00Z")
        self.one = r.commit("apps/desktop/src/a.ts", "First listed", "2026-11-09T18:39:00Z")
        self.native = r.commit("apps/native/src/main.rs", "A Rust change", "2026-11-10T09:00:00Z")
        self.two = r.commit("apps/desktop/src/b.tsx", "Second listed", "2026-11-11T09:00:00Z")
        self.three = r.commit("apps/desktop/src/c.ts", "Newer, not listed", "2026-11-20T09:00:00Z")
        self.other = r.commit("packages/x/y.ts", "Not Electron's window", "2026-11-21T09:00:00Z")
        self.four = r.commit("apps/desktop/src/a.ts", "Newest", "2026-11-22T09:00:00Z")

    def tearDown(self):
        self.tmp.cleanup()

    def run_main(self, text, *args):
        path = Path(self.tmp.name) / "list.md"
        path.write_text(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = since.main(["--repo", self.tmp.name, "--doc", str(path), "--ref", "main", *args])
        return code, out.getvalue()

    def test_prints_the_commits_newer_than_the_last_one_listed_oldest_first_and_only_electrons(self):
        code, out = self.run_main(doc(self.two, [self.one, self.two]))
        self.assertEqual(code, 0)
        lines = out.splitlines()
        self.assertEqual(lines[0], f"2 Electron commits on main touching apps/desktop/src after {self.two}, the last one the list covers:")
        self.assertEqual(lines[1:], [f"  {self.three} 2026-11-20 Newer, not listed", f"  {self.four} 2026-11-22 Newest"])

    def test_check_fails_while_there_is_something_to_add_and_passes_once_the_list_is_up_to_date(self):
        self.assertEqual(self.run_main(doc(self.two, [self.one, self.two]), "--check")[0], 1)
        code, out = self.run_main(doc(self.four, [self.one, self.two, self.three, self.four]), "--check")
        self.assertEqual(code, 0, out)
        self.assertEqual(out, f"Nothing on main touches apps/desktop/src after {self.four}: the list is up to date.\n")

    def test_names_a_commit_in_the_range_without_a_row_but_not_one_from_before_since(self):
        code, out = self.run_main(doc(self.four, [self.one, self.three, self.four]), "--check")
        self.assertEqual(code, 1)
        self.assertIn(f"no row: {self.two} 2026-11-11 Second listed", out)
        self.assertNotIn(self.before, out)
        self.assertNotIn(self.native, out)

    def test_names_a_row_whose_commit_is_outside_the_range(self):
        code, out = self.run_main(doc(self.four, [self.before, self.one, self.two, self.three, self.four]), "--check")
        self.assertEqual(code, 1)
        self.assertEqual(out.splitlines()[-1], f"row outside the range: {self.before}")

    def test_refuses_a_ref_the_last_listed_commit_is_not_on(self):
        self.repo.git("branch", "old", self.one)
        path = Path(self.tmp.name) / "list.md"
        path.write_text(doc(self.two, [self.one, self.two]))
        out = io.StringIO()
        with contextlib.redirect_stderr(out):
            code = since.main(["--repo", self.tmp.name, "--doc", str(path), "--ref", "old"])
        self.assertEqual(code, 2)
        self.assertIn(f"{self.two} (the last commit listed) is not on old", out.getvalue())

    def test_the_real_list_names_its_range_and_one_row_per_commit(self):
        path, start, through, listed = since.read_list(since.DOC.read_text(encoding="utf-8"))
        self.assertEqual((path, start), ("apps/desktop/src", "2026-11-09T00:00:00Z"))
        self.assertEqual(listed[-1], through)
        self.assertEqual(len(listed), len(set(listed)))


if __name__ == "__main__":
    unittest.main()

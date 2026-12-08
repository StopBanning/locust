#!/usr/bin/env python3
"""Electron commits the Rust list has not looked at yet (Colin's ask 25, round 35).

    git fetch origin main
    python3 scripts/electron-since.py --ref FETCH_HEAD     the commits newer than the last one the list covers
    python3 scripts/electron-since.py --check              the same, and exit 1 when there are any, or a gap

The list is apps/native/notes/ELECTRON-SINCE-2026-11-09.md: every Electron commit on main that touches
apps/desktop/src since 9 Nov 2026, each marked "has it", "missing" or "does not apply" in Rust. Its first lines carry

    <!-- electron-since: path=apps/desktop/src since=2026-11-09T00:00:00Z through=<the last commit listed> -->

and each row of its table names a commit in its third column. This prints, oldest first, every commit on the ref
that touches the path and is newer than `through`, so a sweep sees what to add (and mark) next. It also says when
a commit between `since` and `through` has no row, or a row names a commit outside that range.

It only reads git (log, rev-parse, merge-base); it never fetches. The ref defaults to origin/main; where that ref
is not kept (a `git fetch origin main` that writes only FETCH_HEAD), pass --ref FETCH_HEAD after the fetch.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
ROOT = HERE.parent.parent
DOC = HERE / "notes" / "ELECTRON-SINCE-2026-11-09.md"
HEADER_RE = re.compile(r"<!--\s*electron-since:\s*path=(\S+)\s+since=(\S+)\s+through=([0-9a-f]{7,40})\s*-->")
ROW_RE = re.compile(r"^\|\s*\d+\s*\|[^|]*\|\s*([0-9a-f]{7,40})\s*\|", re.M)


def git(repo, *args):
    done = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)
    if done.returncode != 0:
        raise RuntimeError(done.stderr.strip() or f"git {' '.join(args)} failed")
    return done.stdout


def read_list(text):
    """The list's path, since, through and the commits its rows name, in the order they are listed."""
    header = HEADER_RE.search(text)
    if header is None:
        raise ValueError("the list has no electron-since line (path=, since=, through=)")
    path, since, through = header.groups()
    return path, since, through, ROW_RE.findall(text)


def commits(repo, rev_range, path, since=None):
    """(full hash, short hash, date, subject) for each commit in `rev_range` that touches `path`, oldest first."""
    args = ["log", "--reverse", "--abbrev=9", "--format=%H%x09%h%x09%ad%x09%s", "--date=short"]
    if since is not None:
        args.append(f"--since={since}")
    out = git(repo, *args, rev_range, "--", path)
    return [tuple(line.split("\t", 3)) for line in out.splitlines() if line]


def default_ref(repo):
    for ref in ("origin/main", "refs/remotes/origin/main"):
        try:
            git(repo, "rev-parse", "--verify", "--quiet", ref + "^{commit}")
            return ref
        except RuntimeError:
            continue
    raise RuntimeError("origin/main is not kept here: run `git fetch origin main` and pass --ref FETCH_HEAD")


def sweep(repo, text, ref):
    """What the list misses: (newer commits, commits in its range without a row, rows outside its range)."""
    path, since, through, listed = read_list(text)
    through_full = git(repo, "rev-parse", "--verify", through + "^{commit}").strip()
    try:
        git(repo, "merge-base", "--is-ancestor", through_full, ref)
    except RuntimeError:
        raise RuntimeError(f"{through} (the last commit listed) is not on {ref}: fetch main, or pass the ref it is on")
    newer = commits(repo, f"{through_full}..{ref}", path)
    covered = commits(repo, through_full, path, since)
    full = {c[0] for c in covered}
    has_row = lambda h: any(f.startswith(h) for f in full)
    no_row = [c for c in covered if not any(c[0].startswith(h) for h in listed)]
    stray = [h for h in listed if not has_row(h)]
    return path, through, newer, no_row, stray


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--ref", help="the Electron ref to read (default origin/main)")
    ap.add_argument("--doc", type=Path, default=DOC, help="the list (default notes/ELECTRON-SINCE-2026-11-09.md)")
    ap.add_argument("--repo", type=Path, default=ROOT, help=argparse.SUPPRESS)
    ap.add_argument("--check", action="store_true", help="exit 1 when there is anything to add")
    args = ap.parse_args(argv)
    try:
        text = args.doc.read_text(encoding="utf-8")
        ref = args.ref or default_ref(args.repo)
        path, through, newer, no_row, stray = sweep(args.repo, text, ref)
    except (OSError, ValueError, RuntimeError) as why:
        print(f"electron-since: {why}", file=sys.stderr)
        return 2
    if newer:
        print(f"{len(newer)} Electron commit{'s' if len(newer) != 1 else ''} on {ref} touching {path} after {through}, the last one the list covers:")
        for _, short, date, subject in newer:
            print(f"  {short} {date} {subject}")
    else:
        print(f"Nothing on {ref} touches {path} after {through}: the list is up to date.")
    for _, short, date, subject in no_row:
        print(f"no row: {short} {date} {subject}")
    for h in stray:
        print(f"row outside the range: {h}")
    return 1 if args.check and (newer or no_row or stray) else 0


if __name__ == "__main__":
    sys.exit(main())

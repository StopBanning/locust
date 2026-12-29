#!/usr/bin/env python3
"""Build the window's test program in parts, one after another, so that it fits a machine with 16 GB.

The window crate and its 8,000 tests in one compiler process take 15 to 17 GB (27 Dec 2026), and GitHub's Linux machine
was lost while compiling them, with no test run. Here the crate is built once for each part, every time with the
`#[test]` functions of the other parts' files left out before the compiler checks them. A file belongs to exactly one
part, so every test is built into exactly one program. The files are put back after each build, before any test runs:
some tests read the source.

    python3 scripts/window-tests-in-parts.py 3 OUT_FOLDER [cargo options]     prints nothing on stdout; writes OUT_FOLDER/locust_native-part-1 ...
"""
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys

# At the start of a line, or in the audits' `shards!` macros, which make several tests from one line.
TEST = re.compile(r'(?m)(^[ \t]*|\$\()#\[test\]')
LEFT_OUT_WORDS = '#[cfg(any())] #[test]'
LEFT_OUT = r'\1' + LEFT_OUT_WORDS


def files_with_tests(root):
    """Every source file with a test in it, and what it weighs: its tests, and its length for what they pull in."""
    found = []
    for path in sorted(root.rglob('*.rs')):
        text = path.read_text(encoding='utf-8')
        tests = len(TEST.findall(text))
        if tests:
            found.append((tests * 4000 + len(text), str(path), tests))
    return found


def share_out(found, parts):
    """The heaviest file first, each to the part that is lightest so far: the same answer on every machine."""
    share = [[0, 0, set()] for _ in range(parts)]
    for weight, path, tests in sorted(found, key=lambda f: (-f[0], f[1])):
        part = min(share, key=lambda p: p[0])
        part[0] += weight
        part[1] += tests
        part[2].add(path)
    return share


def build(leave_out, options):
    """Build with those files' tests left out, put the files back whatever happens, and return the program's path."""
    kept = {}
    try:
        for path in leave_out:
            text = pathlib.Path(path).read_text(encoding='utf-8')
            kept[path] = text
            pathlib.Path(path).write_text(TEST.sub(LEFT_OUT, text), encoding='utf-8')
        # Helpers whose tests are in another part are unused in this one: those warnings say nothing.
        command = ['cargo', 'test', '--workspace', '--bin', 'locust-native', '--no-run',
                   '--message-format=json', *options]
        run = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
        program = None
        for line in run.stdout:
            try:
                said = json.loads(line)
            except ValueError:
                continue
            if said.get('reason') == 'compiler-message' and said['message'].get('level', '').startswith('error'):
                print(said['message'].get('rendered'), file=sys.stderr, flush=True)
            if said.get('reason') == 'compiler-artifact' and said.get('executable') and said['profile']['test'] \
                    and said['target']['name'] == 'locust-native':
                program = said['executable']
        if run.wait() != 0:
            raise SystemExit(run.returncode)
        return program
    finally:
        for path, text in kept.items():
            now = pathlib.Path(path).read_text(encoding='utf-8')
            # A file edited meanwhile keeps the edit: only the marks made here come off.
            back = text if now == TEST.sub(LEFT_OUT, text) else now.replace(LEFT_OUT_WORDS, '#[test]')
            pathlib.Path(path).write_text(back, encoding='utf-8')


def main():
    parts, out, options = int(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3:]
    out.mkdir(parents=True, exist_ok=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # so that `finally` puts the files back
    share = share_out(files_with_tests(pathlib.Path('src')), parts)
    everywhere = set().union(*(paths for _, _, paths in share))
    for number, (_, tests, paths) in enumerate(share, 1):
        print(f'window tests, part {number} of {parts}: {tests} tests in {len(paths)} files', file=sys.stderr, flush=True)
        program = build(everywhere - paths, options)
        if not program:
            raise SystemExit('window tests: cargo named no test program')
        shutil.copy2(program, out / f'locust_native-part-{number}')


if __name__ == '__main__':
    os.chdir(pathlib.Path(__file__).resolve().parent.parent)
    main()

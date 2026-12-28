#!/usr/bin/env python3
"""Plant faults in the Rust port, one build at a time, and say which tests notice (.github/workflows/planted-faults.yml).

    python3 scripts/planted-faults.py FILE --plan                       # check every fault and show how they are split
    python3 scripts/planted-faults.py FILE --shard 0/4 --logs DIR       # run this machine's part

FILE holds one fault after another: `path|||old text ==> new text`. The path is from apps/native; the old text may span
lines and must stand exactly once in its file.

A machine first runs the package's tests with nothing planted, so a test that fails anyway is never counted as a catch.
Faults in different files are then planted together, and the whole package is run once for them:
  MISSED      nothing new failed.
  CAUGHT      planted alone, new tests failed: they are named. Planted together, a test named after the broken file failed
              and every new failure is explained that way.
  NOT BUILT   the fault does not compile, so it proves nothing.
  TIMED OUT / DIED   the tests hung, or the test program ended early. Read the log.
Every other fault of the group is planted again alone. Faults in files everything uses (WIDE) are always alone.
Code only a Mac builds is not in a Linux run: a fault there is always MISSED here. Run it on a Mac.

It exits 0 when every fault got an answer, whatever the answers are. It is a report, not a gate.
"""
import argparse
import os
import pathlib
import re
import signal
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
# One caught fault can send its whole group back to be planted alone, so a big group is one machine's whole day.
GROUP = 6
WIDE = ("src/look/", "src/main.rs", "vendor/rune", "core/src/ledger.rs")
RUN_LIMIT = 40 * 60
# The window's test tooling, without the line tables only a backtrace reads (linux-tests.sh).
WINDOW = ("--features", "locust-native/tooling",
          "--config", "profile.test.package.locust-native.debug=false", "--config", "profile.test.package.locust-core.debug=false")
# The window crate's tests that are not the window's own: the command's, and the files in tests/.
AROUND = ("--bin", "locust", "--test", "*")


class Fault:
    def __init__(self, text):
        self.path, rest = text.split("|||", 1)
        self.old, self.new = rest.split(" ==> ", 1) if " ==> " in rest else rest.split(" ==>", 1)
        self.package = "locust-core" if self.path.startswith("core/") else "locust-native"
        self.name = f"{self.path} :: {' '.join(self.old.split())[:90]}"


def read_faults(path):
    text = pathlib.Path(path).read_text(encoding="utf-8").strip("\n")
    faults = [Fault(part) for part in re.split(r"\n(?=(?:core/|src/|\.\./)[^\n|]*\|\|\|)", text) if part.strip()]
    for fault in faults:
        found = (ROOT / fault.path).read_text(encoding="utf-8").count(fault.old)
        if found != 1:
            sys.exit(f"planted-faults: the old text stands {found} times, not once: {fault.name}")
        if fault.old == fault.new:
            sys.exit(f"planted-faults: changes nothing: {fault.name}")
    return faults


def groups_of(faults):
    """One fault a file in a group; the wide files' alone."""
    alone, groups = [], []
    for fault in faults:
        if any(wide in fault.path for wide in WIDE):
            alone.append([fault])
            continue
        for group in groups:
            if len(group) < GROUP and group[0].package == fault.package and all(other.path != fault.path for other in group):
                group.append(fault)
                break
        else:
            groups.append([fault])
    return groups + alone


def failures_in(log):
    """Every failing test's name, from its own line or from the list at the end (a printing test can break the line)."""
    named = set(re.findall(r"^test (\S+) (?:- should panic )?\.\.\. FAILED", log, re.M))
    for block in re.findall(r"^failures:\n((?:    \S+\n)+)", log, re.M):
        named.update(block.split())
    return named


def stem(path):
    file = pathlib.Path(path)
    return file.parent.name if file.stem in ("mod", "lib") else file.stem


def judge_group(group, new):
    """(fault, answer, tests) for a group planted together; answer None = plant it again alone."""
    if not new:
        return [(fault, "MISSED", set()) for fault in group]
    own = [{test for test in new if re.search(rf"(?:^|::){re.escape(stem(fault.path))}(?:::|_)", test)} for fault in group]
    explained = new == set().union(*own)
    # Only a failure that no other fault of the group could have caused counts at once.
    return [(fault, "CAUGHT" if mine and explained and not any(mine & other for k, other in enumerate(own) if k != n) else None, mine)
            for n, (fault, mine) in enumerate(zip(group, own))]


def skips():
    names = [line.split("#")[0].strip() for line in (ROOT / "parity/linux-not-yet.txt").read_text().splitlines()]
    return [arg for name in names if name for arg in ("--skip", name)] if sys.platform == "linux" else []


def builds(package, programs):
    """The commands that build a package's tests. The window's own go in parts, as linux-tests.sh builds them: whole they
    need 15 to 17 GB, and GitHub lost its 16 GB machine under two planted builds (28 Dec 2026)."""
    if package != "locust-native":
        return [["cargo", "test", "-p", package, "--no-run"]]
    return [["cargo", "test", "-p", package, *AROUND, *WINDOW, "--no-run"],
            [sys.executable, "scripts/window-tests-in-parts.py", os.environ.get("LINUX_TESTS_PARTS", "3"), str(programs), *WINDOW]]


def runs(package, programs):
    """The commands that run what `builds` built."""
    only = ["--exact", *skips()]
    if package != "locust-native":
        return [["cargo", "test", "-p", package, "--no-fail-fast", "--", *only]]
    return [["cargo", "test", "-p", package, *AROUND, *WINDOW, "--no-fail-fast", "--", *only],
            *([sys.executable, "scripts/isolated-test-runner.py", str(program), *only] for program in sorted(programs.iterdir()))]


def run_tests(package, log_path):
    """("ran" | "NOT BUILT" | "TIMED OUT" | "DIED", failing names)"""
    env = dict(os.environ, CARGO_INCREMENTAL="0")
    failed = set()
    with tempfile.TemporaryDirectory() as kept, open(log_path, "w", encoding="utf-8") as sink:
        programs = pathlib.Path(kept, "out")
        for command in builds(package, programs):
            if subprocess.run(command, cwd=ROOT, env=env, stdout=sink, stderr=subprocess.STDOUT).returncode:
                return "NOT BUILT", set()
        until = time.monotonic() + RUN_LIMIT
        for command in runs(package, programs):
            sink.flush()
            read_from = os.path.getsize(log_path)
            child = subprocess.Popen(command, cwd=ROOT, env=env, stdout=sink, stderr=subprocess.STDOUT, start_new_session=True)
            try:
                code = child.wait(max(1, until - time.monotonic()))
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
                code = None
            said = pathlib.Path(log_path).read_bytes()[read_from:].decode("utf-8", errors="replace")
            here = failures_in(said)
            failed |= here
            if code is None:
                return "TIMED OUT", failed
            # Each program answers for itself: one that ended early is not covered by another's failure.
            if code != 0 and not here:
                return "DIED", failed
    return "ran", failed


def put_back(kept, group):
    """The files as they were. One that somebody edited meanwhile keeps the edit and only loses the fault."""
    lost = []
    for file, text in kept.items():
        mine = [f for f in group if ROOT / f.path == file]
        planted_text = text
        for fault in mine:
            planted_text = planted_text.replace(fault.old, fault.new, 1)
        now = file.read_text(encoding="utf-8")
        if now != planted_text and now != text:
            text = now
            for fault in reversed(mine):
                if fault.new and text.count(fault.new) == 1:
                    text = text.replace(fault.new, fault.old, 1)
                else:
                    lost.append(f"{file}: {fault.old!r} became {fault.new!r}")
        file.write_text(text, encoding="utf-8")
    if lost:
        raise SystemExit("edited while a fault was in it, and the fault could not be found again; take it out by hand:\n"
                         + "\n".join(lost))


def planted(group, log_path):
    kept = {}
    try:
        for fault in group:
            file = ROOT / fault.path
            text = kept.setdefault(file, file.read_text(encoding="utf-8"))
            file.write_text(text.replace(fault.old, fault.new, 1), encoding="utf-8")
        return run_tests(group[0].package, log_path)
    finally:
        put_back(kept, group)


def main():
    args = argparse.ArgumentParser()
    args.add_argument("file")
    args.add_argument("--plan", action="store_true")
    args.add_argument("--shard", default="0/1")
    args.add_argument("--logs", default="planted-fault-logs")
    args = args.parse_args()
    groups = groups_of(read_faults(args.file))
    shard, machines = map(int, args.shard.split("/"))
    mine = groups[shard::machines]
    if args.plan:
        for n, group in enumerate(groups):
            print(f"group {n + 1}, machine {n % machines + 1}: {len(group)} in {group[0].package}")
            for fault in group:
                print("   ", fault.name)
        # The workflow skips the build on a machine with nothing to do.
        if out := os.environ.get("GITHUB_OUTPUT"):
            with open(out, "a", encoding="utf-8") as sink:
                sink.write(f"groups={len(mine)}\n")
        return

    logs = pathlib.Path(args.logs).resolve()
    logs.mkdir(parents=True, exist_ok=True)
    before, answers = {}, []

    def tell(fault, answer, tests=()):
        answers.append((fault, answer, sorted(tests)))
        print(f"{answer:<10} {fault.name}" + (f"\n           by {', '.join(sorted(tests)[:6])}" if tests else ""), flush=True)

    for package in sorted({group[0].package for group in mine}):
        state, before[package] = run_tests(package, logs / f"before-{package}.log")
        print(f"nothing planted, {package}: {state}, {len(before[package])} failed {sorted(before[package])}", flush=True)
        if state != "ran":
            sys.exit(f"planted-faults: {package} does not pass its own run ({state}), so no fault can be judged")

    count = 0
    while mine:
        group = mine.pop(0)
        count += 1
        state, failed = planted(group, logs / f"run-{count}.log")
        new = failed - before[group[0].package]
        if len(group) == 1:
            answer = state if state != "ran" else "CAUGHT" if new else "MISSED"
            tell(group[0], answer, new)
        elif state != "ran":
            print(f"{state}: {len(group)} planted together, so each goes alone", flush=True)
            mine += [[fault] for fault in group]
        else:
            for fault, answer, tests in judge_group(group, new):
                if answer:
                    tell(fault, answer, tests)
                else:
                    mine.append([fault])
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as sink:
            sink.write("| Fault | Answer | Tests |\n|---|---|---|\n")
            for fault, answer, tests in answers:
                cell = fault.name.replace("|", "\\|")
                sink.write(f"| `{cell}` | {answer} | {', '.join(tests[:4])} |\n")
    if subprocess.run(["git", "diff", "--quiet", "--", "."], cwd=ROOT).returncode:
        sys.exit("planted-faults: a file was not put back")


if __name__ == "__main__":
    main()

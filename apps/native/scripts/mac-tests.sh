#!/usr/bin/env bash
# Every test of both crates (locust-core and locust-native) on the Mac, in the release profile.
#
#   bash scripts/mac-tests.sh       # from anywhere: it works in apps/native
#
# The window crate and its 8,000 tests in one compiler process need 15 to 17 GB, and GitHub's Mac has 7: it spent 131
# minutes compiling that one program on 26 Dec 2026, and on 27 Dec the job's three hours ended before it was built. So
# the core's tests are built first, then the window through the tests that start it, then the window's own tests in
# parts (scripts/window-tests-in-parts.py: every test in exactly one part), as scripts/linux-tests.sh does. The window
# crate alone is built without optimisation (core and Rune keep theirs, and the job builds the shipping app fully
# optimised before this): measured on GitHub's Mac, four such parts took 76 minutes in all, with at most 4 GB in the
# compiler. MAC_TESTS_OPT=3 builds the window's tests as the release does.
# The tests that listen to a live line (voice_hw::rtc) need the machine to keep up with real time, so they run by
# themselves, one at a time, after the rest of their program. GitHub's own Mac wakes about 100 ms late (measured 27 Dec
# 2026): what cannot be judged there is listed at the end as NOT JUDGED.
# Every program runs even when one before it failed, so one run names every failure.
set -euo pipefail

cd "$(dirname "$0")/.."
parts=${MAC_TESTS_PARTS:-4}
features=(--release --features locust-native/tooling
  --config "profile.release.package.locust-native.opt-level=${MAC_TESTS_OPT:-0}")
export CARGO_INCREMENTAL=0
kept="$(mktemp -d)"
trap 'rm -rf "$kept"' EXIT
rest=(--workspace "${features[@]}" --lib --bin locust --test '*')

cargo test --workspace "${features[@]}" --no-run --lib
cargo test "${rest[@]}" --no-run
python3 scripts/window-tests-in-parts.py "$parts" "$kept/out" "${features[@]}"

for program in "$kept"/out/*; do
  python3 scripts/isolated-test-runner.py "$program" --list --format terse
done | sed -n 's/: test$//p' | sort > "$kept/all"
twice="$(uniq -d "$kept/all")"
if [ -n "$twice" ]; then
  printf 'mac-tests: in two parts of the window tests:\n%s\n' "$twice"
  exit 1
fi
echo "mac-tests: $(wc -l < "$kept/all" | tr -d ' ') window tests in $parts parts"

status=0
cargo test "${rest[@]}" --no-fail-fast || status=$?
cargo test --workspace "${features[@]}" --doc || status=$?
for program in "$kept"/out/*; do
  echo "mac-tests: running $(basename "$program")"
  python3 scripts/isolated-test-runner.py "$program" --skip voice_hw::rtc:: || status=$?
  python3 scripts/isolated-test-runner.py "$program" voice_hw::rtc:: --test-threads 1 --nocapture > "$kept/voice" || status=$?
  cat "$kept/voice"
  grep '^NOT JUDGED' "$kept/voice" >> "$kept/not-judged" || true
done
if [ -s "$kept/not-judged" ]; then
  echo "mac-tests: this Mac could not judge these; the gate on a Mac that keeps time does:"
  cat "$kept/not-judged"
fi
if [ "$status" -ne 0 ]; then
  echo "mac-tests: FAILED (exit $status); the tests' names are under failures: above"
  exit "$status"
fi
echo "mac-tests: every test passed"

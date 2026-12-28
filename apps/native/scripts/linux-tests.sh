#!/usr/bin/env bash
# Every test of both crates (locust-core and locust-native) on Linux, except the ones parity/linux-not-yet.txt names.
#
#   bash scripts/linux-tests.sh       # from anywhere: it works in apps/native
#
# Fails if any test not on the list fails, or if a name on the list is no longer a test (a renamed or removed test
# leaves the list with it). A listed test is not run at all, so one that passes again is not reported: take it off the
# list when it is fixed (notes/LINUX-NOTES.md says how each was found). The list may only shrink.
#
# Plain `cargo test` (libtest), as the mac job runs it: one process per test binary, each through
# scripts/isolated-test-runner.py (.cargo/config.toml). The CI job (native.yml, linux-tests) runs this on ubuntu-24.04
# with libasound2-dev, libxkbcommon-dev and sqlite3 installed.
set -euo pipefail

cd "$(dirname "$0")/.."
list=parity/linux-not-yet.txt

# The session_import tests build a Cursor store with the sqlite3 program (GitHub's image has it; a bare container may
# not). Say so now, not as three failures ten minutes in.
if ! command -v sqlite3 > /dev/null; then
  echo "linux-tests: the sqlite3 program is needed (session_import tests): apt-get install sqlite3"
  exit 1
fi

# A Claude config folder set in the shell that runs this is not the tests': the isolated runner replaces HOME but
# passes CLAUDE_CONFIG_DIR through, and live2_claude_account_tests then sees it (notes/LINUX-NOTES.md).
unset CLAUDE_CONFIG_DIR

names=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line%%#*}"
  line="${line#"${line%%[![:space:]]*}"}"
  line="${line%"${line##*[![:space:]]}"}"
  [ -n "$line" ] && names+=("$line")
done < "$list"
echo "linux-tests: $list names ${#names[@]} tests, which are not run"

# GitHub ends a job at its own limit, and when the machine has stopped answering it keeps no log, so nobody learns which
# test it was (26 Dec). End it here first, while its name can still be written: at LINUX_TESTS_MINUTES after this script
# began, or when the machine is nearly out of memory. Every five minutes the memory and disk left go in the log.
watch_the_machine() {
  # A failed look (a program that ended meanwhile, a pipe closed early) must not end the watch.
  set +e +u +o pipefail
  local limit=$(( ${LINUX_TESTS_MINUTES:-50} * 60 )) low=${LINUX_TESTS_LOW_MB:-700} said=0 free why biggest
  while sleep 10; do
    free=$(awk '/^MemAvailable/ { print int($2 / 1024) }' /proc/meminfo)
    why=""
    [ "$SECONDS" -ge "$limit" ] && why="$((SECONDS / 60)) minutes have passed"
    [ "$free" -lt "$low" ] && why="only $free MB of memory is left"
    if [ -n "$why" ]; then
      echo "linux-tests: $why. The largest programs (KB, id, age, command):"
      ps -eo rss,pid,etime,args --sort=-rss | head -12 | cut -c1-200
      # The test program itself: what it had printed names the tests still running ("running for over 60 seconds").
      biggest=$(ps -eo rss=,pid=,args= --sort=-rss | awk '$3 ~ /\/(out|deps)\/locust_(core|native)-/ { print $2; exit }')
      if [ -n "$biggest" ]; then
        for task in /proc/"$biggest"/task/*; do echo "  thread: $(cat "$task/comm" 2> /dev/null) $(cat "$task/wchan" 2> /dev/null)"; done | sort | uniq -c
        kill -KILL "$biggest"
        echo "linux-tests: STOPPED the test program above"
      else
        echo "linux-tests: no test program is running yet, nothing was stopped"
      fi
      sleep 30
    elif [ $((SECONDS / 300)) -gt "$said" ]; then
      said=$((SECONDS / 300))
      echo "linux-tests: $((SECONDS / 60)) minutes, $free MB of memory and $(df -m --output=avail . | tail -1 | tr -d ' ') MB of disk left"
    fi
  done
}
watch_the_machine &
watcher=$!
trap 'kill "$watcher" 2> /dev/null || true' EXIT

# Tests build the window with its test tooling (the `tooling` feature, round 32).
# Without the line tables Cargo.toml gives our two crates' tests: they cost the window's compile 3 to 5 GB, and only a
# backtrace reads them. A failed test names its file and line either way.
features=(--features locust-native/tooling
  --config profile.test.package.locust-native.debug=false --config profile.test.package.locust-core.debug=false)
# One large program at a time: the core's tests, then the window through the tests that start it, then the window's own
# tests. All three at once were more than GitHub's machine has (26 Dec), and the window's own tests need 15 to 17 GB by
# themselves (27 Dec), so those are built in parts (scripts/window-tests-in-parts.py: every test in exactly one part, 8 to 10 GB each).
# Nothing here is built twice, so nothing is kept for a next build.
export CARGO_INCREMENTAL=0
# Each row out of sight is drawn the short way and the long way, and a difference fails the test that drew it (rune's
# paint/unseen.rs). The Mac job's release build draws them the short way only, as the app does.
export RUNE_UNSEEN_ROAD=check
parts=${LINUX_TESTS_PARTS:-3}
kept="$(mktemp -d)"
programs="$kept/out" # the watch above knows a test program by this folder's name and the file's
rest=(--workspace "${features[@]}" --lib --bin locust --test '*')
cargo test --workspace "${features[@]}" --no-run --lib
cargo test "${rest[@]}" --no-run
python3 scripts/window-tests-in-parts.py "$parts" "$programs" "${features[@]}"

# Every name on the list must still be a test.
all="$(mktemp)"
trap 'rm -rf "$all" "$kept"; kill "$watcher" 2> /dev/null || true' EXIT
for program in "$programs"/*; do
  python3 scripts/isolated-test-runner.py "$program" --list --format terse
done | sed -n 's/: test$//p' | sort > "$all"
twice="$(uniq -d "$all")"
if [ -n "$twice" ]; then
  printf 'linux-tests: in two parts of the window tests:\n%s\n' "$twice"
  exit 1
fi
echo "linux-tests: $(wc -l < "$all" | tr -d ' ') window tests in $parts parts"
cargo test "${rest[@]}" -q -- --list --format terse 2> /dev/null | sed -n 's/: test$//p' >> "$all"
if [ ! -s "$all" ]; then
  echo "linux-tests: the programs listed no tests"
  exit 1
fi
missing=0
for name in "${names[@]}"; do
  if ! grep -qxF -- "$name" "$all"; then
    echo "linux-tests: $list names \"$name\", which is no longer a test: take it off the list"
    missing=1
  fi
done
[ "$missing" -eq 0 ] || exit 1
echo "linux-tests: every listed name is a test ($(wc -l < "$all" | tr -d ' ') tests in all)"

skips=()
for name in "${names[@]}"; do
  skips+=(--skip "$name")
done

# --exact makes each --skip match one whole test name, not every name containing it.
set +e
status=0
cargo test "${rest[@]}" --no-fail-fast -- --exact "${skips[@]}" || status=$?
cargo test --workspace "${features[@]}" --doc || status=$?
for program in "$programs"/*; do
  echo "linux-tests: running $(basename "$program")"
  python3 scripts/isolated-test-runner.py "$program" --exact "${skips[@]}" || status=$?
done
set -e
kill "$watcher" 2> /dev/null || true
if [ "$status" -ne 0 ]; then
  echo "linux-tests: FAILED: a test not on $list failed (exit $status); its name is under failures: above"
  exit "$status"
fi
echo "linux-tests: every test not on $list passed (${#names[@]} listed, not run)"

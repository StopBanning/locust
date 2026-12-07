#!/bin/bash
# Where the window's first seconds go (round 33, Colin's ask 49): runs a tooling build with `--startup-times` and prints
# its line each time (src/startup_times.rs says what each time is).
#
#   scripts/startup-times.sh <locust-native binary built with --features tooling> [real|empty|seeded] [runs]
#
# real (the default): the data folder this computer's Locust uses, nothing set. Quit Locust first: one Locust runs per
#   data folder. Nothing is written but what any launch writes.
# empty, seeded: a new data folder and HOME under a temporary folder, removed afterwards; seeded is filled by
#   startup-times-seed.py. On Linux with no display the window opens in Xvfb (xvfb-run).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="${1:?usage: startup-times.sh <binary> [real|empty|seeded] [runs]}"
MODE="${2:-real}"
RUNS="${3:-3}"
[[ -x "$BIN" ]] || { echo "$BIN is not a program" >&2; exit 2; }
case "$MODE" in real|empty|seeded) ;; *) echo "the mode is real, empty or seeded" >&2; exit 2 ;; esac

run=("$BIN" --startup-times)
if [[ "$(uname -s)" == Linux && -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" ]]; then
  run=(xvfb-run -a -s "-screen 0 1600x1000x24" "${run[@]}")
fi

TEMP=""
cleanup() {
  [[ -n "$TEMP" ]] || return 0
  # The window starts Locust's shared engine for the data folder it opens; one made for this run goes with it.
  for pid in $(pgrep -f -- "--engine" || true); do
    if tr '\0' '\n' < "/proc/$pid/environ" 2>/dev/null | grep -qxF "LOCUST_NATIVE_DATA=$TEMP/data" \
      || ps eww -o command= -p "$pid" 2>/dev/null | grep -qF "LOCUST_NATIVE_DATA=$TEMP/data"; then
      kill "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$TEMP"
}
trap cleanup EXIT

if [[ "$MODE" != real ]]; then
  TEMP="$(mktemp -d "${TMPDIR:-/tmp}/locust-startup-times.XXXXXX")"
  mkdir -p "$TEMP/home"
  if [[ "$MODE" == seeded ]]; then
    python3 "$HERE/startup-times-seed.py" "$TEMP/data" >&2
  else
    mkdir -p "$TEMP/data"
  fi
  export LOCUST_NATIVE_DATA="$TEMP/data" HOME="$TEMP/home"
fi

for _ in $(seq 1 "$RUNS"); do
  "${run[@]}" 2>/dev/null | grep '^locust-startup-times ' || echo "locust-startup-times: no line (the run failed)" >&2
done

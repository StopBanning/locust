#!/bin/bash
# How long a switch takes to draw (round 34, Colin's ask 30): runs a tooling build with `--bench-switch` and prints its
# line each time (src/switch_times.rs says what each time is).
#
#   scripts/switch-times.sh <locust-native binary built with --features tooling> [real|seeded] [runs] [-- extra flags]
#
# real (the default): the data folder this computer's Locust uses, nothing set. Quit Locust first: one Locust runs per
#   data folder. The window opens two of your own conversations (the smallest and the largest listed and not warmed,
#   or the two named by `-- --switch-short <id> --switch-long <id>`) and writes only what opening them writes.
# seeded: a new data folder and HOME under a temporary folder, removed afterwards, filled by switch-times-seed.py with
#   a big history and `mission_switch_short` / `mission_switch_long`. On Linux with no display the window opens in
#   Xvfb (xvfb-run).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="${1:?usage: switch-times.sh <binary> [real|seeded] [runs] [-- extra flags]}"
MODE="${2:-real}"
RUNS="${3:-3}"
shift $(( $# < 3 ? $# : 3 ))
[[ "${1:-}" == "--" ]] && shift
EXTRA=("$@")
[[ -x "$BIN" ]] || { echo "$BIN is not a program" >&2; exit 2; }
case "$MODE" in real|seeded) ;; *) echo "the mode is real or seeded" >&2; exit 2 ;; esac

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

if [[ "$MODE" == seeded ]]; then
  TEMP="$(mktemp -d "${TMPDIR:-/tmp}/locust-switch-times.XXXXXX")"
  mkdir -p "$TEMP/home"
  python3 "$HERE/switch-times-seed.py" "$TEMP/data" >&2
  export LOCUST_NATIVE_DATA="$TEMP/data" HOME="$TEMP/home"
  [[ ${#EXTRA[@]} -gt 0 ]] || EXTRA=(--switch-short mission_switch_short --switch-long mission_switch_long)
fi

run=("$BIN" --bench-switch "${EXTRA[@]}")
if [[ "$(uname -s)" == Linux && -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" ]]; then
  run=(xvfb-run -a -s "-screen 0 1600x1000x24" "${run[@]}")
fi

for _ in $(seq 1 "$RUNS"); do
  "${run[@]}" 2>/dev/null | grep '^locust-switch-times ' || echo "locust-switch-times: no line (the run failed)" >&2
done

#!/bin/sh
# The build that ships carries only the product (round 32): given the binary `cargo build --release` made, checks that
# it refuses every test tooling flag (exit 2, "<flag> is test tooling") before any window or engine, and that none of
# the named scenes' names is in it. A binary built with `--features tooling`, or by `cargo test`, fails this.
#
#   scripts/product-check.sh "$CARGO_TARGET_DIR/release/locust-native"
#
# Each run has the empty HOME and data folders of scripts/isolated-test-runner.py, and ends in `--list-scenes`, so a
# tooling build only lists its scenes and exits: nothing is drawn and no real data is read.
set -eu
cd "$(dirname "$0")/.."
bin=${1:?usage: scripts/product-check.sh <locust-native from cargo build --release>}
[ -x "$bin" ] || { echo "product-check: no binary at $bin" >&2; exit 1; }

fail=0
for flag in --scene --list-scenes --snap --tree --strip --script --video --out --bench --bench-headless --bench-seconds; do
    set +e
    said=$(python3 scripts/isolated-test-runner.py "$bin" "$flag" product-check --list-scenes 2>&1 </dev/null)
    code=$?
    set -e
    if [ "$code" -ne 2 ] || ! printf '%s\n' "$said" | grep -q -- "^$flag is test tooling"; then
        echo "product-check: $flag was not refused (exit $code): this binary has the test tooling" >&2
        fail=1
    fi
done
# Names only the scene table holds (main.rs SCENES).
for name in thread-decision-light settings-reference-general context-menu-auto-light; do
    if grep -aqF -- "$name" "$bin"; then
        echo "product-check: the scene name $name is in the binary: it carries the scene table" >&2
        fail=1
    fi
done
[ "$fail" -eq 0 ] && echo "product-check: $bin refuses the test tooling and carries no scenes"
exit "$fail"

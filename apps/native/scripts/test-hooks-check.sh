#!/bin/sh
# No build that ships has core's test hooks (round 32). `cargo test` builds the window with locust-core's `test-hooks`
# on, because the window's dev-dependency asks for it (Cargo.toml), and a binary built in that same cargo run has them
# too. So:
#   1. the window's own (non-dev) dependencies must leave `test-hooks` off, which `cargo tree` reads without building;
#   2. with `--compile`, also checks that the window refuses to compile with the hooks on and its tooling off (the
#      assertion at the top of src/ui/scenes.rs): what a plain `cargo test`, without `--features tooling`, would build;
#      and that it compiles with both on, as `cargo test --features locust-native/tooling` builds it.
#      A build with the tooling on refuses to start as the product (scripts/product-check.sh), so a test build is
#      never mistaken for one.
#
#   scripts/test-hooks-check.sh [--compile]
set -eu
cd "$(dirname "$0")/.."
fail=0
if cargo tree -p locust-native -e normal,build,features -i locust-core --target all | grep -q 'feature "test-hooks"'; then
    echo "test-hooks-check: the window's own dependencies turn on locust-core's test-hooks: every build has them" >&2
    fail=1
fi
if [ "${1:-}" = "--compile" ]; then
    set +e
    said=$(cargo check -p locust-native --bin locust-native --features locust-core/test-hooks --message-format short 2>&1)
    code=$?
    set -e
    if [ "$code" -eq 0 ] || ! printf '%s\n' "$said" | grep -q "core's test hooks"; then
        echo "test-hooks-check: the window compiled with core's test hooks and without its tooling (exit $code)" >&2
        fail=1
    fi
    if ! cargo check -p locust-native --bin locust-native --features locust-core/test-hooks,tooling --message-format short; then
        echo "test-hooks-check: the window did not compile with core's test hooks and its tooling, as tests build it" >&2
        fail=1
    fi
fi
[ "$fail" -eq 0 ] && echo "test-hooks-check: no build without the tooling has core's test hooks"
exit "$fail"

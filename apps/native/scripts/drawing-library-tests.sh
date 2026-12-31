#!/usr/bin/env bash
# The tests of the drawing library this repository keeps in vendor/rune. The app's own test runs never build them.
# Used by .github/workflows/native.yml (drawing-library). About 9 minutes on a GitHub Linux machine.
#
# Not run: the library's inner tests (cargo test --lib), whose compile takes more memory than a GitHub machine has, and
# the kit's tests that need two helpers which were never vendored.
set -euo pipefail
cd "$(dirname "$0")/../../../vendor/rune"

SKIP=()
if [ "$(uname)" = Linux ]; then
  # Recorded on a Mac: the last digits of its arithmetic, one step of a colour on its GPU, its emoji font, its allocations.
  for name in animated_retarget_golden srgb_blend_matches_css_and_core_animation_glow_reference \
    a_headless_run_follows_a_live_switch link_boxes_match_drawn_glyphs_beside_emoji_and_in_centred_lines \
    disabled_trace_hooks_neither_format_nor_allocate; do SKIP+=(--skip "$name"); done
fi

# The kit is no member of the library's workspace. Its two files are put back however this ends.
KEEP=$(mktemp -d)
cp Cargo.toml Cargo.lock "$KEEP/"
cp crates/rune-kit/Cargo.toml "$KEEP/kit.toml"
put_back() {
  cp "$KEEP/Cargo.toml" "$KEEP/Cargo.lock" .
  cp "$KEEP/kit.toml" crates/rune-kit/Cargo.toml
  rm -rf "$KEEP"
}
trap put_back EXIT

STATUS=0
cargo test -p procwatch --no-fail-fast || STATUS=1
cargo test -p rune-motion --no-fail-fast -- ${SKIP[@]+"${SKIP[@]}"} || STATUS=1

TESTS=()
for file in crates/rune/tests/*.rs; do
  name=$(basename "$file" .rs)
  [ "$name" = macos_overlay_cursor ] || TESTS+=(--test "$name")
done
cargo test -p rune --no-fail-fast "${TESTS[@]}" -- ${SKIP[@]+"${SKIP[@]}"} || STATUS=1

python3 - <<'PY'
import pathlib
top = pathlib.Path("Cargo.toml")
text = top.read_text()
line = '    "crates/rune-taffy",\n'
assert text.count(line) == 1
top.write_text(text.replace(line, line + '    "crates/rune-kit",\n    "crates/rune-mermaid",\n'))
kit = pathlib.Path("crates/rune-kit/Cargo.toml")
kit.write_text("".join(l for l in kit.read_text().splitlines(True) if not l.startswith(("rune-ref = ", "rune-theme-opencode = "))))
PY
TESTS=()
for file in crates/rune-kit/tests/*.rs; do
  grep -q 'rune_ref\|rune_theme_opencode\|themes/' "$file" || TESTS+=(--test "$(basename "$file" .rs)")
done
cargo test -p rune-mermaid --no-fail-fast || STATUS=1
cargo test -p rune-kit --features markdown,mermaid,test-mermaid-cache --no-fail-fast "${TESTS[@]}" || STATUS=1
exit $STATUS

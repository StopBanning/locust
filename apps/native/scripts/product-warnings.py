#!/usr/bin/env python3
"""The build that ships has no warnings outside the files listed here (round 32, Track B piece 2).

Reads cargo's output on stdin, or from the file named, and fails when a warning names any other file, or names a
listed file more often than its count. Cargo replays a crate's warnings when it is already built, so this reads the
same output however warm the target is.

    cargo build --release -p locust-native --message-format=short 2>&1 | python3 scripts/product-warnings.py

The files listed are the round's keep-clear files, which other lanes own, and two whose warnings need a change in
one of those files or a decision. Lower a count, or drop a line, when its file loses a warning; never raise one.
"""
import re
import sys

LEFT = {
    # Keep-clear (dot job 85 and the Locust chat's lanes): their owners clear these.
    "src/keychain_note.rs": 10,
    "src/look/type_.rs": 5,
    "src/look/shape.rs": 3,
    "src/look/controls.rs": 1,
    "src/ui/sidebar.rs": 7,
    "src/ui/settings_panel.rs": 3,
    "src/ui/reply_actions.rs": 1,
    "src/ui/activity_drawers.rs": 1,
    "src/ui/app_state.rs": 1,
    "vendor/rune/crates/rune/src/popup_menu/mod.rs": 2,
    "vendor/rune/crates/rune/src/tooling/perf_warn/commits.rs": 1,  # the release build only
    # BotSnapshot's `blinking` and `hovered` are set by home_panel.rs and settings_panel.rs (keep-clear);
    # BuddySnapshot's `plush` and `hovered` are carried to a drawing that reads neither (a decision, not dead code).
    "src/look/bot_stage.rs": 2,
    # bot_face_with_look's `name`: settings_panel.rs (keep-clear) passes it.
    "src/look/faces.rs": 1,
}

# `--message-format=short`: "path:line:col: warning: ..."; the default format: "warning: ..." then "  --> path:line:col".
SHORT = re.compile(r"^(?P<path>[^\s:][^:]*):\d+:\d+: warning: (?P<what>.*)$")
LONG_HEAD = re.compile(r"^warning: (?P<what>.*)$")
LONG_AT = re.compile(r"^\s*--> (?P<path>[^:]+):\d+:\d+$")
# Cargo's own tally ("warning: `rune` (lib) generated 2 warnings") names no file.
TALLY = re.compile(r"^warning: `[^`]+` \(.*\) generated \d+ warnings?")


def warnings(lines):
    """(path, what) for each warning that names a file."""
    pending = None
    for line in lines:
        line = line.rstrip("\n")
        if line.startswith("error") or TALLY.match(line):
            pending = None
            continue
        short = SHORT.match(line)
        if short:
            yield short["path"], short["what"]
            pending = None
            continue
        head = LONG_HEAD.match(line)
        if head:
            pending = head["what"]
            continue
        at = LONG_AT.match(line)
        if at and pending is not None:
            yield at["path"], pending
            pending = None


def listed(path):
    for name in LEFT:
        if path == name or path.endswith("/" + name):
            return name
    return None


def main():
    source = open(sys.argv[1], encoding="utf-8", errors="replace") if len(sys.argv) > 1 else sys.stdin
    lines = source.readlines()
    if any(line.startswith(("error:", "error[")) for line in lines):
        print("product-warnings: the build failed, so its warnings are not all known", file=sys.stderr)
        return 1
    seen = {}
    outside = []
    for path, what in warnings(lines):
        name = listed(path)
        if name is None:
            outside.append(f"{path}: {what}")
        else:
            seen[name] = seen.get(name, 0) + 1
    over = [f"{name}: {count} warnings, {LEFT[name]} allowed" for name, count in sorted(seen.items()) if count > LEFT[name]]
    for line in outside:
        print(f"product-warnings: {line}", file=sys.stderr)
    for line in over:
        print(f"product-warnings: {line}", file=sys.stderr)
    if outside or over:
        print(f"product-warnings: {len(outside)} warnings outside the listed files, {len(over)} files over their count",
              file=sys.stderr)
        return 1
    print(f"product-warnings: none outside the listed files ({sum(seen.values())} left in them)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

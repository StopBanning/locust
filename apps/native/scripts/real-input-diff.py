#!/usr/bin/env python3
# /// script
# dependencies = ["pillow"]
# ///
"""Compare cold-open text runs. Run with uv run scripts/real-input-diff.py CAPTURES REPORT_DIR."""

import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
import re

from PIL import Image

MOMENTS = [f"{conversation}-{stage}" for conversation in range(1, 4)
           for stage in ("streaming", "tool", "finished")]
RGB = re.compile(r"rgba?\(\s*(\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)")


@dataclass
class Run:
    text: str
    kind: str
    rect: list
    color: str | None


def color(value):
    if value is None:
        return None
    match = RGB.fullmatch(value)
    if match:
        channels = [int(part) for part in match.groups()[:3]]
        alpha = match[4]
        if alpha is not None and float(alpha) != 1:
            channels.append(round(float(alpha) * 255))
        return "#" + "".join(f"{channel:02x}" for channel in channels)
    return value.lower().removesuffix("ff") if len(value) == 9 else value.lower()


def runs(path, rust):
    tree = json.loads(path.read_text(encoding="utf-8"))
    width, height = tree["viewport"]
    by_path = {element.get("path"): element for element in tree["elements"]} if rust else {}
    result = []
    for element in tree["elements"]:
        text = " ".join((element.get("text") or "").split())
        rect = element.get("rect")
        if not text or not rect or element.get("opacity", 1) < 0.05 or element.get("exiting"):
            continue
        x, y, w, h = element.get("visible", rect)
        if w <= 0 or h <= 0 or x >= width or y >= height or x + w <= 0 or y + h <= 0:
            continue
        kind = element.get("kind", "text")
        if rust:
            path = element.get("path", "")
            ancestor_keys = []
            while path:
                key = by_path.get(path, {}).get("key")
                if key:
                    ancestor_keys.append(key)
                path = path.rpartition("/")[0]
            if any(key == "quiet-turn-row" for key in ancestor_keys):
                kind = "quiet line"
            elif "live-step-time" in ancestor_keys:
                kind = "live clock"
            elif "live-step-label" in ancestor_keys:
                kind = "live status"
            elif any(key.startswith("fold-words/") for key in ancestor_keys):
                kind = "activity summary"
            elif any(key.startswith("thread-header-") for key in ancestor_keys):
                kind = "thread header"
            elif "composer-status" in ancestor_keys:
                kind = "composer status"
            elif "messages" in ancestor_keys:
                kind = "thread text"
            elif any("rail" in key for key in ancestor_keys):
                kind = "sidebar text"
        result.append(Run(text, kind, rect, color(element.get("color"))))
    return result


def compare(rust_runs, electron_runs):
    electron_by_text = defaultdict(list)
    for run in electron_runs:
        electron_by_text[run.text].append(run)

    def find_partner(rust, same_kind):
        options = electron_by_text.get(rust.text, [])
        candidates = [(index, run) for index, run in enumerate(options)
                      if not same_kind or run.kind == rust.kind]
        if candidates:
            index, _ = min(candidates, key=lambda candidate:
                           abs(candidate[1].rect[0] - rust.rect[0])
                           + abs(candidate[1].rect[1] - rust.rect[1]))
            return options.pop(index)
        return None

    # A second copy of the prompt in a header must not take the bubble's match.
    pending = []
    pairs = []
    for rust in rust_runs:
        electron = find_partner(rust, same_kind=True)
        if electron:
            pairs.append((rust, electron))
        else:
            pending.append(rust)
    pairs.extend((rust, find_partner(rust, same_kind=False)) for rust in pending)

    for rust, electron in pairs:
        if electron is None:
            signature = presence(rust, "Rust")
            yield signature, rust, None
            continue
        kind = rust.kind if rust.kind != "text" else electron.kind
        for name, axis in (("dx", 0), ("width", 2)):
            delta = 4 * round((rust.rect[axis] - electron.rect[axis]) / 4)
            if delta:
                yield (kind, name, f"{delta:+d} px"), rust, electron
        if rust.color and electron.color and rust.color != electron.color:
            yield (kind, "colour", f"{rust.color} / {electron.color}"), rust, electron
    for options in electron_by_text.values():
        for electron in options:
            yield presence(electron, "Electron"), None, electron


def presence(run, side):
    # Composer states are fixed labels and distinguish independent state differences.
    value = f"{side} only"
    if run.kind == "composer status":
        value += f" ({run.text})"
    return run.kind, "presence", value


def crop(png, run):
    if run is None:
        return None
    with Image.open(png) as source:
        x, y, width, height = run.rect
        left, top = max(0, int(x) - 6), max(0, int(y) - 6)
        right = min(source.width, max(left + 1, round(x + width) + 6))
        bottom = min(source.height, max(top + 1, round(y + height) + 6))
        return source.convert("RGB").crop((left, top, right, bottom))


def witness_picture(case, rust, electron, destination):
    pair = [crop(case / "rust.png", rust), crop(case / "electron/replay.png", electron)]
    width = max(image.width for image in pair if image is not None)
    height = max(image.height for image in pair if image is not None)
    picture = Image.new("RGB", (2 * width + 6, height), "#202126")
    for index, image in enumerate(pair):
        if image is not None:
            picture.paste(image, (index * (width + 6), 0))
    picture.save(destination)


def escape(value):
    return value.replace("|", "\\|").replace("<", "&lt;").replace(">", "&gt;")


def report(captures, destination, scrubbed):
    destination.mkdir(parents=True, exist_ok=True)
    crops = destination / "crops"
    crops.mkdir(exist_ok=True)
    signatures = defaultdict(dict)
    clock_observations = []
    for moment in MOMENTS:
        case = captures / moment
        rust_runs = runs(case / "rust.json", True)
        electron_runs = runs(case / "electron/replay.json", False)
        if not rust_runs or not electron_runs:
            raise ValueError(f"{moment} has an empty text capture")
        excluded = {"live clock", "quiet line"}
        for side, group in (("Rust", rust_runs), ("Electron", electron_runs)):
            values = [run.text for run in group if run.kind in excluded]
            if values:
                clock_observations.append(f"- {moment}, {side} — " + ", ".join(escape(value) for value in values))
        for signature, rust, electron in compare(
            [run for run in rust_runs if run.kind not in excluded],
            [run for run in electron_runs if run.kind not in excluded],
        ):
            signatures[signature].setdefault(moment, (rust, electron))
    lines = [
        "# Real-input text comparison", "",
        f"**{len(signatures)} distinct signatures across {len(MOMENTS)} moments.**", "",
        "Each of three conversations was cut during streaming, during an open tool, and after completion. "
        "The replay timestamp is five seconds after the cut record. Electron uses referee commit `3f8b2e0b2`.", "",
        "Rust deltas are relative to Electron. Geometry is rounded to 4 px and compares Rust layout rectangles "
        "with Chromium text ranges. Crops show Rust on the left and Electron on the right. "
        "Each row counts distinct moments.", "",
        "The comparison opens scrubbed ledger prefixes. Rust's elapsed and quiet text still read the host clock. "
        "Electron uses fixture answers for non-history IPC, including its roster and workspace label. The matcher groups exact normalized text runs. "
        "A presence row can reflect different text segmentation or a different visible part of the thread. "
        "Thread headers and sidebar text also reflect the fixture context.", "",
        "| Kind | Property | Difference | Moments | Shortest witness | Example text |",
        "| --- | --- | --- | ---: | --- | --- |",
    ]
    def prefix_size(moment):
        return json.loads((scrubbed / moment / "moment.json").read_text())["k"]

    ranked = sorted(signatures.items(), key=lambda entry: (-len(entry[1]), entry[0]))
    for index, ((kind, prop, delta), witnesses) in enumerate(ranked, 1):
        moment = min(witnesses, key=lambda name: (prefix_size(name), name))
        rust, electron = witnesses[moment]
        name = f"{index:03}.png"
        witness_picture(captures / moment, rust, electron, crops / name)
        sample = escape((rust or electron).text[:100])
        lines.append(f"| {kind} | {prop} | {escape(delta)} | {len(witnesses)} | [{moment}](crops/{name}) | {sample} |")
    lines.extend(["", "## Clock observations excluded from signature counts", ""])
    lines.extend(clock_observations)
    (destination / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(signatures)} distinct signatures across {len(MOMENTS)} moments")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scrubbed", type=Path, default=Path.home() / "work/scratch/real-input/scrubbed")
    args = parser.parse_args()
    report(args.captures, args.destination, args.scrubbed)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Scrub a copied ledger, or prepare nine isolated cold-open replays from the copy."""

import argparse
from datetime import datetime
import json
from pathlib import Path
import re

SOURCE = Path("/Volumes/Files/work-scratch/speed-4-data").resolve()
OUTPUT = (Path.home() / "work/scratch/real-input/scrubbed").resolve()
# Preserve the typed ledger envelope and discriminator values used by readers.
STRUCTURAL = {
    "recordType", "type", "id", "missionId", "runId", "workspaceId", "occurredAt",
    "createdAt", "startedAt", "finishedAt", "runtimeThreadId", "itemId", "parentItemId",
    "requestedRouteId", "resolvedRouteId", "sourceAdapter", "runtime", "model",
    "resolvedModel", "runtimeTerminal", "mode", "sandbox", "effort", "account", "cliVersion", "operation",
    "itemType", "stepKind", "toolKind", "phase", "level", "runtimeEventType", "billing", "routineId",
}
ENUMS = {
    "status": {"pending", "in_progress", "completed", "failed", "running", "cancelled"},
    "priority": {"low", "medium", "high"},
    "kind": {"relay", "resume", "routine", "terminal", "side", "mcp", "carry-on", "check-fix",
             "quota-exhausted", "temporary-rate-limit", "authentication-failed", "safety-blocked",
             "process-failed", "protocol-mismatch", "unknown"},
}
ORDERED = re.compile(r"^\s{0,3}(?:>\s*)*(\d{1,9})(?=[.)]\s)")


def filler(text):
    def character(value):
        if value.isdecimal():
            return "8" if value != "8" else "9"
        if value.isalnum() or value.isidentifier():
            if value == "_":
                return value
            if value.isupper():
                return "Q" if value != "Q" else "Z"
            return "q" if value != "q" else "z"
        return value

    # Keep punctuation (including inline markdown), whitespace and ordered-list markers.
    lines = []
    for line in text.splitlines(keepends=True):
        marker = ORDERED.match(line)
        end = marker.end() if marker else 0
        lines.append(line[:end] + "".join(map(character, line[end:])))
    return "".join(lines)


def scrub(value, path=()):
    if isinstance(value, dict):
        return {key: scrub(child, (*path, key)) for key, child in value.items()}
    if isinstance(value, list):
        return [scrub(child, (*path, "[]")) for child in value]
    if not isinstance(value, str):
        return value
    key = path[-1]
    # Provider evidence can contain arbitrary objects with text under schema-like keys.
    if "raw" not in path and (
        (key in STRUCTURAL and "command" not in path)
        or value in ENUMS.get(key, ())
        or path in {("metadata", "startedBy", "from"), ("metadata", "startedBy", "of"),
                    ("metadata", "continuesFrom", "reason")}
        or (key == "name" and path == ("event", "payload", "name"))
    ):
        return value
    return filler(value)


def read(source):
    source = source.resolve(strict=True)
    if not source.is_relative_to(SOURCE) or source.suffix != ".jsonl":
        raise ValueError("input must be a JSONL file under speed-4-data")
    with source.open(encoding="utf-8") as stream:
        return [json.loads(line) for line in stream]


def write(destination, rows):
    destination = destination.resolve()
    if not destination.is_relative_to(OUTPUT) or destination.suffix != ".jsonl":
        raise ValueError("output must be a JSONL file under real-input/scrubbed")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("w", encoding="utf-8") as stream:
        for row in rows:
            stream.write(json.dumps(row, ensure_ascii=False) + "\n")


def cuts(rows):
    """Pick moments within the same run, with an open tool and a mid-stream append."""
    tool = None
    deltas = []
    best = []
    item = None
    for index, row in enumerate(rows, 1):
        event = row.get("event", {})
        kind = event.get("type")
        payload = event.get("payload", {})
        if kind == "run.started":
            tool, deltas, best, item = None, [], [], None
        elif kind == "tool.started" and tool is None and not payload.get("background"):
            tool = index
        elif kind == "message.delta" and not payload.get("final") and payload.get("text"):
            if item != payload.get("itemId"):
                deltas = []
            item = payload.get("itemId")
            deltas.append(index)
            if len(deltas) > len(best):
                best = deltas
        elif kind == "run.completed" and tool and len(best) >= 5:
            return {"streaming": best[len(best) // 2], "tool": tool, "finished": index}
        if kind != "message.delta" or payload.get("final"):
            deltas, item = [], None
    return {}


def prepare():
    candidates = []
    for source in sorted((SOURCE / "electron/mission-ledger").glob("*.jsonl")):
        rows = read(source)
        if not rows or rows[0]["metadata"].get("continuesFrom"):
            continue
        moments = cuts(rows)
        if moments:
            candidates.append((max(moments.values()), source, rows[0]["metadata"].get("runtime"), moments))
    if len(candidates) < 3:
        raise ValueError("the source copy has fewer than three eligible conversations")
    # Short prefixes are easier to reproduce, with one conversation per runtime where possible.
    ordered = sorted(candidates, key=lambda entry: entry[:2])
    selected = []
    runtimes = set()
    for entry in ordered:
        runtime = entry[2]
        if runtime not in runtimes:
            selected.append(entry)
            runtimes.add(runtime)
        if len(selected) == 3:
            break
    selected.extend(entry for entry in ordered if entry not in selected)
    for number, (_, source, _, moments) in enumerate(selected[:3], 1):
        rows = read(source)
        public = [scrub(row) for row in rows]
        write(OUTPUT / source.name, public)
        for stage, count in moments.items():
            root = OUTPUT / f"{number}-{stage}"
            ledger = root / "mission-ledger" / source.name
            write(ledger, public[:count])
            timestamp = datetime.fromisoformat(rows[count - 1]["occurredAt"])
            moment = {"id": source.stem, "k": count,
                      "now": round(timestamp.timestamp() * 1000) + 5000,
                      "live": stage != "finished"}
            (root / "moment.json").write_text(json.dumps(moment) + "\n", encoding="utf-8")
            print(f"{root.name}: {count} records")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, nargs="?")
    parser.add_argument("destination", type=Path, nargs="?")
    parser.add_argument("--prepare", action="store_true")
    arguments = parser.parse_args()
    if arguments.prepare and arguments.source is None:
        prepare()
    elif not arguments.prepare and arguments.source and arguments.destination:
        write(arguments.destination, map(scrub, read(arguments.source)))
    else:
        parser.error("provide source and destination, or --prepare")


if __name__ == "__main__":
    main()

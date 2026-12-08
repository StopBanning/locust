#!/usr/bin/env python3
"""A made-up data folder for `--bench-switch` (round 34, Colin's ask 30: "switching conversations, there's like a
hitching or loading"): a big history to switch around in, with one short and one long conversation to open.

    switch-times-seed.py <data-folder> [--conversations N] [--events N] [--long-events N]

Writes N conversations of N events into <data-folder>/mission-ledger (native's own) and as many again into
<data-folder>/electron/mission-ledger (Electron's, which native only reads), in the shape core/src/history_cache.rs's
tests write, each ending in run.completed. Into native's folder it also writes `mission_switch_short` (6 events) and
`mission_switch_long` (--long-events), first, so their files are older than the newest screenful: the window lists
them but does not warm them, and opening one is a cold open. Every word is made up. The folder must not exist yet, so
a real data folder is never written into.
"""
import argparse
import json
import os
import sys

SHORT = "mission_switch_short"
LONG = "mission_switch_long"


def at(index, step):
    minutes = index * 7 + step // 60
    return f"2026-11-{1 + (minutes // 1440) % 28:02d}T{(minutes // 60) % 24:02d}:{minutes % 60:02d}:{step % 60:02d}.000Z"


def conversation(mission, index, events, adapter):
    run = f"run_{mission}"
    yield {
        "schemaVersion": 27,
        "recordType": "mission.created",
        "metadata": {
            "missionId": mission,
            "runId": run,
            "prompt": f"Made-up question {index}: tidy the notes in folder {index % 9}",
            "runtime": "opencode",
            "model": "opencode/muse-spark-1.3-contributor-free",
            "requestedRouteId": "opencode",
            "resolvedRouteId": "opencode-account:default",
            "cliVersion": "test",
            "workspaceId": "ws_test",
            "sandbox": "read-only",
            "executionPolicyVersion": 1,
            "createdAt": at(index, 0),
        },
    }
    for seq in range(1, events + 1):
        if seq % 10 == 3:
            kind, payload = "tool.started", {"itemId": f"tool_{seq}", "name": "Bash", "arguments": {"command": f"ls notes/{seq}"}}
        elif seq % 10 == 4:
            kind, payload = "tool.completed", {"itemId": f"tool_{seq - 1}", "name": "Bash", "output": "a.md\nb.md\n" * 4, "exitCode": 0}
        else:
            kind, payload = "message.delta", {"itemId": f"answer_{index}_{seq // 10}", "operation": "append",
                                              "text": f"Made-up words, part {seq} of the answer. " * 3, "final": seq % 10 == 9}
        yield {
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "id": f"event_{mission}_{seq}",
                "runId": run,
                "missionId": mission,
                "sequence": seq,
                "occurredAt": at(index, seq),
                "sourceAdapter": "opencode",
                "type": kind,
                "payload": payload,
            },
        }
    yield {
        "schemaVersion": 27,
        "recordType": "mission.event",
        "event": {
            "id": f"event_{mission}_end",
            "runId": run,
            "missionId": mission,
            "sequence": events + 1,
            "occurredAt": at(index, events + 1),
            "sourceAdapter": "opencode",
            "type": "run.completed",
            "payload": {},
        },
    }


def write(ledger, mission, index, events, adapter):
    with open(os.path.join(ledger, f"{mission}.jsonl"), "w") as out:
        for record in conversation(mission, index, events, adapter):
            out.write(json.dumps(record, separators=(",", ":")) + "\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder")
    parser.add_argument("--conversations", type=int, default=300)
    parser.add_argument("--events", type=int, default=200)
    parser.add_argument("--long-events", type=int, default=8000)
    args = parser.parse_args()
    if os.path.exists(args.folder):
        sys.exit(f"{args.folder} is already there: give a new folder")
    native = os.path.join(args.folder, "mission-ledger")
    electron = os.path.join(args.folder, "electron", "mission-ledger")
    os.makedirs(native)
    os.makedirs(electron)
    write(native, SHORT, 0, 6, "native")
    write(native, LONG, 1, args.long_events, "native")
    for ledger, adapter in ((native, "native"), (electron, "electron")):
        for index in range(2, args.conversations + 2):
            write(ledger, f"mission_{adapter}_{index:04d}", index, args.events, adapter)
    print(f"{args.folder}: {args.conversations} conversations of {args.events} events in each ledger folder, "
          f"{SHORT} (6 events) and {LONG} ({args.long_events} events)")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""A made-up data folder for `--startup-times` (round 33, Colin's ask 49): conversations a launch has to list.

    startup-times-seed.py <data-folder> [--conversations N] [--events N]

Writes N conversations into <data-folder>/mission-ledger (native's own) and as many again into
<data-folder>/electron/mission-ledger (Electron's, which native only reads), each a mission.created and N events in
the shape core/src/history_cache.rs's tests write (write_mission, append_event), ending in run.completed. Every word is
made up. The folder must not exist yet, so a real data folder is never written into.
"""
import argparse
import json
import os
import sys


def at(index, step):
    minutes = index * 7 + step // 60
    return f"2026-11-{1 + (minutes // 1440) % 28:02d}T{(minutes // 60) % 24:02d}:{minutes % 60:02d}:{step % 60:02d}.000Z"


def conversation(index, events, adapter):
    mission = f"mission_{adapter}_{index:04d}"
    run = f"run_{adapter}_{index}"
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
            kind, payload = "message.delta", {"itemId": f"answer_{index}", "operation": "append",
                                              "text": f"Made-up words, part {seq} of the answer. " * 3, "final": False}
        yield {
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "id": f"event_{adapter}_{index}_{seq}",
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
            "id": f"event_{adapter}_{index}_end",
            "runId": run,
            "missionId": mission,
            "sequence": events + 1,
            "occurredAt": at(index, events + 1),
            "sourceAdapter": "opencode",
            "type": "run.completed",
            "payload": {},
        },
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder")
    parser.add_argument("--conversations", type=int, default=300)
    parser.add_argument("--events", type=int, default=200)
    args = parser.parse_args()
    if os.path.exists(args.folder):
        sys.exit(f"{args.folder} is already there: give a new folder")
    for ledger, adapter in ((os.path.join(args.folder, "mission-ledger"), "native"),
                            (os.path.join(args.folder, "electron", "mission-ledger"), "electron")):
        os.makedirs(ledger)
        for index in range(1, args.conversations + 1):
            records = conversation(index, args.events, adapter)
            with open(os.path.join(ledger, f"mission_{adapter}_{index:04d}.jsonl"), "w") as out:
                for record in records:
                    out.write(json.dumps(record, separators=(",", ":")) + "\n")
    print(f"{args.folder}: {args.conversations} conversations of {args.events} events in each ledger folder")


if __name__ == "__main__":
    main()

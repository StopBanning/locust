#!/usr/bin/env python3
# Never execute the purported remote shell; serve only the local protocol.
import json, sys
from pathlib import Path

root = Path(__file__).parent
args = sys.argv[1:]
assert args[:5] == ["codespace", "ssh", "-c", "owned-space", "--"], args
assert len(args) == 6 and "app-server" in args[5], args
assert "env -u GITHUB_TOKEN -u GH_TOKEN" in args[5], args
with (root / "protocol.jsonl").open("a") as out:
    out.write(json.dumps({"launch": True, "carried": (root / "carried-ready").exists()}) + "\n")

def emit(value):
    print(json.dumps(value), flush=True)

for line in sys.stdin:
    msg = json.loads(line)
    with (root / "protocol.jsonl").open("a") as out:
        out.write(json.dumps(msg) + "\n")
    method = msg.get("method")
    p = msg.get("params", {})
    if method == "initialized":
        continue
    if method == "initialize":
        answer = {}
    elif method == "thread/start":
        assert p["cwd"].startswith("/workspaces/.locust/t_"), p
        answer = {"thread": {"id": "fixture-thread"}}
    elif method == "thread/resume":
        assert p["cwd"].startswith("/workspaces/.locust/t_") and p["threadId"] == "fixture-thread", p
        answer = {"thread": {"id": "fixture-thread"}}
    elif method == "config/read":
        answer = {"config": {}}
    elif method == "thread/goal/get":
        answer = {"goal": None}
    elif method == "turn/start":
        emit({"id": msg["id"], "result": {"turn": {"id": "fixture-turn"}}})
        emit({"method": "turn/started", "params": {"threadId": "fixture-thread", "turn": {"id": "fixture-turn"}}})
        emit({"method": "item/completed", "params": {"threadId":"fixture-thread", "turnId":"fixture-turn", "item":{"id":"reply","type":"agentMessage","text":"Fixture made a change there."}}})
        emit({"method": "turn/completed", "params": {"threadId":"fixture-thread", "turn":{"id":"fixture-turn","status":"completed"}}})
        continue
    else:
        raise RuntimeError(method)
    emit({"id": msg["id"], "result": answer})

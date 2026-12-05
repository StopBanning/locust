#!/usr/bin/env python3
"""A running Claude Code turn that is handed a message while it works (codex-mission.test.ts on main, 'gives a running
Claude turn a message, records it mid-stream, and gives one id once').

Synthetic stream-json only: no Claude invocation, credentials or network. Reads the prompt from its open input, says
`system/init` for session-1, then keeps reading: every further user line it is given is appended to the file named by
its first argument, one JSON line each, as it arrives. It ends its turn with Electron's result ('Stopped at 100.') once
the gate file named by its second argument exists.
"""
import json, os, sys, threading, time

given_path, gate = sys.argv[1], sys.argv[2]


def send(v):
    print(json.dumps(v), flush=True)


prompt = sys.stdin.readline()
assert prompt and json.loads(prompt)["type"] == "user", prompt
send({"type": "system", "subtype": "init", "session_id": "session-1", "model": "claude-x", "tools": []})


def given():
    for line in sys.stdin:
        with open(given_path, "a", encoding="utf-8") as f:
            f.write(line if line.endswith("\n") else line + "\n")


threading.Thread(target=given, daemon=True).start()
while not os.path.exists(gate):
    time.sleep(0.02)
# A moment for a late line to be logged before the turn ends.
time.sleep(0.1)
send({"type": "result", "subtype": "success", "result": "Stopped at 100.", "session_id": "session-1", "is_error": False,
      "usage": {"input_tokens": 1, "output_tokens": 1}})

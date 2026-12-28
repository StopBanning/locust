#!/usr/bin/env python3
"""Local stand-in for the mounted standalone task. Only a synthetic profile,
local fixture files and (OpenCode 1) the existing loopback fixture are used."""
import json, pathlib, sys, time, runpy
# Arguments are controlled by the test, not provider output.
runtime, folder = sys.argv[1:3]
root = pathlib.Path(folder)
phase = (root / "phase").read_text().strip()
fixtures = pathlib.Path(__file__).resolve().parent
with (root / "launches").open("a") as log:
    log.write(phase + "\n")
if runtime == "opencode1":
    if phase == "fail":
        print("Made-up standalone launch failure", file=sys.stderr, flush=True)
        sys.exit(17)
    sys.argv = [str(fixtures / "m4-opencode-serve.py"), "serve",
                "begun-no-idle" if phase == "hold" else "success"]
    if phase == "hold":
        (root / "held").write_text("ready")
    runpy.run_path(sys.argv[0], run_name="__main__")
    sys.exit()
if runtime in ("kilo", "opencode2"):
    def send(value):
        print(json.dumps(dict(jsonrpc="2.0", **value)), flush=True)
    def answer(v, value):
        send(dict(id=v["id"], result=value))
    options = [dict(id="model", currentValue="made-up-model"),
               dict(id="mode", currentValue="ask")]
    prompt = None
    session = "fixture-session"
    for line in sys.stdin:
        v = json.loads(line)
        method = v.get("method")
        with (root / "methods").open("a") as log:
            log.write(json.dumps(dict(phase=phase, method=method,
                                      params=v.get("params"))) + "\n")
        if method == "initialize":
            answer(v, dict(protocolVersion=1, agentCapabilities=dict(loadSession=True)))
        elif method in ("session/new", "session/load"):
            if method == "session/load":
                assert (root / "session").exists() and v["params"]["sessionId"] == session
            else:
                (root / "session").write_text(session)
            answer(v, dict(sessionId=session, configOptions=list(options)))
        elif method == "session/set_config_option":
            for option in options:
                if option["id"] == v["params"]["configId"]:
                    option["currentValue"] = v["params"]["value"]
            answer(v, dict(configOptions=list(options)))
        elif method == "session/prompt":
            prompt = v
            if phase == "fail":
                print("Made-up standalone launch failure", file=sys.stderr, flush=True)
                sys.exit(17)
            if phase == "hold":
                (root / "held").write_text("ready")
                continue
            send(dict(method="session/update", params=dict(sessionId=session,
                update=dict(sessionUpdate="agent_message_chunk", content=dict(type="text", text="Standalone answer "+phase+".")))))
            answer(v, dict(stopReason="end_turn"))
        elif method == "session/cancel" and prompt is not None:
            answer(prompt, dict(stopReason="cancelled"))
        elif "id" in v:
            answer(v, {})
    sys.exit()
# Existing captured fixture protocols, with phase marker limiting which records
# are replayed; no executable or provider is called.
files = {"cursor":"cursor/read-only-partial.jsonl",
         "copilot":"copilot/plain-reply.jsonl",
         "antigravity":"agy/reads-a-file.jsonl",
         "muse":"muse/echo-provider-run.jsonl"}
rows = (fixtures / files[runtime]).read_text(encoding="utf-8-sig").splitlines()
if runtime in ("cursor", "antigravity"):
    sys.stdin.read()
if phase in ("hold", "fail"):
    print(rows[0], flush=True)
    if phase == "hold":
        (root / "held").write_text("ready")
        while True:
            time.sleep(0.05)
    print("Made-up standalone launch failure", file=sys.stderr, flush=True)
    sys.exit(17)
for row in rows:
    print(row, flush=True)

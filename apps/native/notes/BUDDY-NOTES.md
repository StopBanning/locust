# Locust Buddy, slice 1: lane notes

Plan: `docs/PLAN-2026-11-30-locust-buddy-slice-1.md` (on branch `docs/buddy-spec`). Spec:
`docs/SPEC-2026-11-30-locust-buddy.md`. Branch `exec/buddy-1`, from `stopbanning/exec/native-engine` ef00b1bb6.

## Task 0: the spikes (30 Nov 2026, Claude Code 2.1.322)

How: a temp project folder under `~/work/scratch/buddy-spikes/project` with its own `.claude/settings.json`
(project-level hooks, never the user-level file) carrying the plan's hook on all 11 events, a 20-line Python listener
on 127.0.0.1:47615 logging each post, and an interactive `claude` driven in a pseudo-terminal from Python (no tmux on
this Mac). Every `claude` ran under `env -i` with only HOME, USER, PATH, LANG, TERM and SHELL, so nothing from the
desktop app's session leaked in, and with `--no-chrome --permission-mode default --model haiku`. The only thing read
under `~/.claude` was the modified time of the transcript file each hook names (a stat, never its contents).

The hook form `{"type": "command", "command": "/bin/sh", "args": ["-c", "..."]}` works: Claude Code runs the args.

### Fixtures

`core/src/buddy/fixtures/` holds one real payload per event that fired, with the home path replaced by
`/Users/someone`, the folder by `/Users/someone/now-coding` and the prompt by `"hello"`:
`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `Stop`,
`StopFailure`, `SessionEnd`, `Notification-permission_prompt`, `Notification-idle_prompt`.

Never fired: `PermissionDenied` (it is for denials by auto mode's own checker; a person's "No" or Esc fires nothing),
and the `Notification` types `agent_needs_input`, `elicitation_dialog`, `elicitation_url_dialog` (nothing in a plain
session asks those). Their mappings in Task 3 are tested from hand-written payloads in the recorded shape.

Fields that differ from the plan's table, or that it does not mention:

- `PermissionRequest` carries **no** `tool_use_id` (confirmed). `PreToolUse`, `PostToolUse` and `PostToolUseFailure` do.
- `PreToolUse` fires **before** `PermissionRequest` for the same call (about 1.7 s before, while the prompt is built).
- `StopFailure.error` is a short code (`"rate_limit"`); the person's words are in `last_assistant_message`
  ("You've hit your 5-hour limit · resets 4am").
- `Notification` `permission_prompt` arrives about 6 s after the `PermissionRequest` it repeats.
- `Notification` `idle_prompt` ("Claude is waiting for your input") arrives 60 s after **every** `Stop`. It never
  followed an Esc or a "No" (watched 100 s).
- `SessionEnd.reason` is `prompt_input_exit` for `/exit` and `other` for a closed terminal or a `--print` run.
- Every event carries `session_id`, `transcript_path`, `cwd`; most also carry `prompt_id`, `permission_mode`,
  `effort`, `scratchpad_dir`. `SessionStart` carries `source` and `model`.
- `idle_prompt` is never an ask (it only drops a session stuck on Working to Idle), and `StopFailure` shows `last_assistant_message` before `error` (controller rulings R9, R10).

### Spike A, the closed port: PASS

Listener stopped, a turn with three `echo` calls. Claude Code's debug log: every hook "finished with status 0" in
10 to 20 ms (31 ms for the first, `SessionStart`). Nothing about the hooks on screen beyond Claude Code's usual
"running PreToolUse hook" spinner text, which it shows for any hook. The command alone against a closed port takes
under 10 ms. Task 6's command stands.

### Spike B, the pid: PASS

`X-Claude-Pid` (`$PPID` of the hook's shell) is the pid of the `claude` process itself, the same for every event of a
session. Closing the terminal fires `SessionEnd` (reason `other`) within 1.2 s; the process was still alive 3 s
later and gone within 30 s.

### Spike C, what clears a prompt: PASS (with one finding)

| At the permission prompt | Hook events after | Transcript modified |
|---|---|---|
| Allow | `PostToolUse` (+0.2 s), `Stop` | yes, with the tool's result |
| "No" | none | yes, within 0.3 s |
| Esc | none | yes, within 0.3 s |
| Close the terminal | `SessionEnd` (reason `other`) at +1.2 s | n/a; the pid dies |

An allowed **slow** command (`sleep 8 && touch`) does not move the transcript until it finishes, at the same moment
as `PostToolUse`. So "still Needs you, but the transcript moved more than 2 s after the ask" can only mean the person
said No or pressed Esc. **Finding:** after No or Esc no further hook comes (no `Stop`, no `idle_prompt`), so a session
cleared to Working by that rule would stay Working until the next prompt, keep the sweep running, and show the pet
working. See Task 5's ruling.

### Spike D, a held reply (for the buttons plan): holding is safe

The listener held its reply to `PermissionRequest` (hook `timeout` 60, curl `-m 60`):

- Claude Code's own prompt shows at once and stays usable the whole time. `Notification` `permission_prompt` fires 6 s in.
- Pressing Yes in the terminal while the hook is held works at once (`PostToolUse` at +1.7 s); the late empty reply
  is ignored.
- When the hold ends with an empty body, nothing changes: the prompt stays until the person answers.
- With hook `timeout` 10 and a 30 s hold, nothing visible happens at 10 s: no message, no decision, the prompt stays.
- A held reply of `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`
  answers the prompt the moment it arrives (`PostToolUse` 60 ms later), with no press in the terminal.

So the buttons plan can hold the reply until the person presses the bubble or answers in Claude Code, whichever is
first, per spec 6.5 item 1. Not tested: a `deny` reply, and what a held reply does after the person already answered
in the terminal and the next prompt is showing (prompt ids would tell them apart).

### Spike E, Locust's own Claude turns: hooks fire only in Auto

Locust starts Claude Code as `claude [--restricted] --print --input-format stream-json --output-format stream-json
--verbose --include-partial-messages --permission-mode <mode> --tools ... [--settings <guard file>] ...`
(`core/src/runtime/claude.rs` `print_args`; Electron `packages/runtime-adapters/src/commands.ts`
`createClaudePrintCommand`). Run in the temp folder with that shape:

- With `--restricted` (every mode except Auto): **no hooks fire.** Claude Code's help says restricted mode "ignores
  user, project and local settings files (managed settings and --settings still apply)". So user-level buddy hooks
  never fire inside Locust's Ask, Plan, Accept edits or Approve each turns.
- Without it (Auto, which runs `bypassPermissions`): hooks fire as in any `--print` run (`SessionStart`,
  `UserPromptSubmit`, tool events, `Stop`, `SessionEnd` reason `other`). `--settings`, `--strict-mcp-config` and
  stream-json input change nothing. (Auto's `bypassPermissions` itself was not run here; the safety check on this lane
  refused it, and the flag that matters was shown to be `--restricted`.)
- The payload has nothing that marks a headless or Locust run (`permission_mode` reads the mode; `--print` is not
  named).
- Environment Locust sets on that child: `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` (both apps' `RUN_ENV` /
  `CLAUDE_RUN_ENV`), and it removes `ANTHROPIC_API_KEY` and `CLAUDE_API_KEY`. Everything else is inherited from
  Locust's own process. The command guard's `LOCUST_GUARD_PARENT` is inside the guard hook's command text, not in the
  child's environment. Nothing is unique to Locust.
- How the buddy could tell them apart, for the Locust-link plan: walk the Claude pid's parents (`process::parent`)
  to Locust's own process; or, better, Locust adds one explicit variable to `RUN_ENV` (for example
  `LOCUST_RUN=<conversation id>`) that the hook forwards as a header. That is a change in Locust and belongs to that
  plan.

### Spike F, the Claude app's Code tab

PASS. A Code tab session started in the temp folder (Claude Code 2.1.331 inside the Claude app) posted
`SessionStart` (source `startup`), `UserPromptSubmit` and `Stop` to the listener, with `X-Claude-Pid` set, from the
folder's project-level hooks. The Claude app starts Code tab sessions with `--setting-sources=user,project,local`, so
user-level hooks are read there too.

Its process chain: the `claude` binary (inside a `claude.app` bundle under
`~/Library/Application Support/Claude/claude-code/<version>/`) → `/Applications/Claude.app/Contents/Helpers/disclaimer`
→ `/Applications/Claude.app/Contents/MacOS/Claude`. So Open's walk up the parents reaches the Claude app in two steps;
the inner `claude.app` bundle is not a regular app with windows and must not count as the owner (Task 10's `is_app`
checks for a regular activation policy).

### Left behind by the spikes

Claude Code itself wrote, under `~/.claude`, a transcript for each spike session and a folder-trust entry for the temp
folder. This lane does not touch `~/.claude`, so they are still there; they are harmless and Colin can delete them.

## What was built (slice 1)

- Board: one row per session (`core/src/buddy/board.rs`), order Needs you, Blocked, Ready, Working, Idle; it keeps how long a turn took.
- Words: the bubble title and body for each state, cut to fit (`words.rs`); a finish earns a bubble only after 60 s or more.
- Events: each Claude Code hook payload becomes a board change (`claude_events.rs`), tested on the recorded payloads.
- Listener: a loopback-only server on 127.0.0.1:47615 that wants the token header and answers with an empty body.
- Sweep: while something is Working or Needs you, a check every 5 s that clears dead sessions, and sets refused or cancelled asks to Idle (an allowed ask clears on its `PostToolUse`).
- Hook setup: adds and removes the buddy's hooks in Claude Code's settings file, only when the person presses Add; backs the file up first.
- Settings, quiet hours, speech: corner, pet or dot, quiet hours and spoken alerts, all saved, spoken alerts and quiet hours off by default.
- Pet, bubble and list: the overlay draws the pet, one bubble, and a list of sessions with an Open button on each row.
- Dot: a menu bar dot that takes the colour of what needs you most, with a menu of sessions and the switches.
- Open and setup: Open brings the app that owns a session forward; the setup panel shows what is and is not installed.
- App and login: `locust-native --buddy` (or the app launched by the buddy's name), plus an optional login item.
- Nothing runs at rest: `next_wake_ms` returns nothing when no session is Working or Needs you and the pet has settled. A session left Working by an Esc in the middle of a turn counts as live until it falls back (see Known limits).

## Decisions made while building

- R9: `idle_prompt` is never an ask and never a bubble. It fires 60 s after every Stop, so using it would nag after every finish. The one thing it does: a session still shown Working falls back to Idle (an Esc in the middle of a turn sends no Stop); any other state is left as it is.
- R10: for a failed turn the text is the last thing Claude said, else the error code (the code alone reads as "rate_limit").
- R11: Esc or No at a prompt fires no hook, so the sweep sees the transcript move and sets the session to Idle (never to Working, which would stick).
- R13: each task ran the focused tests, nextest and a release build; the full release test run happened once, at the end.
- R18: removing our hooks leaves `{}` where the file had `"hooks": {}`, since Claude Code reads both the same.
- R19: a spoken alert keeps seven words, because the plan's own example has seven.
- R20: Open with no owning app first shows the folder, and a second press clears it, so the button is never dead.
- The board keeps `took_ms` after a finish so "took 4 min" still shows later.

## The ghost (30 Nov)

With no pet chosen, or until a chosen pet's sheet is ready, the buddy is Locust's own ghost with the computer face: the
ghost from Teammates > Look with its face on Screen, in white (pearl, `GHOST_HUE`) and plush (`GHOST_PLUSH`), as Colin asked, drawn by `draw_bot_shape` and stepped by
the same `BotStage` and rig as a teammate's face. A chosen pet still wins once it can be drawn. The plain round face is
gone.

The top state picks the rig's activity: Needs you -> Waiting (amber dot and ring), Blocked -> Blocked (its dot),
Ready -> Done, Working -> Working (its dot), Idle -> Idle. The presence dot and ring are a teammate face's; at 64 points
they read without clutter.

What stays still: Idle and Blocked are motionless on the rig, so once the screen's flick and the body have settled the
stage asks for no frame and `next_wake_ms` gives None. Done never settles on the rig (its hop is a chip motion), so a
finish hops for `DONE_HOP_MS` (1.8 s) from when the top became Ready and then rests as Idle, as a teammate's "just
finished" does; the dot and the list still say Ready. Its motion is subtle (half the rig's rate), as in the sidebar. Asked for less motion, the stage draws the ghost at rest in its
mood and schedules nothing. Tests: `src/the_buddy_is_locusts_ghost_with_the_computer_face_tests.rs`.

## Known limits

- `PermissionRequest` carries no tool-call id. With tools running side by side, one tool finishing can clear another's ask until that one's next event.
- The transcript rule clears an ask if something else writes the transcript while a prompt waits (parallel tools, subagents).
- Locust's own Claude turns fire hooks only in Auto mode (the other modes run `--restricted`, which ignores settings files), and nothing marks them as Locust's yet.
- Cloud sessions are not covered; the hooks only run on this Mac.
- The buddy's login item holds the app's path, so moving the app leaves it stale.
- The sweep runs only while something is live; a Ready or Blocked session with a dead process is swept when the list opens.
- Esc in the middle of a turn: Claude Code sends no Stop, so the session reads Working until `idle_prompt` arrives (in the spikes it came about 60 s after a Stop; not yet seen after a mid-turn Esc), or until the next prompt or exit. Until then the 5 s sweep keeps running, so "nothing runs at rest" holds only once that session falls back. Not checked either: whether a prompt sent within 60 s of a Stop still gets that Stop's `idle_prompt`; if so, a Working session reads Idle until its next tool event.
- An allowed long command (a 10 min build, say) keeps the ask showing until it finishes: pressing Allow fires no hook, and the transcript does not move until `PostToolUse`. The buttons plan's held reply may fix this.

## Design to aim for (Colin, 30 Nov)

Codex's pet bubble is a glass pill above the pet: a bold title, a grey second line, a small ✕ at the top left, and one
round button at the right. Aim the buddy's bubble there and use the locust-glass repo for the glass. Polish after Colin
has seen it working.

## Not checked

Nothing here was shown on Colin's screen; each of these needs his go-ahead.

- The real overlay on a real screen, and its placement in each of the four corners.
- Clicks passing through the overlay outside the pet and the bubble.
- The real menu bar dot and its menu.
- A real `say`.
- `bring_forward` against a real app (macOS 14 and later may ignore the activation).
- The setup panel's look.
- The LaunchAgent on a real login.
- The bubble's height with a two-line title and a long body.
- The list when it has many sessions (rows may overflow).
- A real wakeup measurement at rest (spec 6.8), measured the way the plan measured wakeups; to run during the screen trial. Only `next_wake_ms` is unit-tested.
- Esc in the middle of a turn on a real session: whether `idle_prompt` follows, and how soon.

## How it was checked

- Unit tests for each piece in `locust-core` (board, words, events, listener, sweep, hook setup, settings, speech), on the
  recorded payloads from the spikes, with a control beside every negative assertion.
- Headless view tests in `src/buddy_tests.rs`: the view drawn with `rune::Runtime` and read back, no window opened.
- The idle test: `an_idle_buddy_schedules_nothing` and the settled-pet test.
- The full gate on each commit: nextest on the whole workspace and a release build; the full release test run once, at the last task. The lines are in the lane's own reports, not in this repo.

# Agent instructions

Locust is a desktop app where AI agents work as teammates. This repository holds two versions of it:

- **The Electron app** (TypeScript): `apps/desktop`, with `packages/*` and the relay in `apps/relay`. It is the released app.
- **The Rust app**: `apps/native`, built beside it to replace it. `core/` (`locust-core`) is the engine and does not
  depend on the UI toolkit; `src/` (`locust-native`) is the window, drawn with Rune. Work on it lands on
  `exec/native-engine`.

## Product principles

- Keep the product local-first and open source. Persistent cloud computers are a later, optional layer.
- Treat runtime, model, provider route, and fallback policy as separate concepts.
- Codex and Claude are first-class agent runtimes. OmniRoute is an optional local gateway, never the control plane.
- Never copy, pool, upload, or inspect user subscription credentials. Prefer installed official CLIs, official SDKs, API keys in the OS keychain, and local models.
- Never retry an irreversible action after an uncertain result. Reconcile it using receipts and idempotency keys.
- Every model/runtime switch must be visible in the append-only mission event stream.

## Engineering practices

- Keep runtime orchestration independent from the window: from Electron and React in TypeScript, from Rune in Rust.
- Add tests for routing, quota classification, permission boundaries, checkpointing, and handoff behavior.
- Do not persist hidden chain-of-thought. Persist concise summaries, plans, tool receipts, approvals, and artifact hashes.
  Reasoning a runtime SHOWS its own user is not hidden, and is kept for the thinking row, bounded and scrubbed of secrets
  (Colin's call, 2026-09-16): Claude Code's thinking blocks, Codex app-server's reasoning summary, an ACP agent's
  thought chunks. What a runtime does not show is never kept: Codex app-server's raw reasoning `content`, and the
  whole reasoning item on the older `codex exec` path. A ledger a person shares carries the kept part too.
- Preserve unrelated changes: several agents work at once, each in its own worktree. Look at `git status` before editing,
  and never reset, stash or clean up work that is not yours.

### In the Rust app

- Electron's behaviour is the answer key. Port from its source and tests, not from memory or a screenshot; the look may
  improve on it. The Electron code is not changed by Rust work.
- The lists of known differences in `apps/native/parity` only shrink. Never loosen a test, or add a row to one of those
  lists, to make a check pass. If Electron shows that a test is wrong, change it in its own commit and name the Electron
  file and line.
- New code is called from the app, or its commit says what will call it.
- Write only to the Rust app's own data folder (`LOCUST_NATIVE_DATA`). Electron's folder is read, never written. The
  ledger format is shared, so each app can open the other's history.
- Idiomatic Rust and no compiler warnings. Rune is pinned to one commit, with small local changes in
  `vendor/rune` (`RUNE.md` lists them); move the pin on purpose, in its own change.
- macOS is the only platform it has to run on for now.

Checks, from `apps/native`:

```bash
cargo nextest run --workspace
cargo build --release
python3 scripts/recount.py --check
python3 scripts/marks.py --check
python3 scripts/test-ledger.py --check
```

### In the Electron app

- TypeScript in strict mode.
- `bash _tools/gate.sh` runs the type checks and every suite, and stops at the first failure. `pnpm check` also builds.

## Where to read more

Open what the task touches; none of it has to be read first.

- `PROJECT.md`: what Locust is and where it stands.
- `apps/native/README.md`, `PLAN.md`, `METHOD.md`, `PARITY.md` and `RUNE.md`: the Rust app, its rules, how it is checked
  and what is left.
- `docs/CROSS_TASK_CONTEXT.md`: worktrees, the gate, tests, drives, shipping and handoff, in the part above "Handoff log".
  The log below it is history.
- `docs/NETWORK.md` and `docs/WHAT-LOCUST-CAN-STOP.md`: held to the code by tests. Update them with the behaviour.

When a lasting product or architecture decision changes, update the document that records it.

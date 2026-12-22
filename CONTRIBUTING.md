# Contributing

This project is early and intentionally local-first. Contributions should preserve the product's trust boundaries: explicit runtime/model/provider identity, narrow permissions, durable action receipts, and checkpointed fallback.

## Issues and code

Issues are welcome. Code is by invitation.

## Development setup

Requirements: Node.js 22.22+ and pnpm 11.

```bash
pnpm install
pnpm dev
```

The Rust app in `apps/native` has its own setup: see its [README](apps/native/README.md).

Before opening a pull request, run:

```bash
pnpm check
```

For a change to the Rust app, run the checks listed in `AGENTS.md` instead.

## Change guidelines

- Read `AGENTS.md` first. It says which other documents cover what.
- Keep runtime orchestration outside Electron's renderer, and outside the window crate in the Rust app.
- Never read, copy, log, pool, or export users' CLI credentials.
- Do not add permission-bypass flags to normal runtime paths.
- Use fake runners for automated adapter tests; CI must not require a personal AI account.
- Add or update tests for routing, approvals, cancellation, checkpoints, and side effects.
- Update the cross-task handoff when behavior or a durable architecture decision changes.

Small, focused pull requests are easiest to review. Describe the user-visible outcome, validation performed, and any security or data-boundary implications.

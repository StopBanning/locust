# Contributing

Locust runs on the person's own computer, with the agents they already use.

## Issues and code

Issues are welcome. Code is by invitation.

## Development setup

Requirements: Node.js 22.22+ and pnpm 11.

```powershell
pnpm install
pnpm dev
```

The Rust app in `apps/native` has its own setup and checks: see its [README](apps/native/README.md).

Before opening a pull request for the Electron app, run:

```powershell
pnpm check
```

## Change guidelines

- Read `AGENTS.md` first. It is short.
- Leave people's sign-ins alone.
- Tests use stand-in agents, so nobody needs an account to run them.
- Give a fix or a new feature a test.

Small pull requests are easiest to review. Say what a person using the app will notice and what you ran.

# Working on Locust

Locust is a desktop app where AI agents work as teammates. There are two versions in this repository:

- **The Rust app**, `apps/native`: where the work happens now. It lives on the branch `exec/native-engine` and will
  replace the Electron app. `core/` is the engine, `src/` is the window. Start with `apps/native/README.md`.
- **The Electron app**, `apps/desktop` with `packages/*` and `apps/relay`, in TypeScript: the released app. It only gets
  repairs. `bash _tools/gate.sh` checks it.

What matters:

- Show the agent's thinking. If Claude Code, Codex or any other agent gives us its thinking, it goes in the thinking row
  and stays in the conversation.
- Leave people's sign-ins alone. Agents run through their own apps, with the accounts already signed in there.
- When an action may already have happened (a message sent, a file deleted), look before doing it again.
- Fix the cause of a bug and give it a test.
- Other agents work here at the same time. Use your own worktree and leave changes you did not make alone.
- `docs/NETWORK.md` and `docs/WHAT-LOCUST-CAN-STOP.md` tell people what the app does. Keep them true.

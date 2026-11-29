# Pictures

`NAME.png` here is the approved look of each locked Rust scene (`LOCKED` in `src/picture_tests.rs`); the picture
tests hold the window to it and `scripts/picture-lock.sh` approves a new one (notes/PICTURES.md).

## Electron references (`electron/NAME.png`)

`electron/NAME.png` is the Electron renderer drawn in the same made-up state as the Rust scene of that name: what the
Rust window is being ported from, for comparing by eye. Nothing tests against them.

Rerun (from `apps/native`):

    node scripts/electron-refs.mjs --rust-bin ~/work/scratch/dogfood/bin/locust-native-<sha>
    node scripts/electron-refs.mjs --only empty,people --no-sheets     Electron side only

It bundles this checkout's `apps/desktop` renderer with esbuild behind a made-up `window.desktop` (the real
`desktopApiOver` over a fake IPC that answers from the scene's teammates, conversations and settings; never a real
profile), opens it in a hidden Electron window (`show: false`, 1215x800, scale 1, a throwaway profile folder),
clicks to the scene's screen and captures it. The generated `main.cjs` silences error boxes, exits on any uncaught
error and passes `node --check` before Electron starts, so nothing reaches the screen. Electron and esbuild come
from `--deps`, `LOCUST_ELECTRON_DEPS`, `apps/desktop/node_modules` or `~/work/locust/apps/desktop/node_modules`.

With a release binary (`--rust-bin`, `LOCUST_NATIVE_BIN`, or the default cargo target) it also renders the Rust
scene as `picture-lock.sh` does (isolated, `--at 1 --scale 1`) and writes one sheet per scene, Rust | Electron |
difference (red where a channel differs by more than 8 levels, the picture tests' tolerance), plus `report.json`,
into `--sheets` (default `~/work/scratch/evidence/electron-refs/`).

Known differences between the two made-up states (not drawing differences):

- The three teammates' agents are installed and ready on the Electron side, so it shows the teammate page as Rust
  does; Rust's foot still reads "0 agents ready" where Electron's reads "3 agents ready".
- Electron's title bar reads "Locust 0.883.0"; Rust's reads "Locust".
- macOS glass: Electron's sidebar is a tint over native vibrancy, which a hidden window cannot draw; the capture puts
  the tint over the app's own window ground (`windowGround`, main/appearance.ts) instead.
- thread-rich: Electron lists the live conversation in the sidebar (so "2 running") and draws the live step row
  ("Check the result · step 2 of 3") under the plan; Rust leaves it out of the sidebar and shows "Working…".
- people: the teammates own the four Recent conversations on Electron's side, so its cards show Runs and Recent.

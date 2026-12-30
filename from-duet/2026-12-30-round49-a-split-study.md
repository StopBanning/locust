# Round 49 Track A, part 6: smaller pieces (a study, not a change)

Short version: both crates are held together by one big circle of modules. In `locust-core`, 182 of its 367 non-test modules
(176k of 237k lines) reach each other; in the window, 153 of 198 (138k of 154k lines). What sits outside the circle can move
into crates of its own with almost no change to other code, and the trial did that for the teammate bots (`bot_spec` +
`bot_rig`, 5k lines) in about 10 changed lines. It did not lower the compile's peak memory: the piece is 2% of the core.
Measured today: the window's test build was killed for lack of memory at 13.15 GiB, so the parts script stays needed until
most of the window's tests live in crates below it. The best next pieces are the window's `look` (2 edges to cut) and the
core's storage base (`store`, `shared_write`, `store_windows`, `engine`; about 17 references to cut).

Branch `duet/split-trial-1` (for reading only, never for merging): one commit, 82c51bc57, on top of `duet/long-runs-1` 7c0600041.

## How it was measured

- Machine: 4 cores, 15.7 GiB (MemTotal 16,473,216 kB), shared target dir, `CARGO_INCREMENTAL=0`, `-j 2`, core codegen-units 15
  (Track A's hash), debug profile. Every measurement ran under both locks (`core.lock`, `heavy.lock`), alone.
- `/usr/bin/time` is not on this machine and nothing may be installed, so a 15-line Python stand-in ran each command and read
  `getrusage(RUSAGE_CHILDREN)` after it ended: wall, user and system time and the largest resident size of any one process in
  the tree (the same number GNU `time -v` prints as "Maximum resident set size"). A 1-second sampler also kept the lowest
  `MemAvailable` of the whole machine.
- `cargo build --timings` ran twice (core library, and the window test build); its per-unit times are below.
- One run each. Run-to-run noise was not measured, so differences under about 5% mean nothing here.
- Each build was forced by touching `core/src/lib.rs` (only `locust-core` and what depends on it rebuilt).

## Today's numbers (head 7c0600041)

| Build | Wall | Largest process | Lowest MemAvailable | Result |
|---|---|---|---|---|
| `cargo build -p locust-core --lib --timings` | 63.4 s (unit: 62.9 s) | 2.97 GiB | 12.3 GiB | ok |
| `cargo test -p locust-core --lib --no-run` (what CI runs, 11,324 `#[test]` lines) | 206.2 s | 7.74 GiB | 7.1 GiB | ok |
| `cargo test -p locust-native --features locust-native/tooling --bin locust-native --no-run --timings` | 281.3 s | 13.15 GiB | 1.4 GiB | **killed** (out of memory, rustc `locust_native --test`) |

The window test build: the core library took 74.6 s of it (timings), then the window's test rustc ran about 205 s and grew to
13.15 GiB resident (19.3 GB virtual, kernel log) before the kernel killed it. It never finished, so its full peak is above
13.15 GiB; the round file's 14 to 17 GB fits. Today it can only be built with `scripts/window-tests-in-parts.py`.

## The dependency map

Made by reading `mod` lines and `#[path]` files (each file belongs to the top-level module that pulls it in) and counting every
`crate::m` reference and `use crate::{...}` group. Test files (`*_tests.rs`, test-only modules, an inline `#[cfg(test)] mod`
at the end of a file) are counted apart. Scripts: `/tmp/claude-0/r49/a/split/py/depmap.py`, `layers.py` (not in the repo).

| | locust-core | locust-native (window) |
|---|---|---|
| top-level modules | 499 (367 with code, 132 test-only) | 256 (198 with code, 58 test-only) |
| lines: code / tests | 237,048 / 274,083 | 154,424 / 271,868 |
| **the big circle** | **182 modules, 175,761 code lines, 192,876 test lines** | **153 modules, 137,553 code, 211,958 test** |
| below the circle (never reaches it) | 105 modules, 35,214 code, 23,371 test | 25 modules, 8,598 code, 9,766 test |
| above the circle (the circle never reaches them) | 72 modules, 26,073 code, 25,181 test | 20 modules, 8,273 code, 10,285 test |
| small circles | 5 pairs: folder_commit/pull_requests, mac_self_update/updates, cli_client/acp_agent, routine_templates/routine_io, voice_greeting/voice_audio | buddy family (7 modules) |

"Below" is a set that only uses itself: it can become one or more lower crates today, with `pub use lower::m;` in the old
crate so every `crate::m::...` path and every `locust_core::m::...` in the window keeps working. "Above" is used by nothing in
the circle: it can become a crate on top of the old one (the window then depends on it).

What holds the circles together (how many modules in the circle use it; what it needs from the circle):

- core `store` (used by 75): needs `shared_write` 9, `store_windows` 6, `native` 5, `engine_process` 1, `engine` 1.
  `shared_write` (39): `store_windows` 2, `store` 1, `native` 1. `store_windows` (16): `checkpoints` 7, `routine_copy` 2,
  `native` 1. `engine` (18): `test_isolation` 1 (which needs `store`). So the storage base is in the circle because of about
  17 references to `native`, `engine_process`, `checkpoints` and `routine_copy`.
- core `ledger` (49) needs 31 modules of the circle, `runtime` (46) needs 25, `native` (42) needs 77: these are the circle.
- window `look` (13,422 code lines, 8,762 test lines, used by 125 modules): needs only `working_shimmer` (6 refs; it needs
  only `look`, so it moves along), `pet_faces` (3 calls in `look/faces.rs`: `worn_puppet`, `buddy_uses_own_sheet`,
  `pet_face`; `pet_faces` reaches `people_panel` through `pet_picks`) and `messages` (1 call, `live_sweeping`, in
  `look/orb.rs`). Two edges keep the window's foundation in the circle.
- window `pages` (56) needs 5 screens (one reference each); `settings_pages` (22) needs only `look`; `window_glass` (30)
  needs `look` and `rail`.

Visibility: the 105 lower core modules define 65 `pub(crate)` items; 33 of them are named from other modules as
`crate::m::item` and would become `pub` (or move with their users).

## The trial: `locust-bots` (bot_spec + bot_rig)

Picked because it is a closed pair below the circle, the smallest step that shows the recipe: `bot_spec` needs no module,
`bot_rig` needs only `bot_spec`, neither uses an outside crate, and neither file is on this round's not-yours list.

What it took (82c51bc57):
- 4 files moved with `git mv` into `apps/native/bots/src/` (bot_spec.rs, bot_rig.rs and two test files); a 6-line `lib.rs`.
- `core/src/lib.rs`: `pub mod bot_spec;` and `pub mod bot_rig;` became `pub use locust_bots::bot_spec;` / `...::bot_rig;`. No
  other line in core or the window changed: 106 files name the two modules, every path still resolves.
- One test file stayed behind: `avatar_seed_tests.rs` (5 tests) reaches up into `look_picker`, so it is now a test module of
  core's own `lib.rs` (`use super::*` became `use crate::bot_spec::*`).
- Cargo: a new workspace member, core depends on it, and core's `test-hooks` feature turns on the bots' own `test-hooks`
  (bot_spec has `#[cfg(any(test, feature = "test-hooks"))]` items the window's tests use; without the feature the first build
  warned `unexpected cfg`).
- The test runner: `.cargo/config.toml` runs tests through `scripts/isolated-test-runner.py`, relative to the package; the new
  crate needs the same 6-line delegating copy core has (`bots/scripts/`). Without it `cargo test -p locust-bots` fails before
  any test runs.
- Not changed, would need to be: `scripts/fixtures/renderer-mutation.py` names `core/src/bot_rig.rs` and
  `core/src/bot_spec.rs` (3 lines).

Measured on the trial (same machine, locks, settings):

| Build | Before | Trial |
|---|---|---|
| `cargo build -p locust-core --lib` | 63.4 s, 2.97 GiB | 59.5 s, 2.91 GiB |
| `cargo test -p locust-core --lib --no-run` | 206.2 s, 7.74 GiB | 194.5 s, 8.08 GiB |
| `cargo test -p locust-bots --lib` | (part of core) | 73 passed, 0 failed |
| core tests named avatar_seed, bot_, face, pet, look_picker | | 302 passed, 0 failed |
| `cargo build -p locust-core --lib --features test-hooks` | | 64.4 s, 2.94 GiB, ok |
| `cargo check -p locust-native --bin locust-native` (window, no tests) | | 196.8 s, 1.99 GiB, ok (1 warning: `activity_item` never used in `src/ui/activity_drawers.rs`, not in the moved code; not checked on the base) |

Reading: wall time went down by about 6% in both builds for 2% of the code (one run each, so read it as "a little"); peak memory did not move beyond what
one run each can tell (the test build was 0.34 GiB higher). A piece this size is cheap to cut but does not help the memory.

## Proposed order

1. **Window `look` as a crate** (with `working_shimmer`). Cut 2 edges first: hand `look/faces.rs` the pet face through a
   function the window passes in (or move those three `pet_faces` calls to the caller) and move `live_sweeping` next to its one
   user in `look/orb.rs` or pass it in. Then 13.4k code lines and 8.8k test lines leave the window crate, and 125 modules keep
   `crate::look` through `pub use`. This is the first piece that touches the window's own build, the one that does not fit.
2. **Core lower crates with no circle work**: bots + faces + pets (`bot_spec`, `bot_rig`, `buddy_rig`, `buddy_moves`,
   `face_life`, `pet_motion`, `pets`, `pet_library`, `pet_gallery`, `pet_puppets`, `look_picker`, `cover_script`: 9,765
   code and 3,772 test lines, closed), command reading (`command_plain`, `command_reach`, `invariants`, `approval_rules`, with `secrets` not
   mine this round), git and folders (`folder_commit`, `pull_requests`, `git_quiet`, `child_paths`, `store_windows_rules`,
   `git_reads`). Each is the trial's recipe again, plus the 33 `pub(crate)` items where they cross.
3. **Core storage base**: cut the ~17 references from `store`, `shared_write`, `store_windows`, `engine` up into `native`,
   `engine_process`, `checkpoints` and `routine_copy` (a small trait or a function handed in at start), then move them down.
   75 modules of the circle use `store`; after this most of the circle's "everything needs everything" is through `native`,
   `ledger` and `runtime`.
4. **Core upper crate**: the 72 modules above the circle (updates and self-update, compare scoring, desk and phone pages,
   remote control, skills, soak tests ...: 26k code, 25k test lines) can sit on top of core today; the window would name them
   by their new crate.
5. **The window's tests**: memory follows the test code in one rustc (212k of the window's 272k test lines are in the circle;
   `window_drive_tests` alone is 15k). Until the circle is opened up, splitting the crate moves only a few percent of them;
   keep `window-tests-in-parts.py` as the way to build them.

Not done: no change to `duet/long-runs-1`; the window test build at the trial head was not run (it does not fit in one piece
here, and its source is the same); the window's tests with `test-hooks` through the new crate were not built.

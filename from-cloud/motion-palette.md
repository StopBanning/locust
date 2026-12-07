# Motion lane 2: the command palette keeps its top edge (Big Brother M4)

Branch `batch/1206-motion-palette`, HEAD `e2d76922c` (one commit on base `20cc8ebbd`, batch/1206-dot-82). Pushed.
`git status --short`: clean.

## What was wrong
`palette_scrim` (command_palette.rs) was already written from Electron's `.lc-scrim--top` and tested in isolation,
but `main.rs` `view` never called it: the palette sat on the generic `dialog_scrim("palette")`, which centres it.
Measured on base at 1215x800: full list top 184.5; after "set" the box is ~132 high, so its top fell to ~334 (about 150 pt).

## Change (apps/native only)
- `src/main.rs:3572`: the palette goes on `palette_scrim(&p)` (call site of the pinned top).
- `src/ui/command_palette.rs`: the query field gets `.animate_edit_layout()`; its `on_input_change` calls
  `palette_height_follows(tx)`: `tx.motion_curve(Curve::tween(COMMAND_PALETTE_HEIGHT_SECONDS, COMMAND_PALETTE_HEIGHT_EASE))`
  and `tx.color_motion(Spring::NONE)`. The list gets `.instant_changes()`. So only the box height moves; rows, typed
  text and the newly chosen row's highlight land at once, as they did when typing was an instant commit.
- `src/look/motion.rs`: `COMMAND_PALETTE_HEIGHT_SECONDS = 0.12` and `COMMAND_PALETTE_HEIGHT_EASE` (tokens.css:770 `--lc-ease-out`).
- `src/ui/modal_keyboard_tests.rs`: its source scan found dialogs only by `dialog_scrim("…")`, so moving the palette
  dropped it to 10 below the `>= 11` floor. The scan now also counts `palette_scrim(&p).child(command_palette(` as
  `dialog-scrim-palette` (and checks that key is in command_palette.rs). Floor unchanged, no assertion loosened.

## Electron sources (the spec)
- `.lc-scrim--top` shell.css:13277-13283: `align-items: flex-start; padding-top: calc(120px - var(--lc-titlebar-height))` → top 120 from the window's top.
- `.lc-scrim` shell.css:10670-10680: `inset: var(--lc-titlebar-height) 0 0 0`, `place-items: center` (10677).
- `.lc-palette` shell.css:13285-13294: 620 wide, no height, no transition; only `animation: lcDialogIn 200ms var(--lc-ease-out)` (13293, entry).
- `.lc-palette__list` shell.css:13333-13337: `max-height: 380px` (13335), `overflow-y: auto`, no transition.
- `--lc-ease-out` tokens.css:770: `cubic-bezier(0.22, 0.8, 0.24, 1)`.
- CommandPalette.tsx:128 `className="lc-scrim lc-scrim--top"`.

## Values taken from Big Brother (Electron says nothing)
- The height animation itself and its ~120 ms (0.12 s). Electron snaps the height.
- The curve: not given by Big Brother either; I used the palette's own `--lc-ease-out` (tokens.css:770). Look call to confirm.
- "About 20% down" was NOT used: Electron says 120 px from the window's top, so that is what Rust does (15% of 800).

## Tests (`src/ui/palette_keeps_its_top_tests.rs`, each with a `// case:` line)
1. `the_windows_palette_keeps_its_top_when_typing_set_shrinks_its_list`: `crate::picture_render` of scene `org-palette`
   with and without a rune script (click `palette-query`, key s, e, t); tree rects: top 120 both, x/width the same, height shrank.
2. `the_palettes_height_follows_its_result_count`: full list capped at head + 380 + 2; "go" > "set" > "nothing like
   this" in matches and in height; height = head + list + 2; top 120 for each.
3. `the_height_settles_at_about_120_ms_and_no_frame_is_asked_for_after`: 1/120 s steps after typing "set": only the
   height moves, passes through the heights between, settles by 0.12 s + 2 frames (it settles at 0.125), `frame()`
   returns false from then on, `wake_deadline()` is None; the chosen row is lit at once.
4. `deleting_the_words_grows_the_palette_back_on_the_same_motion`: half way through, growing, top still 120.

## Breaks (each run, caught, restored)
1. Call site back to `dialog_scrim("palette")` → test 1 fails: "the full palette's top: [297.5, 184.5, …]".
2. Drop `.instant_changes()` on the list → test 3: "the window stopped drawing at 0.300 s" (removed rows fade).
3. Drop `.animate_edit_layout()` → tests 3 and 4: "the height moved through the frames between, not in one jump" / half way not growing.
4. Drop `tx.color_motion(Spring::NONE)` → test 3: "the newly chosen row is lit at once" (and frames until 0.33 s).
5. Tween at `COMMAND_PALETTE_HEIGHT_SECONDS * 3.0` → test 3: "settled at 0.317 s, about 0.12 s".
6. `palette_scrim` `justify_center` instead of `justify_start` → tests 1-4 and the existing
   `palette_hints_tests::the_dim_starts_under_the_title_bar_and_holds_the_box_120_from_the_windows_top` fail.

## Runs
- `cargo test -p locust-native --no-fail-fast` (nextest not installed; `RUST_MIN_STACK=67108864` so a stack overflow
  doesn't abort the run): main binary 4699 passed, 9 failed, 28 ignored; every other test target passed.
  All 9 failures also fail on base `20cc8ebbd`:
  - `claude_cloud_panel_rows_tests::a_follow_up_on_this_computer_runs_claude_code_for_its_receipt` (base: fails)
  - `recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only` (base: fails)
  - window_drive_tests: `a_copy_runs_changes_…`, `a_failing_check_…`, `a_note_on_a_changed_line_…`, `a_pointed_part_…`,
    `a_turn_started_outside_the_window_…`, `scout_fixes_settings_…` (base: the same 6 fail)
  - `window_drive_tests::relay_stops_at_hop_cap_and_exchange_strip_stop_ends_live_run`: flaky, on base 2 of 3 runs fail, on this branch 1 of 2.
  - Without the bigger stack, `people_panel::team_screen_team2_tests::uses_the_same_waiting_words_as_home_…`
    overflows its stack and aborts the run, on base too.
- Palette tests: 40 passed. modal_keyboard tests: 5 passed.
- `cargo clippy -p locust-native --all-targets`: no new warnings (161 vs 162 on base; `palette_scrim is never used` is gone).
- rustfmt: the crate is not rustfmt-clean on base (a blanket `cargo fmt` rewrites hundreds of unrelated files), so I
  did not run it crate-wide. The new test file is rustfmt-clean and my hunks in the touched files are formatted as rustfmt wants.
- The container needed `libasound2-dev` etc. to build and `mesa-vulkan-drivers` (lavapipe) for the in-process picture render.

## Pictures
No locked picture changed: `org-palette` is not in `pictures/` (LOCKED holds settings, people, thread-rich, empty, context-menu and their light twins; all passed).
The org-palette scene does look different now: the palette sits 120 from the top (it was centred), on the
`--lc-overlay-scrim` dim with its blur starting under the title bar (it was black 0.55 over the whole window).

## Left
- The curve (`--lc-ease-out`) is my pick; Big Brother only gave the time.
- Reduce Motion is left to Rune's own handling of layout motion; no test of it here.

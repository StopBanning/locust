# Motion lane 4: M3, M10, M14, M15

Branch `batch/1207-motion-4`, HEAD `73db7a753375f609c2fb4db9bba38e2d804d9f7f` (one commit on 07ea16a5a). `git status --short`: clean.

## What changed

- **M3, header icons at rest.** Activity, Terminal, Browser and "…" are now built by one function,
  `look::controls::head_glyph`, which follows Electron's `.lc-headicon` (shell.css:15965-15997):
  - a 30-point box and a 15-point glyph (App.tsx:10364, TerminalToggle.tsx:17, BrowserToggle.tsx:28, App.tsx:10435);
  - `--lc-text-muted` at rest (tokens.css:246), and `--lc-text-primary` on hover or when open (shell.css:15980-15988);
  - 0.4 opacity only when the organization refuses the panel (shell.css:15990-15993; TerminalToggle.tsx:13,
    BrowserToggle.tsx:24).

  Before, Activity and Browser used the kit's 16-point icon button, which stayed muted under the pointer.
  `head_toggle` is removed, since nothing calls it now.
- **M10, Settings theme segment.** A thumb carrying the raised look slides over `--lc-motion-hover` on `--lc-ease`
  (shell.css:3624, tokens.css:586 140 ms, :588 `ease`). `.lc-segmented` itself has no transition (shell.css:3598-3608).
  - At rest the chosen segment draws its own raised look, as Electron's does. The thumb sits under it and draws the
    shadow below, so no shadow is painted twice.
  - While the thumb travels, the new choice is not raised ahead of it.
  - The thumb reports its rest (`on_drawn_layout_tx`, stored in `settings_panel.theme_thumb_rest`), and that commit is
    instant, so the new segment takes the raised look in the frame the thumb arrives.
  - `settings_components::sliding_segmented` and `segmented_choice_on_thumb` are the new pieces.
- **M14, message box.** The focus rim now fades instead of appearing at once.
  - A new Rune method, `El::focus_within_motion(curve)`, does it: a `focus-within` track (prop 96) drives the
    `focus_within_ring` and `focus_within_glow` alpha.
  - `composer_box` uses shell.css:8714's `transition: box-shadow var(--lc-motion-hover) var(--lc-ease)`, which is
    140 ms ease.
  - The rim lands at once under Reduce Motion, and when focus arrives before the box has drawn: the composer is
    focused as it mounts, and CSS runs no transition on a first style. Without that rule, the stop-beam test would see
    frames asked for at rest.
  - Rune patch: `el/visual.rs`, `el/visuals.rs`, `runtime/input/focus.rs`, `runtime/motion/props.rs`,
    `runtime/paint/build.rs`, `runtime/paint/cache_layer.rs`, `runtime/commit/memo_reuse.rs`. Noted in RUNE.md.
- **M15, stop ring at 760 wide.**
  - Before: each wedge's arc reached half a point past the ring (`c + 0.5`) and relied on the ring's rounded clip. At
    760 wide the ring sits on a half point (x 686.5), so the clip, snapped to whole pixels, landed off the arc.
  - Now each arc ends at the ring's own 21.5 points, inside a canvas 1 point larger on each side
    (`stop_beam::SLACK`, `CANVAS_SIZE`), and nothing clips it.
  - Headless, I could not see the clip by eye. The fix removes the dependency, and the test checks the geometry.

## Tests (one per finding, each with a `// case:` line)

- `the_header_icons_rest_alike_tests`:
  - all four header icons have the same resting colour (text and painted ink), with a 15-point glyph, a 30-point box
    and full opacity, dark and light;
  - each lights to primary under the pointer and goes back;
  - only an icon the organization turned off is dimmed.
- `the_theme_thumb_slides_tests`: the thumb passes through the positions in between.
  - At least 8 samples fall between Dark and Light; it only moves one way and never passes Light.
  - At about 70 ms it follows CSS `ease` within 0.1.
  - It lands at 140 ms with Light's place and size.
  - Light is not raised before the thumb arrives, and owns its look afterwards.
- `the_message_box_rim_fades_tests`: the rim alpha (edge and glow) rises over the fade.
  - It is partial at 30 ms, passes through at least 8 values in between, and never falls.
  - It is full at 140 ms.
- `the_stop_ring_fits_a_narrow_window_tests`: the stop ring's rect is inside the window at 760 wide.
  - It is inside the message box too, unclipped, at 1x and 2x, as is every wedge.
  - Each arc's radius is at most 21.5, with at least half a point of canvas to spare.
- `each_motion_of_lane_4_ends_and_asks_for_no_frame_tests`: no frame is asked for after each motion. Covered: the
  header icon's hover in, press and hover out; the thumb's slide there and back; the rim's fade in and out.
- `tests/rune_focus_within_motion.rs` (Rune level), four cases:
  - fade in and out on the curve, then no frames;
  - without a curve it lands at once;
  - under Reduce Motion it lands at once;
  - focus at mount lands at once.
- **Changed existing expectation (a tightening, not a loosening).** `controls_head_icon_tests` expected the open
  Activity and Browser ink to be `icon_base`. It now expects `text-primary`, which is what shell.css:15878 at 3f8b2e0b2
  says (`color: var(--lc-text-primary)`), as that file's own header already claimed.

## Runs

- `cargo test -p locust-native` (CARGO_BUILD_JOBS=2 CARGO_PROFILE_TEST_DEBUG=0): **4,796 passed, 12 failed,
  28 ignored**, with one test skipped (see below).
  - All the integration-test binaries pass.
  - The 12 failures in the main binary, compared with the base 07ea16a5a:
    - **Also fail on the base:** `claude_cloud_panel_rows_tests::a_follow_up_on_this_computer_runs_claude_code_for_its_receipt`
      (Linux gives the "Windows and macOS so far" message), `recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only`,
      and six `window_drive_tests` (`a_copy_runs_changes…`, `a_failing_check_shows…`, `a_note_on_a_changed_line…`,
      `a_pointed_part_goes…`, `a_turn_started_outside…`, `scout_fixes_settings…`). These are child-agent timeouts,
      plus "Codex stdout closed".
    - **Pictures, waiting on a re-lock:** `picture_tests` thread-rich, thread-rich-light, context-menu and
      context-menu-light (see Pictures).
  - Flaky: `window_drive_tests::relay_share_starts_recipient_and_returns_reply_to_origin_thread` failed in one full run
    and passed on the base and in the final run.
- `people_panel::team_screen_team2_tests::uses_the_same_waiting_words_as_home_for_a_question_a_command_and_another_approval`
  overflows its stack and aborts the whole binary, on the base as well. The full runs skip it.
- `python3 scripts/{recount,marks,test-ledger}.py --check` (in apps/native): all three pass.
- **Warnings:** none point at a line I added. All 98 warning sites in the log are on lines that existed before.

## Deliberate breaks (each made alone, run against the lane's tests plus the related existing ones, then reverted)

1. **Call site:** `composer_box` without `focus_within_motion`. Caught by `the_message_box_rim_fades_tests::the_rim_alpha_rises_over_the_fade`
   and `each_motion_of_lane_4…::no_frame_is_asked_for_after_each_motion`.
2. The thumb without `layout_motion`. Caught by `the_theme_thumb_slides_tests::the_thumb_passes_through_the_positions_in_between`.
3. **Call site:** the "…" button built as open (`head_glyph(.., true, false)` in header_menu). Caught by
   `the_header_icons_rest_alike_tests` (all 3 cases), `header_menu::tests::header_more_and_folder_buttons_match_electron_headicon_in_dark_and_light`
   and `controls_head_icon_tests::header_activity_and_browser_icons_rest_in_muted_ink_and_lift_when_open`.
4. The wedge arc back to `c + 0.5`. Caught by `the_stop_ring_fits_a_narrow_window_tests::the_stop_rings_rect_is_inside_the_window_at_760_wide`.
5. The new choice raised ahead of the thumb (`thumb_travelling` always false). Caught by
   `the_theme_thumb_slides_tests::the_thumb_passes_through_the_positions_in_between`.
6. Rune draws the ring from focus alone, ignoring its fade value. Caught by
   `rune_focus_within_motion::a_focus_within_ring_with_a_curve_fades_in_and_out_on_it_and_then_asks_for_no_frame`
   and `the_message_box_rim_fades_tests::the_rim_alpha_rises_over_the_fade`.

## Electron sources

- tokens.css:586 `--lc-motion-hover: 140ms`, :588 `--lc-ease: ease`, :246 `--lc-text-muted`, :241 `--lc-text-primary`,
  :765/:936 `--lc-segment-thumb`, :766/:937 `--lc-segment-thumb-shadow`.
- shell.css:15965-15997 `.lc-headicon`, including :15980-15983 hover, :15985-15988 `.is-active` and :15990-15993 disabled.
- shell.css:3598-3608 `.lc-segmented` (no transition), :3614-3625 the segment button (transition at :3624),
  :3630-3635 `.is-active`.
- shell.css:8706-8717 `.lc-composer__box` (transition at :8714), :8723-8741 `:focus-within`.
- shell.css:5435-5448 `.lc-stopbeam`.
- App.tsx:10364 and :10435, TerminalToggle.tsx:13 and :17, BrowserToggle.tsx:24 and :28.

## Big Brother values used

None. Electron has a transition for both: M10 uses 140 ms rather than ~150 ms, and M14 uses 140 ms rather than ~100 ms.

## Pictures

- Looked at (old, new and diff crops): thread-rich, thread-rich-light, context-menu, context-menu-light. The changes:
  - the header icons: Activity and Browser were bright in the locked picture, and all four are muted now (M3);
  - one pixel at the stop ring's right edge (M15);
  - a few corner pixels of the "Rooms" clock and of the mic, which this lane does not touch.
- **None were re-locked.** The release binary is built, but running `scripts/picture-lock.sh` here was refused,
  because it overwrites approved pictures. To re-lock after looking:
  `LOCUST_NATIVE_BIN=… scripts/picture-lock.sh thread-rich thread-rich-light context-menu context-menu-light`.
- settings-light, which failed with the first thumb design, matches the locked picture again.

## Left

- The four pictures above need re-locking.
- Only the theme segment slides. The other segmented controls still trade their raised look directly
  (`segmented_choice_in_family`).
- Pressing the theme segment that is already chosen shrinks the segment over the thumb, which does not shrink with it.
- I could not reproduce the M15 clip by eye headlessly. The fix removes the arc's dependency on the snapped clip, and
  the test checks the geometry at 1x and 2x.
- The Rune patch (`focus_within_motion`) is in the vendored copy only.

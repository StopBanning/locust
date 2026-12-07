# Motion lane 3: disclosure clip, tooltip, menu flash (Big Brother M5, M6, M12): report

Branch `batch/1207-motion-3`, started from `origin/batch/1206-motion-press` at 07ea16a5a, and pushed. HEAD is **7d6b3f717**. `git status --short` is empty.

## Commits
1. `67b541429` Rune: a drawn tooltip can fade in, and asks for frames only while it fades.
2. `cae65793b` Every tooltip is drawn in Electron's prompt rail tip look and fades in over 100 ms (M6).
3. `eeb9d16ca` A step opens inside the height it has reached and pushes the row below (M5).
4. `7d6b3f717` The chosen menu row flashes as the menu closes (M12).

## What changed
- **M5, disclosure ("Checking the fixture"):**
  - Cause: the opened rows land in their final places on frame 0, but the step's drawn height grows over about 170 ms (28 → 37 → 47 → 58 pt …). For the first frames the rows drew across the live row sliding down under the step.
  - Fix: `ui/activity_drawers.rs` `opens_inside(key, e)` wraps each step group, file row and activity row in a column. The column is clipped to its own drawn rect (`clip_rounded`, square). It is let out by 4 pt on every side (padding, taken back by as much negative margin), so a focus ring keeps its room and nothing moves.
  - Layout is unchanged.
- **M6, tooltip:**
  - Electron has no tooltip component for controls. They use native `title=`, and the shortcut is written inside the words, in parentheses (e.g. `All conversations (${windowKeys('Ctrl 1')})`, Sidebar.tsx:1135). Its one drawn tooltip is the prompt rail's `.lc-promptrail__tip`.
  - `look/tooltip.rs` gives Rune's `El::help` tooltip that look. `main.rs` `view` sets it with `cx.help_look(look::tooltip::look(p.dark))`.
  - The words were already Electron's titles, so they are unchanged.
  - Rune patch (vendored copy, recorded in RUNE.md):
    - `HelpLook::fade_in(secs, easing)` fades the tooltip in from the moment its delay is due.
    - `update_help` reports whether the tooltip is still fading. `build` ORs that in, so frames are asked for only during the fade.
    - `Runtime::help_tooltip_opacity()` reads how far in it is.
    - The shadow, ground, ring, keycaps and words are all painted at that opacity.
    - Without `fade_in`, a tooltip shows whole at once, as before.
- **M12, menu flash:**
  - Electron's `.lc-context__item` has no `:active` rule, so `ui/context_menu.rs` `item_row` takes `look::press::pressed_wash(l, row, hover)`. That is lime-tint-strong over the row's hover (bg-selected, or red-tint on a danger row).
  - The flash lands on the down. It is let go over 120 ms on the leaving menu, which is still fading out (about 280 ms).

## Where each number comes from
**From Electron:**
| Value | Used for | Source |
|---|---|---|
| ground `--lc-bg-raised` | tooltip | `.lc-promptrail__tip`, shell.css:822-835 |
| 1 px `--lc-border-card` edge | tooltip | shell.css:822-835 |
| corners `--lc-radius-card` | tooltip | shell.css:822-835 |
| shadow `--lc-shadow-menu` | tooltip | shell.css:822-835; tokens.css:575 (dark), :898 (light) |
| padding 6 px 10 px | tooltip | shell.css:822-835 |
| max-width 240 px | tooltip | shell.css:822-835 |
| `--lc-text-description`, `--lc-text-primary`, line height 1.35 | tooltip words | `.lc-promptrail__line`, shell.css:837-846 |
| shortcut in `--lc-text-muted` | tooltip keycaps (`help_keys` only) | `.lc-promptrail__keys`, shell.css:848-852 |
| words, shortcut included | tooltip words | each control's `title`, e.g. Sidebar.tsx:1135 |
| hover `--lc-bg-selected` | menu row | shell.css:16039-16044 |
| danger hover `--lc-red-tint` | menu row | shell.css:16082-16085 |
| pressed wash `--lc-lime-tint-strong` | menu row flash | `.lc-dialog__close:active`, shell.css:10790-10792, via `look/press.rs` |
| 120 ms release | menu row flash | `--lc-motion-press`, tokens.css:585 (`PRESS_RELEASE_SECONDS`) |
| `ease` | tooltip fade | `--lc-ease`, tokens.css:588 |

**From Big Brother** (Electron says nothing):
- The 100 ms tooltip fade (`look/motion.rs` `TOOLTIP_FADE_SECONDS`). `.lc-promptrail__tip` has no transition.
- The M12 flash itself. Electron's menu row has no `:active`, so the wash is `look/press.rs`'s, as the brief allowed.
- The M5 clip. Electron's `.lc-steps` opens in one frame, so it has no in-between height to clip; the glide is Rune's.

**From neither:**
- The tooltip delay stays Rune's `help_delay`, 0.5 s.
- The clip's 4 pt of room (`OPENING_CLIP_ROOM`) is the focus ring's 3 pt plus 1.

## Tests (each has a `// case:` line)
| Finding | Test |
|---|---|
| M5 | `ui/disclosure_opens_inside_its_rect_tests.rs`: `the_opened_rows_stay_inside_the_growing_step_and_the_live_row_moves_down` (tree rects and every painted glyph, cut by its layer clips, frame by frame, both themes); `shutting_the_step_keeps_its_leaving_rows_inside_it`; `no_frame_is_asked_for_once_the_step_has_opened_or_shut` |
| M6 | `look/tooltip_tests.rs`: `the_tooltip_look_is_electrons_prompt_rail_tip` (reads shell.css); `the_tooltip_waits_then_fades_in_over_100ms_in_electrons_look_and_words` (real window, both themes: delay, fade, ground at its opacity, `--lc-shadow-menu`'s reach, width, Sidebar.tsx's words); `the_tooltip_asks_for_no_frame_once_its_fade_ends` |
| M6 (Rune) | `tests/rune_help_fade.rs`: 4 tests (rises then stops; longer fade takes longer; no fade means whole at once; ground at its opacity) |
| M12 | `ui/the_chosen_menu_row_flashes_tests.rs`: `the_chosen_row_flashes_its_pressed_wash_as_the_menu_closes` (both themes: hover, the down, the flash on the leaving menu, let go by 120 ms, then no frame and no wake) |

These are 11 new tests, and all of them pass. Each finding has a test that no frame is asked for once its motion ends.

The tests drive `Runtime` frame by frame in-process (the `picture_render` path's runtime) rather than through picture scripts.

## Results
- `cargo test -p locust-native --no-fail-fast`: **4800 passed, 9 failed, 28 ignored.** Lib 4718 passed, 9 failed; the rest are integration tests, all passing.
- I reran all 9 failures on the base 07ea16a5a with my changes stashed:
  - 8 fail there the same way:
    - `claude_cloud_panel_rows_tests::a_follow_up_on_this_computer_runs_claude_code_for_its_receipt`
    - `recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only`
    - `window_drive_tests::{a_copy_runs_changes_are_kept_into_the_folder_or_discarded, a_failing_check_shows_its_card_and_sends_back_to_fix, a_note_on_a_changed_line_goes_with_the_next_message_and_shows_under_the_bubble, a_pointed_part_goes_with_the_next_message_after_the_words_and_leaves_the_box, a_turn_started_outside_the_window_shows_its_card_on_the_board_and_allow_once_finishes_it, scout_fixes_settings_apply_and_skip_work_from_window_in_isolated_fix_root}`. In this container their fake runs fail ("that run failed", "Codex stdout closed").
  - `window_drive_tests::relay_share_starts_recipient_and_returns_reply_to_origin_thread` is flaky: it failed in the full run and passed when rerun on both trees.
- All 37 picture tests pass unchanged. **No picture was re-locked**, so none needed looking at for a re-lock.
- `python3 scripts/recount.py --check`, `scripts/marks.py --check`, `scripts/test-ledger.py --check` (run from `apps/native`): all exit 0.
- Warnings: no new ones. Counts are unchanged at bin 79, test bin 46, rune lib 2 (popup_menu/mod.rs) and locust-core 3, and none point at a file this lane touched.

## Breaks (each made, run, then restored)
| # | Break | Caught by |
|---|---|---|
| 1 | **Call site:** `activity_group` returns `group`, not `opens_inside(&clip_key, group)` | both M5 rect tests |
| 2 | `main.rs`: no `cx.help_look(..)`, so Rune's plain look with no fade | `the_tooltip_waits_then_fades_in…` ("starts clear, not whole: 1") |
| 3 | `update_help` returns `false` while fading, so no frames during the fade | `the_tooltip_asks_for_no_frame_once_its_fade_ends`, `a_fading_tooltip_rises…`, `a_longer_fade_takes_longer` |
| 4 | `item_row` returns `row`, with no `pressed_wash` | `the_chosen_row_flashes_its_pressed_wash_as_the_menu_closes` |
| 5 | tooltip look drops `.shadows(..)` | `the_tooltip_waits_then_fades_in…` (reach 0, not 24) |
| 6 | the tooltip ground is painted at opacity 1 while fading | `the_tooltip_waits_then_fades_in…`, `the_tooltips_ground_is_painted_at_its_opacity` |
| 7 | `opens_inside` drops its `.clip_rounded(..)` | both M5 rect tests ("an opened row shows … past the step's bottom") |
| 8 | the tooltip shadow is `shadow-popover`, not `shadow-menu` | `the_tooltip_waits_then_fades_in…` (reach 12.4, not 24) |

Break 5 first got through. The old shadow check matched an unrelated window instance. I tightened it before committing: it now reads the tooltip's own shadow layers and needs `--lc-shadow-menu`'s first-layer offset. Breaks 5 and 8 are now caught.

## Decisions for the orchestrator
- **On a Mac, the drawn tooltip replaces AppKit's native tooltip.** Setting `Cx::help_look` makes Rune draw it everywhere. Electron's controls show the native `title`, so this follows Big Brother, not Electron. To revert, delete the one `cx.help_look(..)` line in `main.rs` `view`.
- No rule to show a second tooltip at once. Electron has none, and Big Brother gave no number.
- The delay stays Rune's 0.5 s. Electron's native `title` delay is the OS's.
- Danger rows get the same lime flash over their red-tint hover. Electron has no pressed state to say otherwise.

## Left
- The prompt rail tip itself (`.lc-promptrail__tip`) is drawn elsewhere and was not touched. It still lacks Electron's `--lc-shadow-menu`.
- The 14 rune-kit `hover::tip` tooltips (`ui/hover.rs`) already have a shadow and a spring and were left alone.
- Electron puts `.lc-promptrail__keys` on its own line below the words. Here a shortcut stays inside the `title` words, as Electron's controls write it.

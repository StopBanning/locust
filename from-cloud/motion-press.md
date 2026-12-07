# Motion lane 1: pressed states and hover fades (Big Brother M1, M2): report

Branch `batch/1206-motion-press` (from `origin/batch/1206-dot-82` at 20cc8ebbd), pushed. HEAD **07ea16a5a**. `git status --short` is empty.

## What changed
- **M1 (press):** every quiet control now draws a press while the mouse is down. It lands on the down and goes out over 120 ms.
- **M2 (fade):** the hover washes fade instead of snapping, and the row's `…` fades with its wash.
- **One shared rule:** `apps/native/src/look/press.rs` holds it:
  - `hover_fade(e, Fade)` fades the hover track, and with it every `group_*` style riding on it (the row's `…`).
  - `pressed_wash(l, e, hover)` gives the press colour plus the release.
  - `pressed_scale(e, k)` gives the press shrink plus the release.
  - `let_go(e)` is the release on its own.
  - `head_icon(l, IconButton)` is the fade plus the wash for a header icon.
- **Rune patch** (vendored copy, recorded in RUNE.md "Later changes to the copy"):
  - New `El::press_motion(release)`. With it, the press lands at once on the down (`Anim::INSTANT`; Rune's `motion::INSTANT` is a 0.1 s spring) and lets go on the given curve. Without it, Rune keeps its own springs.
  - A press whose colour is dropped while it is held now goes back to rest instead of sticking at 1.
  - Tested by `apps/native/tests/rune_press_motion.rs`.

## Call sites
| Control | File | Calls |
|---|---|---|
| Sidebar conversation row (title) | `ui/sidebar.rs` `mission_row` | `press::pressed_wash` |
| Sidebar conversation row (whole row) | `ui/sidebar.rs` `mission_row` | `press::hover_fade(.., Fade::CONVERSATION_ROW)`. This replaced `hover_motion(Anim::INSTANT, Anim::INSTANT)` |
| Row `…` | `ui/sidebar.rs` | `press::head_icon` |
| Header icons | `ui/changes_panel.rs` (×2), `ui/browser_panel.rs`, `ui/inspector_panel.rs`, `ui/review_changes.rs` | `press::head_icon` |
| Header icons | `ui/terminal_panel.rs`, `ui/header_menu.rs` `header_icon_button` | `hover_fade` + `pressed_wash` |
| Send | `look/controls.rs` `send_circle` | `press::pressed_scale(SEND_PRESS_SCALE)`. Was `press_scale(0.96)` |
| Segments | `ui/settings_components.rs` `segmented_choice_in_family`, `ui/people_panel.rs` `segmented` | `hover_fade(SEGMENT)` + `pressed_scale(SEGMENT_PRESS_SCALE)` |
| Under-box chips (model, mode, folder) | `look/controls.rs` `composer_footer_row` | `hover_fade(COMPOSER_CHIP)`; `pressed_wash` while hovered, `let_go` otherwise |

## Where each number comes from
Every number goes through `look/motion.rs` or `look/press.rs`; there are no bare literals.

**From Electron:**
| Value | Used for | Source |
|---|---|---|
| 120 ms release | every press | `--lc-motion-press`, tokens.css:585 (`PRESS_RELEASE_SECONDS`) |
| `--lc-ease` | every curve | tokens.css:588 |
| 140 ms in and out | row hover; the row's `…` with it | `.lc-conv`, shell.css:20039; `.lc-teammate__missionmenu`, shell.css:11402 |
| 140 ms in and out | header icons | `.lc-headicon`, shell.css:15976 |
| 140 ms in and out | segments | `.lc-segmented > .lc-button`, shell.css:3624 |
| scale 0.94 | send | `.lc-send:not(:disabled):active`, shell.css:8867-8869. The old 0.96 was wrong |
| scale 0.98 | segments | `.lc-button:active:not(:disabled)`, shell.css:706-708, inherited via :3614 |
| `--lc-lime-tint-strong` | pressed wash on row, `…`, header icons, chips | `.lc-dialog__close:active`, shell.css:10790-10792, Electron's one pressed wash |

The pressed wash needs a note. Electron has no `:active` rule for these controls. The kit's own pressed colour (`hover-surface-strong`) sits a hundredth over the hover surface, so it was invisible. That is why M1 happens at all.

**From Big Brother, where Electron has nothing:**
1. The pressed state on the row, `…`, header icons and chips. Electron draws nothing on `:active` for them. The release time itself comes from Electron's `--lc-motion-press` token.
2. The chip fade: in 80 ms (`COMPOSER_CHIP_HOVER_IN_SECONDS`), out 150 ms (`COMPOSER_CHIP_HOVER_OUT_SECONDS`). `.lc-control` and the under-box chips have no transition (shell.css:9104-9121, :25234-25254).

**Big Brother's numbers I did not use, because Electron has its own:**
- Row, header icons and segments fade in and out over 140 ms, not 80 in / 150 out.
- Send scale is 0.94, not 97%.
- Segments press with a 0.98 scale, not a wash.

**Decisions for the orchestrator:**
1. The row's age now crossfades with the wash, because it rides the same hover track. Electron swaps it with `visibility` (shell.css:20195-20198).
2. The chip ink still changes at once. Electron's `.lc-control` has no transition there.

## Tests (each with a `// case:` line)
`look/press_tests.rs`:
- `the_shared_times_and_scales_are_electrons` reads tokens.css and shell.css.
- `the_pressed_wash_is_a_clear_step_over_the_hover_wash`
- `a_header_icon_draws_its_pressed_wash_while_the_mouse_is_down_and_lets_go_over_120ms`
- `the_send_button_shrinks_to_94_percent_while_down_and_grows_back_over_120ms`
- `a_segment_shrinks_to_98_percent_while_down_and_grows_back_over_120ms`
- `a_segment_fades_its_hover_in_and_out_over_140ms`
- `a_header_icon_fades_its_hover_in_and_out_over_140ms`
- `the_model_chip_fades_its_wash_in_over_80ms_and_out_over_150ms`
- `the_model_chip_draws_its_pressed_wash_while_the_mouse_is_down`
- `once_every_fade_and_press_has_ended_the_window_asks_for_no_frame`

`ui/pressed_and_faded_window_tests.rs` (the real window):
- `the_conversation_rows_wash_fades_in_and_out_over_140ms`
- `the_rows_dots_follow_its_wash_frame_by_frame`
- `the_conversation_row_draws_its_pressed_wash_while_the_mouse_is_down`
- `the_rows_dots_draw_their_pressed_wash_while_the_mouse_is_down`
- `every_header_icon_draws_its_pressed_wash_and_fades_its_hover`
- `the_model_chip_under_the_box_fades_and_presses`

`tests/rune_press_motion.rs`: 4 tests:
- the release follows its curve and then asks for no frame;
- a longer curve is slower;
- without the curve, Rune's own springs stay;
- a colour dropped while held leaves no press.

**Locked pictures:** none changed and none were re-locked. All 43 picture tests pass. An earlier version did move 7 pictures (empty, empty-light, thread-rich, thread-rich-light, context-menu, context-menu-light, and the zero-time meta test). Giving the chip a hover or press colour made Rune frame it at rest (`pixel_snap::frames`), which set it on whole pixels and moved its words a fraction of a pixel. I changed the code, not the pictures: the chip wash is now a layer under the words that fades with the hover track (`group_opacity`), and the press colour goes on only while the chip is hovered.

**An existing test I changed:** `ui/composer_footer_chip_tests.rs`.
- `quiet()` gains `chip.hover == 0.0`. This is stricter.
- The hovered check was `item.fill.hex() == "#ffffff12"`. It is now `chip.hover > 0.999` plus the painted fill on the chip's rect equal to `#ffffff12` / `#1c1e1d12` within 0.5/255.
- Reason: the wash now fades, so it is no longer the element's own fill. The pinned colour is still asserted, now on what is painted. Please confirm you see this as no loosening.

## Counts
`cargo nextest run -p locust-native --no-fail-fast` (at 32063e1a7; only a test file changed after it): **4797 run, 4793 passed, 4 failed, 28 skipped.** None of the 4 failures touches this lane:
- These also fail on base 20cc8ebbd:
  - `people_panel::team_screen_team2_tests::uses_the_same_waiting_words_as_home_for_a_question_a_command_and_another_approval` (stack overflow)
  - `claude_cloud_panel::claude_cloud_panel_rows_tests::a_follow_up_on_this_computer_runs_claude_code_for_its_receipt`
  - `recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only`
- `window_drive_tests::relay_share_starts_recipient_and_returns_reply_to_origin_thread` timed out at 60 s under the full-suite load. Alone it passed 3 of 3. Its sibling `relay_stops_at_hop_cap_and_exchange_strip_stop_ends_live_run` failed on base and failed 2 of 3 runs alone on this branch. Both look like timing-flaky relay tests.

**clippy:** `cargo clippy -p locust-native --all-targets` gives the same warnings as base, 644 (all pre-existing). The one warning my tests added is fixed in 07ea16a5a.

**fmt:** every new file is rustfmt-clean (`press.rs`, `press_tests.rs`, `pressed_and_faded_window_tests.rs`, `tests/rune_press_motion.rs`). I did not run `cargo fmt` over the whole crate. It is not fmt-clean on base (about 28k lines of diff), and a crate-wide run would rewrite unrelated files other tasks are editing.

## Breaks (each run against the lane's tests, then restored; tree clean after)
| # | Break | Caught by |
|---|---|---|
| 1 | Removed the row title's `pressed_wash` call site (`ui/sidebar.rs`) | `the_conversation_row_draws_its_pressed_wash_while_the_mouse_is_down` |
| 2 | Removed the row's `hover_fade` | `the_conversation_rows_wash_fades_in_and_out_over_140ms`, `the_rows_dots_follow_its_wash_frame_by_frame` |
| 3 | Removed the terminal toggle's `pressed_wash` call site (`ui/terminal_panel.rs`) | `every_header_icon_draws_its_pressed_wash_and_fades_its_hover` |
| 4 | Emptied `let_go`, so there is no 120 ms release | 9 tests, including the header-icon, send, segment and chip press tests and `once_every_fade_and_press_has_ended_the_window_asks_for_no_frame` |
| 5 | Pressed wash back to `hover-surface-strong` | 6 tests: `a_header_icon_draws_its_pressed_wash…`, `the_model_chip_draws_its_pressed_wash…`, and the row, `…`, header-icon and chip window tests. (`the_pressed_wash_is_a_clear_step_over_the_hover_wash` compares the two tokens, so it did not trip) |
| 6 | Send scale back to 0.96 | `the_shared_times_and_scales_are_electrons` |
| 7 | Rune lands the press on its 0.1 s spring | 11 tests, including the 3 `rune_press_motion` release tests and every pressed-wash test |

## Left
- `people_panel` segments use the same two calls as the settings segments, but no test drives the people panel's own segment. The rule is the same code path as the tested `segmented_choice`.
- The two relay `window_drive_tests` look flaky under load; worth a separate look.
- The two decisions for the orchestrator above: the age crossfades with the wash, and the chip ink changes at once.
- Not touched: the command palette, `ui/reply_actions.rs`, the turn-foot card.

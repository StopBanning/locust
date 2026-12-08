# Round 34 Track A, piece 2: the ExitPlanMode plan card (duet/row50-finish-1)

## Short version
- Branch `duet/row50-finish-1`, head **2a6bb887d**, pushed. Exec e7760d415 (#140 thread-cards-1 at 947edfbd8, plus #141 dot 91) merged in first as **2f93faa6a** (clean, no conflicts), pushed right after.
- Piece 2 is done in one commit, **2a6bb887d**. The plan Claude Code proposes with ExitPlanMode now carries `"proposed": true` on its plan.updated payload. Item::Plan carries it, and the window draws a proposed plan as the plain numbered list (the answer) even when the turn read files. A to-do list (TaskCreate / TaskUpdate) is never marked, so it keeps its card.
- 5 new tests. The 4 behaviour tests each failed before the fix, and the 1 guard test passed before and after. 7 breaks, all caught, each restored and cmp "same". Two of them are on the messages.rs call site.
- nextest on head: 13497 run, 13484 passed, 13 failed, 69 skipped, exit 100. On base (merged head 2f93faa6a, before the change): 13492 run, 13480 passed, 12 failed, 69 skipped, exit 100. One head failure was not in the base run: `ledger::fall_off_tests::still_finds_an_ancestor_off_the_end_of_the_list`. Run alone afterwards, it fails 3 of 3 on head and **2 of 2 on base 2f93faa6a**, so it is not caused by this change. It was in round 34's base failure list too.
- Warning counts and texts are the same as base. All four ledger checks exit 0. The key-text grep is clean. Disk: 9.4G free at the end, and nothing was deleted.

## Commits
| Commit | What |
|---|---|
| 2f93faa6a | Merge exec/native-engine e7760d415 (#140, #141) into duet/row50-finish-1 |
| 2a6bb887d | Piece 2: ExitPlanMode's plan is the answer, plus its tests |

## What changed
- **core/src/runtime/claude_events.rs** `own_steps`: the plan.updated payload gets `"proposed": true` only when the tool is ExitPlanMode.
- **core/src/ledger.rs**:
  - `Item::Plan` has a new `proposed: bool` field.
  - `Transcript::apply` sets it from the latest plan.updated (`p["proposed"].as_bool().unwrap_or(false)`), so a to-do list that replaces the plan is not proposed.
  - `Session::poll`'s per-turn plan rebuild carries the field.
- **src/ui/messages.rs** `plan_is_the_answer`: it returns true for a proposed plan. Otherwise it decides by touched_nothing, as before. Both call sites read it: the answer arm, and the live whole-plan pick, which now skips a proposed plan the same way it skips any plan that is the answer.
- **The new field, filled in mechanically, with no assertion changed:**
  - `proposed: false` at the other constructors: core cancellation.rs, speech_runs_tests.rs, steps_fold_tests.rs; native scenes.rs, messages.rs tests, tests.rs, plan_unticked_tests.rs, plan_underway_tests.rs, thread_items_port_tests.rs, activity_drawers_orb_tests.rs.
  - `..` added to one pattern, in activity_drawers.rs:753.
  - These round 33 files are free, because #140 landed.
- **Test-first order:** I added the field as a scaffold (always false) together with the tests. Then I ran them and saw the failures, then wrote the implementation.

## Electron (apps/desktop at 3f8b2e0b2)
- ThreadItems.tsx:765-779: with no outcomes, a plan is `<ol className="lc-plan is-answer">`, a numbered list with no PLAN head and no markers. Rust's existing `plan_answer` draws this.
- Thread.tsx:408 `outcomes={!(planMode && item.touchedNothing === true)}` and :424: Electron's answer rule.
  - missionView.ts:3967 sets touchedNothing only when `activity.length === 0`, so Electron alone would draw a plan from a turn that read files as a card.
  - Electron has no ExitPlanMode plan: its Claude plan turn is told PLAN FIRST.
  - So "proposed" is the round's own rule. The look and the place come from Electron's answer branch.
- ThreadItems.tsx:791 `.lc-plancard`: the card kept for a plan that was not proposed.
- The line numbers given in the round still hold at 3f8b2e0b2: Thread.tsx 408/424, ThreadItems.tsx 767.

## Tests (each run before the fix, then after)
| Test | Before the fix | After |
|---|---|---|
| `runtime::claude_events::proposed_plan_events_tests::exit_plan_modes_plan_is_marked_proposed_and_a_todo_list_is_not`. A turn reads a file, then ExitPlanMode gives proposed true; TaskCreate and TaskUpdate do not | FAIL (no `proposed` in the payload) | PASS |
| `ledger::tests::proposed_plan_ledger_tests::a_proposed_plan_is_carried_on_its_item_and_a_todo_list_that_replaces_it_is_not` (Transcript::apply) | FAIL | PASS |
| `ledger::tests::proposed_plan_ledger_tests::the_windows_poll_keeps_each_turns_proposed_plan_proposed`. Two turns read through Session::poll should give [false, true] | FAIL | PASS |
| `messages::proposed_plan_answer_tests::a_proposed_plan_is_the_numbered_answer_even_when_the_turn_read_files`. Events go through the ledger to message_column: `/plan-answer` and ordinals, no `plan-head-word`, no `plan-marker` | FAIL ("the plain numbered list") | PASS |
| `messages::proposed_plan_answer_tests::a_plan_not_proposed_in_a_turn_that_read_files_keeps_its_card` (guard) | PASS | PASS |

The expected values come from the round's stated field (`"proposed": true`) and from Electron's answer and card classes, as the existing keys `plan-answer`, `plan-ordinal` and `plan-head-word` draw them.

Before the commit, the related set passed 657/657: my tests, claude_own_tools, the plan, steps_fold, speech_runs, cancellation, messages:: and activity_drawers tests, and type_tests plus keyboard_sheet (69 of these).

## Breaks
Every file was backed up in SCRATCH/bk-row50/p2b*, restored afterwards, and cmp "same" each time.

| # | Break | Caught by |
|---|---|---|
| p2b1 | claude_events: ExitPlanMode gets no mark | exit_plan_modes_plan_is_marked_proposed… |
| p2b2 | claude_events: every own-step tool (TaskCreate/TaskUpdate too) is marked | exit_plan_modes_plan_is_marked_proposed… |
| p2b3 | ledger apply ignores the mark | a_proposed_plan_is_carried…, the_windows_poll_keeps…, a_proposed_plan_is_the_numbered_answer… |
| p2b4 | ledger poll rebuild drops the mark | the_windows_poll_keeps… |
| p2b5 | messages.rs plan_is_the_answer ignores the mark | a_proposed_plan_is_the_numbered_answer… |
| p2b6 | **call site** messages.rs answer arm passes `index.saturating_sub(1)` | 18 existing tests (none of them mine) |
| p2b7 | **call site** messages.rs answer arm decides by `touched_nothing(items)` alone, the old rule inlined | a_proposed_plan_is_the_numbered_answer… |

The 18 existing tests that caught p2b6:
- messages::tests::a_plan_in_a_turn_that_did_work_keeps_its_label_counter_and_markers
- 4 messages::live_step_visibility_tests
- 7 plan_underway_tests
- 2 activity_drawers_orb_tests
- thread_items_port_tests::a_running_step_without_its_orb_keeps_the_20_box_and_no_ring
- 3 scenes::live_scenes_tests

My answer test did not catch p2b6, because in its items the plan comes first, so `index-1` saturates to the plan itself. That is why I added p2b7, a call-site break my test does catch.

## Pinned tests changed
None. No assertion was changed or loosened. No picture moved.

## nextest
Both runs are on /tmp/claude-0/wt-thread-cards-1: integration tests in 3 `--test` batches (57+14+22, all pass, exit 0), then `--lib --bins`.
- **Base 2f93faa6a:** 13492 run, 13480 passed, 12 failed, 69 skipped, exit 100. The file is SCRATCH/base34a2-nextest.txt.
- **Head 2a6bb887d:** 13497 run, 13484 passed, 13 failed, 69 skipped, exit 100. The file is SCRATCH/head34a2-nextest.txt.

These 12 fail on both:
- locust-core:
  - chat_apps::tests::reads_a_name_and_a_colon_or_a_comma_or_an_at_in_any_case_and_without_its_accents
  - chat_telegram_fmt::tests::names_each_teammate_by_a_command_telegram_allows
  - checkpoints::tests::unreadable_paths_are_skipped_not_fatal
  - edit_earlier::tests::a_write_that_fails_puts_the_ones_already_written_back_as_they_were
  - native::tests::quit_checkpoint::still_shuts_down_when_the_checkpoint_write_fails
  - runtime::process::tests::stop_kills_a_grandchild_the_run_started_not_just_the_process_it_launched
  - session_import::tests::imports_cursor_and_opencode_as_resumable_on_account_default_and_refuses_duplicates
  - session_import::tests::lists_huge_cursor_stores_from_metadata_and_keeps_missing_folders_visible
  - session_import::tests::reads_cursor_metadata_and_ordered_messages_without_changing_store_or_opening_config
- locust-native:
  - claude_cloud_panel::claude_cloud_panel_rows_tests::a_follow_up_on_this_computer_runs_claude_code_for_its_receipt
  - people_panel::team_screen_team2_tests::uses_the_same_waiting_words_as_home_for_a_question_a_command_and_another_approval
  - recovery_card::tests::resume_press_shows_the_refusal_on_the_pressed_card_only

**This one failed in the head run only:** locust-core `ledger::fall_off_tests::still_finds_an_ancestor_off_the_end_of_the_list`.
- Rerun alone on head, it failed 3 of 3. Rerun alone on base 2f93faa6a afterwards, it failed 2 of 2.
- It passed in the base full run about 1h40 earlier. It was also in round 34's base list (fcd0b1cbc) and in the earlier head run (64984c3a9).
- It writes 27 ledgers in one go and lists the newest 5, so it depends on timing and file times, and it touches nothing this piece changed.

## Warnings
These are `warning` line counts from `cargo build`, base 2f93faa6a vs head:

| Build | Base | Head |
|---|---|---|
| `-p locust-native` | 38 (rune 2, bin 34) | 38 |
| `-p locust-native --features locust-native/tooling` | 37 (rune 2, bin 33) | 37 |
| `-p locust-core` | 0 | 0 |

- The texts are identical once line numbers are stripped.
- The test builds, from the nextest logs, are also unchanged: core lib test 3, bin test 33, rune 2.

## Ledger, keys, disk
- From apps/native at head, `recount.py --check`, `marks.py --check`, `test-ledger.py --check` and `case-map.py --check` all exit 0. I added no `// case:` lines.
- Key-text grep over the added lines: no matches.
- Each new `#[path]` has `#[cfg(test)]` directly above it. The ledger test is `include!`d inside ledger.rs's test module, like its neighbours.
- Disk: 20G free at the start and 9.4G at the end. Nothing was deleted.

## Hunks needed in files I don't own
None. No keep-clear file was touched. Dot job 89's files, vendor/rune/text and the Cargo.toml files are untouched.

## Exec merge
e7760d415 was merged at about 05:00Z on 8 Dec (2f93faa6a), after the 03:16Z STATUS line that said #140 landed. It was clean and was pushed right away.

## Left
Nothing for piece 2. Round 34 Track A is now complete: pieces 0, 1, 2 and 3.

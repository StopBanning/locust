# speed-turn-end: O88, O72, O74, O240

Branch `batch/1215-speed-turn-end`, made from `origin/exec/native-engine` c479701e9.
HEAD `b6553fa9a`. `git status --short` is empty.

All counts below are counts of work: whole-ledger passes, `sync_all` calls, and git processes. None are timings.

## Commits, oldest first

| Commit | What it does |
|---|---|
| 91e2172e3 | O88 count test: a turn's end passes over its whole ledger 19 times, and one ledger's append waits for another's |
| ac7e804e0 | O88 fix: one queue per ledger, and its tail known from the last read, checked only past there |
| 1f2cd6c91 | O88 test: one ledger's writers share a queue under three spellings of its path |
| f5b4fe9d2 | O72 count test: a streaming turn syncs its ledger 144 times in a fraction of a second |
| 142842cf5 | O72 fix: a running turn's text and progress reach the drive within a second, not one flush a write |
| 9ce33d1f8 | O74 count test: a turn's end passes over its whole ledger 4 times, 7 on its own branch |
| 5885a4790 | O74 fix: a turn's end reads its ledger whole twice, not 9 to 16 times, while it holds the slot |
| 05c2412d3 | O74 tests: a writer hands on no tail for a ledger it broke or that was written beside it |
| ca04d400f | O240 count tests: 300 changed files cost 300 git diffs, run inside the ledger's queue, after the checkpoint |
| 1fc56b71c | O240 fix: a turn's changed files are diffed in one git diff, before the ledger's queue, and read at the start beside the checkpoint |
| 013d5e062 | O240 test: a change only in the index is diffed from the index in one batch |
| b6553fa9a | O240 fix: a Cursor turn reads its folder after its guard writes .cursor/cli.json, as before |

## Files touched

- `ledger_write.rs`, `disk_observation.rs`, and `native.rs` (the turn wind-down and the start snapshot only).
- New test files: `ledger_tail_tests.rs`, `ledger_sync_tests.rs`, `observed_patches_tests.rs` and `native/turn_end_reads_tests.rs`.
- Outside the owned list: one `mod` line in `native/tests.rs`. That file is native's own test list, and the new turn-end test needs the module's private helpers.
- Not touched: `ledger.rs`, `store.rs`, `long_answer_batch.rs`, and anything in `apps/native/src`. `parity/*.tsv` needed no rows (`case-map --write` left `cases.tsv` unchanged).

## Tests

### locust-core (`cargo test -p locust-core --no-fail-fast`)

| Run | Passed | Failed |
|---|---|---|
| Base c479701e9 | 8891 | 9 |
| Head | 8910 | 10 |

The 9 base failures are environment failures. They are the same on head:

- chat_apps reads_a_name…
- chat_telegram_fmt names_each_teammate…
- checkpoints unreadable_paths_are_skipped_not_fatal (this box runs as root)
- edit_earlier a_write_that_fails… (root)
- native quit_checkpoint still_shuts_down_when_the_checkpoint_write_fails (root)
- runtime::process stop_kills_a_grandchild…
- 3× session_import cursor tests

The tenth head failure is `ledger::fall_off_tests::still_finds_an_ancestor_off_the_end_of_the_list`. It is an environment flake, not caused by this branch:

- It uses only `std::fs::write` and `ledger::try_list_recent`, and no code this branch touched.
- `mission_tip` is written a moment after 25 other ledgers, and the list sorts by mtime and then by name.
- This filesystem's coarse mtimes make the files tie, so `mission_tip` sorts last and falls outside `limit 5`.
- Run alone on head, it failed 4 times out of 5. It passed in the base run by luck.

After the Cursor commit, `--lib native::` gave 350 passed and 1 failed (the base's quit_checkpoint).

### locust-native (`cargo test -p locust-native --features tooling --no-fail-fast`)

Head only. I did not run the base for this crate, so these failures are judged by cause, not against a base list.

This box had no GPU. The first run died at the window's drawing tests ("no GPU adapter", exit 2): the main test binary stopped after about 870 of 5,766 tests. I installed a software Vulkan driver (mesa lavapipe) and ran it again.

| Run | Passed | Failed |
|---|---|---|
| Head, with software Vulkan | 5829 | 8 |

The 8 failures:

- `claude_cloud_panel … a_follow_up_on_this_computer_runs_claude_code_for_its_receipt`: environment. On Linux the panel says Claude's cloud "opens on Windows and macOS so far".
- `recovery_card … resume_press_shows_the_refusal_on_the_pressed_card_only`: environment. It makes the ledger read-only and expects the append to be refused, but this box runs as root, so the write goes through. It fails alone too, and has the same cause as the base's `checkpoints` and `edit_earlier` root failures.
- Six `window_drive_tests` timed out under load in the full parallel run, with lavapipe drawing on the CPU. Each one passes run alone (`--exact`):
  - `a_copy_runs_changes_are_kept_into_the_folder_or_discarded`
  - `a_failing_check_shows_its_card_and_sends_back_to_fix`
  - `a_note_on_a_changed_line_goes_with_the_next_message_and_shows_under_the_bubble`
  - `a_pointed_part_goes_with_the_next_message_after_the_words_and_leaves_the_box`
  - `a_turn_started_outside_the_window_shows_its_card_on_the_board_and_allow_once_finishes_it`
  - `scout_fixes_settings_apply_and_skip_work_from_window_in_isolated_fix_root`

  These tests drive whole turns through the engine. Please watch them on the Mac gate.

Build warnings: only ones already there, in code this branch does not touch (vendored `rune` popup_menu, and `phone_section.rs` `set_test_ws_client`).

### Scripts

These all exit 0: `case-map.py --write`, which changed nothing, then `case-map`, `recount`, `marks` and `test-ledger` with `--check`. The builds show no new warnings.

## Counts before and after

| Finding | Measure | Base | Head |
|---|---|---|---|
| O88 | Whole-ledger passes for 8 end-of-turn appends (checkpoint, events, notes, edit check, host failure, peer links) on a 2,000-record ledger | 19 | ≤1 cold, 0 once known |
| O88 | An append on ledger B while ledger A's writer is paused | waits for A | does not wait |
| O72 | `sync_all` calls for a streaming turn (100 text batches and 40 tool rows) | 144 | ≤1 + the seconds elapsed (0–1 in the test) |
| O72 | Endings, answers, links, receipts, notes and headers synced before their write returns | yes | yes, tested per kind |
| O74 | Whole-ledger passes at an edit turn's end | 9 on base, 4 after O88 | 2 |
| O74 | Whole-ledger passes at an own-branch turn's end, with its receipt | 14 on base, 7 after O88 | 2 |
| O240 | `git diff` processes for 300 rewritten tracked files | 300 (up to 600) | 1 (≤2: worktree batch and `--cached` batch) |
| O240 | Git processes run while a ledger's queue is held at turn end | 1 per tracked changed file | 0 |
| O240 | Git processes for 3 index-only changes | 5 | ≤2 |
| O240 | The start's `git status` begun before the checkpoint read ends | 0 | 1 (not for Cursor) |

## How each fix works

### O88

`OneAtATime` is now one FIFO queue per ledger, keyed by the canonical path. All ledgers share a `RwLock`: path writers take it for reading. The answer writer (`tail_writer_turn`) has no path, so it takes it for writing and still waits for everyone.

Each ledger's tail is remembered, keyed by:

- (dev, ino), length and mtime
- its last 4 KiB
- its sequence, schema, checkpoint, last event, max ledger and run-end state

An append checks only the bytes past the known end, by the reader's own rules (`recover`'s header, sequence, schema, body type, peer decode, host-failure shape and `checkpoint_record_fits`). Anything unexpected falls back to a whole read with `recover`. That includes:

- a different inode or a shorter file
- a changed mtime at the same length
- a record that fails a rule

A ledger that is already broken goes to each appender's old whole-read path, with the same refusal words.

### O72

`LedgerWriter` syncs before `lines()` returns whenever any record in the batch `must_sync`. That means every record except a `mission.event` of these kinds:

- message.delta
- tool.started, tool.completed, tool.failed
- step.started, step.completed, step.failed
- plan.updated

Those kinds are queued to one process-wide `ledger-sync` thread, which syncs within `SYNC_WITHIN` (1 s). A writer also syncs what waits when it is dropped. Headers, endings (`run.completed`, `run.failed`, `run.cancelled`, and any other type), approvals, answers, receipts, checkpoints, notes and links all sync before the write returns. The appenders outside `LedgerWriter` still sync every write.

### O74

A turn's `LedgerWriter` follows its own records through the same `TailState` rules. As it lets go, it hands the tail to the cache, but only if:

- it was not poisoned, and
- the file length equals the bytes it wrote.

The wind-down now:

1. reads the run's events with one tail poll (`turn_events`), not `turn_records`' two passes;
2. gives `checkpoint_turn` the transcript the end already read;
3. reads the run's outcome from the known tail (`run_end_of`).

### O240

`observed_patches` makes one `git diff --no-renames --src-prefix=a/ --dst-prefix=b/ -- <paths>` call and splits it by `diff --git` section. Paths with no worktree diff get one `--cached` batch.

A file falls back to its own diff when:

- its name is quoted or odd,
- its section is unmatched, or
- the batch fails.

Patches are capped at 50 files (`MAX_OBSERVED_PATCHES`), and every changed file still gets its row. The patches are computed before `append_events`, so no git runs inside the ledger's queue.

The start's `snapshot_workspace` runs on its own thread while the checkpoint is read. Cursor and read-only turns are the exceptions:

- Cursor keeps the old order, because its guard writes `.cursor/cli.json` first.
- Read-only turns take no snapshot, as before.

## Breaks (all caught)

### O88

- B1, one process-wide queue again: caught by `an_append_on_one_ledger_does_not_wait_for_an_append_on_another`.
- B2, the known tail never used: caught by `a_turns_end_reads_its_ledger_whole_at_most_once_…`.
- B3, records past the known end not checked: caught by `a_tail_known_from_before_is_checked_past_there_as_the_reader_checks_it_whole`.
- B4, queue keyed by the path's spelling: caught by `writers_on_one_ledger_still_go_one_at_a_time_however_its_path_is_spelt`. My first version used `a/./b` and missed it, because `PathBuf` treats that as equal to `a/b`. The test now uses `..` and a symlink.
- B5, the answer writer sharing the gate instead of taking it all: caught by `one_at_a_time_tests::every_ledger_writer_that_reads_the_tail_waits_its_turn`.
- B6, call site: `append_note` sent to its whole-read fallback: caught by `a_turns_end_reads_its_ledger_whole_at_most_once_…`.

### O72

- B1, nothing must sync: caught by `a_new_ledgers_header_is_synced_as_it_is_made`, `answers_links_receipts_and_notes_are_synced_before_their_write_returns` and `every_ending_is_synced_before_its_write_returns`.
- B2, everything syncs (the base): caught by `streamed_text_and_progress_are_synced_about_once_a_second_not_once_a_write`.
- B3, `run.completed` allowed to wait: caught by `every_ending_is_synced_before_its_write_returns`.
- B4, no sync when a writer lets go: caught by `a_writer_syncs_what_waits_as_it_lets_go`.
- B5, no flusher thread: caught by `text_with_nothing_after_it_is_synced_within_about_a_second`.
- B6, call site: a batch syncs only when all its records must: caught by `every_ending_is_synced_before_its_write_returns`.

### O74

- B1, no tail handed on: caught by `a_turns_end_reads_its_ledger_whole_at_most_twice` and `an_own_branch_turns_receipt_reads_the_ledger_no_more`.
- B2, the writer's records taken into the tail unchecked: caught by `a_ledger_its_own_writer_broke_is_never_written_past`.
- B3, events read with `turn_records`' two passes again: caught by both turn_end_reads tests.
- B4, call site: the receipt not given the end's transcript: caught by `an_own_branch_turns_receipt_reads_the_ledger_no_more`.
- B5, the run's outcome misread from the tail: caught by the same test.
- B6, a tail handed on for a file written beside the writer: caught by `a_ledger_written_beside_its_writer_is_read_whole_after_it`.

### O240

- B1, no cap on patches: caught by `three_hundred_rewritten_files_cost_two_git_diffs_not_three_hundred`.
- B2, every path diffed alone: caught by the same test.
- B3, section names cut short: caught by the same cost test. The fallback stays correct, so only the cost shows the break.
- B3b, every file given the whole batch: caught by `each_file_gets_the_patch_its_own_diff_gives`.
- B4, call site: patches made inside `append_events`: caught by `a_turns_end_runs_no_git_while_it_holds_its_ledgers_turn`.
- B5, the start's git status taken after the checkpoint: caught by `a_turns_start_reads_the_folder_while_the_checkpoint_does`.
- B6, index-only changes not asked of the index: caught by `a_change_only_in_the_index_is_diffed_from_the_index_in_one_batch`. It was missed at first, because the per-file test's quoted names took the one-path fallback, so I added this test.

## Visible behaviour (Electron referee)

- **O72:** streamed text and tool rows reach the screen without waiting for a flush per write. The only weaker case is a crash: after one, at most about the last second of text and progress may be missing. Endings, approvals, answers, receipts, checkpoints and headers are never lost this way. A queued message and the "already running" refusal are unchanged.
- **O88:** a turn's end on one conversation no longer waits for another conversation's write.
- **O74:** the slot is released sooner, because the end does fewer reads. Nothing moved past the slot release. The disk observation, edit check and commit still land before a queued message starts, so a queued message sees them as before.
- **O240:**
  - The changed-files list is unchanged up to 50 files. Past 50, the extra files show "changed on disk" with no patch.
  - Patches always use `a/` and `b/` prefixes. Only a user with `diff.noprefix` set would see a difference.
  - At the start, the folder snapshot overlaps the checkpoint read. Cursor and read-only turns keep the old order.

## Left undone

- `store.rs` `save_json` and the per-blob syncs in `checkpoints.rs` are unchanged. O72 did not need them, and `checkpoints.rs` is not mine.
- `approval_record_note::append_approval_record` still reads the whole ledger under the global write lock. It is not mine; it could move to a path-scoped turn.
- The 2 passes left at a turn's end:
  - `turn_events`, a one-pass poll of the run's events;
  - `read_transcript` for the end's own transcript.

  Getting to 1 would mean the poll feeding the transcript, which is in `ledger.rs`.
- `cargo fmt --check` shows diffs that were already on the base, for example in `build.rs`. I did not reformat.

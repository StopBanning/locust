# Turn foot: draw only the notices Electron keeps (asks row 44)

Branch `batch/1207-turn-foot` from `origin/exec/native-engine` (26d0e150e). HEAD **d304d5449**. `git status --short`: clean.

## The Antigravity case: why it showed
The cause: an Antigravity `antigravity.rereading` warning ("…read this whole conversation again 3 times… press Stop and
send "continue" later") that arrives after a **thought with words**, before any reply or tool. Electron counts that
thought as the work beginning (missionView.ts:3621, a step that is not the turn opening, and :3726, a thought with
words or of ≥1s), so the warning becomes a **thread row** (:3909), never a foot notice (:3883). Rust's thread counted
only `message.delta`/`tool.*` as work (ledger.rs:1321), so it drew no row. Rust's foot had **no** work-began gate
(activity_trace.rs:69 took every diagnostic), so the warning was drawn under the foot line with the "Antigravity" label
and its 2px bar. An existing Rust test pinned exactly this shape (`antigravity_rows_read_like_claude_tests.rs`
`reads_as_a_wait_on_that_helper…`, from a real agy record) and asserted the warning sat in `trace.notices`. Its Electron
original only asks that the thread holds the sentence. I did not have Big Brother's record itself, so this is the
reason the code and that test show, not a replay of the record.

## Electron gates vs Rust (before this change)
| Electron gate | Electron | Rust before | Rust now |
|---|---|---|---|
| Setup note dropped | missionView.ts:3840 | yes, activity_trace.rs:69 | `notice_places`, activity_trace.rs:69 |
| `keptForTheRecord` | :1456, :3856 | yes, activity_trace.rs:15, :69 | same, :69 |
| Host receipts (turn_checkpoint/carry_on/check_fix) never remarks | :3863 | yes, wider (all `host.*` dropped) | kept wider (see Left) |
| Said once a turn, against the foot and the thread's rows (`noticeKey`) | :3877-3879 | **no** (only removed if a Note matched, ledger.rs:1868) | activity_trace.rs:69-70 |
| Only before work, or an unknown record, reaches the foot | :3883 | **no** | activity_trace.rs:71-75 |
| `.runtime_error/.notification/.context_compacted` before work → thread, not foot | :3883 | partly (compacted only) | :72 |
| A turn opening is not work | :3618-3621 | **no** (no gate) | :51 |
| workBegan by non-helper tool / step / thought / plan | :3406, :3621, :3726, :3795 | **no** | :47, :51, :58, :61 |
| A limit card already names it → not a row | :3908 | yes, for quota (ledger.rs:1585) | also in the walk, :76 |
| `saidBefore` (an earlier turn's foot) | :3199, :3900, Thread.tsx:1292-1301 | yes, ledger.rs:1055-1060, 2588-2659 | unchanged |
| No-work turn: the foot's notices become rows once ended | :4170-4182 | yes, ledger.rs:1777 (all diagnostics) | unchanged (see Left) |
| Post-work remark at any level is a thread row | :3909, ThreadItems.tsx:1456 | warning/error only | + Electron's Thread place, ledger.rs:1607-1610 |

## What changed
- `core/src/activity_trace.rs`: `NoticePlace {Nowhere, Foot, Thread}`, `notice_places(events)` (buildThread's walk,
  one place per event) and `foot_notices(events)`. `activity_trace_of` reads `trace.notices` from `foot_notices`.
- `core/src/ledger.rs`: the thread also draws a diagnostic that Electron places as a thread row (a note too, not only
  warnings and errors; never `host.*`), so nothing that leaves the foot goes missing. The existing Rust gate still adds
  its own rows, so no existing row was taken away.
- Window: no drawing change. `finished_runtime_notices` (messages.rs:503, `lc-shellnotice`) still draws the notices
  that survive.
- Two existing tests asserted the old placement, which Electron contradicts. They now assert Electron's placement and
  check the sentence is said exactly once, which is no looser than before:
  - `src/ui/antigravity_rows_read_like_claude_tests.rs` `reads_as_a_wait…`: now one warning row in the thread and none under the foot.
  - `core/src/quota_readings_tests.rs` `leaving_the_readings_out…`: a remark after the work is now one thread row. I
    added a before-the-work variant, which still reaches the foot with the readings left out.
- `parity/tests.tsv`: the new test files are added to missionView.test.ts's rust column.

## Tests (new: 13 core + 2 window)
`core/src/turn_foot_notice_tests.rs` (each has a `// case:` line naming the Electron test or file:line):
- a remark made after the work began is a thread row, never the foot (case missionView.test.ts:1500);
- a note made after the work began is a quiet row (case :3909, ThreadItems.tsx:1456);
- a remark made before the work stays under the foot (case missionView.test.ts:3297);
- a turn opening is not work yet (case :3618-3621, test :1442);
- a thought or a plan begins the work (case :3700-3726, :3795);
- a helper's call does not begin the work (case :3386-3404);
- a sentence is said once a turn (case :3877-3879);
- a sentence the thread already said is not repeated under the foot (case :3879);
- the run in trouble before any work is a row (case :3883, test :1449);
- a limit card's sentence is neither a row nor a foot notice (case :3904-3908);
- receipts and records kept are never remarks (case :3863, :3856).

`src/ui/turn_foot_notice_tests.rs`, drawn through `message_column`'s element tree as `turn_foot_tests` does:
- a finished Antigravity turn whose remark Electron keeps off the foot draws the foot line and nothing under it: no
  `/notice/` key, no "Antigravity" label, and the sentence once as a thread row (case: asks row 44, :3883, test :1500);
- the control: a remark made before the work is still drawn under the foot with "Antigravity" (case: test :3297).

## Runs
- `scripts/linux-tests.sh` (both crates, this container after `apt-get install libasound2-dev libxkbcommon-dev sqlite3`):
  13083 tests. 11020 test lines ok, 46 picture tests among them; 11 failures, all accounted for:
  - 2 were mine and are fixed: my UI test keyed on `/turn-foot`, and the Antigravity test above.
  - **8 fail on the base too.** Checked by stashing my changes and rerunning them:
    - core: `checkpoints::unreadable_paths_are_skipped_not_fatal`, `edit_earlier::a_write_that_fails…`,
      `native::tests::quit_checkpoint::still_shuts_down…`
    - window: `effort_slider::the_mounted_thumb_stretches…`, `main_headless_engine` ×2, `rune_glyph_gradient`,
      `rune_liquid_surface`
  - 1 is flaky: `phone_anywhere_tests::pairs_one_phone_per_code…` failed once under full load and passed 3/3 alone,
    both on the base and with this change.
- An earlier plain `cargo test -p locust-core`, before sqlite3 was installed, also failed `session_import` ×3,
  `chat_apps`, `chat_telegram_fmt` and `ledger::fall_off_tests`. All of these fail on the base too, and none failed in
  the linux-tests run.
- Targeted after the final code: core 185 passed, window 228 passed.
- `python3 scripts/{recount,marks,test-ledger}.py --check`: all 0.
- Warnings: identical to the base (core lib test 5, core lib 3, rune 2, native bin test 42). Zero new.
- Pictures: none changed, none re-locked.

## Breaks (each undone)
1. Remove the work-began foot gate (activity_trace.rs:72 `!work_began` → `true`). Caught by 5:
   `a_helpers_call…`, `a_note_made_once…`, `a_sentence_a_limit_card…`, `a_thought_or_a_plan…`, `a_turn_opening…`.
2. Count the turn opening as work (:51). Caught by `a_turn_opening_is_not_work_yet` and the existing
   `runtime_notice_tests::says_a_notice_raised_before_any_work…`.
3. Remove said-once-a-turn (:70). Caught by `a_sentence_is_said_once_a_turn…`.
4. **Call site** activity_trace.rs:152: put the old all-diagnostics filter back. Caught by `a_sentence_a_limit_card…`
   and `a_sentence_is_said_once…`.
5. **Call site** ledger.rs:1610: drop the thread-row widening. Caught by the existing
   `quota_readings_tests::leaving_the_readings_out…`, `a_note_made_once…` and `a_turn_opening…`.
6. Let a helper's call count as work (:47). Caught by `a_helpers_call_does_not_begin_the_work`.
7. Both call sites back to the old code (the original row-44 behaviour). Caught in the window crate by
   `turn_foot_notice_tests::a_finished_turn_whose_remark…` and `antigravity_rows…::reads_as_a_wait…`.

## Left
- **Rust still drops every `host.*` remark from the foot.** Electron keeps a pre-work `host.shared_workspace`,
  `host.folder_moved`, `host.relay_ended` or `host.approval-not-recorded` at the foot, and a post-work one as a row.
  Here Rust draws less than Electron, which is a separate question from this ask.
- **The no-work path still promotes a pre-work remark that an earlier turn already said.** Electron drops it before
  promotion (:3900, then :4180); Rust's ledger.rs:1777 has no `saidBefore` check.
- **Rust's thread still counts a reply (`message.delta`) as work**, where Electron does not. The existing test
  `before_any_work_only_trouble…` pins that, so I left it. Effect: a remark made after a reply but before any tool or
  step is a thread row in Rust, where Electron would put it under the foot.
- Not touched: `reply_actions.rs`, `main.rs` markdown_style, the "Edited N files" card, the sidebar and header controls.

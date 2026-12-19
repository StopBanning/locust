# claude-models-1: the catalog test no longer sees another test's Claude list (send-back fix, 19 Dec)

**Head: duet/claude-models-1 cced117bd** (merge of exec 4d9093cb1 as c322c72be, then the fix). Nothing changes in the app:
the fix only matters under test. Merged clean; the guard, warnings gate and ledger checks pass.

## What changed
- `core/src/models.rs`: under `cfg(any(test, feature = "test-hooks"))`, `own_claude_listed_for_this_thread()` gives
  the calling thread a Claude list and a read-again count of its own, starting from none, until its guard
  (`OwnClaudeListed`) drops. While a thread holds one, `claude_listed()` (what `catalog` reads), `adopt_claude_listed()`
  and `catalog_changes()` use it and leave the session's `CLAUDE_LISTED`, `CATALOG_CHANGES` and the kept catalog alone.
  So no test writes the process-wide store, and every other test reads the catalog with nothing adopted. Without a
  thread's own (always, in the shipped build) the code runs exactly as before. `forget_claude_listed_for_test` is
  removed (nothing uses it now).
- `core/src/claude_lists_its_models_tests.rs`: the handshake test takes its own list in place of the `Forget` reset
  guard. New test `a_list_one_test_adopted_is_never_in_the_catalog_a_test_beside_it_reads`: one thread adopts and
  holds its list while another reads the catalog. That thread gets the copied table's four Claude rows (Haiku 5.5, not
  Haiku 6), and its read-again count doesn't move.
- `src/ui/claude_models_read_again_tests.rs`: the window's read-again test takes its own list too (it adopted on the
  shared store before). `PutBack` now resets only the model-read stand-in.
- No assertion was loosened, and no ledger row changed (case-map, recount and all four checks exit 0 with nothing to
  write).

## Red, then green
- `cargo test -p locust-core --features locust-native/tooling` is refused by cargo ("package 'locust-core' does not
  contain this feature"). So every one-process run is plain `cargo test -p locust-core`, as CI runs it.
- The race in one process, forced to happen: `cargo test -p locust-core --lib -- --exact --test-threads=2` on the
  handshake tests `claude_code_is_asked_once…` and `once_claude_code_has_listed…` plus
  `models::tests::the_catalog_matches_electrons_model_for_model`.
  - Before the fix (c322c72be): failed 3 of 3 with `"this Mac": how many left: 104 right: 103`, the CI failure.
  - After: passed 5 of 5.
- New test, with a stub guard on the old store: failed, the test beside it read `("haiku", "Haiku 6")`. With the fix it passes.
- Full one-process `cargo test -p locust-core --no-fail-fast`, run once before and 3 times after:
  - Before: the catalog test happened to pass (the race needs the timing), with 11 failures.
  - After, all 3 runs: the catalog test and the new test pass. Runs 1 and 2 have the same 11 failures by name. Run 3 has
    those 11 plus `phone_anywhere_tests::gives_a_phone_the_away_key…`, which isn't in this change. It passed 3 of 3 run alone.
  - Those 11 are the same 11 locust-core names that fail on base nextest (base39): environment failures on this box.
  So the one-process run still exits 101 here, for those 11 only.

## Breaks (5, each backed up to r38fix/bk-a, restored, cmp equal)
Each was checked with one-process `cargo test -p locust-core --lib -- models::` and the forced race; each built this
worktree's locust-core.
1. Call site: `catalog` reads the session's list instead of `claude_listed()`. Caught by the new test (it reads the
   copied table) and by `once_claude_code_has_listed…` (Claude Code's names missing after the handshake).
2. A thread's own adoption also writes the session's list. Caught by the new test and by
   `the_catalog_matches_electrons_model_for_model` (104 vs 103), in the plain one-process run and in the forced race.
3. `catalog_changes` ignores the thread's own count. Caught by `once_claude_code_has_listed…`: the window is no longer
   told to read again.
4. A new list on the thread's own leaves its count where it was. Caught by `once_claude_code_has_listed…`.
5. Call site, test side: the handshake test without its own list. Caught by `the_catalog_matches_electrons_model_for_model`
   (104 vs 103), in both runs.

## Checks on cced117bd
- lib+bins nextest with tooling: 15103 run, 15090 passed, 13 failed, 94 skipped, exit 100. The 13 failures are
  the same names as base39 (15045 run, 13 failed): no failure only on head. The three tests this touches pass, and so
  does the window's `claude_models_read_again_tests`.
- Integration tests (tests/*.rs, 9 batches of 4): 99 of 99 passed, every batch exit 0 (base39: 99 of 99).
- Product-warnings gate (release, alone): build 0, gate 0, "none outside the listed files (2 left in them)", 3
  warnings, the same as base.
- `node _tools/public-guard.mjs --range origin/exec/native-engine..HEAD`: exit 0. No key-shaped text in the diff.
- Ledger: `case-map.py --write`, `recount.py` and the four `--check` scripts all exit 0.
- Files touched: only claude-models-1's own (models.rs and its two test files). No keep-clear file, Cargo.toml or vendor.

# tests-1 (areas/t1.txt): tests that would still pass with the guarded thing broken

Code judged: `apps/native` as it lay on disk (commit 0966096ac plus other people's uncommitted edits).
Paths below are under that folder. All 18 files read whole. **Nothing was built or run.** Every "would slip" comes from reading
the test against the product code and grepping for another test that would catch it. The suggested assertions were not compiled.

"Sure" means: sure the one-line fault passes the tests I could find.

## The list, worst first

| # | Test | Product line | What could break unseen | Sure |
|---|---|---|---|---|
| 1 | cloud_turns_tests.rs:526 | cloud_turns.rs:657-667, 1871 | a cloud change that did not fit is called Home | high |
| 2 | phone_anywhere_tests.rs:2597 | phone_anywhere.rs:673, 753, 2974 | a message left from the phone is sent twice after a restart | high |
| 3 | approval_rules_cases_tests.rs:250 | approval_rules.rs:117 | a saved "never" is walked round with a pipe, `&`, newline or backtick | high |
| 4 | worktrees_tests.rs:337 | worktrees.rs:23 | a repository's own program runs when a diff is drawn | high |
| 5 | turn_undo_port_tests.rs:717, :600 | ui/turn_undo.rs:318-322 | Undo on an older card undoes another turn | high |
| 5b | ui/agent_accounts_card_tests.rs:167 | ui/agent_accounts_card.rs:674 | Delete removes the first account, not the one asked about | high |
| 6 | cloud_turns_tests.rs:408 | cloud_turns.rs:1470 | a follow-up in another folder is applied to the old folder | medium-high |
| 7 | approval_rules_cases_tests.rs:263 | approval_rules.rs:300, 303 | a "never" on a file missed by letter case or an outside path | medium-high |
| 8 | phone_anywhere_tests.rs:1952 | phone_anywhere.rs:1273 | a removed phone comes back after a restart | high |
| 9 | phone_anywhere_tests.rs (all) | phone_anywhere.rs:1716 | the phone link's secrets saved readable by other users | high |
| 10 | profile_sync_tests.rs:244 | profile_sync.rs:664-681 | pieces removed before the new list is up | high |
| 11 | profile_sync_tests.rs:268 | profile_sync.rs:764-788 | a long conversation never restores | high |
| 12 | cloud_turn_port_tests.rs:286, :318, :416 | the card's host calls | the card acts on another turn | medium |
| 13 | phone_anywhere_tests.rs:2290 | the part joiner and splitter | long text arrives altered | medium |
| 14 | cloud_turns_tests.rs:887 | cloud_turns.rs:2116-2120 | an attachment arrives empty | high |
| 15 | phone_anywhere_tests.rs (none) | phone_anywhere.rs:2635, 2741 | a stale request is acted on | high |
| 16 | profile_sync_tests.rs:469 | profile_sync.rs:926-935 | deleted conversations stay on the relay | high |
| 17 | checkpoint_retention_tests.rs:319, :108, :332 | checkpoint_retention.rs:449, 409, 235 | undo copies removed on a half-read or odd clock | medium |
| 18 | worktrees_tests.rs:417 | worktrees.rs:926, 931 | a file over 50 MB is committed | high |
| 19 | cloud_task_service_tests.rs:168 | cloud_task_service.rs:699 | a Codex cloud change applied in the wrong folder | high |
| 20 | keyboard_audit_tests.rs:98-155 | every control in the window | 15 tests that assert nothing | high |
| 21 | approval_one_path_tests.rs:200 | approval.rs:1434 | a question answered by an earlier Always | medium |
| 22 | approval_rules_cases_tests.rs:342 | approval_rules.rs:282 | a rule for one connector covers another | high |
| 23 | store_windows_tests.rs:739 and others | store_windows.rs:590 | Windows race tests that may not have raced | medium |
| 24 | phone_anywhere_tests.rs:1885, cloud_turns_tests.rs:932 | - | two smaller ones | medium |

## Details

### 1. A cloud change that does not fit is never tried
`brings_it_home_on_apply_and_the_copy_starts_again_from_what_was_brought`. `with_world`'s `git_run` (:303) answers code 0 to everything.
- **Slips:** at cloud_turns.rs:1871, `let _ = apply_here(...)`, or dropping either `code != 0` check at :658 / :665.
- **The person meets:** the card says the change is home, the folder has nothing, and `settle` has moved the cloud copy on, so it cannot be brought again.
- **Tried to prove wrong:** grepped "no longer fits" and "could not be applied": product code only. The window fixture (cloud_service/window_fixture.rs) runs real git but no test there makes the patch fail.
- **Stronger:** give `with_world` a variant whose `git_run` is
  `if args[0] == "apply" { Ok(Ran::new(1, "", "patch does not apply")) } else { Ok(Ran::new(0, "", "")) }`, then after prepare and settled:
```rust
let CloudTurnAction::Err { message } = turns.apply("mission_1") else { panic!("called home") };
assert!(message.contains("no longer fits"), "{message}");
assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::There);
assert!(!computers.calls.borrow().iter().any(|c| c == "settle"));
```
  Run it again failing only the `apply` without `--check`, expecting "could not be applied".

### 2. "Never sends one twice" never restarts
`never_sends_one_twice_even_when_the_relay_hands_the_same_note_back_again`. Both copies reach one running computer in one go.
- **Slips:** dropping the `notesTaken` line in `to_json` (:673), not reading it back (:753), or moving `self.persist()` (~:2974) below `deliver`. The code's own comment says that order is what stops a second send after a crash.
- **Tried to prove wrong:** no test file mentions `notesTaken`; others only build `notes_taken: Vec::new()`.
- **Stronger:** keep a clone of `same`; after the existing assertion:
```rust
pc.dispose();
until(3_000, || relay.room.lock().unwrap().pc_peer_id(None).is_none());
off.session.send_note(same_again, None, "n3");
let pc = make_pc(&relay, off.dir.path().clone(), FakeCalls::new(), None, None, None, Some(deliver.clone()));
pc.load();
until(3_000, || { ask_n += 1; off.session.my_notes(&format!("chk{ask_n}")).is_empty() });
assert_eq!(deliver.1.lock().unwrap().len(), 1, "sent again after a restart");
```
  For the order, record a flag in the stand-in `deliver` and check it on the test's own thread. (An assertion inside `deliver` would be swallowed: the product catches a panic there and marks the note "failed".)
```rust
let saved_first = Arc::new(AtomicBool::new(false));
// in the closure: saved_first.store(std::fs::read_to_string(&file).is_ok_and(|t| t.contains(&nid)), Ordering::SeqCst); NoteDelivery::Sent
assert!(saved_first.load(Ordering::SeqCst), "delivered before it was written down");
```

### 3. A saved "never" is tried with three separators out of eight
`is_denied_when_any_simple_part_of_it_matches_a_deny_and_deny_wins_over_allow` uses `;`, `&&`, `$(`.
- **Slips:** taking `\|`, `&`, `\r`, `\n` or the backtick out of the regex in `simple_parts` (:117). (`||` and `&&` on their own are still split by the single forms.)
- **The person meets:** "never run rm" does not stop `git status | rm x`. With no earlier Always it falls to a card. If they chose Always on a Claude command earlier in the run (key `claude:Bash`, approval.rs:1306), it runs: the only other stop, `command_reach`, knows kill and shutdown commands, not `rm` or `git push`.
- **Tried to prove wrong:** the compound test at ~:225 covers only "no Allow applies", through a different regex. No other deny test uses these.
- **Stronger:**
```rust
for text in ["git status | rm x", "git status || rm x", "git status & rm x", "git status\nrm x", "git status\rrm x", "echo `rm x`"] {
    assert_eq!(bash(&h, text), "deny", "{text:?}");
}
```

### 4. Only one of the two ways a repository can name a diff program
`never_runs_a_program_the_repository_names_to_draw_a_diff` sets `diff.external` and calls `review` only.
- **Slips:** dropping `"--no-textconv"` from `PLAIN_DIFF` (worktrees.rs:23, used at :972 and :996). A textconv command in git config then runs when the person opens the diff.
- **Tried to prove wrong:** textconv is tested for desk_files, observed_patches and git_reads, not here.
- **Stronger:** before `Manager::new`, also:
```rust
std::fs::write(root.0.join(".gitattributes"), "*.py diff=mark\n").unwrap();
git(&["add", "."], &root.0); git(&["commit", "-q", "-m", "attributes"], &root.0);
git(&["config", "diff.mark.textconv", &format!("sh -c 'echo ran > \"{}\"; cat \"$1\"' --", marker.display())], &root.0);
```
  and after `review`: `manager.turn_diff("tm_wren", &review.turns[0].sha).unwrap(); assert!(!marker.exists());`

### 5. Undo is never pressed with two turns on screen
`job210_finished_card_retries_undo_during_a_follow_up` stops at the ask. `two_undo_cards_keep_independent_confirmations...` (:600) presses only ask and keep. Every test that presses `/undo-go` (turn_undo_tests.rs:121, 166, 178; job242_b2.rs:91; turn_undo_port_tests.rs:501, 516) has one turn.
- **Slips:** at ui/turn_undo.rs:320, passing the newest turn's id instead of the card's `run`.
- **Stronger:** at the end of job210 (the older turn rewrote report.md from "x" to "late record"):
```rust
press(&mut rt, "/undo-go");
received.recv_timeout(Duration::from_secs(30)).expect("Undo's answer");
rt.frame(0.0);
assert_eq!(std::fs::read_to_string(work.join("report.md")).unwrap(), "x\n", "the older card undid its own turn");
```
  That catches the newest-id fault, as the live turn has no record. A second test with two finished turns should assert the newer turn's file is untouched.

### 5b. Deleting the second of two accounts is never tried
`the_delete_confirmation_stays_below_the_account_you_picked` asks on an account but never presses Delete. Elsewhere: account_runtime_mount_tests.rs `delete_this_account_removes_just_the_account_it_named` has two accounts and deletes the first; its job247 test and window_drive_tests.rs:4327, :4876 have one.
- **Slips:** at ui/agent_accounts_card.rs:674-675, removing the first account in the list instead of `asked_for.id`. The person loses the wrong sign-in and its home folder.
- **Stronger:** in `delete_this_account_removes_just_the_account_it_named`, add `kept` first and `only` second; the same last line, `assert_eq!(store.list().unwrap(), [kept])`, then catches it.

### 6. A follow-up is only ever sent from the same folder
`carries_on_in_the_conversations_own_copy_on_the_next_turn_without_bringing_the_folder_again`.
- **Slips:** dropping `&& prev.folder == folder_str` (cloud_turns.rs:1470). The new folder is never brought, and Apply writes to the old one.
- **Tried to prove wrong:** grepped the cloud test files for a second folder: none.
- **Stronger:** prepare mission_2 with `follows: Some("mission_1")` and `folder: &folder.join("other")` (created first):
```rust
assert_eq!(computers.calls.borrow().iter().filter(|c| c.starts_with("bring:")).count(), 2);
assert_ne!(turns.of("mission_2").unwrap(), turns.of("mission_1").unwrap());
```

### 7. A "never" on files: letter case and outside paths
`is_matched_case_blind_only_in_a_windows_folder...` tries only Allow rules.
- **Slips:** changing `true` to `case_blind` at approval_rules.rs:300 or :303, or dropping the second half (`|| paths.iter().any(...)`). On a Mac, `src/SECRETS/key.ts` is the same file as the denied one.
- **Tried to prove wrong:** in the approval test files the only file deny is `src/secrets/**`, always spelled that way.
- **Stronger:**
```rust
assert_eq!(edit(&h, "/work/src/SECRETS/key.ts", "/work"), "deny");
save(&h, RuleEffect::Deny, RuleKind::Edit, "/etc/**", None, None);
assert_eq!(edit(&h, "/ETC/hosts", "/work"), "deny");
```
  The capitals matter: `/etc/hosts` would still pass with :303 made case-sensitive.

### 8. A removed phone is not looked for on disk
`closes_a_removed_phone_and_forgets_every_phone...` checks memory, then turns the feature off, which deletes the file anyway.
- **Slips:** dropping `self.inner.persist()` in `remove` (:1273). The phone, with its keys, is back after a restart.
- **Stronger:** after `pc.remove(&phone.device)`:
```rust
assert!(!std::fs::read_to_string(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap().contains(&phone.device));
```

### 9. The phone file's permissions are never checked
Every phone test passes `protect_file: Some(|_| Ok(()))` or `None`. The real window passes `None` (ui/phone_section.rs:1412), so `opts.mode(0o600)` (:1716) is the only protection.
- **Slips:** dropping that line.
- **Stronger (unix), after `set_enabled(true)`:**
```rust
use std::os::unix::fs::PermissionsExt;
assert_eq!(std::fs::metadata(dir.path().join(PHONE_ANYWHERE_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
```

### 10. Profile sync: the name promises an order, the body counts
`removes_the_pieces_of_a_conversation_deleted_since_once_the_manifest_no_longer_names_them` asserts one fewer piece.
- **Slips:** moving the remove loop above `remote.put(&mid, ...)`. If the list then fails to send, the relay copy names pieces that are gone and cannot be restored. Removing the wrong piece also passes.
- **Stronger:** a remote that forwards everything but fails `put` for `manifest_id()`:
```rust
assert!(matches!(push_profile(&profile.0, &failing), SyncPushed::Err { .. }));
assert_eq!(relay.held.lock().unwrap().len(), before, "nothing removed until the list is up");
```
  After the good push, `pull_profile` and check mission_a reads back.

### 11. The conversation cut in two is never put back together
`cuts_a_big_conversation_into_pieces_and_sends_again_only_the_piece_that_grew`.
- **Slips:** any fault joining more than one piece on pull. The hash check turns it into a refusal, not silent damage, but every profile with a long conversation would refuse to restore.
- **Stronger:** at the end, pull into a new folder and
```rust
assert_eq!(fs::read_to_string(folder.join("profile/mission-ledger/mission_a.jsonl")).unwrap(), format!("{}y", "x".repeat(CHUNK_BYTES + 10)));
```
  Also untested: a file that shrank, so its extra pieces should go (`start_idx`).

### 12. The cloud card's stand-in ignores which turn it was asked about
`impl Host for Cloud` (cloud_turn_port_tests.rs:30-42) takes `_: &str` for patch, apply, discard and pull_request.
- **Slips:** the card passing another turn's id. cloud_window_continuous_tests.rs checks the real receipt, for a window with one turn only.
- **Stronger:** push the id into a `Mutex<Vec<String>>` in each method; `assert_eq!(*c.asked.lock().unwrap(), ["mission_1"])` after the one apply, the one discard and the one send.

### 13. Long phone frames are checked by id, not by text
`takes_a_browsers_frames_only_once_full_window_is_on...`. **Slips:** text changed inside a value during splitting or joining; most losses would break the JSON and be seen.
- **Stronger:**
```rust
assert_eq!(desk.0.lock().unwrap()[2].1[0]["args"], json!(json!(["x".repeat(300_000)]).to_string()));
assert_eq!(parsed["items"][0]["value"], json!(json!("y".repeat(500_000)).to_string()));
```
  The test also never turns full window off again and tries a frame.

### 14. Attachments: only the name is recorded
`sends_a_messages_own_files_to_the_copy_there...`; the stand-in `carry` (:209) keeps `f.path`. **Slips:** `CarriedFile { path, bytes: Vec::new() }` at cloud_turns.rs:2120.
- **Stronger:** record `format!("{}={:?}", f.path, f.bytes)` and expect `"carry:.locust/attachments/shot.png=[137, 80, 78, 71]"`. The total size limit has no test of its behaviour either.

### 15. The clock check on phone requests has no test
**Slips:** deleting either `(t - now).abs() > MAX_SKEW_MS` branch (:2635 requests, :2741 desk frames). Sequence numbers already stop plain replays, so this is the second lock.
- **Stronger:** seal a `/api/send` with `"t": now_ms() - 11 * 60_000`; assert `status == 400` and `calls.sent` empty. The same `t` in a desk frame must leave `desk.0` empty.

### 16. The relay's delete call is never made in a test
`are_called_with_this_computers_token_and_their_refusals_said_in_words` calls put and get. **Slips:** a wrong method or address in `HttpSyncRemote::remove`.
- **Stronger:** add a 204 reply, `remote.remove("ID").unwrap();`, and expect `"DELETE https://app.locust.lol/v1/room/ROOM/sync/ID"`.

### 17. Undo copies: three
- **:319 `job226_collection_budget_refuses_incomplete_authority_before_unlinking`** never calls collect, so its last line cannot fail. Slips: `entries(...)?` in `collect_at` becoming `.unwrap_or_default()`. Stronger: let `collect_at` take the `Budget` (small seam), pass one at `MAX_SCAN_ENTRIES`, assert `is_err()` and that the rows and blobs are all still there.
- **:108 young rows:** a turn dated in the future is never tried. Slips: `map_or(true, ...)` to `false` in `young` (:409). Stronger: age every row in `turns` to `f.now + Duration::from_secs(3600)`; `assert_eq!(f.collect().unwrap(), Collected::default());`
- **:332 directory sync:** only `managed-blobs` is failed. Slips: dropping `"blobs"` from the loop at :235. Stronger: loop the test over both names. Not checked: whether `blobs` is also synced elsewhere.

### 18. The 50 MB rule is a sentence test only
`names_what_was_left_out_for_being_too_big...` builds `Skipped` by hand. **Slips:** dropping the `reset` at worktrees.rs:931, or the comparison at :926.
- **Stronger:** in a made tree, `File::create(tree.join("data.bin")).unwrap().set_len(CHECKPOINT_MAX_FILE_BYTES + 1).unwrap();` then
```rust
let Checkpoint::Skipped { skipped } = manager.checkpoint("tm_wren", &message("Turn")).unwrap() else { panic!("committed") };
assert_eq!(skipped, [("data.bin".to_string(), CHECKPOINT_MAX_FILE_BYTES + 1)]);
assert!(tree.join("data.bin").exists());
```

### 19. Codex cloud apply: the folder is thrown away
`_cwd` is ignored here (:43) and in ui/cloud_tasks_apply_tests.rs (~:71). **Slips:** `Path::new(".")` at cloud_task_service.rs:699.
- **Stronger:** record the folder with the arguments; assert the apply call was `["cloud", "apply", "task_e_abc123"]` in `/w`.

### 20. The keyboard sweep cannot fail
`job227_keyboard_sweep_00` to `_11`, `_settings`, `_dialogs`, `_panels`: `inspect` (:17) only prints tags. A missing opener prints a line and returns (:91). Nothing else in the repository reads the output.
- **Slips:** a control losing its name, its focus or its Enter key; controls behind an open dialog still being reachable. Only a panic turns these red.
- **Stronger:** in `inspect`, `assert!(count > 0, "{name}: no controls");` and `assert!(!tags.contains(&"BEHIND_MODAL_REACHABLE"), "{name}: {path}");`; `panic!` for a missing opener; an allow-list for today's NO_AX_NAME, NO_FOCUS and NO_STANDARD_ENTER. Run it once first: some may be true today. The other tests in the file do assert.

### 21. "Never governs a question, Always or not" never reaches the guard
The Codex question carries no always key, and the test's Always is on `claude:Bash`. **Slips:** dropping `request.kind != Kind::Question` at approval.rs:1434. No runtime was found that sends a key with a question today.
- **Stronger:** ask through `ask_codex_with_changes` with runtime `"opencode"`, params holding `"locustAlwaysKey": "opencode:question"`, and that key in `guard.always`; still expect the card.

### 22. A connector rule and a longer name
**Slips:** `rule_server.starts_with`/`server.starts_with(rule_server)` instead of `==` (approval_rules.rs:282).
- **Stronger:** `assert_eq!(claude(&h, "mission_wren", "mcp__gmail2__send", json!({}), FOLDER), "ask");` and, with an Allow on `broker/get_quotes`, `mcp__broker2__get_quotes` is `"ask"`.

### 23. Windows
- **store_windows_tests.rs:739** `job250_windows_undo_holds_the_checked_file...`: the only check that writing is blocked sits inside a hook, and nothing asserts the hook ran. Its neighbours use a `Cell` for this. Stronger: set `ran` in the closure, then `assert!(ran.get(), "the write was never tried");`
- **:249, :280, :455** accept either outcome, so they pass if the substitution never succeeds; **:434** and the short-name test return early, green, without the privilege or 8.3 names. Stronger: print and count the branch taken, and require the "substituted" branch on the CI machine.

### 24. Smaller
- **phone_anywhere_tests.rs:1885** `does_a_copied_request_once_and_never_again` relies on an 80 ms sleep, so a late second send passes. Stronger: `device.ask("/api/state", None);` before counting, as requests are handled in order.
- **cloud_turns_tests.rs:932** `cannot_put_a_different_opencode_there...`: checking the version after making the computer would pass, having made a paid one. Stronger: `assert!(computers.calls.borrow().is_empty());`

## Judged and left alone
- door_tools_tests.rs, door_cloud_tools_tests.rs: strong. The "mode or folder" name covers only mode, but folder is in other_apps_ask_teammates_tests.rs.
- agent_accounts_tests.rs: strong.
- approval_declined_tests.rs, phone_anywhere_guard_tests.rs: nothing worth raising.
- Dropped after checking: half-made trees (worktree_checkout_tests.rs), fsmonitor, blanked account keys (native/tests.rs).

## Could not judge
- Anything on Windows: read only.
- Whether the product itself, not only the relay, enforces the pairing code's expiry and try limit. In these tests the stand-in relay does it.
- Whether a note left while a conversation is busy is later delivered: only the wait time is tested (phone_anywhere.rs:3003-3024).

## Files (all read whole)
core/src: approval_declined, approval_one_path, approval_rules_cases, checkpoint_retention, worktrees, store_windows, phone_anywhere_guard, phone_anywhere, cloud_turns, agent_accounts, door_tools, profile_sync, cloud_task_service, door_cloud_tools (each `_tests.rs`).
src/ui: turn_undo_port, agent_accounts_card, cloud_turn_port, keyboard_audit (each `_tests.rs`).
Product files and neighbouring tests were read only where a finding needed them.

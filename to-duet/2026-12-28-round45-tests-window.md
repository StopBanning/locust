# Tests, area t2: what would still pass if the thing it guards broke

Judged on `apps/native` as it stood on 28 Dec (HEAD 0966096ac plus uncommitted work).
Nothing was built or run. Every "still passes" below is from reading the test, the product line and a search for other
tests that touch the same line. None was proved by breaking the code and running the tests. Paths are under `apps/native/`.

Counts: 14 findings. 1 pins a known fault as wanted (F4210), 7 are gaps on work, words, money or access, 6 are smaller.

---

## 1. Codex Cloud: the way a real send starts has no send test at all
**Protects:** paying for one cloud task, not two; words typed while it starts.
- **Where:** `src/ui/cloud_tasks_send_tests.rs`, all 9 tests. Product `src/ui/cloud_tasks.rs:177-189` and `191-236`.
- **Why the tests do not see it:** every test sets `s.cloud.codex.make`. With `make` set and the fake answering as the older Codex CLI (`CloudTaskService::from_runners` always does), `send` takes a synchronous branch kept for tests: "Keep the synchronous seam for the injected legacy service used by window tests". Only tests set `make`. A person's send always goes to the background thread below it.
- **Faults that slip through, one line each:**
  - a. Delete the guard `if s.cloud.codex.starting { return true; }` (`:163-165`). Pressing Send again while the first is starting starts a second cloud task.
  - b. `:612` `let clear_draft = true;`. Words typed, or files added, while the task starts are erased.
  - c. `:612` `let clear_draft = false;`. The sent words stay in the box, ready to be sent again.
- **How sure:** high. `codex.starting` appears in no test. `Answer::Started` appears in one (`cloud_tasks_tests.rs:670`), which has an empty box and never looks at it.
- **Tried to prove it wrong:** searched for `Answer::Started`, `clear_draft`, `codex.starting` and "Starting the Cloud task" in every test. `core/src/cloud_task_service_tests.rs` covers the service, not the window.
- **Near this, already reported:** C306 (readers/codex-c3.md, item 6): the receipt arriving after a switch to another teammate leaves the sent words in the first box. That is a fault in today's code; this finding is about the box that is still on screen. The tests below do not pin C306, but its repair may add a field to `Answer::Started` that they must then fill in.
- **Add to `src/ui/cloud_tasks_tests.rs`** (it already has `cloud_open` and `land`):
```rust
#[test]
fn a_started_cloud_task_takes_only_the_words_it_was_sent_with() {
    for (in_the_box, files, left) in [
        ("Fix the cart", vec![], ""),
        ("Fix the cart, and the total", vec![], "Fix the cart, and the total"),
        ("Fix the cart", vec!["new.md".to_owned()], "Fix the cart"),
    ] {
        let (_w, mut rt) = cloud_open(serde_json::json!([]));
        let folder = rt.state.teammates[0].folder.clone().unwrap();
        rt.update(|s, _| {
            s.cloud.codex.starting = true;
            s.draft.replace_text(in_the_box);
            s.attached = files.clone();
        });
        let task = CloudTask {
            task_id: THREAD.into(), url: String::new(), runtime: "codex".into(), repo: "acme/widgets".into(), branch: None,
            prompt: "Fix the cart".into(), folder: folder.clone(), created_at: chrono::Utc::now().to_rfc3339(),
            teammate_id: Some("tm_codex".into()), applied_at: None,
            status: locust_core::cloud_tasks::CloudStatus { state: CloudState::Pending, title: None, added: None, removed: None, files: None },
        };
        land(&mut rt, Answer::Started {
            input: CloudStartInput { folder, prompt: "Fix the cart".into(), teammate_id: Some("tm_codex".into()) },
            draft: "Fix the cart".into(), attached: vec![], following: true,
            result: CloudStartResult::Ok { task, notes: vec![] },
        }, "the start", |s| s.cloud.codex.tasks.len() == 1);
        assert_eq!(rt.state.draft.text, left);
        assert_eq!(rt.state.attached, files);
        assert!(!rt.state.cloud.codex.starting, "the next send is allowed");
    }
}
```
- **Add to `src/ui/cloud_tasks_send_tests.rs`:**
```rust
#[test]
fn a_second_send_while_a_cloud_task_is_starting_starts_nothing() {
    let (world, mut rt) = window(SendSpec::default());
    click(&mut rt, "compare-mode-chip");
    click(&mut rt, "compare-mode-cloud");
    pump(&mut rt, "codex panel loaded", |s| s.cloud.codex.place.is_some());
    rt.update(|s, _| s.cloud.codex.starting = true);
    type_and_send(&mut rt, "Tighten checkout validation");
    assert_eq!(exec_calls(&world), 0, "one press is still being started");
    assert_eq!(rt.state.draft.text, "Tighten checkout validation");
}
```
- These still do not run the thread itself. That needs a public way to give the fake service a current CLI (`with_cli_check` is private to core).

## 2. Deleting a cloud computer: the test never checks which one is deleted
**Protects:** an irreversible delete, with "any change not brought home".
- **Where:** `src/ui/cloud_window_tests.rs:339-358` `delete_asks_first_and_runs_only_from_its_question`. Product `src/ui/cloud_window.rs:367`.
- **Why:** it lists one computer and counts `matches!(r, Request::Remove(_))`. The name inside is never looked at. The fixture also gives the computer the same `name` and `display_name`.
- **Fault that slips through:** `:367` sending anything but the pressed computer's `name`, for example the first computer listed.
- **How sure:** high. `Request::Remove` is asserted nowhere else in the window. `core/src/cloud_service_tests.rs:224` only checks that it is refused when the feature is off. The Stop test beside it does check the name, though also with one computer.
- **Stronger:** two computers, delete the second:
```rust
let mut kiln = reading("kiln-a1b2", "Shutdown", None, &[]);
kiln.computer.repository = "acme/kiln".into();
kiln.computer.display_name = "Locust".into();
// list: [reading("hearth-x7q9", "Shutdown", None, &[]), kiln]; press the kiln-a1b2 keys; the question names "kiln"
let asked: Vec<_> = w.cloud.requests().into_iter().filter(|r| matches!(r, Request::Remove(_))).collect();
assert!(asked == [Request::Remove("kiln-a1b2".into())], "the one pressed, once");
```

## 3. "The code opens the newest copy": there is only ever one copy
**Protects:** a person's whole profile on a new computer.
- **Where:** `core/src/your_account_tests.rs:569-591` `the_code_opens_the_newest_copy_restores_it_at_the_next_start_and_keeps_the_key_for_sync`. Product `core/src/your_account.rs:847`.
- **Fault that slips through:** `copies.sort_by(|a, b| a.at.cmp(&b.at));`. The oldest computer's copy is restored, so recent work is missing.
- **How sure:** high. the sort is in `bring_with_key`, which both the typed code (`:904`) and the approve-from-the-other-computer route (`:1028`) use. The tests of both (`two_computers`, `pc_and_mac`) bring from one other copy.
- **Stronger:** a second computer that shares the key and syncs later:
```rust
#[test]
fn with_two_other_computers_the_code_opens_the_one_synced_last() {
    let (relay, code, mac_profile, mac, _restores) = two_computers("newest");
    let laptop_profile = TempDir::new("newest-laptop");
    fs::write(laptop_profile.0.join("teammates.json"),
        json!({ "schemaVersion": 15, "teammates": [{ "name": "Kestrel" }] }).to_string()).unwrap();
    let laptop = an_account(&laptop_profile.0, Some(link_as(7, "wren")), Some(relay), true, "Wren's Laptop", None, None);
    assert!(matches!(laptop.account.bring_here(&code), BringHereResult::Ok { .. })); // takes the key
    laptop.account.turn_on();
    assert!(laptop.account.status().last_synced.is_some());
    laptop.account.stop();

    assert_eq!(mac.account.bring_here(&code), BringHereResult::Ok { computer: "Wren's Laptop".into() });
    assert!(apply_pending_restore(&mac_profile.0, "0.845.0", Local::now()).unwrap().ok);
    assert!(fs::read_to_string(mac_profile.0.join("teammates.json")).unwrap().contains("Kestrel"));
}
```

## 4. Removing one teammate: nobody checks that the others keep their conversations
**Protects:** which teammate each conversation belongs to.
- **Where:** `core/src/teammate_store_tests.rs:241-253` `assigns_missions_and_forgets_them_when_the_teammate_is_removed`. Product `core/src/people.rs:1555`.
- **Why:** there is one teammate, and the test asserts that the owners end up empty.
- **Fault that slips through:** `owners.clear();` in place of `owners.retain(|_, v| v != who);`. Every conversation of every teammate loses its owner.
- **How sure:** high. I checked the tests that call `remove_teammate`, and the sidebar's Remove tests (`src/ui/sidebar_flat_tests.rs:672-760`). The sidebar tests do prove the other *teammate* stays. One even gives that teammate a conversation (`missionOwners["m_sage"]`), then never looks at it after the removal. `routine_store_tests.rs:271` covers routines only.
- **Stronger:**
```rust
let atlas = create_basic(&t.store, "Atlas", "blue", "Docs & QA");
let other = atlas["teammateId"].as_str().unwrap();
assign_mission(&t.store, other, "mission_2").unwrap();
remove_teammate(&t.store, tid).unwrap();
assert_eq!(roster_in(&t.store).unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>(), [other]);
assert_eq!(mission_owners(&t.store).unwrap().into_iter().collect::<Vec<_>>(), [("mission_2".to_owned(), other.to_owned())]);
```
  And one line in the sidebar test, after `kept` is read: `assert_eq!(kept["missionOwners"]["m_sage"], "tm_sage");`

## 5. A refused send loses files attached since: the test calls that right
**Pins a fault as wanted.** The product fault is already F4210 (readers/v7.md, item 10). New here: this test fails the moment F4210 is repaired.
- **Where:** `src/ui/send_away_tests.rs:325-340` `job142_refused_dispatch_returns_to_its_visible_existing_or_new_box`. Product `src/ui/send_away.rs:734`.
- **What it says:** the box holds `newer.md` when the refusal lands, and the test expects `["notes.md"]`. The words typed since are kept, the file is not. The cloud and named-project branch at `:730-733` keeps both. Electron also replaces the list, so this was copied faithfully.
- **Repair:** always take the merging branch (drop `merge` and the `else`), and change the assertion to
  `assert_eq!(rt.state.attached, ["notes.md", "newer.md"]);`
- **The off-screen half has the same hole.** `:410-425` `job142_refusal_prepends_original_words_to_a_newer_offscreen_draft` adds newer words but no newer file. `src/composer/drafts.rs:120-121` does merge today; replacing it with `let mut files = std::mem::take(&mut saved.returned_files);` would drop the newer file and pass. Add `rt.state.attached = vec!["newer.md".into()];` beside `replace_text(newer)` and assert `["newer.md", "notes.md"]` (that is the order that code gives). I found no test that calls `return_to` directly.

## 6. Turning the local door off: the test clears the token by hand
**Protects:** another app starting work after the person switched its access off.
- **Where:** `core/src/door_tests.rs:567-609` `revokes_a_valid_request_while_its_body_is_still_arriving`. Product `core/src/door.rs:517`.
- **Why:** the test writes `*door.token.lock().unwrap() = None;` itself, so it proves only that the handler looks again. Nothing proves that switching off clears the token.
- **Fault that slips through:** delete `:517`. A request already arriving when the person switches off still runs its tool.
- **How sure:** fairly high. `cli_client_tests.rs:547` and `door_stdio_tests.rs:275` switch it off, but with no request in progress; there the connection file and listener are already gone. I read all of `stop()` (`:513-544`): it closes the listener only. A connection already accepted runs on its own thread and is neither closed nor waited for, so the cleared token is the only thing that refuses it.
- **Stronger:** replace the hand-written line with
```rust
assert!(!door.set_enabled(false).settings.enabled);
```
  and keep the 401 and `called == 0` assertions. The 60 ms sleep before it stays a guess. If the header has not been read by then, the first check answers 401 and the second is never tested.

## 7. Scout's links on the phone: only a plainly foreign address is tried
**Protects:** a link on the phone that looks like GitHub and is not.
- **Where:** `core/src/phone_host_tests.rs:643-709`. Product `core/src/phone_host.rs:320`.
- **Fault that slips through:** `Regex::new(r"^https://github\.com")`. Then `https://github.com.evil.example/x` and `https://github.com@evil.example/x` reach the phone. The only refused case tried is `https://evil.example/x`.
- **How sure:** high. No other phone test has a hostile card link.
- **Stronger:**
```rust
for url in ["https://github.com.evil.example/x", "https://github.com@evil.example/x", "http://github.com/acme/app", "https://github.com/a\nhttps://evil.example"] {
    let card = make_scout_card(1, |c| c.fact.open = Some(ScoutOpen::Url { url: url.into(), label: "Open".into() }));
    assert_eq!(phone_scout_cards(&[card])[0].url, None, "{url}");
}
```

## 8. Files for the cloud computer: no test has the send fail quietly
**Protects:** a cloud turn that runs without the files the person attached.
- **Where:** `core/src/cloud_computer_provider_tests.rs:309-337` `sends_attachment_script_on_stdin_to_a_plain_shell`. Product `core/src/cloud_computer.rs:941-949`.
- **Fault that slips through:** return `Ok(())` without looking for `LOCUST_CARRIED`. A shell that exits 0 without unpacking the files is then taken as success.
- **How sure:** high. Every fake that answers `carry` says `LOCUST_CARRIED` (`core/src/cloud_computer/host_oracle_tests.rs:90`, `live_tests.rs:102`).
- **Tried to prove it wrong:** the checks here sit inside the fake, so I also asked whether never sending at all would pass. It would pass here, but `host_oracle_tests.rs` records the call and would catch it.
- **Stronger, as a second test:**
```rust
#[test]
fn files_the_cloud_computer_did_not_confirm_are_said_not_to_have_gone() {
    let asked = std::sync::atomic::AtomicUsize::new(0); // the fake must be Send + Sync
    let gh = |_: GhRequest<'_>| { asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst); answer("") };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    let file = CarriedFile { path: ".locust/attachments/shot.png".into(), bytes: b"png".to_vec() };
    assert!(host.carry(NAME, TASK, &[file]).unwrap_err().contains("could not be sent to your cloud computer"));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}
```

---

## Smaller

**9. Proof of one cloud send may clear the other.** `src/ui/cloud_choice_tests.rs:1145-1157` `proof_of_one_send_keeps_the_warning_for_another_from_the_same_box` checks that a warning remains, not whose. Clearing the wrong one of the two passes; the person would then be handed back words that were already sent. Less sure than the others: the obvious slip, turning the match round, would fail the tests with one packet, so it takes a change such as clearing the newest packet for that box. Product `src/ui/cloud_window_send.rs:459-463`. Add at the end:
`press(&mut f.rt, "cloud-send-restore"); assert_eq!(f.rt.state.draft.text, "Second packet"); assert!(f.rt.find("cloud-send-restore").is_none());`

**10. Wrong phone keys "counted as wrong", never counted.** `core/src/phone_host_tests.rs:440-474` promises "and counts it as wrong" and checks only 401s. `:969-987` `job225_this_address_expires…` sends `MAX_WRONG` requests with no key and never checks that the address was locked, so its later 200 proves nothing by itself. Slipping fault, `core/src/phone_host.rs:950`: count only when `supplied.len() == 32`. The ordinary 32-byte wrong key is covered at `:427-436`. In the first test, before the right key: `let handler = listener.active_handler.lock().unwrap().clone().unwrap(); assert_eq!(handler.wrong.lock().unwrap().by_address["192.168.1.50"].len(), 2);`. In the second, straight after the loop: `assert_eq!(listener.request(get_req(port, "/api/state", Some(&key))).status, 429);`

**11. Which teammate answered, on the phone.** `core/src/phone_host_tests.rs:805-819`: both turns are "Mira", so naming the conversation's first teammate for every turn passes (`core/src/phone_host.rs:496`, `:531`). Give `a1` "Mira" and `a2` "Wren"; expect `list[0].agent == "Wren"` and `["Mira", "Wren"]`.

**12. A denial reason of another run.** `core/src/approval_denial_reason_tests.rs:150-158` has one run, so `guard.denied_saying.clear()` at `core/src/approval.rs:1642` passes there, and another run would lose "The person declined this, and said…". `approval_channel_tests.rs:302` covers another run's waiting *card*, not its reason. The smallest check on the existing fixture: before the present release, `channel.release("mission_2");`, then assert that `take_denied_saying("run_1")` is not empty; put the present assertion on a second `denied_on` channel, since taking empties it.

**13. Known folders and a shared beginning.** `core/src/door_tests.rs:103-125` and `core/src/an_app_names_a_folder_tests.rs` never try a folder whose name starts with a known one. Comparing as text at `core/src/door.rs:750` would let `/x/project-private` in because `/x/project` is known. Today's `Path::starts_with` is right. Add to the first: make `root.join("project-private")` and assert `check_app_folder(…).unwrap_err().contains("is not a folder Locust knows")`.

**14. Checks that prove less than their names.**
- `door_tests.rs:434-454` "or listening socket": never looks at the socket, and `called == 0` cannot fail because nobody calls. Add `assert!(door.listening.lock().unwrap().is_none());`
- `door_tests.rs:374-380` "refuses … before touching teammates.json": never compares the file. Read it before and after the refusal and `assert_eq!`.
- `door_tests.rs:655-657` `!line.contains("token")`: `setup()` is never given a token, so it cannot leak one.
- `your_account_tests.rs:610-620` "caught before the relay is asked": asks nothing of the relay. Keep `relay` and compare `relay.gets.lock().unwrap().len()` before and after; `copies()` in the fake would have to be recorded too.
- `cloud_service_tests.rs:540`, `:600`, `:648` `wait(…).is_err()`: any error passes. The counts beside them do the real work.
- `teammate_store_tests.rs:274-292`: three threads with no barrier may simply run one after another, so it can pass with the lock gone.
- `cloud_tasks_more_tests.rs:582-593`: "slow diff drained" is ten turns of the loop, not a check that the late answer arrived. If it is slower than that, the test passes without testing.

---


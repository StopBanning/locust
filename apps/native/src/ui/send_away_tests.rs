use super::*;
use rune::{Env, Runtime};
use std::sync::mpsc;
use std::time::Duration;

/// How long an event may take before its test says it never came. Far longer than it takes, so a busy machine is not
/// called a fault (gate 25 Dec: four of these gave up after 3 s while the drive was still reading in this program).
const ARRIVES: Duration = Duration::from_secs(20);
/// How long a held answer stays held: always past `ARRIVES`, so what waits behind it cannot pass by its expiry.
const HOLD: Duration = Duration::from_secs(60);

const ORIGINAL: &str = "synthetic-ledger";
const WORDS: &str = "Send this exactly once";
const REFUSAL: &str = "The host declined before creating a turn.";
const LOST: &str = "Locust's engine did not answer: fixture disconnected after the request.";

fn press(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..6 { rt.frame(0.05); }
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing real control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn switching_away_while_the_host_is_paused(started: bool, queued: bool, lost: bool) {
    let mut s = State::default();
    ledger_transcript_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    assert_eq!(conversation_draft_key(&s).as_deref(), Some(ORIGINAL));

    let (sent, seen) = mpsc::channel();
    let (allow, held) = mpsc::channel();
    let held = std::sync::Mutex::new(held);
    let accepted = Arc::new(std::sync::Mutex::new(Vec::new()));
    let wrote = accepted.clone();
    s.test_send = Some(Arc::new(move |target, prompt| {
        sent.send((target.clone(), prompt.clone())).unwrap();
        // The real Send job runs here; only the host boundary is replaced.
        held.lock().unwrap().recv_timeout(HOLD).unwrap();
        if started {
            wrote.lock().unwrap().push((target, prompt));
            Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into(), turn: None })
        } else {
            Err(if lost { LOST } else { REFUSAL }.into())
        }
    }));
    let (landed, receipt) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = landed.send(()); }));
    let (listed, listing) = mpsc::channel();
    s.recents.set_waker(Arc::new(move || { let _ = listed.send(()); }));
    s.draft.replace_text(WORDS);
    let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));

    press(&mut rt, "send");
    assert_eq!(seen.recv_timeout(ARRIVES).unwrap(), (Some(ORIGINAL.into()), WORDS.into()));
    assert!(rt.state.status.ends_with("Sending…"));
    assert_eq!(rt.state.draft.text, "");
    if queued {
        // State produced by queue_io's already committed removal; the host is still paused.
        let row = |id: &str, text: &str| composer::QueuedRow {
            id: id.into(), key: ORIGINAL.into(), wait_for: None,
            text: text.into(), origin: composer::queue::Origin::Person,
            attachments: Vec::new(), issue: None, restored: false,
            held: Some("not sent — press Send to try again".into()),
            retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
        };
        rt.state.queue_in_flight = Some(row("merged", WORDS));
        rt.state.queue_originals = vec![row("first", "First held message"), row("second", "Second held message")];
    }
    press(&mut rt, "sidebar-home-button");
    assert!(pages::is(&rt.state, pages::Page::Home));
    rt.state.draft.replace_text("Untouched Home draft");
    let home_status = rt.state.status.clone();

    allow.send(()).unwrap();
    receipt.recv_timeout(ARRIVES).expect("the accepted host job still wakes the window");
    poll(&mut rt.state, 0.0, &mut Tx::default());
    rt.frame(0.05);
    assert_eq!(rt.state.draft.text, "Untouched Home draft");
    assert_eq!(rt.state.status, home_status, "a late receipt must not replace the current view's status");
    assert!(pages::is(&rt.state, pages::Page::Home), "late start must not select the old conversation");
    let count = accepted.lock().unwrap().len();
    assert_eq!(count, usize::from(started), "the fake host admitted one turn only on success");
    assert!(seen.try_recv().is_err(), "no second dispatch");
    let returned = (!started && !queued && !lost).then_some(WORDS);
    assert_eq!(rt.state.drafts.get(ORIGINAL), returned);
    if queued {
        assert_eq!(rt.state.queue_rows.iter().map(|r| (r.id.as_str(), r.key.as_str(), r.text.as_str(), r.held.as_deref())).collect::<Vec<_>>(),
            vec![("first", ORIGINAL, "First held message", Some("not sent — press Send to try again")),
                 ("second", ORIGINAL, "Second held message", Some("not sent — press Send to try again"))]);
    }
    if started || lost {
        listing.recv_timeout(ARRIVES).expect("late success requests a fresh conversation list");
    }
    assert!(rt.state.composer_note.as_deref().is_none_or(|n| !n.contains(REFUSAL)));
    assert!(rt.state.detached_sends.is_empty(), "poll consumed the old host receipt exactly once");
    assert!(!rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(REFUSAL)));
    // The refresh was observed above. The fake host does not write a history file, so discard
    // the real read's empty-store result (whether it landed before or after the send poll)
    // before mounting the synthetic row. The real Recent press still opens that row.
    rt.state.recents.cancel();
    rt.state.recent_error = None;
    let title = "The conversation I just left";
    rt.state.recent = vec![ConversationRow {
        id: ORIGINAL.into(), teammate: "Codec".into(), title: title.into(), started_by: "native".into(),
        state: "completed".into(), updated: "2026-12-13T00:00:00Z".into(),
    }];
    rt.state.ledger_summaries.insert(ORIGINAL.into(), ledger::Summary {
        mission_id: ORIGINAL.into(), title: title.into(), words: title.into(), runtime: "codex".into(),
        ..Default::default()
    });
    press(&mut rt, "conversation-open-synthetic-ledger");
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some(ORIGINAL));
    assert_eq!(rt.state.draft.text, returned.unwrap_or(""));
    let note = if lost {
        format!("Send not confirmed. Check the conversation before sending again. {LOST}")
    } else {
        REFUSAL.to_owned()
    };
    assert_eq!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(note.as_str())), !started);
    assert_eq!(rt.state.unanswered.len(), usize::from(lost), "only a send nobody answered is kept aside");
    if lost {
        // It may be running, so it is offered and never put back by itself.
        assert!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(WORDS)));
        press(&mut rt, "send-unanswered-restore");
        assert_eq!(rt.state.draft.text, WORDS);
        assert!(rt.state.unanswered.is_empty() && rt.find("send-unanswered").is_none());
        assert!(seen.try_recv().is_err(), "nothing was sent again");
    }
}

/// The same with the conversation still on screen, and with a file.
#[test]
fn an_unanswered_send_on_screen_keeps_its_words_and_files_to_put_back() {
    let mut rt = refusal_fixture();
    let (go, answers) = mpsc::channel::<Result<Started, String>>();
    let answers = std::sync::Mutex::new(answers);
    rt.state.test_send = Some(Arc::new(move |_: Option<String>, _: String| answers.lock().unwrap().recv_timeout(HOLD).unwrap()));
    let (land, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
    rt.update(|s, tx| {
        s.selected_ready = true;
        s.route_can_run = true;
        s.draft.replace_text(WORDS);
        s.attached = vec!["notes.md".into()];
        submit_composer(s, tx, false);
    });
    assert!(rt.state.sending.is_pending());
    answer(&mut rt, &go, &landed, Err(LOST.into()));
    assert_eq!(rt.state.draft.text, "");
    rt.update(|s, _| s.draft.replace_text("My next message"));
    press(&mut rt, "send-unanswered-restore");
    assert_eq!(rt.state.draft.text, format!("{WORDS}\n\nMy next message"));
    assert_eq!(rt.state.attached, ["notes.md"]);
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:1312–1333 clears at dispatch and never restores when started.
#[test]
fn a_send_that_started_while_home_is_shown_never_returns_to_either_box() {
    switching_away_while_the_host_is_paused(true, false, false);
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:1321–1327 restores only a refused send; Native scopes it to the original draft.
#[test]
fn refusal_after_going_home_keeps_the_words_only_in_the_original_draft() {
    switching_away_while_the_host_is_paused(false, false, false);
}

// case: apps/desktop/src/renderer/src/a-restored-queue-waits-for-send.test.ts:129–137 restores the originals after refusal, not a merged draft.
#[test]
fn a_refused_queued_send_while_away_returns_the_original_held_rows() {
    switching_away_while_the_host_is_paused(false, true, false);
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:1312–1327. A lost Native transport receipt cannot certify that no turn started.
#[test]
fn an_unconfirmed_send_while_away_requests_the_record_not_a_second_send() {
    switching_away_while_the_host_is_paused(false, false, true);
}


// case: apps/desktop/src/renderer/src/App.tsx:5669–5681 awaits the host; :9670–9671 covers the thread with Settings.
#[test]
fn a_send_acknowledged_under_settings_updates_the_list_without_returning_to_the_thread() {
    let mut s = State::default();
    ledger_transcript_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    let (release, hold) = mpsc::channel();
    let hold = std::sync::Mutex::new(hold);
    s.test_send = Some(Arc::new(move |target, prompt| {
        assert_eq!(target.as_deref(), Some(ORIGINAL));
        assert_eq!(prompt, WORDS);
        hold.lock().unwrap().recv_timeout(HOLD).unwrap();
        Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into(), turn: None })
    }));
    let (land, landed) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
    let (list, listed) = mpsc::channel();
    s.recents.set_waker(Arc::new(move || { let _ = list.send(()); }));
    s.draft.replace_text(WORDS);
    let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));
    press(&mut rt, "send");
    press(&mut rt, "sidebar-footer-settings");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
    assert!(pages::is(&rt.state, pages::Page::Settings));
    assert!(rt.state.sending.is_pending(), "a covering page keeps the live flight until its receipt");
    assert!(rt.find("titlebar-running").is_some());
    release.send(()).unwrap();
    landed.recv_timeout(ARRIVES).expect("the Settings-covered send still wakes the window");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
    listed.recv_timeout(ARRIVES).expect("a receipt under Settings refreshes the conversation list");
    assert!(pages::is(&rt.state, pages::Page::Settings), "the send receipt cannot reopen its thread");
    assert!(!rt.state.sending.is_pending());
    assert!(rt.state.detached_sends.is_empty());
    assert_eq!(rt.state.draft.text, "");
    assert_eq!(rt.state.drafts.get(ORIGINAL), None);
}

// case: never writes over what was typed in its conversation since
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:71–83,
// boxDrafts.ts:65–69. The fixture delivers a refused dispatch through the actual detached send and window poll.
#[test]
fn a_refused_send_keeps_newer_words_without_inventing_blank_lines() {
    let later = "and the signup page";
    for (since, expected) in [
        (later, format!("{WORDS}\n\n{later}")),
        ("  ", WORDS.to_owned()),
        ("\u{feff}", WORDS.to_owned()),
        ("\u{85}", format!("{WORDS}\n\n\u{85}")),
    ] {
        let mut s = State::default();
        ledger_transcript_scene(&mut s);
        s.demo = false;
        seed_picture_agents(&mut s);
        s.browser.initialized = true;
        pages::show(&mut s, pages::Page::Conversation);
        sync_draft_key(&mut s);
        assert_eq!(conversation_draft_key(&s).as_deref(), Some(ORIGINAL));
        s.draft.replace_text(since);
        s.send_origin = Some(send_away::Origin {
            draft_key: ORIGINAL.into(), queue_key: None, words: WORDS.into(), files: Some(vec![]),
            carried: Default::default(),
        });
        let (land, landed) = mpsc::channel();
        s.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
        s.sending.request((), |()| Err(REFUSAL.into()));
        assert!(send_away::detach(&mut s), "the old request moved intact");
        let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("composer").is_some());
        landed.recv_timeout(ARRIVES).expect("the real send slot delivered a refusal");
        rt.update_if(|s, tx| poll(s, 0.0, tx));
        rt.frame(0.05);
        assert_eq!(rt.state.draft.text, expected, "the returned words precede newer ones without blank joins");
        assert!(rt.state.detached_sends.is_empty());
    }
    // The same merge is used when the dispatch had files but no old text.
    assert_eq!(composer::Drafts::restored_text("", later), later, "a file-only send adds no separator");
}

const REFUSED_SEND_CASE_PROGRAM: &str = "Electron main c29efbfd1, a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts";
const REFUSED_FILES: &[&str] = &["notes.md"];

#[inline(never)]
fn refusal_fixture_state() -> State {
    let mut s = State::default();
    ledger_transcript_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    assert_eq!(conversation_draft_key(&s).as_deref(), Some(ORIGINAL), "{REFUSED_SEND_CASE_PROGRAM}");
    s
}

fn refusal_fixture() -> Runtime<State> {
    let mut rt = Runtime::new(refusal_fixture_state(), view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[inline(never)]
fn boxed_refusal_fixture() -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(refusal_fixture_state(), view, (1215.0, 800.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

fn schedule_refusal(rt: &mut Runtime<State>, words: &str, files: &[&str]) -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
    let draft_key = conversation_draft_key(&rt.state).expect("originating conversation");
    rt.state.send_origin = Some(send_away::Origin {
        draft_key, queue_key: None, words: words.into(),
        files: Some(files.iter().map(|p| (*p).into()).collect()),
        carried: Default::default(),
    });
    let (go, wait) = mpsc::channel();
    let (land, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
    rt.state.sending.request(wait, |wait| {
        wait.recv_timeout(HOLD).unwrap();
        Err(REFUSAL.into())
    });
    assert!(send_away::detach(&mut rt.state));
    (go, landed)
}

fn finish_refusal(rt: &mut Runtime<State>, (go, landed): (mpsc::Sender<()>, mpsc::Receiver<()>)) {
    go.send(()).unwrap();
    landed.recv_timeout(ARRIVES).expect("host delivered its refusal");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
}

fn move_box(rt: &mut Runtime<State>, page: pages::Page) {
    rt.update(|s, _| pages::show(s, page));
    rt.frame(0.05);
}

// case: goes back to the conversation it was typed in, never into the box of the one on screen
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:22–33.
#[test]
fn job142_refusal_restores_its_own_words_file_and_reason_without_touching_the_other_box() {
    let mut rt = refusal_fixture();
    let receipt = schedule_refusal(&mut rt, WORDS, REFUSED_FILES);
    move_box(&mut rt, pages::Page::Home);
    rt.state.draft.replace_text("a thought for Home");
    rt.state.attached = vec!["home.md".into()];
    finish_refusal(&mut rt, receipt);
    assert_eq!(rt.state.draft.text, "a thought for Home");
    assert_eq!(rt.state.attached, ["home.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(send_away::RETURNED_ELSEWHERE));
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    move_box(&mut rt, pages::Page::Home);
    assert_eq!(rt.state.draft.text, "a thought for Home");
    assert_eq!(rt.state.attached, ["home.md"]);
}

// case: from a new conversation, waits in the new conversation box when another one was opened meanwhile
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:35–44.
#[test]
fn job142_refused_first_send_returns_to_the_fresh_box_not_the_opened_record() {
    let mut rt = refusal_fixture();
    move_box(&mut rt, pages::Page::Home);
    assert_ne!(conversation_draft_key(&rt.state).as_deref(), Some(ORIGINAL));
    let receipt = schedule_refusal(&mut rt, WORDS, &[]);
    move_box(&mut rt, pages::Page::Conversation);
    rt.state.draft.replace_text("a thought for B");
    finish_refusal(&mut rt, receipt);
    assert_eq!(rt.state.draft.text, "a thought for B");
    move_box(&mut rt, pages::Page::Home);
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
}

// case: comes back into the box while the box is still on its conversation, a new one included
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:46–69.
#[test]
fn job142_refused_dispatch_returns_to_its_visible_existing_or_new_box() {
    for page in [pages::Page::Conversation, pages::Page::Home] {
        let mut rt = refusal_fixture();
        move_box(&mut rt, page);
        let receipt = schedule_refusal(&mut rt, WORDS, REFUSED_FILES);
        rt.state.draft.replace_text("and another thought");
        rt.state.attached = vec!["newer.md".into()];
        finish_refusal(&mut rt, receipt);
        assert_eq!(rt.state.draft.text, format!("{WORDS}\n\nand another thought"));
        assert_eq!(rt.state.attached, ["notes.md", "newer.md"], "the sent file comes back beside the one attached since");
        assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    }
}

// case: gives its files and reason back once, and only to its own conversation
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:113–122.
#[test]
fn job142_refusal_receipt_appears_once_and_removed_returned_attachments_stay_removed() {
    let mut rt = refusal_fixture();
    let receipt = schedule_refusal(&mut rt, WORDS, REFUSED_FILES);
    move_box(&mut rt, pages::Page::Home);
    finish_refusal(&mut rt, receipt);
    assert!(rt.state.attached.is_empty());
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(send_away::RETURNED_ELSEWHERE));
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    rt.state.attached.clear();
    move_box(&mut rt, pages::Page::Home);
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.draft.text, WORDS);
    assert!(rt.state.attached.is_empty(), "the receipt does not replace a later removal");
    assert_eq!(rt.state.draft_return_note, None);
}

// case: leaves each conversation its own unsent words, as before
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:135–150.
#[test]
fn job142_ordinary_draft_transition_keeps_distinct_unsent_words_and_forgets_blanks() {
    let mut rt = refusal_fixture();
    rt.state.draft.replace_text("for A");
    move_box(&mut rt, pages::Page::Home);
    assert!(rt.state.draft.text.is_empty());
    rt.state.draft.replace_text("for Home");
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.draft.text, "for A");
    rt.state.draft.replace_text("  ");
    move_box(&mut rt, pages::Page::Home);
    assert_eq!(rt.state.draft.text, "for Home");
    move_box(&mut rt, pages::Page::Conversation);
    assert!(rt.state.draft.text.is_empty());
}

// case: asks where a refused send belongs before it puts the words back in the box
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:155–173.
// Verify the equivalent ordering through the actual Send, sidebar Home, and host receipt.
#[test]
fn job142_click_dispatch_captures_the_destination_before_the_async_host_answers() {
    switching_away_while_the_host_is_paused(false, false, false);
}

// case: moves the box between conversations through the drafts, giving back what waited there
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:175–181.
#[test]
fn job142_transition_draws_the_waiting_refusal_on_arrival() {
    let mut rt = refusal_fixture();
    let receipt = schedule_refusal(&mut rt, WORDS, REFUSED_FILES);
    move_box(&mut rt, pages::Page::Home);
    finish_refusal(&mut rt, receipt);
    assert!(rt.elements().iter().all(|el| el.text.as_deref() != Some(REFUSAL)));
    assert!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(
        "Your last message was not sent. It is back in the box of the conversation you wrote it in."
    )), "Composer.tsx:1340 says only that the words went back elsewhere");
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(REFUSAL)));
}

// Also exercise the offscreen half of the existing named case above.
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:71–84.
#[test]
fn job142_refusal_prepends_original_words_to_a_newer_offscreen_draft() {
    for (original, newer, expected) in [
        (WORDS, "and the signup page", format!("{WORDS}\n\nand the signup page")),
        (WORDS, "  ", WORDS.to_string()),
        ("", "and the signup page", "and the signup page".to_string()),
    ] {
        let mut rt = refusal_fixture();
        let receipt = schedule_refusal(&mut rt, original, REFUSED_FILES);
        rt.state.draft.replace_text(newer);
        rt.state.attached = vec!["newer.md".into()];
        move_box(&mut rt, pages::Page::Home);
        finish_refusal(&mut rt, receipt);
        move_box(&mut rt, pages::Page::Conversation);
        assert_eq!(rt.state.draft.text, expected);
        assert_eq!(rt.state.attached, ["newer.md", "notes.md"]);
    }
}

// case: is not taken for the box of another conversation that is starting, and is there when A is again
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:86–96.
// Native keeps the fresh box mounted while its first host request is pending.
#[test]
fn job142_refusal_cannot_land_in_a_different_box_with_its_own_pending_send() {
    let mut rt = refusal_fixture();
    let first = schedule_refusal(&mut rt, WORDS, REFUSED_FILES);
    move_box(&mut rt, pages::Page::Home);
    let second = schedule_refusal(&mut rt, "another send", &["other.md"]);
    assert!(send_away::pending_here(&rt.state));
    finish_refusal(&mut rt, first);
    assert!(send_away::pending_here(&rt.state));
    assert!(rt.state.draft.text.is_empty());
    assert!(rt.state.attached.is_empty());
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(send_away::RETURNED_ELSEWHERE));
    move_box(&mut rt, pages::Page::Conversation);
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    finish_refusal(&mut rt, second);
    assert_eq!(rt.state.draft.text, WORDS);
    move_box(&mut rt, pages::Page::Home);
    assert_eq!(rt.state.draft.text, "another send");
    assert_eq!(rt.state.attached, ["other.md"]);
}

// The real button must dispatch the assembled prompt, but hand back only the
// typed words and attachment chips (Composer.tsx:1323–1336).
#[test]
fn job142_clicked_send_returns_the_attachment_chip_not_its_prompt_encoding() {
    let mut rt = refusal_fixture();
    rt.state.selected_ready = true;
    rt.state.route_can_run = true;
    rt.state.draft.replace_text(format!("  {WORDS}  "));
    rt.state.attached = vec!["notes.md".into()];
    let (sent, sent_prompt) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    rt.state.test_send = Some(Arc::new(move |target, prompt| {
        sent.send((target, prompt)).unwrap();
        wait.lock().unwrap().recv_timeout(HOLD).unwrap();
        Err(REFUSAL.into())
    }));
    let (wake, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, "send");
    let prompt = composer::with_attachments(WORDS, &["notes.md".into()]);
    assert_ne!(prompt, WORDS);
    assert_eq!(sent_prompt.recv_timeout(ARRIVES).unwrap(), (Some(ORIGINAL.into()), prompt));
    assert!(rt.state.attached.is_empty(), "attachment leaves the actual box immediately");
    press(&mut rt, "sidebar-home-button");
    finish_refusal(&mut rt, (release, landed));
    assert!(rt.state.attached.is_empty());
    let title = "The conversation I just left";
    rt.state.recent = vec![ConversationRow {
        id: ORIGINAL.into(), teammate: "Codec".into(), title: title.into(), started_by: "native".into(),
        state: "completed".into(), updated: "2026-12-13T00:00:00Z".into(),
    }];
    rt.state.ledger_summaries.insert(ORIGINAL.into(), ledger::Summary {
        mission_id: ORIGINAL.into(), title: title.into(), words: title.into(), runtime: "codex".into(),
        ..Default::default()
    });
    press(&mut rt, "conversation-open-synthetic-ledger");
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
}

fn a_note() -> locust_core::diff_notes::DiffNote {
    locust_core::diff_notes::DiffNote {
        key: "src/app.ts:add::11".into(), path: "src/app.ts".into(), line: Some(11), kind: '+',
        code: "const port = 3001".into(), text: "Read it from PORT.".into(),
    }
}

fn a_page_part() -> locust_core::browser_point::PagePointChip {
    let point = locust_core::browser_point::read_browser_point(&serde_json::json!({
        "selector": "button#save", "html": "<button id=\"save\">Save</button>", "htmlLength": 31,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600},
        "styles": {}
    }), "http://127.0.0.1:9786/").expect("a made-up picker answer").point;
    locust_core::browser_point::PagePointChip { id: "point-1".into(), point, note: String::new(), attachment: None }
}

/// Electron empties the notes, the parts and the pick only once the start is accepted. Here the press takes them, so a
/// refusal has to put each one back, in the conversation it was written for.
#[test]
fn a_refused_send_gives_back_its_note_its_page_part_and_its_one_time_pick() {
    for away in [false, true] {
        let mut rt = refusal_fixture();
        rt.state.selected_ready = true;
        rt.state.route_can_run = true;
        let who = rt.state.ledger.as_ref().unwrap().header.id.clone();
        let pick = TurnPick { model: "gpt-6-astra".into(), effort: None, runtime: None, account: None };
        rt.update(|s, _| {
            s.draft.replace_text(WORDS);
            s.diff_notes.waiting = vec![a_note()];
            s.page_points.chips = vec![a_page_part()];
            s.picks.insert(who.clone(), pick.clone());
        });
        let (sent, sent_prompt) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        rt.state.test_send = Some(Arc::new(move |_, prompt| {
            sent.send(prompt).unwrap();
            wait.lock().unwrap().recv_timeout(HOLD).unwrap();
            Err(REFUSAL.into())
        }));
        let (wake, landed) = mpsc::channel();
        rt.state.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        press(&mut rt, "send");
        let prompt = sent_prompt.recv_timeout(ARRIVES).unwrap();
        assert!(prompt.contains("Read it from PORT.") && prompt.contains("button#save"), "{prompt}");
        assert!(rt.state.diff_notes.waiting.is_empty() && rt.state.page_points.chips.is_empty());
        if away { move_box(&mut rt, pages::Page::Home); }
        finish_refusal(&mut rt, (release, landed));
        if away {
            assert!(rt.state.diff_notes.waiting.is_empty(), "the note is not for Home's message");
            move_box(&mut rt, pages::Page::Conversation);
        } else {
            assert_eq!(rt.state.picks.get(&who), Some(&pick), "the next press runs where the person chose");
        }
        assert_eq!(rt.state.draft.text, WORDS);
        assert_eq!(rt.state.diff_notes.waiting, [a_note()], "away: {away}");
        assert_eq!(rt.state.page_points.chips, [a_page_part()], "away: {away}");
    }
}

/// Electron App.tsx:5671: only the message box's own send carries the edit open in it. A queued row, a card or a starter
/// sent meanwhile is an ordinary message, and starts nothing again.
#[test]
fn only_the_boxs_own_press_is_the_edit_that_is_open() {
    for own in [true, false] {
        let mut rt = refusal_fixture();
        rt.state.test_send = Some(Arc::new(|_, _| Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into(), turn: None })));
        rt.update(|s, tx| {
            s.selected_ready = true;
            s.route_can_run = true;
            s.edit.editing = Some(crate::edit_message::Editing {
                conversation: ORIGINAL.into(), tip: "tip".into(), turn: "turn".into(), before: None,
                set_aside: vec!["turn".into()], folder: None, offer: None, put_back: false, key: None, kept: Default::default(),
            });
            s.draft.replace_text(WORDS);
            if own { submit_composer(s, tx, false) } else { crate::send(s, tx) }
            assert!(s.flight.is_some());
            assert_eq!(s.edit.sending, own);
            crate::edit_message::sent(s, "started");
            assert!(s.edit.editing.is_none(), "the turn it was of is no longer the newest");
            assert_eq!(s.edit.rewound.is_some(), own);
        });
    }
}

#[test]
fn an_edit_says_nothing_was_changed_only_when_that_is_known() {
    let failed = crate::edit_message::put_back_failed;
    for unknown in [LOST, "Undo was started but its answer was not confirmed. Check the files before asking again."] {
        let said = failed(unknown);
        assert!(said.contains("could not confirm whether the files were put back") && !said.contains("nothing was changed"), "{said}");
        assert!(!send_away::unconfirmed(&said), "the message itself was certainly not sent");
    }
    assert!(failed("A turn is still running in this folder.").contains("nothing was changed"));
}

#[test]
fn an_edit_pressed_while_a_turn_runs_stays_in_the_box() {
    let mut rt = refusal_fixture();
    rt.update(|s, tx| {
        s.selected_ready = true;
        s.route_can_run = true;
        s.edit.editing = Some(crate::edit_message::Editing {
            conversation: ORIGINAL.into(), tip: "tip".into(), turn: "turn".into(), before: None,
            set_aside: vec!["turn".into()], folder: None, offer: None, put_back: false, key: None, kept: Default::default(),
        });
        s.seen_live = vec![ORIGINAL.into()];
        s.draft.replace_text(WORDS);
        submit_composer(s, tx, false);
    });
    assert!(rt.state.queue_rows.is_empty() && rt.state.flight.is_none());
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.composer_note.as_deref(), Some("Not sent: another turn is running here. Send your edit when it ends."));
}

// Electron: "Wait for the references to be ready. Your message is still in the box."
#[test]
fn send_waits_for_a_reference_still_being_added() {
    let mut rt = refusal_fixture();
    rt.update(|s, tx| {
        s.selected_ready = true;
        s.route_can_run = true;
        s.draft.replace_text(WORDS);
        s.references_key = ORIGINAL.into();
        s.reference_work.busy = true;
        submit_composer(s, tx, false);
    });
    assert!(rt.state.flight.is_none() && !rt.state.sending.is_pending());
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.composer_note.as_deref(), Some("Wait for the references to be ready. Your message is still in the box."));
}

const SECOND: &str = "then check the signup page";
const SECOND_REFUSAL: &str = "The host declined the second one too.";

struct TwoStarts {
    /// On the heap: these fixtures are handed from helper to helper, and in a debug build every hand-over by value
    /// keeps another whole copy of the window's state on the test's 2 MB stack (Linux ran out, 23 Dec).
    rt: Box<Runtime<State>>,
    first: mpsc::Sender<Result<Started, String>>,
    second: mpsc::Sender<Result<Started, String>>,
    landed: mpsc::Receiver<()>,
    /// The key the new conversation's box and both starting rows share.
    fresh: String,
}

/// Two new conversations sent with the mounted Send button, the second while the host still holds the first.
/// The box is left on the second one's starting row.
fn two_new_conversations_starting() -> TwoStarts {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    // As in the app: without a record to open, an accepted start asks a host that isn't there for its reply, and that
    // refusal ends the turn whenever it lands.
    s.ledger_available = true;
    s.selected_ready = true;
    s.route_can_run = true;
    s.nothing_installed = false;
    s.browser.initialized = true;
    s.selected = 0;
    pages::show(&mut s, pages::Page::Home);
    sync_draft_key(&mut s);
    let fresh = conversation_draft_key(&s).expect("Home has a box");
    assert!(fresh.starts_with("pending:"), "{fresh}");

    let (sent, seen) = mpsc::channel();
    let (first, first_answer) = mpsc::channel::<Result<Started, String>>();
    let (second, second_answer) = mpsc::channel::<Result<Started, String>>();
    let answers = std::sync::Mutex::new((Some(first_answer), Some(second_answer)));
    s.test_send = Some(Arc::new(move |target: Option<String>, prompt: String| {
        let answer = {
            let mut answers = answers.lock().unwrap();
            if prompt.contains(SECOND) { answers.1.take() } else { answers.0.take() }
        }.expect("each message is dispatched once");
        sent.send((target, prompt)).unwrap();
        answer.recv_timeout(HOLD).unwrap()
    }));
    // `detach` builds the next send's slot from `send_waker`, as the window's own setup leaves it.
    let (land, landed) = mpsc::channel();
    let waker: Waker = Arc::new(move || { let _ = land.send(()); });
    s.sending.set_waker(waker.clone());
    s.send_waker = Some(waker);

    let mut rt = Box::new(Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0)));
    rt.on_key = Some(on_key);
    rt.frame(0.05);
    rt.update(|s, _| {
        s.draft.replace_text(WORDS);
        s.attached = vec!["notes.md".into()];
    });
    press(&mut rt, "send");
    assert_eq!(seen.recv_timeout(ARRIVES).expect("the first new conversation is dispatched"),
        (None, composer::with_attachments(WORDS, &["notes.md".into()])));
    assert!(pages::is(&rt.state, pages::Page::Conversation), "its starting row takes the screen");

    press(&mut rt, "sidebar-home-button");
    assert!(pages::is(&rt.state, pages::Page::Home));
    assert_eq!(rt.state.draft.text, "");
    rt.update(|s, _| s.draft.replace_text(SECOND));
    press(&mut rt, "send");
    assert_eq!(seen.recv_timeout(ARRIVES).expect("a second new conversation starts beside the first"),
        (None, SECOND.to_owned()));
    assert!(pages::is(&rt.state, pages::Page::Conversation));
    assert!(rt.state.sending.is_pending(), "the second is the start on screen");
    assert!(send_away::pending_here(&rt.state), "the first is still with the host");
    assert_eq!(rt.state.draft.text, "");
    TwoStarts { rt, first, second, landed, fresh }
}

#[test]
fn a_tagged_draft_left_for_a_starting_conversation_keeps_its_tags() {
    let TwoStarts { mut rt, .. } = two_new_conversations_starting();
    let row = rt.state.detached_sends[0].row().expect("the first is listed as starting").0;
    let tagged = vec![rt.state.teammates[1].id.clone()];
    let mate = rt.state.teammates[0].id.clone();
    // A teammate's own box, with someone tagged in it.
    rt.update(|s, tx| crate::select_teammate(s, &mate, tx));
    for _ in 0..4 { rt.frame(0.05); }
    let own = conversation_draft_key(&rt.state).unwrap();
    rt.update(|s, _| { s.draft.replace_text("ask them both"); s.tagged = vec![s.teammates[1].id.clone()]; });
    rt.update(|s, tx| assert!(send_away::open_row(s, &row, tx)));
    for _ in 0..4 { rt.frame(0.05); }
    assert_ne!(conversation_draft_key(&rt.state).unwrap(), own);
    assert!(rt.state.tagged.is_empty(), "the tags are not the other box's");
    rt.update(|s, tx| crate::select_teammate(s, &mate, tx));
    for _ in 0..4 { rt.frame(0.05); }
    assert_eq!((rt.state.draft.text.as_str(), &rt.state.tagged), ("ask them both", &tagged));
}

fn host_answers(rt: &Runtime<State>, host: &mpsc::Sender<Result<Started, String>>, landed: &mpsc::Receiver<()>, with: Result<Started, String>) {
    let out = || usize::from(rt.state.sending.is_pending())
        + rt.state.detached_sends.iter().filter(|send| send.request.is_pending()).count();
    let before = out();
    // A Stop and the side conversations' readers wake the window through the same channel; theirs is not this answer's.
    while landed.try_recv().is_ok() {}
    host.send(with).unwrap();
    while out() == before {
        landed.recv_timeout(ARRIVES).expect("the host's answer wakes the window");
    }
}

fn answer(rt: &mut Runtime<State>, host: &mpsc::Sender<Result<Started, String>>, landed: &mpsc::Receiver<()>, with: Result<Started, String>) {
    host_answers(rt, host, landed, with);
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
}

fn started(id: &str) -> Result<Started, String> {
    Ok(Started { conversation_id: id.into(), mode: "ask".into(), turn: None })
}

#[test]
fn confirmed_first_send_refusal_offers_send_again_for_the_restored_message() {
    let TwoStarts { mut rt, first, second, landed, .. } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, started("first-start"));
    answer(&mut rt, &second, &landed, Err(REFUSAL.into()));
    assert_eq!(rt.state.draft.text, SECOND);
    let (sent, received) = mpsc::channel();
    rt.update(|s, _| s.test_send = Some(Arc::new(move |target, prompt| {
        sent.send((target, prompt)).unwrap();
        Err(REFUSAL.into())
    })));
    press(&mut rt, "first-send-again");
    assert_eq!(received.recv_timeout(ARRIVES).unwrap(), (None, SECOND.to_owned()));
}

/// "Send again" is for the message that was refused, as it was: not for other words or files, not for an older refusal,
/// and not while a message from the same box may have gone out already.
#[test]
fn send_again_is_only_for_the_very_message_that_was_refused() {
    let TwoStarts { mut rt, first, second, landed, .. } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, Err(engine::DOWN.into()));
    answer(&mut rt, &second, &landed, Err(REFUSAL.into()));
    assert_eq!(rt.state.draft.text, SECOND);
    let offered = |rt: &mut Runtime<State>| { rt.frame(0.05); rt.find("first-send-again").is_some() };
    let (id, origin) = send_away::unanswered_here(&rt.state).map(|(origin, id)| (id, origin.clone())).expect("the first may have gone out");
    assert!(!offered(&mut rt), "a second press could send beside a message nobody has answered for");
    rt.update(|s, _| { send_away::forget_unanswered(s, id).unwrap(); });
    assert!(offered(&mut rt));

    rt.update(|s, _| s.draft.replace_text("Other words"));
    assert!(!offered(&mut rt));
    rt.update(|s, _| s.draft.replace_text(SECOND));
    assert!(offered(&mut rt));
    let files = rt.state.attached.clone();
    rt.update(|s, _| s.attached.push("another.md".into()));
    assert!(!offered(&mut rt));
    rt.update(|s, _| s.attached = files);
    assert!(offered(&mut rt));

    // The first one's refusal, read late, does not take the newer one's place.
    rt.update(|s, _| send_away::remember_first_refusal(s, &origin, 0));
    assert!(offered(&mut rt));
}

#[test]
fn unconfirmed_first_send_offers_draft_recovery_without_a_retry_button() {
    let TwoStarts { mut rt, first, second, landed, .. } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, started("first-start"));
    answer(&mut rt, &second, &landed, Err(engine::DOWN.into()));
    assert!(rt.find("send-unanswered-restore").is_some());
    assert!(rt.find("first-send-again").is_none());
    assert!(rt.state.draft.text.is_empty());
}

fn queued_for(key: &str) -> composer::QueuedRow {
    composer::QueuedRow {
        id: "follow-up".into(), key: key.into(), wait_for: None, text: "and the footer".into(),
        origin: composer::queue::Origin::Person, attachments: Vec::new(), issue: None, restored: false,
        held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
    }
}

// App.tsx:5946,5966,5995: a send that certainly did not start says why once, beside the box its words are back in.
#[test]
fn a_refused_send_says_why_once() {
    let mut rt = refusal_fixture();
    let receipt = schedule_refusal(&mut rt, WORDS, &[]);
    finish_refusal(&mut rt, receipt);
    for _ in 0..5 { rt.frame(0.1); }
    assert_eq!(rt.state.draft.text, WORDS);
    let said: Vec<_> = rt.elements().into_iter().filter(|el| !el.exiting).filter_map(|el| el.text)
        .filter(|words| words.contains(REFUSAL)).collect();
    assert_eq!(said, [REFUSAL]);
}

// case: is not taken for the box of a later send from the same place
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:98–111.
#[test]
fn a_refused_first_start_is_not_put_in_the_box_of_a_later_start_from_the_same_place() {
    let TwoStarts { mut rt, first, second, landed, .. } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
    assert_eq!(rt.state.draft.text, "", "the second one's starting row keeps its own box");
    assert!(rt.state.attached.is_empty());
    assert!(rt.state.sending.is_pending(), "the second is still starting");
    assert!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(send_away::RETURNED_ELSEWHERE)));

    // The second, refused on its own row, comes back into the box; the new conversation is then back on screen,
    // and the first is there too, before the second, with its file and its reason.
    answer(&mut rt, &second, &landed, Err(SECOND_REFUSAL.into()));
    assert_eq!(rt.state.draft.text, format!("{WORDS}\n\n{SECOND}"));
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    assert!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(REFUSAL)));

    press(&mut rt, "sidebar-home-button");
    assert_eq!(rt.state.draft.text, format!("{WORDS}\n\n{SECOND}"), "given back once");
    assert_eq!(rt.state.attached, ["notes.md"]);
}

// The other end of the same case: the later start is accepted and takes its id, so the box leaves with it.
#[test]
fn a_refused_first_start_outlives_a_later_start_that_was_accepted() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("second-start"));
    assert_eq!(rt.state.draft.text, "", "the first one's words are not the second conversation's");
    assert!(rt.state.attached.is_empty());

    rt.key(rune::Key::Command('n').into());
    for _ in 0..5 { rt.frame(0.1); }
    assert_eq!(conversation_draft_key(&rt.state), Some(fresh));
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
}

// App.tsx:5759,6136–6140: each start gets its own address; another proposed first send does not share it.
#[test]
fn a_message_queued_behind_the_later_start_never_goes_to_the_earlier_conversation() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let second_key = composer_wiring::queue_key_now(&rt.state).unwrap();
    assert_ne!(second_key, fresh);
    rt.update(|s, _| s.queue_rows.push(queued_for(&second_key)));
    press(&mut rt, "sidebar-home-button");
    rt.update(|s, _| s.draft.replace_text("a third"));
    assert!(can_send(&rt.state), "a fresh start has a different address from the waiting row");
    rt.update(|s, _| s.draft.clear());

    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(rt.state.queue_rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), [second_key.as_str()]);
    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(rt.state.queue_rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["second-start"]);
}

/// The starting rows as the sidebar lists them: key, then title.
fn starting_rows(rt: &Runtime<State>) -> Vec<(String, String)> {
    recent_as_missions(&rt.state).into_iter()
        .filter(|row| row.mission_id.starts_with("pending:"))
        .map(|row| (row.mission_id, row.title))
        .collect()
}

/// The start with these words is on screen, still with the host, and still a send from the new conversation.
fn is_on_screen(rt: &Runtime<State>, words: &str, fresh: &str) {
    assert!(pages::is(&rt.state, pages::Page::Conversation));
    let origin = rt.state.send_origin.as_ref().expect("a start is on screen");
    assert_eq!(origin.words, words);
    assert_eq!(origin.draft_key, fresh, "the row still counts as the new conversation");
    let flight = rt.state.flight.as_ref().expect("its thread is drawn from its flight");
    assert!(flight.message.as_deref().is_some_and(|message| message.contains(words)) && flight.conversation_id.is_none());
    assert!(rt.state.sending.is_pending(), "opening a row neither answers nor cancels its send");
    assert_eq!(rt.state.detached_sends.len(), 1, "the other start is still with the host");
    assert!(rt.state.status.ends_with("Sending…"), "{}", rt.state.status);
}

// case: counts a starting row as the conversation it replaced, however often the box comes back to it
// Electron main c29efbfd1 a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:124–133.
#[test]
fn a_starting_row_counts_as_the_new_conversation_however_often_it_is_opened_again() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let (row_1, row_2) = (format!("{fresh}:1"), format!("{fresh}:2"));
    let row = |id: &str, title: &str| (id.to_owned(), title.to_owned());
    is_on_screen(&rt, SECOND, &fresh);
    assert_eq!(starting_rows(&rt), [row(&fresh, SECOND), row(&row_1, WORDS)], "the start left behind keeps a row");

    // The first row opened again from the list, back, and once more. The rows do not change places.
    press(&mut rt, &format!("conversation-open-{row_1}"));
    is_on_screen(&rt, WORDS, &fresh);
    assert_eq!(starting_rows(&rt), [row(&row_2, SECOND), row(&fresh, WORDS)]);
    press(&mut rt, &format!("conversation-open-{row_2}"));
    is_on_screen(&rt, SECOND, &fresh);
    press(&mut rt, &format!("conversation-open-{row_1}"));
    is_on_screen(&rt, WORDS, &fresh);
    assert_eq!(rt.state.draft.text, "");

    // Where a refusal goes says whose conversation each row was. The one left behind waits for the new conversation,
    // not for the row on screen, and has no row once it is refused.
    answer(&mut rt, &second, &landed, Err(SECOND_REFUSAL.into()));
    assert_eq!(rt.state.draft.text, "", "the first one's row keeps its own box");
    assert_eq!(starting_rows(&rt), [row(&fresh, WORDS)]);
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
    assert_eq!(rt.state.draft.text, format!("{SECOND}\n\n{WORDS}"));
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert!(starting_rows(&rt).is_empty());
}

#[test]
fn a_starting_row_opened_again_takes_its_answer_as_the_conversation_on_screen() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"));
    assert_eq!(starting_rows(&rt), [(format!("{fresh}:2"), SECOND.to_owned())], "the second is still starting");
    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"), "a late start takes no screen");
    assert!(starting_rows(&rt).is_empty());
}

#[test]
fn a_starting_row_opened_again_keeps_its_stop_and_its_mode() {
    let TwoStarts { mut rt, first, second, fresh, .. } = two_new_conversations_starting();
    // Stop on the second, while it has no id to stop.
    press(&mut rt, "send");
    assert_eq!(rt.state.stop_when_named.as_deref(), Some(fresh.as_str()));

    press(&mut rt, "sidebar-home-button");
    let (hold, held) = mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    rt.update(|s, _| {
        s.test_send = Some(Arc::new(move |_, _| {
            let _ = held.lock().unwrap().recv_timeout(HOLD);
            Err(REFUSAL.into())
        }));
        pick_composer_mode(s, "plan".into());
        s.draft.replace_text("a third");
    });
    press(&mut rt, "send");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"));

    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    assert_eq!(rt.state.composer_mode, None, "the third one's mode is not the first one's");
    assert_eq!(rt.state.stop_when_named, None, "nor is the second one's Stop");
    press(&mut rt, &format!("conversation-open-{fresh}:2"));
    assert_eq!(rt.state.stop_when_named.as_deref(), Some(fresh.as_str()), "the press is still remembered");
    assert_eq!(rt.state.status, "Stopping…");
    press(&mut rt, &format!("conversation-open-{fresh}:3"));
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"));
    // Let the three host jobs end; nothing polls their answers.
    let _ = (first.send(Err(REFUSAL.into())), second.send(Err(REFUSAL.into())), hold.send(()));
}

// The list can read a start's record before the host answers the send (sidebar_first_send_refresh_tests.rs).
#[test]
fn a_start_left_behind_is_not_listed_twice_when_its_record_is_read_first() {
    let TwoStarts { mut rt, first, second, fresh, .. } = two_new_conversations_starting();
    const MARK: &str = "window_7_2";
    rt.update(|s, _| {
        // What a Home send on the native engine leaves for its own record.
        s.window_send_id = Some(MARK.into());
        for (id, mark) in [("second-record", MARK), ("another-window", "window_8_2")] {
            s.recent.push(ConversationRow {
                id: id.into(), teammate: "Codec".into(), title: SECOND.into(), started_by: "native".into(),
                state: "running".into(), updated: "2026-12-13T00:00:00Z".into(),
            });
            s.ledger_summaries.insert(id.into(), ledger::Summary {
                mission_id: id.into(), window_send_id: Some(mark.into()), ..Default::default()
            });
        }
    });
    press(&mut rt, "sidebar-home-button");
    let rows = recent_as_missions(&rt.state);
    let listed = |id: &str| rows.iter().any(|row| row.mission_id == id);
    assert!(listed(&format!("{fresh}:2")) && !listed("second-record"), "one row for the start");
    assert!(listed("another-window"), "only its own record is hidden");
    let _ = (first.send(Err(REFUSAL.into())), second.send(Err(REFUSAL.into())));
}

struct QueueFolder(std::path::PathBuf);
impl Drop for QueueFolder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// A data folder of its own, so a message is queued and sent through the window's real queue.
fn with_a_queue_file(rt: &mut Runtime<State>) -> QueueFolder {
    let root = std::env::temp_dir()
        .join(format!("locust-send-away-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    rt.state.data = Some(store::Store::new(root.join("native"), root.join("electron")).unwrap());
    QueueFolder(root)
}

/// Enter in the box, whatever is on screen.
fn enter(rt: &mut Runtime<State>, words: &str) {
    rt.update(|s, tx| {
        s.draft.replace_text(words);
        composer_wiring::submit_composer(s, tx, false);
    });
}

fn queued_under(rt: &Runtime<State>) -> Vec<(&str, &str)> {
    rt.state.queue_rows.iter().map(|row| (row.key.as_str(), row.text.as_str())).collect()
}

// App.tsx:5759,6136–6140,7378–7390: a queued message belongs to the selected pending run, even on the same teammate.
#[test]
fn a_message_queued_on_a_starting_row_opened_again_goes_to_that_rows_conversation() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    let second_key = composer_wiring::queue_key_now(&rt.state).unwrap();
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    let first_key = composer_wiring::queue_key_now(&rt.state).unwrap();
    assert_ne!(first_key, fresh);
    assert_ne!(second_key, fresh);
    assert_ne!(first_key, second_key);
    enter(&mut rt, "for the first");
    assert_eq!(queued_under(&rt), [(first_key.as_str(), "for the first")]);

    // The other row neither shows it nor can press it or discard it; it can queue its own follow-up.
    press(&mut rt, &format!("conversation-open-{fresh}:2"));
    assert!(composer_wiring::queue_front(&rt.state).is_none());
    assert!(!rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some("for the first")));
    rt.update(|s, _| assert!(!composer_wiring::unqueue(s, false)));
    enter(&mut rt, "for the second");
    assert_eq!(queued_under(&rt), [(first_key.as_str(), "for the first"), (second_key.as_str(), "for the second")]);
    assert_eq!(rt.state.draft.text, "");
    assert_eq!(composer_wiring::queue_front(&rt.state).unwrap().text, "for the second");
    let id = rt.state.queue_rows[0].id.clone();
    rt.update(|s, tx| composer_wiring::press_queue_send(s, tx, &first_key, &id, true));
    assert!(rt.state.queue_send_now.is_none() && rt.state.stop_when_named.is_none());

    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(queued_under(&rt), [(first_key.as_str(), "for the first"), ("second-start", "for the second")], "the second one's answer leaves the first alone");
    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(queued_under(&rt), [("first-start", "for the first"), ("second-start", "for the second")]);
}

// Electron steering.ts:218–227 and App.tsx:7443: the live run on screen takes the message, whoever else is busy.
#[test]
fn a_message_queued_on_a_starting_row_waits_for_it_not_for_the_teammates_other_live_conversation() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    let teammate = rt.state.flight.as_ref().unwrap().teammate_id.clone();
    rt.update(|s, _| {
        s.mission_owners.insert("another-live-one".into(), teammate);
        s.seen_live = vec!["another-live-one".into()];
    });
    let pending = composer_wiring::queue_key_now(&rt.state).unwrap();
    assert_ne!(pending, fresh);
    enter(&mut rt, "and the footer");
    assert_eq!(queued_under(&rt), [(pending.as_str(), "and the footer")]);
    assert_eq!(rt.state.queue_rows[0].wait_for, None, "it waits for the row it was typed on");
    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(queued_under(&rt), [("second-start", "and the footer")]);
    let _ = first.send(Err(REFUSAL.into()));
}

/// The message queued behind a refused start is still in the queue, held, and nothing went to the host.
fn still_held(rt: &mut Runtime<State>, fresh: &str) {
    for _ in 0..3 { rt.update_if(|s, tx| poll(s, 0.0, tx)); }
    rt.frame(0.05);
    assert_eq!(queued_under(rt), [(fresh, "and the footer")]);
    assert!(rt.state.flight.is_none() && !rt.state.sending.is_pending() && rt.state.queue_in_flight.is_none(), "nothing was sent");
    let row = rt.state.queue_rows[0].clone();
    assert!(matches!(composer_wiring::queue_verdict_for(&rt.state, &row).1, composer::QueuedVerdict::Held { .. }));
}

// Electron App.tsx:7343–7344: the queue sends by itself only into the conversation on screen, and Home shows none.
#[test]
fn a_message_queued_behind_a_start_refused_while_home_is_shown_is_not_sent_from_home() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    enter(&mut rt, "and the footer");
    press(&mut rt, "sidebar-home-button");
    // While the start is out the message waits for it, and a press here must not arm it for later.
    let row = rt.state.queue_rows[0].clone();
    assert_eq!(composer_wiring::queue_verdict_for(&rt.state, &row), (true, composer::QueuedVerdict::Waiting));
    rt.update(|s, tx| composer_wiring::press_queue_send(s, tx, &fresh, &row.id, false));
    assert_eq!(rt.state.queue_send_now, None);
    // The first goes too, so no unanswered start keeps the box from sending.
    answer(&mut rt, &first, &landed, started("first-start"));
    answer(&mut rt, &second, &landed, Err(REFUSAL.into()));
    assert!(pages::is(&rt.state, pages::Page::Home));
    assert_eq!(rt.state.draft.text, SECOND, "the refused words are back in the box");
    still_held(&mut rt, &fresh);

    // Pressed, it goes.
    let id = rt.state.queue_rows[0].id.clone();
    let (sent, seen) = mpsc::channel();
    rt.update(|s, tx| {
        s.test_send = Some(Arc::new(move |target, prompt| {
            sent.send((target, prompt)).unwrap();
            Err(REFUSAL.into())
        }));
        composer_wiring::press_queue_send(s, tx, &fresh, &id, false);
    });
    assert_eq!(seen.recv_timeout(ARRIVES).expect("Send sends it"), (None, "and the footer".to_owned()));
}

// The other way there: refused on its own row, then the person goes Home.
#[test]
fn a_message_queued_behind_a_start_refused_on_screen_is_not_sent_by_going_home() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    enter(&mut rt, "and the footer");
    answer(&mut rt, &first, &landed, started("first-start"));
    answer(&mut rt, &second, &landed, Err(REFUSAL.into()));
    still_held(&mut rt, &fresh);
    press(&mut rt, "sidebar-home-button");
    still_held(&mut rt, &fresh);
}

// App.tsx:5062–5089: a background start is no turn of this window, and boxDrafts.ts:11–13 gives every start its own row.
#[test]
fn a_background_start_goes_while_new_conversations_are_still_unanswered() {
    use locust_core::claude_background::{BackgroundRun, BackgroundState, StartBackgroundOutcome};
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let folder = with_a_queue_file(&mut rt);
    press(&mut rt, "sidebar-home-button");
    let (sent, asked) = mpsc::channel();
    let path = folder.0.to_string_lossy().into_owned();
    rt.update(|s, _| {
        s.home.folder_path = Some(path);
        let teammate = composer_target(s).unwrap().teammate.id.clone();
        pick_composer_model(s, &teammate, TurnPick {
            runtime: Some("claude".into()), model: "account-default".into(), effort: None, account: None,
        });
        s.background_runs.start_fixture = Some(Arc::new(move |request| {
            sent.send(request.prompt.clone()).unwrap();
            StartBackgroundOutcome::Started(BackgroundRun {
                account: None, id: "background-fixture".into(), session_id: None,
                folder: request.folder, prompt: request.prompt, started_at: "2026-12-20T00:00:00Z".into(),
                conversation: None, teammate_id: None, model: None, state: BackgroundState::Working,
                waiting_for: None, name: None, brought_in: None, not_brought_in: None,
            })
        }));
        // No look at the real `claude agents` from the polls below.
        s.background_runs.next_poll_at = f64::INFINITY;
        crate::background_runs::choose(s, true);
        assert!(crate::background_runs::chosen(s));
    });
    assert!(send_away::pending_here(&rt.state), "both starts are still with the host");
    enter(&mut rt, "watch the build");
    assert_eq!(asked.recv_timeout(ARRIVES).expect("the background start is not kept waiting"), "watch the build");
    assert_eq!(rt.state.draft.text, "");
    let deadline = std::time::Instant::now() + ARRIVES;
    while crate::background_runs::pending(&rt.state) {
        rt.update(|s, tx| { crate::background_runs::poll(s, 0.0, tx); });
        assert!(std::time::Instant::now() < deadline, "background receipt never landed");
        std::thread::yield_now();
    }
    assert_eq!(rt.state.background_runs.runs[0].id, "background-fixture");

    // The two it went past are untouched, and still answered as their own.
    assert_eq!(starting_rows(&rt).len(), 2);
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
    assert_eq!(rt.state.draft.text, WORDS);
    answer(&mut rt, &second, &landed, started("second-start"));
    assert_eq!(conversation_draft_key(&rt.state), Some(fresh), "Home stays on screen");
    assert!(starting_rows(&rt).is_empty());
}

// The note is about the earlier send. On a later start's row it would read as that one's.
#[test]
fn an_unconfirmed_first_start_is_not_said_on_the_later_starts_row() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let note = send_away::unconfirmed_note(LOST);
    let drawn = |rt: &Runtime<State>| rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(note.as_str()));
    answer(&mut rt, &first, &landed, Err(LOST.into()));
    assert_eq!(rt.state.send_refusals.get(&fresh), Some(&note), "it is kept for the new conversation");
    assert!(send_away::refusal(&rt.state).is_none() && !drawn(&rt), "the second one's row does not say it");

    answer(&mut rt, &second, &landed, started("second-start"));
    assert!(!drawn(&rt), "nor does the second conversation");
    rt.key(rune::Key::Command('n').into());
    for _ in 0..5 { rt.frame(0.1); }
    assert_eq!(conversation_draft_key(&rt.state), Some(fresh));
    assert_eq!(send_away::refusal(&rt.state), Some(&note));
    assert!(drawn(&rt), "the new conversation's box does");
}

/// The engine of a window whose sends are `test_send`'s, and every Stop that reached it. A turn it was asked to stop
/// is still its own while it winds down, as in native.rs `stop`, so a second Stop would reach it too.
struct Turns {
    running: std::sync::Mutex<Vec<String>>,
    stops: std::sync::Mutex<Vec<String>>,
    /// What the first Stop is refused with. A later one is taken.
    refuses: std::sync::Mutex<Option<&'static str>>,
    held_stop: std::sync::Mutex<Option<mpsc::Receiver<()>>>,
}

impl locust_core::engine_api::EngineApi for Turns {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<Started, String> { unreachable!() }
    fn stop(&self, id: &str) -> Result<String, String> {
        self.stops.lock().unwrap().push(id.to_owned());
        let held = self.held_stop.lock().unwrap().take();
        if let Some(held) = held { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
        self.refuses.lock().unwrap().take().map_or_else(|| Ok("Stop requested".into()), |why| Err(why.into()))
    }
    fn owns(&self, id: &str) -> bool { self.running.lock().unwrap().iter().any(|turn| turn == id) }
    fn running(&self) -> Vec<String> { self.running.lock().unwrap().clone() }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { Vec::new() }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { Vec::new() }
}

impl Turns {
    /// Chosen for this process, with these ids running.
    fn installed(running: [&str; 2], refuses: Option<&'static str>) -> Arc<Self> {
        let turns = Arc::new(Turns {
            running: std::sync::Mutex::new(running.map(String::from).into()),
            stops: Default::default(),
            refuses: std::sync::Mutex::new(refuses),
            held_stop: Default::default(),
        });
        locust_core::engine_api::install(turns.clone()).unwrap();
        turns
    }
    fn stops(&self) -> Vec<String> { self.stops.lock().unwrap().clone() }
    /// A turn has wound down and the engine lets go of it.
    fn end(&self, id: &str) { self.running.lock().unwrap().retain(|turn| turn != id); }
}

const STOP_CHILD: &str = "LOCUST_SEND_AWAY_STOP_CHILD";

/// `engine_api::install` chooses the engine for the whole process, so each Stop case runs in one of its own.
/// Runs `test` there and says so; false in that process, where the case itself runs.
fn ran_in_its_own_process(test: &str) -> bool {
    if std::env::var_os(STOP_CHILD).is_some() { return false; }
    let name = format!("{}::{test}", module_path!());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env(STOP_CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    true
}

struct StoppedStart {
    starts: TwoStarts,
    turns: Arc<Turns>,
    _hook: native::hooks::Guard,
    _folder: QueueFolder,
}

/// Two new conversations starting on this window's own engine, the second on screen.
fn starting_on_this_engine(refuses: Option<&'static str>) -> StoppedStart {
    let mut starts = two_new_conversations_starting();
    let folder = with_a_queue_file(&mut starts.rt);
    let hook = native::hooks::install(starts.rt.state.data.clone().unwrap(), None);
    let turns = Turns::installed(["first-start", "second-start"], refuses);
    starts.rt.state.engine = Some(Kind::Native);
    StoppedStart { starts, turns, _hook: hook, _folder: folder }
}

/// The same, with Stop pressed on the second, which has no id yet.
fn stop_pressed_on_the_second_start(refuses: Option<&'static str>) -> StoppedStart {
    let mut stopped = starting_on_this_engine(refuses);
    press(&mut stopped.starts.rt, "send");
    assert_eq!(stopped.starts.rt.state.stop_when_named.as_deref(), Some(stopped.starts.fresh.as_str()), "the press is remembered");
    assert!(stopped.turns.stops().is_empty(), "there is nothing to name yet");
    stopped
}

/// The window's own poll until every Stop it sent is answered, then a few more: a second Stop would go out in those.
fn settle_stops(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + ARRIVES;
    while rt.state.away_stops.iter().any(|stop| stop.unanswered()) || rt.state.stopping.is_pending() {
        assert!(std::time::Instant::now() < deadline, "a Stop was never answered");
        rt.update_if(|s, tx| poll(s, 0.0, tx));
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..3 {
        rt.update_if(|s, tx| poll(s, 0.0, tx));
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
}

// Electron main c29efbfd1 App.tsx:6137–6162: the Stop is honoured once the start is named, whatever is on screen.
#[test]
fn stop_on_a_start_then_home_stops_the_turn_once_it_is_accepted() {
    if ran_in_its_own_process("stop_on_a_start_then_home_stops_the_turn_once_it_is_accepted") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, fresh } = starts;
    press(&mut rt, "sidebar-home-button");
    assert!(pages::is(&rt.state, pages::Page::Home));
    assert!(turns.stops().is_empty());

    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    assert!(pages::is(&rt.state, pages::Page::Home), "the person stays where they are");
    assert_eq!(conversation_draft_key(&rt.state), Some(fresh));
    assert_eq!(rt.state.stopped_by_you, ["second-start".to_owned()].into_iter().collect::<std::collections::HashSet<_>>(), "its receipt says who stopped it");
    // Opened now, while it winds down, it does not offer Stop again.
    let _turn = recorded(&rt, "second-start", None);
    open(&mut rt, "second-start");
    read_until(&mut rt, "the stopped turn", |s| shows_running(s, "second-start"));
    assert_eq!(stop_offered(&rt), Some(false));
    assert_eq!(turns.stops(), ["second-start"]);
    let _ = first.send(Err(REFUSAL.into()));
}

#[test]
fn stop_on_a_start_left_behind_leaves_the_conversation_on_screen_running() {
    if ran_in_its_own_process("stop_on_a_start_left_behind_leaves_the_conversation_on_screen_running") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, fresh } = starts;
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"));
    assert!(turns.stops().is_empty(), "the press was not made on this one");

    host_answers(&rt, &second, &landed, started("second-start"));
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    assert!(!rt.state.stopping.is_pending(), "the conversation on screen is not the one stopping");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"], "the one on screen is never asked to stop");
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"));
}

#[test]
fn stop_on_a_start_opened_again_before_its_answer_is_sent_once() {
    if ran_in_its_own_process("stop_on_a_start_opened_again_before_its_answer_is_sent_once") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, fresh } = starts;
    press(&mut rt, "sidebar-home-button");
    press(&mut rt, &format!("conversation-open-{fresh}:2"));
    assert_eq!(rt.state.stop_when_named.as_deref(), Some(fresh.as_str()));

    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    // Nor does leaving it afterwards send another.
    press(&mut rt, "sidebar-home-button");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"], "one press, one Stop");
    let _ = first.send(Err(REFUSAL.into()));
}

// Electron main c29efbfd1 App.tsx:6148: words only while the run is still active.
#[test]
fn a_start_left_behind_that_ended_before_its_stop_says_nothing_over_another_view() {
    if ran_in_its_own_process("a_start_left_behind_that_ended_before_its_stop_says_nothing_over_another_view") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(Some(stop_press_ui::ALREADY_ENDED));
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    press(&mut rt, "sidebar-home-button");
    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    assert_ne!(rt.state.status, stop_press_ui::ALREADY_ENDED);
    assert!(!rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(stop_press_ui::ALREADY_ENDED)));
    let _ = first.send(Err(REFUSAL.into()));
}

const WHY: &str = "The engine could not stop that turn.";

fn drawn(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(words))
}

/// Whether the box's Stop can be pressed; None when it is not a Stop.
fn stop_offered(rt: &Runtime<State>) -> Option<bool> {
    rt.elements().iter().find(|el| !el.exiting && el.key.as_deref() == Some("send"))
        .filter(|el| el.label.as_deref() == Some("Stop the running reply"))
        .map(|el| el.focusable)
}

/// The record a running turn writes, in the window's own data folder.
fn recorded(rt: &Runtime<State>, id: &str, after: Option<&str>) -> locust_core::ledger_write::LedgerWriter {
    let store = rt.state.data.clone().unwrap();
    let after = after.map(|before| locust_core::ledger_write::Continuation { mission_id: before.into(), thread: None });
    let mut turn = locust_core::ledger_write::LedgerWriter::create_continuing(
        &store, id, WORDS, "synthetic-model", "fixture-agent", after.as_ref(),
    ).unwrap();
    turn.append("run.started", serde_json::json!({}), None).unwrap();
    turn
}

fn completed(mut turn: locust_core::ledger_write::LedgerWriter) {
    turn.append("run.completed", serde_json::json!({}), None).unwrap();
}

/// What a press on a conversation's row does.
fn open(rt: &mut Runtime<State>, id: &str) {
    rt.update(|s, tx| {
        s.ledger_summaries.insert(id.into(), ledger::Summary {
            mission_id: id.into(), title: WORDS.into(), words: WORDS.into(), runtime: "codex".into(), ..Default::default()
        });
        open_recent(s, ConversationRow {
            id: id.into(), teammate: "Codec".into(), title: WORDS.into(), started_by: "native".into(),
            state: "running".into(), updated: "2026-12-13T00:00:00Z".into(),
        }, tx);
    });
    rt.frame(0.05);
}

fn shows_running(s: &State, turn: &str) -> bool {
    s.ledger.as_ref().is_some_and(|pane| !pane.loading && pane.snapshot.running && pane.snapshot.tip == turn)
}

/// The window's own poll, on a clock that moves, until its reader has read what `done` looks for.
fn read_until(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let began = std::time::Instant::now();
    while !done(&rt.state) {
        assert!(began.elapsed() < ARRIVES, "never read: {what}");
        let now = began.elapsed().as_secs_f64();
        rt.update(|s, tx| {
            // Each call has a clock of its own, so what the last one put off is due.
            if let Some(pane) = s.ledger.as_mut() { pane.due = pane.due.min(now); }
            poll(s, now, tx);
        });
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..4 { rt.frame(0.1); }
}

// Electron main c29efbfd1 App.tsx:6144–6151 puts the reason on the run that was not stopped, while it is active.
#[test]
fn why_a_left_behind_turn_was_not_stopped_is_said_on_that_turn_only() {
    if ran_in_its_own_process("why_a_left_behind_turn_was_not_stopped_is_said_on_that_turn_only") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(Some(WHY));
    let TwoStarts { mut rt, first, second, landed, fresh } = starts;
    press(&mut rt, "sidebar-home-button");
    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"], "it is not tried again");
    assert!(pages::is(&rt.state, pages::Page::Home));
    assert!(!drawn(&rt, WHY), "Home is not that turn");
    assert_ne!(rt.state.status, WHY, "the window's one status line does not carry it either");

    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    assert!(!drawn(&rt, WHY));
    let _other = recorded(&rt, "first-start", None);
    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"));
    read_until(&mut rt, "another running turn", |s| shows_running(s, "first-start"));
    assert!(!drawn(&rt, WHY), "nor is another conversation, with a turn of its own running");
    assert_eq!(stop_offered(&rt), Some(true));

    // Opened, it is kept while the record is read, then said, with Stop to press again.
    let turn = recorded(&rt, "second-start", None);
    open(&mut rt, "second-start");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    assert_eq!(rt.state.away_stops.len(), 1, "a conversation still loading does not say its turn is over");
    read_until(&mut rt, "the running turn", |s| shows_running(s, "second-start"));
    assert!(drawn(&rt, WHY));
    assert_eq!(stop_offered(&rt), Some(true));

    press(&mut rt, "sidebar-home-button");
    for _ in 0..4 { rt.frame(0.1); }
    assert!(!drawn(&rt, WHY));
    open(&mut rt, "second-start");
    read_until(&mut rt, "the running turn again", |s| shows_running(s, "second-start"));
    assert!(drawn(&rt, WHY), "looking elsewhere does not lose it");

    completed(turn);
    turns.end("second-start");
    read_until(&mut rt, "the turn's end", |s| s.ledger.as_ref().is_some_and(|pane| !pane.snapshot.running));
    assert!(!drawn(&rt, WHY), "it goes with the turn");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    assert!(rt.state.away_stops.is_empty());
    assert_eq!(turns.stops(), ["second-start"]);
}

#[test]
fn stop_pressed_again_takes_away_why_the_first_one_failed() {
    if ran_in_its_own_process("stop_pressed_again_takes_away_why_the_first_one_failed") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(Some(WHY));
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    press(&mut rt, "sidebar-home-button");
    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    let _turn = recorded(&rt, "second-start", None);
    open(&mut rt, "second-start");
    read_until(&mut rt, "the running turn", |s| shows_running(s, "second-start"));
    assert!(drawn(&rt, WHY));

    press(&mut rt, "send");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start", "second-start"], "the second press is the second Stop");
    for _ in 0..4 { rt.frame(0.1); }
    assert!(!drawn(&rt, WHY));
    assert_eq!(stop_offered(&rt), Some(false), "this one was taken");
    let _ = first.send(Err(REFUSAL.into()));
}

const REPLY: &str = "synthetic-reply";

struct StoppedReply {
    rt: Box<Runtime<State>>,
    host: mpsc::Sender<Result<Started, String>>,
    landed: mpsc::Receiver<()>,
    turns: Arc<Turns>,
    /// The reply's own record: the host writes it before it answers the send.
    turn: locust_core::ledger_write::LedgerWriter,
    _hook: native::hooks::Guard,
    _folder: QueueFolder,
}

/// A reply sent into a conversation that already has a turn, and stopped before the host has answered.
fn a_reply_stopped_while_starting(refuses: Option<&'static str>) -> StoppedReply {
    let mut s = State::default();
    ledger_transcript_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    let (host, answers) = mpsc::channel::<Result<Started, String>>();
    let answers = std::sync::Mutex::new(answers);
    s.test_send = Some(Arc::new(move |target: Option<String>, _: String| {
        assert_eq!(target.as_deref(), Some(ORIGINAL));
        answers.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap()
    }));
    let (land, landed) = mpsc::channel();
    let waker: Waker = Arc::new(move || { let _ = land.send(()); });
    s.sending.set_waker(waker.clone());
    s.send_waker = Some(waker);
    s.draft.replace_text(WORDS);
    let mut rt = Box::new(Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0)));
    press(&mut rt, "send");
    assert!(rt.state.sending.is_pending());

    let folder = with_a_queue_file(&mut rt);
    let hook = native::hooks::install(rt.state.data.clone().unwrap(), None);
    let turns = Turns::installed([ORIGINAL, REPLY], refuses);
    rt.state.engine = Some(Kind::Native);
    completed(recorded(&rt, ORIGINAL, None));
    let turn = recorded(&rt, REPLY, Some(ORIGINAL));
    press(&mut rt, "send");
    assert_eq!(rt.state.stop_when_named.as_deref(), Some(ORIGINAL), "the press is remembered");
    StoppedReply { rt, host, landed, turns, turn, _hook: hook, _folder: folder }
}

/// The same, then left for Home.
fn a_reply_stopped_then_left(refuses: Option<&'static str>) -> StoppedReply {
    let mut reply = a_reply_stopped_while_starting(refuses);
    press(&mut reply.rt, "sidebar-home-button");
    assert_eq!(reply.rt.state.detached_sends.len(), 1, "the reply is left with the host");
    reply
}

/// A `/locust` ask sent into a conversation that already answered something waits for its own turn's answer. The first
/// turn's old answer must never come back as a card ready to post in public.
#[test]
fn an_ask_from_github_waits_for_its_own_turn_not_the_conversations_first() {
    for left in [false, true] {
        let mut rt = refusal_fixture();
        let _folder = with_a_queue_file(&mut rt);
        completed(recorded(&rt, ORIGINAL, None));
        let turn = recorded(&rt, REPLY, Some(ORIGINAL));
        let store = rt.state.data.clone().unwrap();
        store.save_json("scout.json", &serde_json::json!({"settings":{"on":false},"cards":[
            {"cardId":"ask-fixture","at":"2026-12-20T12:00:00Z","key":"comment-ask:fixture","urgency":"now","said":"Fixture",
             "commentAsk":{"id":"fixture-comment","repository":"example/fixture","number":2,
                "url":"https://github.com/example/fixture/issues/2","message":"Made-up ask."}}
        ]})).unwrap();
        let (go, answers) = mpsc::channel::<Result<Started, String>>();
        let answers = std::sync::Mutex::new(answers);
        rt.state.test_send = Some(Arc::new(move |_: Option<String>, _: String| answers.lock().unwrap().recv_timeout(HOLD).unwrap()));
        let (land, landed) = mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = land.send(()); });
        rt.state.sending.set_waker(waker.clone());
        rt.state.send_waker = Some(waker);
        rt.update(|s, tx| {
            s.selected_ready = true;
            s.route_can_run = true;
            s.scout.pending_send_card_id = Some("ask-fixture".into());
            s.draft.replace_text(WORDS);
            send(s, tx);
        });
        assert!(rt.state.sending.is_pending());
        if left {
            press(&mut rt, "sidebar-home-button");
            assert_eq!(rt.state.detached_sends.len(), 1);
        }
        answer(&mut rt, &go, &landed, replied());
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(store.root().join("scout.json")).unwrap()).unwrap();
        let waiting: Vec<&String> = kept["commentTurns"].as_object().expect("the ask waits for its answer").keys().collect();
        assert_eq!(waiting, [REPLY], "left: {left}");
        assert!(kept["cards"].as_array().unwrap().is_empty(), "nothing to post yet: {kept}");
        drop(turn);
    }
}

/// The host's answer to a reply names the conversation and, apart from it, the turn.
fn replied() -> Result<Started, String> {
    Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into(), turn: Some(REPLY.into()) })
}

#[test]
fn a_reply_stopped_then_left_is_asked_to_stop_once_however_often_it_is_opened() {
    if ran_in_its_own_process("a_reply_stopped_then_left_is_asked_to_stop_once_however_often_it_is_opened") { return; }
    let StoppedReply { mut rt, host, landed, turns, turn, _hook, _folder } = a_reply_stopped_then_left(None);
    // Its record can be read before the host answers.
    open(&mut rt, ORIGINAL);
    read_until(&mut rt, "the reply's turn", |s| shows_running(s, REPLY));
    assert_eq!(stop_offered(&rt), Some(false), "the press made before leaving still stands");
    press(&mut rt, "send");
    settle_stops(&mut rt);
    assert!(turns.stops().is_empty());

    answer(&mut rt, &host, &landed, replied());
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), [REPLY], "the turn, by its own name");
    for left in [false, true] {
        if left {
            press(&mut rt, "sidebar-home-button");
            open(&mut rt, ORIGINAL);
            read_until(&mut rt, "the reply's turn again", |s| shows_running(s, REPLY));
        }
        assert_eq!(stop_offered(&rt), Some(false), "it is winding down");
        press(&mut rt, "send");
        settle_stops(&mut rt);
        assert_eq!(turns.stops(), [REPLY]);
    }
    drop(turn);
}

#[test]
fn why_a_left_behind_reply_was_not_stopped_goes_when_a_newer_turn_starts() {
    if ran_in_its_own_process("why_a_left_behind_reply_was_not_stopped_goes_when_a_newer_turn_starts") { return; }
    let StoppedReply { mut rt, host, landed, turns, turn, _hook, _folder } = a_reply_stopped_then_left(Some(WHY));
    answer(&mut rt, &host, &landed, replied());
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), [REPLY]);
    assert!(!drawn(&rt, WHY));
    open(&mut rt, ORIGINAL);
    read_until(&mut rt, "the reply's turn", |s| shows_running(s, REPLY));
    assert!(drawn(&rt, WHY));
    assert_eq!(stop_offered(&rt), Some(true));

    completed(turn);
    let _newer = recorded(&rt, "synthetic-newer", Some(REPLY));
    read_until(&mut rt, "the newer turn", |s| shows_running(s, "synthetic-newer"));
    assert!(!drawn(&rt, WHY), "it was not about this turn");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    assert!(rt.state.away_stops.is_empty());
    assert_eq!(stop_offered(&rt), Some(true));
}

// The same reply, seen to its start: the Stop goes out by the window's own path, under the turn's name too.
#[test]
fn a_reply_stopped_while_it_starts_on_screen_is_not_asked_again_after_leaving() {
    if ran_in_its_own_process("a_reply_stopped_while_it_starts_on_screen_is_not_asked_again_after_leaving") { return; }
    let StoppedReply { mut rt, host, landed, turns, turn, _hook, _folder } = a_reply_stopped_while_starting(None);
    answer(&mut rt, &host, &landed, replied());
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), [REPLY]);
    press(&mut rt, "sidebar-home-button");
    open(&mut rt, ORIGINAL);
    read_until(&mut rt, "the reply's turn", |s| shows_running(s, REPLY));
    assert_eq!(stop_offered(&rt), Some(false), "it is winding down");
    press(&mut rt, "send");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), [REPLY]);
    drop(turn);
}

/// One more read of the conversation on screen, asked for now and landed.
fn read_again(rt: &mut Runtime<State>) {
    rt.state.ledger.as_mut().unwrap().cold_tip = None; // Every read that lands writes it.
    read_until(rt, "one more read", |s| s.ledger.as_ref().is_some_and(|pane| pane.cold_tip.is_some()));
}

// Electron main c29efbfd1 App.tsx:6370-6388: an ordinary Stop that failed is said on its run while that run is active.
#[test]
fn why_a_running_turn_was_not_stopped_outlasts_the_next_read() {
    if ran_in_its_own_process("why_a_running_turn_was_not_stopped_outlasts_the_next_read") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = starting_on_this_engine(Some(WHY));
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    let turn = recorded(&rt, "second-start", None);
    answer(&mut rt, &second, &landed, started("second-start"));
    read_until(&mut rt, "the running turn", |s| shows_running(s, "second-start"));

    press(&mut rt, "send");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    assert!(drawn(&rt, WHY));
    for _ in 0..2 {
        read_again(&mut rt);
        assert!(drawn(&rt, WHY), "a read of the running turn does not take it away");
        assert_eq!(stop_offered(&rt), Some(true), "it is still running, so Stop can be pressed again");
    }

    press(&mut rt, "send");
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start", "second-start"]);
    read_again(&mut rt);
    assert!(!drawn(&rt, WHY), "the second Stop was taken");
    assert_eq!(stop_offered(&rt), Some(false));

    completed(turn);
    turns.end("second-start");
    read_until(&mut rt, "the turn's end", |s| s.ledger.as_ref().is_some_and(|pane| !pane.snapshot.running));
    assert!(rt.state.away_stops.is_empty());
    let _ = first.send(Err(REFUSAL.into()));
}

#[test]
fn why_a_running_turn_was_not_stopped_is_not_said_over_what_the_person_went_to() {
    if ran_in_its_own_process("why_a_running_turn_was_not_stopped_is_not_said_over_what_the_person_went_to") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = starting_on_this_engine(Some(WHY));
    let TwoStarts { mut rt, first, second, landed, fresh } = starts;
    let turn = recorded(&rt, "second-start", None);
    let _other = recorded(&rt, "first-start", None);
    answer(&mut rt, &second, &landed, started("second-start"));
    read_until(&mut rt, "the running turn", |s| shows_running(s, "second-start"));

    // Left before the window has read the answer.
    press(&mut rt, "send");
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    answer(&mut rt, &first, &landed, started("first-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    assert_ne!(rt.state.status, WHY, "the window's one status line is about what is on screen");
    assert!(!drawn(&rt, WHY));
    read_until(&mut rt, "the other running turn", |s| shows_running(s, "first-start"));
    assert!(!drawn(&rt, WHY));

    open(&mut rt, "second-start");
    read_until(&mut rt, "the turn that was not stopped", |s| shows_running(s, "second-start"));
    read_again(&mut rt);
    assert!(drawn(&rt, WHY), "it waited with its own turn");

    completed(turn);
    turns.end("second-start");
    read_until(&mut rt, "the turn's end", |s| s.ledger.as_ref().is_some_and(|pane| !pane.snapshot.running));
    assert!(!drawn(&rt, WHY), "and goes with it");
}

// App.tsx:6139-6151, seen to its start: `named` sends this one, under the reply's own name.
#[test]
fn why_a_reply_stopped_while_it_started_on_screen_goes_on_outlasts_the_next_read() {
    if ran_in_its_own_process("why_a_reply_stopped_while_it_started_on_screen_goes_on_outlasts_the_next_read") { return; }
    let StoppedReply { mut rt, host, landed, turns, turn, _hook, _folder } = a_reply_stopped_while_starting(Some(WHY));
    answer(&mut rt, &host, &landed, replied());
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), [REPLY]);
    read_until(&mut rt, "the reply's turn", |s| shows_running(s, REPLY));
    read_again(&mut rt);
    assert!(drawn(&rt, WHY));
    assert_eq!(stop_offered(&rt), Some(true));
    drop(turn);
}

/// Takes every worker the window's requests share, until the senders it returns are dropped.
fn every_shared_worker_busy() -> Vec<(Latest<()>, mpsc::Sender<()>)> {
    let (began, begun) = mpsc::channel();
    let busy = (0..4).map(|_| {
        let (open, shut) = mpsc::channel::<()>();
        let (request, began) = (Latest::default(), began.clone());
        request.request((), move |()| { let _ = began.send(()); let _ = shut.recv(); });
        (request, open)
    }).collect();
    for _ in 0..4 { begun.recv_timeout(ARRIVES).expect("a shared worker takes it"); }
    let (ran, runs) = mpsc::channel();
    let next: Latest<()> = Latest::default();
    next.request((), move |()| { let _ = ran.send(()); });
    assert!(runs.recv_timeout(Duration::from_millis(300)).is_err(), "there is no shared worker left");
    busy
}

// Electron starts and stops a run in calls of their own (App.tsx:6114-6162), so neither waits for other work.
#[test]
fn starts_and_a_stop_left_behind_go_while_every_shared_worker_is_busy() {
    if ran_in_its_own_process("starts_and_a_stop_left_behind_go_while_every_shared_worker_is_busy") { return; }
    let _busy = every_shared_worker_busy();
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    press(&mut rt, "sidebar-home-button");
    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    let _ = first.send(Err(REFUSAL.into()));
}

#[test]
fn a_stop_on_screen_goes_while_every_shared_worker_is_busy() {
    if ran_in_its_own_process("a_stop_on_screen_goes_while_every_shared_worker_is_busy") { return; }
    let _busy = every_shared_worker_busy();
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    answer(&mut rt, &second, &landed, started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"]);
    let _ = first.send(Err(REFUSAL.into()));
}

// App.tsx:4185–4197,8275–8282: use the drawn current row even before it has a real run id.
#[test]
fn job189_alt_arrows_step_from_the_current_starting_row() {
    let TwoStarts { mut rt, first, second, fresh, .. } = two_new_conversations_starting();
    let arrow = |key| rune::KeyEvent { key, mods: rune::Mods { alt: true, ..Default::default() } };
    rt.key(arrow(rune::Key::Down));
    rt.frame(0.05);
    is_on_screen(&rt, WORDS, &fresh);
    rt.key(arrow(rune::Key::Up));
    rt.frame(0.05);
    is_on_screen(&rt, SECOND, &fresh);
    let _ = first.send(Err(REFUSAL.into()));
    let _ = second.send(Err(REFUSAL.into()));
}

// App.tsx:6106–6111,8263–8283: the receipt swaps the visible row to its real key before history answers.
#[test]
fn job189_detached_start_has_a_real_row_before_the_recent_read() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    answer(&mut rt, &first, &landed, started("first-start"));
    assert!(!rt.state.recent.iter().any(|row| row.id == "first-start"), "history has no receipt");
    let rows = recent_as_missions(&rt.state);
    assert_eq!(rows.iter().filter(|row| row.title == WORDS).map(|row| row.mission_id.as_str()).collect::<Vec<_>>(), ["first-start"]);
    is_on_screen_after_receipt(&rt, SECOND);
    // Home starts nobody's conversations: make this one a teammate's, as one started on their own page is.
    rt.update(|s, _| {
        let mate = s.teammates[0].clone();
        s.sidebar_face_filter = Some(mate.id.clone());
        let admitted = s.send_admitted_rows.iter_mut().find(|row| row.conversation == "first-start").unwrap();
        admitted.flight.teammate_id = mate.id.clone();
        admitted.flight.header = Some(mate);
    });
    // Three times on GitHub's Linux the row was in the list and never drawn: a read of the list had failed, and a failed
    // read hid every row (sidebar_unread_list_tests.rs). If it is not drawn again, say what the list held.
    for _ in 0..20 {
        rt.frame(0.05);
        if rt.find("conversation-open-first-start").is_some() { break; }
    }
    let (x, y) = rt.find("conversation-open-first-start").unwrap_or_else(|| panic!(
        "admitted row stays under its own face filter: error {:?}, {:?}, filtered {:?}, leaving {:?}, recent {:?}, drawn {:?}",
        rt.state.recent_error,
        recent_as_missions(&rt.state).iter().map(|row| (row.mission_id.clone(), row.owner_id.clone())).collect::<Vec<_>>(),
        crate::sidebar::sidebar_missions_now(&rt.state).iter().map(|row| row.mission_id.clone()).collect::<Vec<_>>(),
        rt.elements().iter().filter(|e| e.exiting).filter_map(|e| e.key.clone()).filter(|key| key.starts_with("conversation-open")).collect::<Vec<_>>(),
        rt.state.recent.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
        rt.elements().iter().filter_map(|e| e.key.clone()).filter(|key| key.contains("conversation") || key.contains("faces")).collect::<Vec<_>>(),
    ));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.05);
    // App.tsx:1166–1168,1299–1321: a receipt makes this a live run before history.
    let menu = rt.state.row_menu.as_ref().expect("real admitted row opens its menu");
    assert_eq!(menu.target, "first-start");
    let assign = menu.items.iter().find(|item| item.label == "Assign to").unwrap();
    assert_eq!(assign.disabled_reason.as_deref(), Some("Wait for the run to finish before handing it over."));
    rt.key(rune::Key::Escape.into());
    rt.frame(0.05);
    press(&mut rt, "conversation-open-first-start");
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some("first-start"), "receipt's row opens");
    rt.update(|s, _| s.recent.push(ConversationRow {
        id: "first-start".into(), teammate: "Codec".into(), title: WORDS.into(),
        started_by: "the person".into(), state: "running".into(), updated: "2026-12-20T00:00:00Z".into(),
    }));
    rt.update(|s, _| { send_away::poll(s); });
    assert!(rt.state.send_admitted_rows.is_empty());
    assert_eq!(recent_as_missions(&rt.state).iter().filter(|row| row.mission_id == "first-start").count(), 1);
    assert!(!starting_rows(&rt).iter().any(|(key, _)| *key == format!("{fresh}:1")));
    let _ = second.send(Err(REFUSAL.into()));
}

fn is_on_screen_after_receipt(rt: &Runtime<State>, words: &str) {
    assert!(pages::is(&rt.state, pages::Page::Conversation));
    assert_eq!(rt.state.send_origin.as_ref().map(|origin| origin.words.as_str()), Some(words));
}

// Electron App.tsx:6335–6341,6112–6127: Stop belongs to the exact starting
// run. Native can still name its first start when the reply was lost.
fn stop_without_a_start_reply(detached: bool, follow_up: bool) {
    let StoppedStart { starts, turns, _hook, _folder } = stop_pressed_on_the_second_start(None);
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    // A follow-up leaves no mark for the sidebar, so its Stop is kept under the id its record carries.
    let mark = if follow_up { send_away::phase_id(&rt.state).unwrap().to_owned() } else { "window_fixture_stopped_send".to_owned() };
    rt.update(|s, _| s.window_send_id = (!follow_up).then(|| mark.clone()));
    if detached { press(&mut rt, "sidebar-home-button"); }
    answer(&mut rt, &second, &landed, Err(LOST.into()));
    assert!(turns.stops().is_empty(), "no named turn yet");
    // The list this test makes up stands in for the disk's. A poll may ask the disk for its own, which has neither run and
    // would take this one's place, so each read is let go before the next poll takes it.
    let poll = |s: &mut State, tx: &mut Tx| { s.recents.cancel(); poll(s, 0.0, tx); };
    rt.update(|s, tx| {
        s.ledger_summaries.insert("first-start".into(), ledger::Summary {
            mission_id: "first-start".into(), window_send_id: Some("different-window".into()),
            running: true, ..Default::default()
        });
        poll(s, tx);
        assert!(s.away_stops.is_empty(), "no Stop for another send");
        // Each poll may ask for the list again, and a fast disk answers before the next: keep delivering this fixture.
        s.recents.cancel();
        s.ledger_summaries.insert("second-start".into(), ledger::Summary {
            mission_id: "second-start".into(), window_send_id: Some(mark.clone()),
            ..Default::default()
        });
        poll(s, tx);
        assert!(s.away_stops.is_empty(), "a header alone is neither running nor ended");
        s.recents.cancel();
        s.ledger_summaries.get_mut("second-start").unwrap().running = true;
        poll(s, tx);
    });
    settle_stops(&mut rt);
    assert_eq!(turns.stops(), ["second-start"], "the exact recorded admission receives one Stop");
    assert_eq!(rt.state.stopped_by_you,["second-start".to_owned()].into_iter().collect::<std::collections::HashSet<_>>(),
        "the exact recovered admission, not a generic conversation, owns the press");
    let _ = first.send(Err(REFUSAL.into()));
}

#[test]
fn a_stop_survives_the_loss_of_its_on_screen_start_reply() {
    if ran_in_its_own_process("a_stop_survives_the_loss_of_its_on_screen_start_reply") { return; }
    stop_without_a_start_reply(false, false);
}

#[test]
fn a_stop_survives_the_loss_of_its_detached_start_reply() {
    if ran_in_its_own_process("a_stop_survives_the_loss_of_its_detached_start_reply") { return; }
    stop_without_a_start_reply(true, false);
}

#[test]
fn a_stop_survives_the_loss_of_its_follow_ups_on_screen_reply() {
    if ran_in_its_own_process("a_stop_survives_the_loss_of_its_follow_ups_on_screen_reply") { return; }
    stop_without_a_start_reply(false, true);
}

#[test]
fn a_stop_survives_the_loss_of_its_follow_ups_detached_reply() {
    if ran_in_its_own_process("a_stop_survives_the_loss_of_its_follow_ups_detached_reply") { return; }
    stop_without_a_start_reply(true, true);
}

// Electron App.tsx:6344–6361: the IPC request and cancelling phase are
// associated with the run ID. Another conversation's Stop is independent.
#[test]
fn two_conversations_can_stop_while_the_first_reply_is_held() {
    if ran_in_its_own_process("two_conversations_can_stop_while_the_first_reply_is_held") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = starting_on_this_engine(None);
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    answer(&mut rt, &second, &landed, Err(REFUSAL.into()));
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
    let (release, held) = mpsc::channel();
    *turns.held_stop.lock().unwrap() = Some(held);
    let _first = recorded(&rt, "first-start", None);
    let _second = recorded(&rt, "second-start", None);
    open(&mut rt, "first-start");
    read_until(&mut rt, "the first run", |s| shows_running(s, "first-start"));
    press(&mut rt, "send");
    read_until(&mut rt, "the first Stop request", |_| turns.stops() == ["first-start"]);
    open(&mut rt, "second-start");
    read_until(&mut rt, "the second run", |s| shows_running(s, "second-start"));
    assert_eq!(stop_offered(&rt), Some(true), "the first Stop must not disable the second");
    press(&mut rt, "send");
    read_until(&mut rt, "the second Stop request", |_| turns.stops() == ["first-start", "second-start"]);
    release.send(()).unwrap();
    settle_stops(&mut rt);
    open(&mut rt, "first-start");
    read_until(&mut rt, "the first run still winding down", |s| shows_running(s, "first-start"));
    assert_eq!(stop_offered(&rt), Some(false), "the first Stop remains acknowledged");
    assert_eq!(turns.stops(), ["first-start", "second-start"]);
}


#[test]
fn job228_stop_and_send_on_a_starting_row_follows_its_named_receipt() {
    if ran_in_its_own_process("job228_stop_and_send_on_a_starting_row_follows_its_named_receipt") { return; }
    let StoppedStart { starts, turns, _hook, _folder } = starting_on_this_engine(None);
    let TwoStarts { mut rt, first, second, landed, .. } = starts;
    // A queued follow-up on the first screen's independent still-starting
    // row gets its own queue address. Press its actual Stop and send now.
    enter(&mut rt,"Send these words after Stop.");
    let before=composer_wiring::queue_front(&rt.state).unwrap();
    assert!(before.key.starts_with("pending-start:"));
    press(&mut rt,"queued-stop-and-send");
    assert_eq!(rt.state.queue_send_now,Some((before.key.clone(),before.id.clone())));
    assert!(turns.stops().is_empty(),"the start has no exact id yet");
    let running=recorded(&rt,"second-start",None);
    answer(&mut rt,&second,&landed,started("second-start"));
    settle_stops(&mut rt);
    assert_eq!(turns.stops(),["second-start"]);
    read_until(&mut rt,"the admitted running row",|s|shows_running(s,"second-start"));
    assert!(drawn(&rt,"Send these words after Stop."));
    let row=composer_wiring::queue_front(&rt.state).unwrap();
    assert_eq!(row.key,"second-start");
    assert_eq!(row.id,before.id);
    assert_eq!(rt.state.queue_send_now,Some(("second-start".into(),before.id)),
        "the person's actual press follows that exact admitted row, not its old address");
    // The cancelled run does not automatically send an ordinary queued
    // follow-up. The pressed Stop and send is the explicit authority.
    answer(&mut rt,&first,&landed,Err(REFUSAL.into()));
    let (sent,seen)=mpsc::channel();
    let (release,held)=mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.update(|s,_|{
        s.test_send=Some(Arc::new(move |target,prompt|{
            sent.send((target,prompt)).unwrap();
            let _=held.lock().unwrap().recv_timeout(Duration::from_secs(30));
            Err(REFUSAL.into())
        }));
    });
    let mut running=running;
    running.append("run.cancelled",serde_json::json!({}),None).unwrap();
    drop(running);
    turns.end("second-start");
    read_until(&mut rt,"the cancelled turn and its forced follow-up",|s|s.queue_rows.is_empty());
    let (target,words)=seen.recv_timeout(Duration::from_secs(30)).expect("the explicit queue press must send");
    assert_eq!(target.as_deref(),Some("second-start"));
    assert_eq!(words,"Send these words after Stop.");
    assert!(seen.try_recv().is_err());
    release.send(()).unwrap();
}

// App.tsx:6136–6140 rekeys on a receipt, never admits a later first send as the earlier one.
#[test]
fn job189_an_unconfirmed_starts_queue_cannot_go_behind_a_later_send() {
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    enter(&mut rt, "its original queued words");
    press(&mut rt, "sidebar-home-button");
    answer(&mut rt, &second, &landed, Err("Locust's engine did not answer: fixture disconnect".into()));
    assert_eq!(queued_under(&rt), [(fresh.as_str(), "its original queued words")]);
    assert!(rt.state.queue_rows[0].restored);
    // This receipt is for the earlier, still distinct run; it must not take this one's saved words.
    answer(&mut rt, &first, &landed, started("first-start"));
    assert_eq!(queued_under(&rt), [(fresh.as_str(), "its original queued words")]);
    assert!(matches!(composer_wiring::queue_verdict_for(&rt.state, &rt.state.queue_rows[0]).1, composer::QueuedVerdict::Held { .. }));
    assert!(rt.state.queue_send_now.is_none());
}

// Electron startPhase.ts:13–45 routes the phase to the starting run, and
// ThreadItems.tsx:1100–1105 sweeps the phase word itself. Two starts by one
// teammate require the exact send key rather than a teammate-global label.
#[test]
fn each_starting_row_draws_its_own_current_start_phase() {
    use locust_core::start_timing::{Clock, Phase};
    let TwoStarts { mut rt, first, second, landed, fresh } = two_new_conversations_starting();
    let first_id = rt.state.detached_sends[0].phase_id_for_test().expect("the first press has a phase id").to_owned();
    let second_id = send_away::phase_id(&rt.state).unwrap().to_owned();
    assert_ne!(first_id, second_id);
    let first_clock = Clock::sent();
    first_clock.track(Some(&first_id), "codex");
    first_clock.mark(Phase::Looking);
    let second_clock = Clock::sent();
    second_clock.track(Some(&second_id), "codex");
    second_clock.mark(Phase::Briefing);
    let label = |rt: &mut Runtime<State>, wanted: &str| {
        rt.update_if(|s, _| send_away::poll(s));
        rt.frame(0.05);
        let drawn = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("live-step-label"))
            .expect("the selected starting row draws a headline");
        assert!(drawn.text.as_deref() == Some(wanted) || drawn.label.as_deref() == Some(wanted),
            "drawn label {:?}, text {:?}, wanted {wanted}", drawn.label, drawn.text);
    };
    label(&mut rt, "Briefing…");
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    label(&mut rt, "Looking for Codex…");

    // The first start changes while on screen. The second one's phase then
    // changes off screen, and opening its own row reads only that phase.
    first_clock.mark(Phase::Briefing);
    label(&mut rt, "Briefing…");
    second_clock.mark(Phase::ReadingFolder);
    press(&mut rt, &format!("conversation-open-{fresh}:2"));
    label(&mut rt, "Reading the folder…");
    second_clock.mark(Phase::StartingRuntime);
    let woke = rt.update_if(|s, _| send_away::poll(s));
    label(&mut rt, "Starting Codex…");
    assert!(woke, "a phase-only data wake redraws the mounted line");
    press(&mut rt, &format!("conversation-open-{fresh}:1"));
    label(&mut rt, "Briefing…");

    // A runtime's first word drops its host's phase even when the start's
    // widget has not yet received the completed send receipt.
    first_clock.began();
    label(&mut rt, "Starting…");
    answer(&mut rt, &second, &landed, Err(SECOND_REFUSAL.into()));
    answer(&mut rt, &first, &landed, Err(REFUSAL.into()));
}

// App.tsx:966–992: a reply left behind before the host answered is still the teammate's work, so removing them says so.
#[test]
fn removing_a_teammate_whose_send_was_left_behind_says_it_stops_their_work() {
    let mate = |id: &str| Teammate {
        id: id.into(), name: "Wren".into(), role: "Builder".into(), runtime: Some("codex".into()),
        model: None, account: None, busy: false, runs_in: "folder".into(), folder: None,
    };
    let mut s = State::default();
    s.teammates = vec![mate("tm_left"), mate("tm_idle")];
    s.send_origin = Some(crate::send_away::Origin { draft_key: ORIGINAL.into(), queue_key: None, words: WORDS.into(), files: None, carried: Default::default() });
    s.flight = Some(Flight {
        teammate_id: "tm_left".into(), conversation_id: Some(ORIGINAL.into()), header: None, after_tip: None,
        message: Some(WORDS.into()),
    });
    assert!(crate::send_away::detach(&mut s));
    assert!(s.flight.is_none());
    let mut asks = |id: &str| {
        crate::context_menu::open_teammate_menu(&mut s, id, (0.0, 0.0));
        s.row_menu.as_ref().unwrap().items.iter().find_map(|item| item.confirm_label.clone()).unwrap()
    };
    assert_eq!(asks("tm_left"), "Remove, and stop what they are running?");
    assert_eq!(asks("tm_idle"), "Remove for good?");
}

fn job229_until(rt:&mut Runtime<State>,what:&str,done:impl Fn(&State)->bool) {
    let began=std::time::Instant::now();
    while !done(&rt.state) {
        assert!(began.elapsed()<Duration::from_secs(30),"never read: {what}");
        let now=began.elapsed().as_secs_f64();
        rt.update(|s,tx|{
            if let Some(pane)=s.ledger.as_mut(){pane.due=pane.due.min(now);}
            poll(s,now,tx);
        });
        rt.frame(0.05);
        std::thread::yield_now();
    }
    for _ in 0..8 {rt.frame(0.05);}
}

fn job229_cancel(mut writer:locust_core::ledger_write::LedgerWriter) {
    writer.append("run.cancelled",serde_json::json!({}),None).unwrap();
}

fn job229_stopped_title(rt:&mut Runtime<State>,mission:&str,person:bool){
    job229_until(rt,"the exact cancelled ledger tip",|s|s.ledger.as_ref().is_some_and(|pane|
        !pane.loading && pane.snapshot.tip==mission && pane.snapshot.run_end==Some(ledger::RunEnd::Cancelled)));
    let titles=rt.elements().into_iter().filter_map(|e|(!e.exiting).then_some(e.text).flatten())
        .filter(|text|text.starts_with("You stopped this run")||text.starts_with("This run was stopped")).collect::<Vec<_>>();
    assert_eq!(titles.len(),1,"only the newest cancellation card: {titles:?}");
    let words=if person {"You stopped this run"} else {"This run was stopped"};
    assert!(titles[0].starts_with(words),"{mission}: {titles:?}");
}

fn job229_stop_window()->(Box<Runtime<State>>,Arc<Turns>,native::hooks::Guard,QueueFolder){
    let StoppedStart{starts,turns,_hook,_folder}=starting_on_this_engine(None);
    let TwoStarts{mut rt,first,second,landed,..}=starts;
    answer(&mut rt,&second,&landed,Err(REFUSAL.into()));
    answer(&mut rt,&first,&landed,Err(REFUSAL.into()));
    turns.running.lock().unwrap().clear();
    (rt,turns,_hook,_folder)
}

#[test]
fn job229_two_person_stops_in_one_thread_never_claim_its_unpressed_followup_or_restart(){
    if ran_in_its_own_process("job229_two_person_stops_in_one_thread_never_claim_its_unpressed_followup_or_restart"){return;}
    let (mut rt,turns,_hook,_folder)=job229_stop_window();
    let store=rt.state.data.clone().unwrap();
    let first=recorded(&rt,"m_stop_root",None);
    *turns.running.lock().unwrap()=vec!["m_stop_root".into()];
    open(&mut rt,"m_stop_root");
    job229_until(&mut rt,"first named Stop",|s|shows_running(s,"m_stop_root")&&can_stop(s));
    press(&mut rt,"send");
    job229_until(&mut rt,"first real Stop",|_|turns.stops()==["m_stop_root"]);
    settle_stops(&mut rt);
    turns.end("m_stop_root");job229_cancel(first);
    job229_stopped_title(&mut rt,"m_stop_root",true);

    // Same conversation, another admitted mission, stopped by someone else.
    let second=recorded(&rt,"m_stop_next",Some("m_stop_root"));
    *turns.running.lock().unwrap()=vec!["m_stop_next".into()];
    open(&mut rt,"m_stop_root");
    job229_until(&mut rt,"second named turn",|s|shows_running(s,"m_stop_next"));
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(),Some("m_stop_root"));
    turns.end("m_stop_next");job229_cancel(second);
    job229_stopped_title(&mut rt,"m_stop_next",false);

    // A route switch shares the person's earlier message, not its mission
    // identity. A Stop on this carried run is a second independent press.
    let mut third=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_stop_carried","Carry on",
        "fixture-model","fixture","claude",&[],None,&serde_json::json!({
            "continuesFrom":{"missionId":"m_stop_next","reason":"route-switch"},
            "startedBy":{"kind":"carry-on","from":"codex"}
        })).unwrap();
    third.append("run.started",serde_json::json!({}),None).unwrap();
    *turns.running.lock().unwrap()=vec!["m_stop_carried".into()];
    open(&mut rt,"m_stop_root");
    job229_until(&mut rt,"carried running turn",|s|shows_running(s,"m_stop_carried")&&can_stop(s));
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(),Some("m_stop_root"));
    press(&mut rt,"send");
    job229_until(&mut rt,"carried Stop",|_|turns.stops()==["m_stop_root","m_stop_carried"]);
    settle_stops(&mut rt);
    turns.end("m_stop_carried");job229_cancel(third);
    job229_stopped_title(&mut rt,"m_stop_carried",true);
    assert_eq!(rt.state.stopped_by_you,["m_stop_root".to_owned(),"m_stop_carried".to_owned()].into_iter().collect::<std::collections::HashSet<_>>());

    // Like Electron's restoredLiveRun, a fresh window reads the ledger,
    // not the departed window's live Stop-pressed flags.
    drop(rt);
    let mut s=State::default();crate::scenes::team_scene(&mut s);seed_picture_agents(&mut s);
    s.data=Some(store);s.engine=Some(Kind::Native);s.demo=false;s.browser.initialized=true;
    let mut restarted=Box::new(Runtime::new(s,view,(1215.,800.),Env::new(true,1.)));
    open(&mut restarted,"m_stop_root");
    job229_stopped_title(&mut restarted,"m_stop_carried",false);
}

fn job229_stop_before_followup_receipt(away:bool,legacy:bool,ended:bool){
    let (mut rt,turns,_hook,_folder)=job229_stop_window();
    let anchor=recorded(&rt,"m_stop_earlier",None);completed(anchor);
    open(&mut rt,"m_stop_earlier");
    job229_until(&mut rt,"completed anchor",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip=="m_stop_earlier"&&p.snapshot.run_end==Some(ledger::RunEnd::Completed)));
    let (sent,seen)=mpsc::channel();let (answer_tx,held)=mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.update(|s,_|{
        s.test_send=Some(Arc::new(move|target,prompt|{
            sent.send((target,prompt)).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap()
        }));
        s.draft.replace_text("Follow up");
    });
    // A conversation just opened keeps Send grey until the history says whose it is; a person presses once it is live.
    job229_until(&mut rt,"Send live again",|s|can_send(s)||can_queue(s));
    press(&mut rt,"send");
    // The window may still count the ended turn as running at the press: the words then wait in the queue, and its next
    // looks send them. So it goes on looking here, as a window does.
    let (began,mut sent)=(std::time::Instant::now(),None);
    while sent.is_none() {
        assert!(began.elapsed()<Duration::from_secs(30),"never sent: box {:?}, queue {:?}, note {:?}, held {:?}, blocked {:?}, can send {}, owner awaited {}, flight {}",
            rt.state.draft.text,rt.state.queue_rows,rt.state.composer_note,rt.state.queue_error,
            send_blocked_now(&rt.state),can_send(&rt.state),recent_owner_waiting(&rt.state),rt.state.flight.is_some());
        let now=began.elapsed().as_secs_f64();
        rt.update(|s,tx|{poll(s,now,tx);});
        rt.frame(0.05);
        sent=seen.recv_timeout(Duration::from_millis(5)).ok();
    }
    assert_eq!(sent.unwrap(),(Some("m_stop_earlier".into()),"Follow up".into()));
    press(&mut rt,"send");
    assert!(rt.state.stop_when_named.is_some());
    assert!(rt.state.stopped_by_you.is_empty(),"do not attribute a stop to the earlier mission while the new id is unknown");
    if away{press(&mut rt,"sidebar-home-button");}
    let child=recorded(&rt,"m_stop_followup",Some("m_stop_earlier"));
    *turns.running.lock().unwrap()=vec![if legacy{"m_stop_earlier".into()}else{"m_stop_followup".into()}];
    if ended{*turns.refuses.lock().unwrap()=Some(stop_press_ui::ALREADY_ENDED);}
    answer_tx.send(Ok(Started {conversation_id:"m_stop_earlier".into(),mode:"ask".into(),
        turn:(!legacy).then(||"m_stop_followup".into())})).unwrap();
    let expected=if legacy{"m_stop_earlier"}else{"m_stop_followup"};
    job229_until(&mut rt,"one named Stop",|_|turns.stops()==[expected]);
    settle_stops(&mut rt);
    assert_eq!(rt.state.stopped_by_you,if legacy||ended{Default::default()}else{["m_stop_followup".to_owned()].into_iter().collect::<std::collections::HashSet<_>>()});
    turns.end(expected);job229_cancel(child);
    if away{open(&mut rt,"m_stop_earlier");}
    job229_stopped_title(&mut rt,"m_stop_followup",!legacy&&!ended);
    assert_eq!(turns.stops(),[expected]);
}

#[test]
fn job229_stop_before_followup_id_uses_the_admitted_mission(){
    if ran_in_its_own_process("job229_stop_before_followup_id_uses_the_admitted_mission"){return;}
    job229_stop_before_followup_receipt(false,false,false);
}
#[test]
fn job229_stop_before_followup_id_while_away_uses_the_admitted_mission(){
    if ran_in_its_own_process("job229_stop_before_followup_id_while_away_uses_the_admitted_mission"){return;}
    job229_stop_before_followup_receipt(true,false,false);
}
#[test]
fn job229_legacy_followup_receipt_without_turn_id_cannot_claim_the_anchor(){
    if ran_in_its_own_process("job229_legacy_followup_receipt_without_turn_id_cannot_claim_the_anchor"){return;}
    job229_stop_before_followup_receipt(true,true,false);
}

#[test]
fn job229_stop_that_loses_the_owner_race_does_not_claim_a_cancelled_card(){
    if ran_in_its_own_process("job229_stop_that_loses_the_owner_race_does_not_claim_a_cancelled_card"){return;}
    let (mut rt,turns,_hook,_folder)=job229_stop_window();
    let writer=recorded(&rt,"m_stop_race",None);
    *turns.running.lock().unwrap()=vec!["m_stop_race".into()];
    open(&mut rt,"m_stop_race");
    job229_until(&mut rt,"the drawn Stop",|s|shows_running(s,"m_stop_race")&&can_stop(s));
    // Ownership disappears after drawing, before the press's fresh read.
    // Another owner has ended it. There is no Stop accepted by the engine.
    turns.end("m_stop_race");
    let (x,y)=rt.find("send").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
    job229_until(&mut rt,"the refused Stop receipt",|s|!s.stopping_receipt_pending&&!s.stopping.is_pending());
    assert!(turns.stops().is_empty());
    assert!(rt.state.stopped_by_you.is_empty(),"a definite already-ended refusal did not stop this run");
    job229_cancel(writer);
    job229_stopped_title(&mut rt,"m_stop_race",false);
}

#[test]
fn job229_legacy_attached_followup_receipt_without_turn_id_cannot_claim_the_anchor(){
    if ran_in_its_own_process("job229_legacy_attached_followup_receipt_without_turn_id_cannot_claim_the_anchor"){return;}
    job229_stop_before_followup_receipt(false,true,false);
}

#[test]
fn job229_away_start_receipt_that_already_ended_does_not_claim_the_card(){
    if ran_in_its_own_process("job229_away_start_receipt_that_already_ended_does_not_claim_the_card"){return;}
    job229_stop_before_followup_receipt(true,false,true);
}

fn job229_parked_refused_stop(answered_before_leaving:bool){
    let (mut rt,turns,_hook,_folder)=job229_stop_window();
    let writer=recorded(&rt,"m_stop_parked",None);
    *turns.running.lock().unwrap()=vec!["m_stop_parked".into()];
    *turns.refuses.lock().unwrap()=Some(stop_press_ui::ALREADY_ENDED);
    let (release,held)=mpsc::channel();
    *turns.held_stop.lock().unwrap()=Some(held);
    open(&mut rt,"m_stop_parked");
    job229_until(&mut rt,"the actual Stop button",|s|shows_running(s,"m_stop_parked")&&can_stop(s));
    press(&mut rt,"send");
    job229_until(&mut rt,"the held Stop",|_|turns.stops()==["m_stop_parked"]);
    assert_eq!(rt.state.stopping_turn.as_deref(),Some("m_stop_parked"));
    assert_eq!(rt.state.stopping_person_turn.as_deref(),Some("m_stop_parked"));
    assert!(rt.state.stopping_receipt_pending && rt.state.stopping.is_pending());
    assert!(rt.state.stopped_by_you.contains("m_stop_parked"));
    assert!(rt.state.away_stops.is_empty());

    // Home deliberately covers an ordinary running flight without
    // detaching it. A real conversation-row press always swaps the reader,
    // and therefore parks its Stop. Supply a real second local record and
    // the list reader's corresponding published row, not a fake callback.
    completed(recorded(&rt,"m_stop_other",None));
    let owner=rt.state.ledger.as_ref().unwrap().header.id.clone();
    rt.update(|s,_|{
        s.recent.retain(|row|row.id!="m_stop_other");
        s.recent.push(ConversationRow{id:"m_stop_other".into(),teammate:"Codec".into(),
            title:"Another conversation".into(),started_by:"native".into(),
            state:"completed".into(),updated:"2026-12-13T00:00:00Z".into()});
        s.ledger_summaries.insert("m_stop_other".into(),ledger::Summary {
            mission_id:"m_stop_other".into(),title:"Another conversation".into(),
            words:"Another conversation".into(),runtime:"codex".into(),..Default::default()
        });
        s.mission_owners.insert("m_stop_other".into(),owner);
    });
    rt.frame(0.05);
    assert!(rt.find("conversation-open-m_stop_other").is_some(),"another actual conversation row is drawn");
    if answered_before_leaving{
        release.send(()).unwrap();
        let deadline=std::time::Instant::now()+Duration::from_secs(30);
        while rt.state.stopping.is_pending(){
            assert!(std::time::Instant::now()<deadline,"the refusal never arrived");std::thread::yield_now();
        }
        // No app poll between the answer and this real row press:
        // park_stop consumes the settled response itself.
        assert!(rt.state.stopping_receipt_pending);
        assert!(rt.state.stopped_by_you.contains("m_stop_parked"));
        press(&mut rt,"conversation-open-m_stop_other");
        assert!(rt.state.away_stops.is_empty(),"the settled refusal is consumed at the handoff");
    }else{
        press(&mut rt,"conversation-open-m_stop_other");
        assert_eq!(rt.state.away_stops.len(),1,"the original receipt moved into the parked slot");
        assert!(rt.state.away_stops[0].unanswered(),"the held answer was not discarded");
        assert!(rt.state.stopped_by_you.contains("m_stop_parked"));
        release.send(()).unwrap();
    }
    assert!(pages::is(&rt.state,pages::Page::Conversation));
    assert_eq!(rt.state.ledger.as_ref().and_then(|pane|pane.conversation.conversation_id.as_deref()),Some("m_stop_other"));
    assert!(rt.state.stopping_turn.is_none()&&!rt.state.stopping_receipt_pending&&!rt.state.stopping.is_pending(),
        "the replacement conversation has a fresh Stop slot");
    settle_stops(&mut rt);
    assert!(rt.state.stopped_by_you.is_empty());
    turns.end("m_stop_parked");job229_cancel(writer);
    open(&mut rt,"m_stop_parked");
    job229_stopped_title(&mut rt,"m_stop_parked",false);
    assert_eq!(turns.stops(),["m_stop_parked"]);
}

#[test]
fn job229_home_press_parks_already_answered_refusal_without_claiming_stop(){
    if ran_in_its_own_process("job229_home_press_parks_already_answered_refusal_without_claiming_stop"){return;}
    job229_parked_refused_stop(true);
}

#[test]
fn job229_home_press_parks_held_stop_then_refusal_clears_its_mark(){
    if ran_in_its_own_process("job229_home_press_parks_held_stop_then_refusal_clears_its_mark"){return;}
    job229_parked_refused_stop(false);
}

// Composer.tsx:715–719,1297–1303,1573–1598: the actual up/down
// history is ephemeral and must not eat text edited after a recall.
#[test]
fn job250_history_walks_real_attempted_messages_and_editing_leaves_the_walk() {
    #[inline(never)]
    fn history_window() -> Box<Runtime<State>> {
        let mut s = State::default();
        ledger_transcript_scene(&mut s);
        seed_picture_agents(&mut s);
        s.demo = false;
        s.selected_ready = true;
        s.route_can_run = true;
        s.browser.initialized = true;
        pages::show(&mut s, pages::Page::Conversation);
        sync_draft_key(&mut s);
        Box::new(Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0)))
    }
    let mut rt = history_window();
    let (sent, seen) = mpsc::channel();
    let (woke, wakes) = mpsc::channel();
    rt.update(|s, _| {
        s.test_send = Some(Arc::new(move |target, prompt| {
            sent.send((target,prompt)).unwrap();
            Err(REFUSAL.to_owned())
        }));
        s.sending.set_waker(Arc::new(move || { let _ = woke.send(()); }));
    });
    fn key(rt: &mut Runtime<State>, key: Key) {
        rt.key(key.into());
        rt.frame(0.016);
    }
    fn clear_box(rt: &mut Runtime<State>) {
        press(rt, "composer");
        rt.key(rune::KeyEvent { key: Key::Command('a'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os="macos"), ..Default::default() } });
        rt.frame(0.016);
        key(rt, Key::Backspace);
        assert!(rt.state.draft.text.is_empty());
    }

    for text in ["First made-up line", "Second made-up line"] {
        press(&mut rt,"composer");
        rt.paste(text);
        rt.frame(0.016);
        press(&mut rt,"send");
        assert_eq!(seen.recv_timeout(ARRIVES).unwrap(),(Some(ORIGINAL.into()),text.into()));
        let until = std::time::Instant::now()+ARRIVES;
        loop {
            rt.update_if(|s,tx| poll(s,0.0,tx));
            rt.frame(0.016);
            if rt.state.draft.text == text { break; }
            wakes.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).unwrap();
        }
        assert!(rt.elements().iter().any(|e|!e.exiting && e.text.as_deref()==Some(REFUSAL)));
        clear_box(&mut rt);
    }
    key(&mut rt, Key::Up); assert_eq!(rt.state.draft.text,"Second made-up line");
    key(&mut rt, Key::Up); assert_eq!(rt.state.draft.text,"First made-up line");
    key(&mut rt, Key::Up); assert_eq!(rt.state.draft.text,"First made-up line");
    key(&mut rt, Key::Down); assert_eq!(rt.state.draft.text,"Second made-up line");
    key(&mut rt, Key::Down); assert!(rt.state.draft.text.is_empty());
    key(&mut rt, Key::Up);
    rt.paste(" plus my edit");
    rt.frame(0.016);
    let edited = rt.state.draft.text.clone();
    assert!(edited.contains("plus my edit"));
    key(&mut rt,Key::Up);
    assert_eq!(rt.state.draft.text,edited,"the real Up must move the caret, not discard a recalled edit");
    assert!(rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some("composer") && e.focused));
    assert!(seen.try_recv().is_err(),"walking or editing history never dispatches a message");
}

// Job253: a note on a diff is itself a message (Composer.tsx:1239).
#[test]
fn job253_a_notes_only_message_is_sent_by_the_real_button() {
    let mut rt = boxed_refusal_fixture();
    rt.state.diff_notes.waiting = vec![locust_core::diff_notes::DiffNote {
        key: "src/example.rs:1".into(), path: "src/example.rs".into(), line: Some(1),
        kind: '+', code: "fn example() {}".into(), text: "Keep this note".into()
    }];
    rt.state.selected_ready = true;
    rt.state.route_can_run = true;
    rt.state.draft.clear();
    let (sent, seen) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = std::sync::Mutex::new(held);
    rt.state.test_send = Some(Arc::new(move |_, prompt| {
        sent.send(prompt).unwrap();
        held.lock().unwrap().recv_timeout(HOLD).unwrap();
        Err(REFUSAL.into())
    }));
    rt.frame(0.05);
    assert!(rt.find("diff-notes-tile").is_some());
    assert!(can_send(&rt.state));
    press(&mut rt, "send");
    assert!(rt.state.flight.is_some(), "the enabled Send must actually start the notes-only packet");
    assert!(seen.recv_timeout(ARRIVES).unwrap().contains("Keep this note"));
    release.send(()).unwrap();
}

// A note-only follow-up is neither an accidental Stop nor a blank queued row.
// It must leave the actual box only after the queue accepts the full note.
#[test]
fn job254_notes_only_follow_up_waits_on_its_starting_row() {
    let TwoStarts { mut rt, first, second, landed, fresh: _ } = two_new_conversations_starting();
    let _folder = with_a_queue_file(&mut rt);
    let key = composer_wiring::queue_key_now(&rt.state).unwrap();
    rt.state.diff_notes.waiting = vec![locust_core::diff_notes::DiffNote {
        key: "src/example.rs:1".into(), path: "src/example.rs".into(), line: Some(1),
        kind: '+', code: "fn example() {}".into(), text: "A note for the next turn".into()
    }];
    rt.state.draft.clear();
    rt.frame(0.05);
    assert!(can_queue(&rt.state));
    press(&mut rt, "send");
    let row = composer_wiring::queue_front(&rt.state).expect("the notes-only packet is queued");
    assert_eq!(row.key, key);
    assert!(row.text.contains("A note for the next turn"));
    assert!(rt.state.diff_notes.waiting.is_empty(), "the saved row, not the next draft, owns those notes");
    assert!(rt.state.stop_when_named.is_none(), "queueing notes never presses Stop");
    answer(&mut rt, &second, &landed, started("second-start"));
    answer(&mut rt, &first, &landed, started("first-start"));
}

// Job253: the complete unsent packet, not just its typed words, comes back from a definite refusal.
#[test]
fn job253_refused_send_keeps_the_point_and_diff_note() {
    let mut rt = boxed_refusal_fixture();
    let point = locust_core::browser_point::read_browser_point(&serde_json::json!({
        "selector": "button#save", "html": "<button id=\"save\">Save</button>", "htmlLength": 31,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600},
        "styles": {}
    }), "http://127.0.0.1:9786/").expect("made-up picker answer").point;
    rt.update(move |s, _| page_points_ui::take_answer(s, locust_core::browser_point::PointAnswer::Picked { point, png: None }));
    rt.frame(0.05);
    press(&mut rt, "point-1/note");
    rt.paste("Explain this button");
    rt.frame(0.05);
    assert_eq!(rt.state.page_points.notes["point-1"].text, "Explain this button", "the actual point editor holds the typed note");
    rt.state.diff_notes.waiting = vec![locust_core::diff_notes::DiffNote {
        key: "src/example.rs:1".into(), path: "src/example.rs".into(), line: Some(1),
        kind: '+', code: "fn example() {}".into(), text: "Keep this note".into()
    }];
    rt.state.draft.replace_text(WORDS);
    rt.state.selected_ready = true;
    rt.state.route_can_run = true;
    let (sent, seen) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = std::sync::Mutex::new(held);
    rt.state.test_send = Some(Arc::new(move |_, prompt| {
        sent.send(prompt).unwrap();
        held.lock().unwrap().recv_timeout(HOLD).unwrap();
        Err(REFUSAL.into())
    }));
    let (land, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
    rt.frame(0.05);
    press(&mut rt, "send");
    let prompt = seen.recv_timeout(ARRIVES).unwrap();
    assert!(prompt.contains("Explain this button") && prompt.contains("Keep this note"), "{prompt}");
    release.send(()).unwrap();
    landed.recv_timeout(ARRIVES).unwrap();
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(
        (rt.state.page_points.notes.get("point-1").map(|p| p.text.as_str()), rt.state.diff_notes.waiting.first().map(|n|n.text.as_str())),
        (Some("Explain this button"), Some("Keep this note")),
        "a definite refusal must return the whole message, including the page point and diff note");
}

/// A button's own message goes beside the box: a Scout card that waits on the box's words is not answered by it, and
/// still waits for them.
#[test]
fn a_buttons_own_message_does_not_take_the_scout_card_that_waits_on_the_box() {
    let mut rt = refusal_fixture();
    rt.state.test_send = Some(Arc::new(|_, _| Err("The fixture starts nothing.".into())));
    rt.update(|s, tx| {
        s.selected_ready = true;
        s.route_can_run = true;
        s.scout.pending_send_card_id = Some("ask-fixture".into());
        s.draft.replace_text(WORDS);
        crate::composer_wiring::send_beside_the_box(s, tx, "Option 1".into());
        assert!(s.flight.is_some(), "the button's message went");
        assert!(s.scout.in_flight_comment_card.is_none(), "not as the card's answer");
        assert_eq!(s.scout.pending_send_card_id.as_deref(), Some("ask-fixture"), "the card still waits on the box");
        assert_eq!(s.draft.text, WORDS);
    });
}

/// The person was elsewhere when the refusal came: beside the box it belongs to it still looks like one.
#[test]
fn a_refusal_that_came_while_the_person_was_elsewhere_still_looks_like_one() {
    let mut rt = refusal_fixture();
    let receipt = schedule_refusal(&mut rt, WORDS, &[]);
    move_box(&mut rt, pages::Page::Home);
    finish_refusal(&mut rt, receipt);
    move_box(&mut rt, pages::Page::Conversation);
    for _ in 0..5 { rt.frame(0.1); }
    assert_eq!(rt.state.draft_return_note.as_deref(), Some(REFUSAL));
    let fill = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("composer-refusal")).unwrap().fill;
    let refused = fill(&rt);
    rt.state.draft_return_note = Some("A plain note.".into());
    rt.invalidate();
    for _ in 0..5 { rt.frame(0.1); }
    assert_ne!(fill(&rt), refused, "a failure, not a note");
}

/// A queued message the queue sent by itself, whose send nobody answered after the person went Home, stays in the
/// queue, held with its note and offered to send again by hand; it is not taken out of the queue.
#[test]
fn an_unanswered_queued_send_while_away_stays_held_in_its_queue() {
    let mut s = State::default();
    ledger_transcript_scene(&mut s);
    seed_picture_agents(&mut s);
    s.demo = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Conversation);
    sync_draft_key(&mut s);
    let (allow, held) = mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    s.test_send = Some(Arc::new(move |_, _| {
        held.lock().unwrap().recv_timeout(HOLD).unwrap();
        Err(LOST.into())
    }));
    let (landed, receipt) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = landed.send(()); }));
    s.draft.replace_text(WORDS);
    let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));
    press(&mut rt, "send");
    // The queue's own send: its row left the queue before it went, not yet held.
    rt.state.queue_in_flight = Some(composer::QueuedRow {
        id: "queued".into(), key: ORIGINAL.into(), wait_for: None, text: WORDS.into(),
        origin: composer::queue::Origin::Person, attachments: Vec::new(), issue: None, restored: false,
        held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
    });
    press(&mut rt, "sidebar-home-button");
    allow.send(()).unwrap();
    receipt.recv_timeout(ARRIVES).expect("the unanswered host job still wakes the window");
    poll(&mut rt.state, 0.0, &mut Tx::default());
    rt.frame(0.05);
    assert!(rt.state.detached_sends.is_empty());
    assert_eq!(rt.state.queue_rows.iter().map(|r| (r.id.as_str(), r.text.as_str(), r.held.as_deref())).collect::<Vec<_>>(),
        [("queued", WORDS, Some("not sent — press Send to try again"))], "the message is still in its queue, held");
    assert!(rt.state.unanswered.is_empty(), "a queued message is kept in its queue, not set aside as the box's own");
}

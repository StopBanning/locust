use super::*;
use rune::{Env, Runtime};
use std::sync::mpsc;
use std::time::Duration;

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
        held.lock().unwrap().recv_timeout(Duration::from_secs(8)).unwrap();
        if started {
            wrote.lock().unwrap().push((target, prompt));
            Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into() })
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
    assert_eq!(seen.recv_timeout(Duration::from_secs(3)).unwrap(), (Some(ORIGINAL.into()), WORDS.into()));
    assert!(rt.state.status.ends_with("Sending…"));
    assert_eq!(rt.state.draft.text, "");
    if queued {
        // State produced by queue_io's already committed removal; the host is still paused.
        let row = |id: &str, text: &str| composer::QueuedRow {
            id: id.into(), key: ORIGINAL.into(), wait_for: None,
            text: text.into(), origin: composer::queue::Origin::Person,
            attachments: Vec::new(), issue: None, restored: false,
            held: Some("not sent — press Send to try again".into()),
            retry_at: None, tries: None,
        };
        rt.state.queue_in_flight = Some(row("merged", WORDS));
        rt.state.queue_originals = vec![row("first", "First held message"), row("second", "Second held message")];
    }
    press(&mut rt, "sidebar-home-button");
    assert!(pages::is(&rt.state, pages::Page::Home));
    rt.state.draft.replace_text("Untouched Home draft");
    let home_status = rt.state.status.clone();

    allow.send(()).unwrap();
    receipt.recv_timeout(Duration::from_secs(3)).expect("the accepted host job still wakes the window");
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
        listing.recv_timeout(Duration::from_secs(4)).expect("late success requests a fresh conversation list");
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
        hold.lock().unwrap().recv_timeout(Duration::from_secs(8)).unwrap();
        Ok(Started { conversation_id: ORIGINAL.into(), mode: "ask".into() })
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
    landed.recv_timeout(Duration::from_secs(3)).expect("the Settings-covered send still wakes the window");
    rt.update_if(|s, tx| poll(s, 0.0, tx));
    rt.frame(0.05);
    listed.recv_timeout(Duration::from_secs(4)).expect("a receipt under Settings refreshes the conversation list");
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
            draft_key: ORIGINAL.into(), queue_key: None, words: WORDS.into(),
        });
        let (land, landed) = mpsc::channel();
        s.sending.set_waker(Arc::new(move || { let _ = land.send(()); }));
        s.sending.request((), |()| Err(REFUSAL.into()));
        assert!(send_away::detach(&mut s), "the old request moved intact");
        let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("composer").is_some());
        landed.recv_timeout(Duration::from_secs(3)).expect("the real send slot delivered a refusal");
        rt.update_if(|s, tx| poll(s, 0.0, tx));
        rt.frame(0.05);
        assert_eq!(rt.state.draft.text, expected, "the returned words precede newer ones without blank joins");
        assert!(rt.state.detached_sends.is_empty());
    }
    // The same merge is used when the dispatch had files but no old text.
    assert_eq!(composer::Drafts::restored_text("", later), later, "a file-only send adds no separator");
}

use super::*;
use rune::{Env, Runtime};
use std::sync::mpsc;
use std::time::Duration;

const ORIGINAL: &str = "synthetic-ledger";
const WORDS: &str = "Send this exactly once";
const REFUSAL: &str = "The host declined before creating a turn.";

fn press(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..6 { rt.frame(0.05); }
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing real control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn switching_away_while_the_host_is_paused(started: bool) {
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
            Err(REFUSAL.into())
        }
    }));
    let (landed, receipt) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = landed.send(()); }));
    s.draft.replace_text(WORDS);
    let mut rt = Runtime::new(s, view, (1215.0, 800.0), Env::new(true, 1.0));

    press(&mut rt, "send");
    assert_eq!(seen.recv_timeout(Duration::from_secs(3)).unwrap(), (Some(ORIGINAL.into()), WORDS.into()));
    assert!(rt.state.status.ends_with("Sending…"));
    assert_eq!(rt.state.draft.text, "");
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
    assert_eq!(rt.state.drafts.get(ORIGINAL), if started { None } else { Some(WORDS) });
    assert!(rt.state.composer_note.as_deref().is_none_or(|n| !n.contains(REFUSAL)));
    assert!(rt.state.detached_sends.is_empty(), "poll consumed the old host receipt exactly once");
    assert!(!rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(REFUSAL)));
    // Back through the actual Recent button. The synthetic record is always listed on this test window.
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
    assert_eq!(rt.state.draft.text, if started { "" } else { WORDS });
    assert_eq!(rt.elements().iter().any(|el| !el.exiting && el.text.as_deref() == Some(REFUSAL)), !started);
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:1312–1333 clears at dispatch and never restores when started.
#[test]
fn a_send_that_started_while_home_is_shown_never_returns_to_either_box() {
    switching_away_while_the_host_is_paused(true);
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:1321–1327 restores only a refused send; Native scopes it to the original draft.
#[test]
fn refusal_after_going_home_keeps_the_words_only_in_the_original_draft() {
    switching_away_while_the_host_is_paused(false);
}

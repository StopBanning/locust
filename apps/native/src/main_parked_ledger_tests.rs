//! Switching back to a conversation draws it at once (Colin, 6 Dec 2026: "with switching conversations, there's like a
//! hitching or loading conversation with the Rust version"). Every switch used to start a new reader with no items,
//! so the thread said "Loading conversation…" while the whole record was read again: about 90 ms for a 165 KB record and
//! 180 ms for a 4.7 MB one on the headless bench (head 31eabd4be).
//!
//! Electron reads a conversation once: `openMission` (App.tsx:7546) shows a run it has already drawn straight from
//! `runs`, and only a conversation it has not read goes through `readTurnsOf`. Here the conversation being left is
//! parked with its items and its reader (`park_ledger`), and opening it again takes it back out (`unpark_ledger`).
use super::*;
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window() -> (Dirs, native::hooks::Guard, State) {
    let root = std::env::temp_dir().join(format!("locust-parked-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.data = Some(store);
    (Dirs(root), hook, s)
}

fn mate(folder: Option<&str>) -> Teammate {
    Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: folder.map(str::to_owned) }
}

fn open(s: &mut State, id: &str, folder: Option<&str>) {
    begin_ledger(s, id.into(), format!("{id}'s question"), mate(folder), None, &mut Tx::default());
}

/// As the reader's first answer leaves the pane: the thread read, nothing loading.
fn read(s: &mut State, words: &str) {
    let pane = s.ledger.as_mut().expect("an open conversation");
    pane.items = vec![ledger::Item::User(words.into())];
    pane.loading = false;
}

fn shown(s: &State) -> (Option<&str>, bool, Vec<ledger::Item>) {
    let pane = s.ledger.as_ref().expect("an open conversation");
    (pane.conversation.conversation_id.as_deref(), pane.loading, pane.items.clone())
}

#[test]
fn a_conversation_switched_away_from_and_back_to_is_drawn_at_once_not_loaded_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    assert!(shown(&s).1, "a conversation never read is loading");
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.status, "Loading conversation\u{2026}", "the other one was never read");
    open(&mut s, "m_a", None);
    let (id, loading, items) = shown(&s);
    assert_eq!(id, Some("m_a"));
    assert!(!loading, "opened again, it is not loading");
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())], "its thread is on screen at once");
    assert_eq!(s.status, "Ready", "a finished conversation says Ready, not Working…");
    assert!(s.parked_ledgers.is_empty(), "the one shown is taken out; the unread one is not kept: {}", s.parked_ledgers.len());
}

#[test]
fn leaving_for_home_keeps_the_conversation_and_its_reader_for_the_way_back() {
    let (dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    leave_ledger(&mut s);
    assert!(s.ledger.is_none());
    assert_eq!(s.parked_ledgers.len(), 1);
    assert!(s.parked_ledgers[0].worker.is_some(), "its reader is kept, so the way back reads only what is new");
    open(&mut s, "m_a", None);
    assert_eq!(shown(&s).2, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some());
}

#[test]
fn at_most_eight_conversations_are_kept_and_the_oldest_goes_first() {
    let (_dirs, _hook, mut s) = window();
    for n in 0..10 {
        open(&mut s, &format!("m_{n}"), None);
        read(&mut s, &format!("question {n}"));
    }
    open(&mut s, "m_last", None);
    let kept: Vec<_> = s.parked_ledgers.iter().filter_map(|p| p.conversation.conversation_id.clone()).collect();
    assert_eq!(kept, (2..10).map(|n| format!("m_{n}")).collect::<Vec<_>>());
    open(&mut s, "m_0", None);
    assert!(shown(&s).1, "a conversation no longer kept is read again");
}

#[test]
fn a_conversation_kept_for_another_folder_is_read_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", Some("/projects/shop"));
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    open(&mut s, "m_a", Some("/projects/blog"));
    let (_, loading, items) = shown(&s);
    assert!(loading && items.is_empty(), "its reader was set up for the other folder");
}

#[test]
fn a_deleted_conversation_is_not_kept() {
    let (_dirs, _hook, mut s) = window();
    let store = s.data.clone().unwrap();
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m_a.jsonl"), "{}\n").unwrap();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.parked_ledgers.len(), 1);
    sidebar::delete_conversation(&mut s, &store, &["m_a".into()]).expect("moved to the Trash");
    assert!(s.parked_ledgers.is_empty(), "a deleted conversation never comes back from memory");
}

fn listed(s: &mut State, id: &str) -> ConversationRow {
    let at = "2026-12-06T12:00:00Z";
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(), created_at: at.into(),
        updated: at.into(), started_by_kind: Some("native".into()), ..Default::default()
    });
    ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Codex".into(),
        started_by: "native".into(), state: "completed".into(), updated: at.into() }
}

#[test]
fn a_sidebar_click_back_to_a_conversation_draws_it_at_once_with_its_reader() {
    // The sidebar's own path (`open_recent`), as Colin switches: A, then B, then A again.
    let (dirs, _hook, mut s) = window();
    let (a, b) = (listed(&mut s, "m_a"), listed(&mut s, "m_b"));
    open_recent(&mut s, a.clone(), &mut Tx::default());
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    open_recent(&mut s, b, &mut Tx::default());
    assert!(shown(&s).1, "B was never read");
    open_recent(&mut s, a, &mut Tx::default());
    let (id, loading, items) = shown(&s);
    assert_eq!((id, loading), (Some("m_a"), false));
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some(), "the reader it had is the one it reads with now");
}

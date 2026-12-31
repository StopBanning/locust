use super::*;
use crate::{ConversationRow, Palette, sidebar};
use locust_core::ledger::Summary;
use rune::{Env, Runtime};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, mpsc::Sender};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(5);
const AT: &str = "2026-11-20T00:00:00Z";

struct Fixture {
    state: State,
    root: PathBuf,
    _temp: crate::org::tests::Temp,
}

impl Fixture {
    fn new() -> Self {
        let (temp, store) = crate::org::tests::temp_store();
        let root = store.ledger_dir().unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(store.electron().join("mission-ledger")).unwrap();
        let mut state = State::default();
        state.demo = true;
        state.data = Some(store);
        Self { state, root, _temp: temp }
    }

    fn row(&mut self, id: &str, title: &str, words: &str, sec: u8) {
        let time = format!("2026-11-20T00:00:{sec:02}Z");
        self.state.recent.push(ConversationRow {
            id: id.into(),
            title: title.into(),
            teammate: String::new(),
            started_by: "native".into(),
            state: "completed".into(),
            updated: time.clone(),
        });
        self.state.ledger_summaries.insert(id.into(), Summary {
            mission_id: id.into(),
            title: title.into(),
            words: words.into(),
            created_at: time.clone(),
            updated: time,
            ..Default::default()
        });
    }

    fn window(&mut self) -> (Runtime<State>, Receiver<()>) {
        let (send, wake) = mpsc::channel();
        self.state.sidebar_search.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        let mut rt = Runtime::new(
            std::mem::take(&mut self.state),
            |s, _| sidebar::sidebar(s, &Palette::new(true)),
            (300.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        (rt, wake)
    }
}

fn ledger(dir: &Path, id: &str, prompt: &str) -> File {
    let mut file = File::create(dir.join(format!("{id}.jsonl"))).unwrap();
    writeln!(file, "{}", json!({
        "schemaVersion": 27, "recordType": "mission.created", "occurredAt": AT,
        "metadata": {"missionId": id, "createdAt": AT, "prompt": prompt, "runtime": "codex"},
    })).unwrap();
    file
}

fn event(file: &mut File, seq: u64, kind: &str, payload: Value) {
    writeln!(file, "{}", json!({
        "schemaVersion": 27, "recordType": "mission.event", "occurredAt": AT,
        "event": {"sequence": seq, "occurredAt": AT, "type": kind, "payload": payload},
    })).unwrap();
}

fn fragment(file: &mut File, seq: u64, item: &str, text: &str, op: &str, finished: bool) {
    event(file, seq, "message.delta", json!({"itemId": item, "text": text, "operation": op, "final": finished}));
}

fn answer(dir: &Path, id: &str, body: &str) {
    fragment(&mut ledger(dir, id, "Check this"), 1, "answer", body, "replace", true);
}

fn ask(rt: &mut Runtime<State>, query: &str) {
    rt.update(|s, _| s.sidebar_query.replace_text(query));
    rt.update_if(|s, _| poll(s, true));
    rt.frame(0.016);
}

fn wait_for(rt: &mut Runtime<State>, wake: &Receiver<()>, ready: impl Fn(&State) -> bool) {
    let end = Instant::now() + WAIT;
    while !ready(&rt.state) {
        wake.recv_timeout(end.saturating_duration_since(Instant::now())).expect("sidebar search waker");
        rt.update_if(|s, _| poll(s, true));
        rt.frame(0.016);
    }
}

fn finish(rt: &mut Runtime<State>, wake: &Receiver<()>) {
    wait_for(rt, wake, |s| s.sidebar_search.scan.is_none());
}

fn rows(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| {
        if e.exiting { return None; }
        Some(e.key?.strip_prefix("conversation-open-")?.to_owned())
    }).collect()
}

fn hold_file(s: &mut State, id: &'static str) -> (Receiver<(String, ThreadId)>, Sender<()>) {
    let (arrived, files) = mpsc::channel();
    let (release, ready) = mpsc::channel();
    let ready = Mutex::new(ready);
    s.sidebar_search.before_file = Some(Arc::new(move |file| {
        arrived.send((file.to_owned(), thread::current().id())).unwrap();
        if file == id {
            ready.lock().unwrap().recv_timeout(WAIT).unwrap();
        }
    }));
    (files, release)
}

#[test]
fn immediate_hits_stay_above_reply_hits_as_older_turns_land() {
    let mut f = Fixture::new();
    f.row("m_title", "Kestrel plans", "", 10);
    f.row("m_prompt", "Planning", "Check the kestrel", 20);
    f.row("m_new", "Options", "", 50);
    f.row("m_first", "Earlier work", "", 5);
    f.row("m_tip", "Follow-up", "", 40);
    f.state.ledger_summaries.get_mut("m_tip").unwrap().parent = Some("m_first".into());
    answer(&f.root, "m_new", "Pick the kestrel.");
    answer(&f.root, "m_first", "Earlier kestrel observations.");
    let (_files, release) = hold_file(&mut f.state, "m_tip");
    let (mut rt, wake) = f.window();

    let (x, y) = rt.find("sidebar-search").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.key(rune::Key::Text("kestrel".into()).into());
    rt.frame(0.016);
    assert_eq!(rows(&rt), ["m_prompt", "m_title"]);
    rt.update_if(|s, _| poll(s, true));
    wait_for(&mut rt, &wake, |s| s.sidebar_search.hits.contains_key("m_new"));
    assert!(rt.state.sidebar_search.scan.is_some());
    assert_eq!(rows(&rt), ["m_prompt", "m_title", "m_new"]);
    release.send(()).unwrap();
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_prompt", "m_title", "m_new", "m_tip"]);
}

#[test]
fn the_reply_excerpt_is_a_short_muted_second_line_on_the_row() {
    let mut f = Fixture::new();
    f.row("m_excerpt", "A quieter title", "", 20);
    answer(&f.root, "m_excerpt", &format!(
        "{}\nThen a pelican arrived. {}",
        "Earlier words. ".repeat(15),
        "Later words. ".repeat(20),
    ));
    let (mut rt, wake) = f.window();
    ask(&mut rt, "pelican");
    finish(&mut rt, &wake);
    let elements = rt.elements();
    let element = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    let name = element("conversation-title-m_excerpt");
    let snippet = element("conversation-match-m_excerpt");
    let button = element("conversation-open-m_excerpt");
    let words = snippet.text.as_deref().unwrap();
    assert!(words.contains("Then a pelican arrived."));
    assert!(words.starts_with('…') && words.ends_with('…'));
    assert!(words.chars().count() <= 120 && !words.contains('\n'));
    assert!(name.rect[1] < snippet.rect[1]);
    assert!(snippet.rect[1] + snippet.rect[3] <= button.rect[1] + button.rect[3] + 0.25);
    assert_eq!(snippet.text_style.unwrap().size, crate::look::type_::SIDEBAR_CAPTION.size);
    assert_eq!(snippet.text_color, Some(crate::look::tokens(true).color("text-muted")));
}

#[test]
fn only_person_messages_and_finished_answers_are_searched() {
    let mut f = Fixture::new();
    f.row("m_words", "A turn", "", 20);
    let mut file = ledger(&f.root, "m_words", "Check this");
    event(&mut file, 1, "adapter.diagnostic", json!({"code":"host.steered","from":"person","said":"kingfisher"}));
    event(&mut file, 2, "step.completed", json!({"stepKind":"reasoning","message":"private-thought"}));
    event(&mut file, 3, "tool.completed", json!({"command":"shell-command","output":"shell-output","patch":{"text":"file-patch"}}));
    fragment(&mut file, 4, "answer", "replaced-draft", "append", false);
    fragment(&mut file, 5, "answer", "A red ", "replace", false);
    fragment(&mut file, 6, "answer", "kite.\n\n<locust-file>\nreport.md :: file-card\n</locust-file>", "append", true);
    fragment(&mut file, 7, "unfinished", "live-draft", "append", false);
    event(&mut file, 8, "run.cancelled", json!({}));
    drop(file);
    let (mut rt, wake) = f.window();
    for query in ["private-thought", "shell-command", "shell-output", "file-patch", "file-card", "replaced-draft", "live-draft"] {
        ask(&mut rt, query);
        finish(&mut rt, &wake);
        assert!(rows(&rt).is_empty(), "{query}");
    }
    ask(&mut rt, "kingfisher");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_words"]);
    assert!(rt.find("conversation-match-m_words").is_none());
    ask(&mut rt, "red kite");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_words"]);
    assert!(rt.find("conversation-match-m_words").is_some());
}

#[test]
fn the_worker_skips_unreadable_files_streams_the_middle_and_cancels_on_edit_or_close() {
    let mut f = Fixture::new();
    f.row("m_unreadable", "Unreadable", "", 50);
    fs::create_dir(f.root.join("m_unreadable.jsonl")).unwrap();
    f.row("m_hold", "Fresh one", "", 40);
    answer(&f.root, "m_hold", "stale");
    f.row("m_unvisited", "Fresh two", "", 30);
    answer(&f.root, "m_unvisited", "stale");
    f.row("m_large", "Long answer", "", 20);
    let electron = f.state.data.as_ref().unwrap().electron().join("mission-ledger");
    f.state.recent.last_mut().unwrap().started_by = "ledger".into();
    let mut large = ledger(&electron, "m_large", "Look");
    let padding = "x".repeat(40 * 1024);
    for seq in 1..=141 {
        if seq == 71 {
            fragment(&mut large, seq, "answer", "A fresh result in the middle.", "append", false);
            event(&mut large, seq + 1, "run.completed", json!({}));
        } else {
            event(&mut large, if seq > 71 { seq + 1 } else { seq }, "tool.completed", json!({"output":padding}));
        }
    }
    drop(large);
    let (files, release) = hold_file(&mut f.state, "m_hold");
    let (mut rt, wake) = f.window();
    ask(&mut rt, "stale");
    assert_eq!(files.recv_timeout(WAIT).unwrap().0, "m_unreadable");
    let (first, worker) = files.recv_timeout(WAIT).unwrap();
    assert_eq!(first, "m_hold");
    assert_ne!(worker, thread::current().id());
    let old_stop = rt.state.sidebar_search.scan.as_ref().unwrap().stop.clone();
    ask(&mut rt, "fresh");
    assert!(old_stop.load(Ordering::Relaxed));
    assert_eq!(rows(&rt), ["m_hold", "m_unvisited"]);
    release.send(()).unwrap();
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_hold", "m_unvisited", "m_large"]);
    assert_eq!(files.try_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["m_unreadable", "m_large"]);

    let (files, release) = hold_file(&mut rt.state, "m_hold");
    ask(&mut rt, "stale");
    assert_eq!(files.recv_timeout(WAIT).unwrap().0, "m_unreadable");
    assert_eq!(files.recv_timeout(WAIT).unwrap().0, "m_hold");
    let stop = rt.state.sidebar_search.scan.as_ref().unwrap().stop.clone();
    rt.update(|s, _| sidebar::clear_search(s));
    assert!(stop.load(Ordering::Relaxed) && rt.state.sidebar_search.scan.is_none());
    release.send(()).unwrap();
}

#[test]
fn reply_matching_uses_unicode_lowercase_and_keeps_snippet_offsets() {
    let mut f = Fixture::new();
    f.row("m_unicode", "Words", "", 20);
    answer(&f.root, "m_unicode", "İİİİ, CAFÉ ΟΣ is here.");
    let (mut rt, wake) = f.window();
    ask(&mut rt, "  café ος  ");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_unicode"]);
    let match_text = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conversation-match-m_unicode")).unwrap();
    assert_eq!(match_text.text.as_deref(), Some("İİİİ, CAFÉ ΟΣ is here."));
}

#[test]
fn reply_search_finds_folded_chats_and_never_trashed_unlisted_or_filtered_ones() {
    let mut f = Fixture::new();
    for (id, when) in [("m_visible", 10), ("m_trashed", 20), ("m_scout", 30), ("m_via_app", 40), ("m_folded", 50)] {
        f.row(id, "Check", "", when);
        answer(&f.root, id, "More spoonbill details.");
    }
    f.state.ledger_summaries.get_mut("m_scout").unwrap().started_by_kind = Some("scout".into());
    f.state.ledger_summaries.get_mut("m_via_app").unwrap().started_by_kind = Some("mcp".into());
    f.state.sidebar_source = ConversationSource::Person;
    f.state.org.groups.push(locust_core::groups::Group::new("g_folded".into(), "Folded".into(),
        AT.into(), String::new(), None));
    f.state.org.members.insert("m_folded".into(), locust_core::groups::GroupMembership {
        group_id: "g_folded".into(), at: None,
    });
    f.state.folded_groups.insert("g_folded".into());
    assert!(locust_core::trash::delete_mission(&f.root, "m_trashed", &[]).unwrap());
    answer(&f.root, "m_unlisted", "More spoonbill details.");
    let (files, _release) = hold_file(&mut f.state, "no_such_row");
    let (mut rt, wake) = f.window();
    ask(&mut rt, "spoonbill");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_folded", "m_visible"], "a folded group is no reason to be lost");
    assert_eq!(files.try_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["m_folded", "m_trashed", "m_visible"]);
}

#[test]
fn words_said_in_a_room_bring_up_the_room_and_no_other_room() {
    use locust_core::room_store::{PublicRoom, RoomPost};
    let mut f = Fixture::new();
    f.row("m_in_room", "Look at the marsh", "", 30);
    f.row("m_alone", "Look at the lake", "", 20);
    for id in ["m_in_room", "m_alone"] {
        answer(&f.root, id, "One avocet.");
    }
    let room = |id: &str, posts| PublicRoom { room_id: id.into(), name: id.into(), teammate_ids: vec![], created_at: AT.into(), posts, tasks: vec![] };
    f.state.rooms.rooms = vec![room("r_empty", vec![]), room("r_marsh", vec![RoomPost {
        post_id: "p".into(), text: "Look at the marsh".into(), at: AT.into(), missions: [("t".to_owned(), "m_in_room".to_owned())].into(),
        queued: vec![], starting: vec![], refused: Default::default(), to: vec![],
    }])];
    let (mut rt, wake) = f.window();
    ask(&mut rt, "avocet");
    finish(&mut rt, &wake);
    let texts: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "r_marsh") && !texts.iter().any(|t| t == "r_empty"), "{texts:?}");
    assert_eq!(rows(&rt), ["m_alone"], "its answers are in the room's own row");
}

/// While a teammate works the list changes again and again: what was found must not blink.
#[test]
fn what_was_found_stays_while_the_list_changes_and_only_changed_chats_are_read_again() {
    let mut f = Fixture::new();
    for (id, at) in [("m_new", 50), ("m_busy", 40), ("m_old", 10)] {
        f.row(id, "Work", "", at);
    }
    answer(&f.root, "m_new", "Two ospreys.");
    answer(&f.root, "m_busy", "Nothing yet.");
    answer(&f.root, "m_old", "An osprey.");
    let (files, _release) = hold_file(&mut f.state, "no_such_row");
    let (mut rt, wake) = f.window();
    ask(&mut rt, "osprey");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_new", "m_old"]);
    assert_eq!(files.try_iter().count(), 3);

    let root = rt.state.data.as_ref().unwrap().ledger_dir().unwrap();
    answer(&root, "m_busy", "Now an osprey too.");
    rt.update(|s, _| {
        let now = "2026-11-20T00:00:45Z".to_owned();
        s.recent[1].updated = now.clone();
        s.ledger_summaries.get_mut("m_busy").unwrap().updated = now;
        s.sidebar_search.look_again();
    });
    rt.frame(0.016);
    assert_eq!(rows(&rt), ["m_new", "m_old"], "before it is looked at");
    rt.update_if(|s, _| poll(s, true));
    rt.frame(0.016);
    assert!(rows(&rt).contains(&"m_new".to_owned()) && rows(&rt).contains(&"m_old".to_owned()), "while it is looked at");
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_new", "m_busy", "m_old"]);
    assert_eq!(files.try_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["m_busy"]);
}

#[test]
fn the_worker_redacts_a_secret_split_over_reply_fragments_before_cropping() {
    let mut f = Fixture::new();
    f.row("m_safe", "Check", "", 20);
    let mut file = ledger(&f.root, "m_safe", "Look");
    fragment(&mut file, 1, "answer", "Context credential=synthetic-", "append", false);
    fragment(&mut file, 2, "answer", "secret-value near the curlew.", "append", true);
    drop(file);
    let (mut rt, wake) = f.window();
    ask(&mut rt, "curlew");
    finish(&mut rt, &wake);
    let match_text = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conversation-match-m_safe")).unwrap();
    let words = match_text.text.as_deref().unwrap();
    assert!(words.contains("[redacted] near the curlew"), "{words}");
    assert!(!words.contains("synthetic-") && !words.contains("secret-value"), "{words}");
    ask(&mut rt, "secret-value");
    finish(&mut rt, &wake);
    assert!(rows(&rt).is_empty());
}

/// "No conversations match that." waits until every answer has been read, and no project heading stands beside it.
#[test]
fn nothing_is_said_to_match_nothing_before_the_answers_are_read() {
    let said = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-empty-list")).and_then(|e| e.text);
    for found in [false, true] {
        let mut f = Fixture::new();
        f.row("m_one", "Kestrel plans", "", 10);
        answer(&f.root, "m_one", if found { "The heron nests here." } else { "Nothing of it." });
        f.state.org.groups.push(locust_core::groups::Group::new("g_birds".into(), "Birds".into(), AT.into(), String::new(), None));
        let (files, release) = hold_file(&mut f.state, "m_one");
        let (mut rt, wake) = f.window();
        assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|key| key.contains("g_birds"))), "the project is in the list");
        rt.update(|s, _| s.sidebar_query.replace_text("heron"));
        rt.frame(0.016);
        assert_eq!(said(&rt).as_deref(), Some("Looking through answers\u{2026}"), "also before the reading has begun");
        rt.update_if(|s, _| poll(s, true));
        files.recv_timeout(WAIT).unwrap();
        rt.frame(0.016);
        assert_eq!(said(&rt).as_deref(), Some("Looking through answers\u{2026}"));
        release.send(()).unwrap();
        finish(&mut rt, &wake);
        assert_eq!(said(&rt).as_deref(), (!found).then_some("No conversations match that."));
        assert_eq!(rows(&rt).len(), found as usize);
        for _ in 0..30 { rt.frame(0.05); }
        assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.contains("g_birds"))), "no headings while there are words in the box");
        // A chat that changes is read again; until then what was said stands.
        if !found {
            rt.update(|s, _| s.sidebar_search.look_again());
            rt.frame(0.016);
            assert_eq!(said(&rt).as_deref(), Some("No conversations match that."));
        }
    }
}

/// Another filter lists chats nobody read yet: it is not known that nothing matches there.
#[test]
fn another_filter_is_looked_through_before_it_says_nothing_matches() {
    let said = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-empty-list")).and_then(|e| e.text);
    let mut f = Fixture::new();
    f.row("m_one", "Kestrel plans", "", 10);
    answer(&f.root, "m_one", "Nothing of it.");
    f.row("m_two", "Wren plans", "", 11);
    answer(&f.root, "m_two", "The heron nests here.");
    // The window opens on the chats an app started, and these two are the person's own.
    f.state.sidebar_source = ConversationSource::App;
    let (mut rt, wake) = f.window();
    ask(&mut rt, "heron");
    finish(&mut rt, &wake);
    assert_eq!(said(&rt).as_deref(), Some("No conversations match that."));
    let (files, release) = hold_file(&mut rt.state, "m_two");
    rt.update(|s, _| s.sidebar_source = ConversationSource::All);
    rt.update_if(|s, _| poll(s, true));
    files.recv_timeout(WAIT).unwrap();
    rt.frame(0.016);
    assert_eq!(said(&rt).as_deref(), Some("Looking through answers\u{2026}"));
    release.send(()).unwrap();
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_two"]);
}

/// A message the agent replaced after calling it finished is found by what the chat shows, not by what it said before.
#[test]
fn a_finished_answer_that_was_replaced_is_searched_as_it_reads_now() {
    let dir = std::env::temp_dir().join(format!("locust-search-replaced-{}", locust_core::invariants::unique_nanos()));
    fs::create_dir_all(&dir).unwrap();
    let mut file = ledger(&dir, "m_one", "Check this");
    fragment(&mut file, 1, "answer", "The heron nests here.", "replace", true);
    fragment(&mut file, 2, "answer", "The wren nests here.", "replace", true);
    let found = |needle: &str| search_file(&dir.join("m_one.jsonl"), "m_one", needle, || false).is_some();
    assert!(!found("heron"));
    assert!(found("wren"));
    // Words a turn was cut off in are no answer, even when the chat goes on.
    fragment(&mut file, 3, "cut", "A swift, perhaps", "append", false);
    event(&mut file, 4, "run.cancelled", json!({}));
    assert!(!found("swift"));
    // The next try names its messages from the start again: this is another one, not the one above.
    event(&mut file, 5, "run.started", json!({}));
    fragment(&mut file, 6, "answer", "A plover, too.", "append", true);
    assert!(found("plover") && found("wren"));
    let _ = fs::remove_dir_all(dir);
}

/// A chat is read again when any of its turns was written, not only its newest.
#[test]
fn a_change_in_an_earlier_turn_is_found_too() {
    let mut f = Fixture::new();
    f.row("m_first", "Earlier work", "", 5);
    f.row("m_tip", "Follow-up", "", 40);
    f.state.ledger_summaries.get_mut("m_tip").unwrap().parent = Some("m_first".into());
    answer(&f.root, "m_first", "Nothing yet.");
    answer(&f.root, "m_tip", "Nothing here either.");
    let (mut rt, wake) = f.window();
    ask(&mut rt, "osprey");
    finish(&mut rt, &wake);
    assert!(rows(&rt).is_empty());
    let root = rt.state.data.as_ref().unwrap().ledger_dir().unwrap();
    answer(&root, "m_first", "Now an osprey.");
    rt.update(|s, _| {
        s.recent.iter_mut().find(|row| row.id == "m_first").unwrap().updated = "2026-11-20T00:00:06Z".into();
        s.sidebar_search.look_again();
    });
    rt.update_if(|s, _| poll(s, true));
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_tip"]);
}

/// An old Cursor ended each reply by saying all of it again, under the id the next reply then used too. Read as one, the
/// finished reply was never searched once the turn failed.
#[test]
fn a_reply_that_ended_by_saying_itself_again_is_searched_as_finished() {
    let mut f = Fixture::new();
    f.row("m_restated", "Old one", "Question", 1);
    let mut file = ledger(&f.root, "m_restated", "Question");
    event(&mut file, 1, "run.started", json!({}));
    for (seq, text) in [(2, "The heron "), (3, "is home."), (4, "The heron is home."), (5, "Half a tho")] {
        fragment(&mut file, seq, "answer", text, "append", false);
    }
    event(&mut file, 6, "run.failed", json!({}));
    drop(file);
    let look = |needle: &str| locust_core::ledger::search_file(&f.root.join("m_restated.jsonl"), "m_restated", needle, || false);
    let Some(locust_core::ledger::SearchHit::Reply(said)) = look("heron") else { panic!("the finished reply was not found") };
    assert_eq!(said, "The heron is home.");
    assert!(look("half a tho").is_none(), "what never finished is still left out");
}

#[test]
fn only_the_persons_steering_is_a_person_message_search_hit() {
    let mut f = Fixture::new();
    f.row("m_app_words", "First turn", "", 20);
    f.row("m_person_words", "Second turn", "", 10);
    event(&mut ledger(&f.root, "m_app_words", "Check this"), 1, "adapter.diagnostic",
        json!({"code":"host.steered","from":"app","said":"Look for the kestrel"}));
    event(&mut ledger(&f.root, "m_person_words", "Check this"), 1, "adapter.diagnostic",
        json!({"code":"host.steered","from":"person","said":"Look for the kestrel"}));
    let (mut rt, wake) = f.window();
    let (x, y) = rt.find("sidebar-search").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.key(rune::Key::Text("kestrel".into()).into());
    rt.frame(0.016);
    rt.update_if(|s, _| poll(s, true));
    finish(&mut rt, &wake);
    assert_eq!(rows(&rt), ["m_person_words"], "an app's steering is not the person's own message");
}

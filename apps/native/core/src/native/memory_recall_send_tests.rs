//! Memory recall by meaning, through the real send (Electron index.ts:2292 `memoryPart`): a run's brief holds the notes
//! recall found, recall is asked once for it, and the notes written down as given are the ones it was sent.
use super::*;
use crate::memory_recall::{Embedder, Recall, VOCAB, WordPieces};

const DEPLOYS: &str = "The site deploys from the gh-pages branch.";
const ROLLBACK: &str = "A rollback is one tag push.";
/// A piece's id is its place: `publish` and `deploys` mean one thing here, `broke` and `rollback` another.
const VOCABULARY: &str = "[PAD]\n[UNK]\n[CLS]\n[SEP]\npublish\ndeploys\nbroke\nrollback";

/// Stands in for the model, and keeps every text it was given, as tokens.
#[derive(Clone, Default)]
struct Meanings(Arc<Mutex<Vec<Vec<u32>>>>);
impl Embedder for Meanings {
    fn embed(&self, ids: &[u32]) -> Result<Vec<f32>, String> {
        self.0.lock().unwrap().push(ids.to_vec());
        let any = |wanted: [u32; 2]| ids.iter().any(|id| wanted.contains(id));
        Ok(if any([4, 5]) { vec![1.0, 0.0, 0.0] } else if any([6, 7]) { vec![0.0, 1.0, 0.0] } else { vec![0.0, 0.0, 1.0] })
    }
}
impl Meanings {
    /// How many times a run asked by these words: a question is embedded each time it is asked and never kept.
    fn asked(&self, words: &str) -> usize {
        let ids = WordPieces::new(VOCABULARY).unwrap().encode(words);
        self.0.lock().unwrap().iter().filter(|given| **given == ids).count()
    }
}

/// Two notes, then more newer ones than any brief pastes: by keyword and date a run is given neither of the two.
fn remember(t: &Temp, store: &Store) -> Meanings {
    let build = (1..=26).map(|n| format!("Note number {n} about the build."));
    for text in [DEPLOYS.to_owned(), ROLLBACK.to_owned()].into_iter().chain(build) {
        crate::people::add_memory(store, &text, None, "global", "ws_any", json!({"name": "you"}), "kept").unwrap();
    }
    let place = t.0.join("recall");
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join(VOCAB), VOCABULARY).unwrap();
    let meanings = Meanings::default();
    let stand_in = meanings.clone();
    let cache = place.join("cache.json");
    crate::people::use_recall(store, Recall::with_embedder(place, cache, |said| panic!("{said}"), move || Ok(Box::new(stand_in.clone()))));
    meanings
}

/// What the runtime was sent for its one turn, once the notes it was given are checked against the record of them.
fn sent_and_noted(t: &Temp, store: &Store) -> String {
    let sent = sent_log(t, "claude-sent.jsonl");
    assert_eq!(sent.len(), 1, "one turn, one message: {sent:?}");
    let sent = sent[0].to_string();
    let kept = crate::people::memories(store).unwrap();
    for memory in kept["memories"].as_array().unwrap() {
        let text = memory["text"].as_str().unwrap();
        assert_eq!(memory["lastBriefedAt"].is_string(), sent.contains(text), "{text} -- noted as given, and sent, together: {sent}");
    }
    // Recall writes its cache behind the run; the test's folder goes once it has.
    wait("recall's cache", || t.0.join("recall/cache.json").is_file());
    sent
}

#[test]
fn a_run_is_sent_the_notes_recall_found_asked_once_and_they_are_the_ones_noted() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let meanings = remember(&t, &store);
    let run = send_from(claude_job(&t, None, "How do I publish it?"), Origin::default()).unwrap();
    finished(&run.conversation_id);
    assert_eq!(meanings.asked("How do I publish it?"), 1, "recall is asked once for the run");
    let sent = sent_and_noted(&t, &store);
    assert!(sent.contains(DEPLOYS), "{sent}");
    assert!(!sent.contains(ROLLBACK), "{sent}");
}

/// peer-exchange.ts `askedIn`: a relayed run's prompt is the relay's words, so its notes are looked for by the message
/// it was started to answer. The prompt here is about publishing and the message is about something broken.
#[test]
fn a_run_started_for_a_message_is_sent_the_notes_that_bear_on_the_message() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let meanings = remember(&t, &store);
    let room = crate::workroom::Workroom::for_store(&store);
    let wren = crate::workroom::Party { teammate_id: "tm_wren".into(), name: "Wren".into() };
    let me = crate::workroom::Party { teammate_id: "tm_claude".into(), name: "Claude".into() };
    // Waiting too, and quoted in the brief, but not what the run was started for.
    room.post(&wren, "mission_wren", &me, "I will publish the notes later.", None).unwrap();
    let question = room.post(&wren, "mission_wren", &me, "Claude, the page broke.", None).unwrap().message_id;
    let prompt = "Answer Wren and publish the reply.";
    let run = send_from(claude_job(&t, None, prompt), Origin { include_messages: vec![question], ..Default::default() }).unwrap();
    finished(&run.conversation_id);
    assert_eq!(meanings.asked("Claude, the page broke."), 1, "asked once, by the message and nothing else");
    assert_eq!(meanings.asked(prompt), 0, "never by the relay's words");
    let sent = sent_and_noted(&t, &store);
    assert!(sent.contains(ROLLBACK), "{sent}");
    assert!(!sent.contains(DEPLOYS), "{sent}");
}

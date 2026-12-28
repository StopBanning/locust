//! Electron's `main/memory-recall.test.ts`, case for case, and what the Rust side adds. A stand-in counts words, so no
//! case but the two marked needs the model. Those two run where `_tools/vendor-recall.mjs` has staged it (or where
//! `LOCUST_RECALL_DIR` says it is) and say they were skipped elsewhere, as Electron's do. The two cases that rank a
//! brief by scores already in hand are in `memory_round_tests.rs`.

use super::*;
use crate::people::{briefed_memories, briefed_memories_by};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const VOCABULARY: [&str; 12] = ["[PAD]", "[UNK]", "[CLS]", "[SEP]", "deploy", "site", "publish", "reply", "short", "##s", ",", "."];
/// A hang guard, not a budget: nothing here is about speed, so nothing may fail for it.
const PATIENT: Duration = Duration::from_secs(60);

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Temp {
    fn cache(&self) -> PathBuf {
        self.0.join("cache.json")
    }
}

/// A folder holding the small vocabulary, with room for a cache file beside it.
fn folder() -> Temp {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-recall-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(VOCAB), VOCABULARY.join("\n")).unwrap();
    Temp(root)
}

fn staged() -> Option<PathBuf> {
    let folder = std::env::var_os("LOCUST_RECALL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/resources/recall"));
    let there = [MODEL, VOCAB].iter().all(|name| folder.join(name).is_file());
    if !there {
        println!("skipped: the recall model is not staged in {}", folder.display());
    }
    there.then_some(folder)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < PATIENT, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The cache is written in the background; a test waits for it before its folder goes.
fn saved(place: &Temp) -> Value {
    until("the cache", || place.cache().is_file());
    serde_json::from_slice(&std::fs::read(place.cache()).unwrap()).unwrap()
}

/// Stands in for the model: a word's id is its direction, so shared words mean closeness.
#[derive(Clone, Default)]
struct Counting(Arc<AtomicUsize>);
impl Counting {
    fn calls(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
    fn recall(&self, place: &Temp) -> Recall {
        let stand_in = self.clone();
        Recall::with_embedder(place.0.clone(), place.cache(), |said| panic!("{said}"), move || Ok(Box::new(stand_in.clone())))
    }
}
impl Embedder for Counting {
    fn embed(&self, ids: &[u32]) -> Result<Vector, String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let mut hidden = vec![0f32; VOCABULARY.len()];
        for id in ids.iter().filter(|id| **id > 3) {
            hidden[*id as usize] += 1.0;
        }
        Ok(sentence(&hidden, 1))
    }
}

fn texts<const N: usize>(all: [&str; N]) -> Vec<String> {
    all.map(str::to_owned).to_vec()
}

// case: lower-cases, strips accents, splits punctuation and spells a word in the longest pieces it has
#[test]
fn lower_cases_strips_accents_splits_punctuation_and_spells_a_word_in_the_longest_pieces_it_has() {
    let pieces = WordPieces::new(&VOCABULARY.join("\n")).unwrap();
    // [CLS] deploy ##s , site . [SEP]
    assert_eq!(pieces.encode("Deploys, SÍTE."), [2, 4, 9, 10, 5, 11, 3]);
    // A word with a part the vocabulary cannot spell is one unknown word.
    assert_eq!(pieces.encode("deployz"), [2, 1, 3]);
}

// case: stops at the model's 256 tokens, and still ends the sentence
#[test]
fn stops_at_the_models_256_tokens_and_still_ends_the_sentence() {
    let ids = WordPieces::new(&VOCABULARY.join("\n")).unwrap().encode(&"site ".repeat(400));
    assert_eq!(ids.len(), 256);
    assert_eq!(ids[255], 3);
}

// case: gives the ids the model was trained with
#[test]
fn gives_the_ids_the_model_was_trained_with() {
    let Some(folder) = staged() else { return };
    let pieces = WordPieces::new(&std::fs::read_to_string(folder.join(VOCAB)).unwrap()).unwrap();
    // BERT's own: [CLS] hello , world ! [SEP]
    assert_eq!(pieces.encode("Hello, world!"), [101, 7592, 1010, 2088, 999, 102]);
}

// case: scores each note by how close it is to what was asked, in the notes' order
#[test]
fn scores_each_note_by_how_close_it_is_to_what_was_asked_in_the_notes_order() {
    let place = folder();
    let recall = Counting::default().recall(&place);
    let scores = recall.similarity("publish the site", &texts(["short replies", "deploys the site", "publish"]), PATIENT).unwrap();
    saved(&place);
    assert_eq!(scores.len(), 3);
    assert_eq!(scores[0], 0.0);
    assert!(scores[1] > 0.0);
    assert!(scores[2] > 0.0);
}

// case: embeds a note once, and keeps it for the next launch
#[test]
fn embeds_a_note_once_and_keeps_it_for_the_next_launch() {
    let place = folder();
    let notes = texts(["deploys the site", "short replies"]);
    let first = Counting::default();
    first.recall(&place).similarity("site", &notes, PATIENT).unwrap();
    assert_eq!(first.calls(), 3);
    saved(&place);

    let next = Counting::default();
    let scores = next.recall(&place).similarity("publish", &notes, PATIENT).unwrap();
    // Only the question was new.
    assert_eq!(next.calls(), 1);
    assert_eq!(scores.len(), 2);
}

// case: answers nothing, and says so once, when the model cannot load
#[test]
fn answers_nothing_and_says_so_once_when_the_model_cannot_load() {
    let place = folder();
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = said.clone();
    let recall = Recall::with_embedder(
        place.0.clone(),
        place.cache(),
        move |line| heard.lock().unwrap().push(line.to_owned()),
        || Err("model.onnx is missing".into()),
    );
    assert_eq!(recall.similarity("site", &texts(["deploys the site"]), PATIENT), None);
    assert_eq!(recall.similarity("site", &texts(["deploys the site"]), PATIENT), None);
    assert_eq!(*said.lock().unwrap(), ["memory recall is off for this session: model.onnx is missing"]);
}

// case: never holds a brief up: a slow answer is no answer, and the next brief has it
#[test]
fn never_holds_a_brief_up_a_slow_answer_is_no_answer_and_the_next_brief_has_it() {
    let place = folder();
    let counting = Counting::default();
    let (release, gate) = mpsc::channel::<()>();
    let (stand_in, gate) = (counting.clone(), Mutex::new(gate));
    let recall = Recall::with_embedder(place.0.clone(), place.cache(), |said| panic!("{said}"), move || {
        let _ = gate.lock().unwrap().recv();
        Ok(Box::new(stand_in.clone()))
    });
    let note = texts(["deploys the site"]);
    assert_eq!(recall.similarity("site", &note, Duration::from_millis(20)), None);
    release.send(()).unwrap();
    until("the slow answer", || counting.calls() == 2);
    // The note is in the cache now: only the question is asked again. (Electron waits 20 ms here too; a busy machine
    // can take longer to start a thread, and this case is not about that.)
    saved(&place);
    assert_eq!(recall.similarity("site", &note, PATIENT).unwrap().len(), 1);
    assert_eq!(counting.calls(), 3);
}

// case: with the real model, finds the note that shares no word with the question
#[test]
fn with_the_real_model_finds_the_note_that_shares_no_word_with_the_question() {
    let Some(model) = staged() else { return };
    let place = folder();
    let notes: Vec<Value> = [
        ("The site deploys from the gh-pages branch; pushing there makes it live.", "2026-09-01T00:00:00.000Z"),
        ("The person likes short replies, no headers.", "2026-09-02T00:00:00.000Z"),
        ("Unit tests run with vitest from apps/desktop.", "2026-09-03T00:00:00.000Z"),
        ("The website hero has a rainbow border around the dashboard link.", "2026-09-04T00:00:00.000Z"),
    ]
    .map(|(text, at)| json!({"text": text, "scope": "workspace", "by": {"name": "Wren"}, "createdAt": at}))
    .to_vec();
    let words: Vec<String> = notes.iter().map(|n| n["text"].as_str().unwrap().to_owned()).collect();
    let query = "how do I publish the website?";
    let recall = Recall::new(model, place.cache(), |said| panic!("{said}"));
    let similarity = recall.similarity(query, &words, PATIENT).unwrap();
    assert_eq!(similarity.len(), 4);
    // The keyword brief leads with the note that says "website"...
    assert_eq!(briefed_memories(&notes, Some(query), None)[0]["text"], notes[3]["text"]);
    // ...meaning leads with how the site actually goes live.
    assert_eq!(briefed_memories_by(&notes, Some(query), None, Some(&similarity))[0]["text"], notes[0]["text"]);
    saved(&place);
}

// ---- What Electron's file does not test, and a second implementation can get wrong ----

#[test]
fn reads_white_space_and_control_characters_as_javascript_does() {
    // U+FEFF is white space to JavaScript and U+0085 is not: it is a control character, and dropped.
    assert_eq!(words("a\u{feff}b\u{85}c\u{0}d\u{fffd}e\tf\u{200b}g"), ["a", "bcde", "f\u{200b}g"]);
    assert_eq!(words("a字b — “C”"), ["a", "字", "b", "—", "“", "c", "”"]);
    let place = folder();
    assert_eq!(Counting::default().recall(&place).similarity(" \u{feff}\n", &texts(["site"]), PATIENT), None);
    assert_eq!(Counting::default().recall(&place).similarity("site", &[], PATIENT), None);
}

#[test]
fn a_word_past_a_hundred_characters_is_one_unknown_word() {
    let pieces = WordPieces::new("[UNK]\n[CLS]\n[SEP]\na\n##a").unwrap();
    assert_eq!(pieces.encode(&"a".repeat(100)).len(), 102);
    assert_eq!(pieces.encode(&"a".repeat(101)), [1, 0, 2]);
}

#[test]
fn a_vocabulary_that_is_not_one_is_a_model_that_cannot_load() {
    let place = folder();
    std::fs::write(place.0.join(VOCAB), "").unwrap();
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = said.clone();
    let recall = Recall::with_embedder(
        place.0.clone(),
        place.cache(),
        move |line| heard.lock().unwrap().push(line.to_owned()),
        || Ok(Box::new(Counting::default())),
    );
    assert_eq!(recall.similarity("site", &texts(["site"]), PATIENT), None);
    assert_eq!(*said.lock().unwrap(), ["memory recall is off for this session: the vocabulary has no [UNK]"]);
}

#[test]
fn keeps_the_cache_in_electrons_shape() {
    let place = folder();
    Counting::default().recall(&place).similarity("site", &texts(["deploys the site"]), PATIENT).unwrap();
    let file = saved(&place);
    let vectors = file["vectors"].as_object().unwrap();
    // Node: createHash('sha256').update('deploys the site').digest('base64url').slice(0, 22)
    assert_eq!(vectors.keys().collect::<Vec<_>>(), ["qZ_XGwfi7cnZnFJxsbDWB9"]);
    // Node: Buffer.from(new Float32Array([0.5, -1.25, 3]).buffer).toString('base64')
    assert_eq!(base64(&bytes_of(&[0.5, -1.25, 3.0])), "AAAAPwAAoL8AAEBA");
    assert_eq!(vector_from("AAAAPwAAoL8AAEBA"), Some(vec![0.5, -1.25, 3.0]));
    // Two bytes are not a number.
    assert_eq!(vector_from("AAA="), None);
}

#[test]
fn a_cache_that_cannot_be_read_is_an_empty_one() {
    for broken in ["", "{\"vectors\":{\"a\":\"!\"}}", "{\"vectors\":{\"a\":\"AAA=\"}}", "[]"] {
        let place = folder();
        std::fs::write(place.cache(), broken).unwrap();
        let counting = Counting::default();
        assert_eq!(counting.recall(&place).similarity("site", &texts(["site"]), PATIENT).unwrap(), [1.0]);
        assert_eq!(counting.calls(), 2);
        until("the cache", || std::fs::read_to_string(place.cache()).unwrap() != broken);
    }
}

#[test]
fn the_cache_sheds_the_notes_used_longest_ago() {
    let mut kept = Kept::default();
    for n in 0..CACHE_LIMIT + 2 {
        kept.put(n.to_string(), Arc::new(vec![n as f32]));
    }
    // The oldest was asked for again, so the two after it go.
    assert!(kept.get("0").is_some());
    let left = kept.newest();
    assert_eq!(left.len(), CACHE_LIMIT);
    assert_eq!((left[0].0.as_str(), left[CACHE_LIMIT - 1].0.as_str()), ("3", "0"));
}

#[test]
fn an_answer_is_matched_to_the_rows_by_their_words() {
    let recalled = Recalled::new(texts(["one", "two"]), vec![0.1, 0.2]);
    let row = |text: &str| json!({ "text": text });
    assert_eq!(recalled.for_rows(&[row("two"), row("one")]), Some(vec![0.2, 0.1]));
    // A memory kept since the answer was not ranked, so the answer does not stand.
    assert_eq!(recalled.for_rows(&[row("one"), row("two"), row("three")]), None);
}

#[test]
fn in_memory_cache_stops_growing_at_cache_limit_and_keeps_newest_and_recently_used() {
    let place = folder();
    let counting = Counting::default();
    let recall = counting.recall(&place);
    let initial: Vec<String> = (0..CACHE_LIMIT).map(|i| format!("site note {i}")).collect();
    recall.similarity("site", &initial, PATIENT).unwrap();
    saved(&place);

    // Touch the oldest note so it becomes most recently used, then add 25 brand-new notes.
    let _ = std::fs::remove_file(place.cache());
    recall.similarity("site", &[initial[0].clone()], PATIENT).unwrap();
    let extra: Vec<String> = (CACHE_LIMIT..CACHE_LIMIT + 25).map(|i| format!("deploy note {i}")).collect();
    recall.similarity("deploy", &extra, PATIENT).unwrap();
    saved(&place);

    let (len, has_touched, has_newest, has_evicted) = recall.0.with_kept(|kept| {
        (
            kept.vectors.len(),
            kept.vectors.contains_key(&key(&initial[0])),
            kept.vectors.contains_key(&key(extra.last().unwrap())),
            kept.vectors.contains_key(&key(&initial[1])),
        )
    });
    assert_eq!(len, CACHE_LIMIT, "in-memory vectors must stop growing at CACHE_LIMIT");
    assert!(has_touched, "recently used note must stay in memory");
    assert!(has_newest, "newest note must stay in memory");
    assert!(!has_evicted, "least recently used note must be shed from memory");
}

#[test]
fn a_recently_used_note_is_not_re_embedded_after_older_unused_notes_are_shed() {
    let place = folder();
    let counting = Counting::default();
    let recall = counting.recall(&place);
    let initial: Vec<String> = (0..CACHE_LIMIT).map(|i| format!("site note {i}")).collect();
    recall.similarity("site", &initial, PATIENT).unwrap();
    saved(&place);

    // Use note 0 again, then push 10 new notes past CACHE_LIMIT.
    let _ = std::fs::remove_file(place.cache());
    recall.similarity("site", &[initial[0].clone()], PATIENT).unwrap();
    let extra: Vec<String> = (CACHE_LIMIT..CACHE_LIMIT + 10).map(|i| format!("publish note {i}")).collect();
    recall.similarity("publish", &extra, PATIENT).unwrap();
    saved(&place);

    let before = counting.calls();
    recall.similarity("short", &[initial[0].clone()], PATIENT).unwrap();
    assert_eq!(counting.calls() - before, 1, "only the query should embed; note 0 must still be cached");
}

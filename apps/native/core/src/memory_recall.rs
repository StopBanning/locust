//! Memory recall by meaning, on this machine, with no network (Electron `main/memory-recall.ts`, 0.454).
//!
//! The brief pastes the notes that bear on what was asked, and by keywords "bear on" means "shares a rare word with it"
//! (`people::memories_for_brief`). A note that says "the site deploys from the gh-pages branch" shares no word with a
//! question about publishing the website. Here every note is ranked by how close it is in meaning, by
//! all-MiniLM-L6-v2 in int8 (Apache-2.0, 23 MB, the file Electron ships), run by tract in this process.
//!
//! NEVER IN THE WAY. A recall that cannot load, or cannot answer before the run would start, answers nothing and the
//! brief keeps the keyword order. A slow first answer keeps working in the background, so the next brief has it.
//!
//! This module knows nothing of Locust's stores, so it can be built and measured alone; `people::recall_for_brief` gives
//! it the app's folders.

use std::collections::HashMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tract_onnx::prelude::*;
use unicode_normalization::UnicodeNormalization;

/// The two files this reads of the four Electron stages (memory-recall.ts:37 `RECALL_FILES`); the other two are
/// onnxruntime's WebAssembly, which tract stands in for. Put in place by `_tools/vendor-recall.mjs`.
pub(crate) const MODEL: &str = "model.onnx";
pub(crate) const VOCAB: &str = "vocab.txt";
/// Where embedded notes are kept between launches, in the data folder (index.ts:2284).
pub const RECALL_CACHE_FILE: &str = "memory-recall-cache.json";

/// The model's own limit: a longer text is read to its 256th token (memory-recall.ts:45).
const MAX_TOKENS: usize = 256;
/// How long a brief waits for an answer before it goes with the keyword order (memory-recall.ts:47).
pub const RECALL_WAIT: Duration = Duration::from_millis(1500);
/// Notes kept in the cache file; the least recently used go first (memory-recall.ts:49).
const CACHE_LIMIT: usize = 4000;
/// A word longer than this many characters is one unknown word (memory-recall.ts:95).
const MAX_WORD_CHARS: usize = 100;

/// BERT's WordPiece tokenizer, as all-MiniLM-L6-v2 was trained with (memory-recall.ts:60 `wordPieces`): lower case,
/// accents stripped, split on white space and punctuation, then each word into the longest pieces the vocabulary holds.
pub struct WordPieces {
    ids: HashMap<String, u32>,
    unknown: u32,
    start: u32,
    end: u32,
}

impl WordPieces {
    /// `vocab` is one piece a line, in id order: a piece's id is its line number.
    pub fn new(vocab: &str) -> Result<Self, String> {
        let ids: HashMap<String, u32> = vocab.split('\n').zip(0..).map(|(piece, id)| (piece.to_owned(), id)).collect();
        let unknown = *ids.get("[UNK]").ok_or("the vocabulary has no [UNK]")?;
        let id = |piece: &str| ids.get(piece).copied().unwrap_or(unknown);
        Ok(Self { unknown, start: id("[CLS]"), end: id("[SEP]"), ids })
    }

    /// `[CLS]`, the text's pieces, `[SEP]`: at most `MAX_TOKENS`, and always ended (memory-recall.ts:115).
    pub fn encode(&self, text: &str) -> Vec<u32> {
        let mut out = vec![self.start];
        for word in words(text) {
            if out.len() >= MAX_TOKENS - 1 {
                break;
            }
            self.pieces(&word, &mut out);
        }
        out.truncate(MAX_TOKENS - 1);
        out.push(self.end);
        out
    }

    /// memory-recall.ts:93 `pieces`: the longest piece from each point on; a word with any part the vocabulary cannot
    /// spell is one unknown word.
    fn pieces(&self, word: &str, out: &mut Vec<u32>) {
        let chars: Vec<char> = word.chars().collect();
        if chars.len() > MAX_WORD_CHARS {
            out.push(self.unknown);
            return;
        }
        let before = out.len();
        let mut start = 0;
        while start < chars.len() {
            let longest = (start + 1..=chars.len()).rev().find_map(|end| {
                let mut piece = String::from(if start > 0 { "##" } else { "" });
                piece.extend(&chars[start..end]);
                self.ids.get(&piece).map(|id| (*id, end))
            });
            let Some((id, end)) = longest else {
                out.truncate(before);
                out.push(self.unknown);
                return;
            };
            out.push(id);
            start = end;
        }
    }
}

/// JavaScript's `\s`, which is not Rust's `is_whitespace`: it has U+FEFF and not U+0085.
fn js_space(ch: char) -> bool {
    matches!(ch, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// memory-recall.ts:63 `punctuation`: ASCII's symbols count too, as BERT has it.
fn punctuation(ch: char) -> bool {
    static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{P}$").expect("a fixed pattern"));
    if ch.is_ascii() { ch.is_ascii_punctuation() } else { MARK.is_match(ch.encode_utf8(&mut [0; 4])) }
}

/// memory-recall.ts:68 `chinese`: each such character is a word of its own.
fn chinese(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{20000}'..='\u{2a6df}' | '\u{f900}'..='\u{faff}')
}

/// memory-recall.ts:70 `words`.
fn words(text: &str) -> Vec<String> {
    static ACCENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Mn}").expect("a fixed pattern"));
    let mut clean = String::with_capacity(text.len());
    for ch in text.chars() {
        if js_space(ch) {
            clean.push(' ');
        } else if ch == '\u{fffd}' || ch.is_control() {
            // Dropped: a NUL, a control character, or a character that could not be read.
        } else if chinese(ch) {
            clean.extend([' ', ch, ' ']);
        } else {
            clean.push(ch);
        }
    }
    let spelled: String = clean.to_lowercase().nfd().collect();
    let plain = ACCENT.replace_all(&spelled, "");
    let mut out = Vec::new();
    for word in plain.split(' ') {
        let mut current = String::new();
        for ch in word.chars() {
            if punctuation(ch) {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                out.push(ch.to_string());
            } else {
                current.push(ch);
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

/// A text's meaning as a direction of length one, so a dot product of two is their cosine.
pub type Vector = Vec<f32>;

/// What turns a text's tokens into its meaning: the model, or a stand-in a test counts.
pub trait Embedder: Send + Sync {
    fn embed(&self, ids: &[u32]) -> Result<Vector, String>;
}

/// all-MiniLM-L6-v2, read and made ready to run (memory-recall.ts:133 `loadEmbedder`).
struct MiniLm(Arc<TypedRunnableModel>);

impl MiniLm {
    fn load(folder: &Path) -> Result<Self, String> {
        let path = folder.join(MODEL);
        // The graph keeps its own names for the batch and the sentence's length, so one load runs a text of any length.
        let ready = tract_onnx::onnx().model_for_path(&path).and_then(|m| m.into_optimized()).and_then(|m| m.into_runnable());
        ready.map(Self).map_err(|e| format!("{}: {e:#}", path.display()))
    }
}

impl Embedder for MiniLm {
    fn embed(&self, ids: &[u32]) -> Result<Vector, String> {
        let length = ids.len();
        let row = |values: Vec<i64>| Tensor::from_shape(&[1, length], &values).map(TValue::from);
        let hidden = (|| {
            let output = self.0.run(tvec!(row(ids.iter().map(|id| i64::from(*id)).collect())?, row(vec![1; length])?, row(vec![0; length])?))?;
            TractResult::Ok(output[0].to_plain_array_view::<f32>()?.iter().copied().collect::<Vec<f32>>())
        })()
        .map_err(|e| format!("{e:#}"))?;
        Ok(sentence(&hidden, length))
    }
}

/// The mean of a sentence's tokens, scaled to length one (memory-recall.ts:151), each step rounded to 32 bits where
/// Electron's `Float32Array` rounds it.
fn sentence(hidden: &[f32], tokens: usize) -> Vector {
    let width = hidden.len() / tokens;
    let mut mean = vec![0f32; width];
    for token in hidden.chunks_exact(width) {
        for (sum, value) in mean.iter_mut().zip(token) {
            *sum = (f64::from(*sum) + f64::from(*value) / tokens as f64) as f32;
        }
    }
    let norm = mean.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
    let norm = if norm == 0.0 { 1.0 } else { norm };
    mean.iter().map(|v| (f64::from(*v) / norm) as f32).collect()
}

/// What recall answered for one brief: how close each note is to what was asked, by the note's own words. The brief and
/// the record of what it was given (`people::note_brief_given_by`) each read the memories again, so an answer is matched
/// to the rows by their text and never by their place in a list.
pub struct Recalled(HashMap<String, f64>);

impl Recalled {
    pub fn new(texts: Vec<String>, scores: Vec<f64>) -> Self {
        Self(texts.into_iter().zip(scores).collect())
    }

    /// One score a row, in the rows' order; nothing when any row was not ranked, and the brief is the keyword brief.
    pub fn for_rows(&self, rows: &[Value]) -> Option<Vec<f64>> {
        rows.iter().map(|row| self.0.get(row["text"].as_str().unwrap_or("")).copied()).collect()
    }
}

/// Embedded notes by a hash of their words, least recently used first when `used` is sorted.
#[derive(Default)]
struct Kept {
    vectors: HashMap<String, (u64, Arc<Vector>)>,
    uses: u64,
}

impl Kept {
    /// A cache that is missing or cannot be read is an empty one (memory-recall.ts:200).
    fn read(path: &Path) -> Self {
        let read = || -> Option<Self> {
            let file: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            let mut kept = Self::default();
            for (key, vector) in file["vectors"].as_object()? {
                kept.put(key.clone(), Arc::new(vector_from(vector.as_str()?)?));
            }
            Some(kept)
        };
        read().unwrap_or_default()
    }

    fn put(&mut self, key: String, vector: Arc<Vector>) {
        self.uses += 1;
        self.vectors.insert(key, (self.uses, vector));
    }

    fn get(&mut self, key: &str) -> Option<Arc<Vector>> {
        self.uses += 1;
        let (used, vector) = self.vectors.get_mut(key)?;
        *used = self.uses;
        Some(vector.clone())
    }

    /// Keeps and returns the most recently used `CACHE_LIMIT`, oldest use first (`memory-recall.ts:49,208`).
    fn newest(&mut self) -> Vec<(String, Arc<Vector>)> {
        let mut all: Vec<_> = self.vectors.iter().map(|(key, (used, vector))| (*used, key.clone(), vector.clone())).collect();
        all.sort_by_key(|(used, _, _)| *used);
        let drop = all.len().saturating_sub(CACHE_LIMIT);
        for (_, key, _) in &all[..drop] {
            self.vectors.remove(key);
        }
        all.into_iter().skip(drop).map(|(_, key, vector)| (key, vector)).collect()
    }
}

struct Loaded {
    pieces: WordPieces,
    embedder: Box<dyn Embedder>,
}

type Load = Box<dyn Fn() -> Result<Box<dyn Embedder>, String> + Send + Sync>;
type Note = Box<dyn Fn(&str) + Send + Sync>;

struct Inner {
    folder: PathBuf,
    cache_file: PathBuf,
    note: Note,
    load: Load,
    ready: OnceLock<Option<Loaded>>,
    kept: Mutex<Option<Kept>>,
    /// One inference at a time, so a brief never takes more than one of the cores its own runs want.
    embedding: Mutex<()>,
    saving: Mutex<()>,
}

/// Recall for one data folder, loaded on the first brief that has a question to rank by, never at launch.
pub struct Recall(Arc<Inner>);

/// A thread that panicked while holding one of these left nothing half-written behind it.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Recall {
    /// The model in `folder`, its answers kept in `cache_file`; `note` is told what went wrong.
    pub fn new(folder: PathBuf, cache_file: PathBuf, note: impl Fn(&str) + Send + Sync + 'static) -> Self {
        let model = folder.clone();
        Self::with_embedder(folder, cache_file, note, move || Ok(Box::new(MiniLm::load(&model)?)))
    }

    /// `new` with something else in the model's place.
    pub(crate) fn with_embedder(
        folder: PathBuf,
        cache_file: PathBuf,
        note: impl Fn(&str) + Send + Sync + 'static,
        load: impl Fn() -> Result<Box<dyn Embedder>, String> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            folder,
            cache_file,
            note: Box::new(note),
            load: Box::new(load),
            ready: OnceLock::new(),
            kept: Mutex::new(None),
            embedding: Mutex::new(()),
            saving: Mutex::new(()),
        }))
    }

    /// How close in meaning each text is to `query`, in the texts' own order (cosine, -1 to 1). Nothing when recall
    /// could not load, or could not answer within `wait`: loading, reading the cache and embedding all count, and the
    /// work goes on without this caller (memory-recall.ts:256 `similarity`).
    pub fn similarity(&self, query: &str, texts: &[String], wait: Duration) -> Option<Vec<f64>> {
        if texts.is_empty() || query.chars().all(js_space) {
            return None;
        }
        let (tell, told) = mpsc::channel();
        let (inner, query, texts) = (self.0.clone(), query.to_owned(), texts.to_vec());
        std::thread::Builder::new()
            .name("memory-recall".into())
            .spawn(move || {
                let (scores, added) = inner.answer(&query, &texts);
                // The brief may have gone; the answer is in the cache for the next one.
                let _ = tell.send(scores);
                if added {
                    inner.save();
                }
            })
            .ok()?;
        told.recv_timeout(wait).ok().flatten()
    }
}

impl Inner {
    /// Once: the keyword order serves every brief after a load that failed, as before (memory-recall.ts:175 `load`).
    fn loaded(&self) -> Option<&Loaded> {
        self.ready
            .get_or_init(|| {
                let load = || -> Result<Loaded, String> {
                    let path = self.folder.join(VOCAB);
                    let vocab = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    let embedder = (self.load)()?;
                    Ok(Loaded { pieces: WordPieces::new(&vocab)?, embedder })
                };
                match catch_unwind(AssertUnwindSafe(load)).unwrap_or_else(|_| Err("the model could not be read".into())) {
                    Ok(loaded) => Some(loaded),
                    Err(error) => {
                        (self.note)(&format!("memory recall is off for this session: {error}"));
                        None
                    }
                }
            })
            .as_ref()
    }

    /// The scores, and whether a note was embedded that the cache file does not have (memory-recall.ts:223 `answer`).
    fn answer(&self, query: &str, texts: &[String]) -> (Option<Vec<f64>>, bool) {
        let Some(loaded) = self.loaded() else { return (None, false) };
        let mut added = false;
        let mut rank = || -> Result<Vec<f64>, String> {
            // The question is not a note: it is looked for in the cache and never put there.
            let asked = match self.kept(&key(query)) {
                Some(known) => known,
                None => Arc::new(self.embed(loaded, query)?),
            };
            let mut scores = Vec::with_capacity(texts.len());
            for text in texts {
                let key = key(text);
                let vector = match self.kept(&key) {
                    Some(known) => known,
                    None => {
                        let new = Arc::new(self.embed(loaded, text)?);
                        self.with_kept(|kept| kept.put(key, new.clone()));
                        added = true;
                        new
                    }
                };
                scores.push(vector.iter().zip(asked.iter()).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum());
            }
            Ok(scores)
        };
        match rank() {
            Ok(scores) => (Some(scores), added),
            Err(error) => {
                (self.note)(&format!("memory recall could not rank this brief: {error}"));
                (None, false)
            }
        }
    }

    fn embed(&self, loaded: &Loaded, text: &str) -> Result<Vector, String> {
        let ids = loaded.pieces.encode(text);
        let _one = held(&self.embedding);
        loaded.embedder.embed(&ids)
    }

    fn with_kept<T>(&self, act: impl FnOnce(&mut Kept) -> T) -> T {
        act(held(&self.kept).get_or_insert_with(|| Kept::read(&self.cache_file)))
    }

    /// A vector the cache holds, now its most recently used, so the cache sheds the notes nobody has.
    fn kept(&self, key: &str) -> Option<Arc<Vector>> {
        self.with_kept(|kept| kept.get(key))
    }

    /// Whole or not at all: a half-written cache would be read as empty (memory-recall.ts:206 `saveCache`).
    fn save(&self) {
        let _one = held(&self.saving);
        let vectors: serde_json::Map<String, Value> =
            self.with_kept(|kept| kept.newest()).into_iter().map(|(key, vector)| (key, base64(&bytes_of(&vector)).into())).collect();
        let mut name = self.cache_file.clone().into_os_string();
        name.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(name);
        let written = (|| {
            if let Some(folder) = self.cache_file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let mut open = std::fs::OpenOptions::new();
            open.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
            let mut file = open.open(&tmp)?;
            file.write_all(json!({ "vectors": vectors }).to_string().as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&tmp, &self.cache_file)
        })();
        if let Err(error) = written {
            let _ = std::fs::remove_file(&tmp);
            (self.note)(&format!("memory recall could not keep its cache: {error}"));
        }
    }
}

/// memory-recall.ts:221: the first 22 characters of the words' SHA-256 in base64url.
fn key(text: &str) -> String {
    base64(&Sha256::digest(text.as_bytes())).replace('+', "-").replace('/', "_")[..22].to_owned()
}

fn bytes_of(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn vector_from(text: &str) -> Option<Vector> {
    let bytes = from_base64(text)?;
    let (whole, rest) = bytes.as_chunks::<4>();
    rest.is_empty().then(|| whole.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            out.push(if i <= chunk.len() { BASE64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "memory_recall_tests.rs"]
mod tests;

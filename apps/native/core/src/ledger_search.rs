//! Stream the searchable parts of a saved turn without building a transcript.

use super::{FileStamp, MAX_LEDGER_BYTES, MAX_LINE, MAX_RECORD_BYTES, Recovery, metadata, recovery_header};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

const READ_BYTES: usize = 32 * 1024;
const SNIPPET_CHARS: usize = 120;
const BEFORE_MATCH: usize = 20;

pub enum SearchHit {
    Person,
    Reply(String),
}

/// The caller supplies a lowercase needle and checks for cancellation between reads.
pub fn search_file(path: &Path, id: &str, needle: &str, cancelled: impl Fn() -> bool) -> Option<SearchHit> {
    if needle.is_empty() || cancelled() || !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let opened = file.metadata().ok()?;
    let stamp = FileStamp::of(&opened);
    if !opened.is_file() || stamp.len > MAX_LEDGER_BYTES {
        return None;
    }
    let mut reader = BufReader::with_capacity(READ_BYTES, file.take(stamp.len));
    let mut line = Vec::new();
    if !next_line(&mut reader, &mut line, MAX_LINE, &cancelled).ok()? {
        return None;
    }
    let header = recovery_header(&line).ok()?;
    let meta = metadata(&header)?;
    let kind = meta.started_by_kind.as_deref();
    if meta.mission_id != id || meta.side || matches!(kind, Some("scout" | "judge")) || crate::panel_runs::is_hidden(kind) {
        return None;
    }
    let mut recovery = Recovery::new(&header);
    let hit = search_body(&mut reader, &mut line, &mut recovery, &meta, needle, &cancelled).ok()??;
    // A file can be moved to Trash while its open descriptor still reads.
    if cancelled() {
        return None;
    }
    let current = fs::symlink_metadata(path).ok()?;
    (current.is_file() && stamp.preserves_prefix(&FileStamp::of(&current))).then_some(hit)
}

fn search_body(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    recovery: &mut Recovery,
    meta: &super::Metadata,
    needle: &str,
    cancelled: &impl Fn() -> bool,
) -> io::Result<Option<SearchHit>> {
    let matches_person = |words: &str| crate::secrets::redacted_text(words).to_lowercase().contains(needle);
    if crate::conversation_turns::fix_of_turn(meta).is_none() {
        let prompt = if crate::conversation_turns::is_reply_switch(meta) {
            crate::conversation_turns::handoff_words(meta).unwrap_or(&meta.prompt).into()
        } else {
            crate::conversation_turns::turn_line(meta)
                .unwrap_or_else(|| crate::conversation_turns::shown_prompt(meta).into())
        };
        if matches_person(&prompt) {
            return Ok(Some(SearchHit::Person));
        }
    }
    // Keep unfinished fragments together so a replacement or a split secret is handled before matching.
    // A finished message can still be replaced before its turn ends, so nothing is matched until then.
    let mut pending = Vec::<Message>::new();
    let mut places = std::collections::HashMap::<String, usize>::new();
    let mut reply = None;
    while next_line(reader, line, MAX_RECORD_BYTES, cancelled)? {
        let Some(record) = recovery.body(line) else { break };
        let event = &record["event"];
        let payload = &event["payload"];
        match event["type"].as_str().filter(|_| event["sequence"].as_u64().is_some()) {
            Some("adapter.diagnostic") if payload["code"] == crate::mid_turn::STEERED_CODE && payload["from"] != "app" => {
                if payload["said"].as_str().is_some_and(&matches_person) {
                    return Ok(Some(SearchHit::Person));
                }
            }
            Some("message.delta") if reply.is_none() => {
                let Some(id) = payload["itemId"].as_str().filter(|id| !id.is_empty()) else { continue };
                let words = payload["text"].as_str().unwrap_or_default();
                let at = places.get(id).copied().unwrap_or_else(|| {
                    pending.push(Message { text: String::new(), finished: false, pieces: 0 });
                    places.insert(id.to_owned(), pending.len() - 1);
                    pending.len() - 1
                });
                let message = &mut pending[at];
                if payload["operation"] == "replace" {
                    message.text.clear();
                } else if message.pieces > 1 && words == message.text && words.encode_utf16().count() > 1 {
                    // An old Cursor ended a reply by saying all of it again (`ledger::split_restated`): it is over, and
                    // what follows under its id is another.
                    message.finished = true;
                    places.remove(id);
                    continue;
                }
                message.text.push_str(words);
                message.finished = payload["final"] == true;
                message.pieces += 1;
            }
            Some(kind @ ("run.completed" | "run.started" | "run.failed" | "run.cancelled")) => {
                reply = reply.or_else(|| first_match(&mut pending, kind == "run.completed", needle, cancelled));
                places.clear();
            }
            _ => {}
        }
    }
    Ok(reply.or_else(|| first_match(&mut pending, false, needle, cancelled)).map(SearchHit::Reply))
}

struct Message {
    text: String,
    finished: bool,
    pieces: usize,
}

/// The first of a turn's messages that says it. Only a turn that completed vouches for one that was left open.
fn first_match(pending: &mut Vec<Message>, completed: bool, needle: &str, cancelled: &impl Fn() -> bool) -> Option<String> {
    std::mem::take(pending).into_iter().filter(|message| message.finished || completed)
        .take_while(|_| !cancelled()).find_map(|message| snippet(&message.text, needle))
}

fn next_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    limit: usize,
    cancelled: &impl Fn() -> bool,
) -> io::Result<bool> {
    line.clear();
    while !cancelled() {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Ok(false);
        }
        let newline = bytes.iter().position(|&byte| byte == b'\n');
        let count = newline.unwrap_or(bytes.len());
        if line.len() + count > limit {
            return Ok(false);
        }
        line.extend_from_slice(&bytes[..count]);
        reader.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(!cancelled());
        }
    }
    Ok(false)
}

fn snippet(text: &str, needle: &str) -> Option<String> {
    let safe = crate::secrets::redacted_text(text);
    let displayed = safe.contains('<').then(|| crate::protocol_tags::shown_text(&safe));
    let shown = displayed.as_deref().map(crate::secrets::redacted_text).unwrap_or(safe);
    let found = shown.to_lowercase().find(needle)?;
    let mut offset = 0;
    let at = shown.char_indices().find_map(|(byte, ch)| {
        // Lowercase can expand a letter, so the match's byte offset may be inside it.
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        (offset > found).then_some(byte)
    })?;
    let start = shown[..at].char_indices().rev().take(BEFORE_MATCH).last().map_or(at, |(byte, _)| byte);
    let mut chars = shown[start..].chars();
    let excerpt: String = chars.by_ref().take(SNIPPET_CHARS - 2).collect();
    let mut line = excerpt.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        line.insert(0, '…');
    }
    if chars.next().is_some() {
        line.push('…');
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Cursor;

    #[test]
    fn cancelling_a_long_record_stops_before_the_next_buffer_read() {
        let mut reader = BufReader::with_capacity(READ_BYTES, Cursor::new(vec![b'x'; 3 * READ_BYTES]));
        let checks = Cell::new(0);
        let cancelled = || {
            checks.set(checks.get() + 1);
            checks.get() == 2
        };
        let mut line = Vec::new();
        assert!(!next_line(&mut reader, &mut line, MAX_RECORD_BYTES, &cancelled).unwrap());
        assert_eq!(reader.get_ref().position(), READ_BYTES as u64);
        assert_eq!(line.len(), READ_BYTES);
    }
}

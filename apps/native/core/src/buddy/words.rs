//! The bubble's words: who is asking, what for, and the one line a row shows. Pure text, built from the hook payload
//! only (never from a transcript).
use super::board::{Ask, AskKind, BuddyState, Session};
use crate::attention::finished_saying;
use crate::needs_you::NEEDS_YOU_TEXT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bubble {
    pub title: String,
    pub body: String,
}

/// "Claude Code · <last folder part>", or just "Claude Code" when the session has no folder.
pub fn name_of(session: &Session) -> String {
    match session.folder.file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()) {
        Some(folder) => format!("Claude Code · {folder}"),
        None => "Claude Code".to_owned(),
    }
}

/// The session's folder name alone ("now-coding"), or "Claude Code" when it has none: what the list falls back to
/// when the Claude app has no title for the session.
pub fn folder_name(session: &Session) -> String {
    session.folder.file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or("Claude Code").to_owned()
}

/// What a list row says after the session's name: "needs you", "finished", "working"... with what an ask wants.
pub fn row_state(session: &Session) -> String {
    let words = match session.state {
        BuddyState::NeedsYou => match &session.ask {
            Some(ask @ Ask { kind: AskKind::Run | AskKind::Change | AskKind::Use, .. }) => format!("needs you · {}", short(&ask.what)),
            _ => "needs you".to_owned(),
        },
        BuddyState::Blocked => "stuck".to_owned(),
        BuddyState::Ready => "finished".to_owned(),
        BuddyState::Working => "working".to_owned(),
        BuddyState::Idle => "idle".to_owned(),
    };
    let helpers = match session.desk.helpers.iter().filter(|helper| helper.done_ms.is_none()).count() {
        _ if session.state == BuddyState::NeedsYou => String::new(),
        0 => String::new(),
        1 => " · 1 helper at work".to_owned(),
        n => format!(" · {n} helpers at work"),
    };
    cut(&(words + &helpers), NEEDS_YOU_TEXT).0
}

/// Text of at most `limit` characters, ending in "…" when it was cut; and whether it was cut. Counts characters, so a
/// cut never splits one.
pub fn cut(text: &str, limit: usize) -> (String, bool) {
    if text.chars().count() <= limit {
        return (text.to_owned(), false);
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    (format!("{kept}…"), true)
}

/// The text exactly as given, except that line breaks become " ↵ " so a multi-line command shows on one line; cut to
/// the width of a list row.
fn short(text: &str) -> String {
    cut(&text.replace("\r\n", "\n").replace('\n', " ↵ "), NEEDS_YOU_TEXT).0
}

fn ask_body(ask: &Ask) -> String {
    let what = short(&ask.what);
    match ask.kind {
        AskKind::Run => format!("Wants to run: {what}"),
        AskKind::Change => format!("Wants to change: {what}"),
        AskKind::Use => format!("Wants to use: {what}"),
        AskKind::Question => what,
        AskKind::Waiting => String::new(),
    }
}

/// What the bubble says for a session; `None` for one that is Working or Idle.
pub fn bubble(session: &Session, _now_ms: u64) -> Option<Bubble> {
    let name = name_of(session);
    match session.state {
        BuddyState::NeedsYou => {
            // A session that needs the person without saying what for is simply waiting.
            let waiting = Ask { kind: AskKind::Waiting, what: String::new() };
            let ask = session.ask.as_ref().unwrap_or(&waiting);
            let title = match ask.kind {
                AskKind::Question => format!("{name} has a question"),
                AskKind::Waiting => format!("{name} is waiting for you"),
                AskKind::Run | AskKind::Change | AskKind::Use => format!("{name} needs you"),
            };
            Some(Bubble { title, body: ask_body(ask) })
        }
        BuddyState::Blocked => {
            let body = session.error.as_deref().map(short).filter(|e| !e.is_empty()).unwrap_or_else(|| "The run did not finish.".to_owned());
            Some(Bubble { title: format!("{name} is stuck"), body })
        }
        BuddyState::Ready => {
            let said = session.last_said.as_deref().and_then(crate::away::first_reply_line).map(|l| cut(&l, NEEDS_YOU_TEXT).0);
            if let Some((title, body)) = session.took_ms.and_then(|took| finished_saying(took, &name, said.clone())) {
                return Some(Bubble { title, body });
            }
            // A turn too short or of unknown length has no "took": just the first line it said.
            Some(Bubble { title: format!("{name} finished"), body: said.unwrap_or_else(|| "Done.".to_owned()) })
        }
        BuddyState::Working | BuddyState::Idle => None,
    }
}

/// One line for the list: the session and its state; a Run, Change or Use ask adds what it wants.
pub fn row_line(session: &Session) -> String {
    let name = name_of(session);
    let line = match session.state {
        BuddyState::NeedsYou => match &session.ask {
            Some(ask @ Ask { kind: AskKind::Run | AskKind::Change | AskKind::Use, .. }) => format!("{name} · needs you · {}", short(&ask.what)),
            _ => format!("{name} · needs you"),
        },
        BuddyState::Blocked => format!("{name} · stuck"),
        BuddyState::Ready => format!("{name} · finished"),
        BuddyState::Working => format!("{name} · working"),
        BuddyState::Idle => format!("{name} · idle"),
    };
    cut(&line, NEEDS_YOU_TEXT).0
}

#[cfg(test)]
#[path = "a_bubble_says_who_what_and_where_tests.rs"]
mod a_bubble_says_who_what_and_where_tests;

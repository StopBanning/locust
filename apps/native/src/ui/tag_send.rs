//! A teammate tagged in the message box is sent the message too, in a conversation of their own (Electron 0.438,
//! `TEAMMATES_TAG_CHANNEL`): the teammate on screen still gets it as before; each one tagged gets
//! `tagging::tagged_prompt` -- the message, whose conversation it came from, and that conversation's latest answer.

use super::*;

/// Start the tagged teammates' runs off the window's thread. The composer clears its tags after this, as it did.
pub(super) struct CapturedTags {
    tagged: Vec<Teammate>,
    message: String,
    from_name: Option<String>,
    answer: Option<String>,
}

pub(super) fn send_tags(s: &mut State, message: &str) {
    if let Some(tags) = capture(s, message) { dispatch(s, tags); }
}

pub(super) fn capture(s: &State, message: &str) -> Option<CapturedTags> {
    if s.tagged.is_empty() || message.trim().is_empty() || s.engine != Some(Kind::Native) {
        return None;
    }
    let on_screen = selected_conversation(s).map(|(t, _)| t.clone()).filter(|t| !locust_core::native::is_nobody(t));
    let tagged: Vec<Teammate> = s
        .tagged
        .iter()
        .filter(|id| on_screen.as_ref().is_none_or(|t| &t.id != *id))
        .filter_map(|id| s.teammates.iter().find(|t| &t.id == id).cloned())
        .collect();
    if tagged.is_empty() {
        return None;
    }
    let from_name = on_screen.map(|t| t.name);
    // That conversation's latest answer, for context: the newest final reply on screen.
    let answer = from_name.as_ref().and_then(|_| {
        s.ledger.as_ref()?.snapshot.items.iter().rev().find_map(|item| match item {
            ledger::Item::Assistant { text, r#final: true, .. } => Some(text.clone()),
            _ => None,
        })
    });
    Some(CapturedTags { tagged, message: message.to_owned(), from_name, answer })
}

pub(super) fn dispatch(s: &mut State, tags: CapturedTags) {
    // Latest is a worker mailbox, not an accepted-send queue. Keep its
    // occupied slot until its receipt has been read, including a landed
    // answer that has not yet been polled.
    if s.tag_active {
        s.tag_waiting.push_back(tags);
        return;
    }
    start(s, tags);
}

fn start(s: &mut State, tags: CapturedTags) {
    s.tag_active = true;
    let CapturedTags { tagged, message, from_name, answer } = tags;
    s.tag_job.request((tagged, message, from_name, answer), |(tagged, message, from, answer)| {
        locust_core::tagging::send_tagged(tagged, &message, from.as_deref(), answer.as_deref(), |job, origin| {
            locust_core::engine_api::api().send(job, origin)
        })
    });
}

/// Who it reached, and who it could not, in the composer's note.
pub(super) fn poll(s: &mut State) -> bool {
    if !s.tag_active || s.tag_job.is_pending() { return false; }
    if let Some(out) = s.tag_job.take() {
        if let Some(said) = out.said() {
            s.composer_note = Some(said);
        }
    } else {
        // The worker may have panicked after sending. Never replay it.
        s.composer_note = Some("The tagged teammates' sends could not be confirmed.".into());
    }
    s.tag_active = false;
    if let Some(next) = s.tag_waiting.pop_front() { start(s, next); }
    true
}

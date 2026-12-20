//! A host send receipt belongs to the draft that dispatched it, not the pane that happens to be visible.

use super::*;

pub(super) struct Origin {
    pub(super) draft_key: String,
    pub(super) queue_key: Option<String>,
    pub(super) words: String,
    // A queue or a card may send a different message without owning the box's chips.
    pub(super) files: Option<Vec<String>>,
}

pub(super) struct Detached {
    origin: Origin,
    request: Latest<Result<Started, String>>,
    queued: Option<composer::QueuedRow>,
    originals: Vec<composer::QueuedRow>,
    scout: Option<(String, String, Option<String>)>,
    from_card: bool,
}

pub(super) fn pending_here(s: &State) -> bool {
    let key = conversation_draft_key(s);
    s.detached_sends.iter().any(|send| key.as_deref() == Some(send.origin.draft_key.as_str()))
}

pub(super) fn detach(s: &mut State) -> bool {
    let Some(origin) = s.send_origin.take() else { return false };
    // Latest may already have an answer (not pending) that has not yet been polled.
    // Move that slot intact instead of cancelling or superseding its request.
    let fresh = s.send_waker.clone().map(Latest::new).unwrap_or_default();
    s.detached_sends.push(Detached {
        origin,
        request: std::mem::replace(&mut s.sending, fresh),
        queued: s.queue_in_flight.take(),
        originals: std::mem::take(&mut s.queue_originals),
        scout: s.scout.in_flight_comment_card.take(),
        from_card: s.decision_press.take().is_some(),
    });
    true
}

/// A transport failure is not the host saying that nothing started. The record can still arrive.
pub(super) fn unconfirmed(error: &str) -> bool {
    error.starts_with("Locust's engine did not answer:")
        || error.starts_with("The request could not reach Locust's engine:")
        || error == "Locust's engine gave an answer that could not be read."
        || error == "The engine's message has no conversationId."
        || error == "Locust answered with something that isn't JSON."
        || error == engine::DOWN
}

pub(super) fn unconfirmed_note(error: &str) -> String {
    format!("Send not confirmed. Check the conversation before sending again. {error}")
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    let mut old = std::mem::take(&mut s.detached_sends);
    let before = old.len();
    old.retain_mut(|send| {
        // Check pending first. The answer could land between two queries; reading in reverse would drop it.
        if send.request.is_pending() { return true; }
        let Some(result) = send.request.take() else { return false };
        changed = true;
        match result {
            Ok(started) => {
                issue_list::reload_on_receipt(s);
                if let Some((card, teammate, _)) = send.scout.take() {
                    scout_cards::sent_comment(s, card, started.conversation_id.clone(), teammate);
                }
                if let Some(key) = &send.origin.queue_key {
                    queue_accepted(s, key, &started.conversation_id);
                }
                // Only the list receives a late success. The attached branch in main owns the visible pane.
                refresh_recent(s);
            }
            Err(error) => {
                thread_view::forget_run_folders();
                let unconfirmed = unconfirmed(&error);
                let held = send.queued.take().is_some_and(|row| {
                    let originals = std::mem::take(&mut send.originals);
                    if unconfirmed {
                        composer_wiring::keep_unacknowledged(s, row, originals);
                        true
                    } else {
                        composer_wiring::requeue_detached(s, row, originals, &error)
                    }
                });
                let key = &send.origin.draft_key;
                if unconfirmed {
                    refresh_recent(s);
                    s.send_refusals.insert(key.clone(), unconfirmed_note(&error));
                } else if !held && !send.from_card {
                    return_draft(s, &send.origin, &error);
                } else {
                    s.send_refusals.insert(key.clone(), error);
                }
            }
        }
        false
    });
    changed |= before != old.len();
    s.detached_sends = old;
    changed
}

pub(super) const RETURNED_ELSEWHERE: &str =
    "Your last message was not sent. It is back in the box of the conversation you wrote it in.";

/// Composer.tsx:1323–1340 receives the send's original words and files, not the assembled host prompt.
pub(super) fn return_draft(s: &mut State, origin: &Origin, why: &str) {
    if conversation_draft_key(s).as_ref() == Some(&origin.draft_key) {
        let text = composer::Drafts::restored_text(&origin.words, &s.draft.text);
        s.draft.replace_text(text);
        // The live box gets the same attachment list that was cleared on Send.
        if let Some(files) = &origin.files { s.attached.clone_from(files); }
        s.draft_return_note = Some(why.to_owned());
    } else {
        s.drafts.return_to(&origin.draft_key, &origin.words, origin.files.as_deref().unwrap_or_default(), Some(why));
        if matches!(s.page, pages::Page::Home | pages::Page::Conversation) {
            s.draft_return_note = Some(RETURNED_ELSEWHERE.to_owned());
        }
    }
}

pub(super) fn queue_accepted(s: &mut State, from: &str, to: &str) {
    s.queue_rows = composer::queue::requeued_rows(&s.queue_rows, from, to);
    if s.queue_send_now.as_deref() == Some(from) {
        s.queue_send_now = Some(to.to_owned());
    }
    persist_queue(s);
}

pub(super) fn refusal(s: &State) -> Option<&String> {
    let key = conversation_draft_key(s)?;
    s.send_refusals.get(&key)
}

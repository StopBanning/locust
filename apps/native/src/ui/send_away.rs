//! A host send receipt belongs to the draft that dispatched it, not the pane that happens to be visible.

use super::*;

pub(super) struct Origin {
    pub(super) draft_key: String,
    pub(super) queue_key: Option<String>,
    pub(super) words: String,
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

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    let mut old = std::mem::take(&mut s.detached_sends);
    let before = old.len();
    old.retain_mut(|send| {
        let Some(result) = send.request.take() else {
            return send.request.is_pending();
        };
        changed = true;
        match result {
            Ok(started) => {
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
                let held = send.queued.take().is_some_and(|row| {
                    composer_wiring::requeue_detached(s, row, std::mem::take(&mut send.originals), &error)
                });
                let key = &send.origin.draft_key;
                if !held && !send.from_card && !send.origin.words.is_empty() {
                    if conversation_draft_key(s).as_ref() == Some(key) {
                        let text = composer::Drafts::restored_text(&send.origin.words, &s.draft.text);
                        s.draft.replace_text(text);
                    } else {
                        s.drafts.restore_at(key, &send.origin.words);
                    }
                }
                s.send_refusals.insert(key.clone(), error);
            }
        }
        false
    });
    changed |= before != old.len();
    s.detached_sends = old;
    changed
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

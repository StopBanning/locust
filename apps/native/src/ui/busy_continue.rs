//! A run the provider dropped is offered Continue (`a-busy-provider-offers-continue`, 0.511).
//!
//! A run that did real work and then hit "Selected model is at capacity" is carried on, not repeated: Continue sends a
//! follow-up into the same conversation, which picks up the runtime's own session where it stopped. The press is the
//! person's send; nothing goes without it. Which failures are the provider's is
//! `locust_core::failure_words::failed_on_provider_side`.
use super::*;

pub(super) fn view(s: &State, p: &Palette, column_width: f32) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    if !pane.snapshot.busy_continue || turn_running(s) || s.flight.is_some() || s.sending.is_pending() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let press = crate::rerun_note::press(&l, Some(&crate::look::icons::PLAY), "Continue", false)
        .key("busy-continue-action").on_press_tx(continue_after_busy);
    let note = crate::rerun_note::view(&l, Some(locust_core::failure_words::BUSY_CONTINUE_SENTENCE.to_owned()), press);
    Some(crate::rerun_note::in_column(note.key("busy-continue"), column_width))
}

/// Continue: Locust's words sent into the same conversation, the person's draft kept for after.
pub(super) fn continue_after_busy(s: &mut State, tx: &mut Tx) {
    let draft = s.draft.text.clone();
    s.draft.replace_text(locust_core::failure_words::CONTINUE_PROMPT);
    if !can_send(s) {
        s.draft.replace_text(draft);
        return;
    }
    send(s, tx);
    s.draft.replace_text(draft);
}

#[cfg(test)]
#[path = "busy_continue_tests.rs"]
mod busy_continue_tests;

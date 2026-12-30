//! The failure card's way on (`an-ended-run-offers-the-way-on`, R17 and N11): a free model that gave up on its limit
//! offers the next free model, and a runtime that is signed out offers its own sign-in. Which failures these are is
//! `locust_core::failure_words::{offers_next_model, offers_sign_in}`, read into the ledger's snapshot.
use super::*;

pub(super) fn missing_composer_model(s: &State) -> Option<String> {
    if s.engine != Some(Kind::Native) || !crate::composer_wiring::goes_to_the_conversation(s) || turn_running(s) {
        return None;
    }
    let target = composer_target(s)?;
    let (runtime, model, account, _) = thread_view::route_on_the_chip(s, &target);
    account.is_none().then(|| locust_core::model_lists::missing_model(&runtime, &model, &thread_view::model_on_the_chip(s, &target))).flatten()
}

pub(super) fn choose_model(s: &mut State, tx: &mut Tx, id: String) {
    if s.model_menu.as_ref() != Some(&id) { open_models(s, id); }
    tx.focus_key("model-search");
}

/// The newest turn's runtime and model, as its record says (else the teammate's own).
fn route(s: &State) -> Option<(String, String)> {
    let pane = s.ledger.as_ref()?;
    let meta = pane.snapshot.turn_metas.last();
    let runtime = meta.map(|m| m.runtime.clone()).filter(|r| !r.is_empty()).or_else(|| pane.header.runtime.clone())?;
    let model = meta.map(|m| m.model.clone()).filter(|m| !m.is_empty()).or_else(|| pane.header.model.clone()).unwrap_or_default();
    Some((runtime, model))
}

pub(super) fn view(s: &State, p: &Palette, column_width: f32) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() {
        return None;
    }
    if pane.snapshot.model_selection_failure.is_some() {
        let l = crate::look::controls::Look::of(p);
        let source = (pane.snapshot.tip.clone(), conversation_draft_key(s), s.page_visit);
        let press = crate::rerun_note::press(&l, None, "Choose another model", false)
            .key("failed-model-picker")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                let Some(pane) = s.ledger.as_ref() else { return };
                if pane.snapshot.tip != source.0 || conversation_draft_key(s) != source.1
                    || s.page_visit != source.2 || turn_running(s) || s.flight.is_some() || s.sending.is_pending()
                    || pane.snapshot.model_selection_failure.is_none()
                {
                    return;
                }
                let id = pane.header.id.clone();
                let prompt = pane.snapshot.turn_metas.last().filter(|meta| {
                    locust_core::thread_view::run_again_kind(&locust_core::thread_view::RunAgainTurn {
                        prompt: &meta.prompt, started_by_kind: meta.started_by_kind.as_deref(),
                        continues_reason: meta.continues_reason.as_deref(), handoff: false,
                    }) == locust_core::thread_view::RunAgainKind::Person
                }).map(|meta| meta.prompt.clone());
                if let Some(prompt) = prompt { crate::free_offer::hand_back(s, &prompt); }
                if s.engine == Some(Kind::Native) && s.model_menu.as_ref() != Some(&id) {
                    locust_core::models::refresh_next_catalog_read();
                }
                choose_model(s, tx, id);
            });
        return Some(crate::rerun_note::in_column(crate::rerun_note::view(&l, None, press), column_width));
    }
    if !(pane.snapshot.next_model || pane.snapshot.sign_in) { return None; }
    let (runtime, model) = route(s)?;
    let l = crate::look::controls::Look::of(p);
    if pane.snapshot.next_model {
        let models = s.models.get(&pane.header.id).into_iter().flatten().find(|a| a.runtime == runtime).map(|a| a.models.clone()).unwrap_or_default();
        let next = locust_core::route_rows::next_free_model(&runtime, Some(&model), &models, &[])?;
        let label = format!("Switch to {}", locust_core::teammate_tooltip::model_display_name(&runtime, &next.id));
        let (teammate, next_id) = (pane.header.id.clone(), next.id.clone());
        let prompt = pane.snapshot.turn_metas.last().map(|m| m.prompt.clone()).unwrap_or_default();
        let press = crate::rerun_note::press(&l, None, &label, false)
            .key("next-model-action")
            .on_press(move |s: &mut State| switch_model(s, &teammate, &runtime, &next_id, &prompt));
        let sentence = if pane.snapshot.next_model_down {
            locust_core::failure_words::MODEL_DOWN_SENTENCE
        } else {
            locust_core::failure_words::AT_ITS_LIMIT_SENTENCE
        };
        return Some(crate::rerun_note::in_column(crate::rerun_note::view(&l, Some(sentence.to_owned()), press).key("next-model"), column_width));
    }
    // Thread.tsx:2150–2154 mounts SignInButton, not a separate thread button.
    let turn = pane.snapshot.turn_metas.last().map_or("", |meta| meta.mission_id.as_str());
    let account = pane.snapshot.turn_metas.last().and_then(|meta| locust_core::agent_accounts::account_from_route(&meta.resolved_route_id));
    if let Some(account) = account {
        let note = crate::agent_accounts_card::signed_out_note(s, &l, turn, account)?;
        return Some(crate::rerun_note::in_column(note.key("sign-in"), column_width).key("sign-in-column"));
    }
    if crate::agents_section::signed_in_since(s, turn) && crate::agents_section::is_connected(s, &runtime) {
        let note = signed_in_again(s, &l, locust_core::carry_on::display_name(&runtime));
        return Some(crate::rerun_note::in_column(note.key("sign-in"), column_width).key("sign-in-column"));
    }
    let press = crate::agents_section::sign_in_part(s, &l, &runtime, "", false, crate::agents_section::SignInSurface::Failure(turn))?;
    let note = crate::rerun_note::view(&l, Some(locust_core::failure_words::signed_out_sentence(&runtime)), press).flex_wrap();
    Some(crate::rerun_note::in_column(note.key("sign-in"), column_width).key("sign-in-column"))
}

/// Under a turn that failed signed out, once that sign-in is done: the message goes back in the box, to send again.
pub(super) fn signed_in_again(s: &State, l: &crate::look::controls::Look, name: &str) -> El {
    let prompt = s.ledger.as_ref().and_then(|pane| pane.snapshot.turn_metas.last()).map(|meta| meta.prompt.clone()).unwrap_or_default();
    let shown = |s: &State| (s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()), conversation_draft_key(s), s.page_visit);
    let source = shown(s);
    let press = crate::rerun_note::press(l, None, "Put it back", false).key("signed-in-action")
        // Another conversation's box, or a turn that began since, does not take these words.
        .on_press(move |s: &mut State| if shown(s) == source { crate::free_offer::hand_back(s, &prompt) });
    crate::rerun_note::view(l, Some(locust_core::failure_words::signed_in_again_sentence(name)), press).flex_wrap()
}

/// Switch to the next model: the teammate's next turn goes there, and the person's words go back in the chat box, to
/// send there (App.tsx `changeRoute` and `setHandBack`). What is already being written there stays, below them; Electron
/// writes over it. Nothing is sent without the person.
fn switch_model(s: &mut State, teammate: &str, runtime: &str, model: &str, prompt: &str) {
    s.picks.insert(teammate.to_owned(), TurnPick { runtime: Some(runtime.to_owned()), model: model.to_owned(), effort: None, account: None });
    if !prompt.is_empty() {
        crate::free_offer::hand_back(s, prompt);
    }
}

#[cfg(test)]
#[path = "model_unavailable_tests.rs"]
mod model_unavailable_tests;

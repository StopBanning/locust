//! WHAT AN INTERVIEW WROTE (`InstructionsCard.tsx`, `Thread.tsx`).
//!
//! Under the teammate's last answer of an interview, the instructions it wrote from the person's answers,
//! in a box they can change, and Save. Nothing is kept until they press it; a key in them is refused here,
//! since instructions go to the teammate's model on every turn.

use super::*;
use crate::look::{controls, icons};
use locust_core::interview::{MAX_TEAMMATE_INSTRUCTIONS, instructions_block, instructions_refusal, is_interview};
use serde_json::json;

#[derive(Default)]
pub(super) struct InstructionsCardState {
    key: Option<InterviewKey>,
    pub(super) draft: TextEdit,
    /// Changed and not saved when another interview took the card: put back when theirs is on screen again.
    kept: std::collections::HashMap<InterviewKey, TextEdit>,
    /// Successful edited Saves, by the exact interview and the profile that owns it.
    /// Returning from another card must not turn that receipt into an offer of the original wording.
    saved_edits: std::collections::HashMap<InterviewKey, (std::path::PathBuf, String)>,
    pub(super) problem: Option<String>,
    pub(super) saved: bool,
}

/// Electron mounts the card with the shown mission ID (Thread.tsx:1872–1878).
/// Keep the painted Save bound to its own offer, even across identical replies from the same teammate.
#[derive(Clone, PartialEq, Eq, Hash)]
struct InterviewKey {
    teammate_id: String,
    conversation_id: Option<String>,
    tip: Option<String>,
    final_item: String,
    written: String,
}

#[cfg(test)]
fn current_teammate_instructions(s: &State, teammate_id: &str) -> Option<String> {
    let store = s.data.as_ref()?;
    let team = people::team(store).ok()?;
    team["teammates"]
        .as_array()?
        .iter()
        .find(|t| t["teammateId"] == teammate_id)
        .and_then(|t| t["instructions"].as_str())
        .map(str::to_owned)
        .filter(|inst| !inst.trim().is_empty())
}

/// Thread.tsx:1872–1878 passes the renderer's existing teammate. The
/// last landed roster, not a file read during layout, supplies that prop.
fn cached_instructions<'a>(s: &'a State, teammate_id: &str) -> Option<&'a str> {
    s.people_panel.team["teammates"].as_array()?.iter()
        .find(|t| t["teammateId"] == teammate_id)?
        ["instructions"].as_str().filter(|inst| !inst.trim().is_empty())
}

/// The active interview instructions block on the latest finished turn, if any.
fn active_interview_instructions(s: &State) -> Option<(InterviewKey, String)> {
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() {
        return None;
    }
    let (teammate, conversation) = selected_conversation(s)?;
    if teammate.id == LEDGER_TARGET || teammate.name.trim().is_empty() {
        return None;
    }
    // A cold profile is not a teammate with no instructions. Like
    // peers.self in Thread.tsx, wait for the roster that owns this card.
    if s.data.is_some() && !s.people_panel.team["teammates"].as_array()
        .is_some_and(|team| team.iter().any(|entry| entry["teammateId"] == teammate.id))
    {
        return None;
    }
    let fallback;
    let items: &[ledger::Item] = if let Some(pane) = &s.ledger {
        if pane.loading || pane.snapshot.running {
            return None;
        }
        &pane.items
    } else {
        fallback = conversation
            .turns
            .iter()
            .enumerate()
            .map(|(i, (who, body))| {
                if who == "You" {
                    ledger::Item::User(body.clone())
                } else {
                    ledger::Item::Assistant {
                        item_id: format!("legacy-{i}"),
                        text: body.clone(),
                        r#final: true,
                    }
                }
            })
            .collect::<Vec<_>>();
        &fallback
    };

    let first_prompt = items.iter().find_map(|item| match item {
        ledger::Item::User(prompt) => Some(prompt.as_str()),
        _ => None,
    });
    if !is_interview(first_prompt) {
        return None;
    }

    let turn_start = items
        .iter()
        .rposition(|item| matches!(item, ledger::Item::User(_)))
        .map(|i| i + 1)
        .unwrap_or(0);
    let (final_item, last_final) = items[turn_start..].iter().rev().find_map(|item| match item {
        ledger::Item::Assistant { item_id, text, r#final: true } => Some((item_id, text)),
        _ => None,
    })?;
    let written = instructions_block(last_final)?;
    let key = InterviewKey {
        teammate_id: teammate.id.clone(),
        conversation_id: conversation.conversation_id.clone(),
        tip: s.ledger.as_ref().map(|p| p.snapshot.tip.clone()),
        final_item: final_item.clone(),
        written,
    };
    Some((key, teammate.name.clone()))
}

fn already_saved(s: &State, key: &InterviewKey) -> bool {
    let Some(current) = cached_instructions(s, &key.teammate_id) else { return false; };
    current.trim() == key.written.trim() || s.instructions_card.saved_edits.get(key)
        .is_some_and(|(profile, saved)| s.data.as_ref().is_some_and(|store| store.root() == profile)
            && current.trim() == saved.trim())
}

fn prepare_draft(s: &mut State, key: InterviewKey) {
    if s.instructions_card.key.as_ref() != Some(&key) {
        let mut saved = already_saved(s, &key);
        if let Some(old) = s.instructions_card.key.take()
            && !s.instructions_card.saved
            && s.instructions_card.draft.text != old.written
        {
            let edited = s.instructions_card.draft.clone();
            s.instructions_card.kept.insert(old, edited);
        }
        let mut draft = std::mem::take(&mut s.instructions_card.draft).max_utf16(MAX_TEAMMATE_INSTRUCTIONS);
        draft.replace_text(key.written.clone());
        if let Some(mut edited) = s.instructions_card.kept.remove(&key) {
            edited.focused = draft.focused;
            draft = edited;
            saved = false;
        }
        draft.begin_textarea_resize();
        s.instructions_card.draft = draft;
        s.instructions_card.problem = None;
        s.instructions_card.saved = saved;
        s.instructions_card.key = Some(key);
    }
}

pub(super) fn sync_state(s: &mut State) {
    if let Some((key, _)) = active_interview_instructions(s) {
        prepare_draft(s, key);
    }
}

/// shell.css:10609–10619,19031–19033, the muted diagnostic, not a raised card.
fn diagnostic(l: &controls::Look, saved: bool) -> El {
    let icon = if saved { &icons::CHECK } else { &icons::PENCIL };
    row()
        .w_full()
        .pl(l.t.px("space-4") + 2.0)
        .gap(l.t.px("space-4"))
        .border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-card"))
        .child(controls::glyph(l, icon, 12.0, Some(l.c("text-muted"))).key("instructions-card-icon"))
}

pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let (key, name) = active_interview_instructions(s)?;
    let l = controls::Look::of(p);
    let current = cached_instructions(s, &key.teammate_id);
    let state_matches = s.instructions_card.key.as_ref() == Some(&key);
    let saved = if state_matches {
        s.instructions_card.saved
    } else {
        already_saved(s, &key)
    };
    if saved {
        return Some(
            diagnostic(&l, true)
                .key("instructions-card-saved")
                .role("status")
                .child(
                    text(format!(
                        "Saved as {name}’s instructions. {name} follows them from its next turn; change them any time in {name}’s settings."
                    ))
                    // The saved status itself is a diagnostic, so it inherits
                    // text-wrap: pretty (InstructionsCard.tsx:31–36, shell.css:10609–10617).
                    .font(type_::BODY)
                    .color(l.c("text-muted"))
                    .pretty_lines().shrink().min_w(0.0),
                ),
        );
    }

    let fallback = TextEdit::new(key.written.clone());
    let draft = if state_matches { &s.instructions_card.draft } else { &fallback };
    let can_save = !draft.text.trim().is_empty();
    // The later .lc-input and .lc-input:where(textarea) rules override .lc-interview__text's font and line height.
    let input_line = 18.0;
    // InstructionsCard.tsx:42–48 and shell.css:10572–10577,10596–10599,10821–10845.
    let textarea_key = key.clone();
    let field = rune::resize_textarea_vertical(
        text_input(draft, l.ty.control.lh(input_line))
            .key("instructions-card-input")
            .label(format!("{name}’s instructions"))
            .w_full().px(11.0).py(7.0)
            // shell.css:10846–10861, the soft edge and three-point glow of .lc-input:focus-visible.
            .border(1.0, l.c(if draft.focused { "focus-edge" } else { "border-card" }))
            .focus_within_glow(3.0, l.c("focus-glow"))
            .border_layout().radius(l.t.px("radius-button"))
            .fill(l.c("bg-raised")).color(l.c("text-primary"))
            .on_edit(|s: &mut State| {
                sync_state(s);
                &mut s.instructions_card.draft
            })
            .on_submit(|s: &mut State, _| {
                s.instructions_card.draft.insert("\n");
                s.instructions_card.problem = None;
            })
            // Reading the edit slot on blur also calls on_edit. Only a change clears a refusal
            // (InstructionsCard.tsx:45), so Save’s message survives that blur.
            .on_input_change(|s: &mut State, _| {
                s.instructions_card.problem = None;
            }),
        draft,
        rune::VerticalTextarea {
            initial_height: input_line * 6.0 + 16.0,
            // .lc-input:where(textarea) follows .lc-interview__text and wins the min-height.
            min_height: 34.0, // shell.css:10838–10844
            handle_key: "instructions-card-resize".into(),
        },
        move |s: &mut State| {
            (s.instructions_card.key.as_ref() == Some(&textarea_key)
                && !s.instructions_card.saved
                && active_interview_instructions(s).is_some_and(|(active, _)| active == textarea_key))
                .then_some(&mut s.instructions_card.draft)
        },
    );
    let mut field = col().w_full().max_w(640.0).child(field);
    if !state_matches {
        // The first paint can precede the first edit. Initialise this offer’s session at
        // layout so its grip works without first typing, and never reuse a previous height.
        field = field.on_layout(|s: &mut State, _| sync_state(s));
    }
    let mut body = col()
        .key("instructions-card-body")
        .grow(1.0)
        .min_w(0.0)
        .gap(l.t.px("space-3"))
        .child(
            text(format!(
                "{name} wrote its own instructions from your answers. Change anything, then save them: every turn {name} takes is given these."
            ))
            .key("instructions-card-intro")
            .font(type_::BODY)
            .color(l.c("text-muted"))
            .wrap(),
        )
        .child(field);
    if current.is_some() {
        body = body.child(
            text(format!("They take the place of the instructions {name} has now."))
                .font(type_::BODY)
                .color(l.c("text-muted"))
                .wrap(),
        );
    }
    if state_matches && let Some(problem) = &s.instructions_card.problem {
        body = body.child(
            text(problem.clone()).font(type_::BODY).color(l.c("red-text")).wrap().role("alert"),
        );
    }
    let mut save = controls::button(&l, &format!("Save as {name}’s instructions"), controls::Tone::Neutral, !can_save)
        .key("instructions-card-save");
    if can_save {
        let save_name = name.clone();
        save = save.on_press(move |s: &mut State| keep(s, &key, &save_name));
    }
    Some(
        diagnostic(&l, false)
            .key("instructions-card")
            .role("group")
            .label(format!("{name}’s instructions from the interview"))
            .child(body.child(row().child(save))),
    )
}

fn keep(s: &mut State, painted: &InterviewKey, name: &str) {
    // Rune may deliver a press from the old frame after the thread or shown turn has changed.
    if !active_interview_instructions(s).is_some_and(|(active, _)| &active == painted) {
        return;
    }
    prepare_draft(s, painted.clone());
    // The write finishes synchronously. A second press before paint must not write again.
    if s.instructions_card.saved {
        return;
    }
    let teammate_id = &painted.teammate_id;
    let trimmed = s.instructions_card.draft.text.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(refused) = instructions_refusal(name, trimmed) {
        s.instructions_card.problem = Some(refused);
        return;
    }
    let mut units = 0;
    let text_to_save: String = trimmed.chars().take_while(|ch| {
        units += ch.len_utf16();
        units <= MAX_TEAMMATE_INSTRUCTIONS
    }).collect();
    let result = s
        .data
        .as_ref()
        .ok_or_else(|| format!("They could not be saved. {name}’s instructions are unchanged."))
        .and_then(|store| {
            let team = people::team(store)?;
            let mut entry = team["teammates"]
                .as_array()
                .and_then(|arr| arr.iter().find(|t| t["teammateId"] == teammate_id.as_str()).cloned())
                .ok_or_else(|| "That teammate is not in Locust any more. Nothing was saved.".to_owned())?;
            entry["instructions"] = json!(text_to_save);
            people::save_teammate(store, entry)?;
            Ok(())
        });
    match result {
        Ok(()) => {
            s.instructions_card.saved = true;
            if let Some(store) = &s.data {
                s.instructions_card.saved_edits.insert(painted.clone(), (store.root().to_owned(), text_to_save));
            }
            s.instructions_card.problem = None;
            if let Some(store) = &s.data
                && let Ok(team) = people::team(store)
            {
                s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
                s.people_panel.team = team;
            }
        }
        Err(e) => s.instructions_card.problem = Some(e),
    }
}

#[cfg(test)]
#[path = "instructions_card_port_tests.rs"]
mod tests;

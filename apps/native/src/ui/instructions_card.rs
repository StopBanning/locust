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
    pub(super) key: String,
    pub(super) draft: TextEdit,
    pub(super) problem: Option<String>,
    pub(super) saved: bool,
}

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

/// The active interview instructions block on the latest finished turn, if any.
pub(super) fn active_interview_instructions(s: &State) -> Option<(String, String, String)> {
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() {
        return None;
    }
    let (teammate, conversation) = selected_conversation(s)?;
    if teammate.id == LEDGER_TARGET || teammate.name.trim().is_empty() {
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
    let last_final = items[turn_start..].iter().rev().find_map(|item| match item {
        ledger::Item::Assistant {
            text, r#final: true, ..
        } => Some(text.as_str()),
        _ => None,
    })?;
    let written = instructions_block(last_final)?;
    Some((teammate.id.clone(), teammate.name.clone(), written))
}

pub(super) fn sync_state(s: &mut State) {
    let Some((teammate_id, _, written)) = active_interview_instructions(s) else {
        return;
    };
    let key = format!("{teammate_id}:{written}");
    if s.instructions_card.key != key {
        let current = current_teammate_instructions(s, &teammate_id);
        s.instructions_card.key = key;
        s.instructions_card.draft.replace_text(written.clone());
        s.instructions_card.problem = None;
        s.instructions_card.saved = current
            .as_deref()
            .is_some_and(|c| c.trim() == written.trim());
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
    let (teammate_id, name, written) = active_interview_instructions(s)?;
    let key = format!("{teammate_id}:{written}");
    let l = controls::Look::new(p.dark);
    let current = current_teammate_instructions(s, &teammate_id);
    let state_matches = s.instructions_card.key == key;
    let saved = if state_matches {
        s.instructions_card.saved
    } else {
        current.as_deref().is_some_and(|c| c.trim() == written.trim())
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
                    .font(type_::BODY)
                    .color(l.c("text-muted"))
                    .wrap(),
                ),
        );
    }

    let fallback = TextEdit::new(written.clone());
    let draft = if state_matches { &s.instructions_card.draft } else { &fallback };
    let can_save = !draft.text.trim().is_empty();
    // The later .lc-input and .lc-input:where(textarea) rules override .lc-interview__text's font and line height.
    let input_line = 18.0;
    // InstructionsCard.tsx:42–48 and shell.css:10572–10577,10596–10599,10821–10845.
    let mut body = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(l.t.px("space-3"))
        .child(
            text(format!(
                "{name} wrote its own instructions from your answers. Change anything, then save them: every turn {name} takes is given these."
            ))
            .font(type_::BODY)
            .color(l.c("text-muted"))
            .wrap(),
        )
        .child(
            text_input(draft, l.ty.control.lh(input_line))
                .key("instructions-card-input")
                .label(format!("{name}’s instructions"))
                .w_full()
                .max_w(640.0)
                .h(input_line * 6.0 + 16.0)
                .min_h(120.0)
                .px(11.0)
                .py(7.0)
                .border(1.0, l.c("border-card"))
                .border_layout()
                .radius(l.t.px("radius-button"))
                .fill(l.c("bg-raised"))
                .color(l.c("text-primary"))
                .on_edit(|s: &mut State| {
                    sync_state(s);
                    &mut s.instructions_card.draft
                })
                .on_submit(|s: &mut State, _| {
                    s.instructions_card.draft.insert("\n");
                    s.instructions_card.problem = None;
                    limit_draft(s);
                })
                // Reading the edit slot on blur also calls on_edit. Only a change clears a refusal
                // (InstructionsCard.tsx:45), so Save's message survives that blur.
                .on_input_change(|s: &mut State, _| {
                    s.instructions_card.problem = None;
                    limit_draft(s);
                }),
        );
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
        let save_id = teammate_id;
        let save_name = name.clone();
        save = save.on_press(move |s: &mut State| keep(s, &save_id, &save_name));
    }
    Some(
        diagnostic(&l, false)
            .key("instructions-card")
            .role("group")
            .label(format!("{name}’s instructions from the interview"))
            .child(body.child(row().child(save))),
    )
}

fn limit_draft(s: &mut State) {
    let draft = &mut s.instructions_card.draft;
    let mut units = 0;
    let end = draft.text.char_indices().find_map(|(i, ch)| {
        units += ch.len_utf16();
        (units > MAX_TEAMMATE_INSTRUCTIONS).then_some(i)
    });
    if let Some(end) = end {
        draft.replace_text(draft.text[..end].to_owned());
    }
}

fn keep(s: &mut State, teammate_id: &str, name: &str) {
    // A card rebuilt for another conversation must never save to the previous teammate.
    if !active_interview_instructions(s).is_some_and(|(active, _, _)| active == teammate_id) {
        return;
    }
    sync_state(s);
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
                .and_then(|arr| arr.iter().find(|t| t["teammateId"] == teammate_id).cloned())
                .ok_or_else(|| "That teammate is not in Locust any more. Nothing was saved.".to_owned())?;
            entry["instructions"] = json!(text_to_save);
            people::save_teammate(store, entry)?;
            Ok(())
        });
    match result {
        Ok(()) => {
            s.instructions_card.saved = true;
            s.instructions_card.problem = None;
            if let Some(store) = &s.data
                && let Ok(team) = people::team(store)
            {
                s.people_panel.team = team;
            }
        }
        Err(e) => s.instructions_card.problem = Some(e),
    }
}

#[cfg(test)]
#[path = "instructions_card_port_tests.rs"]
mod tests;

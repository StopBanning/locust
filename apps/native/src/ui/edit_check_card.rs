//! The post-edit check card (`EditCheckCard.tsx`) and the automatic fix turn line (`CheckFixLine.tsx`).

use super::*;
use locust_core::edit_check::{EditCheckOutcome, edit_check_follow_up};

use crate::look::controls::{self, Look, Tone};

/// shell.css .lc-diagnostic: no raised ground, just a 2px rule and an 8px inset
/// and gap. The rule is pinned so it follows long diagnostic output too.
fn diagnostic(l: &Look, key: impl Into<String>, children: El) -> El {
    row().w_full().key(key)
        .pl(2.0 + l.t.px("space-4"))
        .gap(l.t.px("space-4"))
        .items_start()
        .child(row().w(2.0).pin(Some(0.0), Some(0.0), None, Some(0.0))
            .fill(l.c("border-card")).key("edit-check-rule"))
        .child(children)
}

// The note inherits the body’s unitless line height (shell.css:24–31; tokens.css:570).
fn diagnostic_text(l: &Look) -> rune::TextStyle {
    l.ty.body.lh(l.ty.body.size * type_::LEADING)
}

fn command_line(l: &Look, before: &str, command: &str, after: &str, colour: rune::Color) -> El {
    let line = format!("{before}{command}{after}");
    let code = rune::Span::new(before.len(), before.len() + command.len()).mono();
    rune::rich(line, vec![code]).font(diagnostic_text(l)).color(colour).wrap_anywhere().shrink().key("edit-check-words")
}

fn shield(colour: rune::Color) -> El {
    rune::icon(&crate::look::icons::SHIELD, 12.0).color(colour).key("edit-check-shield")
}

pub(super) fn running_card(command: &str, p: &Palette) -> El {
    let l = Look::new(p.dark);
    // EditCheckCard.tsx:56–58: the WorkingSpark leads, and only the command is mono.
    diagnostic(&l, "edit-check-running",
        row().gap(l.t.px("space-4")).items_start().shrink()
            .child(crate::working_spark::working_spark(&l, "edit-check-spark"))
            .child(command_line(&l, "Running the check ", command, " after this turn…", l.c("text-muted"))))
        .role("status")
}

/// The live thread still has the same failed receipt. Rune can deliver the old button's press
/// before the next frame when a new turn arrives or the window switches conversations.
fn is_live_failed_check(s: &State, mission_id: &str, prompt: &str) -> bool {
    if turn_running(s) || s.sending.is_pending() || !s.running_checks.is_empty() {
        return false;
    }
    let Some(pane) = s.ledger.as_ref() else { return false };
    if pane.snapshot.tip != mission_id || pane.loading {
        return false;
    }
    let receipt = pane.items.iter().rev().find(|item| {
        matches!(item, ledger::Item::EditCheck { mission_id: id, .. } if id == mission_id)
    });
    matches!(receipt, Some(ledger::Item::EditCheck {
        command, outcome: EditCheckOutcome::Failed, new_lines, unchanged: false, first, ..
    }) if !new_lines.is_empty() && edit_check_follow_up(command, new_lines, *first) == prompt)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn card(
    mission_id: &str,
    command: &str,
    outcome: EditCheckOutcome,
    new_lines: &[String],
    unchanged: bool,
    first: bool,
    fix: Option<u32>,
    is_tip: bool,
    teammate_name: Option<&str>,
    p: &Palette,
    s: &State,
) -> El {
    let l = Look::new(p.dark);
    let key = format!("edit-check-card-{mission_id}");
    let amber = l.c("amber-text");
    let muted = l.c("text-muted");
    let simple = |after: &str, colour| {
        diagnostic(&l, key.as_str(), row().gap(l.t.px("space-4")).items_start().shrink()
            .child(shield(colour))
            .child(command_line(&l, "The check ", command, after, colour)))
    };
    match outcome {
        EditCheckOutcome::Passed => {
            let after = match fix {
                Some(n) => format!("fix {n}"),
                None => "this turn".into(),
            };
            simple(&format!(" passed after {after}."), muted)
        }
        EditCheckOutcome::TimedOut =>
            simple(" ran past three minutes and was stopped, so it said nothing about this turn.", amber),
        EditCheckOutcome::CouldNotRun => {
            let detail = new_lines.first().map(|line| format!(": {line}")).unwrap_or_default();
            simple(&format!(" could not be run{detail}. Change it in Settings."), amber)
        }
        EditCheckOutcome::Failed if unchanged || new_lines.is_empty() =>
            simple(" still fails after this turn, with nothing new in it.", amber),
        EditCheckOutcome::Failed => {
            let suffix = if first {
                String::new()
            } else {
                format!(
                    " with {} line{} that were not there before",
                    new_lines.len(),
                    if new_lines.len() == 1 { "" } else { "s" }
                )
            };
            let mut body = col().grow(1.0).shrink().gap(l.t.px("space-3")).items_start()
                .child(command_line(&l, "The check ", command, &format!(" failed after this turn{suffix}:"), amber))
                // shell.css .lc-editcheck__lines: pre-wrap and scrolling, not a second box.
                .child(col().w_full().max_h(220.0).scroll(ScrollSpec { stick_bottom: false })
                    .key("edit-check-output")
                    .child(text(new_lines.join("\n")).font(diagnostic_text(&l).mono())
                        .color(l.c("text-secondary")).wrap_anywhere().selectable(true)));
            let can_send = is_tip
                && !turn_running(s)
                && s.flight.is_none()
                && !s.sending.is_pending()
                && s.running_checks.is_empty();
            if can_send {
                let send_label = format!(
                    "Send to {}",
                    teammate_name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or("the teammate")
                );
                let prompt = edit_check_follow_up(command, new_lines, first);
                let mission_id = mission_id.to_owned();
                body = body.child(controls::button(&l, &send_label, Tone::Neutral, false)
                    .key(format!("edit-check-send-{mission_id}"))
                    .on_press_tx(move |s: &mut State, tx| {
                        if !is_live_failed_check(s, &mission_id, &prompt) {
                            return;
                        }
                        s.draft.replace_text(prompt.clone());
                        submit_composer(s, tx, false);
                    }));
            }
            diagnostic(&l, key,
                row().gap(l.t.px("space-4")).items_start().shrink().grow(1.0)
                    .child(shield(amber)).child(body))
                .role("group").label("Check after this turn")
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_fix_line(
    command: &str,
    fix: u32,
    of: u32,
    prompt: &str,
    teammate_name: Option<&str>,
    p: &Palette,
    s: &State,
    key: &str,
) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let to = teammate_name
        .filter(|n| !n.trim().is_empty())
        .map(|n| format!(" to {n}"))
        .unwrap_or_default();
    let said = if fix == 1 {
        format!("{command} failed, so Locust sent it back{to}")
    } else {
        format!("{command} still failed, so Locust sent it back{to} again")
    };
    let open = s.open_check_fix_prompts.contains(key);
    let toggle_key = key.to_owned();
    let mut box_ = col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&crate::look::icons::REFRESH, 12.0).color(l.c("text-muted")))
                .child(text(said).font(l.ty.label).color(l.c("text-muted")).wrap())
                .child(
                    text(format!("· fix {fix} of {of}"))
                        .font(l.ty.mono)
                        .color(l.c("text-muted")),
                ),
        )
        .child(
            row()
                .key(format!("check-fix-toggle-{key}"))
                .on_press(move |s: &mut State| {
                    if s.open_check_fix_prompts.contains(&toggle_key) {
                        s.open_check_fix_prompts.remove(&toggle_key);
                    } else {
                        s.open_check_fix_prompts.insert(toggle_key.clone());
                    }
                })
                .child(
                    text(if open {
                        "▼ What Locust sent"
                    } else {
                        "▶ What Locust sent"
                    })
                    .font(l.ty.label)
                    .color(p.secondary),
                ),
        );
    if open {
        box_ = box_.child(
            col()
                .w_full()
                .padding(8.0)
                .radius(crate::look::shape::EDIT_CHECK_CARD_CHECK_FIX_LINE_CORNER)
                .fill(p.field)
                .child(
                    text(prompt.to_owned())
                        .font(l.ty.mono)
                        .color(p.secondary)
                        .wrap_anywhere()
                        .selectable(true),
                ),
        );
    }
    box_
}

#[cfg(test)]
#[path = "check_fix_words_tests.rs"]
mod check_fix_words_tests;

#[cfg(test)]
#[path = "edit_check_card_port_tests.rs"]
mod edit_check_card_port_tests;

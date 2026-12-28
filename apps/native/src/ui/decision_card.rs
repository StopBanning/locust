//! The ask/decision card (`DecisionCard.tsx` and `missionView.ts` `decisionStanding`).
//! Neutral (never amber) — the run has ended and nothing is pending against the workspace.

use super::*;
use locust_core::protocol_tags::{self, DecisionOption, DecisionRequest};

/// The active decision on the latest turn, if the turn has ended and no user message followed.
pub(super) fn active_decision(
    s: &State,
) -> Option<(Option<String>, &'static str, DecisionRequest)> {
    let decision = current_decision(s)?;
    Some((decision.teammate_name, decision_standing(s), decision.request))
}

/// Only a completed turn can put its conversation in Needs you for a decision
/// (needsYou.ts:154–160). A cancelled or interrupted reply is not an ask.
pub(super) fn waits_for_completed_decision(s: &State) -> bool {
    if s.ledger.as_ref().is_some_and(|pane| {
        let snap = &pane.snapshot;
        snap.failed || snap.interrupted
            || snap.run_end.as_ref().is_some_and(|end| !matches!(end, ledger::RunEnd::Completed))
    }) {
        return false;
    }
    current_decision(s).is_some()
}

/// The identity captured by a drawn button. The same words may appear in another thread or on a later turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DecisionSource {
    teammate_id: String,
    conversation_id: Option<String>,
    tip: Option<String>,
    turn_start: usize,
}

struct CurrentDecision {
    source: DecisionSource,
    teammate_name: Option<String>,
    request: DecisionRequest,
}

fn current_decision(s: &State) -> Option<CurrentDecision> {
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() || s.pending_approvals.first().is_some()
    {
        return None;
    }
    let (teammate, conversation) = selected_conversation(s)?;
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

    let turn_start = items
        .iter()
        .rposition(|item| matches!(item, ledger::Item::User(_)))
        .map(|i| i + 1)
        .unwrap_or(0);
    // Real ledgers project this from the latest mission before the thread folds its
    // messages. The fallback only serves conversations without a ledger projection.
    let request = match s.ledger.as_ref().and_then(|pane| pane.snapshot.tip_decision.as_ref()) {
        Some(question) => question.clone()?,
        None => locust_core::thread_view::ended_question(&items[turn_start..], false, true)?,
    };
    let teammate_name = if teammate.id == LEDGER_TARGET || teammate.name.trim().is_empty() {
        None
    } else {
        Some(teammate.name.clone())
    };
    let source = DecisionSource {
        teammate_id: teammate.id.clone(),
        conversation_id: conversation.conversation_id.clone(),
        tip: s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()),
        turn_start,
    };
    Some(CurrentDecision { source, teammate_name, request })
}

/// What may honestly be said about the workspace (`missionView.ts` `decisionStanding`).
pub(super) fn decision_standing(s: &State) -> &'static str {
    let Some(pane) = &s.ledger else {
        return locust_core::decision_standing::decision_standing(None, &[]);
    };
    let sandbox = pane.snapshot.turn_metas.last().map(|m| m.sandbox.as_str());
    let events = pane.worker.iter().flat_map(|worker| worker.last_inspectable_events());
    locust_core::decision_standing::decision_standing(sandbox, events)
}

/// A choice sent from a decision card, until its send lands: which card was pressed (App.tsx:10700, the `missionId`
/// the press captures before it starts), and the send it became, by its flight's teammate, conversation and tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DecisionPress {
    pub(super) card: DecisionSource,
    pub(super) sent_as: (String, Option<String>, Option<String>),
}

/// The flight a send is known by while it is in the air: whose, which conversation, from which tip.
pub(super) fn flight_identity(s: &State) -> Option<(String, Option<String>, Option<String>)> {
    s.flight.as_ref().map(|f| (f.teammate_id.clone(), f.conversation_id.clone(), f.after_tip.clone()))
}

fn answer_decision(s: &mut State, option: &DecisionOption, tx: &mut Tx) {
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() || s.pending_approvals.first().is_some()
    {
        return;
    }
    // A press clears the last refusal before it starts (App.tsx:10701-10702 `setAnswerRefusal(undefined)`,
    // `cardRefusal.current = undefined`).
    s.decision_refusal = None;
    let card = current_decision(s).map(|d| d.source);
    let reply = protocol_tags::decision_reply(option);
    s.draft.replace_text(reply);
    submit_composer(s, tx, false);
    // Only a send that went is the card's to answer for (its flight stays up until the window polls its result); one
    // the composer held never left.
    if let (Some(card), Some(sent_as)) = (card, flight_identity(s)) {
        s.decision_press = Some(DecisionPress { card, sent_as });
    }
}

/// The card's refusal, said on the card that was pressed and no other (App.tsx:10704 `setAnswerRefusal({ missionId,
/// message })`, shown where `answerRefusal.missionId === liveRun.restoredMission?.missionId`).
pub(super) fn refused_on(s: &mut State, press: DecisionPress, error: &str) {
    s.decision_refusal = Some((press.card, format!("Not sent: {error} Choose again once it finishes there.")));
}

/// Number keys `1`..`9` choose an option when no text field or modal holds the keyboard.
pub(super) fn handle_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let Key::Text(ref txt) = event.key else {
        return false;
    };
    let mut chars = txt.chars();
    let Some(ch) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }
    let digit = ('1'..='9').contains(&ch);
    if s.draft.focused
        || s.find_query.focused
        || s.palette_query.focused
        || crate::approval_card::typing_reason(s)
        || s.sidebar_query.focused
        || s.rename_id.is_some()
        || s.palette_open
        || s.find_open
        || crate::pages::is(s, crate::pages::Page::Settings)
        || crate::pages::is(s, crate::pages::Page::Team)
        || s.usage_panel.open
        || s.keyboard_sheet.open
        || s.save_record.open
        || s.import_dialog.open
        || s.home.splash_open
        || crate::pages::is(s, crate::pages::Page::Boot)
        || crate::pages::is(s, crate::pages::Page::Board)
        || crate::pages::is(s, crate::pages::Page::Home)
        || s.pending_approvals.first().is_some()
    {
        return false;
    }
    let Some((_, _, request)) = active_decision(s) else {
        return false;
    };
    if !digit {
        // A typed letter goes to the chat box (DecisionCard.tsx): the person is replying in their own words, which
        // the card says they may.
        if ch == ' ' || ch.is_control() || (tx.focused().is_some() && !tx.focus_within("decision-card")) {
            return false;
        }
        s.draft.focused = true;
        s.draft.insert(&ch.to_string());
        tx.focus_key("composer");
        return true;
    }
    let idx = (ch as u8 - b'1') as usize;
    let Some(option) = request.options.get(idx) else {
        return false;
    };
    answer_decision(s, option, tx);
    true
}

fn answer_drawn_choice(s: &mut State, drawn: &CurrentDecision, index: usize, tx: &mut Tx) {
    // Electron answers the completed mission that drew the card (App.tsx:10629–10638). Rune can still deliver a
    // release from that old element after the selection, latest turn or pending request changes.
    let Some(current) = current_decision(s) else { return };
    if current.source != drawn.source || current.request != drawn.request {
        return;
    }
    answer_decision(s, &current.request.options[index], tx);
}

pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let decision = std::sync::Arc::new(current_decision(s)?);
    let refusal = s.decision_refusal.as_ref().filter(|(card, _)| *card == decision.source).map(|(_, line)| line.clone());
    let standing = decision_standing(s);
    let l = crate::look::controls::Look::of(p);
    // The card grows with the reply (shell.css `.lc-decision__*`): the question and notes at `--lc-text-ask`, the labels
    // at `--lc-text-said`, the foot at `--lc-text-ask-foot`.
    let sizes = locust_core::workspace_settings::ask_sizes(&s.settings_panel.settings.reply_size);
    let title = decision_title(decision.teammate_name.as_deref());

    // shell.css:1697–1711, 9461–9466 line the two up on a baseline, which leaves the smaller words low: here they
    // share a centre, in a row as tall as Electron's, so the question and its choices stay where Electron has them.
    let card_gap = l.t.px("space-4");
    let title_font = rune::TextStyle { weight: 600.0, ..decision_text(l.t.px("text-body")) };
    let standing_font = decision_text(l.t.px("text-mono-caption")).mono();
    // The title is a flex row there, so its baseline is its first item's: the bottom edge of the 13-point icon.
    let head_h = {
        let (under_icon, b) = ((title_font.line_px() - 13.0) / 2.0, rune::text::line_descent(standing_font));
        (title_font.line_px() - under_icon).max(standing_font.line_px() - b) + under_icon.max(b)
    };
    let head = row()
        .key("decision-head")
        .w_full()
        .gap(card_gap)
        .justify_between()
        .center_y()
        .min_h(head_h)
        .flex_wrap()
        .child(
            row()
                .key("decision-title-group")
                .gap(l.t.px("space-3"))
                .center_y()
                .min_w(0.0)
                .child(rune::icon(&crate::look::icons::DIFF, 13.0).color(l.c("text-primary")).a11y_hidden())
                .child(text(title).font(title_font)
                    .color(l.c("text-primary")).wrap().shrink()),
        )
        .child(text(standing).font(standing_font)
            .color(l.c("text-muted")).wrap_anywhere().shrink());

    let mut options_col = col().key("decision-options").w_full().gap(l.t.px("space-3"));
    for (index, option) in decision.request.options.iter().enumerate() {
        let drawn = decision.clone();
        let number = (index + 1).to_string();
        let mut body = col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(option.label.clone())
                .font(rune::TextStyle { weight: 600.0, ..decision_text(sizes.said) })
                .color(l.c("text-primary")).wrap());
        if let Some(note) = &option.note {
            body = body.child(text(note.clone()).font(decision_text(sizes.ask)).color(l.c("text-muted")).wrap());
        }
        // shell.css:1740–1796. The key and the body line up on their first line; the note starts under the label.
        let mut btn = if index < 9 {
            let key_size = l.t.px("text-mono-label");
            let badge = row()
                .key(format!("decision-key-{number}"))
                .min_w(18.0)
                .h(18.0)
                .px(4.0)
                .center()
                .self_start()
                .mt(((decision_text(sizes.said).line_px() - 19.0) / 2.0).max(0.0))
                .radius(crate::look::shape::DECISION_CARD_CARD_CORNER)
                .fill(l.c("bg-window"))
                .border_sides([1.0, 1.0, 2.0, 1.0], l.c("border-control"))
                .border_layout()
                .a11y_hidden()
                .child(text(number.clone()).font(decision_text(key_size).mono().lh(key_size))
                    .color(l.c("text-secondary")));
            row().gap(card_gap).items_start().child(badge).shortcut_hint(number)
        } else {
            col().gap(2.0).items_start()
        };
        btn = btn
            .key(format!("decision-option-{}", index + 1))
            .w_full()
            .px(l.t.px("space-5"))
            .py(card_gap)
            .radius(l.t.px("radius-control"))
            .border(1.0, l.c("border-card"))
            .border_layout()
            .hover(l.c("chip-bg"))
            .hover_border(l.c("hover-border"))
            .focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .role("button")
            .label(option.label.clone())
            .child(body)
            .on_press_tx(move |s: &mut State, tx: &mut Tx| answer_drawn_choice(s, &drawn, index, tx));
        options_col = options_col.child(btn);
    }

    // `.lc-decision`: raised as a pending card is (bg-pending, shadow-pending), never amber — the run has ended and
    // nothing is waiting against the folder.
    let mut card = col()
        .key("decision-card")
        .w_full()
        .gap(card_gap)
        .padding(l.t.px("space-5"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-pending"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .role("group")
        .label("A decision is needed to continue")
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        // DecisionCard.tsx:56–63: the card takes an empty composer, never option one.
        .focus_on_change_if_idle(format!("{:?}", decision.source), "composer");
    for shadow in l.t.shadows("shadow-pending") {
        card = card.box_shadow(shadow);
    }
    let card = card
            .child(head)
            .child(
                text(decision.request.question.clone())
                    .key("decision-question")
                    .font(decision_text(sizes.ask))
                    .color(l.c("text-secondary"))
                    .w_full()
                    .pretty_lines(),
            )
            .child(options_col)
            .child(
                text("Or reply below — you are not limited to these")
                    .key("decision-foot")
                    .font(decision_text(sizes.ask_foot).mono().tracking(sizes.ask_foot * 0.04))
                    .wrap()
                    .color(l.c("text-muted")),
            );
    // DecisionCard.tsx:143-147: after the foot, `.lc-resume__refusal` (shell.css:1665: no margin, `--lc-red-text`,
    // `--lc-text-description`), role alert. The options stay pressable: only a running turn disables them.
    Some(match refusal {
        Some(line) => card.child(
            text(line)
                .key("decision-refusal")
                .font(decision_text(l.t.px("text-description")))
                .color(l.c("red-text"))
                .w_full()
                .wrap()
                .role("alert"),
        ),
        None => card,
    })
}

fn decision_text(size: f32) -> rune::TextStyle {
    // shell.css:24–29: the card inherits the UI face and the body line height, not the reply prose face.
    type_::said(size)
}

fn decision_title(teammate_name: Option<&str>) -> String {
    match teammate_name {
        Some(name) => format!("{name} needs a decision to continue"),
        None => "A decision is needed to continue".into(),
    }
}

#[cfg(test)]
#[path = "decision_number_tests.rs"]
mod decision_number_tests;

#[cfg(test)]
#[path = "decision_card_reply_size_tests.rs"]
mod decision_card_reply_size_tests;

#[cfg(test)]
#[path = "held_conversation_tests.rs"]
mod held_conversation_tests;

#[cfg(test)]
mod renderer_tests {
    use super::*;
    // case: says a decision is needed, and no word for the machinery, when nobody asked by name
    #[test]
    fn says_a_decision_is_needed_and_no_word_for_the_machinery_when_nobody_asked_by_name() {
        let title = decision_title(None);
        assert_eq!(title, "A decision is needed to continue");
        assert!(!title.contains("runtime"));
    }
    // case: names the teammate who asked
    #[test]
    fn names_the_teammate_who_asked() {
        assert_eq!(decision_title(Some("Wren")), "Wren needs a decision to continue");
    }
}

#[cfg(test)]
#[path = "decision_card_port_tests.rs"]
mod decision_card_port_tests;

#[cfg(test)]
#[path = "decision_from_record_tests.rs"]
mod decision_from_record_tests;

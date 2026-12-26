//! A question the runtime asked, answered (Electron `ApprovalCard.tsx` QuestionCard): each question with its options
//! as choices, a field where it takes words of the person's own (no options, or `isOther`; masked when secret), and
//! Send answer once every question has an answer. It goes back as answers keyed by question id, a chosen option by
//! its label, never as an approval: a question has no session grant, so there is no Always.

use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Answers {
    pub chosen: HashMap<String, String>,
    pub typed: HashMap<String, TextEdit>,
}

/// A number key on the card (questionKeys.ts, 0.801): 1 to 9 choose that option of the question the focus is in, else
/// of the first still without a choice. Not while a field takes the typing, nor with Ctrl, Alt or Cmd held.
pub(super) fn handle_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // ApprovalCard.tsx:57–72 gives number keys only to the first rendered question form.
    let Some(card) = crate::approval_card::active_approvals(s).find(|card| !card.questions.is_empty() && card.answer_in.is_none())
        .filter(|card| !s.approval_replies.contains_key(&card.approval_id)) else { return false };
    let Key::Text(ref key) = event.key else { return false };
    let modified = event.mods.cmd || event.mods.ctrl || event.mods.alt;
    let typing = s.draft.focused || crate::approval_card::typing_reason(s)
        || crate::approval_card::active_approvals(s).any(|card| {
            s.approval_forms.get(&card.approval_id).is_some_and(|form| form.answers.typed.values().any(|field| field.focused))
        });
    let id = card.approval_id.clone();
    let blank = Answers::default();
    let inputs = s.approval_forms.get(&id).map_or(&blank, |form| &form.answers);
    let questions: Vec<_> = card
        .questions
        .iter()
        .map(|q| locust_core::question_keys::NumberKeyQuestion { id: &q.id, options: q.options.iter().map(|o| o.label.as_str()).collect() })
        .collect();
    // ApprovalCard.tsx:80: the focused question comes from the actual control,
    // and only an element inside this card can name it.
    let focused = tx.focused().filter(|_| tx.focus_within(&format!("approval-{id}")))
        .and_then(|key| questions.iter().find(|q| key.starts_with(&format!("question-{}-option-", q.id))))
        .map(|q| q.id);
    let answer = locust_core::question_keys::number_key_answer(key, modified, typing, &questions, &inputs.chosen, focused);
    let Some((question, label)) = answer else { return false };
    let mut chosen = inputs.chosen.clone();
    chosen.insert(question.clone(), label.clone());
    let next = questions.iter().find(|q| !q.options.is_empty() && !chosen.contains_key(q.id))
        .map(|q| format!("question-{}-option-0", q.id))
        .unwrap_or_else(|| "send-answers".into());
    let scope = format!("approval-{id}");
    s.approval_forms.entry(id).or_default().answers.chosen.insert(question, label);
    // ApprovalCard.tsx:86–91: the next unanswered option, otherwise Send.
    tx.focus_key_within(scope, next);
    // No CSS transition for the chosen background or edge (18936–18940).
    tx.instant();
    true
}

#[derive(Clone)]
enum Target {
    Main { mission: String, approval_id: String },
    Side { mission: String, approval_id: String },
}

impl Target {
    fn busy(&self, s: &State) -> bool {
        match self {
            Self::Main { approval_id, .. } => s.approval_replies.contains_key(approval_id),
            Self::Side { mission, approval_id } => crate::side_chat::reply_pending(s, mission, approval_id),
        }
    }

    fn current<'s>(&self, s: &'s State) -> Option<&'s approval::Request> {
        match self {
            Self::Main { mission, approval_id } => crate::approval_card::active_for(s, approval_id, mission),
            Self::Side { mission, approval_id } => crate::side_chat::live_question(s, mission, approval_id),
        }
    }

    fn inputs<'s>(&self, s: &'s State) -> Option<&'s Answers> {
        match self {
            Self::Main { approval_id, .. } => s.approval_forms.get(approval_id).map(|form| &form.answers),
            Self::Side { mission, approval_id } => s.side_question_answers.get(&(mission.clone(), approval_id.clone())),
        }
    }

    fn inputs_mut<'s>(&self, s: &'s mut State) -> &'s mut Answers {
        match self {
            Self::Main { approval_id, .. } => {
                &mut s.approval_forms.entry(approval_id.clone()).or_default().answers
            }
            Self::Side { mission, approval_id } => {
                s.side_question_answers.entry((mission.clone(), approval_id.clone())).or_default()
            }
        }
    }
}

fn answers_for(inputs: &Answers, question: &approval::Question) -> Vec<String> {
    let mut values = Vec::new();
    if let Some(pick) = inputs.chosen.get(&question.id) {
        values.push(pick.clone());
    }
    let free = inputs.typed.get(&question.id).map(|t| t.text.trim().to_owned()).unwrap_or_default();
    if !free.is_empty() {
        values.push(free);
    }
    values
}

fn send(s: &mut State, target: &Target) {
    let Some(card) = target.current(s).cloned().filter(|card| !card.questions.is_empty() && card.answer_in.is_none())
    else {
        return;
    };
    let Some(inputs) = target.inputs(s) else { return };
    let answers: Vec<_> = card.questions.iter().map(|q| (q.id.clone(), answers_for(inputs, q))).collect();
    if answers.iter().any(|(_, values)| values.is_empty()) {
        return;
    }
    answer_to(s, target, &card, answers);
}

/// Skip, where the runtime takes one: every question left alone, and the runtime is told it was skipped.
fn skip(s: &mut State, target: &Target) {
    let Some(card) = target
        .current(s)
        .cloned()
        .filter(|card| card.skippable && !card.questions.is_empty() && card.answer_in.is_none())
    else {
        return;
    };
    let answers = card.questions.iter().map(|q| (q.id.clone(), Vec::new())).collect();
    answer_to(s, target, &card, answers);
}

fn answer_to(s: &mut State, target: &Target, card: &approval::Request, answers: Vec<(String, Vec<String>)>) {
    match target {
        Target::Main { .. } => crate::approval_card::reply(s, &card.approval_id, move |id| locust_core::engine_api::api().answer(&id, answers)),
        Target::Side { .. } => crate::side_chat::answer_question(s, card, answers),
    }
}

/// The card's questions and Send, in place of Approve and Deny.
pub(super) fn questions(s: &State, card: &approval::Request, p: &Palette) -> El {
    question_fields(s, card, p, Target::Main { mission: card.mission_id.clone(), approval_id: card.approval_id.clone() })
}

pub(super) fn side_questions(s: &State, card: &approval::Request, p: &Palette) -> El {
    question_fields(
        s,
        card,
        p,
        Target::Side { mission: card.mission_id.clone(), approval_id: card.approval_id.clone() },
    )
}

fn question_fields(s: &State, card: &approval::Request, p: &Palette, target: Target) -> El {
    if let Some(place) = &card.answer_in {
        return answered_elsewhere(card, place, p);
    }
    let l = crate::look::controls::Look::of(p);
    let blank = Answers::default();
    let inputs = target.inputs(s).unwrap_or(&blank);
    let busy = target.busy(s);
    let first = !busy && matches!(target, Target::Main { .. })
        && crate::approval_card::active_approvals(s)
            .find(|card| !card.questions.is_empty() && card.answer_in.is_none())
            .is_some_and(|first| first.approval_id == card.approval_id);
    let initial_question = card.questions.iter().find(|q| !q.options.is_empty()).map(|q| q.id.as_str());
    let mut out = col().w_full().gap(12.0).key("questions");
    for question in &card.questions {
        let mut block = col().w_full().gap(6.0).key(format!("question-{}", question.id));
        if let Some(header) = question.header.as_ref().filter(|h| !h.is_empty()) {
            block = block.child(text(header.clone()).font(type_::GROUP_LABEL).color(p.secondary));
        }
        block = block.child(text(question.question.clone()).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(p.text).w_full().pretty_lines());
        if !question.options.is_empty() {
            let mut options = col().w_full().gap(4.0).role("radiogroup").label(question.question.clone());
            for (index, option) in question.options.iter().enumerate() {
                let on = inputs.chosen.get(&question.id) == Some(&option.label);
                let (qid, label) = (question.id.clone(), option.label.clone());
                let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(text(option.label.clone())
                    .font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                    .color(if on { p.text } else { p.secondary }).group_color(p.text).wrap());
                if let Some(desc) = option.description.as_ref().filter(|d| !d.is_empty()) {
                    words = words.child(text(desc.clone()).font(type_::BODY).color(p.muted).pretty_lines());
                }
                let pick = target.clone();
                // ApprovalCard.tsx:120–137 and shell.css:18918–18974: a numbered
                // option has a key on the label's baseline; the rest are a column.
                let mut line = (if index < 9 { row().items_baseline().gap(8.0) } else { col().gap(2.0) })
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .radius(l.t.px("radius-control"))
                    .border(1.0, l.c(if on { "green" } else { "border-control" })).border_layout()
                    .fill(l.c(if on { "green-tint" } else { "bg-raised-2" }))
                    .focus_ring(2.0, 2.0, l.c("green"))
                    .hover_group()
                    .hover_border(l.c(if on { "green" } else { "border-strong" }))
                    .key(format!("question-{}-option-{index}", question.id))
                    .role("radio")
                    .checked(on)
                    .focusable(!busy)
                    .disabled(busy)
                    .label(option.label.clone())
                    .on_press_tx(move |s: &mut State, tx| {
                        if pick.current(s).is_some() && !pick.busy(s) {
                            let inputs = pick.inputs_mut(s);
                            inputs.chosen.insert(qid.clone(), label.clone());
                            // shell.css:18918–18940 has no transition for these choices.
                            tx.instant();
                        }
                    });
                // ApprovalCard.tsx:61–68: only the first visible question form takes
                // an idle/empty message box, and only on its initial availability.
                if first && index == 0 && initial_question == Some(question.id.as_str()) {
                    line = line.focus_on_change_if_idle(card.approval_id.clone(), "composer");
                }
                if index < 9 {
                    // shell.css:1799–1815,18966–18968.
                    let number = (index + 1).to_string();
                    line = line.child(row().min_w(18.0).h(18.0).px(4.0).center()
                        .key(format!("question-{}-key-{index}", question.id))
                        .radius(crate::look::shape::DECISION_CARD_CARD_CORNER)
                        .fill(l.c("bg-window")).border_sides([1.0, 1.0, 2.0, 1.0], l.c("border-control"))
                        .border_layout().a11y_hidden()
                        .child(text(number.clone()).font(type_::REPLY_CODE_BADGE.tracking(0.0).lh(type_::REPLY_CODE_BADGE.size))
                            .color(if on { p.text } else { p.secondary }).group_color(p.text)))
                        .shortcut_hint(number);
                }
                line = line.child(words);
                options = options.child(line);
            }
            block = block.child(options);
        }
        // Words of the person's own where the question takes them; a secret answer is never shown.
        if question.options.is_empty() || question.is_other {
            let empty = TextEdit::default();
            let typed = inputs.typed.get(&question.id).unwrap_or(&empty);
            let qid = question.id.clone();
            let edit = target.clone();
            let mut field = text_input(typed, type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                .key(format!("question-{}-free", question.id))
                .single_line()
                .disabled(busy)
                .label(if question.options.is_empty() { question.question.clone() } else { "Something else".into() })
                .placeholder(if question.options.is_empty() { "Your answer" } else { "Something else\u{2026}" }, p.muted)
                .w_full()
                .h(type_::BODY_INHERITED.size * type_::LEADING + 14.0)
                .px(8.0).py(6.0)
                .radius(l.t.px("radius-control"))
                .fill(l.c("bg-field")).color(p.text)
                .border(1.0,l.c("border-control")).border_layout()
                .focus_ring(2.0, 2.0, l.c("green"))
                .on_edit(move |s: &mut State| edit.inputs_mut(s).typed.entry(qid.clone()).or_default());
            if question.is_secret {
                field = field.secure();
            }
            block = block.child(field);
        }
        out = out.child(block);
    }
    let ready = card.questions.iter().all(|q| !answers_for(inputs, q).is_empty());
    let label = if card.questions.len() > 1 { "Send answers" } else { "Send answer" };
    let submit = target.clone();
    let enter = target.clone();
    let mut buttons = row().gap(8.0).child(
        crate::look::controls::primary_button(&l, label, busy || !ready)
            .key("send-answers")
            .on_press(move |s| send(s, &submit))
            .on_key(move |s: &mut State, event, tx| {
                // ApprovalCard.tsx:86: Enter sends only after focus has reached Send.
                if event.key != Key::Enter || event.mods != Default::default() { return false; }
                if !tx.key_repeat() { send(s, &enter); }
                true
            }),
    );
    if card.skippable {
        buttons = buttons.child(
            crate::look::controls::ghost_button(&l, "Skip")
                .key("skip-answers").disabled(busy)
                .role("button")
                .on_press(move |s| skip(s, &target)),
        );
    }
    out = out.child(buttons);
    out.child(
        text(if card.skippable {
            "This goes back to the runtime as your answer. Skip tells it you would rather not say."
        } else {
            "This goes back to the runtime as your answer. Stop the run below if you would rather not answer."
        })
            .font(type_::BODY)
            .color(p.muted)
            .w_full()
            .wrap(),
    )
}

/// A question Locust can show but not answer (QuestionElsewhere): the runtime takes the answer in its own window. No
/// buttons -- a button here would claim an answer can go somewhere it cannot.
pub(super) fn read_only_questions(card:&approval::Request,p:&Palette)->El {
    let mut out = col().w_full().gap(10.0).key("questions-elsewhere");
    for question in &card.questions {
        let mut block = col().w_full().gap(4.0).child(text(question.question.clone()).font(type_::BODY).color(p.text).w_full().wrap());
        for option in &question.options {
            block = block.child(text(format!("\u{2022} {}", option.label)).font(type_::LABEL).color(p.secondary).w_full().wrap());
        }
        out = out.child(block);
    }
    out
}
fn answered_elsewhere(card: &approval::Request, place: &str, p: &Palette) -> El {
    read_only_questions(card,p).child(
        text(format!("Answer it in {place}\u{2019}s own window. Locust carries on as soon as {place} has your answer."))
            .key("questions-answer-in")
            .font(type_::LABEL)
            .color(p.muted)
            .w_full()
            .wrap(),
    )
}

#[cfg(test)]
#[path = "question_card_keys_tests.rs"]
mod keys_tests;

#[cfg(test)]
#[path = "question_card_antigravity_tests.rs"]
mod antigravity_tests;

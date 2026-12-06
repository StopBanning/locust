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
    /// The question whose option was pressed last: where the card's focus is, so a number key answers it again.
    pub focused: Option<String>,
}

/// A number key on the card (questionKeys.ts, 0.801): 1 to 9 choose that option of the question the focus is in, else
/// of the first still without a choice. Not while a field takes the typing, nor with Ctrl, Alt or Cmd held.
pub(super) fn handle_key(s: &mut State, event: &KeyEvent) -> bool {
    // Not on a card answered elsewhere: it has nothing to choose.
    let Some(card) = crate::approval_card::active_approval(s).filter(|card| !card.questions.is_empty() && card.answer_in.is_none()) else { return false };
    let Key::Text(ref key) = event.key else { return false };
    let modified = event.mods.cmd || event.mods.ctrl || event.mods.alt;
    let typing = s.draft.focused || s.approval_reason.focused || s.question_answers.typed.values().any(|field| field.focused);
    let questions: Vec<_> = card
        .questions
        .iter()
        .map(|q| locust_core::question_keys::NumberKeyQuestion { id: &q.id, options: q.options.iter().map(|o| o.label.as_str()).collect() })
        .collect();
    let answer = locust_core::question_keys::number_key_answer(key, modified, typing, &questions, &s.question_answers.chosen, s.question_answers.focused.as_deref());
    let Some((question, label)) = answer else { return false };
    s.question_answers.chosen.insert(question.clone(), label);
    s.question_answers.focused = Some(question);
    true
}

#[derive(Clone)]
enum Target {
    Main,
    Side { mission: String, approval_id: String },
}

impl Target {
    fn current<'s>(&self, s: &'s State) -> Option<&'s approval::Request> {
        match self {
            Self::Main => crate::approval_card::active_approval(s),
            Self::Side { mission, approval_id } => crate::side_chat::live_question(s, mission, approval_id),
        }
    }

    fn inputs<'s>(&self, s: &'s State) -> Option<&'s Answers> {
        match self {
            Self::Main => Some(&s.question_answers),
            Self::Side { mission, approval_id } => s.side_question_answers.get(&(mission.clone(), approval_id.clone())),
        }
    }

    fn inputs_mut<'s>(&self, s: &'s mut State) -> &'s mut Answers {
        match self {
            Self::Main => &mut s.question_answers,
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
        Target::Main => answer(s, card, answers),
        Target::Side { .. } => crate::side_chat::answer_question(s, card, answers),
    }
}

fn answer(s: &mut State, card: &approval::Request, answers: Vec<(String, Vec<String>)>) {
    match locust_core::engine_api::api().answer(&card.approval_id, answers) {
        Ok(()) => {
            s.pending_approval = None;
            s.approval_notice = None;
            s.question_answers = Answers::default();
            s.status = "Working…".into();
            s.status_tone = StatusTone::Green;
        }
        Err(words) => {
            s.pending_approval = None;
            s.approval_notice = Some(words.clone());
            s.status = words;
            s.status_tone = StatusTone::Amber;
        }
    }
}

/// The card's questions and Send, in place of Approve and Deny.
pub(super) fn questions(s: &State, card: &approval::Request, p: &Palette) -> El {
    question_fields(s, card, p, Target::Main)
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
    let l = crate::look::controls::Look::new(p.dark);
    let blank = Answers::default();
    let inputs = target.inputs(s).unwrap_or(&blank);
    let mut out = col().w_full().gap(10.0).key("questions");
    for question in &card.questions {
        let mut block = col().w_full().gap(6.0).key(format!("question-{}", question.id));
        if let Some(header) = question.header.as_ref().filter(|h| !h.is_empty()) {
            block = block.child(text(header.clone()).font(type_::LABEL.mono()).color(p.muted));
        }
        block = block.child(text(question.question.clone()).font(type_::BODY).color(p.text).w_full().wrap());
        if !question.options.is_empty() {
            let mut options = col().w_full().gap(4.0).role("radiogroup").label(question.question.clone());
            for (index, option) in question.options.iter().enumerate() {
                let on = inputs.chosen.get(&question.id) == Some(&option.label);
                let (qid, label) = (question.id.clone(), option.label.clone());
                let mut words = col().grow(1.0).gap(2.0).child(text(option.label.clone()).font(type_::LABEL).color(p.text).wrap());
                if let Some(desc) = option.description.as_ref().filter(|d| !d.is_empty()) {
                    words = words.child(text(desc.clone()).font(type_::LABEL).color(p.secondary).wrap());
                }
                let pick = target.clone();
                let mut line = row()
                    .w_full()
                    .gap(8.0)
                    .px(8.0)
                    .py(6.0)
                    .radius(crate::look::shape::QUESTION_CARD_QUESTION_FIELDS_LINE)
                    .border(1.0, if on { p.amber } else { p.hairline })
                    .key(format!("question-{}-option-{index}", question.id))
                    .role("radio")
                    .label(option.label.clone())
                    .on_press(move |s: &mut State| {
                        if matches!(pick, Target::Main) || pick.current(s).is_some() {
                            let inputs = pick.inputs_mut(s);
                            inputs.chosen.insert(qid.clone(), label.clone());
                            inputs.focused = Some(qid.clone());
                        }
                    });
                if index < 9 {
                    line = line.child(text(format!("{}", index + 1)).font(type_::LABEL.mono()).color(p.muted));
                }
                line = line.child(words);
                if on {
                    line = line.fill(p.selected);
                }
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
            let mut field = text_input(typed, type_::BODY)
                .key(format!("question-{}-free", question.id))
                .single_line()
                .label(if question.options.is_empty() { question.question.clone() } else { "Something else".into() })
                .placeholder(if question.options.is_empty() { "Your answer" } else { "Something else\u{2026}" }, p.muted)
                .w_full()
                .h(34.0)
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
    let mut buttons = row().gap(8.0).child(
        crate::look::controls::primary_button(&l, label, !ready)
            .key("send-answers")
            .on_press(move |s| send(s, &submit)),
    );
    if card.skippable {
        buttons = buttons.child(
            crate::look::controls::ghost_button(&l, "Skip")
                .key("skip-answers")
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
            .font(type_::LABEL)
            .color(p.muted)
            .w_full()
            .wrap(),
    )
}

/// A question Locust can show but not answer (QuestionElsewhere): the runtime takes the answer in its own window. No
/// buttons -- a button here would claim an answer can go somewhere it cannot.
fn answered_elsewhere(card: &approval::Request, place: &str, p: &Palette) -> El {
    let mut out = col().w_full().gap(10.0).key("questions-elsewhere");
    for question in &card.questions {
        let mut block = col().w_full().gap(4.0).child(text(question.question.clone()).font(type_::BODY).color(p.text).w_full().wrap());
        for option in &question.options {
            block = block.child(text(format!("\u{2022} {}", option.label)).font(type_::LABEL).color(p.secondary).w_full().wrap());
        }
        out = out.child(block);
    }
    out.child(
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

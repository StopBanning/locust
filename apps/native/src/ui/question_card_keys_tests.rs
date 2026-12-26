//! a-question-is-answered-by-number.test.ts in the window: a number key on a runtime's question card chooses that
//! option, pressed through the window's own key handler (the rule's cases are in core `question_keys_tests.rs`).
use super::*;
use locust_core::approval::{Kind, Question, QuestionOption, Request};
use rune::{Env, Runtime};

fn question(id: &str, options: &[&str], is_other: bool) -> Question {
    Question {
        id: id.into(),
        header: None,
        question: format!("Question {id}?"),
        options: options.iter().map(|o| QuestionOption { label: (*o).into(), description: None }).collect(),
        is_other,
        is_secret: false,
    }
}
fn card() -> Request {
    Request {
        approval_id: "ap_q".into(),
        mission_id: "mission_q".into(),
        runtime: "codex".into(),
        kind: Kind::Question,
        summary: "A question".into(),
        detail: String::new(),
        cwd: None,
        requested_at: "2026-11-19T22:00:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: vec![question("q1", &["Postgres", "SQLite", "Keep the JSON file"], true), question("q2", &["Yes", "No"], false)],
    }
}
fn window() -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.pending_approvals = vec![card()];
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 2000.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt
}
fn press(rt: &mut Runtime<State>, key: &str) -> bool {
    let before = (chosen(rt, "q1"), chosen(rt, "q2"));
    rt.key(KeyEvent::from(Key::Text(key.into())));
    rt.frame(0.016);
    before != (chosen(rt, "q1"), chosen(rt, "q2"))
}
fn chosen(rt: &Runtime<State>, q: &str) -> Option<String> {
    rt.state.approval_forms.get(&rt.state.pending_approvals[0].approval_id).and_then(|form| form.answers.chosen.get(q)).cloned()
}

#[test]
fn a_number_chooses_that_option_of_the_first_question_still_without_one_then_the_next() {
    let mut rt = window();
    assert!(press(&mut rt, "2"));
    assert_eq!(chosen(&rt, "q1").as_deref(), Some("SQLite"));
    // ApprovalCard.tsx:86–91: "The next question still unanswered, else Send:
    // Enter then does what the card is for." The first answer is not changed.
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("question-q2-option-0")));
    assert!(press(&mut rt, "2"));
    assert_eq!(chosen(&rt, "q1").as_deref(), Some("SQLite"));
    assert_eq!(chosen(&rt, "q2").as_deref(), Some("No"));
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("send-answers")));
}

#[test]
fn with_no_focus_on_the_card_a_number_goes_to_the_first_question_still_unanswered() {
    let mut rt = window();
    rt.update(|s, tx| {
        s.approval_forms.entry(s.pending_approvals[0].approval_id.clone()).or_default().answers.chosen.insert("q1".into(), "Postgres".into());
        tx.blur();
    });
    rt.frame(0.016);
    assert!(!rt.has_focus(), "this case really has no focused control");
    assert!(press(&mut rt, "1"));
    assert_eq!(chosen(&rt, "q2").as_deref(), Some("Yes"));
}

#[test]
fn pressing_an_option_puts_the_focus_in_its_question() {
    let mut rt = window();
    let (x, y) = rt.find("question-q2-option-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(chosen(&rt, "q2").as_deref(), Some("No"));
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("question-q2-option-1")));
    assert!(press(&mut rt, "1"));
    assert_eq!(chosen(&rt, "q2").as_deref(), Some("Yes"));
    assert_eq!(chosen(&rt, "q1"), None);
}

#[test]
fn a_number_typed_into_the_cards_own_field_or_the_message_box_is_typing_not_a_choice() {
    let mut rt = window();
    rt.update(|s, _| {
        let mut field = TextEdit::default();
        field.focused = true;
        s.approval_forms.entry(s.pending_approvals[0].approval_id.clone()).or_default().answers.typed.insert("q1".into(), field);
    });
    assert!(!question_card::handle_key(&mut rt.state, &KeyEvent::from(Key::Text("1".into())), &mut Tx::default()));
    assert_eq!(chosen(&rt, "q1"), None);
    let mut rt = window();
    rt.state.draft.focused = true;
    assert!(!question_card::handle_key(&mut rt.state, &KeyEvent::from(Key::Text("1".into())), &mut Tx::default()));
}

#[test]
fn a_number_with_a_modifier_or_past_the_options_or_with_no_question_card_is_left_alone() {
    let mut rt = window();
    let mut held = KeyEvent::from(Key::Text("1".into()));
    held.mods.cmd = true;
    assert!(!question_card::handle_key(&mut rt.state, &held, &mut Tx::default()));
    assert!(!question_card::handle_key(&mut rt.state, &KeyEvent::from(Key::Text("4".into())), &mut Tx::default()));
    assert!(rt.state.approval_forms.get(&rt.state.pending_approvals[0].approval_id).is_none_or(|form| form.answers.chosen.is_empty()));
    // An approval with no questions leaves numbers to the decision card.
    let mut plain = State::default();
    let mut asked = card();
    asked.questions.clear();
    plain.pending_approvals = vec![asked];
    assert!(!question_card::handle_key(&mut plain, &KeyEvent::from(Key::Text("1".into())), &mut Tx::default()));
}

// ApprovalCard.tsx:61–68: the first card takes an empty composer, not a draft.
#[test]
fn a_question_takes_an_empty_composer_but_does_not_interrupt_a_draft() {
    for words in ["", "My draft"] {
        let mut rt = window();
        rt.update(|s, _| s.pending_approvals.clear());
        rt.frame(0.016);
        let (x, y) = rt.find("composer").expect("the message field");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        if !words.is_empty() {
            rt.key(KeyEvent::from(Key::Text(words.into())));
            rt.frame(0.016);
        }
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("composer")));
        rt.update(|s, _| s.pending_approvals = vec![card()]);
        rt.frame(0.016);
        let expected = if words.is_empty() { "question-q1-option-0" } else { "composer" };
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some(expected)), "expected real focus on {expected}");
        rt.key(KeyEvent::from(Key::Text("1".into())));
        rt.frame(0.016);
        if words.is_empty() {
            assert_eq!(chosen(&rt, "q1").as_deref(), Some("Postgres"));
            assert!(rt.state.draft.text.is_empty());
        } else {
            assert_eq!(rt.state.draft.text, "My draft1");
            assert!(chosen(&rt, "q1").is_none());
        }
    }
}

// ApprovalCard.tsx:72,80: a focused control in a second card is outside the
// first active question form. Identical question IDs cannot intercept focus.
#[test]
fn repeated_question_ids_do_not_move_focus_or_answers_into_the_other_card() {
    let mut rt = window();
    let mut other = card();
    other.approval_id = "ap_other".into();
    rt.update(move |s, _| s.pending_approvals.push(other));
    rt.frame(0.016);
    let other_option = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting
        && e.path.contains("/approval-ap_other/")
        && e.key.as_deref() == Some("question-q1-option-1")).unwrap();
    // Inserting a second card can leave its option outside the transcript's
    // clip. Reveal the specific card's option, not the first repeated key,
    // and wait until an actual pointer at its centre would reach it.
    let path = other_option(&rt).path;
    rt.update(|_, tx| tx.scroll_center_in_instant("messages", path.clone()));
    let (x, y) = (0..40).find_map(|_| {
        rt.frame(0.05);
        let [x, y, w, h] = other_option(&rt).rect;
        let at = (x + w/2., y + h/2.);
        rt.element_at(at.0, at.1).filter(|hit|
            hit.path().contains("/approval-ap_other/")
                && hit.path().contains("/question-q1-option-1")).map(|_| at)
    }).expect("the second card's option is visible and hit-testable");
    rt.pointer_down(x, y); rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("/approval-ap_other/")));
    assert_eq!(rt.state.approval_forms["ap_other"].answers.chosen["q1"], "SQLite");
    rt.key(KeyEvent::from(Key::Text("1".into()))); rt.frame(0.016);
    assert_eq!(chosen(&rt, "q1").as_deref(), Some("Postgres"));
    assert_eq!(rt.state.approval_forms["ap_other"].answers.chosen["q1"], "SQLite");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("/approval-ap_q/")
        && e.key.as_deref() == Some("question-q2-option-0")));
}

/// Only the first question waiting takes an empty message box; one that arrives behind it leaves the cursor there.
#[test]
fn a_second_question_leaves_the_message_box_alone() {
    let mut rt = window();
    let (x, y) = rt.find("composer").expect("the message field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let in_the_box = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("composer"));
    assert!(in_the_box(&rt));
    let mut other = card();
    other.approval_id = "ap_other".into();
    rt.update(move |s, _| s.pending_approvals.push(other));
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.path.contains("/approval-ap_other/")), "the second question is drawn");
    assert!(in_the_box(&rt), "and the cursor is still in the message box");
}

// ApprovalCard.tsx:121–126: the picked answer exposes its checked state, not just its fill.
#[test]
fn job208_a_question_radio_says_which_answer_was_picked() {
    let mut rt = window();
    let checked = |rt: &Runtime<State>, key: &str| {
        rt.accessibility_tree().nodes.into_iter()
            .find(|(_, n)| n.author_id() == Some(key))
            .expect("the answer radio").1.toggled()
    };
    assert_eq!(checked(&rt, "question-q1-option-0"), Some(rune::accesskit::Toggled::False));
    assert_eq!(checked(&rt, "question-q1-option-1"), Some(rune::accesskit::Toggled::False));
    let (x, y) = rt.find("question-q1-option-1").expect("the drawn second option");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(checked(&rt, "question-q1-option-0"), Some(rune::accesskit::Toggled::False));
    assert_eq!(checked(&rt, "question-q1-option-1"), Some(rune::accesskit::Toggled::True));
}

// ApprovalCard.tsx:112–137, shell.css:18918–18974: actual radio surface,
// key seat, type and chosen tint (not Decision cards).
#[test]
fn job232_runtime_question_draws_green_choices_and_real_keycaps(){
    let mut rt=Box::new(window());
    rt.update(|s,_| {
        s.pending_approvals[0].questions[0].header=Some("Storage".into());
        s.pending_approvals[0].questions[0].options[0].description=Some("Keep previous rows".into());
    });
    rt.frame(0.05);
    let l=crate::look::controls::Look::new(true);
    let keyed=|rt:&Runtime<State>,key:&str|rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).unwrap();
    let first=keyed(&rt,"question-q1-option-0");
    let key=keyed(&rt,"question-q1-key-0");
    assert_eq!(first.fill,l.c("bg-raised-2"));
    assert_eq!(first.border,l.c("border-control"));
    assert_eq!(first.radius,l.t.px("radius-control"));
    assert!((key.rect[2]-18.).abs()<0.5 && (key.rect[3]-18.).abs()<0.5);
    assert!((key.rect[0]-first.rect[0]-9.).abs()<=1.0);
    let words=rt.elements();
    let label=words.iter().find(|e|e.text.as_deref()==Some("Postgres")).unwrap();
    let desc=words.iter().find(|e|e.text.as_deref()==Some("Keep previous rows")).unwrap();
    assert_eq!(label.text_style.unwrap().size,13.5);
    assert_eq!(desc.text_style.unwrap().size,13.);
    assert_eq!(desc.text_color,Some(l.c("text-muted")));
    let (x,y)=rt.find("question-q1-option-0").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
    assert_eq!(chosen(&rt,"q1").as_deref(),Some("Postgres"));
    let first=keyed(&rt,"question-q1-option-0");
    assert_eq!(first.fill,l.c("green-tint"));
    assert_eq!(first.border,l.c("green"));
    // Hover has its own chosen border. It must not mask the resting one:
    // shell.css:18932–18940 chooses green after hover has gone away too.
    rt.pointer_move(-20.0,-20.0);
    for _ in 0..12 { rt.frame(0.05); }
    let first=keyed(&rt,"question-q1-option-0");
    assert_eq!(first.border,l.c("green"),"chosen edge when the pointer has gone");
    let [lx,ly,lw,lh]=first.rect;
    let (x,y)=(lx.round(),ly.round());
    let rect=[x,y,(lx+lw).round()-x,(ly+lh).round()-y];
    let same=|a:[f32;4],b:[f32;4]|a.into_iter().zip(b).all(|(a,b)|(a-b).abs()<0.002);
    assert!(rt.instances.iter().any(|i| same(i.rect,rect) && (i.params[0]-1.0).abs()<0.01
        && same(i.fill,l.c("green-tint").premul(1.0)) && same(i.border,l.c("green").premul(1.0))),
        "the chosen radio paints the one-pixel green resting edge on its own green tinted box");

}

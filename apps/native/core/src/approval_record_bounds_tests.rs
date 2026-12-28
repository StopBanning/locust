use super::*;

// case: is bounded by the host the way the reader accepts it
#[test]
fn a_card_answer_is_bounded_to_the_ledger_fields() {
    let mut request = Request {
        approval_id: "ap_1".into(), mission_id: "mission_1".into(), runtime: "codex".into(),
        kind: Kind::Command, summary: "x".repeat(5_000), detail: String::new(), cwd: None,
        requested_at: "2026-10-04T01:00:00.000Z".into(), always_covers: None, always_key: None,
        data_sent_says: None, reversible_says: None, patch: None, skippable: false, answer_in: None,
        claude_input: None, questions: Vec::new(),
    };
    let deny = |words: String| Answer::Decision {
        approval_id: "ap_1".into(), decision: Decision::Deny, reason: Some(words),
    };
    let bounded = record_of(&request, &deny(format!("  {}  ", "y".repeat(3_000)))).to_json();
    assert_eq!(bounded["asked"], "x".repeat(2_000));
    assert_eq!(bounded["words"], "y".repeat(1_000));
    crate::ledger_write::validate_approval(&bounded).unwrap();
    request.summary = "   ".into();
    let empty = record_of(&request, &deny("  ".into())).to_json();
    assert_eq!(empty["asked"], "(the card said nothing more)");
    assert!(empty.get("words").is_none());
    crate::ledger_write::validate_approval(&empty).unwrap();
}

// The box hides what is typed to a secret question, so the conversation's record must not show it either.
#[test]
fn a_secret_answer_is_sent_but_never_recorded() {
    let _rules = crate::native::hooks::no_saved_rules();
    let params = json!({"questions": [
        {"id": "user", "question": "Which user?", "options": []},
        {"id": "password", "question": "The password?", "isSecret": true, "options": []},
    ]});
    let channel = Channel::new();
    let asking = channel.clone();
    let asked = params.clone();
    let run = std::thread::spawn(move || {
        asking.ask_codex("run_1", "mission_1", "item/tool/requestUserInput", &asked, json!(1), &|| false)
    });
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let card = loop {
        if let Some(card) = channel.waiting().pop() {
            break card;
        }
        assert!(Instant::now() < deadline, "no card came");
        std::thread::sleep(Duration::from_millis(2));
    };
    let answers = vec![("user".to_owned(), vec!["wren".to_owned()]), ("password".to_owned(), vec!["correct horse".to_owned()])];
    let recorded = channel.decide(Answer::Answers { approval_id: card.approval_id, answers }).unwrap();
    assert_eq!(recorded.words.as_deref(), Some("wren; (a secret answer, not kept)"));
    assert!(!recorded.to_json().to_string().contains("correct horse"));
    // The runtime that asked still gets it.
    let sent = run.join().unwrap().unwrap();
    assert_eq!(sent["answers"]["password"]["answers"], json!(["correct horse"]));
}

// One entry a turn, for as long as the engine runs: the oldest goes first, and the turn that just ended is still refused.
#[test]
fn ended_turns_are_remembered_newest_first_and_no_more_than_the_limit() {
    let channel = Channel::new();
    channel.release("the first turn");
    // Two turns can end in the same clock tick, so the first one is made plainly the oldest.
    if let Some(at) = crate::invariants::lock(&channel.inner).ended.get_mut("the first turn") {
        *at -= std::time::Duration::from_secs(1);
    }
    for turn in 1..ENDED_KEPT {
        channel.release(&format!("turn {turn}"));
    }
    assert!(crate::invariants::lock(&channel.inner).ended.contains_key("the first turn"), "the limit itself drops nothing");
    channel.release("the last turn");
    let inner = crate::invariants::lock(&channel.inner);
    assert_eq!(inner.ended.len(), ENDED_KEPT);
    assert!(!inner.ended.contains_key("the first turn"));
    assert!(inner.ended.contains_key("the last turn"));
}

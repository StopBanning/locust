//! Two rules of the agy acp run that no test held (my breaks, 28 Nov): the model id asked for, and the answer to a
//! question once Stop is pressed.
use super::*;

/// agy-acp-run.test.ts:139-144 (agyAcpModelId): the bare id agy lists; else the id with its effort when agy lists that
/// whole; else the model as asked -- never an id with an effort agy did not list.
#[test]
fn a_model_agy_lists_in_neither_form_is_asked_for_as_it_was_named() {
    let offered = vec!["gemini-3.8-flash".to_owned(), "gpt-oss-120b-medium".to_owned()];
    let id = crate::runtime::antigravity::acp_model_id;
    assert_eq!(id("gemini-3.8-flash", Some("low"), &offered), "gemini-3.8-flash");
    assert_eq!(id("gpt-oss-120b", Some("medium"), &offered), "gpt-oss-120b-medium");
    assert_eq!(id("gemini-9", Some("low"), &offered), "gemini-9");
}

/// acp-run.ts `ask`: "cancel" once the run is over, never an answer the run can no longer use. An answer that lands just
/// as the person presses Stop goes back to agy as cancel, not as the form filled in.
#[test]
fn an_answer_that_lands_as_stop_is_pressed_goes_back_as_cancel() {
    let (agent, mut command) = agy(
        "say(dict(id='ask-1', method='elicitation/create', params=FORM))",
        "said('got: ' + json.dumps(m.get('result'), sort_keys=True)); ended(prompt)",
    );
    let channel = Channel::new();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut rt = Antigravity::spawn(&mut command).unwrap().with_cancel(stop.clone());
    let t = agy_turn(&agent.dir, Mode::Ask, "gemini-3.8-flash", Some("low"), Some(channel.clone()));
    let host = channel.clone();
    let pressing = std::thread::spawn(move || {
        crate::load_waits::wait_for("agy's question on a card", || !host.waiting().is_empty());
        let card = host.waiting().first().cloned().unwrap();
        // Stop, then the person's answer at once: the card hands the answer over before it looks at Stop again.
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        host.decide(Answer::Answers { approval_id: card.approval_id.clone(), answers: vec![("q1".into(), vec!["Blue".into()])] })
            .unwrap();
    });
    rt.start(&t).unwrap();
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let mut events = vec![];
    loop {
        assert!(Instant::now() < deadline, "the agy turn never ended: {:?}", kinds(&events));
        if let Some(e) = rt.next_event().unwrap() {
            let end = matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled");
            events.push(e);
            if end {
                break;
            }
        }
    }
    pressing.join().unwrap();
    assert_eq!(reply_to(&agent, "ask-1"), json!({"action":"cancel"}));
}

/// A question the agent asks in another mode than a form (a web address to open, say) is not put on a question card as if
/// it were one; a request that names no mode is a form.
#[test]
fn a_question_that_is_not_a_form_is_not_read_as_one() {
    use super::super::super::acp_elicitation::form_of;
    let schema = json!({"type":"object","properties":{"q1":{"type":"string","title":"Which color?","enum":["Red","Blue"]}}});
    assert!(form_of(&json!({"mode":"form","requestedSchema":schema})).is_some());
    assert!(form_of(&json!({"requestedSchema":schema})).is_some());
    assert!(form_of(&json!({"mode":"url","url":"https://example.com/sign-in","requestedSchema":schema})).is_none());
}

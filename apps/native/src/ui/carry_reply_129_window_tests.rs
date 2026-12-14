use super::*;
use serde_json::json;

fn transcript(id: &str, runtime: &str, prompt: &str, link: serde_json::Value) -> ledger::Transcript {
    let mut turn = ledger::Transcript::default();
    turn.apply(vec![
        json!({"recordType":"mission.created","metadata":{
            "missionId":id,"runId":format!("run_{id}"),"runtime":runtime,"model":if runtime == "claude" { "sonnet" } else { "gpt-6.2-sol" },
            "createdAt":"2026-12-10T22:00:00Z","prompt":prompt,"continuesFrom":link
        }}),
        json!({"event":{"sequence":1,"type":"run.started","occurredAt":"2026-12-10T22:00:01Z"}}),
    ]);
    turn
}

fn omit_count(rt: &rune::Runtime<State>) -> usize {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("handoff-omit-"))).count()
}

// case: apps/desktop/src/renderer/src/App.tsx:4396–4407; route picker and stopped-run order, then accepted send/start.
#[test]
fn a_shown_carry_strip_goes_away_at_send_admission_and_stays_away_after_sonnet_starts() {
    let mut s = State::default();
    crate::scenes::reviews_handed_scene(&mut s);
    let mut prior = transcript("before", "codex", "Read the release note.", json!(null));
    prior.apply(vec![json!({"event":{"sequence":2,"type":"run.failed","payload":{"kind":"quota-exhausted"}}})]);
    assert!(!prior.running);
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.turn_metas = vec![prior.metadata.unwrap()];
    pane.snapshot.running = false;
    s.picks.insert(pane.header.id.clone(), TurnPick { runtime: Some("claude".into()), model: "sonnet".into(), effort: None, account: None });
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(omit_count(&rt) >= 3, "the ready cross-runtime strip was shown before Send");
    rt.update(|s, _| {
        let pane = s.ledger.as_ref().unwrap();
        s.flight = Some(Flight { teammate_id: pane.header.id.clone(), conversation_id: pane.conversation.conversation_id.clone(),
            header: Some(pane.header.clone()), after_tip: Some("after".into()), message: Some("Go on.".into()) });
    });
    rt.frame(0.016);
    assert_eq!(omit_count(&rt), 0, "the send flight retires the preview before any next-runtime ledger event");
    let next = transcript("after", "claude", "Task.\n\nThe person now asks:\n\nGo on.",
        json!({"missionId":"before","reason":"route-switch","checkpointEpoch":1}));
    assert!(next.running);
    rt.update(move |s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.turn_metas.push(next.metadata.clone().unwrap());
        pane.snapshot.running = true;
        s.picks.insert(pane.header.id.clone(), TurnPick { runtime: Some("codex".into()), model: "gpt-6.2-sol".into(), effort: None, account: None });
        s.flight = None;
    });
    rt.frame(0.016);
    assert_eq!(omit_count(&rt), 0, "Sonnet starts without keeping the stale ready strip");
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().snapshot.running = false;
        s.picks.clear();
        s.page_picks.clear();
    });
    rt.frame(0.016);
    assert_eq!(omit_count(&rt), 0, "an unpicked reply stays on the newly settled turn's runtime");
}

// case: apps/desktop/src/renderer/src/App.tsx:618–625; missionView.ts:5964–5978; Thread.tsx:1756.
// Job 129 / ask 67: Electron's missionView.ts:5798–5802 raw suffix reader includes the engine's appended notice.
#[test]
fn the_reopened_sonnet_reply_draws_the_persons_words_not_the_recorded_host_notices() {
    let ask = "Check the remaining run.";
    let generated = "(Some handoff detail did not fit and was left out: summary.)";
    let chosen = "(The person chose to leave out the earlier messages.)";
    let prompt = format!("This is the original task.\n\nThe person now asks:\n\n{ask}\n\n{generated}\n\n{chosen}");
    let mut prior = transcript("before", "codex", "Read the release note.", json!(null));
    prior.apply(vec![json!({"event":{"sequence":2,"type":"run.failed","payload":{"kind":"quota-exhausted"}}})]);
    let next = transcript("after", "claude", &prompt, json!({
        "missionId":"before","reason":"route-switch","checkpointEpoch":1,"leftOut":["summary"],"leftOutByYou":["earlier"]
    }));
    assert_eq!(next.metadata.as_ref().unwrap().prompt, prompt, "the actual sent prompt is kept on record");
    let mut s = State::default();
    crate::scenes::reviews_handed_scene(&mut s);
    let pane = s.ledger.as_mut().unwrap();
    pane.items = prior.items;
    pane.items.extend(next.items);
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.turn_metas = vec![prior.metadata.unwrap(), next.metadata.unwrap()];
    pane.snapshot.tip = "after".into();
    pane.snapshot.running = true;
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 1000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let wanted = elements.iter().find(|e| e.text.as_deref() == Some(ask));
    assert!(wanted.is_some(), "the reopened bubble contains the person's exact ask and no generated footer");
    assert!(!elements.iter().filter_map(|e| e.text.as_deref()).any(|text| text.contains(generated) || text.contains(chosen)));
}

// case: apps/desktop/src/renderer/src/missionView.ts:5785–5794; user text resembling the app's own words is still theirs.
#[test]
fn a_reply_quoting_the_notice_keeps_those_words_without_an_omission_receipt() {
    let typed = "Please rename this sentence:\n\n(Some handoff detail did not fit and was left out: summary.)";
    let prompt = format!("This is the original task.\n\nThe person now asks:\n\n{typed}");
    let next = transcript("after", "claude", &prompt, json!({"missionId":"before","reason":"route-switch","checkpointEpoch":1}));
    assert!(next.items.iter().any(|item| matches!(item, ledger::Item::User(words) if words == typed)),
        "the host must not erase something the person really typed");
}

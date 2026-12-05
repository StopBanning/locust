//! Electron missionView.ts assistantMessages/buildThread via real JSONL -> pane -> message column.
use super::*;
use rune::{Env, Runtime};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const AT: &str = "2026-11-08T21:24:00Z";
const ASK: &str = "Here is what I found.\n\n<locust-ask>\nKeep the two callers on v2, or migrate them now?\n- Keep them on v2 :: Smaller change\n- Migrate all callers now :: Touches 4 more files\n</locust-ask>";
const TITLE: &str = "A decision is needed to continue";
const QUESTION: &str = "Keep the two callers on v2, or migrate them now?";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("locust-job75-decision-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn write(&self, id: &str, prompt: &str, parent: Option<&str>, ended: bool, messages: &[(&str, &str, bool)]) {
        let mut metadata = json!({"missionId":id,"prompt":prompt,"runtime":"claude","model":"sample","createdAt":AT,"sandbox":"read-only"});
        if let Some(parent) = parent {
            metadata["continuesFrom"] = json!({"missionId":parent,"reason":"follow-up"});
        }
        let created = json!({"schemaVersion":27,"recordType":"mission.created","metadata":metadata});
        let row = |sequence, kind, payload: Value| json!({"schemaVersion":27,"recordType":"mission.event",
            "event":{"sequence":sequence,"type":kind,"occurredAt":AT,"payload":payload}});
        let mut log = vec![created, row(1,"run.started",json!({}))];
        for (n, (id, text, final_)) in messages.iter().enumerate() {
            log.push(row(n+2,"message.delta",json!({"itemId":id,"operation":"append","text":text,"final":final_})));
        }
        if ended { log.push(row(log.len(),"run.completed",json!({}))); }
        std::fs::write(self.0.join(format!("{id}.jsonl")), log.iter().map(|record| format!("{record}\n")).collect::<String>()).unwrap();
    }
    fn state(&self) -> State {
        let mut worker = ledger::Session::new(self.0.clone(), "asked".into())
            .with_headless_replay(Some(chrono::DateTime::parse_from_rfc3339(AT).unwrap().to_utc()), true);
        let snapshot = worker.poll().unwrap();
        let mut s = State::default();
        s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339(AT).unwrap().timestamp_millis());
        s.route_can_run = false;
        s.ledger = Some(LedgerPane {
            header: Teammate { id: LEDGER_TARGET.into(), name: "Claude Code".into(), role: "".into(), model: None,
                runtime: Some("claude".into()), account: None, busy: false, runs_in: "ask".into(), folder: None },
            conversation: Conversation { conversation_id: Some("asked".into()), turns: vec![] },
            items: snapshot.items.clone(), snapshot, dir: self.0.clone(), worker: Some(worker), cold_tip: None,
            loading: false, after_tip: None, after_tip_deadline: None, due: f64::INFINITY, backoff: 0.0,
        });
        s
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Claude Code", &Palette::new(cx.system_dark()), s)
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, (760.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}
fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}
fn recorded(messages: &[(&str, &str, bool)], ended: bool) -> Fixture {
    let f = Fixture::new();
    f.write("asked", "Inspect the callers.", None, ended, messages);
    f
}

// case: becomes a card on the turn a person can answer
#[test]
fn the_real_records_provider_final_question_draws_the_neutral_card() {
    // Later progress can be final for drawing without being the provider's final answer.
    let f = recorded(&[("question", ASK, true), ("progress", "Still looking.", false), ("hint", "One more check.", false)], true);
    let rt = draw(f.state());
    let said = words(&rt);
    assert!(said.iter().any(|line| line == TITLE), "{said:?}");
    assert!(said.iter().any(|line| line == QUESTION), "{said:?}");
    assert!(rt.find("decision-option-1").is_some() && rt.find("decision-option-2").is_some());
}

// case: is not offered on an earlier turn, where the answer already exists
#[test]
fn an_answered_question_does_not_draw_a_card_on_the_new_tip() {
    let f = recorded(&[("question", ASK, true)], true);
    f.write("answered", "Keep them on v2.", Some("asked"), true, &[("answer", "Kept v2.", true)]);
    let rt = draw(f.state());
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip, "answered");
    assert!(rt.find("decision-card").is_none());
}

// case: is not offered while the run is still going
#[test]
fn the_recorded_question_does_not_draw_a_card_until_the_turn_ends() {
    let f = recorded(&[("question", ASK, true)], false);
    let rt = draw(f.state());
    assert!(rt.state.ledger.as_ref().unwrap().snapshot.running);
    assert!(rt.find("decision-card").is_none());
}

// case: is taken out of the reply bubble, so it is never asked twice
#[test]
fn the_recorded_block_becomes_one_question_below_the_reply() {
    let f = recorded(&[("question", ASK, true)], true);
    let said = words(&draw(f.state()));
    let plain = said.iter().position(|w| w == "Here is what I found.").unwrap();
    let ask = said.iter().position(|w| w == QUESTION).unwrap();
    assert!(plain < ask);
    assert_eq!(said.iter().filter(|w| w.contains(QUESTION)).count(), 1, "{said:?}");
    assert!(!said.iter().any(|w| w.contains("locust-ask")));
}

// case: leaves an ordinary finished run with no card
#[test]
fn a_display_final_block_is_not_itself_a_provider_question() {
    let f = recorded(&[("answer", "Done, two files changed.", true), ("not-final", ASK, false), ("hint", "Last note.", false)], true);
    assert!(draw(f.state()).find("decision-card").is_none());
}

// case: reads the LAST final message, not an earlier one
#[test]
fn the_most_recent_provider_final_question_wins_after_appending_its_parts() {
    let (a, b) = ASK.split_at(80);
    let f = recorded(&[("first", "First pass done.", true), ("question", a, false), ("question", b, true)], true);
    let said = words(&draw(f.state()));
    assert!(said.iter().any(|w| w == QUESTION), "{said:?}");
}

/// App.tsx:10694–10710 passes no answer callback when the turn cannot be continued.
#[test]
fn a_record_without_a_prompt_does_not_offer_an_answer() {
    let f = Fixture::new();
    f.write("asked", "", None, true, &[("question", ASK, true)]);
    assert!(draw(f.state()).find("decision-card").is_none());
}

/// Uses the real card and existing guarded composer path without starting a fake or real run.
#[test]
fn either_recorded_button_answers_with_its_own_words_and_notes() {
    for (key, answer) in [
        ("decision-option-1", "Keep them on v2 (Smaller change). Continue with that."),
        ("decision-option-2", "Migrate all callers now (Touches 4 more files). Continue with that."),
    ] {
        let f = recorded(&[("question", ASK, true)], true);
        let mut rt = draw(f.state());
        let (x,y) = rt.find(key).unwrap();
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, answer);
        assert!(rt.state.composer_note.is_some());
        assert!(rt.state.flight.is_none());
    }
}

#[test]
fn render_job75_decision_evidence() {
    let Some(path) = std::env::var_os("JOB75_DECISION_PNG") else { return };
    let f = recorded(&[("question", ASK, true), ("progress", "Still looking.", false), ("hint", "One more check.", false)], true);
    let s = f.state();
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Recorded Decision", (656.0, 750.0), State::default, view) };
    let app = rune::App::new(spec).init(move || s).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let theme = std::env::var("JOB75_DECISION_THEME").unwrap_or_else(|_| "dark".into());
    let path = PathBuf::from(path);
    let args = ["--snap", path.to_str().unwrap(), "--crop", "decision-card", "--theme", &theme, "--at", "0", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

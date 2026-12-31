//! Claude Code's own AskUserQuestion and ExitPlanMode at Locust's permission bridge (round 32 piece 2, Colin's ask 50,
//! 7 Dec 2026). AskUserQuestion is a question card, the one Codex's `item/tool/requestUserInput` raises, and the
//! person's pick goes back as the tool's answer: allowed, with `updatedInput` carrying the questions and `answers` keyed
//! by each question's text (the shape the buddy's hook answer already sends, buddy/answer.rs). ExitPlanMode is denied
//! with no card, so nothing runs: its plan is shown as the turn's steps instead.
use crate::approval::{Answer, Channel, Kind, Request};
use crate::store::Store;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Host {
    channel: Arc<Channel>,
    root: PathBuf,
    _hook: crate::native::hooks::Guard,
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn host() -> Host {
    let root = std::env::temp_dir().join(format!("locust-claude-asks-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let hook = crate::native::hooks::install(Store::new(root.join("native"), root.join("electron")).unwrap(), None);
    Host { channel: Channel::new(), root, _hook: hook }
}

fn ask(host: &Host, tool: &str, input: Value) -> std::thread::JoinHandle<Result<Value, String>> {
    let (channel, tool) = (host.channel.clone(), tool.to_owned());
    std::thread::spawn(move || channel.ask_claude("run_m", "mission_m", "toolu_1", &tool, &input, "/work/project", &|| false))
}

fn card(host: &Host) -> Request {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    loop {
        if let Some(card) = host.channel.waiting().into_iter().next() {
            return card;
        }
        assert!(Instant::now() < deadline, "no card was raised");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn which_database() -> Value {
    json!({"questions": [{
        "question": "Which database should the fixture use?",
        "header": "Storage",
        "multiSelect": false,
        "options": [{"label": "SQLite", "description": "One file, no server"}, {"label": "Postgres", "description": "What production runs"}]
    }]})
}

#[test]
fn ask_user_question_is_a_question_card_and_the_pick_is_the_tools_answer() {
    let host = host();
    let asked = ask(&host, "AskUserQuestion", which_database());
    let card = card(&host);
    assert_eq!(card.kind, Kind::Question);
    assert_eq!(card.runtime, "claude");
    assert_eq!(card.summary, "Answer a question");
    assert_eq!(card.detail, "Which database should the fixture use?");
    assert_eq!(card.questions.len(), 1);
    let q = &card.questions[0];
    assert_eq!(q.question, "Which database should the fixture use?");
    assert_eq!(q.header.as_deref(), Some("Storage"));
    assert_eq!(q.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), vec!["SQLite", "Postgres"]);
    assert_eq!(q.options[0].description.as_deref(), Some("One file, no server"));
    // Claude Code always lets the person write their own answer ("Other").
    assert!(q.is_other);
    host.channel.decide(Answer::Answers { approval_id: card.approval_id.clone(), answers: vec![(q.id.clone(), vec!["Postgres".into()])] }).unwrap();
    let told = asked.join().unwrap().unwrap();
    assert_eq!(told["behavior"], "allow", "{told}");
    assert_eq!(told["updatedInput"]["answers"], json!({"Which database should the fixture use?": "Postgres"}), "{told}");
    assert_eq!(told["updatedInput"]["questions"], which_database()["questions"], "{told}");
    let mut two = which_database();
    two["questions"].as_array_mut().unwrap().push(json!({
        "question": "Which time zone?",
        "options": [{"label": "UTC"}, {"label": "Local"}],
    }));
    let asked = ask(&host, "AskUserQuestion", two);
    let next = self::card(&host);
    assert_eq!(next.questions.len(), 2);
    host.channel.decide(Answer::Answers {
        approval_id: next.approval_id.clone(),
        answers: vec![
            (next.questions[1].id.clone(), vec!["UTC".into()]),
            (next.questions[0].id.clone(), vec!["SQLite".into()]),
        ],
    }).unwrap();
    let told = asked.join().unwrap().unwrap();
    assert_eq!(told["updatedInput"]["answers"], json!({
        "Which database should the fixture use?": "SQLite",
        "Which time zone?": "UTC",
    }), "{told}");
}

#[test]
fn a_question_the_person_dismisses_is_denied_and_nothing_is_answered_for_them() {
    let host = host();
    let asked = ask(&host, "AskUserQuestion", which_database());
    let card = card(&host);
    // The card sends answers, never an approval; a card sent back with no answer leaves Claude Code nothing to act on.
    host.channel.decide(Answer::Answers { approval_id: card.approval_id.clone(), answers: vec![(card.questions[0].id.clone(), vec![])] }).unwrap();
    let told = asked.join().unwrap().unwrap();
    assert_eq!(told["behavior"], "deny", "{told}");
    assert!(told.get("updatedInput").is_none(), "{told}");
}

#[test]
fn exit_plan_mode_is_denied_without_a_card_so_nothing_runs() {
    let host = host();
    let told = ask(&host, "ExitPlanMode", json!({"plan": "1. Read fetch.ts\n2. Add the retry"})).join().unwrap().unwrap();
    assert_eq!(told["behavior"], "deny", "{told}");
    // planSection's own sentence: the person decides whether to carry it out (workroom-briefing.ts).
    assert_eq!(told["message"], "The person reads this and decides whether to have you carry it out; you are not being asked to start.");
    assert!(host.channel.waiting().is_empty(), "no card for the plan");
}

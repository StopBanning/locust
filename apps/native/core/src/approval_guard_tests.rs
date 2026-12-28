//! The command guard on the approval channel: what it refuses before a card, and what it leaves to the card.

use super::*;
use std::time::{Duration, Instant};

fn ask_bash(ch: &Arc<Channel>, command: &str) -> std::thread::JoinHandle<Result<Value, String>> {
    let worker = ch.clone();
    let command = command.to_owned();
    let deadline = Instant::now() + Duration::from_secs(2);
    std::thread::spawn(move || {
        worker.ask_claude("run_g", "m_guard", "req_1", "Bash", &json!({"command": command}), "/work/shop", &|| Instant::now() >= deadline)
    })
}

fn card_of(ch: &Channel) -> Option<Request> {
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        if let Some(card) = ch.waiting().into_iter().next() {
            return Some(card);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

// A command that ends one program by its id and names Node elsewhere is asked about on a card: the channel has no
// process table, so it cannot say whose process 4242 is (Electron's channel raises the card; its hook looks it up).
#[test]
fn ending_an_id_beside_a_protected_name_is_asked_not_refused() {
    let _rules = crate::native::hooks::no_saved_rules();
    let ch = Channel::new();
    for command in ["kill 4242 && node server.js", "kill 4242; code ."] {
        let asked = ask_bash(&ch, command);
        let card = card_of(&ch);
        let Some(card) = card else {
            panic!("{command}: no card; the run was told {:?}", asked.join().unwrap());
        };
        assert_eq!(card.detail, command);
        ch.decide(Answer::Decision { approval_id: card.approval_id, decision: Decision::ApproveOnce, reason: None }).unwrap();
        assert_eq!(asked.join().unwrap().unwrap()["behavior"], "allow", "{command}");
    }
}

// Ending a protected program by name is still refused before any card.
#[test]
fn ending_a_browser_by_name_is_still_refused_before_a_card() {
    let _rules = crate::native::hooks::no_saved_rules();
    let ch = Channel::new();
    let answer = ask_bash(&ch, "pkill -f 'Google Chrome'").join().unwrap().unwrap();
    assert_eq!(answer["behavior"], "deny");
    assert!(answer["message"].as_str().unwrap().contains("it ends Chrome by name"), "{answer}");
    assert!(ch.waiting().is_empty());
}

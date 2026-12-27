//! A saved rule that says no answers as index.ts `answerByDecision` does: the denial says it is a saved rule ("A rule
//! the person saved says no: …"), the record keeps the rule's sentence, and the answer goes through the channel's
//! decide (approval-channel.ts), so the item reads declined and a Codex run is shown why.

use super::*;
use crate::approval_rules::{ApprovalRuleDraft, RuleEffect, RuleKind};
use std::time::{Duration, Instant};

#[cfg(windows)]
const FOLDER: &str = "C:/work/shop";
#[cfg(not(windows))]
const FOLDER: &str = "/work/shop";
const SENTENCE: &str = "Any teammate may not run commands starting \"git push\" in shop.";

struct Rules {
    root: std::path::PathBuf,
    _guard: crate::native::hooks::Guard,
}

impl Rules {
    fn deny_git_push() -> Self {
        Self::deny_git_push_for(None)
    }

    fn deny_git_push_for(teammate_id: Option<&str>) -> Self {
        let root = std::env::temp_dir().join(format!("saved-deny-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let guard = crate::native::hooks::install(store.clone(), None);
        let draft = ApprovalRuleDraft {
            effect: RuleEffect::Deny,
            kind: RuleKind::Command,
            pattern: "git push:*".into(),
            teammate_id: teammate_id.map(str::to_owned),
            folder: Some(FOLDER.into()),
        };
        if let Some(id) = teammate_id {
            let one = json!({"teammateId": id, "name": "Wren", "hue": "blue", "role": "Code", "createdAt": "2026-11-12T00:00:00.000Z"});
            store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [one], "missionOwners": {}, "settings": {}})).unwrap();
        }
        crate::approval_rule_store::add(&store, draft).unwrap();
        Self { root, _guard: guard }
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

// Codex: the item is declined, not failed, and the run is told the rule said no.
#[test]
fn a_codex_command_a_saved_rule_refuses_reads_declined_and_the_run_is_told_why() {
    let _rules = Rules::deny_git_push();
    let ch = Channel::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    let result = ch
        .ask_codex(
            "run_c",
            "m_c",
            "item/commandExecution/requestApproval",
            &json!({"itemId": "item_9", "command": "git push origin main", "cwd": FOLDER}),
            json!(1),
            &|| Instant::now() >= deadline,
        )
        .unwrap();
    assert_eq!(result, json!({"decision": "decline"}));
    assert!(ch.declined("run_c").contains("item_9"), "the item reads declined");
    let told = ch.take_denied_saying("run_c");
    assert_eq!(told.len(), 1, "the run is told why");
    assert_eq!(told[0].reason, format!("A rule the person saved says no: {SENTENCE}"));
    let record = ch.take_recorded_for("m_c").pop().unwrap();
    assert_eq!((record.by.as_str(), record.answer.as_str()), ("saved-rule", "denied"));
    assert_eq!(record.words.as_deref(), Some(SENTENCE));
}

// Claude Code reads the denial as the tool's result: it says a saved rule refused it.
#[test]
fn a_claude_command_a_saved_rule_refuses_says_so() {
    let _rules = Rules::deny_git_push();
    let ch = Channel::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    let result = ch
        .ask_claude("run_cl", "m_cl", "req_1", "Bash", &json!({"command": "git push origin main"}), FOLDER, &|| Instant::now() >= deadline)
        .unwrap();
    assert_eq!(
        result,
        json!({"behavior": "deny", "message": format!("Denied in Locust. The person declined this, and said: A rule the person saved says no: {SENTENCE}")})
    );
    let record = ch.take_recorded_for("m_cl").pop().unwrap();
    assert_eq!(record.words.as_deref(), Some(SENTENCE));
}

// index.ts answerByDecision hands `ruleSentence` the teammate's name: a rule for one teammate says who.
#[test]
fn a_rule_saved_for_one_teammate_names_that_teammate() {
    let _rules = Rules::deny_git_push_for(Some("tm_wren"));
    let ch = Channel::new();
    ch.register_teammate("m_w", "tm_wren");
    let deadline = Instant::now() + Duration::from_secs(2);
    ch.ask_claude("run_w", "m_w", "req_1", "Bash", &json!({"command": "git push origin main"}), FOLDER, &|| Instant::now() >= deadline)
        .unwrap();
    let record = ch.take_recorded_for("m_w").pop().unwrap();
    assert_eq!(record.words.as_deref(), Some("Wren may not run commands starting \"git push\" in shop."));
}

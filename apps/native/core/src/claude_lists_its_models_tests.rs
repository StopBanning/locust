//! Claude Code's model list as its own picker names it (Electron 0.697): read from the `initialize` handshake that lists
//! its commands (claude-commands.ts:120-140, `onModels`), held for the session (index.ts:3352-3387, `adoptClaudeListed`),
//! and merged into the catalog by claudeModelsFrom (model-catalog.ts:192-255). The window asks for it the first time it
//! reads the `/` menu's lists with Claude Code ready (index.ts:6910-6939, `refreshListedCommands('claude')`).
use super::*;
use crate::runtime::claude_commands::Wait;
use std::path::PathBuf;
use std::time::Duration;

fn hints(aliases: &[&str], efforts: &[&str]) -> Value {
    json!({"aliases": aliases, "efforts": efforts})
}

fn rows(models: &[Value]) -> Vec<(String, String)> {
    models.iter().map(|m| (m["id"].as_str().unwrap_or("").to_owned(), m["displayName"].as_str().unwrap_or("").to_owned())).collect()
}

fn current(models: &[Value]) -> Vec<Value> {
    models.iter().filter(|m| m["older"] != true).cloned().collect()
}

fn older(models: &[Value]) -> Vec<Value> {
    models.iter().filter(|m| m["older"] == true).cloned().collect()
}

/// Claude Code 2.1.293's handshake, trimmed (model-catalog.test.ts:407-413), as claude_commands::listed_models_from
/// gives it.
fn listed() -> Vec<Value> {
    vec![
        json!({"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)", "efforts": ["low", "high"]}),
        json!({"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5", "efforts": ["low", "medium", "high", "xhigh", "max"]}),
        json!({"value": "haiku", "resolvedModel": "claude-haiku-6", "displayName": "Haiku 6", "efforts": ["low", "high"]}),
        json!({"value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5"}),
        json!({"value": "claude-haiku-5-5", "resolvedModel": "claude-haiku-5-5", "displayName": "Haiku 5.5", "efforts": ["low", "high"]}),
    ]
}

// Electron main: apps/desktop/src/main/model-catalog.test.ts:400-436 (the copied table there names fable Fable 5.2,
// as this build's does; 3f8b2e0b2's still said 5.1).
// case: names the models the way Claude Code's own picker lists them, once it has (0.697)
#[test]
fn names_the_models_the_way_claude_codes_own_picker_lists_them_once_it_has() {
    let models = claude_models_listed(Some(&hints(&["fable", "opus", "sonnet"], &["low", "medium", "high"])), &listed());
    let now = current(&models);
    assert_eq!(rows(&now), [("fable", "Fable 5.2"), ("opus", "Opus 5.5"), ("sonnet", "Sonnet 5.5"), ("haiku", "Haiku 6")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    // Its own levels where it listed the alias; the help's where it did not.
    assert_eq!(now[3]["supportedEfforts"], json!(["low", "high"]));
    assert_eq!(now[0]["supportedEfforts"], json!(["low", "medium", "high"]));
    let older = older(&models);
    assert_eq!(rows(&older[..2]), [("claude-haiku-4-5-20251001", "Haiku 4.5"), ("claude-haiku-5-5", "Haiku 5.5")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(older.iter().filter(|m| m["displayName"] == "Haiku 4.5").count(), 1);
    assert_eq!(older[0]["supportedEfforts"], json!([]));
    // `default` is Locust's account default, never a row of its own.
    assert!(!models.iter().any(|m| m["id"] == "default"));
}

/// A Claude Code that answers `initialize` with its commands and `models`, as 2.1.293 does (claude-commands.ts:120-140),
/// once it hears the request, and then waits to be stopped.
const ANSWERS: &str = r#"
import json, sys, time
for line in sys.stdin:
    asked = json.loads(line)
    if asked.get('type') == 'control_request' and asked['request'].get('subtype') == 'initialize':
        models = json.load(open(sys.argv[1]))
        answer = {'type': 'control_response', 'response': {'subtype': 'success', 'request_id': asked['request_id'],
                  'response': {'commands': [{'name': 'review', 'description': 'Review a change', 'argumentHint': ''}], 'models': models}}}
        sys.stdout.write(json.dumps(answer) + '\n'); sys.stdout.flush()
time.sleep(60)
"#;

struct Stand(PathBuf);
impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Stand {
    /// Claude Code's own wire words for `listed()` (its `supportsEffort` and `supportedEffortLevels`).
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("locust-claude-lists-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("claude.py"), ANSWERS).unwrap();
        let wire: Vec<Value> = listed()
            .iter()
            .map(|m| {
                let mut w = json!({"value": m["value"], "resolvedModel": m["resolvedModel"], "displayName": m["displayName"]});
                if let Some(levels) = m["efforts"].as_array() {
                    w["supportsEffort"] = json!(true);
                    w["supportedEffortLevels"] = json!(levels);
                }
                w
            })
            .collect();
        std::fs::write(dir.join("models.json"), Value::Array(wire).to_string()).unwrap();
        Self(dir)
    }
    fn claude(&self) -> std::process::Command {
        let mut c = std::process::Command::new("python3");
        c.arg(self.0.join("claude.py")).arg(self.0.join("models.json"));
        c
    }
    fn store(&self) -> crate::store::Store {
        crate::store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }
}

fn settled() -> Wait {
    Wait { settle: Duration::from_millis(50), ..Wait::default() }
}

#[test]
fn once_claude_code_has_listed_its_models_the_picker_names_them_its_way_and_before_as_today() {
    // What Claude Code lists is the session's: a test keeps it to its own thread, so a test beside it never reads it.
    let _own = own_claude_listed_for_this_thread();
    let stand = Stand::new();
    let claude = Listed { claude: Some(hints(&["fable", "opus", "sonnet"], &["low", "medium", "high"])), ..Listed::default() };
    // Claude Code's own rows: its account default is the catalog's row in front of them (with_account_defaults).
    let of_claude =
        |models: Vec<Value>| models.into_iter().filter(|m| m["runtime"] == "claude" && m["id"] != ACCOUNT_DEFAULT).collect::<Vec<_>>();
    // Before the handshake answers, the copied table: as today.
    let before = of_claude(catalog(&claude));
    assert_eq!(rows(&current(&before)), [("fable", "Fable 5.2"), ("opus", "Opus 5.5"), ("sonnet", "Sonnet 5.5"), ("haiku", "Haiku 5.5")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(before, claude_models_from(claude.claude.as_ref()));
    let changes = catalog_changes();
    // The window's first read of the `/` menu's lists asks Claude Code, which answers `initialize` with its models.
    let commands = crate::runtime_commands::learn_claude_for_window(&stand.store(), stand.claude(), &stand.0.join("folder"), settled()).unwrap();
    assert_eq!(commands.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["review"]);
    assert_eq!(catalog_changes(), changes + 1, "the window is told to read the models again");
    let after = of_claude(catalog(&claude));
    assert_eq!(rows(&current(&after)), [("fable", "Fable 5.2"), ("opus", "Opus 5.5"), ("sonnet", "Sonnet 5.5"), ("haiku", "Haiku 6")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(rows(&older(&after)[..2]), [("claude-haiku-4-5-20251001", "Haiku 4.5"), ("claude-haiku-5-5", "Haiku 5.5")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    // The same list again is not news (adoptClaudeListed).
    crate::runtime_commands::learn_claude_for_window(&stand.store(), stand.claude(), &stand.0.join("folder"), settled()).unwrap();
    assert_eq!(catalog_changes(), changes + 1);
}

#[test]
fn claude_code_is_asked_once_a_session_and_only_once_it_is_ready() {
    let _asked = crate::runtime_commands::AskedAgain;
    let asks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let ask = || {
        let asks = asks.clone();
        move || {
            asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    };
    // Not ready yet: asked again the next time the lists are read.
    assert!(!crate::runtime_commands::ask_claude_once_with(false, ask()));
    assert!(crate::runtime_commands::ask_claude_once_with(true, ask()));
    assert!(!crate::runtime_commands::ask_claude_once_with(true, ask()));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asks.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// The copied table's Claude rows (model-catalog.test.ts:400-436), as the window shows them before Claude Code answers.
fn copied_table() -> [(String, String); 4] {
    [("fable", "Fable 5.2"), ("opus", "Opus 5.5"), ("sonnet", "Sonnet 5.5"), ("haiku", "Haiku 5.5")].map(|(a, b)| (a.to_owned(), b.to_owned()))
}

// One-process `cargo test -p locust-core` (CI's linux-tests, 19 Dec): the list the test above adopted was in
// models_tests::the_catalog_matches_electrons_model_for_model's catalog, run beside it on another thread (103 rows
// read as 104). A list a test adopts stays its own thread's, so every other test reads the catalog with none, and the
// window's read-again count does not move for them either.
#[test]
fn a_list_one_test_adopted_is_never_in_the_catalog_a_test_beside_it_reads() {
    let claude = Listed { claude: Some(hints(&["fable", "opus", "sonnet"], &["low", "medium", "high"])), ..Listed::default() };
    let of_claude = |models: Vec<Value>| models.into_iter().filter(|m| m["runtime"] == "claude" && m["id"] != ACCOUNT_DEFAULT).collect::<Vec<_>>();
    let changes = catalog_changes();
    let (adopted, has_adopted) = std::sync::mpsc::channel();
    let (read, has_read) = std::sync::mpsc::channel::<()>();
    let beside = {
        let claude = claude.clone();
        std::thread::spawn(move || {
            let _own = own_claude_listed_for_this_thread();
            assert!(adopt_claude_listed(listed()));
            adopted.send(rows(&current(&of_claude(catalog(&claude))))).unwrap();
            // Held while the other test reads.
            has_read.recv().unwrap();
        })
    };
    let theirs = has_adopted.recv().unwrap();
    assert_eq!(theirs[3], ("haiku".to_owned(), "Haiku 6".to_owned()), "the test that adopted it reads its list");
    let ours = of_claude(catalog(&claude));
    assert_eq!(rows(&current(&ours)), copied_table(), "a test beside it reads the copied table");
    assert!(!ours.iter().any(|m| m["displayName"] == "Haiku 6"));
    assert_eq!(catalog_changes(), changes, "and is not told to read the models again");
    read.send(()).unwrap();
    beside.join().unwrap();
}

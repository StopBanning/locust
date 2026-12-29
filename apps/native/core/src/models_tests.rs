//! The model list against Electron's own catalog: `parity/models.json` is written by `scripts/model-goldens.mjs` from
//! the real list output of each agent on the Mac mini (`parity/models/`). Only the Claude catalog
//! slice has since been refreshed from Electron main's model-catalog.ts:185–255.
use super::*;

fn file(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../parity").join(name)).unwrap()
}

fn goldens() -> Value {
    serde_json::from_str(&file("models.json")).unwrap()
}

fn none_as_null(v: Option<Value>) -> Value {
    v.unwrap_or(Value::Null)
}

#[test]
fn each_agents_list_is_read_as_electron_reads_it() {
    let g = goldens();
    assert_eq!(none_as_null(parse_claude_model_hints(&file("models/claude.txt"))), g["hints"]["claude"], "Claude Code");
    assert_eq!(none_as_null(parse_cursor_model_list(&file("models/cursor.txt"))), g["hints"]["cursor"], "Cursor");
    assert_eq!(none_as_null(parse_opencode_model_list(&file("models/opencode.txt"))), g["hints"]["opencode"], "OpenCode");
    assert_eq!(none_as_null(parse_agy_model_list(&file("models/agy.txt"))), g["hints"]["antigravity"], "Antigravity");
}

#[test]
fn the_catalog_matches_electrons_model_for_model() {
    let g = goldens();
    let codex: Value = serde_json::from_str(&file("models/codex-model-list.json")).unwrap();
    for machine in g["machines"].as_array().unwrap() {
        let listed = Listed {
            codex: (machine["codex"] == true).then(|| codex.clone()),
            codex_usage: None,
            claude: Some(g["hints"]["claude"].clone()).filter(|v| !v.is_null()),
            cursor: Some(g["hints"]["cursor"].clone()).filter(|v| !v.is_null()),
            opencode: Some(g["hints"]["opencode"].clone()).filter(|v| !v.is_null()),
            opencode_acp: Vec::new(),
            antigravity: Some(g["hints"]["antigravity"].clone()).filter(|v| !v.is_null()),
            copilot: true,
            muse: machine["muse"] == true,
            apple: false,
            antigravity_usage: None,
        };
        let ours = catalog(&listed);
        let want = machine["models"].as_array().unwrap();
        assert_eq!(ours.len(), want.len(), "{}: how many", machine["name"]);
        for (a, b) in ours.iter().zip(want) {
            assert_eq!(a, b, "{}: {}", machine["name"], b["id"]);
        }
    }
}

#[test]
fn cursor_ids_split_into_a_model_and_its_effort() {
    assert_eq!(split_cursor_model_id("cursor-grok-4.6-high-fast"), ("cursor-grok-4.6".into(), Some("high-fast".into())));
    assert_eq!(split_cursor_model_id("claude-4.6-opus-high-thinking"), ("claude-4.6-opus-thinking".into(), Some("high".into())));
    assert_eq!(split_cursor_model_id("gpt-5.5-extra-high"), ("gpt-5.5".into(), Some("xhigh".into())));
    assert_eq!(split_cursor_model_id("fast"), ("fast".into(), None));
    assert_eq!(claude_model_name("claude-haiku-4-5-20251001").as_deref(), Some("Haiku 4.5"));
}


#[test]
fn a_cursor_level_becomes_the_variant_id_it_names() {
    let models = vec![json!({"id": "gpt-5.5-medium", "runtime": "cursor", "variants": {"low": "gpt-5.5-low", "medium": "gpt-5.5-medium", "high": "gpt-5.5-high"}})];
    assert_eq!(cursor_choice_for(&models, Some("gpt-5.5-medium"), Some("high")), (Some("gpt-5.5-high".into()), None));
    assert_eq!(cursor_choice_for(&models, Some("gpt-5.5-low"), Some("max")), (Some("gpt-5.5-low".into()), Some("max".into())));
    assert_eq!(cursor_choice_for(&models, Some("gpt-5.5-low"), None), (Some("gpt-5.5-low".into()), None));
}

// --- older-claude-versions-are-folded.test.tsx: what the fold holds (exec/native-picker)

#[test]
fn what_the_fold_holds_is_claude_codes_own_registry_newest_first_with_no_retired_generation() {
    let ids: Vec<&str> = claude_older_models().into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        ids,
        [
            "claude-opus-5",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-opus-4-6",
            "claude-opus-4-5",
            // Electron main shared/claude-models.ts:81–82.
            "claude-fable-5-1",
            "claude-fable-5",
            "claude-sonnet-5",
            "claude-sonnet-4-6",
            "claude-sonnet-4-5",
            "claude-haiku-4-5-20251001",
        ]
    );
    assert!(!ids.iter().any(|id| id.contains("claude-3") || id.contains("mythos")));
}

#[test]
fn what_the_fold_holds_offers_each_version_only_the_effort_levels_its_registry_entry_lists() {
    let levels = |want: &str| claude_older_models().into_iter().find(|(id, _)| *id == want).map(|(_, e)| e.join(",")).unwrap();
    assert_eq!(levels("claude-opus-4-8"), "low,medium,high,xhigh,max");
    assert_eq!(levels("claude-opus-4-6"), "low,medium,high,max");
    assert_eq!(levels("claude-sonnet-4-5"), "");
}

/// claudeModelsFrom's rule for the fold: a version an alias already means now is not offered again under it.
#[test]
fn the_fold_skips_the_version_an_alias_means_now() {
    let ids: Vec<String> = claude_older_offered(&["Opus 5".to_owned()]).into_iter().map(|(id, _, _)| id).collect();
    assert!(!ids.contains(&"claude-opus-5".to_owned()), "{ids:?}");
    // Electron main model-catalog.ts:231–254, with the extra older version at shared/claude-models.ts:81.
    assert_eq!(ids.len(), 10);
}

/// a-model-is-one-line's second case names its row from Claude Code's alias table: `opus` reads Opus 5.5.
#[test]
fn the_opus_alias_reads_opus_5_5() {
    let models = claude_models_from(Some(&json!({"aliases": ["opus"], "efforts": []})));
    assert_eq!(models.iter().find(|m| m["id"] == "opus").map(|m| m["displayName"].clone()), Some(json!("Opus 5.5")));
}

/// OpenRouter's names hold a second slash, and its free ones a colon.
#[test]
fn an_opencode_model_named_with_a_second_slash_or_a_colon_is_listed() {
    let listed = parse_opencode_model_list("openrouter/anthropic/claude-sonnet-4.5\nopenrouter/qwen/qwen3-coder:free\nnot a model\n").unwrap();
    assert_eq!(listed["aliases"], json!(["openrouter/anthropic/claude-sonnet-4.5", "openrouter/qwen/qwen3-coder:free"]));
}

/// A turn starts by the catalogue as it was last read: it never waits for one being read, which can take 20 seconds.
#[test]
fn the_catalogue_as_read_is_answered_while_another_is_being_read() {
    let reading = crate::invariants::lock(&LOCAL_CATALOG);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(local_as_read());
    });
    let answered = rx.recv_timeout(Duration::from_secs(5));
    drop(reading);
    assert!(answered.is_ok(), "it waited for the read");
}

#[test]
fn job258_an_incomplete_refresh_does_not_displace_the_last_complete_catalogue() {
    let cache = std::sync::Mutex::new(None);
    let first = kept_catalog(&cache, || (Listed { muse: true, ..Default::default() }, false));
    assert!(!first.is_empty());
    // Exercise expiry without a running-clock wait. The read still uses the
    // ordinary catalogue function and retains only a complete answer.
    {
        let mut held = crate::invariants::lock(&cache);
        held.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(601);
    }
    let partial = kept_catalog(&cache, || (Listed { copilot: true, ..Default::default() }, true));
    assert!(!partial.is_empty());
    assert_ne!(partial, first);
    assert_eq!(crate::invariants::lock(&cache).as_ref().unwrap().1, first);
    let complete = kept_catalog(&cache, || (Listed { copilot: true, ..Default::default() }, false));
    assert_eq!(complete, partial);
    assert_eq!(kept_catalog(&cache, || panic!("a complete answer must be retained")), complete);
}

#[test]
fn job258_a_turn_keeps_the_last_complete_catalogue_while_a_partial_read_lands() {
    const CHILD: &str = "LOCUST_JOB258_MODEL_RECEIPT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        TEST_CATALOG_READS.with(|reads| {
            reads.borrow_mut().extend([
                (Listed { muse: true, ..Default::default() }, false),
                (Listed { copilot: true, ..Default::default() }, true),
                (Listed { copilot: true, ..Default::default() }, false),
            ]);
        });
        assert!(local_as_read().is_empty());
        local();
        let first = local_as_read();
        assert_eq!(first, catalog(&Listed { muse: true, ..Default::default() }));
        assert!(!first.is_empty());
        // Force an expired picker receipt without a real clock wait.
        crate::invariants::lock(&LOCAL_CATALOG).as_mut().unwrap().0 =
            Instant::now() - Duration::from_secs(601);
        local();
        assert_eq!(local_as_read(), first, "the turn still receives the previous whole list");
        local();
        let second = local_as_read();
        assert_eq!(second, catalog(&Listed { copilot: true, ..Default::default() }));
        assert_ne!(second, first);
        assert!(TEST_CATALOG_READS.with(|reads| reads.borrow().is_empty()));
        return;
    }
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let root = Scratch(std::env::temp_dir().join(format!(
        "job258-model-receipt-{}", crate::invariants::unique_nanos()
    )));
    for folder in ["home", "native", "config", "codex", "bin"] {
        std::fs::create_dir_all(root.0.join(folder)).unwrap();
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "models::tests::job258_a_turn_keeps_the_last_complete_catalogue_while_a_partial_read_lands", "--nocapture"])
        .env_clear()
        .env(CHILD, "1")
        .env("PATH", root.0.join("bin"))
        .env("HOME", root.0.join("home"))
        .env("USERPROFILE", root.0.join("home"))
        .env("LOCALAPPDATA", root.0.join("config"))
        .env("APPDATA", root.0.join("config"))
        .env("XDG_CONFIG_HOME", root.0.join("config"))
        .env("CODEX_HOME", root.0.join("codex"))
        .env("LOCUST_NATIVE_DATA", root.0.join("native"))
        .env("LOCUST_TEST_ROOT", &root.0)
        .current_dir(&root.0)
        .output().unwrap();
    assert!(child.status.success(), "{}\n{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
}

/// A refresh asked for (the window's offer to choose another model, after one was said gone) reads the agents again at
/// the next look, though the kept catalog is still fresh; without one the kept catalog answers.
#[test]
fn a_refresh_asked_for_reads_the_catalogue_again_at_the_next_look() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (cache, refresh) = (std::sync::Mutex::new(None), AtomicBool::new(false));
    let first = local_after(&refresh, &cache, || (Listed { muse: true, ..Default::default() }, false));
    assert!(!first.is_empty());
    assert_eq!(local_after(&refresh, &cache, || panic!("a fresh catalog is kept")), first);
    refresh.store(true, Ordering::Release);
    let again = local_after(&refresh, &cache, || (Listed { copilot: true, ..Default::default() }, false));
    assert_ne!(again, first);
    assert!(!refresh.load(Ordering::Acquire), "one refresh asked for is one read");
    assert_eq!(local_after(&refresh, &cache, || panic!("kept again")), again);
}

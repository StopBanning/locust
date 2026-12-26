//! Send through the host's real resume path with synthetic history and a local stand-in, never an account.
use super::*;
use crate::auto_compact::Level;
use std::os::unix::fs::PermissionsExt;

struct Fixture {
    root: PathBuf,
    store: Store,
}
impl Fixture {
    fn new(runtime: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-compact-launch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        store
            .save_json(
                "teammates.json",
                &json!({"schemaVersion":1, "teammates":[], "missionOwners":{}, "settings":{"autoMode":true}}),
            )
            .unwrap();
        let mut writer = LedgerWriter::create_runtime_with(
            &store,
            "compact_prior",
            "Start",
            "test-model",
            runtime,
            runtime,
            &[],
            None,
            &json!({"mode":"auto", "sandbox":"full-access", "cwd":root.join("work")}),
        )
        .unwrap();
        writer
            .append(
                "run.started",
                json!({"runtimeThreadId":"session_123"}),
                Some("session_123"),
            )
            .unwrap();
        writer
            .append(
                "run.completed",
                json!({"runtimeThreadId":"session_123","usage":{"contextTokens":118000,"contextWindow":400000}}),
                Some("session_123"),
            )
            .unwrap();
        Self { root, store }
    }

    fn resumed_argv(&self, runtime: &str, level: Level, args: Vec<String>) -> Vec<String> {
        let command = self.root.join("stand-in");
        std::fs::write(
            &command,
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '2.1.334 (Claude Code)'; fi\n",
        )
        .unwrap();
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _engine = hooks::install(self.store.clone(), Some((command, args)));
        if level == Level::Auto {
            crate::auto_compact::choose(
                &self.store,
                "compact_prior",
                runtime,
                Some(400_000),
                Level::Tokens(300_000),
            )
            .unwrap();
        }
        choose_auto_compact(
            &self.store,
            "compact_prior",
            "compact_prior",
            runtime,
            Some(400_000),
            level,
        )
        .unwrap();
        let started = send_from(
            Send {
                teammate: Teammate {
                    id: "loose".into(),
                    name: "Synthetic".into(),
                    role: String::new(),
                    runtime: Some(runtime.into()),
                    model: Some("test-model".into()),
                    account: None,
                    busy: false,
                    runs_in: "auto".into(),
                    folder: Some(self.root.join("work").to_string_lossy().into_owned()),
                },
                prompt: "Follow up".into(),
                conversation: Some("compact_prior".into()),
                model: Some("test-model".into()),
                effort: None,
            },
            Origin {
                mode: Some(Mode::Auto),
                ..Default::default()
            },
        )
        .unwrap();
        let tip = real_tip(&started.conversation_id).unwrap();
        assert_ne!(tip, "compact_prior", "the host really started a new turn");
        let meta = turn_header(&tip).unwrap();
        assert_eq!(
            meta["continuesFrom"]["runtimeThreadId"], "session_123",
            "a resume, not a cold start"
        );
        meta["command"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap().to_owned())
            .collect()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_resumed_claude_launch_gets_both_the_session_and_the_saved_argument() {
    let fixture = Fixture::new("claude");
    let argv = fixture.resumed_argv("claude", Level::Tokens(300_000), vec![]);
    assert!(
        argv.windows(2).any(|args| args == ["--resume", "session_123"]),
        "{argv:?}"
    );
    assert!(
        argv.windows(2).any(|args| args == ["--autocompact", "300000"]),
        "{argv:?}"
    );
}

#[test]
fn claude_auto_after_a_number_is_passed_as_auto_on_resume() {
    let fixture = Fixture::new("claude");
    let argv = fixture.resumed_argv("claude", Level::Auto, vec![]);
    assert!(
        argv.windows(2).any(|args| args == ["--autocompact", "auto"]),
        "{argv:?}"
    );
}

#[test]
fn a_resumed_codex_app_server_gets_its_override_before_the_thread_is_opened() {
    let fixture = Fixture::new("codex");
    let argv = fixture.resumed_argv("codex", Level::Tokens(300_000), vec!["app-server".into()]);
    assert_eq!(argv, ["app-server", "-c", "model_auto_compact_token_limit=300000"]);
}

#[test]
fn a_resumed_codex_app_server_on_auto_leaves_the_config_alone() {
    let fixture = Fixture::new("codex");
    let argv = fixture.resumed_argv("codex", Level::Auto, vec!["app-server".into()]);
    assert_eq!(argv, ["app-server"]);
}

#[test]
fn background_resume_passes_the_level_before_the_prompt_separator() {
    use crate::claude_background::{BackgroundSandbox, StartBackgroundOutcome, StartBackgroundRequest};
    let fixture = Fixture::new("claude");
    let program = fixture.root.join("claude-bg-stand-in");
    std::fs::write(
        &program,
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    echo '2.1.334 (Claude Code)'
else
    printf '%s\n' "$@" > bg-argv
    echo 'backgrounded · ad39859a'
fi
"#,
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let _engine = hooks::install(fixture.store.clone(), None);
    choose_auto_compact(
        &fixture.store,
        "compact_prior",
        "compact_prior",
        "claude",
        Some(400_000),
        Level::Tokens(300_000),
    )
    .unwrap();
    // This fixture only records the actual CLI arguments and receipt.
    // A writer inherited by another test's fork cannot block the shell
    // interpreter; deliberately retain one on Linux to prove the seam.
    #[cfg(target_os = "linux")]
    let _writer = std::fs::OpenOptions::new().write(true).open(&program).unwrap();
    let mut runs = background_runs_for_with_program(&fixture.store, "/bin/sh",
        vec![program.to_string_lossy().into_owned()], vec![]);
    let work = fixture.root.join("work");
    let outcome = runs.start(StartBackgroundRequest {
        prompt: "--take this as a message".into(),
        folder: work.to_string_lossy().into_owned(),
        sandbox: BackgroundSandbox::WorkspaceWrite,
        ask_each: false,
        conversation: Some("compact_prior".into()),
        teammate_id: None,
        model: Some("haiku".into()),
        effort: None,
        account: None,
    });
    assert!(matches!(outcome, StartBackgroundOutcome::Started(_)), "{outcome:?}");
    let args = std::fs::read_to_string(work.join("bg-argv")).unwrap();
    let args: Vec<_> = args.lines().collect();
    assert_eq!(
        args,
        [
            "--bg",
            "--resume",
            "session_123",
            "--permission-mode",
            "acceptEdits",
            "--model",
            "haiku",
            "--autocompact",
            "300000",
            "--",
            "--take this as a message"
        ]
    );
}

#[test]
fn a_reply_sent_by_the_conversations_first_id_takes_the_level_chosen_on_its_newest_turn() {
    // The window may name a conversation by any of its turns; the launch reads the choice along the chain from the
    // turn it actually continues (real_tip), not from the id it was handed.
    let fixture = Fixture::new("claude");
    crate::auto_compact::choose(&fixture.store, "compact_prior", "claude", Some(400_000), Level::Tokens(300_000)).unwrap();
    let link = crate::ledger_write::Continuation { mission_id: "compact_prior".into(), thread: Some("session_123".into()) };
    let mut later = LedgerWriter::create_runtime_with(
        &fixture.store, "compact_later", "Next", "test-model", "claude", "claude", &[], Some(&link),
        &json!({"mode":"auto", "sandbox":"full-access", "cwd":fixture.root.join("work")}),
    )
    .unwrap();
    later.append("run.started", json!({"runtimeThreadId":"session_123"}), Some("session_123")).unwrap();
    later
        .append(
            "run.completed",
            json!({"runtimeThreadId":"session_123","usage":{"contextTokens":118000,"contextWindow":400000}}),
            Some("session_123"),
        )
        .unwrap();
    drop(later);
    crate::auto_compact::choose(&fixture.store, "compact_later", "claude", Some(400_000), Level::Tokens(100_000)).unwrap();

    let command = fixture.root.join("stand-in");
    std::fs::write(&command, "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '2.1.334 (Claude Code)'; fi\n").unwrap();
    std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o700)).unwrap();
    let _engine = hooks::install(fixture.store.clone(), Some((command, vec![])));
    let started = send_from(
        Send {
            teammate: Teammate {
                id: "loose".into(),
                name: "Synthetic".into(),
                role: String::new(),
                runtime: Some("claude".into()),
                model: Some("test-model".into()),
                account: None,
                busy: false,
                runs_in: "auto".into(),
                folder: Some(fixture.root.join("work").to_string_lossy().into_owned()),
            },
            prompt: "Follow up".into(),
            conversation: Some("compact_prior".into()),
            model: Some("test-model".into()),
            effort: None,
        },
        Origin { mode: Some(Mode::Auto), ..Default::default() },
    )
    .unwrap();
    let tip = real_tip(&started.conversation_id).unwrap();
    let meta = turn_header(&tip).unwrap();
    assert_eq!(meta["continuesFrom"]["missionId"], "compact_later", "it continues the newest turn");
    let argv: Vec<String> = meta["command"]["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_owned()).collect();
    assert!(argv.windows(2).any(|args| args == ["--autocompact", "100000"]), "{argv:?}");
    assert!(!argv.iter().any(|a| a == "300000"), "{argv:?}");
}

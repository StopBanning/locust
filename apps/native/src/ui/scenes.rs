use super::*;

// The build that ships has no test tooling and no core test hooks (round 32). `cargo test` turns on locust-core's
// `test-hooks` for every binary of the run (the dev-dependency in Cargo.toml), so a run without the tooling would
// build a window that looks like the product but carries test hooks; it is refused here instead.
#[cfg(not(any(test, feature = "tooling")))]
const _: () = assert!(
    !locust_core::build_info::TEST_HOOKS,
    "this window would have core's test hooks without its test tooling: build tests with --features locust-native/tooling"
);

pub(super) fn team_scene(s: &mut State) {
    s.demo = true;
    s.appearance = Some(true);
    s.teammates = [
        (
            "codec",
            "Codec",
            "Code & Migrations",
            "codex",
            "gpt-6.1-sol",
            false,
        ),
        (
            "argon",
            "Argon",
            "Code & Migrations",
            "antigravity",
            "Gemini 3.8 Flash",
            true,
        ),
        (
            "scout",
            "Scout",
            "Custom",
            "opencode",
            "deepseek-v4.1-flash-free",
            false,
        ),
    ]
    .into_iter()
    .map(|(id, name, role, runtime, model, busy)| Teammate {
        id: id.into(),
        name: name.into(),
        role: role.into(),
        runtime: Some(runtime.into()),
        model: Some(model.into()),
        account: None,
        busy,
        runs_in: "ask".into(),
        folder: None,
    })
    .collect();

    s.conversations = s
        .teammates
        .iter()
        .map(|t| (t.id.clone(), Conversation::default()))
        .collect();
    if let Some(conversation) = s.conversations.get_mut("codec") {
        conversation.turns = vec![
            (
                "You".into(),
                "How is the native preview coming along?".into(),
            ),
            (
                "Codec".into(),
                "The window is taking shape. Teammates live on the left, and your conversation stays here.".into(),
            ),
            (
                "You".into(),
                "Let's keep it simple and make it feel like Locust.".into(),
            ),
            (
                "Codec".into(),
                "Agreed. A clear conversation, a quiet status line, and room to write.".into(),
            ),
        ];
    }
    s.recent = [
        (
            "sample-1",
            "Scout",
            "A real Markdown answer",
            "completed",
            "2026-11-08T21:23:37.380Z",
        ),
        (
            "sample-2",
            "Argon",
            "Review the native preview",
            "running",
            "2026-11-08T21:18:00Z",
        ),
        (
            "sample-3",
            "Codec",
            "Check the conversation sidebar",
            "failed",
            "2026-11-08T19:00:00Z",
        ),
        (
            "sample-4",
            "Scout",
            "A longer conversation title that should end in an ellipsis",
            "completed",
            "2026-11-07T12:00:00Z",
        ),
    ]
    .into_iter()
    .map(|(id, teammate, title, state, updated)| ConversationRow {
        id: id.into(),
        teammate: teammate.into(),
        title: title.into(),
        started_by: "the person".into(),
        state: state.into(),
        updated: updated.into(),
    })
    .collect();
    s.selected = 0;
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn empty_scene(s: &mut State) {
    team_scene(s);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    for conversation in s.conversations.values_mut() {
        *conversation = Conversation::default();
    }
}

/*
 * A REAL EXCHANGE, CHECKED WITHOUT A WINDOW. `--ask <teammate> <message>` runs the window's own engine calls (start,
 * then read_reply until the turn ends) against the running Locust and saves what came back; the "replay" scene draws
 * that file headless (`--snap shot.png --scene replay`), so a real answer is seen without opening a window that would
 * take the screen from whoever is working.
 */
#[cfg(any(test, feature = "tooling"))]
pub(super) const REPLAY_FILE: &str = "locust-native-replay.json";

#[cfg(any(test, feature = "tooling"))]
pub(super) fn replay_path() -> std::path::PathBuf {
    std::env::var_os("LOCUST_NATIVE_REPLAY")
        .map(Into::into)
        .unwrap_or_else(|| std::env::temp_dir().join(REPLAY_FILE))
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ask_cli(who: &str, message: &str) -> Result<(), String> {
    // The Locust Quick Ask would ask: Electron's door, the native window's, or the native engine in this process.
    let (engine, _, team) = crate::quick::reach()?;
    let teammate = team
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(who) || t.id == who)
        .ok_or_else(|| format!("No teammate called {who}."))?;
    let started = engine.start(&teammate.id, message, None, None)?;
    eprintln!("started {} in {}", started.conversation_id, started.mode);

    let answer = loop {
        match engine.reply(&started.conversation_id, engine::WAIT_LIMIT_S)? {
            Reply::Working(doing) => eprintln!("working: {doing}"),
            Reply::WaitingForYou(words) => {
                // A card raised in this process has no window to answer it: refuse it rather than wait forever.
                // Joined to the shared engine, the window shows it, so it waits there.
                if engine.is_direct() && !locust_core::engine_api::shared() {
                    for card in locust_core::engine_api::api().waiting() {
                        let _ = locust_core::engine_api::api().decide(&card.approval_id, locust_core::approval::Decision::Deny, Some(crate::quick::QUICK_DENY.into()));
                    }
                }
                eprintln!("waiting for you in Locust: {words}");
                std::thread::sleep(Duration::from_secs(3));
            }
            Reply::Answer(text) => break text,
            Reply::Failed(words) => return Err(words),
        }
    };
    println!("{answer}");
    let saved = serde_json::json!({
        "team": team.iter().map(|t| serde_json::json!({
            "id": t.id,
            "name": t.name,
            "role": t.role,
            "runtime": t.runtime,
            "model": t.model,
            "busy": t.busy,
            "runs_in": t.runs_in,
        })).collect::<Vec<_>>(),
        "teammate": teammate.id,
        "message": message,
        "answer": answer,
    });
    std::fs::write(replay_path(), saved.to_string()).map_err(|e| e.to_string())
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn replay_scene(s: &mut State) {
    s.demo = true;
    s.appearance = Some(true);
    let Some(saved) = std::fs::read_to_string(replay_path())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        s.status = "No saved exchange: run --ask first.".into();
        return;
    };

    s.teammates = saved
        .get("team")
        .and_then(|v| engine::parse_teammates(&v.to_string()).ok())
        .unwrap_or_default();
    s.conversations = s
        .teammates
        .iter()
        .map(|t| (t.id.clone(), Conversation::default()))
        .collect();
    let picked = saved
        .get("teammate")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| s.teammates.iter().position(|t| t.id == id))
        .unwrap_or(0);

    if let Some(teammate) = s.teammates.get(picked)
        && let Some(conversation) = s.conversations.get_mut(&teammate.id)
    {
        conversation.turns = vec![
            (
                "You".into(),
                saved
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .into(),
            ),
            (
                teammate.name.clone(),
                saved
                    .get("answer")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .into(),
            ),
        ];
    }
    s.selected = picked;
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn team_light_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn empty_light_scene(s: &mut State) {
    empty_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn replay_light_scene(s: &mut State) {
    replay_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_base_scene(s: &mut State, light: bool) {
    team_scene(s);
    s.appearance = Some(!light);
    s.engine = Some(Kind::Native);
    s.selected_ready = true;
    s.route_can_run = true;
    s.nothing_installed = false;
    s.project_files = vec![
        "README.md".into(),
        "src/main.rs".into(),
        "docs/resume.md".into(),
        "résumé.md".into(),
        "PLAN.md".into(),
    ];
    s.draft.replace_text("");
    sync_draft_key(s);
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.draft
        .replace_text("Shift+Enter makes a new line.\nEnter sends.");
    s.scene_popup = ComposerScenePopup::None;
}

#[cfg(any(test, feature = "tooling"))]
/// The model picker open on the native engine, with Codex's list as the door gives it.
pub(super) fn models_scene(s: &mut State) {
    composer_base_scene(s, false);
    let listed = r#"{"teammate":"Codec","runtime":"codex","model":"gpt-6.1-sol","effort":"high","models":[
        {"id":"account-default","name":"Account default","efforts":["low","medium","high","xhigh"]},
        {"id":"gpt-6.1-sol","name":"GPT-6.1 Sol","efforts":["low","medium","high","xhigh"]},
        {"id":"gpt-6-astra","name":"GPT-6 Astra","efforts":["low","medium","high"]},
        {"id":"gpt-6.1-terra","name":"GPT-6.1 Terra","efforts":["low","medium","high","xhigh"]}]}"#;
    s.models.insert("codec".into(), engine::parse_models(listed).unwrap_or_default());
    s.model_menu = Some("codec".into());
    s.picks.insert("codec".into(), TurnPick { model: "gpt-6.1-sol".into(), effort: Some("high".into()), runtime: None, account: None });
}

#[cfg(any(test, feature = "tooling"))]
/// The model picker open with Codex's list and, under it, Apple's on-device model (runtime::apple) as this Mac offers it.
pub(super) fn models_apple_scene(s: &mut State) {
    models_scene(s);
    let listed = r#"[{"teammate":"Codec","runtime":"codex","model":"gpt-6.1-sol","effort":"high","models":[
        {"id":"account-default","name":"Account default","efforts":["low","medium","high","xhigh"]},
        {"id":"gpt-6.1-sol","name":"GPT-6.1 Sol","efforts":["low","medium","high","xhigh"]}]},
        {"runtime":"apple","models":[{"id":"apple-on-device","name":"On-device model","efforts":[]}]}]"#;
    s.models.insert("codec".into(), engine::parse_models(listed).unwrap_or_default());
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn models_light_scene(s: &mut State) {
    models_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// Two reference folders on the conversation and the picker open.
pub(super) fn references_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.reference_items = vec![
        locust_core::references::Item { id: "r1".into(), name: "locust-site".into(), path: "/Users/locust/work/locust-site".into(), ..Default::default() },
        locust_core::references::Item { id: "r2".into(), name: "now-coding".into(), path: "/Users/locust/work/now-coding".into(), ..Default::default() },
    ];
    s.reference_picker = true;
    s.references_key = "scene".into();
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn references_light_scene(s: &mut State) {
    references_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_light_scene(s: &mut State) {
    composer_base_scene(s, true);
    s.draft
        .replace_text("Shift+Enter makes a new line.\nEnter sends.");
    s.scene_popup = ComposerScenePopup::None;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_slash_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.draft.replace_text("/");
    s.slash_at = 0;
    s.scene_popup = ComposerScenePopup::Slash;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_slash_light_scene(s: &mut State) {
    composer_base_scene(s, true);
    s.draft.replace_text("/");
    s.slash_at = 0;
    s.scene_popup = ComposerScenePopup::Slash;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_mention_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.draft.replace_text("Please read @re");
    s.at_at = 0;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_mention_light_scene(s: &mut State) {
    composer_base_scene(s, true);
    s.draft.replace_text("Please read @re");
    s.at_at = 0;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_queue_scene(s: &mut State) {
    composer_base_scene(s, false);
    if let Some(conversation) = s.conversations.get_mut("codec") {
        conversation.conversation_id = Some("composer-queue".into());
    }
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: Some("composer-queue".into()),
        header: s.teammates.first().cloned(),
        after_tip: None,
        message: None,
    });
    s.own_turn = Some(OwnTurn {
        conversation: "composer-queue".into(),
        tip: Some("composer-queue".into()),
        before: None,
    });
    s.queue_rows = vec![composer::QueuedRow {
        id: "q1".into(),
        key: "composer-queue".into(),
        text: "Also check the queue strip while this turn runs.".into(),
        origin: composer::Origin::Person,
        attachments: Vec::new(),
        issue: None,
        restored: false,
        held: None,
        retry_at: None,
        wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    }];
    s.draft.replace_text("");
    s.status = "Codec: Working…".into();
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_queue_light_scene(s: &mut State) {
    composer_queue_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_blocked_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.nothing_installed = true;
    s.selected_ready = false;
    s.draft.replace_text("hello");
    s.scene_popup = ComposerScenePopup::Blocked;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn composer_blocked_light_scene(s: &mut State) {
    composer_blocked_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_scene(s: &mut State, light: bool) {
    team_scene(s);
    s.appearance = Some(!light);
    s.engine = Some(Kind::Native);
    let Some(header) = s.teammates.first().cloned() else {
        return;
    };
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: header.clone(),
        conversation: Conversation {
            conversation_id: Some("synthetic-approval".into()),
            turns: Vec::new(),
        },
        items: vec![
            ledger::Item::User("Create a file named hello.txt".into()),
            ledger::Item::Assistant {
                item_id: "ask".into(),
                text: "I need approval to write the file.".into(),
                r#final: true,
            },
        ],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot {
            recovery: None,
            context: None,
            items: vec![],
            timings: vec![],
            tip: "synthetic-approval".into(),
            running: true,
            failed: false,
            ..Default::default()
        },
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    // Rebuild items into snapshot for the pane.
    if let Some(pane) = &mut s.ledger {
        pane.snapshot.items = pane.items.clone();
    }
    s.pending_approvals = vec![approval::Request {
        approval_id: "ap_snap".into(),

        mission_id: "synthetic-approval".into(),
        runtime: "codex".into(),
        kind: approval::Kind::Command,
        summary: "Run a command".into(),
        detail: "touch hello.txt".into(),
        cwd: Some("/tmp/project".into()),
        requested_at: "2026-11-09T00:00:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,

        patch: None,
        skippable: false, answer_in: None, claude_input: None,

        questions: Vec::new(),
    }];
    s.status = "Needs you".into();
    s.status_tone = StatusTone::Amber;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_scene_dark(s: &mut State) {
    approval_scene(s, false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_scene_light(s: &mut State) {
    approval_scene(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_reach_scene(s: &mut State, light: bool) {
    approval_scene(s, light);
    if let Some(card) = s.pending_approvals.first_mut() {
        card.detail = "taskkill //F //IM python.exe".into();
        card.summary = "Run a command".into();
        card.always_covers = None;
        card.always_key = None;
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_reach_scene_dark(s: &mut State) {
    approval_reach_scene(s, false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_reach_scene_light(s: &mut State) {
    approval_reach_scene(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_rules_scene(s: &mut State, light: bool) {
    team_scene(s);
    s.appearance = Some(!light);
    crate::pages::show(s, crate::pages::Page::Team);
    s.people_panel.tab = 2;
    s.people_panel.memory_tab = false;
    s.people_panel.rules = vec![
        crate::approval_rules::ApprovalRule {
            rule_id: "rule_demo_allow".into(),
            effect: crate::approval_rules::RuleEffect::Allow,
            kind: crate::approval_rules::RuleKind::Command,
            pattern: "npm test".into(),
            teammate_id: Some("codec".into()),
            folder: Some("/Users/locust/Documents/Locust".into()),
            created_at: "2026-11-10T00:00:00.000Z".into(),
            uses: Some(3),
            last_used_at: Some("2026-11-10T12:00:00.000Z".into()),
        },
        crate::approval_rules::ApprovalRule {
            rule_id: "rule_demo_deny".into(),
            effect: crate::approval_rules::RuleEffect::Deny,
            kind: crate::approval_rules::RuleKind::Command,
            pattern: "git push".into(),
            teammate_id: None,
            folder: None,
            created_at: "2026-11-10T00:00:00.000Z".into(),
            uses: Some(1),
            last_used_at: None,
        },
    ];
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_rules_scene_dark(s: &mut State) {
    approval_rules_scene(s, false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn approval_rules_scene_light(s: &mut State) {
    approval_rules_scene(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ledger_scene(s: &mut State, live: bool, light: bool) {
    team_scene(s);
    s.appearance = Some(!light);
    let Some(header) = s.teammates.first().cloned() else {
        return;
    };
    let items = vec![
        ledger::Item::User("Explain this synthetic preview.".into()),
        ledger::Item::Plan {
            id: "preview-plan".into(),
            steps: ledger::read_plan(&serde_json::json!([
                {"step":"Read the input","status":"completed"}, {"step":"Summarize the result","status":"in_progress"}
            ])),
            finished: !live, stopped: false, proposed: false,
        },
        ledger::Item::Tool {
            name: "inspect".into(),
            status: ledger::Status::Done,
            summary: "Read a synthetic fixture".into(),
            detail: Box::new(ledger::ToolDetail {
                id: "preview-tool".into(),
                ..Default::default()
            }),
        },
        ledger::Item::Assistant {
            item_id: "synthetic-answer".into(),
            text: if live {
                "### Live answer\n\nThis text is still arriving".into()
            } else {
                "### Complete transcript\n\nThe preview shows **messages**, tool steps, plans, and notes.".into()
            },
            r#final: !live,
        },
        ledger::Item::Note {
            level: "warning".into(),
            text: "Synthetic demonstration note.".into(),
        },
    ];
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: header.clone(),
        conversation: Conversation {
            conversation_id: Some("synthetic-ledger".into()),
            turns: Vec::new(),
        },
        items: items.clone(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot {
            recovery: None,
            context: None,
            items,
            timings: vec![],
            tip: "synthetic-ledger".into(),
            running: live,
            failed: false,
            ..Default::default()
        },
        due: if live { 0.0 } else { f64::INFINITY },
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    if live {
        s.flight = Some(Flight {
            teammate_id: header.id.clone(),
            conversation_id: Some("synthetic-ledger".into()),
            header: Some(header),
            after_tip: None,
            message: None,
        });
    }
    s.status = if live { "Working…" } else { "Ready" }.into();
    s.status_tone = if live {
        StatusTone::Green
    } else {
        StatusTone::Muted
    };
}

#[cfg(any(test, feature = "tooling"))]
/// A conversation no teammate owns, started from another app, with one finished reply: what Colin looked at on 28 Nov
/// 2026 (docs/LIVE-ROWS-2026-11-28.md rows 31, 32, 47 and 48), in synthetic words. Its header is what main.rs makes
/// for such a conversation: named after its agent.
pub(super) fn nobodys_conversation_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    let header = Teammate {
        id: LEDGER_TARGET.into(),
        name: "Claude Code".into(),
        role: "Conversation".into(),
        runtime: Some("claude".into()),
        model: Some("opus".into()),
        account: None,
        busy: false,
        runs_in: String::new(),
        folder: None,
    };
    let items = vec![
        ledger::Item::User("A quick check, read only: change nothing. Do you have tools whose names start with demo_?".into()),
        ledger::Item::Assistant {
            item_id: "nobodys-answer".into(),
            text: "No, none of my tools start with `demo_`, so there was nothing to call.\n\nI do see 15 other tools, \
                   such as `browser_open` and `browser_read`. I didn't call any of them."
                .into(),
            r#final: true,
        },
    ];
    let meta = ledger::Metadata {
        mission_id: "synthetic-nobodys".into(),
        prompt: "A quick check".into(),
        runtime: "claude".into(),
        model: "opus".into(),
        cli_version: Some("2.1.322".into()),
        ..Default::default()
    };
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("synthetic-nobodys".into()), turns: Vec::new() },
        items: items.clone(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot {
            items,
            turn_metas: vec![meta],
            tip: "synthetic-nobodys".into(),
            running: false,
            failed: false,
            ..Default::default()
        },
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
}

// The picture fixtures start with all the team's agents installed and signed in, like electron-refs.mjs.
pub(super) fn seed_picture_agents(s: &mut State) {
    use locust_core::agents::{Auth, Found, Probe};
    s.settings_panel.agents = Some(s.teammates.iter().filter_map(|t| t.runtime.as_ref()).map(|id| Found {
        id: id.clone(),
        display_name: id.clone(),
        installed: true,
        ready: true,
        status: Probe::Ready,
        version: Some("1.0.0".into()),
        auth: Auth::Authenticated,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }).collect());
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_rich_scene(s: &mut State) {
    ledger_scene(s, true, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    // Electron's capture shows the live ledger without clicking a teammate or a sidebar row.
    s.selected = usize::MAX;
    s.ledger_restored = false;
    // Match the initial Edit choice in Electron's App.tsx.
    s.composer_mode = Some("accept-edits".into());
    // Three seconds before the clock the live row reads (messages::wall_now_ms), so a picture test that pins that
    // clock always draws "3s", as Electron's thread-rich does.
    let began = chrono::DateTime::from_timestamp_millis(crate::messages::wall_now_ms() - 3_000).unwrap_or_default().to_rfc3339();
    let mut transcript = ledger::Transcript::default();
    let rows = [
        ("run.started", serde_json::json!({})),
        (
            "plan.updated",
            serde_json::json!({"itemId":"plan","plan":[{"step":"Read the fixture","status":"completed"},{"step":"Check the result","status":"in_progress"},{"step":"Write the report","status":"pending"}]}),
        ),
        (
            "step.started",
            serde_json::json!({"itemId":"thought","stepKind":"reasoning"}),
        ),
        (
            "step.completed",
            serde_json::json!({"itemId":"thought","stepKind":"reasoning","message":"**Checking the fixture**\nCompare the synthetic input with the expected result.","durationMs":12000}),
        ),
        (
            "tool.started",
            serde_json::json!({"itemId":"command","name":"Bash","title":"Check the fixture","command":"printf 'synthetic result\\n'"}),
        ),
        (
            "tool.completed",
            serde_json::json!({"itemId":"command","name":"Bash","output":"synthetic result\n1 check passed","exitCode":0,"durationMs":1500}),
        ),
        (
            "tool.started",
            serde_json::json!({"itemId":"helper","name":"Agent","title":"Review the fixture","status":"Explore","command":"Review the synthetic fixture and report what it contains."}),
        ),
        (
            "tool.started",
            serde_json::json!({"itemId":"child","parentItemId":"helper","name":"Read","command":"fixture.txt"}),
        ),
        (
            "tool.completed",
            serde_json::json!({"itemId":"child","parentItemId":"helper","name":"Read","output":"Synthetic fixture."}),
        ),
        (
            "tool.completed",
            serde_json::json!({"itemId":"helper","name":"Agent","output":"The synthetic fixture contains one passing check."}),
        ),
    ];
    let events: Vec<serde_json::Value> = rows
        .iter()
        .map(|(kind, payload)| serde_json::json!({"type": kind, "occurredAt": began, "payload": payload}))
        .collect();
    let records = rows
        .into_iter()
        .enumerate()
        .map(|(n, (kind, payload))| serde_json::json!({"event":{"sequence":n,"type":kind,"occurredAt":began,"payload":payload}}))
        .collect();
    transcript.apply(records);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User("Inspect this synthetic fixture.".into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.live = locust_core::thread_view::live_line_in(&events, true, &began, false, None, false);
    }
    // Same running state as Electron's `thread-rich` fixture (`scripts/electron-refs.mjs:325-329`): this window's
    // own live turn at the open tip, so the composer draws Electron's Stop disc while `s.demo` stays true.
    s.own_turn = Some(OwnTurn {
        conversation: "synthetic-ledger".into(),
        tip: Some("synthetic-ledger".into()),
        before: None,
    });
}
#[cfg(any(test, feature = "tooling"))]
/// A turn shaped like Claude's own app: words, a step that took two screenshots, words, a step with a failed command
/// and one more screenshot, words. Its pictures are whatever PNGs sit in `<temp>/locust-scene-pictures` as `a.png`,
/// `b.png`, `c.png`, `d.png` and `e.png`; without them the steps draw as they always did.
pub(super) fn thread_pictures_scene(s: &mut State) {
    ledger_scene(s, false, false);
    let folder = std::env::temp_dir().join("locust-scene-pictures");
    let tool = |id: &str, name: &str, summary: &str, failed: bool| ledger::Item::Tool {
        name: name.into(),
        status: if failed { ledger::Status::Failed } else { ledger::Status::Done },
        summary: summary.into(),
        detail: Box::new(ledger::ToolDetail { id: id.into(), finished: true, exit_code: Some(if failed { 1 } else { 0 }), arguments: if name == "Bash" { summary.into() } else { String::new() }, ..Default::default() }),
    };
    let say = |id: &str, words: &str| ledger::Item::Assistant { item_id: id.into(), text: words.into(), r#final: true };
    let items = vec![
        ledger::Item::User("Set the cover to the colour photo frame.".into()),
        say("a1", "Both the label and the trial are off. Setting the cover to the colour photo frame."),
        tool("t1", "Bash", "open -a Preview cover.png", false),
        tool("t2", "Read", "a.png", false),
        tool("t3", "Read", "b.png", false),
        tool("t4", "Grep", "frame", false),
        say("a2", "That's the colour photo frame. I moved the crop into `cover_frame.rs` (`fit_to_frame`), kept `cover.png` as it was, and added a test in `cover_frame_tests.rs`; confirming the cover."),
        tool("t5", "Bash", "osascript confirm-cover.scpt", true),
        tool("t6", "Read", "c.png", false),
        tool("t7", "Bash", "osascript confirm-cover.scpt --retry", false),
        say("a3", "Checking the four sizes it is shared at."),
        tool("t8", "Read", "c.png", false),
        tool("t9", "Read", "d.png", false),
        tool("t10", "Read", "a.png", false),
        tool("t11", "Read", "e.png", false),
        say("a4", "The cover is set and the caption is in. It is ready to share."),
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.folder = Some(folder.to_string_lossy().into_owned());
        pane.items = items.clone();
        pane.snapshot.items = items;
    }
}
#[cfg(any(test, feature = "tooling"))]
/// A finished reply that links its renders (1 Dec 2026, step_pictures::reply_link_strip): `a.png` by a file URL, `b.png`
/// and `c.png` by relative paths, and `gone.png`, which is not there and stays a link. The pictures are whatever PNGs
/// sit in `<temp>/locust-scene-pictures`, as for `thread-pictures`.
pub(super) fn reply_link_pictures_scene(s: &mut State) {
    ledger_scene(s, false, false);
    let folder = std::env::temp_dir().join("locust-scene-pictures");
    let a = format!("file://{}", folder.join("a.png").to_string_lossy());
    let reply = format!(
        "Task 2 is done. Two rounds, each looked at full size next to the reference frames.\n\n- Round 1: [lineup-1.png]({a})\n- Round 2: [lineup-2.png](b.png), with Claufari as one word\n- Locust alone: [round-4.png](c.png)\n- Larynx: [round-5.png](gone.png)\n\nLocust and Larynx no longer copy the reel's compositions."
    );
    let items = vec![
        ledger::Item::User("Do task 2 and show me the lineups.".into()),
        ledger::Item::Assistant { item_id: "a1".into(), text: reply, r#final: true },
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.folder = Some(folder.to_string_lossy().into_owned());
        pane.items = items.clone();
        pane.snapshot.items = items;
    }
}
#[cfg(any(test, feature = "tooling"))]
/// A finished reply with links (COLIN-ASKS row 37, 6 Dec 2026): a web link, a GitHub link and a link in an inline-maths
/// paragraph, drawn in the reply's ink with a hairline underline. No inline code spans: Linux CI (lavapipe) places their
/// mono glyphs a subpixel away from the Mac's, 0.22% of this picture on 7 Dec. That paths stay in their sentence with
/// nothing listed under the reply (row 38) is held by reply_file_rows_tests on the element tree instead.
pub(super) fn reply_links_scene(s: &mut State) {
    ledger_scene(s, false, false);
    // The locked picture is the Mac's (mic beside Send), on Linux CI too, as thread-rich's is.
    s.voice = crate::voice_panel::Panel::picture();
    let reply = "The link colour now follows the [design notes](https://example.com/design/quiet) and the \
        [issue on GitHub](https://github.com/example/app/issues/37).\n\nThe width check is $w \\le 1215$, as the \
        [window notes](https://example.com/window) say.\n\nNothing else moved."
        .to_string();
    let items = vec![
        ledger::Item::User("Fix the link colour and tell me where.".into()),
        ledger::Item::Assistant { item_id: "a1".into(), text: reply, r#final: true },
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = items.clone();
        pane.snapshot.items = items;
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn reply_links_light_scene(s: &mut State) {
    reply_links_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_rich_open_scene(s: &mut State) {
    thread_rich_scene(s);
    for key in [
        "synthetic-ledger/group/thought:3",
        "synthetic-ledger/thought:3",
        "synthetic-ledger/command",
        "synthetic-ledger/helper",
    ] {
        s.activity_open.insert(key.into(), true);
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_rich_open_light_scene(s: &mut State) {
    thread_rich_open_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_rich_light_scene(s: &mut State) {
    thread_rich_scene(s);
    s.appearance = Some(false);
}

// The native engine, synthetic: a native-run Codex conversation streaming, a teammate that runs in Locust for now, and
// a native-marked row in Recent. No data folder is read.
#[cfg(any(test, feature = "tooling"))]
pub(super) fn native_scene(s: &mut State, live: bool) {
    ledger_scene(s, live, false);
    s.engine = Some(Kind::Native);
    if let Some(t) = s.teammates.get_mut(1) {
        t.runs_in = native::IN_LOCUST.into();
    }
    if let Some(row) = s.recent.get_mut(0) {
        row.started_by = "native".into();
        row.teammate = "Codex".into();
        row.title = "Continue the native preview".into();
    }
    if live {
        // This window started the turn, so Stop shows.
        s.own_turn = Some(OwnTurn {
            conversation: "synthetic-ledger".into(),
            tip: Some("synthetic-ledger".into()),
            before: None,
        });
        live_streaming(s);
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn native_scene_idle(s: &mut State) {
    native_scene(s, false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn native_scene_live(s: &mut State) {
    native_scene(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ledger_transcript_scene(s: &mut State) {
    ledger_scene(s, false, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ledger_live_scene(s: &mut State) {
    ledger_scene(s, true, false);
    live_streaming(s);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ledger_transcript_light_scene(s: &mut State) {
    ledger_scene(s, false, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn ledger_live_light_scene(s: &mut State) {
    ledger_scene(s, true, true);
    live_streaming(s);
}

#[cfg(any(test, feature = "tooling"))]
/// One runtime event as the ledger records it, for a scene's live line.
pub(super) fn live_event(kind: &str, payload: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "type": kind, "occurredAt": "2026-11-26T12:00:00.000Z", "payload": payload })
}

/// Scene constructors and their live clocks use the very same virtual
/// wall time when a mounted test explicitly pins it. The ordinary picture
/// tool still uses the real wall clock.
#[cfg(any(test, feature = "tooling"))]
fn scene_wall_now() -> chrono::DateTime<chrono::Utc> {
    #[cfg(test)]
    if let Some(ms)=crate::messages::TEST_NOW_MS.get() {
        return chrono::DateTime::from_timestamp_millis(ms).expect("fixture wall time");
    }
    chrono::Utc::now()
}

#[cfg(any(test, feature = "tooling"))]
/// The live line a running turn shows, read from the runtime's own events by the same projection the real reader
/// uses (`thread_view::live_line_in`, ledger.rs), the turn started `ago` seconds back so its clock reads as a turn's
/// does. A scene that set `running` without this draws no live line, so no orb: the gap Big Brother's audit found in
/// `ledger-live` and `native-live` (REVIEW-visual-live-rust-2026-11-26.md, finding 3).
pub(super) fn live_from(s: &mut State, events: &[serde_json::Value], ago: i64) {
    let started = (scene_wall_now() - chrono::Duration::seconds(ago)).to_rfc3339();
    if let Some(pane) = s.ledger.as_mut() {
        pane.snapshot.live = locust_core::thread_view::live_line_in(events, true, &started, false, None, false);
    }
}

#[cfg(any(test, feature = "tooling"))]
/// `ledger_scene`'s live turn as the runtime reported it: the plan on its second step and the answer still arriving.
fn live_streaming(s: &mut State) {
    live_from(s, &[
        live_event("run.started", serde_json::json!({})),
        live_event("plan.updated", serde_json::json!({ "plan": { "plan": [
            { "step": "Read the input", "status": "completed" },
            { "step": "Summarize the result", "status": "in_progress" },
        ] } })),
        live_event("message.delta", serde_json::json!({ "itemId": "synthetic-answer", "final": false })),
    ], 23);
}

// --- P4 conversation organization scenes ---

#[cfg(any(test, feature = "tooling"))]
fn org_base(s: &mut State, light: bool) {
    team_scene(s);
    s.appearance = Some(!light);
    s.org.pins = vec!["sample-2".into(), "sample-1".into()];
    s.org
        .titles
        .insert("sample-1".into(), "Pinned deploy notes".into());
    s.org.settled.insert(
        "sample-4".into(),
        settled::SettledEntry {
            at: "2026-11-09T12:00:00.000Z".into(),
            until: None,
        },
    );
    s.org.groups = vec![org::Group::new(
        "grp_locust".into(),
        "Locust".into(),
        "2026-11-01T00:00:00.000Z".into(),
        String::new(),
        None,
    )];
    s.org.members.insert(
        "sample-3".into(),
        org::GroupMembership {
            group_id: "grp_locust".into(),
            at: None,
        },
    );
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_sidebar_scene(s: &mut State) {
    org_base(s, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_sidebar_light_scene(s: &mut State) {
    org_base(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_search_scene(s: &mut State) {
    org_base(s, false);
    s.sidebar_query.replace_text("deploy");
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_search_light_scene(s: &mut State) {
    org_search_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_find_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    if let Some(conversation) = s.conversations.get_mut("codec") {
        conversation.turns = vec![
            ("You".into(), "Why did the deploy stop last night?".into()),
            ("Codec".into(), "The deploy failed at its last step. Deploy again once the disk has room.".into()),
        ];
    }
    s.find_open = true;
    s.find_query.replace_text("deploy");
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_find_light_scene(s: &mut State) {
    org_find_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_palette_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    s.palette_open = true;
    let missions = sidebar_missions_now(s);
    s.palette_actions = default_palette_actions(&missions, false, active_record_mission_id(s).is_some());
    s.palette_query.replace_text("");
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_palette_light_scene(s: &mut State) {
    org_palette_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_beside_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    s.beside = Some(beside::BesideState {
        mission_id: "sample-2".into(),
        title: "Count from 1 to 150.".into(),
        owner_name: Some("Sable".into()),
        items: vec![
            ledger::Item::User("Count from 1 to 150.".into()),
            ledger::Item::Assistant { item_id: "count".into(), text: "Counting **one line** at a time, as `count.sh` does:\n\n1. one\n2. two\n3. three".into(), r#final: true },
        ],
        ..Default::default()
    });
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn org_beside_light_scene(s: &mut State) {
    org_beside_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn diagram_scene(s: &mut State) {
    ledger_scene(s, false, false);
    if let Some(pane) = &mut s.ledger {
        pane.items = vec![
            ledger::Item::User("Draw how a deploy runs.".into()),
            ledger::Item::Assistant {
                item_id: "diagram-example".into(),
                r#final: true,
                text: "Here is how a deploy runs:\n\n```mermaid\ngraph LR\n  A[Push] --> B[Tests] --> C[Staging]\n```\n\nStaging goes first.\n\n```mermaid\nkanban\n  todo[Todo]\n    Tag the release\n  doing[In progress]\n    Run the tests\n  done[Done]\n    Merge the fix\n```\n".into(),
            },
        ];
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn diagram_light_scene(s: &mut State) {
    diagram_scene(s);
    s.appearance = Some(false);
}

/// The kinds that are not boxes and arrows: a tree of files and a packet's fields.
#[cfg(any(test, feature = "tooling"))]
pub(super) fn diagram_kinds_scene(s: &mut State) {
    diagram_scene(s);
    if let Some(pane) = &mut s.ledger {
        pane.items[0] = ledger::Item::User("Show me the files and the header.".into());
    }
    if let Some(ledger::Item::Assistant { text, .. }) = s.ledger.as_mut().and_then(|pane| pane.items.last_mut()) {
        *text = "The files:\n\n```mermaid\ntreeView-beta\n  src/\n    main.rs ## where it starts\n    ui/\n      list.rs :::highlight ## changed today\n  README.md\n```\n\n```mermaid\npacket-beta\n  title Header\n  0-3: \"Version\"\n  4-7: \"Length\"\n  8-31: \"Data\"\n```\n".into();
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn diagram_kinds_light_scene(s: &mut State) {
    diagram_kinds_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn math_scene(s: &mut State) {
    ledger_scene(s, false, false);
    if let Some(pane) = &mut s.ledger {
        pane.items = vec![
            ledger::Item::User("Show the linear algebra.".into()),
            ledger::Item::Assistant {
                item_id: "math-example".into(),
                r#final: true,
                text: "The first coefficient is $c_1 = y$, and the whole system is\n\n$$\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}$$\n\nMoney like $5 and $10 stays prose.".into(),
            },
        ];
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn math_light_scene(s: &mut State) {
    math_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn documents_scene(s: &mut State) {
    file_viewer_scene(s);
    if let Some(pane) = &mut s.ledger {
        pane.items.push(ledger::Item::Assistant {
            item_id: "documents-example".into(),
            r#final: true,
            text: "Attached: notes.pdf, budget.xlsx, Brief.docx. Diagram and math above.".into(),
        });
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn documents_light_scene(s: &mut State) {
    documents_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn reply_code_scene(s: &mut State) {
    ledger_scene(s, false, false);
    if let Some(pane) = &mut s.ledger {
        pane.items = vec![ledger::Item::User("Show the code and the file reference.".into()), ledger::Item::Assistant {
            item_id: "reply-code".into(), r#final: true,
            text: "The total now keeps the original price.\n\n```ts\nconst total = items.reduce((sum, item) => sum + item.price, 0);\nexport default \"done\"; // keep every character\n```\n\nRead [src/cart.ts:12-18](src/cart.ts:12-18) for the calculation.".into() }];
        pane.snapshot.context = Some(context_usage::Reading {
            used: 164000,
            window: 200000,
            percent: 82,
        });
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn reply_code_light_scene(s: &mut State) {
    reply_code_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn file_viewer_scene(s: &mut State) {
    reply_code_scene(s);
    s.file_view = Some((
        reply_actions::FileTarget {
            path: "src/cart.ts".into(),
            start: 12,
            end: 18,
        },
        Ok((1..=22)
            .map(|n| format!("// line {n}: synthetic file reader fixture"))
            .collect::<Vec<_>>()
            .join("\n")),
    ));
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn file_viewer_light_scene(s: &mut State) {
    file_viewer_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn file_viewer_code_scene(s: &mut State) {
    reply_code_scene(s);
    let body = r#"import { formatPrice } from "./money"

// The total now keeps the original price, so a refund can find it again.
export interface Item {
  id: string
  price: number
  quantity: number
}

export function total(items: Item[], discount = 0): number {
  const sum = items.reduce((running, item) => running + item.price * item.quantity, 0)
  return Math.max(0, sum - discount)
}

export function receiptLine(item: Item): string {
  return `${item.quantity} x ${item.id} at ${formatPrice(item.price)} each, kept at its original price for refunds and for the monthly report`
}

export default "done" // keep every character
"#;
    s.file_view = Some((
        reply_actions::FileTarget { path: "src/cart.ts".into(), start: 10, end: 13 },
        Ok(body.into()),
    ));
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn file_viewer_code_light_scene(s: &mut State) {
    file_viewer_code_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn recovery_scene(s: &mut State) {
    reply_code_scene(s);
    if let Some(pane) = &mut s.ledger {
        pane.items.truncate(1);
        pane.snapshot.recovery = Some(recovery::Offer::Resume {epoch:3,note:"One action started and never reported an outcome, so whether it took effect is unknown.".into(),unverified:vec!["command: npm publish".into()]});
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn recovery_light_scene(s: &mut State) {
    recovery_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// A turn whose plan ran out: the warning, Locust's note, and the card that carries it on.
pub(super) fn carry_on_scene(s: &mut State) {
    reply_code_scene(s);
    if let Some(pane) = &mut s.ledger {
        pane.items.truncate(2);
        pane.items.push(ledger::Item::Note { level: "warning".into(), text: "You've hit your usage limit. Upgrade to Pro or try again in 3 hours.".into() });
        pane.items.push(ledger::Item::CarryOn { conversation_id: "mission_scene".into(), from: "codex".into(), why: "plan".into() });
        pane.snapshot.running = false;
        pane.after_tip = None;
    }
    s.flight = None;
    s.carry_offer = Some(("claude".into(), None, None));
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn carry_on_light_scene(s: &mut State) {
    carry_on_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The newest turn hit its limit and nobody can carry it on: Codex is the only agent on the computer.
pub(super) fn limit_alone_scene(s: &mut State) {
    use locust_core::agents::{Auth, Found, Probe};
    reply_code_scene(s);
    if let Some(pane) = &mut s.ledger {
        pane.items.truncate(2);
        pane.items.push(ledger::Item::Limit { kind: "quota-exhausted".into(), text: "5-hour window 100% used \u{b7} resets 2026-12-01T03:30:00.000Z".into() });
        pane.items.push(ledger::Item::CarryOn { conversation_id: "mission_scene".into(), from: "codex".into(), why: "plan".into() });
        pane.snapshot.turn_metas = vec![ledger::Metadata { mission_id: "mission_scene".into(), runtime: "codex".into(), ..Default::default() }];
        pane.snapshot.running = false;
        pane.after_tip = None;
    }
    s.flight = None;
    s.carry_offer = None;
    s.scene_live_now_ms = Some(1_796_083_200_000);
    s.settings_panel.agents = Some(vec![Found {
        id: "codex".into(), display_name: "Codex CLI".into(), installed: true, version: None, auth: Auth::Authenticated, ready: true,
        status: Probe::Ready, unsupported_note: None, through_cli: true, checking: false,
    }]);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn limit_alone_light_scene(s: &mut State) {
    limit_alone_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn people_scene(s: &mut State) {
    team_scene(s);
    seed_picture_agents(s);
    crate::pages::show(s, crate::pages::Page::Team);
    s.people_panel.entry = serde_json::json!({"teammateId":"codec"});
    // The ages read this fixture time, not the wall clock: 1 Dec 2026, when every row reads "3 weeks ago" as Electron's capture does.
    s.scene_live_now_ms = Some(1_796_083_200_000);
    s.people_panel.team = serde_json::json!({"schemaVersion":1,"teammates":[
        {"teammateId":"codec","name":"Codec","role":"Code & Migrations","route":{"runtime":"codex","model":"gpt-6.1-sol","mode":"accept-edits","effort":"high"}},
        {"teammateId":"argon","name":"Argon","role":"Code & Migrations","route":{"runtime":"antigravity","model":"gemini-3.8-flash","mode":"auto"}},
        {"teammateId":"scout","name":"Scout","role":"Custom","route":{"runtime":"opencode","model":"opencode/deepseek-v4.1-flash-free","mode":"ask"}}
    ],
    // Whose each of team_scene's four conversations is, as Electron's reference gives them (scripts/electron-refs.mjs
    // RECENT and `owners`): without them every card said Runs 0, never, and no Recent.
    "missionOwners":{"sample-1":"scout","sample-2":"argon","sample-3":"codec","sample-4":"scout"},
    "settings":{}});
    s.people_panel.fields = [
        "Codec",
        "Code & Migrations",
        "Read before you change. Run what proves it.",
        "codex",
        "gpt-6.1-sol",
        "high",
        "ask",
        "/Users/locust/Documents/Locust",
    ]
    .iter()
    .map(|t| {
        let mut e = TextEdit::default();
        e.replace_text(*t);
        e
    })
    .collect();
}
#[cfg(any(test, feature = "tooling"))]
/// The teammate editor open on Codec, with the look picker: a violet ghost with a mouth, its screen turned off,
/// Terminal faces on (notes/LOOK-NOTES.md).
pub(super) fn team_look_scene(s: &mut State) {
    people_scene(s);
    s.settings_panel.settings.terminal_faces = true;
    s.people_panel.team = serde_json::json!({"schemaVersion":1,"teammates":[
        {"teammateId":"codec","name":"Codec","hue":"violet","role":"Code & Migrations","route":{"runtime":"codex","model":"gpt-6.1-sol","mode":"accept-edits","effort":"high"},
         "avatar":{"headwear":1,"accessory":2,"mouth":0,"bot":{"shape":"ghost","face":"mouth","screen":false}}},
        {"teammateId":"argon","name":"Argon","hue":"teal","role":"Code & Migrations","route":{"runtime":"antigravity","model":"gemini-3.8-flash","mode":"auto"}}
    ],"settings":{}});
    crate::people_panel::edit(s, Some("codec"));
    s.people_panel.editing = Some("codec".into());
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn team_look_light_scene(s: &mut State) {
    team_look_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn people_light_scene(s: &mut State) {
    people_scene(s);
    s.appearance = Some(false);
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn memory_scene(s: &mut State) {
    team_scene(s);
    crate::pages::show(s, crate::pages::Page::Team);
    s.people_panel.memory_tab = true;
    s.people_panel
        .note
        .replace_text("Lead with the result. Read before changing code.");
    s.people_panel.team = serde_json::json!({"settings":{"aboutYouSuggestions":[{"id":"ays_demo","text":"Keep verification explicit.","by":"Codec","at":"2026-11-10T12:00:00Z"}]}});
    s.people_panel.memories = serde_json::json!({"schemaVersion":1,"memories":[{"memoryId":"mem_example","text":"The native suite passes 338 tests.","name":"native-suite","previousText":"The native suite passes 324 tests.","by":{"name":"Codec"},"scope":"workspace","status":"kept","enabled":true}],"forgotten":[{"memory":{"memoryId":"mem_old","text":"Use the previous build folder.","scope":"workspace","workspaceName":"locust","status":"kept"},"forgottenAt":"2026-11-20T15:00:00.000Z","forgottenBy":{"name":"Codec","teammateId":"codec"}}]});
}
#[cfg(any(test, feature = "tooling"))]
/// The bottom of the Memory screen: Recently forgotten with who, when and where, and the Forget card (A1.8).
pub(super) fn memory_forget_scene(s: &mut State) {
    memory_scene(s);
    s.people_panel.team = serde_json::json!({"settings":{}});
    s.home.folder_path = Some("/Users/you/work/locust".into());
    s.people_panel.memories["memories"] = serde_json::json!([{"memoryId":"mem_example","text":"The native suite passes 338 tests.","by":{"name":"Codec"},"scope":"global","status":"kept","enabled":true}]);
    s.people_panel.confirming_clear = Some("workspace");
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn memory_light_scene(s: &mut State) {
    memory_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn keychain_note_scene_dark(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    // Scene forces the note so snaps show copy. Live gating: may_ask_on_this_os + keeps_key.
    let _ = crate::keychain_note::may_ask_on_this_os();
    s.keychain_asking = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn keychain_note_scene_light(s: &mut State) {
    keychain_note_scene_dark(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// Every control of Locust's kit (look::gallery), the exit test of round C1.
pub(super) fn kit_scene(s: &mut State) {
    s.demo = true;
    s.gallery = true;
    s.appearance = Some(true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn kit_light_scene(s: &mut State) {
    s.demo = true;
    s.gallery = true;
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// Every icon and agent mark, and the Locust lockup (look::gallery::icons_view), the exit test of round C2.
pub(super) fn icons_scene(s: &mut State) {
    s.demo = true;
    s.icon_gallery = true;
    s.appearance = Some(true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn icons_light_scene(s: &mut State) {
    s.demo = true;
    s.icon_gallery = true;
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The message box's mode menu, open over the composer.
pub(super) fn mode_menu_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.mode_menu = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn mode_menu_light_scene(s: &mut State) {
    mode_menu_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The message box's + menu, open.
pub(super) fn plus_menu_scene(s: &mut State) {
    composer_base_scene(s, false);
    s.plus_menu = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn plus_menu_light_scene(s: &mut State) {
    plus_menu_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The Conversations screen (Ctrl 1): a three-turn conversation, one running, one failed, two picked for deleting.
pub(super) fn missions_scene(s: &mut State) {
    team_scene(s);
    if crate::pages::is(s, crate::pages::Page::Home) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    let at = |minutes: i64| (scene_wall_now() - chrono::Duration::minutes(minutes)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let turns: [(&str, Option<&str>, &str, &str, &str, &str, &str, i64, i64); 7] = [
        ("m_ship", Some("m_signup"), "Good, ship it", "codec", "codex", "account-default", "completed", 41, 40),
        ("m_live", None, "Review the native preview", "argon", "antigravity", "Gemini 3.8 Flash", "running", 9, 2),
        ("m_signup", Some("m_login"), "Now the signup page", "codec", "codex", "account-default", "completed", 52, 50),
        ("m_login", None, "Fix the login redirect on the dashboard", "codec", "codex", "account-default", "completed", 64, 61),
        ("m_crm", None, "Tidy the CRM export", "scout", "opencode", "deepseek-v4.1-flash-free", "completed", 300, 296),
        ("m_fail", None, "Check the conversation sidebar", "codec", "codex", "account-default", "failed", 1_500, 1_499),
        ("m_old", None, "A longer conversation title that should end in an ellipsis before the columns", "scout", "opencode", "deepseek-v4.1-flash-free", "completed", 9_000, 8_990),
    ];
    s.recent.clear();
    s.ledger_summaries.clear();
    for (id, parent, words, owner, runtime, model, state, created, updated) in turns {
        s.recent.push(ConversationRow {
            id: id.into(),
            teammate: owner.into(),
            title: words.into(),
            started_by: "the person".into(),
            state: state.into(),
            updated: at(updated),
        });
        s.ledger_summaries.insert(
            id.into(),
            ledger::Summary {
                mission_id: id.into(),
                title: words.into(),
                words: words.into(),
                parent: parent.map(str::to_owned),
                runtime: runtime.into(),
                model: model.into(),
                created_at: at(created),
                updated: at(updated),
                failed: state == "failed",
                ..Default::default()
            },
        );
        s.mission_owners.insert(id.into(), owner.into());
    }
    crate::missions_screen::open(s);
    s.missions.running.insert("m_live".into());
    s.missions.picked = ["m_crm".to_owned(), "m_fail".to_owned()].into_iter().collect();
}

#[cfg(any(test, feature = "tooling"))]
/// The sidebar with one conversation another app started (a plug before its title, the Conversation source menu) and
/// one waiting on the person (first, under Needs you, amber).
pub(super) fn sidebar_sources_scene(s: &mut State) {
    team_scene(s);
    s.ledger_summaries.insert("sample-1".into(), ledger::Summary {
        mission_id: "sample-1".into(), title: "A real Markdown answer".into(), started_by_kind: Some("mcp".into()),
        created_at: "2026-11-08T21:23:37.380Z".into(), updated: "2026-11-08T21:23:37.380Z".into(), ..Default::default()
    });
    s.home.waiting_for.insert("sample-4".into(), "A decision".into());
}

#[cfg(any(test, feature = "tooling"))]
/// The same, its source list open over the window.
pub(super) fn sidebar_sources_open_scene(s: &mut State) {
    sidebar_sources_scene(s);
    s.sidebar_source_open = true;
}

#[cfg(any(test, feature = "tooling"))]
/// Memories learned on the first and newest turns, with the first disclosure open.
pub(super) fn thread_memories_scene(s: &mut State) {
    team_scene(s);
    s.people_panel.memories = serde_json::json!({"memories":[
        {"missionId":"memory-first","by":{"name":"Wren"},"text":"Tests run before a commit.","status":"kept"},
        {"missionId":"memory-last","by":{"name":"Wren"},"text":"Uses tabs.","status":"kept"}
    ]});
    let header=s.teammates[0].clone();
    let items=vec![ledger::Item::User("Remember the test command.".into()),ledger::Item::Assistant{item_id:"memory-a".into(),text:"Remembered for this project.".into(),r#final:true},ledger::Item::User("What else should stay?".into()),ledger::Item::Assistant{item_id:"memory-b".into(),text:"Your indentation preference.".into(),r#final:true}];
    s.ledger=Some(LedgerPane{cold_tip:None,header,conversation:Conversation{conversation_id:Some("memory-first".into()),turns:vec![]},items,dir:Default::default(),worker:None,snapshot:ledger::Snapshot{turn_metas:["memory-first","memory-last"].into_iter().map(|id|ledger::Metadata{mission_id:id.into(),..Default::default()}).collect(),tip:"memory-last".into(),..Default::default()},due:0.0,loading:false,after_tip:None,after_tip_deadline:None,backoff:0.0});
    s.activity_open.insert("turn-memory-memory-first".into(),true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn picker_names_scene(s: &mut State) {
    models_scene(s);
    s.models.insert("codec".into(), vec![engine::Models {runtime:"opencode".into(),teammate:None,model:None,effort:None,models:vec![
        engine::Model{id:"muse-spark-1.3-contributor-free".into(),name:"muse-spark-1.3-contributor-free".into(),efforts:vec![]},
        engine::Model{id:"cursor-grok-4.6-high".into(),name:"Cursor Grok 4.6".into(),efforts:vec![]},
        engine::Model{id:"account-default".into(),name:"Account default".into(),efforts:vec![]}
    ]}]);
}

#[cfg(any(test, feature = "tooling"))]
/// The finished conversation's Save entrance and the asks it handed out, without reading a real ledger.
pub(super) fn reviews_handed_scene(s: &mut State) {
    ledger_scene(s, false, false);
    let mission = "synthetic-ledger";
    let pane = s.ledger.as_mut().unwrap();
    pane.items = vec![ledger::Item::User("Check the release and review the migration.".into()), ledger::Item::Assistant { item_id: "reply".into(), text: "I handed out the checks. Their conversations are below.".into(), r#final: true }];
    pane.snapshot.turn_metas = vec![ledger::Metadata { mission_id: mission.into(), prompt: "Check the release and review the migration.".into(), ..Default::default() }];
    for (id, who, task, running) in [("check", "Codec", "Check the release tests.", true), ("review", "Argon", "Review the migration.", false)] {
        let target = format!("synthetic-{id}");
        let message_id = format!("msg-{id}");
        pane.snapshot.peer_links.push((mission.into(), ledger::PeerLink { direction: "posted".into(), message_id: message_id.clone(), peer_teammate_id: id.into(), occurred_at: String::new() }));
        s.workroom_messages.insert(message_id.clone(), locust_core::workroom::Message {
            message_id: message_id.clone(), sequence: 0,
            from: locust_core::workroom::Party { teammate_id: pane.header.id.clone(), name: pane.header.name.clone() }, from_mission: mission.into(),
            to: locust_core::workroom::Party { teammate_id: id.into(), name: who.into() }, text: task.into(), posted_at: "2026-11-21T12:00:00Z".into(), observed: None,
        });
        s.ledger_summaries.insert(target.clone(), ledger::Summary { mission_id: target, running, peer_links: vec![ledger::PeerLink { direction: "received".into(), message_id, peer_teammate_id: pane.header.id.clone(), occurred_at: String::new() }], ..Default::default() });
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn reviews_save_scene(s: &mut State) {
    reviews_handed_scene(s);
    s.row_menu = Some(crate::context_menu::MenuState { x: 850.0, y: 100.0, title: "Conversation actions".into(), target: "synthetic-ledger".into(), anchor: None, items: crate::header_menu::items(s), armed: None, open_sub: None, ..Default::default() });
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn reviews_live_scene(s: &mut State) {
    ledger_scene(s, true, false);
    live_from(s, &[], 0);
}

// --- A running turn, state by state (Live 1, REVIEW-visual-live-rust-2026-11-26.md "What I could not render") ---
//
// Each scene is one moment of a real turn, built from the runtime events that moment would have recorded: the items
// come from the ledger's own reader (`Transcript::apply`) and the live line from the live projection
// (`thread_view::live_line_in`), so a scene draws what the app would draw for that turn, not a hand-made picture.

#[cfg(any(test, feature = "tooling"))]
/// A turn running `events` after the person said `prompt`, read the way a ledger of them is read.
fn live_turn(s: &mut State, prompt: &str, events: &[serde_json::Value], ago: i64) {
    ledger_scene(s, true, false);
    let mut transcript = ledger::Transcript::default();
    transcript.apply(events.iter().enumerate().map(|(n, e)| {
        let mut e = e.clone();
        e["sequence"] = n.into();
        serde_json::json!({ "event": e })
    }).collect());
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
    }
    live_from(s, events, ago);
}

#[cfg(any(test, feature = "tooling"))]
/// Thinking, with nothing open yet: the model reasoning before its first call.
pub(super) fn live_thinking_scene(s: &mut State) {
    live_turn(s, "Why does total() return the wrong amount?", &[
        live_event("run.started", serde_json::json!({})),
        live_event("step.started", serde_json::json!({ "itemId": "thought", "stepKind": "reasoning", "itemType": "reasoning" })),
    ], 4);
}

#[cfg(any(test, feature = "tooling"))]
/// A shell command open: the tests running.
pub(super) fn live_shell_scene(s: &mut State) {
    live_turn(s, "Run the tests and tell me what fails.", &[
        live_event("run.started", serde_json::json!({})),
        live_event("tool.started", serde_json::json!({ "itemId": "command", "name": "Bash", "toolKind": "tool_use", "command": "npm test" })),
    ], 9);
}

#[cfg(any(test, feature = "tooling"))]
/// A read open: a file being read.
pub(super) fn live_read_scene(s: &mut State) {
    live_turn(s, "Read the cart and explain total().", &[
        live_event("run.started", serde_json::json!({})),
        live_event("tool.started", serde_json::json!({ "itemId": "read", "name": "Read", "toolKind": "tool_use", "command": "src/cart.py" })),
    ], 6);
}

#[cfg(any(test, feature = "tooling"))]
/// A subagent out: a helper sent off to review.
pub(super) fn live_subagent_scene(s: &mut State) {
    live_turn(s, "Have a helper review the migration.", &[
        live_event("run.started", serde_json::json!({})),
        live_event("tool.started", serde_json::json!({ "itemId": "helper", "name": "Task", "toolKind": "tool_use", "command": "Review the migration" })),
    ], 31);
}

#[cfg(any(test, feature = "tooling"))]
/// Stopping: the person pressed Stop on a running command and the stop has not landed yet (Composer.tsx
/// `cancelling`: the square stays, its beam still).
pub(super) fn live_stopping_scene(s: &mut State) {
    live_shell_scene(s);
    s.own_turn = Some(OwnTurn { conversation: "synthetic-ledger".into(), tip: Some("synthetic-ledger".into()), before: None });
    // A stop that never answers, so the scene holds the moment between the press and its landing.
    s.stopping.request("synthetic-ledger".to_owned(), |id| {
        std::thread::sleep(std::time::Duration::from_secs(3600));
        (id, Ok(String::new()))
    });
}

#[cfg(any(test, feature = "tooling"))]
/// A turn that hit its usage limit: what the runtime said, then the limit, and nothing running.
pub(super) fn live_limit_scene(s: &mut State) {
    ledger_scene(s, false, false);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![
            ledger::Item::User("Fix the failing test in tests/test_cart.py.".into()),
            ledger::Item::Assistant { item_id: "said".into(), text: "I'll start with the test file.".into(), r#final: true },
            ledger::Item::Limit { kind: "usage-limit".into(), text: "You've hit your usage limit · resets 2026-11-26T01:30:00.000Z".into() },
        ];
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.failed = true;
        pane.snapshot.live = None;
    }
    s.flight = None;
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
}

#[cfg(any(test, feature = "tooling"))]
/// The first moment after Send in a conversation whose record does not exist yet: the older thread, with this
/// window's send in flight (REVIEW finding 4).
pub(super) fn live_after_send_scene(s: &mut State) {
    composer_base_scene(s, false);
    if let Some(conversation) = s.conversations.get_mut("codec") {
        conversation.conversation_id = Some("after-send".into());
    }
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: Some("after-send".into()),
        header: s.teammates.first().cloned(),
        after_tip: None,
        message: None,
    });
    s.own_turn = Some(OwnTurn { conversation: "after-send".into(), tip: Some("after-send".into()), before: None });
    s.draft.replace_text("");
    s.status = "Codec: Working…".into();
    s.status_tone = StatusTone::Green;
}

#[cfg(test)]
#[path = "live_scenes_tests.rs"]
mod live_scenes_tests;

#[cfg(test)]
#[path = "thread_stop_scene_tests.rs"]
mod thread_stop_scene_tests;

#[cfg(test)]
#[path = "thread_rich_running_tests.rs"]
mod thread_rich_running_tests;

#[cfg(test)]
#[path = "thread_next_details_tests.rs"]
mod thread_next_details_tests;

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-next` scene's reply: a finished answer that ends in two suggested tasks, the second with a
/// brief long enough to be cut at two lines. scripts/electron-refs.mjs's `thread-next` turn carries the same words.
pub(super) const THREAD_NEXT_PROMPT: &str = "Clean up the update images.";
#[cfg(any(test, feature = "tooling"))]
pub(super) const THREAD_NEXT_REPLY: &str = "Done: the update images are cleaned up after an install.\n\n<locust-next>\n\
Clean the Linux cache too :: Do the same for the AppImage cache, keeping the one waiting to install.\n\
Tell people in What's new :: Add a line to the next changelog saying old updates no longer pile up after an install, \
which folders were touched, how much space each one gave back, and that the one waiting to install is always kept.\n\
</locust-next>";

#[cfg(any(test, feature = "tooling"))]
/// A finished turn whose reply suggests two tasks (NextSteps.tsx's cards), dark: the suggested-task card's scene.
pub(super) fn thread_next_scene(s: &mut State) {
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let items = vec![
        ledger::Item::User(THREAD_NEXT_PROMPT.into()),
        ledger::Item::Assistant { item_id: "reply-next".into(), r#final: true, text: THREAD_NEXT_REPLY.into() },
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = items.clone();
        pane.snapshot.items = items;
        pane.snapshot.running = false;
        // electron-refs.mjs opens this completed mission from history. App.tsx:691–692,10679 passes
        // the restored record, which Thread.tsx:2186–2192 closes with its receipt.
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: pane.snapshot.tip.clone(),
            prompt: THREAD_NEXT_PROMPT.into(),
            runtime: pane.header.runtime.clone().unwrap_or_default(),
            model: pane.header.model.clone().unwrap_or_default(),
            created_at: "2026-11-08T21:24:00.000Z".into(),
            ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

// electron-refs.mjs:394–409 gives history the synthetic turn before it is opened.
#[cfg(any(test, feature = "tooling"))]
fn list_restored_picture_turn(s: &mut State) {
    let Some(pane) = &s.ledger else { return };
    let Some(turn) = pane.snapshot.turn_metas.first() else { return };
    s.recent.insert(0, ConversationRow {
        id: turn.mission_id.clone(),
        title: turn.prompt.clone(),
        teammate: pane.header.name.clone(),
        started_by: "the person".into(),
        state: "completed".into(),
        updated: turn.created_at.clone(),
    });
}

// The context-menu twins in electron-refs.mjs use this completed Claude turn and its /context estimate.
#[cfg(any(test, feature = "tooling"))]
fn context_menu_picture(s: &mut State, light: bool, dropdown: bool) {
    use locust_core::claude_context::{ClaudeContextBreakdown, ContextCategory};
    use locust_core::context_usage::Reading;

    ledger_scene(s, false, light);
    let prompt = "Summarize this context fixture.";
    let reply = "The synthetic context fixture is ready.";
    let reading = Reading { used: 118_000, window: 400_000, percent: 30 };
    let tip = "synthetic-ledger";
    let at = "2026-11-08T21:24:00.000Z";
    s.teammates[0].runtime = Some("claude".into());
    s.teammates[0].model = Some("sonnet".into());
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let pane = s.ledger.as_mut().expect("ledger_scene makes a conversation");
    pane.header = s.teammates[0].clone();
    pane.items = vec![
        ledger::Item::User(prompt.into()),
        ledger::Item::Assistant { item_id: "context-answer".into(), r#final: true, text: reply.into() },
    ];
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
        before_item: 0, first_at: Some(at.into()), last_at: Some(at.into()),
    }];
    pane.snapshot.turn_metas = vec![ledger::Metadata {
        mission_id: tip.into(), prompt: prompt.into(), runtime: "claude".into(),
        model: "sonnet".into(), created_at: at.into(), ..Default::default()
    }];
    pane.snapshot.context = Some(reading.clone());
    // The Electron fixture reopens a saved mission (App.tsx:10720–10724). Real snapshots get this
    // local label during ledger polling; use the same fixed wall time as the Electron DOM dump here.
    pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
    s.ledger_restored = true;
    s.recent.insert(0, ConversationRow {
        id: tip.into(), title: prompt.into(), teammate: "Codec".into(),
        started_by: "the person".into(), state: "completed".into(), updated: at.into(),
    });
    s.runtime_commands.by_runtime.insert("claude".into(), vec![locust_core::runtime_commands::CommandInfo {
        name: "compact".into(), description: "Clear conversation history but keep a summary".into(), argument_hint: String::new(),
    }]);
    s.runtime_commands.ring_open = true;
    s.runtime_commands.breakdown = Some(ClaudeContextBreakdown {
        used: reading.used,
        window: reading.window,
        categories: [
            ("Messages", 75_000), ("Skills", 20_000), ("System prompt", 15_000),
            ("MCP tools", 8_000), ("Free space", 282_000),
        ].into_iter().map(|(name, n)| ContextCategory::new(name, n)).collect(),
    });
    if dropdown {
        crate::runtime_commands_ui::context_dropdown_picture(s, reading);
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn context_menu_scene(s: &mut State) {
    context_menu_picture(s, false, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn context_menu_light_scene(s: &mut State) {
    context_menu_picture(s, true, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn context_menu_compact_scene(s: &mut State) {
    context_menu_picture(s, false, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn context_menu_auto_scene(s: &mut State) {
    context_menu_picture(s, false, false);
    crate::runtime_commands_ui::context_auto_picture(s);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn context_menu_auto_light_scene(s: &mut State) {
    context_menu_picture(s, true, false);
    crate::runtime_commands_ui::context_auto_picture(s);
}

#[cfg(any(test, feature = "tooling"))]
/// The composer's footer menus, each open over thread-next's finished turn: scripts/electron-refs.mjs `menu-*` opens
/// Electron's by a click on its chip in the same state.
pub(super) fn menu_model_scene(s: &mut State) {
    thread_next_scene(s);
    let Some(id) = s.ledger.as_ref().map(|pane| pane.header.id.clone()) else {
        return;
    };
    // The made-up state electron-refs gives Electron: every runtime with only its account's default model.
    let listed = serde_json::json!(["codex", "opencode", "antigravity", "claude", "copilot"]
        .iter()
        .map(|runtime| serde_json::json!({"runtime": runtime, "models": [{"id": "account-default", "name": "Account default", "efforts": []}]}))
        .collect::<Vec<_>>());
    s.models.insert(id.clone(), engine::parse_models(&listed.to_string()).unwrap_or_default());
    s.model_menu = Some(id);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn menu_mode_scene(s: &mut State) {
    thread_next_scene(s);
    s.mode_menu = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn menu_folder_scene(s: &mut State) {
    thread_next_scene(s);
    s.reference_menu = true;
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn menu_plus_scene(s: &mut State) {
    thread_next_scene(s);
    s.plus_menu = true;
}

#[cfg(any(test, feature = "tooling"))]
/// Electron's quiet-turn case (a-turn-that-goes-quiet-says-so.test.tsx), dark: a running turn that began 10 minutes ago
/// and last said anything ("ONE") 7 minutes ago, so its live line reads "Working… · 10m … · no word for 7 min Stop".
/// scripts/electron-refs.mjs's `quiet` turn carries the same events at the same ages.
pub(super) fn thread_quiet_scene(s: &mut State) {
    ledger_scene(s, true, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    // Electron's capture shows the live ledger without clicking a teammate or a sidebar row.
    s.selected = usize::MAX;
    s.ledger_restored = false;
    // electron-refs.mjs freezes Date for its scenes. Set both the event ages and the rendered clock from one fixture time.
    let now = 1_795_910_400_000;
    s.scene_live_now_ms = Some(now);
    let ago = |minutes: i64| chrono::DateTime::from_timestamp_millis(now - minutes * 60_000)
        .expect("valid quiet-turn fixture time").to_rfc3339();
    let began = ago(10);
    let events = [
        serde_json::json!({"type": "run.started", "occurredAt": began, "payload": {}}),
        serde_json::json!({"type": "message.delta", "occurredAt": ago(7), "payload": {"itemId": "m1", "text": "ONE", "final": true}}),
    ];
    let items = vec![
        ledger::Item::User("Create notes/a.txt containing the word ALPHA. Then say ONE.".into()),
        ledger::Item::Assistant { item_id: "m1".into(), r#final: true, text: "ONE".into() },
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = items.clone();
        pane.snapshot.items = items;
        pane.snapshot.live = locust_core::thread_view::live_line(&events, true, &began, false);
        pane.snapshot.timings =
            vec![locust_core::time_marker::TurnTiming { before_item: 0, first_at: Some(began.clone()), last_at: Some(ago(7)) }];
    }
}

#[cfg(any(test, feature = "tooling"))]
/// The quiet turn as this window runs it: the same thread, with the turn this window sent, so `can_stop` offers Stop
/// (no demo, a flight from ledger_scene, and an own turn on the pane's conversation at its tip). electron-refs.mjs's
/// `thread-stop` opens the same `quiet` turn, whose run Electron holds live, so its composer shows `.lc-send.is-stop`.
pub(super) fn thread_stop_scene(s: &mut State) {
    thread_quiet_scene(s);
    // A demo never stops a turn (can_stop's first test); this scene is the window's own run, as stop_beam_ui_tests'.
    // Unlike thread-quiet, electron-refs.mjs opens the quiet turn by pressing its sidebar row.
    s.selected = 0;
    s.demo = false;
    s.own_turn = Some(OwnTurn { conversation: "synthetic-ledger".into(), tip: Some("synthetic-ledger".into()), before: None });
}

#[cfg(any(test, feature = "tooling"))]
/// A finished turn of words, steps and words, then its receipt, dark: the thread's left edges (electron-refs.mjs's
/// `steps` turn carries the same events). The items come from the events by the reader's own Transcript.
pub(super) fn thread_steps_scene(s: &mut State) {
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let say = |id: &str, words: &str| serde_json::json!({"itemId": id, "operation": "replace", "text": words, "final": true});
    let run = |id: &str, command: &str| serde_json::json!({"itemId": id, "name": "Bash", "command": command});
    let ran = |id: &str, output: &str, ms: u64| serde_json::json!({"itemId": id, "name": "Bash", "output": output, "exitCode": 0, "durationMs": ms});
    let rows = [
        ("run.started", serde_json::json!({})),
        ("message.delta", say("m1", "I'll look at the project first.")),
        ("tool.started", run("c1", "ls src")),
        ("tool.completed", ran("c1", "main.rs\nlib.rs", 200)),
        ("tool.started", run("c2", "cat README.md")),
        ("tool.completed", ran("c2", "A small command-line tool.", 200)),
        ("step.started", serde_json::json!({"itemId": "t1", "stepKind": "reasoning"})),
        ("step.completed", serde_json::json!({"itemId": "t1", "stepKind": "reasoning", "message": "**Planning the checks**", "durationMs": 3000})),
        ("message.delta", say("m2", "Now the tests and the lint.")),
        ("tool.started", run("c3", "npm test")),
        ("tool.completed", ran("c3", "12 passing", 4200)),
        ("tool.started", run("c4", "npm run lint")),
        ("tool.completed", ran("c4", "no problems", 1800)),
        ("message.delta", say("m3", "Both pass. The project is a small command-line tool, and its tests and lint are clean.")),
        ("run.completed", serde_json::json!({})),
    ];
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": "2026-01-01T00:00:00Z", "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User("What does this project do? Check its tests.".into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            prompt: "What does this project do? Check its tests.".into(),
            runtime: "codex".into(),
            model: "gpt-6.1-sol".into(),
            created_at: "2026-11-08T21:24:00.000Z".into(),
            ..Default::default()
        }];
        // electron-refs.mjs reopens this saved turn at the fixed time thread-next uses (TURNS.steps/failed `at`),
        // so both apps draw the same Started marker (App.tsx:10720–10724, Thread.tsx:1700–1702).
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
/// Finished Claude Code turn shared with the electron-refs thread-end fixture. Seven paths include new, deleted,
/// and unreported counts, with a turn-owned memory and an adapter diagnostic.
pub(super) fn thread_end_scene(s: &mut State) {
    ledger_scene(s, false, false);
    s.teammates[0].runtime = Some("claude".into());
    s.teammates[0].model = Some("sonnet".into());
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    // electron-refs.mjs:633–649 opens this as the *window* workspace, not
    // just the turn's recorded folder. App.tsx:7197,10398 then offers Changes.
    let folder = "/tmp/locust-thread-end-fixture";
    s.home.folder_path = Some(folder.into());
    let prompt = "Update the receipt fixtures and summarize what changed.";
    let events: Vec<serde_json::Value> = serde_json::from_str(r#"[
        {"event":{"id":"evt_thread_end_1","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":1,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"run.started","payload":{"evidence":{"redacted":false}}}},
        {"event":{"id":"evt_thread_end_2","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":2,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"adapter.diagnostic","payload":{"evidence":{"redacted":false},"level":"info","code":"claude.unknown_event","message":"Claude Code kept its setup note with this turn."}}},
        {"event":{"id":"evt_thread_end_3","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":3,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_0","name":"Edit","command":"src/receipt.ts","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_4","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":4,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_0","name":"Edit","command":"src/receipt.ts","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/src/receipt.ts b/src/receipt.ts\n--- a/src/receipt.ts\n+++ b/src/receipt.ts\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}}},
        {"event":{"id":"evt_thread_end_5","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":5,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_1","name":"Edit","command":"src/trace.ts","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_6","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":6,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_1","name":"Edit","command":"src/trace.ts","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/src/trace.ts b/src/trace.ts\n--- a/src/trace.ts\n+++ b/src/trace.ts\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}}},
        {"event":{"id":"evt_thread_end_7","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":7,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_2","name":"Edit","command":"src/rows.ts","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_8","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":8,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_2","name":"Edit","command":"src/rows.ts","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/src/rows.ts b/src/rows.ts\n--- a/src/rows.ts\n+++ b/src/rows.ts\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}}},
        {"event":{"id":"evt_thread_end_9","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":9,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_3","name":"Edit","command":"tests/receipt.test.ts","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_10","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":10,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_3","name":"Edit","command":"tests/receipt.test.ts","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/tests/receipt.test.ts b/tests/receipt.test.ts\n--- a/tests/receipt.test.ts\n+++ b/tests/receipt.test.ts\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1}}}},
        {"event":{"id":"evt_thread_end_11","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":11,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_4","name":"Edit","command":"fixtures/added.txt","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_12","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":12,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_4","name":"Edit","command":"fixtures/added.txt","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/fixtures/added.txt b/fixtures/added.txt\nnew file mode 100644\n--- /dev/null\n+++ b/fixtures/added.txt\n@@ -0,0 +1 @@\n+fixture added\n","truncated":false,"added":1,"removed":0}}}},
        {"event":{"id":"evt_thread_end_13","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":13,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_5","name":"Edit","command":"fixtures/deleted.txt","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_14","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":14,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_5","name":"Edit","command":"fixtures/deleted.txt","toolKind":"file_change","phase":"completed","patch":{"text":"diff --git a/fixtures/deleted.txt b/fixtures/deleted.txt\ndeleted file mode 100644\n--- a/fixtures/deleted.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-fixture retired\n","truncated":false,"added":0,"removed":1}}}},
        {"event":{"id":"evt_thread_end_15","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":15,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.started","payload":{"evidence":{"redacted":false},"itemId":"edit_6","name":"Edit","command":"fixtures/counts-unknown.txt","toolKind":"file_change","phase":"started"}}},
        {"event":{"id":"evt_thread_end_16","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":16,"occurredAt":"2026-11-29T12:00:00Z","sourceAdapter":"claude","type":"tool.completed","payload":{"evidence":{"redacted":false},"itemId":"edit_6","name":"Edit","command":"fixtures/counts-unknown.txt","toolKind":"file_change","phase":"completed"}}},
        {"event":{"id":"evt_thread_end_17","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":17,"occurredAt":"2026-11-29T12:07:41Z","sourceAdapter":"claude","type":"message.delta","payload":{"evidence":{"redacted":false},"itemId":"reply-thread-end","operation":"replace","text":"The receipt fixtures are updated. One runtime edit did not report its line counts.","final":true}}},
        {"event":{"id":"evt_thread_end_18","missionId":"synthetic-ledger","runId":"run_thread_end","sequence":18,"occurredAt":"2026-11-29T12:07:41Z","sourceAdapter":"claude","type":"run.completed","payload":{"evidence":{"redacted":false},"process":{"exitCode":0}}}}
    ]"#).expect("thread-end tape");
    let mut transcript = ledger::Transcript::default();
    transcript.apply(events);
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.runtime = Some("claude".into());
        pane.header.folder = Some(folder.into());
        pane.header.model = Some("sonnet".into());
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some("2026-11-29T12:00:00Z".into()),
            last_at: Some("2026-11-29T12:07:41Z".into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(), prompt: prompt.into(), runtime: "claude".into(),
            model: "sonnet".into(), created_at: "2026-11-29T12:00:00Z".into(), ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 29, 7:00 AM".into());
        pane.after_tip = None;
    }
    s.people_panel.memories = serde_json::json!({"schemaVersion":1,"memories":[{"memoryId":"mem_thread_end_fixture","missionId":"synthetic-ledger","text":"Keep synthetic receipt fixtures separate from production.","scope":"global","status":"kept","by":{"kind":"teammate","id":"codec","name":"Codec"},"createdAt":"2026-11-29T12:07:41Z","updatedAt":"2026-11-29T12:07:41Z","tags":[]}]});
    s.recent.insert(0, ConversationRow {
        id: "synthetic-ledger".into(), title: prompt.into(), teammate: "Codec".into(),
        started_by: "the person".into(), state: "completed".into(), updated: "2026-11-29T12:07:41Z".into(),
    });
    s.flight = None;
    s.ledger_restored = true;
}

#[cfg(test)]
pub(super) fn thread_end_light_scene(s: &mut State) {
    thread_end_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-files` scenes' turn (scripts/electron-refs.mjs TURNS.files).
pub(super) const THREAD_FILES_PROMPT: &str = "Tidy the receipt module and write down the plan.";

#[cfg(any(test, feature = "tooling"))]
/// A finished turn whose files card Colin compared beside Electron (ask 45, 6 Dec): two edit calls that named no file,
/// then three counted files, in that order, and no folder known to the window. Electron lists the rows as recorded
/// (missionView.ts:364 `activityEntries`, :599 `netFileEntries`) and gives each counted file Open, Copy and Show
/// (ActivityCard.tsx:609-646). `seen`: the turn ends with a file the host saw change and could not diff (ask 40, the
/// "changed · seen on disk" row, ActivityCard.tsx:906-943).
pub(super) fn thread_files_turn(s: &mut State, seen: bool) {
    ledger_scene(s, false, false);
    s.teammates[0].runtime = Some("claude".into());
    s.teammates[0].model = Some("sonnet".into());
    s.teammates[0].folder = None;
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let patch = |path: &str, added: bool| {
        let text = if added {
            format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,2 @@\n+plan\n+steps\n")
        } else {
            format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-before\n+after\n")
        };
        serde_json::json!({"text": text, "truncated": false, "added": if added { 2 } else { 1 }, "removed": if added { 0 } else { 1 }})
    };
    let mut rows: Vec<(&str, serde_json::Value)> = vec![("run.started", serde_json::json!({}))];
    let call = |rows: &mut Vec<(&str, serde_json::Value)>, id: &str, kind: &str, name: &str, path: &str, status: Option<&str>, change: Option<serde_json::Value>| {
        let mut p = serde_json::json!({"itemId": id, "name": name, "command": path, "toolKind": kind, "phase": "started"});
        if let Some(status) = status {
            p["status"] = serde_json::json!(status);
        }
        rows.push(("tool.started", p.clone()));
        p["phase"] = serde_json::json!("completed");
        if let Some(change) = change {
            p["patch"] = change;
        }
        rows.push(("tool.completed", p));
    };
    call(&mut rows, "t1", "file_change", "edit_file", "", None, None);
    call(&mut rows, "t2", "file_change", "write_file", "", None, None);
    call(&mut rows, "f1", "file_change", "Edit", "src/receipt.ts", None, Some(patch("src/receipt.ts", false)));
    call(&mut rows, "f2", "file_change", "Write", "notes/plan.md", None, Some(patch("notes/plan.md", true)));
    call(&mut rows, "f3", "file_change", "Edit", "src/rows.ts", None, Some(patch("src/rows.ts", false)));
    rows.push(("message.delta", serde_json::json!({"itemId": "reply-files", "operation": "replace", "text": "The receipt module is tidied and the plan is in notes/plan.md.", "final": true})));
    rows.push(("run.completed", serde_json::json!({"process": {"exitCode": 0}})));
    if seen {
        call(&mut rows, "obs", "observed_edit", "edit", "fixtures/totals.bin", Some("observed on disk"), None);
    }
    finished_picture_turn(s, THREAD_FILES_PROMPT, rows);
}

#[cfg(any(test, feature = "tooling"))]
/// A finished Claude Code turn on Dec 6, no folder open, from these events (the thread-files and thread-code-path
/// scenes; electron-refs.mjs TURNS reads the same events).
fn finished_picture_turn(s: &mut State, prompt: &str, rows: Vec<(&str, serde_json::Value)>) {
    finished_picture_turn_on(s, prompt, rows, "claude", "sonnet");
}

#[cfg(any(test, feature = "tooling"))]
fn finished_picture_turn_on(
    s: &mut State,
    prompt: &str,
    rows: Vec<(&str, serde_json::Value)>,
    runtime: &str,
    model: &str,
) {
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| {
                let at = if matches!(kind, "message.delta" | "run.completed") { "2026-12-06T21:04:12Z" } else { "2026-12-06T21:00:00Z" };
                serde_json::json!({"event": {"id": format!("evt_picture_{n}"), "missionId": "synthetic-ledger", "runId": "run_picture", "sequence": n + 1, "type": kind, "occurredAt": at, "sourceAdapter": runtime, "payload": payload}})
            })
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.runtime = Some(runtime.into());
        pane.header.folder = None;
        pane.header.model = Some(model.into());
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(), prompt: prompt.into(), runtime: runtime.into(),
            model: model.into(), created_at: "2026-12-06T21:00:00Z".into(), ..Default::default()
        }];
        pane.snapshot.started_label = Some("Dec 6, 4:00 PM".into());
        pane.after_tip = None;
    }
    s.home.folder_path = None;
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-code-path` scenes' turn (scripts/electron-refs.mjs TURNS['code-path']).
pub(super) const THREAD_CODE_PATH_PROMPT: &str = "Show me the receipt total change.";

#[cfg(any(test, feature = "tooling"))]
/// A finished turn whose reply holds a code block named by a file path (Colin's ask 41, 6 Dec): Electron draws it as
/// any named block, the path its label in the corner (ThreadItems.tsx:462-466, shell.css:16284-16303).
pub(super) fn thread_code_path_scene(s: &mut State) {
    ledger_scene(s, false, false);
    s.teammates[0].runtime = Some("claude".into());
    s.teammates[0].model = Some("sonnet".into());
    s.teammates[0].folder = None;
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let reply = "Here is the change:\n\n```src/receipt.ts\nexport const total = (rows: number[]) => rows.reduce((a, b) => a + b, 0)\n```\n\nNothing else moved.";
    let rows = vec![
        ("run.started", serde_json::json!({})),
        ("message.delta", serde_json::json!({"itemId": "reply-code", "operation": "replace", "text": reply, "final": true})),
        ("run.completed", serde_json::json!({"process": {"exitCode": 0}})),
    ];
    finished_picture_turn(s, THREAD_CODE_PATH_PROMPT, rows);
    // Ask, as Electron's was: an answer that carries code ends with the way to have it done.
    if let Some(meta) = s.ledger.as_mut().and_then(|pane| pane.snapshot.turn_metas.last_mut()) {
        meta.mode = Some("ask".into());
        meta.sandbox = "read-only".into();
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_code_path_light_scene(s: &mut State) {
    thread_code_path_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_gemini_reply_scene(s: &mut State) {
    gemini_reply_picture(
        s, "How much time does Antigravity add?", "reply-gemini",
        include_str!("../../tests/fixtures/gemini-reply-fixture.md"),
    );
}

#[cfg(any(test, feature = "tooling"))]
fn gemini_reply_picture(s: &mut State, prompt: &str, item: &str, reply: &str) {
    // A restored Gemini reply, mounted through the normal thread.
    ledger_scene(s, false, false);
    s.teammates[0].runtime = Some("antigravity".into());
    s.teammates[0].model = Some("gemini-4-neon".into());
    s.teammates[0].folder = None;
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();

    let rows = vec![
        ("run.started", serde_json::json!({})),
        ("message.delta", serde_json::json!({"itemId": item, "operation": "replace", "text": reply, "final": true})),
        ("run.completed", serde_json::json!({"process": {"exitCode": 0}})),
    ];
    finished_picture_turn_on(s, prompt, rows, "antigravity", "gemini-4-neon");
}

/// One reply with everything a face has to carry, in each pair of Settings, Appearance's fonts: to look at, not locked.
#[cfg(any(test, feature = "tooling"))]
fn reading_picture(s: &mut State, reply_font: &str, code_font: &str) {
    gemini_reply_picture(s, "Why does the list jump when I open a chat?", "reply-reading", READING_REPLY);
    s.settings_panel.settings.reply_font = reply_font.into();
    s.settings_panel.settings.code_font = code_font.into();
}

#[cfg(any(test, feature = "tooling"))]
const READING_REPLY: &str = "## It was the scroll, not the list\n\nThe list keeps its place by **row number**, and a new chat \
pushes every row down one. So the row you were reading is *still there*, just 41 points lower. I'll have it follow the \
chat instead; `keep_anchor` already does this in the file list.\n\n1. Remember the chat at the top, not its number.\n\
2. After a change, put that chat back where it was.\n\n```rust\nlet top = rows.iter().find(|r| r.id == anchor.id);\n\
scroll.set(top.map_or(0.0, |r| r.y - anchor.offset)); // 0O 1lI\n```\n\n| Chats | Before | After |\n|---|---|---|\n\
| 40 | 41 pt | 0 pt |\n| 1,500 | 1,630 pt | 0 pt |\n\n> It only shows while something new arrives. \u{201c}Quiet\u{201d} lists never moved.\n\n*(Nothing else in `lists/` or \
`cards/` was changed.)*";

#[cfg(any(test, feature = "tooling"))]
pub(super) const READING_SCENES: [(&str, fn(&mut State)); 5] = [
    ("reading-figtree", |s| reading_picture(s, "figtree", "geist")),
    ("reading-geist", |s| reading_picture(s, "geist", "paper")),
    ("reading-inter", |s| reading_picture(s, "inter", "jetbrains")),
    ("reading-atkinson", |s| reading_picture(s, "atkinson", "atkinson")),
    ("reading-system", |s| reading_picture(s, "system", "geist")),
];

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_gemini_reply_light_scene(s: &mut State) {
    thread_gemini_reply_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_gemini_inline_list_scene(s: &mut State) {
    gemini_reply_picture(
        s, "What is the leanest Gemini route?", "reply-gemini-inline-list",
        include_str!("../../tests/fixtures/gemini-inline-code-list.md"),
    );
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_gemini_inline_list_light_scene(s: &mut State) {
    thread_gemini_inline_list_scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_files_scene(s: &mut State) {
    thread_files_turn(s, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_files_light_scene(s: &mut State) {
    thread_files_turn(s, false);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_files_seen_scene(s: &mut State) {
    thread_files_turn(s, true);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_files_seen_light_scene(s: &mut State) {
    thread_files_turn(s, true);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-limit-edits` scenes' turn (scripts/electron-refs.mjs TURNS['limit-edits']).
pub(super) const THREAD_LIMIT_EDITS_PROMPT: &str = "Tidy the receipt rows.";

#[cfg(any(test, feature = "tooling"))]
/// Argon's stopped turn (Colin's ask 29, 6 Dec): an Antigravity run that made two `edit_file` calls naming no file and
/// sending no diff, then stopped at its quota: the CLI's stream-json in scripts/fixtures/agy (the parser's fixture format),
/// read by the Antigravity normalizer (runtime/agy_events.rs) as a live run is. Its quota line names no reset, so nothing
/// reads the clock.
pub(super) fn thread_limit_edits_turn(s: &mut State, light: bool) {
    ledger_scene(s, false, light);
    s.teammates[0].runtime = Some("antigravity".into());
    s.teammates[0].model = Some("Gemini 3.8 Flash".into());
    s.teammates[0].folder = None;
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    // scripts/fixtures/agy/limit-after-two-edits.jsonl: the CLI's own stream-json lines, read as a live run reads them.
    let mut agy = locust_core::runtime::agy_events::AgyNormalizer::default();
    let mut events = Vec::new();
    for line in include_str!("../../scripts/fixtures/agy/limit-after-two-edits.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        events.extend(agy.accept(&serde_json::from_str(line).expect("a fixture line")));
    }
    events.extend(agy.finish(false, Some(1)));
    // Stamped as the turn ran: the first call at 20 s, the second at 1 min 40 s, its end at 3 min 10 s (electron-refs.mjs
    // carries the same).
    let mut calls: Vec<String> = Vec::new();
    let mut at = |e: &locust_core::runtime::Event| match e.kind.as_str() {
        "tool.started" | "tool.completed" => {
            let id = e.payload["itemId"].as_str().unwrap_or_default().to_owned();
            if !calls.contains(&id) { calls.push(id.clone()); }
            if calls[0] == id { "2026-12-06T21:00:20Z" } else { "2026-12-06T21:01:40Z" }
        }
        "step.completed" | "route.limit_detected" | "run.failed" => "2026-12-06T21:03:10Z",
        _ => "2026-12-06T21:00:00Z",
    };
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        events.into_iter()
            .enumerate()
            .map(|(n, e)| serde_json::json!({"event": {"id": format!("evt_limit_{n}"), "missionId": "synthetic-ledger",
                "runId": "run_limit", "sequence": n + 1, "occurredAt": at(&e), "type": e.kind, "sourceAdapter": "antigravity",
                "payload": e.payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.runtime = Some("antigravity".into());
        pane.header.folder = None;
        pane.header.model = Some("Gemini 3.8 Flash".into());
        pane.items = vec![ledger::Item::User(THREAD_LIMIT_EDITS_PROMPT.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(), prompt: THREAD_LIMIT_EDITS_PROMPT.into(), runtime: "antigravity".into(),
            model: "Gemini 3.8 Flash".into(), created_at: "2026-12-06T21:00:00Z".into(), ..Default::default()
        }];
        pane.snapshot.started_label = Some("Dec 6, 4:00 PM".into());
        pane.after_tip = None;
    }
    s.home.folder_path = None;
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_limit_edits_scene(s: &mut State) {
    thread_limit_edits_turn(s, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_limit_edits_light_scene(s: &mut State) {
    thread_limit_edits_turn(s, true);
}

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-failed` scene's turn: a step of two commands, one of them failing, then a lone command that
/// fails with a description. scripts/electron-refs.mjs's `failed` turn carries the same events.
pub(super) const THREAD_FAILED_PROMPT: &str = "Run the tests and the build.";

#[cfg(any(test, feature = "tooling"))]
/// A finished turn whose steps failed, dark: the step lines' outcomes ("1 failed") and a lone failure's "Failed to …"
/// (ActivityCard.tsx `.lc-steps__extra`, `.lc-steps__text.is-amber`), beside electron-refs.mjs's `failed` turn.
pub(super) fn thread_failed_scene(s: &mut State) {
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let say = |id: &str, words: &str| serde_json::json!({"itemId": id, "operation": "replace", "text": words, "final": true});
    let rows = [
        ("run.started", serde_json::json!({})),
        ("message.delta", say("m1", "Running the tests first.")),
        ("tool.started", serde_json::json!({"itemId": "c1", "name": "Bash", "command": "npm test"})),
        ("tool.failed", serde_json::json!({"itemId": "c1", "name": "Bash", "output": "1 failing", "exitCode": 1, "durationMs": 4200})),
        ("tool.started", serde_json::json!({"itemId": "c2", "name": "Bash", "command": "npm run lint"})),
        ("tool.completed", serde_json::json!({"itemId": "c2", "name": "Bash", "output": "no problems", "exitCode": 0, "durationMs": 1800})),
        ("message.delta", say("m2", "One test fails. Now the build.")),
        ("tool.started", serde_json::json!({"itemId": "c3", "name": "Bash", "title": "Build the release", "command": "npm run build"})),
        ("tool.failed", serde_json::json!({"itemId": "c3", "name": "Bash", "output": "build failed", "exitCode": 2, "durationMs": 900})),
        ("message.delta", say("m3", "The build fails too.")),
        ("run.completed", serde_json::json!({})),
    ];
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": "2026-01-01T00:00:00Z", "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(THREAD_FAILED_PROMPT.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            prompt: THREAD_FAILED_PROMPT.into(),
            runtime: "codex".into(),
            model: "gpt-6.1-sol".into(),
            created_at: "2026-11-08T21:24:00.000Z".into(),
            ..Default::default()
        }];
        // electron-refs.mjs reopens this saved turn at the fixed time thread-next uses (TURNS.steps/failed `at`),
        // so both apps draw the same Started marker (App.tsx:10720–10724, Thread.tsx:1700–1702).
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
/// The rich turn with its live line up, dark: a planned step running ("Check the result · step 2 of 3", missionView.ts
/// `planAction`/`planAside`) and the plan card's head underway (its orb, PLAN, the count). Electron's `thread-rich`
/// turn is live, so electron-refs.mjs's `thread-plan` is that turn. The line is read from the turn's opening events:
/// every later row finishes what it starts, so it leaves no call open and no step running.
///
/// The plan rides as `{"plan": {"plan": [...]}}` here: core's live line (thread_view.rs `plan_step`) reads only that
/// shape, where Electron's `readPlan` (missionView.ts:1397) also takes the bare list thread_rich_scene's row carries.
/// That core gap is outside this lane; the scene shows what the window draws once core has the step.
pub(super) fn thread_plan_scene(s: &mut State) {
    thread_rich_scene(s);
    let began = (scene_wall_now() - chrono::Duration::seconds(3)).to_rfc3339();
    let events = [
        serde_json::json!({"type": "run.started", "occurredAt": began, "payload": {}}),
        serde_json::json!({"type": "plan.updated", "occurredAt": began, "payload": {"itemId": "plan", "plan": {"plan": [
            {"step": "Read the fixture", "status": "completed"},
            {"step": "Check the result", "status": "in_progress"},
            {"step": "Write the report", "status": "pending"},
        ]}}}),
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.snapshot.live = locust_core::thread_view::live_line(&events, true, &began, false);
    }
}

#[cfg(any(test, feature = "tooling"))]
/// The words of the `thread-command` scene's turn: a live turn whose one command has run for 7m 54s (the look list
/// of 29 Nov, item 4). scripts/electron-refs.mjs's `command` turn carries the same events at the same ages.
pub(super) const THREAD_COMMAND_PROMPT: &str = "Build the release and run its tests.";
#[cfg(any(test, feature = "tooling"))]
/// No set-up in front of it (`cd`, `export`), here and in electron-refs.mjs alike: Locust's line leaves the set-up out on
/// purpose and Electron's does not, so with one the picture could no longer hold these words, or the clock after them,
/// against Electron's (Big Brother, 29 Dec). live_command_row_tests.rs draws a command with a set-up of its own.
pub(super) const THREAD_COMMAND_LINE: &str = "cargo test --release --manifest-path apps/native/Cargo.toml";

#[cfg(any(test, feature = "tooling"))]
/// The command is Codex's own shape (runtime/events.rs: `toolKind` commandExecution, name `shell`), as Colin's Codex turn.
/// A live turn with a command running, dark: the running-tool row and the live line under it (ThreadItems.tsx's
/// `.lc-livestep` with a tool open, missionView.ts `liveActionLine`), beside electron-refs.mjs's `command` turn.
pub(super) fn thread_command_scene(s: &mut State) {
    running_command_scene(s, THREAD_COMMAND_LINE);
}

#[cfg(any(test, feature = "tooling"))]
/// `thread_command_scene` with another command running.
pub(super) fn running_command_scene(s: &mut State, command: &str) {
    ledger_scene(s, true, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    // electron-refs.mjs:232–239 seeds the turn at 8m, then lets the
    // renderer settle (:1129,1150–1153). The paired review frame took its
    // elapsed label at 8m 4s (ThreadItems.tsx:1022–1042). Pin that age here
    // without changing the event order or the 3s/6s offsets in the fixture.
    let now = scene_wall_now();
    s.scene_live_now_ms = Some(now.timestamp_millis());
    let ago = |seconds: i64| (now - chrono::Duration::seconds(seconds + 4)).to_rfc3339();
    let began = ago(480);
    let rows = [
        ("run.started", serde_json::json!({}), began.clone()),
        ("message.delta", serde_json::json!({"itemId": "m1", "operation": "replace", "text": "Building the release first.", "final": true}), ago(477)),
        ("tool.started", serde_json::json!({"itemId": "c1", "toolKind": "commandExecution", "name": "shell", "command": command}), ago(474)),
    ];
    let events: Vec<serde_json::Value> = rows.iter().map(|(kind, payload, at)| serde_json::json!({"type": kind, "occurredAt": at, "payload": payload})).collect();
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.iter()
            .enumerate()
            .map(|(n, (kind, payload, at))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": at, "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(THREAD_COMMAND_PROMPT.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.live = locust_core::thread_view::live_line(&events, true, &began, false);
        pane.snapshot.timings =
            vec![locust_core::time_marker::TurnTiming { before_item: 0, first_at: Some(began.clone()), last_at: Some(ago(474)) }];
    }
}

#[cfg(any(test, feature = "tooling"))]
/// A stopped turn with a plan, one settled command and one cut-off command, beside electron-refs.mjs's `stopped` turn.
pub(super) fn thread_stopped_scene(s: &mut State) {
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let prompt = "Check the project and run its tests.";
    let at = "2026-11-08T21:24:00.000Z";
    let rows = [
        ("run.started", serde_json::json!({})),
        ("plan.updated", serde_json::json!({"itemId": "plan", "plan": [
            {"step": "List the source files", "status": "completed"},
            {"step": "Run the test suite", "status": "in_progress"},
            {"step": "Write the summary", "status": "pending"},
        ]})),
        ("tool.started", serde_json::json!({"itemId": "c1", "name": "Bash", "command": "ls src"})),
        ("tool.completed", serde_json::json!({"itemId": "c1", "name": "Bash", "output": "main.rs\nlib.rs", "exitCode": 0, "durationMs": 200})),
        ("tool.started", serde_json::json!({"itemId": "c2", "name": "Bash", "command": "npm test"})),
        ("run.cancelled", serde_json::json!({})),
    ];
    let mut transcript = ledger::Transcript::default();
    // Ask, as Electron's is (electron-refs.mjs `stopped`): nothing could write, so its foot says nothing was changed.
    transcript.metadata = Some(ledger::Metadata { sandbox: "read-only".into(), ..Default::default() });
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": at, "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        // This synthetic projection already carries the cancellation event's
        // items. Also carry its terminal phase, like the real reader and the
        // matching electron-refs.mjs stopped record; otherwise ReceiptCard
        // interprets this still snapshot as an ordinary completed turn.
        pane.snapshot.run_end = Some(ledger::RunEnd::Cancelled);
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some(at.into()),
            last_at: Some(at.into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            prompt: prompt.into(),
            runtime: "codex".into(),
            model: "gpt-6.1-sol".into(),
            created_at: at.into(),
            ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
/// A finished turn that ended with a `<locust-ask>` decision card, dark or light, beside electron-refs.mjs's `decision` turn.
fn thread_decision_scene_in(s: &mut State, light: bool) {
    ledger_scene(s, false, light);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let prompt = "Clean up the duplicate notes files.";
    let reply = "I found two notes files in the folder.\n\n<locust-ask>\nWhich file should we keep?\n- Keep notes.md :: the newer file with the updated defaults\n- Keep NOTES.txt :: preserves the original uppercase name\n</locust-ask>";
    let at = "2026-11-08T21:24:00.000Z";
    let rows = [
        ("run.started", serde_json::json!({})),
        ("message.delta", serde_json::json!({"itemId": "reply-decision", "operation": "replace", "text": reply, "final": true})),
        ("run.completed", serde_json::json!({})),
    ];
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": at, "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        // What the ledger reader says of the newest turn; the sidebar's "Needs you" is read from it.
        pane.snapshot.tip_decision = Some(locust_core::protocol_tags::parse_decision(reply));
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some(at.into()),
            last_at: Some(at.into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            prompt: prompt.into(),
            runtime: "codex".into(),
            model: "gpt-6.1-sol".into(),
            sandbox: "read-only".into(),
            created_at: at.into(),
            ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_decision_scene(s: &mut State) {
    thread_decision_scene_in(s, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn thread_decision_light_scene(s: &mut State) {
    thread_decision_scene_in(s, true);
}

#[cfg(any(test, feature = "tooling"))]
/// A finished turn sent with a `.txt` attachment, beside electron-refs.mjs's `attachment` turn.
pub(super) fn thread_attachment_scene(s: &mut State) {
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let prompt = "Read this file in the workspace before you answer:\n- .locust/attachments/notes.txt\n\nSummarize it.";
    let reply = "The notes say herons gather by the lock.";
    let at = "2026-11-08T21:24:00.000Z";
    let rows = [
        ("run.started", serde_json::json!({})),
        ("message.delta", serde_json::json!({"itemId": "reply-attach", "operation": "replace", "text": reply, "final": true})),
        ("run.completed", serde_json::json!({})),
    ];
    let mut transcript = ledger::Transcript::default();
    transcript.apply(
        rows.into_iter()
            .enumerate()
            .map(|(n, (kind, payload))| serde_json::json!({"event": {"sequence": n, "type": kind, "occurredAt": at, "payload": payload}}))
            .collect(),
    );
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some(at.into()),
            last_at: Some(at.into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            prompt: prompt.into(),
            runtime: "codex".into(),
            model: "gpt-6.1-sol".into(),
            created_at: at.into(),
            ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
    if let Some(row) = s.recent.first_mut() {
        row.title = locust_core::ledger::mission_title(prompt);
    }
}

#[cfg(any(test, feature = "tooling"))]
/// A turn that stopped on Locust's own side after a first sentence, beside electron-refs.mjs's `host-failure` turn.
pub(super) fn thread_host_failure_scene(s: &mut State) {
    thread_attachment_scene(s);
    let prompt = "Read the notes.";
    let at = "2026-11-08T21:24:00.000Z";
    let why = "The connection to Codex dropped before it finished. Nothing it had done was undone.";
    let mut transcript = ledger::Transcript::default();
    transcript.apply(vec![
        serde_json::json!({"event": {"sequence": 0, "type": "run.started", "occurredAt": at, "payload": {}}}),
        serde_json::json!({"event": {"sequence": 1, "type": "message.delta", "occurredAt": at,
            "payload": {"itemId": "reply-host", "operation": "replace", "text": "Reading the notes now.", "final": true}}}),
        serde_json::json!({"recordType": "mission.host_failure", "occurredAt": at,
            "failure": {"code": "runtime-transport-failed", "message": why, "occurredAt": at}}),
    ]);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(prompt.into())];
        pane.items.extend(transcript.items);
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.failed = true;
        pane.snapshot.host_card = Some(why.into());
        for meta in &mut pane.snapshot.turn_metas {
            meta.prompt = prompt.into();
        }
    }
    if let Some(row) = s.recent.first_mut() {
        row.title = prompt.into();
        row.state = "failed".into();
    }
}

#[cfg(any(test, feature = "tooling"))]
/// Three files waiting above the message box, beside electron-refs.mjs's `attached-files`: words, a picture, and one
/// brought in from outside the folder.
pub(super) fn attached_files_scene(s: &mut State) {
    attached_files_scene_in(s, false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn attached_files_light_scene(s: &mut State) {
    attached_files_scene_in(s, true);
}

// Keep the displayed basename stable while giving each visit its own files.
#[cfg(any(test, feature = "tooling"))]
fn scene_fixture_dir(name: &str) -> std::path::PathBuf {
    std::env::temp_dir()
        .join(format!("locust-scene-visit-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()))
        .join(format!("locust-scene-{name}-{}", std::process::id()))
}

#[cfg(any(test, feature = "tooling"))]
fn attached_files_scene_in(s: &mut State, light: bool) {
    thread_attachment_scene(s);
    s.appearance = Some(!light);
    let folder = scene_fixture_dir("attached");
    let copy = ".locust/attachments/report.txt";
    let _ = std::fs::create_dir_all(folder.join(".locust/attachments"));
    let _ = std::fs::write(folder.join("notes.md"), "notes\n");
    let _ = std::fs::write(folder.join(copy), "report\n");
    let _ = std::fs::write(folder.join("cover.png"), include_bytes!("../../assets/bots/pill-eyes-pearl.png"));
    s.home.folder_path = Some(folder.to_string_lossy().into_owned());
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.folder = s.home.folder_path.clone();
    }
    sync_draft_key(s);
    s.attached = vec!["notes.md".into(), "cover.png".into(), copy.into()];
    if let Some(key) = conversation_draft_key(s) {
        s.drafts.mark_copy(&key, folder, copy.into());
    }
}

#[cfg(any(test, feature = "tooling"))]
/// Row 12 (`thread-folder`): a finished turn that ran in another folder (`Codex`) than the window's open folder
/// (`locust`), so both the window title bar and the composer's folder chip read `Codex` (native::run_folder_choice).
pub(super) fn thread_folder_scene(s: &mut State) {
    crate::thread_view::forget_run_folders();
    ledger_scene(s, false, false);
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    let root = scene_fixture_dir("folder");
    let open = root.join("locust");
    let ran = root.join("Codex");
    let _ = std::fs::create_dir_all(&open);
    let _ = std::fs::create_dir_all(&ran);
    let _ = std::fs::create_dir_all(root.join("electron"));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron"))
        .expect("scene folder store");
    let known = locust_core::folders::use_folder(&store, &ran, "2026-11-08T21:24:00.000Z")
        .expect("register conversation folder");
    let _ = native::set_open_folder(&store, &open);
    let _ = std::fs::write(
        root.join("electron").join("workspace.json"),
        serde_json::json!({"schemaVersion": 1, "path": open.to_string_lossy()}).to_string(),
    );
    s.data = Some(store);
    s.home.folder_path = Some(open.to_string_lossy().into_owned());
    s.teammates[0].folder = None;
    let prompt = "Check the build in Codex.";
    let reply = "The Codex folder is ready.";
    let at = "2026-11-08T21:24:00.000Z";
    let items = vec![
        ledger::Item::User(prompt.into()),
        ledger::Item::Assistant { item_id: "reply-folder".into(), r#final: true, text: reply.into() },
    ];
    if let Some(pane) = s.ledger.as_mut() {
        pane.header.folder = None;
        pane.items = items.clone();
        pane.snapshot.items = items;
        pane.snapshot.running = false;
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0,
            first_at: Some(at.into()),
            last_at: Some(at.into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "synthetic-ledger".into(),
            workspace_id: Some(known.id),
            prompt: prompt.into(),
            runtime: pane.header.runtime.clone().unwrap_or_default(),
            model: pane.header.model.clone().unwrap_or_default(),
            created_at: at.into(),
            ..Default::default()
        }];
        pane.snapshot.started_label = Some("Nov 8, 4:24 PM".into());
        pane.after_tip = None;
    }
    s.flight = None;
    s.ledger_restored = true;
    list_restored_picture_turn(s);
}

#[cfg(test)]
#[path = "thread_next_ready_tests.rs"]
mod thread_next_ready_tests;

#[cfg(test)]
#[path = "picture_agents_ready_tests.rs"]
mod picture_agents_ready_tests;

#[cfg(test)]
#[path = "scenes_thread_end_tests.rs"]
mod scenes_thread_end_tests;

#[cfg(any(test, feature = "tooling"))]
/// Row 16 (`home-cover`): Home with its cover unobstructed (splash dismissed, agents ready, no teammate working),
/// beside Electron's Home cover (`HomeCover.tsx`: claim line, lower-edge glass glow, shaded plastic bots).
pub(super) fn home_cover_scene(s: &mut State) {
    crate::home_panel::home_scene(s);
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    for row in &mut s.recent {
        if row.state == "running" {
            row.state = "completed".into();
        }
    }
    for mate in &mut s.teammates {
        mate.busy = false;
    }
    seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
}

#[cfg(test)]
#[path = "scenes_thread_folder_tests.rs"]
mod scenes_thread_folder_tests;

#[cfg(test)]
#[path = "scenes_home_cover_tests.rs"]
mod scenes_home_cover_tests;

#[cfg(test)]
#[path = "scenes_row21_menus_tests.rs"]
mod scenes_row21_menus_tests;

#[cfg(any(test, feature = "tooling"))]
#[path = "thread_busy_164_scene.rs"]
pub(super) mod thread_busy_164_scene;

#[cfg(test)]
#[path = "thread_busy_164_header_tests.rs"]
mod thread_busy_164_header_tests;

#[cfg(test)]
#[path = "thread_busy_164_shell_tests.rs"]
mod thread_busy_164_shell_tests;

#[cfg(test)]
#[path = "thread_busy_164_rail_tests.rs"]
mod thread_busy_164_rail_tests;

#[cfg(any(test, feature = "tooling"))]
#[path = "job232_scenes.rs"]
pub(super) mod job232_scenes;

#[cfg(test)]
#[test]
fn job244_picture_visits_keep_their_own_files_and_same_displayed_basenames() {
    #[inline(never)]
    fn attached(light: bool) -> std::path::PathBuf {
        let mut s = Box::new(State::default());
        attached_files_scene_in(&mut s, light);
        std::path::PathBuf::from(s.home.folder_path.as_deref().unwrap())
    }
    #[inline(never)]
    fn folder() -> std::path::PathBuf {
        let mut s = Box::new(State::default());
        thread_folder_scene(&mut s);
        std::path::PathBuf::from(s.home.folder_path.as_deref().unwrap())
    }
    let a = attached(false);
    std::fs::write(a.join("notes.md"), "first visit's own edit\n").unwrap();
    let b = attached(true);
    assert_ne!(a, b);
    assert_eq!(a.file_name(),b.file_name());
    assert_eq!(std::fs::read_to_string(a.join("notes.md")).unwrap(),"first visit's own edit\n");
    assert_eq!(std::fs::read_to_string(b.join("notes.md")).unwrap(),"notes\n");
    let c = folder();
    let d = folder();
    assert_ne!(c.parent(),d.parent());
    assert_eq!(c.file_name(),d.file_name());
    for p in [&a,&b] { let _=std::fs::remove_dir_all(p.parent().unwrap()); }
    for p in [&c,&d] { let _=std::fs::remove_dir_all(p.parent().unwrap().parent().unwrap()); }
}

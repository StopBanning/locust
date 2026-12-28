//! The model picker's list, drawn headless through `thread_view::model_picker`: Electron's
//! `a-model-is-one-line.test.tsx`, `older-claude-versions-are-folded.test.tsx`'s drawn cases and
//! `the-picker-opens-on-what-works.test.ts`'s order as the window applies it. The rules' own cases are in
//! `core/src/route_rows_tests.rs` and `core/src/models_tests.rs`.
use super::*;
use locust_core::engine::{Model, Models, Teammate};
use rune::{Env, Runtime};
use serde_json::Value;

const T: &str = "tm_pick";

fn mate() -> Teammate {
    Teammate {
        id: T.into(),
        name: "Wren".into(),
        role: "Coder".into(),
        runtime: Some("claude".into()),
        model: Some("opus".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let model = s.picks.get(T).map(|p| p.model.clone()).unwrap_or_else(|| "opus".into());
    col().w_full().child(crate::thread_view::model_picker(s, &crate::look::controls::Look::new(true), T, &mate(), None, &model, None, false))
}

fn m(id: &str, name: &str, efforts: &[&str]) -> Model {
    Model { id: id.into(), name: name.into(), efforts: efforts.iter().map(|e| (*e).to_owned()).collect() }
}

fn agent(runtime: &str, models: Vec<Model>) -> Models {
    Models { runtime: runtime.into(), model: None, effort: None, teammate: None, models }
}

fn picker(agents: Vec<Models>, pick: Option<&str>) -> Runtime<State> {
    let mut s = State::default();
    s.models.insert(T.into(), agents);
    if let Some(p) = pick {
        s.picks.insert(T.into(), TurnPick { model: p.into(), effort: None, runtime: None, account: None });
    }
    let mut rt = Runtime::new(s, view, (600.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|n| n.text).collect()
}

/// The texts drawn inside the element keyed `key`.
fn text_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect()
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| node(child, key))
}

const FIVE: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

// --- a-model-is-one-line.test.tsx

// case: keeps what the catalogue says, and leaves the effort levels to the hover
// Electron main: a-model-is-one-line.test.tsx:67–72.
#[test]
fn keeps_what_the_catalogue_says_and_leaves_the_effort_levels_to_the_hover() {
    let mut rt = picker(vec![agent("claude", vec![m("fable", "Fable 5.2", &FIVE)])], Some("fable"));
    let line = text_in(&rt, "model-claude-fable");
    assert!(line.iter().any(|t| t == "Always the newest Fable"), "{line:?}");
    assert!(!line.iter().any(|t| t.contains("xhigh")), "the levels are the hover's: {line:?}");
    let (x, y) = rt.find("model-claude-fable").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-claude-fable-tip-tooltip")).expect("the row's hover");
    assert_eq!(tip.label.as_deref(), Some("Fable 5.2 · Always the newest Fable · 5 effort levels · low, medium, high, xhigh, max"));
    assert!(tip.visible[2] > 0.0 && tip.visible[3] > 0.0, "the hover is not clipped away: {:?}", tip.visible);
}

/// Unnamed, the message would go on with the conversation's last agent, which may be another than the teammate's own.
#[test]
fn picking_a_model_of_the_teammates_own_agent_names_that_agent() {
    let mut rt = picker(vec![agent("claude", vec![m("fable", "Fable 5.2", &FIVE)])], None);
    let (x, y) = rt.find("model-claude-fable").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let pick = rt.state.picks.get(T).expect("picked");
    assert_eq!((pick.runtime.as_deref(), pick.model.as_str()), (Some("claude"), "fable"));
}

#[test]
fn a_model_the_catalogue_says_nothing_about_keeps_its_levels_as_its_line_in_words() {
    let rt = picker(vec![agent("claude", vec![m("claude-sonnet-5-5", "Sonnet 5.5", &["low", "high"])])], None);
    assert!(text_in(&rt, "model-claude-claude-sonnet-5-5").iter().any(|t| t == "Low, High"));
    let cursorish = ["low", "low-fast", "medium", "high", "xhigh", "max", "max-fast"];
    let rt = picker(vec![agent("cursor", vec![m("claude-opus-5-5", "Opus 5.5", &cursorish)])], None);
    assert!(text_in(&rt, "model-cursor-claude-opus-5-5").iter().any(|t| t == "Low to Max · Fast"), "{:?}", texts(&rt));
}

// --- older-claude-versions-are-folded.test.tsx: the fold

fn claude_now() -> Vec<Models> {
    vec![agent("claude", vec![m("opus", "Opus 5.5", &[])])]
}

#[test]
fn keeps_older_versions_out_of_the_list_until_it_is_opened_and_says_how_many_it_holds() {
    let mut rt = picker(claude_now(), Some("opus"));
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Opus 5.5"));
    assert!(!said.iter().any(|t| t == "Opus 4.8" || t == "Sonnet 4.6"), "{said:?}");
    let fold = node(&rt.accessibility_json(), "picker-fold-claude").cloned().expect("the fold");
    assert!(fold["states"].as_array().is_some_and(|s| s.iter().any(|v| v == "collapsed")), "{fold}");
    // Electron main: older-claude-versions-are-folded.test.tsx:79–96 includes eleven fixed versions.
    assert_eq!(text_in(&rt, "picker-fold-count-claude"), ["11"]);
    let (x, y) = rt.find("picker-fold-claude").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(texts(&rt).iter().any(|t| t == "Opus 4.8"), "opened, it shows them");
    assert!(texts(&rt).iter().any(|t| t == "Fable 5.1"), "the old Fable is in the fold");
}

#[test]
fn never_folds_away_the_route_in_use() {
    let rt = picker(claude_now(), Some("claude-opus-4-8"));
    assert!(texts(&rt).iter().any(|t| t == "Opus 4.8"));
    assert_eq!(text_in(&rt, "picker-fold-count-claude"), ["10"], "what is left under the fold is only the others");
}

#[test]
fn lets_a_search_reach_into_the_fold_without_opening_it() {
    let mut s = State::default();
    s.models.insert(T.into(), claude_now());
    s.model_query.text = "opus 4.8".into();
    let mut rt = Runtime::new(s, view, (600.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(texts(&rt).iter().any(|t| t == "Opus 4.8"), "{:?}", texts(&rt));
    assert!(rt.find("picker-fold-claude").is_none(), "searched, nothing is folded");
}

// --- the-picker-opens-on-what-works.test.ts: the window's group order

fn group_order(rt: &Runtime<State>) -> Vec<String> {
    // RoutePicker.tsx names a group on the person's own sign-in `<name> · your account`; the order is by the name.
    let names = ["Claude Code", "Codex CLI", "OpenCode"];
    texts(rt)
        .into_iter()
        .map(|t| t.trim_end_matches(" · your account").to_owned())
        .filter(|t| names.contains(&t.as_str()))
        .collect()
}

#[test]
fn the_window_lifts_what_can_run_and_sorts_alphabetically_inside_a_band() {
    // Listed codex, opencode, claude; codex is at its limit.
    let agents = vec![
        agent("codex", vec![m("gpt-5.6", "GPT-5.6", &[])]),
        agent("opencode", vec![m("opencode/beam-free", "Beam Free", &[])]),
        agent("claude", vec![m("sonnet", "Sonnet 5.5", &[])]),
    ];
    let mut s = State::default();
    s.models.insert(T.into(), agents);
    s.limited_runtimes.insert(locust_core::agent_accounts::usage_key("codex", None), "limited".into());
    let mut rt = Runtime::new(s, view, (600.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(group_order(&rt), ["Claude Code", "OpenCode", "Codex CLI"]);
}

#[test]
fn a_claude_accounts_group_has_its_own_fold_keyed_as_its_rows_are() {
    let mut s = State::default();
    s.models.insert(T.into(), claude_now());
    s.agent_accounts.accounts.push(locust_core::agent_accounts::Account {
        id: "account_work".into(),
        agent: locust_core::agent_accounts::Agent::Claude,
        name: "Work".into(),
        state: locust_core::agent_accounts::AccountState::Ready,
    });
    let mut rt = Runtime::new(s, view, (600.0, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("picker-fold-claude").is_some() && rt.find("picker-fold-claude:account_work").is_some());
    let (x, y) = rt.find("picker-fold-claude:account_work").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.find("model-claude-claude-opus-4-8:account_work").is_some(), "the account's older rows, under its own keys");
    let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("model-claude-claude-opus-4-8")).collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(keys.len(), unique.len(), "no key drawn twice: {keys:?}");
}

fn chip_runtime(runtime: &str, model: &str, model_display: &str, resolved: Option<(&str, &str)>) -> Runtime<State> {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Wren".into(),
        role: "Code".into(),
        runtime: Some(runtime.into()),
        model: Some(model.into()),
        account: None,
        busy: false,
        runs_in: "local".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    s.models.insert(
        "tm_1".into(),
        vec![engine::Models {
            runtime: runtime.into(),
            model: None,
            effort: None,
            teammate: Some("Wren".into()),
            models: vec![engine::Model {
                id: model.into(),
                name: model_display.into(),
                efforts: vec![],
            }],
        }],
    );
    s.settings_panel.agents = Some(vec![locust_core::agents::Found {
        id: runtime.into(),
        display_name: runtime.into(),
        installed: true,
        version: None,
        auth: locust_core::agents::Auth::Authenticated,
        ready: true,
        status: locust_core::agents::Probe::Ready,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }]);
    if let Some((k, v)) = resolved {
        s.resolved_model_names.insert(k.into(), v.into());
    }
    fn chip_view(s: &State, _cx: &mut Cx<State>) -> El {
        let p = Palette::new(true);
        crate::thread_view(s, &p)
    }
    let mut rt = Runtime::new(s, chip_view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// a-default-route-names-its-model.test.tsx
#[test]
fn names_the_model_the_default_turned_out_to_be_once_a_run_has_said() {
    let mut rt = chip_runtime(
        "claude",
        "account-default",
        "Account default",
        Some(("claude:account-default", "claude-opus-5-5")),
    );
    let chip_words = text_in(&rt, "model-chip").join(" ");
    assert!(chip_words.contains("Opus 5.5"), "got: {chip_words}");
    assert!(!chip_words.contains("account-default"));
    let (x, y) = rt.find("model-chip").expect("model-chip");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-chip-tip-tooltip"));
    let tip_text = tip.and_then(|e| e.label).unwrap_or_default();
    assert!(tip_text.contains("its own default model, Opus 5.5 on its last run"), "got: {tip_text}");
    assert!(!tip_text.contains("account-default"));
}

// a-default-route-names-its-model.test.tsx
#[test]
fn reads_as_the_runtime_alone_until_then_and_never_as_its_id() {
    let mut rt = chip_runtime("claude", "account-default", "Account default", None);
    let chip_words = text_in(&rt, "model-chip").join(" ");
    assert!(chip_words.contains("Claude"), "got: {chip_words}");
    assert!(!chip_words.contains("No AI agent"));
    assert!(!chip_words.contains("account-default"));
    assert!(!chip_words.contains("Account default"));
    let (x, y) = rt.find("model-chip").expect("model-chip");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-chip-tip-tooltip"));
    let tip_text = tip.and_then(|e| e.label).unwrap_or_default();
    assert!(tip_text.contains("its own default model"), "got: {tip_text}");
    assert!(!tip_text.contains("account-default"));
}

// the-chip-keeps-free.test.ts
#[test]
fn the_chip_draws_free_as_its_own_tag_outside_the_truncated_name() {
    let rt = chip_runtime(
        "opencode",
        "opencode/muse-spark-1.3-contributor-free",
        "Muse Spark 1.3 Contributor Free",
        None,
    );
    assert!(rt.find("model-chip-free").is_some(), "Free tag should be drawn as its own element");
    assert_eq!(text_in(&rt, "model-chip-free"), vec!["Free"]);
    let chip_words = text_in(&rt, "model-chip");
    // Its name without the tag, then its effort: this route lists no levels, so "Fixed" (Composer.tsx effortPhrase).
    assert_eq!(chip_words, ["Muse Spark 1.3 Contributor", "Free", "· Fixed"]);
}

// routeChipReading.test.ts
#[test]
fn the_model_and_its_effort_read_as_one_control() {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Wren".into(),
        role: "Code".into(),
        runtime: Some("claude".into()),
        model: Some("haiku".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    s.models.insert(
        "tm_1".into(),
        vec![engine::Models {
            runtime: "claude".into(),
            model: None,
            effort: Some("medium".into()),
            teammate: None,
            models: vec![engine::Model { id: "haiku".into(), name: "Haiku 5.5".into(), efforts: vec!["medium".into()] }],
        }],
    );
    fn view_chip(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view_chip, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(text_in(&rt, "model-chip").join(" "), "Haiku 5.5 · Medium");

    rt.update(|s, _| {
        s.picks.insert("tm_1".into(), TurnPick { model: "opus".into(), effort: Some("high-fast".into()), runtime: None, account: None });
        s.models.get_mut("tm_1").unwrap()[0].models.push(engine::Model { id: "opus".into(), name: "Opus 5.5".into(), efforts: vec!["high-fast".into()] });
    });
    rt.frame(0.016);
    assert_eq!(text_in(&rt, "model-chip").join(" "), "Opus 5.5 · High · Fast");
}

// the-header-says-money-or-nothing.test.ts
#[test]
fn what_the_conversations_header_says_a_run_cost_is_money_or_nothing() {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Wren".into(),
        role: "Code".into(),
        runtime: Some("claude".into()),
        model: Some("opus".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    let mut snap = ledger::Snapshot::default();
    snap.cost = Some(locust_core::benchmark::RunCost { input_tokens: Some(9000), output_tokens: Some(240), usd: Some(0.12), ..Default::default() });
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: s.teammates[0].clone(),
        conversation: Conversation::default(),
        items: vec![],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: snap,
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    fn view_hdr(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view_hdr, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(text_in(&rt, "thread-header-route").join(" ").contains(" · $0.12"));

    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().snapshot.cost = Some(locust_core::benchmark::RunCost {
            input_tokens: Some(9000),
            output_tokens: Some(240),
            plan: true,
            ..Default::default()
        });
    });
    rt.frame(0.016);
    let words = text_in(&rt, "thread-header-route").join(" ");
    assert!(!words.contains("9.0k") && !words.contains("in your plan"), "got: {words}");
}

// connectors-are-not-the-mode.test.tsx
#[test]
fn reaches_the_screen_without_opening_the_menu() {
    let mut rt = chip_runtime("claude", "sonnet", "Sonnet 5.5", None);
    let (x, y) = rt.find("mode-chip").expect("mode-chip");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("mode-chip-tip-tooltip"));
    let tip_text = tip.and_then(|e| e.label).unwrap_or_default();
    assert!(tip_text.contains("Your connectors work"), "got: {tip_text}");
}

// a-restored-queue-offers-its-actions.test.tsx
#[test]
fn the_restored_queue_shows_the_original_words_its_hold_reason_and_edit_discard_and_send() {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Ash".into(),
        role: "Code".into(),
        runtime: Some("opencode".into()),
        model: Some("opencode/free".into()),
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation { conversation_id: Some("conv_1".into()), ..Default::default() });
    s.queue_rows.push(crate::composer::QueuedRow {
        id: "q1".into(),
        key: "conv_1".into(),
        text: "Please review paragraph two.".into(),
        origin: crate::composer::Origin::Person,
        attachments: vec![],
        issue: None,
        restored: true,
        held: None,
        retry_at: None,
        wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    });
    fn view_q(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view_q, (1000.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let q = text_in(&rt, "queued").join(" | ");
    assert!(q.contains("Please review paragraph two."), "got: {q}");
    assert!(q.contains("Saved before Locust closed"), "got: {q}");
    assert!(q.contains("press Send to continue"), "got: {q}");
    assert!(q.contains("Edit") && q.contains("Discard") && q.contains("Send now"), "got: {q}");
    assert!(!q.contains("Sends when Ash finishes"));
}

#[test]
fn a_queue_read_failure_is_visible_even_when_no_rows_can_be_displayed() {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Ash".into(),
        role: "Code".into(),
        runtime: Some("opencode".into()),
        model: Some("opencode/free".into()),
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    s.queue_error = Some("Saved messages are unreadable; the file has been kept.".into());
    fn view_qe(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view_qe, (1000.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(texts(&rt).iter().any(|w| w.contains("Saved messages are unreadable; the file has been kept.")));
}

// a-row-repeats-nothing-its-heading-says.test.tsx
#[test]
fn leaves_out_a_line_that_only_names_the_group_and_the_ready_tag() {
    let rt = picker(
        vec![
            agent("antigravity", vec![m("flash", "Flash", &[])]),
            agent("opencode", vec![m("opencode/glm-5.3-flash-free", "GLM 5.3 Flash Free", &[])]),
        ],
        None,
    );
    let flash = text_in(&rt, "model-antigravity-flash");
    assert!(!flash.iter().any(|w| w == "READY"));
    assert!(!flash.iter().any(|w| w.contains("Through Antigravity")));
}

// three-placements.test.ts, part 1, in the window: the header's route line is the runtime and then the mission strip.
#[test]
fn the_conversations_header_names_the_model_and_says_the_phase_only_when_it_is_news() {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(),
        name: "Wren".into(),
        role: "Code".into(),
        runtime: Some("claude".into()),
        model: Some("sonnet".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    let mut snap = ledger::Snapshot::default();
    snap.running = true;
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: s.teammates[0].clone(),
        conversation: Conversation::default(),
        items: vec![],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: snap,
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    fn view_hdr(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view_hdr, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    // Electron App.tsx:10260–10270,10339–10358 says the runtime upstairs and the model below.
    assert_eq!(text_in(&rt, "thread-header-role").join(" "), "Code · Claude Code");
    assert_eq!(text_in(&rt, "thread-header-route").join(" "), "Sonnet 5.5 · running");

    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = false);
    rt.frame(0.016);
    assert_eq!(text_in(&rt, "thread-header-route").join(" "), "Sonnet 5.5", "a finished run says nothing about it");

    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.failed = true);
    rt.frame(0.016);
    assert_eq!(text_in(&rt, "thread-header-route").join(" "), "Sonnet 5.5 · failed");
}

// Electron's `a-picker-row-is-named-not-an-id.test.tsx`: OpenCode's catalogue names a model by its id without the
// provider, and the picker drew that raw while the chip spelled it.

// case: named by its id without the provider is spelled out
#[test]
fn an_opencode_model_named_by_its_bare_id_is_spelled_out() {
    let rt = picker(vec![agent("opencode", vec![m("opencode/ling-3.0-flash-fin-free", "ling-3.0-flash-fin-free", &[])])], None);
    let row = text_in(&rt, "model-opencode-opencode/ling-3.0-flash-fin-free");
    assert!(!row.iter().any(|t| t == "ling-3.0-flash-fin-free"), "{row:?}");
    assert!(row.iter().any(|t| t.starts_with("Ling 3.0 Flash Fin")), "{row:?}");
}

// case: with a name of its own keeps that name exactly
#[test]
fn an_opencode_model_with_a_name_of_its_own_keeps_it_exactly() {
    let rt = picker(vec![agent("opencode", vec![m("opencode/big-pickle", "Big Pickle", &[])])], None);
    assert!(text_in(&rt, "model-opencode-opencode/big-pickle").iter().any(|t| t == "Big Pickle"));
    // A name the runtime gave, however it is cased, is never restyled.
    let rt = picker(vec![agent("opencode", vec![m("opencode/qwen-x", "qwen x (beta)", &[])])], None);
    assert!(text_in(&rt, "model-opencode-opencode/qwen-x").iter().any(|t| t == "qwen x (beta)"));
}

#[test]
fn reads_as_a_name_rather_than_an_identifier() {
    // case: reads as a name rather than an identifier
    let mut rt = picker(vec![agent("opencode", vec![m("muse-spark-1.3-contributor-free", "muse-spark-1.3-contributor-free", &[])])], None);
    rt.frame(0.016);
    let words = texts(&rt);
    assert!(words.iter().any(|t| t == "Muse Spark 1.3 Contributor Free"), "{words:?}");
    assert!(!words.iter().any(|t| t == "muse-spark-1.3-contributor-free"));
}
#[test]
fn leaves_a_name_the_runtime_really_gave_exactly_as_it_wrote_it() {
    // case: leaves a name the runtime really gave exactly as it wrote it
    let mut rt = picker(vec![agent("opencode", vec![m("cursor-grok-4.6-high", "Cursor Grok 4.6", &[])])], None);
    rt.frame(0.016);
    assert!(texts(&rt).iter().any(|t| t == "Cursor Grok 4.6"));
}
#[test]
fn reads_account_default_in_every_group_as_claude_codes_row_does() {
    // case: reads "Account Default" in every group, as Claude Code's row does
    let mut rt = picker(vec![agent("opencode", vec![m("account-default", "Account default", &[])])], None);
    rt.frame(0.016);
    assert!(texts(&rt).iter().any(|t| t == "Account Default"));
    assert!(!texts(&rt).iter().any(|t| t == "Account default"));
}
fn qa_models() -> Runtime<State> {
    picker(vec![agent("opencode",vec![
        m("opencode/muse-spark-1.2-contributor-free","Muse Spark 1.2 (contributor, free)",&[]),
        m("opencode/big-pickle","Big Pickle",&[]),
    ])],None)
}
// case: says which OpenCode model is free
#[test]
fn says_which_opencode_model_is_free() {
    let mut rt = qa_models(); rt.frame(0.016);
    let line = text_in(&rt,"model-opencode-opencode/muse-spark-1.2-contributor-free").join(" ");
    assert!(line.contains("Free") || line.contains("no sign-in"),"{line}");
}
// case: draws the rows it was given
#[test]
fn draws_the_rows_it_was_given() {
    let mut rt = qa_models(); rt.frame(0.016);
    let words = texts(&rt);
    assert!(words.iter().any(|s| s=="Muse Spark 1.2 (contributor, free)"),"{words:?}");
    assert!(words.iter().any(|s| s=="Big Pickle"),"{words:?}");
}

/// `.lc-picker__row { width: 100% }` (shell.css:14235): the chosen row's fill, and every row's press, run the width of
/// the list, however short the model's name.
#[test]
fn every_row_is_as_wide_as_the_list() {
    let mut rt = picker(vec![agent("claude", vec![m("opus", "Opus", &[]), m("sonnet", "A model with a much longer name", &["low", "high"])])], Some("opus"));
    rt.frame(0.016);
    let wide = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen")).0;
    let (list, short, long) = (wide("model-menu"), wide("model-claude-opus"), wide("model-claude-sonnet"));
    let pad = crate::look::controls::Look::new(true).t.px("space-3");
    for (name, drawn) in [("Opus", short), ("the long name", long)] {
        assert!((drawn[0] - (list[0] + pad)).abs() < 0.5, "{name} starts at {} in a list at {}", drawn[0], list[0]);
        assert!((drawn[2] - (list[2] - 2.0 * pad)).abs() < 0.5, "{name} is {} wide in a list {} wide", drawn[2], list[2]);
    }
}

/// The chip's tooltip, once the pointer has rested on it.
fn chip_tip(rt: &mut Runtime<State>) -> String {
    let (x, y) = rt.find("model-chip").expect("model-chip");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-chip-tip-tooltip")).and_then(|e| e.label).unwrap_or_default()
}

// your-own-model-is-named-as-yours.test.tsx
// case: reads as itself in the chat bar, with the exact route one hover away
#[test]
fn reads_as_itself_in_the_chat_bar_with_the_exact_route_one_hover_away() {
    // ACME as Electron's test has it: an own model the person named "Acme Chat", listed with no effort levels.
    let mut rt = chip_runtime("opencode", "own-a1b2c3d0/acme-70b", "Acme Chat", None);
    // Effort sits on the same control. This model has none to choose, so the words are its name and Fixed.
    let words = text_in(&rt, "model-chip").join(" ");
    assert_eq!(words, "Acme Chat · Fixed");
    assert!(!words.contains("OpenCode"));
    assert_eq!(chip_tip(&mut rt), "OpenCode / own-a1b2c3d0/acme-70b");
    // The agent's name stays in the tooltip of every route; the face is the model and its effort.
    let mut ordinary = chip_runtime("opencode", "opencode/ling-3.0-flash-fin-free", "Ling 3.0 Flash Fin Free", None);
    let words = text_in(&ordinary, "model-chip").join(" ");
    assert!(!words.starts_with("OpenCode /"), "{words}");
    assert_eq!(chip_tip(&mut ordinary), "OpenCode / opencode/ling-3.0-flash-fin-free");
}

// Composer.tsx: with nothing on the machine able to take work, the chip names no route, and neither does its tooltip.
#[test]
fn with_no_agent_able_to_start_the_chip_and_its_tooltip_say_so() {
    let mut rt = chip_runtime("opencode", "opencode/ling-3.0-flash-fin-free", "Ling 3.0 Flash Fin Free", None);
    rt.update(|s, _| s.settings_panel.agents.as_mut().unwrap()[0].ready = false);
    // Past the free tag's exit, which stays listed while it fades.
    rt.frame(0.016);
    rt.frame(1.0);
    assert_eq!(text_in(&rt, "model-chip").join(" "), "No AI agent");
    assert_eq!(chip_tip(&mut rt), "No AI agent on this machine can start yet.");
}

// Composer.tsx:2986–2989 and shell.css:470–476,19006–19008,19031–19033.
#[test]
fn job233_the_composer_dot_keeps_the_makers_absence_and_readiness() {
    let mut rt = Box::new(chip_runtime("opencode", "own-a1b2c3d0/acme-70b", "Acme Chat", None));
    let dot = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("chip-dot")).expect("route chip dot");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(dot(&rt).rect[2..4], [6.0,6.0]);
    assert_eq!(dot(&rt).fill, l.c("lime-text"));
    rt.update(|s,_| s.settings_panel.agents.as_mut().unwrap()[0].ready = false);
    rt.frame(0.016);
    rt.frame(1.0);
    assert_eq!(text_in(&rt,"model-chip").join(" "), "No AI agent");
    assert_eq!(dot(&rt).rect[2..4], [6.0,6.0]);
    assert_eq!(dot(&rt).fill, l.c("text-muted"));
}

// case: offers nothing when no mission is running
// Electron: apps/desktop/src/renderer/src/status.test.ts:359–363.
#[test]
fn an_idle_chip_only_opens_models_even_with_a_finished_run_in_the_ledger() {
    let mut s = State::default();
    crate::scenes::thread_end_scene(&mut s);
    s.demo = false;
    let finished = &s.ledger.as_ref().expect("the recorded turn").snapshot;
    assert_eq!(finished.tip, "synthetic-ledger");
    assert!(!finished.running);
    let mut rt = Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)),
        (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(chip_tip(&mut rt), "Claude Code / sonnet", "no handoff tooltip on a finished run");
    let (x, y) = rt.find("model-chip").expect("the ordinary model control");
    let previous = MODEL_REQUEST.with(|r| r.replace(Some(|_, _| {})));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.65);
    MODEL_REQUEST.with(|r| r.set(previous));
    assert!(rt.find("model-picker").is_some(), "idle click opens only the ordinary picker");
    rt.update(|s, _| {
        assert!(s.flight.is_none(), "no run started");
        assert!(!s.stopping.is_pending(), "no run stopped");
    });
}

// case: draws a row with nothing extra at least 32px tall
// Electron: apps/desktop/src/renderer/src/a-row-repeats-nothing-its-heading-says.test.tsx:114.
// RoutePicker.tsx:537–549 and shell.css:14265–14269 (var(--lc-space-2)).
#[test]
fn the_drawn_plain_route_keeps_the_minimum_button_target() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = State::default();
    s.models.insert(T.into(), vec![agent("codex", vec![m("synthetic-model", "Plain route", &[])])]);
    s.resolved_model_names.insert("codex:synthetic-model".into(), "Through Codex CLI".into());
    let mut rt = Runtime::new(s, view, (600.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let key = "model-codex-synthetic-model";
    let (rect, _) = rt.presented(key).expect("plain route is drawn");
    assert_eq!(text_in(&rt, key), ["Plain route"], "the bare row says only the name");
    assert!(rect[3] >= 32.0, "a plain route keeps its 32px button target: {rect:?}");
}

// case: keeps a line that says something of its own
// Electron: apps/desktop/src/renderer/src/a-row-repeats-nothing-its-heading-says.test.tsx:79.
// RoutePicker.tsx:535–540,580–605; shell.css:14296–14304 (--lc-text-description, --lc-text-muted).
#[test]
fn a_drawn_model_row_keeps_free_words_its_endpoint_or_a_reset_and_sign_in() {
    use locust_core::{agents::{Auth, Found, Probe}, own_models::{PublicOwnModel, own_route_model}};
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = State::default();
    let own_id = own_route_model("ab12cd34", "acme-chat");
    let free_id = "opencode/ling-3.0-flash-fin-free";
    s.models.insert(T.into(), vec![
        agent("opencode", vec![m(free_id, "Ling Free", &[]), m(&own_id, "Acme Chat", &[])]),
        agent("claude", vec![m("some-version", "Sonnet", &[])]),
        agent("codex", vec![m("account-default", "Account default", &[])]),
    ]);
    s.own_models.models.push(PublicOwnModel {
        own_id: "ab12cd34".into(), name: "Acme Chat".into(), base_url: "https://llm.acme.example/v1".into(),
        model: "acme-chat".into(), has_key: false, chat_only: false, created_at: "2026-09-28T12:00:00Z".into(),
    });
    s.limited_runtimes.insert("codex".into(), "resets in 2 hours".into());
    s.settings_panel.agents = Some(vec![Found {
        id: "claude".into(), display_name: "Claude Code".into(), installed: true, version: None,
        auth: Auth::Unauthenticated, ready: false, status: Probe::AuthRequired, unsupported_note: None,
        through_cli: false, checking: false,
    }]);
    let mut rt = Runtime::new(s, view, (800.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(text_in(&rt, &format!("model-opencode-{free_id}")).iter().any(|t| t == "Free · no sign-in"), "the free route says it needs no sign-in");
    assert!(text_in(&rt, &format!("model-opencode-{own_id}")).iter().any(|t| t == "Your model · llm.acme.example"), "the own route names its public endpoint");
    let limited = text_in(&rt, "model-codex-account-default");
    assert!(limited.iter().any(|t| t == "AT LIMIT") && limited.iter().any(|t| t == "resets in 2 hours"), "the model's limit keeps its reset alongside the tag: {limited:?}");
    let signed_out = text_in(&rt, "model-claude-some-version");
    assert!(signed_out.iter().any(|t| t == "SIGN IN"), "a signed-out runtime says SIGN IN");
    assert!(!signed_out.iter().any(|t| t == "Through Claude Code"), "the signed-out row does not repeat the heading");
}

fn fold_rule(selector: &str, property: &str) -> &'static str {
    let shell = include_str!("../../../desktop/src/renderer/src/shell.css");
    let block = shell.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    block.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == property).then(|| value.trim().trim_end_matches(';'))
    }).unwrap()
}

fn fold_element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("the mounted picker has no {key}"))
}

// RoutePicker.tsx:684–696; shell.css:14189–14232. The full-width disclosure is
// inset independently of ordinary route rows, says its count and turns one chevron.
#[test]
fn job172_older_disclosure_uses_electrons_insets_and_turns_its_chevron_in_place() {
    let mut rt = picker(claude_now(), Some("opus"));
    let px = |word: &str| word.strip_suffix("px").unwrap().parse::<f32>().unwrap();
    let selector = ".lc-picker__fold";
    let pad: Vec<f32> = fold_rule(selector, "padding").split_whitespace().map(px).collect();
    let gap = px(fold_rule(selector, "gap"));
    let l = crate::look::controls::Look::new(true);
    let [list_x, _, list_w, _] = fold_element(&rt, "model-menu").target;
    let fold = fold_element(&rt, "picker-fold-claude");
    let mark = fold_element(&rt, "picker-fold-mark-claude");
    let label = fold_element(&rt, "picker-fold-label-claude");
    let count = fold_element(&rt, "picker-fold-count-claude");
    assert_eq!(fold.label.as_deref(), Some("Older versions 11"));
    assert_eq!(fold.target[0] - list_x, l.t.px("space-3"));
    assert_eq!(fold.target[2], list_w - 2.0 * l.t.px("space-3"));
    assert_eq!(fold.radius, l.t.px("radius-control"));
    assert!((fold.target[3] - (pad[0] + pad[2] + l.t.px("text-description") * crate::look::type_::LEADING)).abs() < 0.6);
    assert_eq!(mark.target[0] - fold.target[0], pad[3]);
    assert_eq!(mark.target[2], px(fold_rule(".lc-picker__foldmark", "width")));
    assert!((label.target[0] - mark.target[0] - mark.target[2] - gap).abs() < 0.02);
    assert!((count.target[0] - label.target[0] - label.target[2] - gap).abs() < 0.02);
    let turn = |selector| fold_rule(selector, "transform").strip_prefix("rotate(").unwrap()
        .strip_suffix("deg)").unwrap().parse::<f32>().unwrap().to_radians();
    let rest = turn(".lc-picker__foldmark");
    let opened = turn(".lc-picker__foldmark.is-open");
    let angle = |rt: &Runtime<State>| rt.presented_pose("picker-fold-mark-claude").unwrap().rotation();
    assert!((angle(&rt) - rest).abs() < 0.002);

    let (x, y) = rt.find("picker-fold-claude").unwrap();
    let seconds = l.t.raw("motion-hover").trim_end_matches("ms").parse::<f64>().unwrap() / 1000.0;
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(seconds / 4.0);
    assert!((0.01..0.99).contains(&fold_element(&rt, "picker-fold-claude").hover));
    rt.frame(seconds);
    assert!((fold_element(&rt, "picker-fold-claude").hover - 1.0).abs() < 0.002);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(seconds / 4.0);
    assert!((rest..opened).contains(&angle(&rt)) && angle(&rt) > rest + 0.01);
    rt.frame(seconds);
    assert!((angle(&rt) - opened).abs() < 0.002);
    let after = fold_element(&rt, "picker-fold-claude").target;
    // shell.css:14160–14164,18077–18085: the auto track takes room once the
    // open list overflows, but does not move either the fold or its words.
    assert_eq!([after[0], after[1], after[3]], [fold.target[0], fold.target[1], fold.target[3]]);
    let track = px(fold_rule("::-webkit-scrollbar", "width"));
    assert!((fold.target[2] - after[2] - track).abs() < 0.02, "the open list reserves an auto scrollbar track");
    let opus = fold_element(&rt, "model-claude-claude-opus-5").target;
    let fable = fold_element(&rt, "model-claude-claude-fable-5-1").target;
    let opus_4 = fold_element(&rt, "model-claude-claude-opus-4-8").target;
    assert!((opus[1] - after[1] - after[3]).abs() < 0.02, "the old rows follow at once, with no extra gap");
    assert!((fable[1] - opus[1] - opus[3]).abs() < 0.02 && fable[1] < opus_4[1],
        "the runtime's flagships go first under the fold (RoutePicker.tsx:275–295)");
}

// RoutePicker.tsx:679–696: capped count, fold, then the rows sharing the group's space.
#[test]
fn job172_older_disclosure_follows_the_capped_count() {
    let models = (0..locust_core::recent_routes::ROUTE_GROUP_LIMIT + 1)
        .map(|i| m(&format!("sample-{i}"), &format!("Sample {i}"), &[])).collect();
    let rt = picker(vec![agent("claude", models)], None);
    let capped = rt.elements().into_iter()
        .find(|el| el.text.as_deref() == Some("1 more model · type to search them"))
        .expect("the capped group says how many it holds back");
    let fold = fold_element(&rt, "picker-fold-claude");
    assert!(capped.target[1] + capped.target[3] <= fold.target[1] + 0.02);
}

// RoutePicker.tsx:418,617,684–696: a real focusable button opens with Enter,
// collapses on a second press and starts closed after the model chip reopens it.
#[test]
fn job172_the_model_chips_disclosure_is_keyboard_reachable_and_resets_on_reopen() {
    let mut s = State::default();
    crate::scenes::thread_end_scene(&mut s);
    s.demo = false;
    let id = s.ledger.as_ref().unwrap().header.id.clone();
    s.models.insert(id, claude_now());
    let mut rt = Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)),
        (1219.0, 800.0), Env::new(true, 1.0));
    let click = |rt: &mut Runtime<State>, key: &str| {
        let (x,y) = rt.find(key).unwrap();
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        rt.frame(0.24);
    };
    rt.frame(0.0);
    let previous = MODEL_REQUEST.with(|r| r.replace(Some(|_, _| {})));
    click(&mut rt, "model-chip");
    // Let keyboard focus visit controls, then drive Enter through the keyed
    // fold (the button itself, not a parent or an artificial state update).
    rt.set_tab_visits_controls(true);
    for _ in 0..40 {
        if fold_element(&rt, "picker-fold-claude").focus_visible { break; }
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() });
        rt.frame(0.016);
    }
    assert!(fold_element(&rt, "picker-fold-claude").focus_visible);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
    rt.frame(0.24);
    assert!(rt.state.older_models_open);
    click(&mut rt, "picker-fold-claude");
    assert!(!rt.state.older_models_open);
    click(&mut rt, "picker-fold-claude");
    assert!(rt.state.older_models_open);
    click(&mut rt, "model-chip");
    click(&mut rt, "model-chip");
    MODEL_REQUEST.with(|r| r.set(previous));
    let fold = node(&rt.accessibility_json(), "picker-fold-claude").cloned().unwrap();
    assert!(fold["states"].as_array().is_some_and(|states| states.iter().any(|v| v == "collapsed")), "{fold}");
    assert!(!rt.state.older_models_open);
}

// Opt-in screenshot witness for the two mounted RoutePicker.tsx:684–696 states.
// Uses the same named model menu scene as the Electron comparison; no picture pin.
#[test]
#[ignore = "opt-in full-window Older versions comparison capture"]
fn job172_capture_older_versions_on_the_real_picker() {
    fn seed(s: &mut State) {
        crate::scenes::menu_model_scene(s);
        s.appearance = Some(std::env::var_os("LOCUST_PICKER_LIGHT").is_none());
        s.mac_glass = false;
        s.home.current_version = "0.883.0".into();
    }
    const SCENES: &[(&str, fn(&mut State))] = &[("older-versions", seed)];
    let path = std::path::PathBuf::from(std::env::var_os("LOCUST_PICKER_CAPTURE").expect("capture path"));
    let tree = path.with_extension("tree.json");
    let mut args = vec![
        "--scene".into(), "older-versions".into(),
        "--size".into(), "1219x800".into(),
        "--snap".into(), path.to_string_lossy().into_owned(),
        "--tree".into(), tree.to_string_lossy().into_owned(),
        "--at".into(), "1".into(), "--scale".into(), "1".into(),
    ];
    if std::env::var_os("LOCUST_PICKER_EXPAND").is_some() {
        let clicks = path.with_extension("script.json");
        std::fs::write(&clicks, r#"[{"t":0.35,"type":"click","key":"picker-fold-claude"}]"#).unwrap();
        args.extend(["--script".into(), clicks.to_string_lossy().into_owned()]);
    }
    crate::picture_render(SCENES, args);
}

fn a28_rect(rt: &Runtime<State>, matching: impl Fn(&rune::ElementInfo) -> bool) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && matching(e)).expect("mounted picker element").target
}

fn a28_px(word: &str) -> f32 {
    word.strip_suffix("px").unwrap().parse().unwrap()
}

fn a28_near(actual: f32, expected: f32, part: &str) {
    assert!((actual - expected).abs() < 0.55, "{part}: measured {actual}, Electron {expected}");
}

// case: RoutePicker.tsx:617–628,645–649; shell.css:14080–14122,14160–14164 — list starts after the padded search and its rule.
#[test]
fn job182_a28_search_and_list_use_electrons_header_geometry() {
    let rt = picker(claude_now(), Some("opus"));
    let l = crate::look::controls::Look::new(true);
    let lead: f32 = l.t.raw("leading-prose").parse().unwrap();
    let pad_y = a28_px(fold_rule(".lc-picker__head", "padding").split_whitespace().next().unwrap());
    let border = a28_px(fold_rule(".lc-picker__head", "border-bottom").split_whitespace().next().unwrap());
    let search = fold_element(&rt, "model-search").target;
    let list = fold_element(&rt, "model-menu").target;
    let slash = a28_rect(&rt, |e| e.text.as_deref() == Some("/"));
    a28_near(slash[0] - list[0], l.t.px("space-5"), "search head's horizontal inset");
    a28_near(search[0] - slash[0] - slash[2], a28_px(fold_rule(".lc-picker__head", "gap")), "slash to input");
    a28_near(search[3], l.t.px("text-control") * lead, "search line height");
    a28_near(list[1] - search[1] - search[3], pad_y + border, "list after search's bottom padding and rule");
}

// case: RoutePicker.tsx:740–744; shell.css:14311–14329 — no slider means no gap, and the list's footer keeps its own rule.
#[test]
fn job182_a28_privacy_foot_reserves_only_electrons_padding_rule_and_line() {
    let rt = picker(claude_now(), Some("opus"));
    let l = crate::look::controls::Look::new(true);
    let lead: f32 = l.t.raw("leading-prose").parse().unwrap();
    let list = fold_element(&rt, "model-menu").target;
    let note = a28_rect(&rt, |e| e.text.as_deref() == Some("Privacy and permissions live in Settings."));
    let pad_y = a28_px(fold_rule(".lc-picker__foot", "padding").split_whitespace().next().unwrap());
    let border = a28_px(fold_rule(".lc-picker__foot", "border-top").split_whitespace().next().unwrap());
    assert!(rt.find("effort-panel").is_none(), "this route takes no effort");
    a28_near(note[0] - list[0], l.t.px("space-5"), "footer horizontal inset");
    a28_near(note[1] - list[1] - list[3], pad_y + border, "footer rule and padding, without a ghost effort row");
    a28_near(note[3], l.t.px("text-description") * lead, "Privacy line height");
}

// case: RoutePicker.tsx:740–744; shell.css:14323–14330 — an actual effort control is followed by its own bottom margin.
#[test]
fn job182_a28_effort_not_privacy_owns_the_conditional_gap() {
    let rt = picker(vec![agent("claude", vec![m("opus", "Opus", &["low", "medium", "high"])])], Some("opus"));
    let l = crate::look::controls::Look::new(true);
    let panel = fold_element(&rt, "effort-panel").target;
    let note = a28_rect(&rt, |e| e.text.as_deref() == Some("Privacy and permissions live in Settings."));
    a28_near(note[1] - panel[1] - panel[3], l.t.px("space-4"), "effort panel's bottom margin");
    a28_near(panel[2], PICKER_W - 2.0 - 2.0 * l.t.px("space-5"), "effort uses the whole picker slot");
    a28_near(fold_element(&rt, "effort-scale").target[2], panel[2], "track uses the whole slot");
}

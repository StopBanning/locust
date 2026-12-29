use super::*;
use locust_core::context_usage::Reading;
use locust_core::ledger_write::LedgerWriter;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

struct Temp(std::path::PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "locust-compact-menu-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join("electron/mission-ledger")).unwrap();
        Self(dir)
    }

    fn store(&self) -> store::Store {
        store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(runtime: &str, window: u64, reported: Option<u64>) -> (Temp, State) {
    let temp = Temp::new();
    let store = temp.store();
    let mut w =
        LedgerWriter::create_runtime(&store, "compact_ui", "Starter", "sample", runtime, runtime, &[], None).unwrap();
    let mut usage = json!({"contextTokens":118_000, "contextWindow":window});
    if let Some(n) = reported {
        usage["autoCompactThreshold"] = json!(n);
    }
    w.append("run.completed", json!({"usage":usage}), Some("session_123"))
        .unwrap();
    drop(w);

    let mut session = ledger::Session::new(store.ledger_dir().unwrap(), "compact_ui".into());
    let snapshot = session.poll().unwrap();
    let mut s = State::default();
    s.data = Some(store);
    s.browser.initialized = true;
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.appearance = Some(true);
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate {
            id: "compact_teammate".into(),
            name: "Teammate".into(),
            role: String::new(),
            runtime: Some(runtime.into()),
            model: Some("sample".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        },
        conversation: Conversation {
            conversation_id: Some("compact_ui".into()),
            turns: vec![],
        },
        items: vec![],
        dir: Default::default(),
        worker: None,
        snapshot,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s.runtime_commands.by_runtime.insert(
        runtime.into(),
        vec![CommandInfo {
            name: "compact".into(),
            description: String::new(),
            argument_hint: String::new(),
        }],
    );
    (temp, s)
}

fn menu_window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..25 {
        rt.frame(0.016);
    }
}

fn button(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .expect(key)
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    assert!(
        rt.element_at(x, y).is_some_and(|e| e.path().contains(key)),
        "hit the real {key}"
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn ready(rt: &mut rune::Runtime<State>) {
    // Same read the poll worker performs, driven synchronously off a real temp ledger (no wait or real CLI).
    let scope = compact_scope(&rt.state).unwrap();
    let choice =
        locust_core::native::auto_compact_for_menu(rt.state.data.as_ref().unwrap(), &scope.1, &scope.2).unwrap();
    rt.update(|s, _| {
        s.runtime_commands.compact_for = Some(scope);
        s.runtime_commands.compact_choice = Some(choice);
    });
    settle(rt);
}

fn words(rt: &rune::Runtime<State>, key: &str) -> String {
    button(rt, key).text.unwrap()
}

fn options(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.role == "option"
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("auto-compact-option-"))
        })
        .filter_map(|e| e.label)
        .collect()
}

// New UI: use the Claude Code panel's wording; Electron has no Auto-compact selector.
#[test]
fn the_context_menu_offers_only_levels_at_least_100k_that_fit_its_model() {
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let (_temp, s) = setup("codex", 400_000, Some(215_000));
        let mut rt = menu_window(s);
        rt.set_font_smoothing(smoothing);
        settle(&mut rt);
        press(&mut rt, "context-ring");
        ready(&mut rt);
        assert_eq!(
            button(&rt, "auto-compact-select").label.as_deref(),
            Some("Auto-compact at")
        );
        assert!(button(&rt, "auto-compact-section").rect[1] < button(&rt, "compact-now").rect[1]);
        press(&mut rt, "auto-compact-select");
        assert_eq!(options(&rt), ["Auto (215K)", "400K", "300K", "100K"]);
        assert_eq!(words(&rt, "auto-compact-until"), "97K until auto-compact");
    }
}

#[test]
fn auto_does_not_guess_the_models_limit_and_an_unknown_used_count_says_nothing() {
    let (_temp, s) = setup("codex", 400_000, None);
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    ready(&mut rt);
    press(&mut rt, "auto-compact-select");
    assert_eq!(options(&rt)[0], "Auto");
    assert!(rt.find("auto-compact-until").is_none());
    rt.update(|s, _| {
        let choice = s.runtime_commands.compact_choice.as_mut().unwrap();
        choice.reported_auto = Some(215_000);
        choice.reading = None;
    });
    settle(&mut rt);
    assert_eq!(options(&rt)[0], "Auto (215K)");
    assert!(rt.find("auto-compact-until").is_none());
    rt.update(|s, _| {
        s.runtime_commands.compact_choice.as_mut().unwrap().reading = Some(Reading {
            used: 300_000,
            window: 400_000,
            percent: 75,
        })
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "auto-compact-until"), "0 until auto-compact");
}

#[test]
fn a_runtime_without_the_setting_keeps_compact_now_without_a_dropdown() {
    let (_temp, s) = setup("opencode", 400_000, None);
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    assert_eq!(button(&rt, "compact-now").role, "menuitem");
    assert!(rt.find("auto-compact-section").is_none());
    assert!(compact_scope(&rt.state).is_none());
}

#[test]
fn picking_from_the_open_window_saves_one_row_and_reopens_with_that_choice() {
    let (temp, s) = setup("codex", 400_000, None);
    let _lock = locust_core::native::hooks::install(temp.store(), None);
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    ready(&mut rt);
    press(&mut rt, "auto-compact-select");
    press(&mut rt, "auto-compact-option-2");
    assert_eq!(words(&rt, "auto-compact-until"), "182K until auto-compact");
    let read = locust_core::native::auto_compact_for_menu(&temp.store(), "compact_ui", "codex").unwrap();
    assert_eq!(read.level, Level::Tokens(300_000));
    let log = std::fs::read_to_string(temp.store().write_path("compact_ui").unwrap()).unwrap();
    assert_eq!(log.matches("context.auto_compact_changed").count(), 1);
}

#[test]
fn an_option_from_the_old_frame_does_not_write_to_the_replacement_conversation() {
    let (temp, s) = setup("codex", 400_000, None);
    let _lock = locust_core::native::hooks::install(temp.store(), None);
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    ready(&mut rt);
    press(&mut rt, "auto-compact-select");
    let (x, y) = rt.find("auto-compact-option-2").unwrap();
    rt.pointer_down(x, y);
    rt.state.ledger.as_mut().unwrap().conversation.conversation_id = Some("other".into());
    rt.pointer_up(x, y);
    let log = std::fs::read_to_string(temp.store().write_path("compact_ui").unwrap()).unwrap();
    assert!(!log.contains("context.auto_compact_changed"));
    assert!(
        rt.state.runtime_commands.compact_choices_open,
        "the stale press never ran the save handler"
    );
}

#[test]
fn the_dropdown_moves_then_chooses_by_keyboard_and_escape_does_not_save() {
    let (temp, s) = setup("codex", 400_000, None);
    let _lock = locust_core::native::hooks::install(temp.store(), None);
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    ready(&mut rt);
    press(&mut rt, "auto-compact-select");
    rt.key(KeyEvent::from(Key::Down));
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(options(&rt).is_empty());
    assert_eq!(auto_compact::saved(&temp.store(), "compact_ui"), None);
    rt.key(KeyEvent::from(Key::Down));
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    assert_eq!(
        auto_compact::saved(&temp.store(), "compact_ui"),
        Some(Level::Tokens(400_000))
    );
}

#[test]
fn a_supported_runtime_can_open_its_context_setting_without_a_compact_command() {
    let (_temp, mut s) = setup("codex", 400_000, None);
    s.runtime_commands.by_runtime.clear();
    let mut rt = menu_window(s);
    press(&mut rt, "context-ring");
    ready(&mut rt);
    assert_eq!(button(&rt, "auto-compact-select").role, "combobox");
    assert!(rt.find("compact-now").is_none());
}

#[test]
fn a_breakdown_from_an_older_turn_cannot_supply_the_current_turns_numbers() {
    let (_temp, mut s) = setup("claude", 400_000, None);
    s.runtime_commands.ring_open = true;
    let scope = compact_scope(&s).unwrap();
    s.runtime_commands.breakdown_for = Some(scope.0.clone());
    s.runtime_commands.breakdown_tip = Some("prior_claude_tip".into());
    s.runtime_commands.breakdown = Some(locust_core::claude_context::ClaudeContextBreakdown {
        categories: vec![],
        used: 135_000,
        window: 1_000_000,
    });
    assert_eq!(context_counts(&s, &scope), (None, None));
    s.runtime_commands.breakdown_tip = Some(scope.1.clone());
    assert_eq!(context_counts(&s, &scope), (Some(135_000), Some(1_000_000)));
}

/// Composer.tsx:1558: "a keystroke that both dismissed a menu and killed a mission would be the worst kind of surprise".
#[test]
fn escape_with_the_context_menu_open_closes_it_and_leaves_the_run_going() {
    let (_temp, mut s) = setup("codex", 400_000, None);
    s.ledger.as_mut().unwrap().snapshot.running = true;
    let mut rt = menu_window(s);
    rt.on_key = Some(crate::on_key);
    // Whether the message box takes an Escape for itself: that is the one that stops the run.
    let takes = |rt: &mut rune::Runtime<State>| {
        let took = std::rc::Rc::new(std::cell::Cell::new(false));
        let told = took.clone();
        rt.update(move |s, tx| told.set(crate::composer_wiring::composer_input_key(s, &rune::Key::Escape.into(), tx)));
        settle(rt);
        took.get()
    };
    press(&mut rt, "composer");
    rt.update(|s, _| s.runtime_commands.ring_open = true);
    settle(&mut rt);
    assert!(ring_menu_shown(&rt.state));
    assert!(!takes(&mut rt), "one key does one thing");
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(!rt.state.runtime_commands.ring_open);
    for menu in [|s: &mut State| &mut s.plus_menu, |s: &mut State| &mut s.reference_menu] as [fn(&mut State) -> &mut bool; 2] {
        *menu(&mut rt.state) = true;
        assert!(!takes(&mut rt));
        *menu(&mut rt.state) = false;
    }
    assert!(takes(&mut rt), "the next one stops the run");
}

/// A key held a moment too long repeats: what closed the menu does not go on to stop the run.
#[test]
fn escape_held_down_closes_the_menu_and_never_stops_the_run() {
    let (_temp, mut s) = setup("codex", 400_000, None);
    s.demo = false;
    s.ledger.as_mut().unwrap().snapshot.running = true;
    let mut rt = menu_window(s);
    rt.on_key = Some(crate::on_key);
    press(&mut rt, "composer");
    rt.update(|s, _| {
        s.runtime_commands.ring_open = true;
        // A run still starting: a Stop is remembered for it, and seen here.
        let pane = s.ledger.as_ref().unwrap();
        s.flight = Some(Flight { teammate_id: pane.header.id.clone(), conversation_id: pane.conversation.conversation_id.clone(),
            header: None, after_tip: None, message: Some("Go".into()) });
    });
    settle(&mut rt);
    let stops = |s: &State| s.stop_when_named.is_some();
    assert!(!stops(&rt.state));
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(!rt.state.runtime_commands.ring_open);
    for _ in 0..3 {
        rt.repeat_key(rune::Key::Escape.into());
        settle(&mut rt);
    }
    assert!(!stops(&rt.state), "still the same press");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("composer") && e.focused), "still in the message box");
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(stops(&rt.state), "a press of its own stops it");
}

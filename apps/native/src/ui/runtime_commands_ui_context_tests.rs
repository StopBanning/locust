use super::*;

fn window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 900.0), rune::Env::new(true, 1.0));
    for _ in 0..25 {
        rt.frame(0.016);
    }
    rt
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

// case: Claude Code rail: the dropdown remains available when token usage is unavailable
#[test]
fn the_dropdown_remains_available_when_token_usage_is_unavailable() {
    let mut s = State::default();
    crate::scenes::context_menu_compact_scene(&mut s);
    s.ledger.as_mut().unwrap().snapshot.context = None;
    s.runtime_commands.compact_choice.as_mut().unwrap().reading = None;
    s.runtime_commands.breakdown = None;
    s.runtime_commands.ring_open = false;
    let mut rt = window(s);
    let (x, y) = rt.find("context-ring").expect("the context button with no usage reading");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..25 {
        rt.frame(0.016);
    }
    assert_eq!(element(&rt, "context-menu-reading").text.as_deref(), Some("Context usage unavailable"));
    assert_eq!(element(&rt, "auto-compact-select").role, "combobox");
    assert!(rt.find("auto-compact-until").is_none());
}

// case: Claude Code rail: Auto is recommended and the selected level is marked
#[test]
fn auto_is_recommended_and_the_selected_level_is_marked() {
    let mut s = State::default();
    crate::scenes::context_menu_compact_scene(&mut s);
    let rt = window(s);
    assert_eq!(element(&rt, "auto-compact-recommended").text.as_deref(), Some("Recommended"));
    assert_eq!(element(&rt, "auto-compact-option-0").label.as_deref(), Some("Auto (400K)"));
    assert_eq!(element(&rt, "auto-compact-note").text.as_deref(),
        Some("Lower uses less of your limit. Claude summarizes older messages sooner."));
    fn find_checked(node: &serde_json::Value) -> bool {
        if node["key"] == "auto-compact-option-0" {
            return node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "checked"));
        }
        node["children"].as_array().is_some_and(|children| children.iter().any(find_checked))
    }
    assert!(find_checked(&rt.accessibility_json()));
}

// case: Claude Code rail: the count uses the saved level and the measured context usage
#[test]
fn the_count_uses_the_saved_level_and_the_measured_context_usage() {
    let mut s = State::default();
    crate::scenes::context_menu_auto_scene(&mut s);
    s.runtime_commands.compact_choice.as_mut().unwrap().level = Level::Tokens(300_000);
    let rt = window(s);
    assert_eq!(element(&rt, "auto-compact-until").text.as_deref(), Some("182K until auto-compact"));
    assert!(element(&rt, "auto-compact-until").rect[1] < element(&rt, "compact-now").rect[1]);
}

// case: Claude Code rail: Compact session sends /compact in this conversation and keeps the draft
#[test]
fn compact_session_sends_compact_in_this_conversation_and_keeps_the_draft() {
    let mut s = State::default();
    crate::scenes::context_menu_auto_scene(&mut s);
    let store = s.data.as_ref().unwrap().clone();
    let _host = native::hooks::install(store, Some(("/usr/bin/false".into(), vec![])));
    let conversation = selected_conversation(&s).unwrap().1.conversation_id.clone();
    s.demo = false;
    s.engine = Some(Kind::Native);
    s.draft.replace_text("keep these words");
    let mut rt = window(s);
    let button = element(&rt, "compact-now");
    assert_eq!(button.label.as_deref(), Some("Compact session"));
    assert!(crate::can_send(&rt.state), "the fixture can send");
    let (x, y) = rt.find("compact-now").unwrap();
    let hit = rt.element_at(x, y);
    assert!(hit.as_ref().is_some_and(|target| target.path().contains("compact-now")),
        "the visible Compact session button can be pressed, hit {:?}", hit.as_ref().map(|target| target.path()));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let flight = rt.state.flight.as_ref().expect("the compact request started");
    assert_eq!(flight.conversation_id, conversation);
    assert_eq!(flight.message.as_deref(), Some("/compact"));
    assert_eq!(rt.state.draft.text, "keep these words");
    assert!(!rt.state.runtime_commands.ring_open);
}

// case: Claude Code rail: Compact session is available even when the Auto threshold is unknown
#[test]
fn compact_session_is_available_even_when_the_auto_threshold_is_unknown() {
    let mut s = State::default();
    crate::scenes::context_menu_auto_scene(&mut s);
    s.runtime_commands.compact_choice.as_mut().unwrap().reported_auto = None;
    let rt = window(s);
    assert!(rt.find("auto-compact-until").is_none());
    assert_eq!(element(&rt, "compact-now").label.as_deref(), Some("Compact session"));
}

// case: Claude Code rail: a recorded compaction is drawn as one quiet line in the thread
#[test]
fn a_recorded_compaction_is_drawn_as_one_quiet_line_in_the_thread() {
    use locust_core::ledger_write::LedgerWriter;
    use serde_json::json;

    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let temp = Temp(std::env::temp_dir().join(format!("locust-compaction-line-{}",
        locust_core::invariants::unique_nanos())));
    let store = store::Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    let id = "synthetic-ledger";
    let mut writer = LedgerWriter::create_runtime(&store, id, "Summarize the fixture.",
        "sonnet", "claude", "claude", &[], None).unwrap();
    let mut claude = locust_core::runtime::claude_events::ClaudeNormalizer::default();
    writer.append_all(&claude.accept(&json!({
        "type":"system", "subtype":"compact_boundary", "session_id":"fixture_session",
        "compact_metadata":{"trigger":"auto","pre_tokens":300000}
    }))).unwrap();
    writer.append("run.completed", json!({}), Some("fixture_session")).unwrap();
    drop(writer);

    let record = ledger::read_ledger(&store.write_path(id).unwrap()).unwrap();
    assert_eq!(record.records.iter().filter(|row|
        row["event"]["payload"]["code"] == "claude.context_compacted").count(), 1);
    let mut conversation = ledger::Session::new(store.ledger_dir().unwrap(), id.into());
    let snapshot = conversation.poll().unwrap();

    let mut s = State::default();
    crate::scenes::context_menu_scene(&mut s);
    s.runtime_commands.ring_open = false;
    let pane = s.ledger.as_mut().unwrap();
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    let rt = window(s);
    let said = "The conversation outgrew the model's context, so Claude Code summarized it and carried on from the summary.";
    let lines: Vec<_> = rt.elements().into_iter().filter(|el| !el.exiting && el.text.as_deref() == Some(said)).collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text_color, Some(Palette::new(true).muted));
}

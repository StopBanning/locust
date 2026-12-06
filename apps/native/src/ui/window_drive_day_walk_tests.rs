//! COLIN'S DAY, WALKED IN ONE WINDOW. Every step a person takes in a working day, in order, in the SAME window, so
//! what one step leaves behind is what the next step starts from. The other window tests each open a fresh window for
//! one check; the three faults Colin found by use on 4 to 6 Dec (a send from Home that never showed, a forked
//! conversation, a hitch on switching) were all in the joins between steps, which a fresh window never crosses.
//!
//! The scenes cannot do this: a scene sets `s.demo`, and demo turns sending off. This drives the real view with the
//! fake Codex of `scripts/fixtures`, as `window_drive_tests` does, and reads what is DRAWN after each step, not only
//! what the state holds.
//!
//! Not walked yet (each needs its own fake scenario or a second teammate): an approval answered in the conversation, a
//! reply while it streams, a second teammate's conversation, a model changed and the next turn run on it.
use super::*;

/// Every text on screen now, as a person reads it (nothing that is on its way out).
fn drawn(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// The walk's own failure line: the step, what was expected, and what the window drew instead.
#[track_caller]
fn sees(rt: &Runtime<State>, step: &str, words: &str) {
    let texts = drawn(rt);
    assert!(texts.iter().any(|t| t.contains(words)), "day walk, {step}: \"{words}\" is not drawn. On screen: {texts:?}");
}

/// The open conversation has `turns` turns, none running, nothing in flight.
fn rests_at(s: &State, turns: usize) -> bool {
    s.flight.is_none() && s.ledger.as_ref().is_some_and(|p| !p.loading && !p.snapshot.running && p.snapshot.turn_metas.len() == turns)
}

fn turns_open(s: &State) -> usize {
    s.ledger.as_ref().map_or(0, |p| p.snapshot.turn_metas.len())
}

#[test]
fn colins_day_is_walked_in_one_window() {
    let (dirs, store, mut rt) = window();
    let guard = native::hooks::install(store.clone(), fake("m1-app-server.py", "success"));

    // 1. Home: the teammate's page with the message box. A first message goes out and its answer is drawn (4 Dec: the
    //    send left and the window stayed on Home).
    assert!(rt.find("composer").is_some(), "day walk, step 1: the message box is on screen at start");
    type_and_send(&mut rt, "Synthetic prompt");
    assert!(rt.state.draft.text.is_empty(), "day walk, step 1: Return sent what was typed");
    pump(&mut rt, "day walk, step 1: the first answer", answered);
    settle(&mut rt);
    sees(&rt, "step 1 (first send)", "Synthetic prompt");
    sees(&rt, "step 1 (first send)", "Hello world");
    pump(&mut rt, "day walk, step 1: the conversation listed", |s| s.recent.iter().any(|r| r.teammate == "Codec"));
    let first = rt.state.recent.iter().find(|r| r.teammate == "Codec").unwrap().id.clone();
    assert_eq!(turns_open(&rt.state), 1, "day walk, step 1: one turn in the open conversation");

    // 2. Settings and back. The conversation is still listed while Settings is open, and coming back through the
    //    teammate's card draws the same conversation, not a blank one. The conversation stays open under Settings, so
    //    the row press here reopens the one already there (a break that makes the row do nothing is not seen by this
    //    step); a row that switches to another conversation is step 4. "Still listed" reads state: until step 4 sets the wide
    //    layout, this window's width draws the rail, not the sidebar.
    rt.update(|s, tx| crate::command_palette::run_palette_action(s, "settings", tx));
    settle(&mut rt);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings), "day walk, step 2: Settings opened");
    assert!(rt.state.recent.iter().any(|r| r.id == first), "day walk, step 2: the conversation is still listed under Settings");
    click(&mut rt, "rail-tm_codec");
    click(&mut rt, &format!("rail-row-{first}"));
    pump(&mut rt, "day walk, step 2: the conversation open again", |s| rests_at(s, 1));
    settle(&mut rt);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Settings), "day walk, step 2: Settings closed");
    sees(&rt, "step 2 (back from Settings)", "Hello world");

    // 3. A follow-up in the same conversation: it resumes the conversation (the fake refuses a new thread on a resume),
    //    and both turns are drawn.
    let guard = scenario(&store, guard, "resume");
    type_and_send(&mut rt, "Synthetic follow-up");
    pump(&mut rt, "day walk, step 3: the follow-up answered", |s| rests_at(s, 2));
    settle(&mut rt);
    sees(&rt, "step 3 (follow-up)", "Synthetic follow-up");

    // 4. Another conversation and back (6 Dec: "switching conversations, there's like a hitching"). The other one draws
    //    its own words; back in the first, both of its turns are there and none of the other's.
    open_unowned_conversation_recorded_in(&store, &mut rt, "m_day_other", "ask");
    sees(&rt, "step 4 (the other conversation)", "First reply from disk.");
    assert!(!drawn(&rt).iter().any(|t| t.contains("Synthetic follow-up")), "day walk, step 4: the first conversation's words are gone from the other one");
    // The row is found as the list names it now: a conversation's row may carry its newest turn's id, not its first.
    let row = rt.state.recent.iter().find(|r| r.teammate == "Codec").expect("day walk, step 4: Codec's conversation is listed").id.clone();
    click(&mut rt, &format!("recent-{row}"));
    pump(&mut rt, "day walk, step 4: the first conversation open again", |s| rests_at(s, 2));
    settle(&mut rt);
    sees(&rt, "step 4 (switched back)", "Synthetic follow-up");
    assert!(!drawn(&rt).iter().any(|t| t.contains("First reply from disk.")), "day walk, step 4: the other conversation's words are gone after switching back");

    // 4b. The same switch through the rail: the other conversation again, then back by the row on the teammate's card.
    //     (No other test presses a rail row; step 2's press only reopens the conversation already open under Settings.)
    //     `open_unowned_conversation_recorded_in` sets the wide layout (the sidebar), so the rail is asked for here and
    //     the wide layout put back after.
    open_unowned_conversation_recorded_in(&store, &mut rt, "m_day_other", "ask");
    sees(&rt, "step 4b (the other conversation again)", "First reply from disk.");
    let row = rt.state.recent.iter().find(|r| r.teammate == "Codec").expect("day walk, step 4b: Codec's conversation is listed").id.clone();
    // The card as hover opens it (rail.rs: the face's hover sets `rail_open`): pressing the face would select the
    // teammate, which opens its conversation by itself, and the row press would prove nothing.
    rt.update(|s, _| {
        s.layout_pref = "compact".into();
        s.rail_open = Some("tm_codec".into());
    });
    settle(&mut rt);
    click(&mut rt, &format!("rail-row-{row}"));
    pump(&mut rt, "day walk, step 4b: the first conversation open again by its rail row", |s| rests_at(s, 2));
    settle(&mut rt);
    sees(&rt, "step 4b (back by the rail row)", "Synthetic follow-up");
    assert!(!drawn(&rt).iter().any(|t| t.contains("First reply from disk.")), "day walk, step 4b: the other conversation's words are gone after the rail row");
    rt.update(|s, _| s.layout_pref = "wide".into());
    settle(&mut rt);

    // 5. A turn stopped part-way, in the conversation switched back to: it ends "Stopped", with no error line, and it
    //    is this conversation that grew (the send went to the conversation on screen).
    let guard = scenario(&store, guard, "resume-interrupt");
    type_and_send(&mut rt, "Synthetic follow-up");
    pump(&mut rt, "day walk, step 5: the turn running", |s| can_stop(s));
    click(&mut rt, "send");
    pump(&mut rt, "day walk, step 5: the stopped turn", |s| rests_at(s, 3));
    {
        let items = &rt.state.ledger.as_ref().unwrap().items;
        assert!(items.iter().any(|i| matches!(i, ledger::Item::Note { text, .. } if text == "Stopped")), "day walk, step 5: {items:?}");
        assert!(!items.iter().any(|i| matches!(i, ledger::Item::Note { level, .. } if level == "error")), "day walk, step 5: {items:?}");
    }
    settle(&mut rt);
    sees(&rt, "step 5 (stopped turn)", "Stopped");

    // 6. A message after the stop: the conversation carries on, it does not fork or start again.
    let _guard = scenario(&store, guard, "resume");
    type_and_send(&mut rt, "Synthetic follow-up");
    pump(&mut rt, "day walk, step 6: the turn after the stop", |s| rests_at(s, 4));
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.turn_metas[0].mission_id, first, "day walk, step 6: still the first conversation, from its first turn");

    // 7. The message box's own controls, after all of the above: the mode menu picks a mode, the model picker opens
    //    and Escape puts it away, and the + attaches a file.
    click(&mut rt, "mode-chip");
    assert!(rt.find("mode-menu").is_some(), "day walk, step 7: the mode chip opens its menu");
    click(&mut rt, "mode-plan");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"), "day walk, step 7: Plan is picked");
    assert!(rt.find("mode-menu").is_none(), "day walk, step 7: picking closes the menu");

    click(&mut rt, "model-chip");
    assert!(rt.find("model-menu").is_some(), "day walk, step 7: the model chip opens the picker");
    // As the model job lands (the real one reads this computer's agents, which a test cannot rely on): until then the
    // picker says "Reading the models…" and has no search, as `window_drive_tests` lands it too.
    rt.update(|s, _| {
        let model = engine::Model { id: "synthetic-model".into(), name: "Synthetic".into(), efforts: vec![] };
        s.models.insert("tm_codec".into(), vec![engine::Models { teammate: Some("tm_codec".into()), runtime: "codex".into(), model: Some("synthetic-model".into()), effort: None, models: vec![model] }]);
    });
    rt.frame(0.016);
    assert!(rt.find("model-search").is_some(), "day walk, step 7: the picker's search once its models are read");
    // The window's own keys, as the app sends them: this test window (`Runtime::new`) has no app `on_key`, so
    // `rt.key` would reach only a focused field (as `window_drive_tests`' Escape-closes-the-picker test does too).
    // So this shows the app's Escape branch puts the picker away, not that a key press reaches the app.
    rt.update(|s, tx| {
        assert!(on_key(s, &KeyEvent::from(Key::Escape), tx), "day walk, step 7: Escape is taken");
    });
    settle(&mut rt);
    assert!(rt.find("model-search").is_none(), "day walk, step 7: Escape puts the picker away");

    let file = dirs.0.join("work").join("day-notes.md");
    std::fs::write(&file, "notes").unwrap();
    click(&mut rt, "plus");
    assert!(rt.find("plus-menu").is_some(), "day walk, step 7: the + opens its menu");
    click(&mut rt, "plus-attach");
    assert_eq!(rt.file_dialog().expect("day walk, step 7: the file picker is asked for").0, rune::FileDialogKind::Open);
    rt.resolve_file_dialog(Some(file)).unwrap();
    settle(&mut rt);
    assert!(rt.state.attached.iter().any(|p| p.ends_with("day-notes.md")), "day walk, step 7: {:?}", rt.state.attached);

    // The window is still the first conversation, with all four turns, after everything.
    assert!(rests_at(&rt.state, 4), "day walk, end: the conversation is whole and at rest");
    assert!(rt.find("composer").is_some(), "day walk, end: the message box is on screen");
}

/// Big Brother's sighting (6 Dec, 1215 wide, the sidebar drawn): with a first send still pending, Settings showed "No
/// recent conversations." and the title bar lost "1 running". The day walk cannot see it (its sends land at once, and
/// "still listed" in step 2 reads state), so here the send is held pending as `sidebar_first_send_refresh_tests` holds
/// it, Settings opens, and what is DRAWN is read: the starting row in the sidebar and the title bar's running count.
#[test]
fn a_send_still_pending_keeps_its_sidebar_row_and_running_count_under_settings() {
    // The window poll reads the engine and jobs shared by the rest of the test process: its own process, as there.
    const CHILD: &str = "LOCUST_TEST_PENDING_UNDER_SETTINGS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::a_send_still_pending_keeps_its_sidebar_row_and_running_count_under_settings");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let _engine = native::hooks::no_saved_rules();
    let mut s = State::default();
    crate::empty_scene(&mut s);
    // A first send: nothing listed yet (the empty scene brings sample rows, and with any row listed the sidebar could
    // never say "No recent conversations.").
    s.recent.clear();
    s.ledger_summaries.clear();
    s.demo = false;
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Home);
    // The press starts the flight; its answer is held so the send stays pending (no provider is started).
    s.sending = rune::Latest::default().debounce(std::time::Duration::from_secs(60));
    s.engine = Some(Kind::Native);
    s.selected_ready = true;
    s.route_can_run = true;
    s.nothing_installed = false;
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("composer").expect("Home composer");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("Synthetic prompt held pending");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.032);
    rt.frame(0.048);
    assert!(rt.state.sending.is_pending(), "the send's answer is held");
    assert!(rt.find("conversation-open-pending:codec").is_some(), "before Settings: the starting row is drawn in the sidebar");
    assert!(rt.find("titlebar-running").is_some(), "before Settings: the title bar says it is running. On screen: {:?}", drawn(&rt));
    // Big Brother's recipe (~/work/scratch/evidence/day-walk-1206/w1.json, release 5ed759d2a, `--script` on the virtual
    // clock): the model chip is opened ("Reading the models…") and put away with Escape, then Settings opens from the
    // sidebar's footer. Its queued follow-up ("Sends when Codec finishes") is not reachable here: `can_queue` needs a
    // running turn with a conversation, which a send held before the engine answers never has. Not reproduced with
    // the rest of the recipe; Big Brother's read is that the sighting came from the script's clock racing a real child.
    click(&mut rt, "model-chip");
    assert!(rt.find("model-menu").is_some(), "the model chip opens the picker");
    rt.update(|s, tx| {
        assert!(on_key(s, &KeyEvent::from(Key::Escape), tx), "Escape is taken");
    });
    for _ in 0..4 {
        rt.frame(0.05);
    }
    click(&mut rt, "sidebar-footer-settings");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings), "Settings opened");
    // A list refresh lands while the send is pending and before the engine has written anything: it lists nothing.
    let (done, received) = std::sync::mpsc::sync_channel(1);
    rt.state.recents.set_waker(std::sync::Arc::new(move || { let _ = done.try_send(()); }));
    rt.state.recents.request(Vec::<ConversationRow>::new(), move |rows| Ok(RecentBatch {
        rows,
        summaries: HashMap::new(),
        workroom_messages: HashMap::new(),
        mission_owners: HashMap::new(),
        relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
        local: true,
        total: None,
        damage: native::ListDamage::default(),
    }));
    received.recv_timeout(std::time::Duration::from_secs(5)).expect("the empty list job finished");
    rt.update_if(|s, tx| crate::poll(s, 0.064, tx));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(rt.state.sending.is_pending(), "the send is still pending under Settings");
    let texts = drawn(&rt);
    assert!(!texts.iter().any(|t| t == "No recent conversations."), "under Settings: the sidebar says nothing is listed. On screen: {texts:?}");
    assert!(rt.find("conversation-open-pending:codec").is_some(), "under Settings: the starting row is still drawn. On screen: {texts:?}");
    assert!(rt.find("titlebar-running").is_some(), "under Settings: the title bar still says it is running. On screen: {texts:?}");
    rt.state.sending.cancel();
}

//! Electron App.tsx:5827–5843, 6069–6111, 8275–8283 and 8360–8364 at 3f8b2e0b2:
//! show a starting row right away, then use the mission's identity to keep only one row.
use super::*;
use rune::{Env, Key, Runtime};

const PROMPT: &str = "Check this folder after the first Home send";
const NEW: &str = "mission_home_first_send";
const SEND_ID: &str = "window_42_19";

fn summary(id: &str, send_id: &str) -> ledger::Summary {
    ledger::Summary {
        mission_id: id.into(),
        window_send_id: Some(send_id.into()),
        ..Default::default()
    }
}

fn drawn_rows(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|el| !el.exiting && el.label.as_deref() == Some(PROMPT))
        .filter_map(|el| el.key)
        .filter(|key| key.starts_with("conversation-open-"))
        .collect()
}

fn listed(id: &str) -> ConversationRow {
    ConversationRow {
        id: id.into(),
        title: PROMPT.into(),
        teammate: "Codec".into(),
        state: "running".into(),
        started_by: "native".into(),
        updated: "2026-11-08T21:25:00.000Z".into(),
    }
}

#[test]
fn the_first_list_refresh_does_not_draw_a_second_copy_of_a_home_send() {
    // The window poll reads the engine and jobs shared by the rest of the test process.
    // Give this deliberate first-refresh ordering its own window process.
    const CHILD: &str = "LOCUST_TEST_HOME_FIRST_REFRESH_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::the_first_list_refresh_does_not_draw_a_second_copy_of_a_home_send");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let _engine = native::hooks::no_saved_rules();
    let mut s = State::default();
    empty_scene(&mut s);
    s.demo = false;
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Home);
    // The real press starts the flight; keep its normal result from landing so the independent
    // history read can win the race. No provider is started by this fixture.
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
    rt.paste(PROMPT);
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.032);
    rt.frame(0.048);

    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Home), "the press leaves Home");
    assert!(rt.state.flight.as_ref().is_some_and(|f| f.conversation_id.is_none()));
    assert_eq!(drawn_rows(&rt), ["conversation-open-pending:@ledger"], "one starting row, immediately");
    // main.rs `send` gave the Home press its own marker (main.rs:1219) and passes it to the send worker;
    // the fake history below is the engine's, carrying that same marker.
    let marker = rt.state.window_send_id.clone().expect("the Home press marks itself");
    assert!(marker.starts_with("window_"), "{marker}");
    // The first refresh can already read the new ledger while the send's answer is still pending.
    let (done, received) = std::sync::mpsc::sync_channel(1);
    rt.state.recents.set_waker(std::sync::Arc::new(move || { let _ = done.try_send(()); }));
    let mut rows = rt.state.recent.clone();
    rows.push(listed(NEW));
    let job_marker = marker.clone();
    rt.state.recents.request(rows, move |rows| Ok(RecentBatch {
        rows,
        summaries: HashMap::from([(NEW.into(), summary(NEW, &job_marker))]),
        workroom_messages: HashMap::new(),
        mission_owners: HashMap::new(),
        relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
        local: true,
        total: None,
        damage: native::ListDamage::default(),
    }));
    received.recv_timeout(std::time::Duration::from_secs(5)).expect("the first list job finished");
    assert!(rt.update_if(|s, tx| crate::poll(s, 0.064, tx)));
    assert!(rt.state.recent.iter().any(|row| row.id == NEW), "the actual refresh landed");
    assert!(rt.state.sending.is_pending(), "the send answer has not landed");
    rt.frame(0.064);
    rt.frame(0.080);
    rt.state.sending.cancel();

    let drawn = drawn_rows(&rt);
    assert_eq!(drawn.len(), 1, "the first refresh still draws one row, got {drawn:?}");
    assert_eq!(drawn, ["conversation-open-pending:@ledger"], "the live row still stands for this send");

    // Two separate sends, by the same teammate, may happen to have exactly the same title.
    const OTHER: &str = "mission_another_window";
    rt.update(|s, _| {
        s.recent.push(listed(OTHER));
        s.ledger_summaries.insert(OTHER.into(), summary(OTHER, "window_43_8"));
    });
    rt.frame(0.016);
    let mut drawn = drawn_rows(&rt);
    drawn.sort();
    assert_eq!(drawn, [format!("conversation-open-{OTHER}"), "conversation-open-pending:@ledger".into()]);
}

#[test]
fn only_an_active_start_can_stand_in_for_the_same_rows_history() {
    let mut s = State::default();
    empty_scene(&mut s);
    s.window_send_id = Some(SEND_ID.into());
    s.recent.push(listed(NEW));
    s.ledger_summaries.insert(NEW.into(), summary(NEW, SEND_ID));
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: None,
        header: None,
        after_tip: None,
        message: None,
    });
    let rows = recent_as_missions(&s);
    assert!(rows.iter().any(|row| row.mission_id == NEW), "an inactive flight cannot hide the recorded row");
}

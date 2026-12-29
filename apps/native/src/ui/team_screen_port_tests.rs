use super::*;
use locust_core::store::Store;
use rune::{Env, FontSmoothing, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn fixture() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.roster_now = Some("2026-11-25T12:00:00Z".parse().unwrap());
    s.browser.initialized = true;
    let members = [("tm_wren", "Wren"), ("tm_codec", "Codec"), ("tm_newt", "Newt")];
    s.people_panel.team = json!({"schemaVersion": 1, "teammates": members.map(|(id, name)| json!({
        "teammateId": id, "name": name, "role": "Custom",
        "route": {"runtime": "codex", "model": "gpt-5", "mode": "ask"},
    })), "missionOwners": {}});
    s.teammates = members.into_iter().enumerate().map(|(i, (id, name))| crate::Teammate {
        id: id.into(), name: name.into(), role: "Custom".into(), runtime: Some("codex".into()),
        model: Some("gpt-5".into()), account: None, busy: i == 0, runs_in: String::new(), folder: None,
    }).collect();
    s
}

fn flip(rt: &mut Runtime<State>) {
    for _ in 0..4 { rt.frame(0.0); }
}

fn mount(s: State, smoothing: FontSmoothing) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (947.0, 740.0), Env::new(true, 1.0));
    rt.set_font_smoothing(smoothing);
    flip(&mut rt);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} absent")).0
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} absent"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    flip(rt);
}

#[test]
fn team_is_a_page_with_ghost_actions_and_the_working_card_is_not_full_width() {
    // CSS, not a renderer-test snapshot: .lc-boardsection and .lc-boardsection--ready .lc-rostergrid.
    assert!(CSS.contains("flex: 0 1 256px;") && CSS.contains("repeat(auto-fill, minmax(240px, 1fr))"));
    for mode in [FontSmoothing::Off, FontSmoothing::On] {
        let rt = mount(fixture(), mode);
        let said = words(&rt);
        for word in ["Team", "3 teammates", "Add team from image", "Share team", "Working", "Ready"] {
            assert!(said.iter().any(|v| v == word), "{word}: {said:?}");
        }
        for absent in ["Teammates & Memory", "Share your team", "Setup", "Close", "working"] {
            assert!(!said.iter().any(|v| v == absent), "native redraw word {absent}");
        }
        let [x, y, w, _] = rect(&rt, "team-card-tm_wren");
        let [x2, y2, w2, _] = rect(&rt, "team-card-tm_codec");
        let [x3, y3, w3, _] = rect(&rt, "team-card-tm_newt");
        assert!((w - 256.0).abs() < 1.0 && (w2 - 307.5).abs() < 1.0 && (w3 - w2).abs() < 1.0,
            "expected 256 / 307.5 / 307.5, got {w} / {w2} / {w3}");
        assert!((x2 - x - w - 16.0).abs() < 1.0 && (x3 - x2 - w2 - 12.0).abs() < 1.0, "card gaps");
        assert!((y - y2).abs() < 1.0 && (y - y3).abs() < 1.0, "Working and Ready share a row");
        assert!(rect(&rt, "team-new")[1] > y, "New teammate begins on the next Ready row");
        let [_, plus_y, _, plus_h] = rect(&rt, "team-new-plus");
        let text_y = rect(&rt, "team-new-name")[1];
        assert!((text_y - plus_y - plus_h - 14.0).abs() < 0.5, "the last .lc-rostercard gap rule applies to New too");
    }
}

#[test]
fn the_rail_reopens_team_without_inheriting_the_memory_page() {
    let mut s = fixture();
    if crate::pages::is(&s, crate::pages::Page::Team) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.people_panel.memory_tab = true;
    let mut rt = Runtime::new(s, |s, _| crate::rail::rail(s, &Palette::new(true)), (150.0, 740.0), Env::new(true, 1.0));
    flip(&mut rt);
    press(&mut rt, "rail-place-teammates-memory");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && !rt.state.people_panel.memory_tab);
}

// case: counts only the missions the host recorded as theirs
#[test]
fn another_profile_run_is_counted_and_can_be_opened_from_recent() {
    let dir = std::env::temp_dir().join(format!("locust-team-port-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let mut s = fixture();
    store.save_json("teammates.json", &s.people_panel.team).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut electron = s.people_panel.team.clone();
    electron["missionOwners"] = json!({"m_team_imported": "tm_codec"});
    std::fs::write(store.electron().join("teammates.json"), electron.to_string()).unwrap();
    s.ledger_summaries.insert("m_team_imported".into(), ledger::Summary {
        mission_id: "m_team_imported".into(), title: "Investigate cache".into(),
        updated: "2026-11-03T12:00:00Z".into(), ..Default::default()
    });
    s.demo = true;
    s.data = Some(store);
    open(&mut s);
    // The imported profile is read on the same worker as the roster.
    // Do not assert its counts before that known answer has landed.
    wait_for_profile_test(&mut s);
    let mut rt = mount(s, FontSmoothing::Off);
    let said = words(&rt);
    for word in ["1", "3 weeks ago", "Recent", "Investigate cache"] {
        assert!(said.iter().any(|v| v == word), "{word}: {said:?}");
    }
    press(&mut rt, "team-recent-open-m_team_imported");
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team), "Recent leaves Team for the named conversation");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn team_actions_recheck_the_page_and_the_teammate_before_dispatch() {
    let mut rt = mount(fixture(), FontSmoothing::Off);
    press(&mut rt, "team-share");
    assert!(rt.state.people_panel.share_card_open);
    rt.state.people_panel.share_card_open = false;
    // Without another frame, Share is still the old, clickable button.
    let (x, y) = rt.find("team-share").unwrap();
    rt.pointer_down(x, y);
    rt.state.people_panel.team["teammates"] = json!([]);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(!rt.state.people_panel.share_card_open);

    let mut rt = mount(fixture(), FontSmoothing::Off);
    let (x, y) = rt.find("team-edit-tm_wren").unwrap();
    rt.pointer_down(x, y);
    rt.state.people_panel.team["teammates"] = json!([]);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(!rt.state.people_panel.form_open, "an Edit press for a removed teammate does nothing");
}

#[test]
fn team_can_open_the_new_teammate_form_and_removal_only_arms_first() {
    let (_dir, store) = crate::org::tests::temp_store();
    let mut s = fixture();
    store.save_json("teammates.json", &s.people_panel.team).unwrap();
    s.data = Some(store);
    let mut rt = mount(s, FontSmoothing::Off);
    press(&mut rt, "team-new");
    rt.update(|s,_| wait_for_form_test(s));
    flip(&mut rt);
    assert!(rt.state.people_panel.form_open);
    let mut rt = mount(fixture(), FontSmoothing::Off);
    press(&mut rt, "team-remove-tm_wren");
    assert_eq!(rt.state.people_panel.removing.as_deref(), Some("tm_wren"));
    assert!(rt.find("team-remove-yes-tm_wren").is_some(), "first press only asks");
    assert_eq!(rt.state.people_panel.team["teammates"].as_array().unwrap().len(), 3);
}

// ArmedButton.tsx runs a second action only after the settle interval; no Team renderer case pins it.
#[test]
fn removal_is_a_distinct_decision_and_an_old_card_cannot_confirm() {
    let mut rt = mount(fixture(), FontSmoothing::Off);
    press(&mut rt, "team-remove-tm_wren");
    rt.state.people_panel.roster_press_ms = 399;
    press(&mut rt, "team-remove-tm_wren");
    assert_eq!(rt.state.people_panel.removing.as_deref(), Some("tm_wren"), "a double-click is not confirmation");
    rt.state.people_panel.roster_press_ms = 400;
    press(&mut rt, "team-remove-tm_wren");
    assert!(rt.state.people_panel.removing.is_none(), "a distinct second press confirms");

    let mut rt = mount(fixture(), FontSmoothing::Off);
    press(&mut rt, "team-remove-tm_wren");
    rt.state.people_panel.roster_press_ms = 400;
    let (x, y) = rt.find("team-remove-tm_wren").unwrap();
    rt.pointer_down(x, y);
    rt.state.people_panel.team["teammates"] = json!([]);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.removing.as_deref(), Some("tm_wren"), "the old action was not dispatched");
    assert!(rt.state.people_panel.error.is_empty());
}

#[test]
fn the_card_shows_the_organizations_lower_monthly_limit_not_the_team_files() {
    // people_panel.rs's month line reads the managed limit (people.rs managed_teammate), the call site of
    // a-person-cannot-lift-the-organizations-spend-limit: a policy cap of $10 lowers Newt's own $50.
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) { locust_core::org_policy::use_policy_on_this_thread(None); }
    }
    let _clear = Clear;
    let with_limit = || {
        let mut s = fixture();
        s.people_panel.team["teammates"][2]["monthlyLimitUsd"] = json!(50);
        s
    };
    locust_core::org_policy::use_policy_on_this_thread(None);
    let said = words(&mount(with_limit(), FontSmoothing::Off));
    assert!(said.iter().any(|v| v == "$0.00 of $50.00"), "no policy: Newt's own limit: {said:?}");
    let mut policy = serde_json::Map::new();
    policy.insert("monthlyLimitUsd".into(), json!(10));
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/admin/Locust/policy.json".into(), present: true, policy, error: None,
    }));
    let said = words(&mount(with_limit(), FontSmoothing::Off));
    assert!(said.iter().any(|v| v == "$0.00 of $10.00"), "the cap lowers it: {said:?}");
    assert!(!said.iter().any(|v| v == "$0.00 of $50.00"), "a person's limit lifted the cap: {said:?}");
}

#[test]
fn the_cards_ages_read_the_scenes_clock_not_the_wall_clock() {
    let mut s = fixture();
    s.people_panel.roster_now = None;
    s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-11-04T12:00:00Z").unwrap().timestamp_millis());
    s.people_panel.team["missionOwners"] = json!({"m_dated": "tm_codec"});
    s.ledger_summaries.insert("m_dated".into(), ledger::Summary {
        mission_id: "m_dated".into(), title: "Investigate cache".into(),
        updated: "2026-11-03T12:00:00Z".into(), ..Default::default()
    });
    let said = words(&mount(s, FontSmoothing::Off));
    // Last run and the Recent row both: a day before the scene's clock, whatever today is.
    assert_eq!(said.iter().filter(|v| *v == "1 day ago").count(), 2, "{said:?}");
}

#[test]
fn roster_actions_fade_in_when_the_pointer_reaches_the_card() {
    let mut rt = mount(fixture(), FontSmoothing::Off);
    let actions = |rt: &Runtime<State>| rt.presented("team-actions-tm_wren").unwrap().1;
    let [x, y, _, _] = rect(&rt, "team-card-tm_wren");
    assert!((actions(&rt) - 0.45).abs() < 0.01);
    rt.pointer_move(x + 8.0, y + 8.0);
    rt.frame(0.0);
    rt.frame(0.04);
    assert!(actions(&rt) > 0.45 && actions(&rt) < 1.0);
    for _ in 0..4 { rt.frame(0.04); }
    assert!((actions(&rt) - 1.0).abs() < 0.01);
}

// App.tsx:7157–7172: removal is an accepted host operation, not a
// window-thread profile transaction. The old roster remains until its
// one accepted worker returns.
#[test]
fn job217_team_remove_keeps_the_roster_and_typing_while_the_one_worker_is_held() {
    use std::sync::{mpsc,Arc};
    use std::time::{Duration,Instant};
    let (_dir,store)=crate::org::tests::temp_store();
    let mut s=fixture();
    s.data=Some(store.clone());
    s.demo=true;
    store.save_json("teammates.json",&s.people_panel.team).unwrap();
    let (wake,woke)=mpsc::channel();
    s.waiting.set_waker(Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=mpsc::channel();
    let (release,held)=mpsc::channel();
    let main=std::thread::current().id();
    s.people_panel.remove_hold=Some(Box::new(move||{
        let worker=std::thread::current().id();entered.send(worker).unwrap();
        if worker!=main {held.recv_timeout(Duration::from_secs(30)).unwrap();}
    }));
    let mut rt=Box::new(Runtime::new(s,|s,_|row()
        .child(col().w(850.).child(view(s,&Palette::new(true))))
        .child(rune::text_input(&s.draft,type_::BODY).w(200.).key("remove-typing").on_edit(|s:&mut State|&mut s.draft)),
        (1100.,900.),Env::new(true,1.)));
    flip(&mut rt);
    press(&mut rt,"team-remove-tm_wren");
    rt.state.people_panel.roster_press_ms=400;
    press(&mut rt,"team-remove-tm_wren");
    assert_ne!(began.recv_timeout(Duration::from_secs(30)).unwrap(),main);
    assert!(rt.find("team-card-tm_wren").is_some());
    assert!(people::team(&store).unwrap()["teammates"].as_array().unwrap().iter().any(|row|row["teammateId"]=="tm_wren"));
    rt.update(|s,_|s.people_panel.remove_hold=Some(Box::new(||panic!("a second removal"))));
    // The other Remove is also held, and even a handler captured before
    // the first receipt cannot start a second mutation.
    press(&mut rt,"team-remove-tm_codec");
    rt.update(|s,_|request_remove(s,"tm_wren"));
    assert!(rt.state.people_panel.error.is_empty(),"the same Remove again is not a refusal");
    rt.update(|s,_|request_remove(s,"tm_codec"));
    assert!(rt.state.people_panel.error.starts_with("Another teammate is still being removed."),"a second one says why nothing happened");
    assert!(rt.state.people_panel.remove_hold.is_some());
    rt.update(|s,_|s.people_panel.remove_hold=None);
    press(&mut rt,"remove-typing");
    rt.key(rune::Key::Text("Still typing while Team waits".into()).into());rt.frame(0.016);
    assert_eq!(rt.state.draft.text,"Still typing while Team waits");
    while woke.try_recv().is_ok(){}
    release.send(()).unwrap();
    let until=Instant::now()+Duration::from_secs(30);
    loop {
        rt.update_if(|s,_|poll_remove(s));rt.frame(0.016);
        if rt.state.people_panel.remove_action.is_none(){break;}
        woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the remove receipt wakes Team");
    }
    flip(&mut rt);
    assert!(rt.find("team-card-tm_wren").is_none());
    assert!(rt.find("team-card-tm_codec").is_some());
    assert!(!rt.state.teammates.iter().any(|mate|mate.id=="tm_wren"),"the sidebar roster also takes the accepted removal");
    assert_eq!(people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),2);
    assert_eq!(rt.state.draft.text,"Still typing while Team waits");
}


// Screens.tsx:952 counts members, not the New teammate card, even when Ready
// must wrap into its own section.
#[test]
fn job231_narrow_ready_count_excludes_the_new_teammate_seat() {
    let mut rt=Box::new(Runtime::new(fixture(),|s,_|view(s,&Palette::new(true)),(480.0,740.0),Env::new(true,1.0)));
    flip(&mut rt);
    let els=rt.elements();
    let ready=els.iter().find(|e|e.key.as_deref()==Some("team-section-Ready")).unwrap();
    let count=els.iter().find(|e|e.key.as_deref()==Some("team-section-count-Ready")).unwrap();
    assert_eq!(count.text.as_deref(),Some("2"));
    assert!(count.rect[0]>=ready.rect[0] && count.rect[0]+count.rect[2]<=ready.rect[0]+ready.rect[2]);
    assert!(rt.find("team-new").is_some());
}

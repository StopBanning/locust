//! Drive the sidebar's real open, keeping the target, header and teammate selection together.
use super::*;

struct Profile(std::path::PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn teammate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(), name: name.into(), role: "Code & Migrations".into(),
        runtime: Some("codex".into()), model: Some("account-default".into()), account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    }
}

fn window(owners: serde_json::Value) -> (Profile, native::hooks::Guard, State) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("locust-shown-owner-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let electron = dir.join("electron");
    std::fs::create_dir_all(electron.join("mission-ledger")).unwrap();
    std::fs::write(electron.join("teammates.json"), serde_json::to_vec(&serde_json::json!({
        "missionOwners": owners
    })).unwrap()).unwrap();
    let store = store::Store::new(dir.join("native"), electron).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.teammates = vec![teammate("tm_wren", "Wren"), teammate("tm_booty", "Booty")];
    s.data = Some(store);
    s.route_can_run = true;
    s.selected = 0;
    (Profile(dir), hook, s)
}

fn open(s: &mut State, mission: &str) {
    let date = "2026-12-10T01:00:00Z";
    s.ledger_summaries.insert(mission.into(), ledger::Summary {
        mission_id: mission.into(), title: "Prove the target".into(), runtime: "codex".into(),
        model: "account-default".into(), created_at: date.into(), updated: date.into(),
        ..Default::default()
    });
    s.recent.push(ConversationRow {
        id: mission.into(), teammate: "Codex".into(), title: "Prove the target".into(),
        started_by: "ledger".into(), state: "completed".into(), updated: date.into(),
    });
    let row = recent_as_missions(s).into_iter().find(|r| r.mission_id == mission).expect("listed row");
    open_sidebar_mission(s, &row, &mut Tx::default());
}

fn assert_owner(s: &State, mission: &str, owner: Option<(&str, &str)>) {
    let (header, conversation) = selected_conversation(s).expect("sidebar opened the thread");
    let target = composer_target(s).expect("the composer addresses the shown thread");
    assert_eq!(target.conversation_id(), Some(mission));
    assert_eq!(conversation.conversation_id.as_deref(), Some(mission));
    assert_eq!(header.id, target.teammate.id, "header and composer must use one owner");
    let selected = s.teammates.get(s.selected).map(|mate| mate.id.as_str());
    assert_eq!(selected, owner.map(|(id, _)| id), "the teammate selection must follow the opened conversation");
    match owner {
        Some((id, name)) => {
            assert_eq!(target.teammate.id, id, "the opened run's actual owner is the composer target");
            assert_eq!(thread_view::header_name(s, header), name);
            assert_eq!(composer_placeholder(s), format!("Message {name}…"));
        }
        None => {
            assert_eq!(target.teammate.id, LEDGER_TARGET, "no teammate owns the target");
            assert_eq!(thread_view::header_name(s, header), "Prove the target");
            assert_eq!(composer_placeholder(s), "Write a message…");
        }
    }
}

fn running(s: &mut State, mission: &str, owner: usize) {
    let mate = s.teammates[owner].clone();
    s.flight = Some(Flight { teammate_id: mate.id.clone(), conversation_id: Some(mission.into()),
        header: Some(mate), after_tip: None, message: None });
}

// Electron status.test.ts:955–960; status.ts:1077–1099; App.tsx:7631–7637.
// case: follows the mission's owner, so the header and the composer agree
#[test]
fn opening_a_recorded_conversation_moves_header_composer_and_team_selection_together() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_booty":"tm_booty"}));
    open(&mut s, "mission_booty");
    assert_owner(&s, "mission_booty", Some(("tm_booty", "Booty")));
}

// Electron status.test.ts:962–971; App.tsx:7631–7637.
// case: prefers the run's own owner, which is what the header uses
#[test]
fn a_named_flight_owns_only_its_thread_and_beats_the_owner_file() {
    let (_profile, _hook, mut s) = window(serde_json::json!({
        "mission_conflict":"tm_wren", "mission_booty":"tm_booty"
    }));
    running(&mut s, "mission_unrecorded", 1);
    open(&mut s, "mission_unrecorded");
    assert_owner(&s, "mission_unrecorded", Some(("tm_booty", "Booty")));
    running(&mut s, "mission_conflict", 1);
    open(&mut s, "mission_conflict");
    assert_owner(&s, "mission_conflict", Some(("tm_booty", "Booty")));
    running(&mut s, "mission_somewhere_else", 0);
    open(&mut s, "mission_booty");
    assert_owner(&s, "mission_booty", Some(("tm_booty", "Booty")));
}

// Electron status.test.ts:973–979; status.ts:1093–1099.
// case: addresses nobody for a conversation nobody owns (0.551)
#[test]
fn opening_an_unowned_conversation_clears_a_previous_teammate_but_keeps_the_conversation() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_wren":"tm_wren"}));
    open(&mut s, "mission_wren");
    assert_owner(&s, "mission_wren", Some(("tm_wren", "Wren")));
    open(&mut s, "mission_nobody");
    assert_owner(&s, "mission_nobody", None);
    open(&mut s, "mission_still_nobody");
    assert_owner(&s, "mission_still_nobody", None);
}

fn mount_header(mut s: State, dark: bool) -> rune::Runtime<State> {
    s.demo = true;
    s.browser.initialized = true;
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = rune::Runtime::with_text(s, crate::view, (1360.0, 900.0), rune::Env::new(dark, 1.0), fonts);
    rt.frame(0.016);
    rt
}

fn heading(rt: &rune::Runtime<State>, key: &str) -> String {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .and_then(|el| el.text).unwrap_or_else(|| panic!("mounted header is missing {key}"))
}

fn has_heading_face(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|el| !el.exiting && el.key.as_deref() == Some(key))
}

// case: Electron 3f8b2e0b2 App.tsx:4367–4369, 8945–8950, 10161–10208; shell.css:569–579, 621–664.
#[test]
fn a_lane_header_names_the_teammate_when_the_shown_runs_owner_arrives() {
    for dark in [true, false] {
        let (_profile, _hook, mut s) = window(serde_json::json!({}));
        open(&mut s, "mission_lane");
        let mut rt = mount_header(s, dark);
        assert_eq!(heading(&rt, "thread-header-name"), "Prove the target", "an unowned lane uses its sidebar title");
        assert!(has_heading_face(&rt, "thread-header-plain-face"), "a lane wears the ordinary chat face");

        // The view already holds the conversation; the next history batch brings the host's owner map
        // (main.rs's recents landing), without asking the person to close and reopen the thread.
        rt.update(|s, _| { s.mission_owners.insert("mission_lane".into(), "tm_booty".into()); });
        rt.frame(0.016);
        assert_eq!(heading(&rt, "thread-header-name"), "Booty", "use the shown run’s recorded owner");
        assert_eq!(heading(&rt, "thread-header-role"), "Code & Migrations · Codex CLI", "the owner’s role belongs before the run’s runtime");
        assert!(has_heading_face(&rt, "thread-header-face"), "the same owner supplies the teammate’s face");
    }
}

// case: Electron 3f8b2e0b2 App.tsx:8945–8950, 10161–10208; shell.css:569–579, 621–664.
#[test]
fn an_open_header_looks_up_the_current_roster_not_the_frozen_pane() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_wren": "tm_wren"}));
    open(&mut s, "mission_wren");
    let mut rt = mount_header(s, true);
    assert_eq!(heading(&rt, "thread-header-name"), "Wren");
    rt.update(|s, _| {
        s.teammates[0].name = "Claude".into();
        s.teammates[0].role = "Docs & QA".into();
    });
    rt.frame(0.016);
    assert_eq!(heading(&rt, "thread-header-name"), "Claude", "the current roster owns the header’s name");
    assert_eq!(heading(&rt, "thread-header-role"), "Docs & QA · Codex CLI", "the current role does not replace the recorded runtime");

    rt.update(|s, _| { s.teammates.remove(0); });
    rt.frame(0.016);
    assert_eq!(heading(&rt, "thread-header-name"), "Prove the target", "a removed owner falls through to the shown title");
    assert_eq!(heading(&rt, "thread-header-role"), "Codex CLI");
    assert!(has_heading_face(&rt, "thread-header-plain-face"));
}

// case: Electron 3f8b2e0b2 App.tsx:792–812, 8397–8398, 10193–10195; conversationList.ts:194–202; missionView.ts:5798–5802.
#[test]
fn an_unlisted_lane_header_titles_only_the_first_line_of_what_was_typed() {
    let (_profile, _hook, mut s) = window(serde_json::json!({}));
    open(&mut s, "mission_unlisted");
    s.recent.clear();
    s.ledger_summaries.clear();
    s.ledger.as_mut().unwrap().conversation.turns[0].1 = "  Inspect the release\nThen write the follow-up.".into();
    let rt = mount_header(s, false);
    assert_eq!(heading(&rt, "thread-header-name"), "Inspect the release", "fall back to missionTitle(shownPrompt), not the whole prompt");
}

// case: Electron 3f8b2e0b2 App.tsx:4367–4369, 8945–8950, 10193–10207.
#[test]
fn a_local_start_takes_its_own_owner_but_a_later_tip_uses_its_record() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_root":"tm_wren"}));
    open(&mut s, "mission_root");
    s.own_turn = Some(OwnTurn { conversation: "mission_root".into(), tip: Some("mission_root".into()), before: None });
    s.mission_owners.insert("mission_root".into(), "tm_wren".into());
    running(&mut s, "mission_root", 1);
    let mut rt = mount_header(s, false);
    assert_eq!(heading(&rt, "thread-header-name"), "Booty", "an explicit owner for this start beats the saved owner");

    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().snapshot.tip = "mission_later".into();
        s.mission_owners.insert("mission_later".into(), "tm_wren".into());
    });
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(), Some("mission_root"));
    rt.frame(0.016);
    assert_eq!(heading(&rt, "thread-header-name"), "Wren", "a different run’s owner must not leak into the shown tip");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "optional Job 158 screenshot; run with LOCUST_JOB158_HEADER_PNG"]
fn draw_job158_conversation_header() {
    let Ok(path) = std::env::var("LOCUST_JOB158_HEADER_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB158_HEADER_THEME").unwrap_or_else(|_| "dark".into());
    let owned = std::env::var("LOCUST_JOB158_HEADER_OWNER").as_deref() == Ok("recorded");
    let (_profile, _hook, mut s) = window(serde_json::json!({}));
    s.teammates[1].id = "codec".into();
    s.teammates[1].name = "Claude".into();
    s.teammates[1].runtime = Some("claude".into());
    open(&mut s, "mission_lane");
    let summary = s.ledger_summaries.get("mission_lane").unwrap().clone();
    s.ledger_summaries.insert("mission_lane".into(), ledger::Summary { runtime: "claude".into(), ..summary });
    s.ledger.as_mut().unwrap().header.runtime = Some("claude".into());
    s.demo = true;
    s.browser.initialized = true;
    if owned {
        s.mission_owners.insert("mission_lane".into(), "codec".into());
    }
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Conversation header", (1240.0, 840.0), State::default, crate::view)
    };
    let mut once = Some(s);
    let app = rune::App::new(spec).init(move || once.take().unwrap()).srgb_blend(true).tab_visits_controls(true)
        .font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--at", "0.6", "--scale", "1", "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}

//! Words 1, row 2: Team cards said "Runs 167 · Last run never" (Electron Screens.tsx:795, the same in Rust). Runs counts
//! every conversation the record gives a teammate; Last run was read only from the conversations the list shows, which
//! leaves out Scout's looks and side chats. Drawn through the Team screen with a real store: a teammate with runs shows
//! how long ago its newest record was written. "Never" is said when no time is recorded; a date that cannot be read
//! draws "unknown".
use super::*;
use locust_core::store::Store;
use std::time::{Duration, SystemTime};

fn store(label: &str) -> (std::path::PathBuf, Store) {
    let root = std::env::temp_dir().join(format!("locust-team-last-run-{label}-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    (root, store)
}

/// A record for `id`, last written `ago` before now.
fn record(dir: &std::path::Path, id: &str, ago: Duration) {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, "{}\n").unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() - ago).unwrap();
}

fn team(owners: Value) -> Value {
    json!({
        "schemaVersion": 1,
        "teammates": [
            {"teammateId": "tm_scout", "name": "Scout", "hue": "lime", "role": "Scout", "createdAt": "2026-09-01T00:00:00.000Z"},
            {"teammateId": "tm_wren", "name": "Wren", "hue": "teal", "role": "Code & Migrations", "createdAt": "2026-09-01T00:00:00.000Z"},
            {"teammateId": "tm_newt", "name": "Newt", "hue": "rose", "role": "Custom", "createdAt": "2026-09-01T00:00:00.000Z"}
        ],
        "missionOwners": owners,
        "settings": {}
    })
}

/// The Team screen opened as a person opens it, over `store`.
fn team_screen(store: &Store, summaries: Vec<locust_core::ledger::Summary>) -> rune::Runtime<State> {
    let mut s = State::default();
    s.data = Some(store.clone());
    for m in summaries {
        s.ledger_summaries.insert(m.mission_id.clone(), m);
    }
    open(&mut s);
    wait_for_profile_test(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1400.0, 2400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The texts drawn inside the element with this key, as a person reads it.
fn text_in(rt: &rune::Runtime<State>, key: &str) -> String {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
fn a_teammate_whose_runs_are_not_listed_shows_how_long_ago_its_newest_record_was_written_not_never() {
    let (root, store) = store("scout");
    let ledger = store.ledger_dir().unwrap();
    record(&ledger, "look_1", Duration::from_secs(3 * 86_400));
    record(&ledger, "look_2", Duration::from_secs(2 * 3_600 + 60));
    // Scout's looks are never listed as conversations: nothing for them in the window's summaries.
    store.save_json("teammates.json", &team(json!({"look_1": "tm_scout", "look_2": "tm_scout"}))).unwrap();
    let rt = team_screen(&store, vec![]);
    let card = text_in(&rt, "team-card-tm_scout");
    assert!(card.contains("Runs | 2"), "{card}");
    assert!(card.contains("Last run | 2 hours ago"), "{card}");
    assert!(!card.contains("never"), "a card with runs said never: {card}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn reads_electrons_records_too_and_a_listed_conversation_newer_than_the_records_wins() {
    let (root, store) = store("electron");
    record(&store.electron().join("mission-ledger"), "m_old", Duration::from_secs(5 * 86_400));
    store.save_json("teammates.json", &team(json!({"m_old": "tm_wren", "m_listed": "tm_scout"}))).unwrap();
    let listed = locust_core::ledger::Summary {
        mission_id: "m_listed".into(),
        updated: (chrono::Utc::now() - chrono::Duration::minutes(30)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        ..Default::default()
    };
    let rt = team_screen(&store, vec![listed]);
    assert!(text_in(&rt, "team-card-tm_wren").contains("Last run | 5 days ago"), "{}", text_in(&rt, "team-card-tm_wren"));
    assert!(text_in(&rt, "team-card-tm_scout").contains("Last run | 30 minutes ago"), "{}", text_in(&rt, "team-card-tm_scout"));
    let _ = std::fs::remove_dir_all(root);
}

// Screens.tsx:787–795 supplies "unknown" for an unreadable date. Rust also says it when owned runs have lost their dates.
#[test]
fn an_owned_run_with_no_ledger_and_an_unreadable_date_both_say_unknown() {
    let (root, store) = store("gone");
    let mut owners = serde_json::Map::new();
    owners.insert("m_unreadable_clock".into(), json!("tm_scout"));
    for number in 0..76 {
        owners.insert(format!("m_trashed_{number}"), json!("tm_wren"));
    }
    store.save_json("teammates.json", &team(Value::Object(owners))).unwrap();
    let rt = team_screen(&store, vec![locust_core::ledger::Summary {
        mission_id: "m_unreadable_clock".into(), updated: "not a timestamp".into(), ..Default::default()
    }]);
    let wren = text_in(&rt, "team-card-tm_wren");
    assert!(wren.contains("Runs | 76") && wren.contains("Last run | unknown"), "{wren}");
    let newt = text_in(&rt, "team-card-tm_newt");
    assert!(newt.contains("Runs | 0") && newt.contains("Last run | never"), "{newt}");
    let scout = text_in(&rt, "team-card-tm_scout");
    assert!(scout.contains("Runs | 1") && scout.contains("Last run | unknown"), "{scout}");
    let _ = std::fs::remove_dir_all(root);
}

fn sage_and_newt() -> Value {
    json!({
        "schemaVersion": 1,
        "teammates": [
            {"teammateId": "tm_sage", "name": "Sage", "hue": "teal", "role": "Research & Briefs", "createdAt": "2026-09-01T00:00:00.000Z"},
            {"teammateId": "tm_newt", "name": "Newt", "hue": "rose", "role": "Custom", "createdAt": "2026-09-01T00:00:00.000Z"}
        ],
        "missionOwners": {"sage_run": "tm_sage"},
        "settings": {}
    })
}

fn routine(id: &str, owner: &str) -> Value {
    json!({
        "routineId": id, "teammateId": owner, "name": id.replace('_', " "),
        "steps": ["Read the notes"], "route": {"runtime": "codex", "mode": "accept-edits"},
        "createdAt": "2026-09-01T00:00:00.000Z", "runs": 0
    })
}

fn dated_routine(id: &str, owner: &str, runs: u64, last: &str) -> Value {
    let mut r = routine(id, owner);
    r["runs"] = json!(runs);
    r["lastRunAt"] = json!(last);
    r["lastCompletedAt"] = json!(last);
    r
}

fn routine_attempt(id: &str, status: &str) -> Value {
    json!({
        "attemptId":id, "missionId":"sage_run", "runId":"requested_run",
        "status":status, "step":1, "of":1, "steps":["Read the notes"],
        "route": {"runtime":"codex","mode":"accept-edits"},
        "workspaceId":"default", "startedAt":"2026-09-01T10:00:00.000Z", "updatedAt":"2026-09-01T10:00:00.000Z"
    })
}

fn store_routines(store: &Store, rows: Vec<Value>) {
    store.save_json("routines.json", &json!({"schemaVersion":1,"routines":rows})).unwrap();
}

fn team_state(store: &Store, clock: chrono::DateTime<chrono::Utc>) -> State {
    let mut s = State::default();
    s.data = Some(store.clone());
    s.people_panel.roster_now = Some(clock);
    s.scene_live_now_ms = Some(clock.timestamp_millis());
    crate::people_panel::open_team(&mut s);
    crate::people_panel::wait_for_profile_test(&mut s);
    s
}

fn draw_team(s: State, dark: bool) -> rune::Runtime<State> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1215.0, 900.0), rune::Env::new(dark, 1.0), fonts);
    for _ in 0..5 { rt.frame(0.03); }
    rt
}

fn fixed_time(iso: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(iso).unwrap().with_timezone(&chrono::Utc)
}

// case: Screens.tsx:787–795 and teammateWork.ts:95–118; routine-store.ts:521–546
#[test]
fn team_card_names_the_age_of_sages_completed_routine_without_its_mission() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (root, store) = store("routine-receipt");
    store.save_json("teammates.json", &sage_and_newt()).unwrap();
    let mut r = routine("weekly_brief", "tm_sage");
    r["execution"] = routine_attempt("sage_attempt", "running");
    store_routines(&store, vec![r]);
    // The engine's normal final receipt persists the count and end time even if history isn't held in this window.
    locust_core::routines::progress::record_run(&store, "weekly_brief", "sage_attempt", None, None).unwrap();
    let stored = locust_core::routines::list(&store).unwrap();
    let receipt = &stored["routines"][0];
    assert_eq!(receipt["runs"], 1);
    let completed_at = fixed_time(receipt["lastRunAt"].as_str().unwrap());
    for dark in [true, false] {
        let rt = draw_team(team_state(&store, completed_at + chrono::Duration::hours(2)), dark);
        assert_eq!(text_in(&rt, "team-runs-tm_sage"), "Runs | 1", "routine evidence does not change the count of owned missions");
        assert_eq!(text_in(&rt, "team-last-run-tm_sage"), "Last run | 2 hours ago", "receipt names Sage's real run");
        assert_eq!(text_in(&rt, "team-last-run-tm_newt"), "Last run | never");
        let age = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("2 hours ago")).unwrap();
        assert_eq!(age.text_color, Some(crate::look::tokens(dark).color("text-primary")));
    }
    assert_eq!(receipt["lastCompletedAt"], receipt["lastRunAt"], "record_run stamps the actual completion in the same receipt");
    std::fs::remove_dir_all(root).unwrap();
}

// case: teammateWork.ts:47–60; routine-store.ts:521–546,616–625 — latest confirmed personal work, not a missed schedule slot.
#[test]
fn team_card_uses_only_the_newest_completed_date_for_the_owner_not_a_due_date() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (root, store) = store("routine-filter");
    store.save_json("teammates.json", &sage_and_newt()).unwrap();
    let before = dated_routine("older", "tm_sage", 1, "2026-12-18T03:00:00Z");
    let newest = dated_routine("confirmed", "tm_sage", 2, "2026-12-18T10:00:00-01:00");
    let other = dated_routine("newts_own", "tm_newt", 1, "2026-12-18T12:55:00Z");
    let pending = dated_routine("nothing_yet", "tm_sage", 0, "2026-12-18T12:50:00Z");
    let mut missed = dated_routine("newer_missed_slot", "tm_sage", 3, "2026-12-18T08:00:00Z");
    // A skipped slot controls the next scheduled run but is not the last completion.
    missed["lastRunAt"] = json!("2026-12-18T12:45:00Z");
    missed["missedAt"] = json!("2026-12-18T13:45:00+01:00");
    let mut passed = newest;
    // A different missed slot may be reported beside a genuinely completed run.
    passed["missedAt"] = json!("2026-12-18T10:59:30Z");
    store_routines(&store, vec![passed, other, pending, missed, before]);
    let rt = draw_team(team_state(&store, fixed_time("2026-12-18T13:00:00Z")), true);
    assert_eq!(text_in(&rt, "team-last-run-tm_sage"), "Last run | 2 hours ago", "the newest Sage completion, not a foreign, never-run or missed schedule entry");
    assert_eq!(text_in(&rt, "team-last-run-tm_newt"), "Last run | 5 minutes ago");
    std::fs::remove_dir_all(root).unwrap();
}

// case: Screens.tsx:787–795 and teammateWork.ts:47–60 — the recovered mission remains the source when available.
#[test]
fn team_card_keeps_the_recovered_mission_time_when_the_routine_clock_has_changed() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (root, store) = store("known-mission");
    store.save_json("teammates.json", &sage_and_newt()).unwrap();
    store_routines(&store, vec![dated_routine("weekly_brief", "tm_sage", 2, "2026-12-18T12:59:30Z")]);
    let mut s = team_state(&store, fixed_time("2026-12-18T13:00:00Z"));
    s.ledger_summaries.insert("sage_run".into(), ledger::Summary {
        mission_id: "sage_run".into(), updated: "2026-12-18T09:45:00Z".into(), title: "Read the notes".into(),
        ..Default::default()
    });
    let rt = draw_team(s, false);
    assert_eq!(text_in(&rt, "team-last-run-tm_sage"), "Last run | 3 hours ago",
        "the recovered run wins over a stored timestamp that might be a schedule decision");
    std::fs::remove_dir_all(root).unwrap();
}

// case: routine-store.ts:521–546,587–599 and Screens.tsx:787–795 — a Keep action isn't a completion receipt.
#[test]
fn team_card_does_not_treat_keeping_a_held_routine_as_a_completion() {
    use locust_core::routines::progress::{keep_schedule, record_run};
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (root, store) = store("routine-keep");
    store.save_json("teammates.json", &sage_and_newt()).unwrap();
    let mut completed = routine("weekly_brief", "tm_sage");
    completed["execution"] = routine_attempt("sage_first", "running");
    store_routines(&store, vec![completed]);
    record_run(&store, "weekly_brief", "sage_first", None, None).unwrap();
    let mut completed = locust_core::routines::list(&store).unwrap()["routines"][0].clone();
    let finished = fixed_time(completed["lastRunAt"].as_str().unwrap());
    let clock = finished + chrono::Duration::hours(2);
    let kept_at = (clock - chrono::Duration::seconds(10)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    completed["execution"] = routine_attempt("sage_second", "held");
    let mut legacy = completed.clone();
    legacy["routineId"] = json!("old_brief");
    legacy["teammateId"] = json!("tm_newt");
    legacy.as_object_mut().unwrap().remove("lastCompletedAt");
    store_routines(&store, vec![completed, legacy]);
    keep_schedule(&store, "weekly_brief", "sage_second", &kept_at).unwrap();
    keep_schedule(&store, "old_brief", "sage_second", &kept_at).unwrap();
    let rows = locust_core::routines::list(&store).unwrap();
    assert_eq!(rows["routines"][0]["lastRunAt"], kept_at, "Keep still advances the schedule clock");
    assert!(rows["routines"][0].get("execution").is_none());
    assert_eq!(rows["routines"][0]["runs"], 1);
    let rt = draw_team(team_state(&store, clock), true);
    assert_eq!(text_in(&rt, "team-last-run-tm_sage"), "Last run | 2 hours ago",
        "keeping the routine must not turn a two-hour-old completion into just now");
    assert_eq!(text_in(&rt, "team-last-run-tm_newt"), "Last run | never",
        "a legacy schedule clock isn't proof of when it ran");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn render_job158_team_last_run() {
    let Some(out) = std::env::var_os("LOCUST_JOB158_LAST_RUN_CAPTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&out).unwrap();
    thread_local! { static SCRATCH: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) }; }
    fn init() -> State {
        let (root, store) = store("capture-routine-receipt");
        SCRATCH.with(|dirs| dirs.borrow_mut().push(root));
        store.save_json("teammates.json", &sage_and_newt()).unwrap();
        store_routines(&store, vec![dated_routine("weekly_brief", "tm_sage", 1, "2026-12-18T11:00:00Z")]);
        team_state(&store, fixed_time("2026-12-18T13:00:00Z"))
    }
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for theme in ["dark", "light"] {
        let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Job 158 Team age", (1215.0, 900.0), init, crate::view) };
        let img = out.join(format!("team-last-run-{theme}.png"));
        let tree = img.with_extension("tree");
        let args = ["--snap", img.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--scale", "1",
            "--at", "0.8", "--theme", theme].into_iter().map(str::to_owned).collect();
        let app = crate::main_window_look(rune::App::new(spec));
        rune::tooling::headless(app, rune::tooling::Args::parse_from(args));
    }
    SCRATCH.with(|dirs| for root in dirs.borrow_mut().drain(..) { let _ = std::fs::remove_dir_all(root); });
}

// teammateWork.ts:47–60 and Screens.tsx:787–795 display the newest work known to the open card.
#[test]
fn team_poll_reads_off_list_work_finished_after_the_card_opened() {
    let (root, store) = store("live-roster");
    store.save_json("teammates.json", &team(json!({}))).unwrap();
    let mut rt = draw_team(team_state(&store, chrono::Utc::now()), true);
    assert_eq!(text_in(&rt, "team-last-run-tm_scout"), "Last run | never");

    record(&store.ledger_dir().unwrap(), "look_late", Duration::from_secs(2 * 3_600 + 60));
    store.save_json("teammates.json", &team(json!({"look_late": "tm_scout"}))).unwrap();
    rt.update(|s, _| {
        s.people_panel.month_read = None;
        poll(s);
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while rt.state.people_panel.last_runs.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the Team refresh did not see the new record");
        rt.update(|s, _| { poll(s); });
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.frame(0.0);
    assert_eq!(text_in(&rt, "team-runs-tm_scout"), "Runs | 1");
    assert_eq!(text_in(&rt, "team-last-run-tm_scout"), "Last run | 2 hours ago");
    std::fs::remove_dir_all(root).unwrap();
}

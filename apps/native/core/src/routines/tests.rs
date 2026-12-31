use super::*;
use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Timelike};
fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> chrono::DateTime<Local> {
    Local
        .with_ymd_and_hms(y, m, d, h, min, 0)
        .earliest()
        .unwrap()
}
#[test]
fn schedule_validation_ts_cases() {
    for v in [
        json!({"kind":"every","hours":1}),
        json!({"kind":"every","hours":168}),
        json!({"kind":"daily","at":"09:30"}),
        json!({"kind":"weekly","days":[1,3,5],"at":"09:00"}),
        json!({"kind":"once","on":"2026-10-07T15:00"}),
        json!({"kind":"files","folder":"inbox/pdfs"}),
        json!({"kind":"hook"}),
    ] {
        assert!(schedule::valid(&v), "{v}");
    }
    for v in [
        json!({"kind":"every","hours":0}),
        json!({"kind":"every","hours":1.5}),
        json!({"kind":"every","hours":169}),
        json!({"kind":"daily","at":"24:00"}),
        json!({"kind":"daily","at":"9:30"}),
        json!({"kind":"weekly","days":[],"at":"09:00"}),
        json!({"kind":"weekly","days":[3,1],"at":"09:00"}),
        json!({"kind":"weekly","days":[1,1],"at":"09:00"}),
        json!({"kind":"weekly","days":[7],"at":"09:00"}),
        json!({"kind":"once","on":"2026-02-30T15:00"}),
        json!({"kind":"once","on":"2026-10-07 15:00"}),
        json!({"kind":"files","folder":"../inbox"}),
        json!({"kind":"files","folder":"/inbox"}),
        json!({"kind":"files","folder":"C:/inbox"}),
        json!({"kind":"files","folder":"C:inbox"}),
        json!({"kind":"hook","url":"secret"}),
        Value::Null,
    ] {
        assert!(!schedule::valid(&v), "{v}");
    }
}
#[test]
fn interval_and_closed_stretch_are_one_miss() {
    let last = at(2026, 9, 1, 10, 0);
    let now = at(2026, 9, 5, 12, 0);
    let s = json!({"kind":"every","hours":4});
    assert_eq!(schedule::next(&s, last, now), Some(now));
    let missed = schedule::missed(&s, last, now, now).unwrap();
    assert_eq!(missed, at(2026, 9, 5, 10, 0));
    assert!(schedule::missed(&s, missed, now, now).is_none());
    assert_eq!(schedule::next(&s, missed, now), Some(at(2026, 9, 5, 14, 0)));
}
#[test]
fn daily_uses_calendar_slots_and_does_not_catch_up() {
    let s = json!({"kind":"daily","at":"09:00"});
    let last = at(2026, 9, 4, 9, 0);
    let now = at(2026, 9, 5, 8, 0);
    assert_eq!(schedule::next(&s, last, now), Some(at(2026, 9, 5, 9, 0)));
    assert!(schedule::missed(&s, last, now, at(2026, 9, 5, 9, 30)).is_none());
    assert_eq!(
        schedule::next(&s, at(2026, 9, 5, 9, 1), at(2026, 9, 5, 9, 30)),
        Some(at(2026, 9, 6, 9, 0))
    );
    // DST days retain 09:00 local, independently of the machine's offset.
    let next = schedule::next(&s, at(2026, 3, 7, 9, 1), at(2026, 3, 7, 10, 0)).unwrap();
    assert_eq!((next.day(), next.hour()), (8, 9));
}
#[test]
fn daily_keeps_wall_clock_across_dst_when_host_is_new_york() {
    // Port of main/a-daily-routine-keeps-its-time.test.ts (America/New_York oracle).
    let winter = Local
        .from_utc_datetime(
            &chrono::NaiveDate::from_ymd_opt(2026, 1, 15)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        )
        .offset()
        .local_minus_utc();
    let summer = Local
        .from_utc_datetime(
            &chrono::NaiveDate::from_ymd_opt(2026, 3, 8)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        )
        .offset()
        .local_minus_utc();
    if winter != -5 * 3600 || summer != -4 * 3600 {
        #[cfg(unix)]
        {
            const CHILD: &str = "LOCUST_ROUTINES_TESTS_DST_NEW_YORK_CHILD";
            assert!(
                std::env::var_os(CHILD).is_none(),
                "TZ=America/New_York did not take effect in child process"
            );
            let module = module_path!().split_once("::").unwrap().1;
            let full = format!("{module}::daily_keeps_wall_clock_across_dst_when_host_is_new_york");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &full, "--nocapture"])
                .env("TZ", "America/New_York")
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{stdout}\n{stderr}");
            assert!(stdout.contains("1 passed"), "child did not execute {full}:\n{stdout}\n{stderr}");
            return;
        }
        #[cfg(not(unix))]
        return;
    }
    let s = json!({"kind":"daily","at":"09:00"});
    let spring = schedule::next(
        &s,
        DateTime::parse_from_rfc3339("2026-03-07T09:00:00-05:00")
            .unwrap()
            .with_timezone(&Local),
        DateTime::parse_from_rfc3339("2026-03-07T12:00:00-05:00")
            .unwrap()
            .with_timezone(&Local),
    )
    .unwrap();
    assert_eq!(
        spring.to_rfc3339(),
        DateTime::parse_from_rfc3339("2026-03-08T09:00:00-04:00")
            .unwrap()
            .with_timezone(&Local)
            .to_rfc3339()
    );
    let fall = schedule::next(
        &s,
        DateTime::parse_from_rfc3339("2026-10-31T09:00:00-04:00")
            .unwrap()
            .with_timezone(&Local),
        DateTime::parse_from_rfc3339("2026-10-31T12:00:00-04:00")
            .unwrap()
            .with_timezone(&Local),
    )
    .unwrap();
    assert_eq!(
        fall.to_rfc3339(),
        DateTime::parse_from_rfc3339("2026-11-01T09:00:00-05:00")
            .unwrap()
            .with_timezone(&Local)
            .to_rfc3339()
    );
}
#[test]
fn weekly_weekends_missed_monday_and_made_after_slot() {
    let s = json!({"kind":"weekly","days":[1,2,3,4,5],"at":"09:00"});
    let last = at(2026, 10, 2, 9, 1);
    for day in [2, 3, 4] {
        assert_eq!(
            schedule::next(&s, last, at(2026, 10, day, 12, 0)),
            Some(at(2026, 10, 5, 9, 0))
        );
    }
    let monday = json!({"kind":"weekly","days":[1],"at":"09:00"});
    assert_eq!(
        schedule::next(&monday, at(2026, 9, 28, 9, 1), at(2026, 10, 7, 14, 0)),
        Some(at(2026, 10, 5, 9, 0))
    );
    assert_eq!(
        schedule::next(&monday, at(2026, 10, 6, 10, 0), at(2026, 10, 6, 10, 1)),
        Some(at(2026, 10, 12, 9, 0))
    );
}
#[test]
fn once_runs_only_before_receipt_and_files_have_no_clock() {
    let s = json!({"kind":"once","on":"2026-10-07T15:00"});
    let due = at(2026, 10, 7, 15, 0);
    assert_eq!(
        schedule::next(&s, at(2026, 10, 1, 12, 0), due + Duration::days(2)),
        Some(due)
    );
    assert!(schedule::next(&s, due, due).is_none());
    for s in [
        json!({"kind":"files","folder":"inbox"}),
        json!({"kind":"hook"}),
    ] {
        assert!(schedule::next(&s, due, due).is_none());
    }
}
#[test]
fn exact_card_words_and_resumed_clock() {
    for (s, expected) in [
        (Value::Null, "when you press Run"),
        (json!({"kind":"every","hours":1}), "every hour"),
        (json!({"kind":"every","hours":8}), "every 8 hours"),
        (json!({"kind":"daily","at":"07:45"}), "daily at 7:45 AM"),
        (
            json!({"kind":"weekly","days":[1,2,3,4,5],"at":"09:00"}),
            "weekdays at 9:00 AM",
        ),
        (
            json!({"kind":"weekly","days":[0,6],"at":"10:30"}),
            "weekends at 10:30 AM",
        ),
        (
            json!({"kind":"weekly","days":[0,1,3],"at":"08:00"}),
            "Mon, Wed, Sun at 8:00 AM",
        ),
        (
            json!({"kind":"once","on":"2026-10-07T15:00"}),
            "once, Wed Oct 7 at 3:00 PM",
        ),
        // Spring-forward gap: label keeps the picked 02:30, not the shifted wall clock.
        (
            json!({"kind":"once","on":"2026-03-08T02:30"}),
            "once, Sun Mar 8 at 2:30 AM",
        ),
    ] {
        assert_eq!(schedule::label(&s), expected);
    }
    let now = at(2026, 10, 7, 10, 0);
    assert_eq!(
        schedule::base(
            &json!({"createdAt":(now-Duration::days(7)).to_rfc3339(),"resumedAt":now.to_rfc3339()})
        ),
        Some(now)
    );
}
#[test]
fn closed_miss_uses_opened_at_not_now() {
    // Port of a-routine-due-while-closed-is-missed: open before the slot starts it; after misses it.
    let s = json!({"kind":"daily","at":"08:00"});
    let last = at(2026, 9, 4, 8, 0);
    let due_day = at(2026, 9, 5, 9, 0);
    assert!(schedule::missed(&s, last, at(2026, 9, 5, 7, 0), due_day).is_none());
    assert_eq!(
        schedule::missed(&s, last, at(2026, 9, 5, 9, 0), due_day),
        Some(at(2026, 9, 5, 8, 0))
    );
}
#[test]
fn slot_passed_during_a_long_run_is_missed() {
    let daily = json!({"kind":"daily","at":"09:00"});
    let started = at(2026, 9, 5, 8, 0);
    let ended = at(2026, 9, 5, 10, 0);
    assert_eq!(
        schedule::slot_passed_during(&daily, started, ended),
        Some(at(2026, 9, 5, 9, 0))
    );
    assert!(schedule::slot_passed_during(&daily, started, at(2026, 9, 5, 8, 30)).is_none());
    assert!(
        schedule::slot_passed_during(&json!({"kind":"every","hours":1}), started, ended).is_none()
    );
}
pub(super) fn fixture() -> (std::path::PathBuf, Store) {
    let root = std::env::temp_dir().join(format!(
        "routines-{}",
        crate::native::uuid_v4().unwrap()
    ));
    let electron = root.join("electron");
    std::fs::create_dir_all(&electron).unwrap();
    std::fs::write(
        electron.join("routines.json"),
        json!({"schemaVersion":1,"routines":[]}).to_string(),
    )
    .unwrap();
    std::fs::write(electron.join("teammates.json"),json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Codec","hue":"blue","role":"Custom","createdAt":"2026-11-01T00:00:00Z","folder":root.to_string_lossy(),"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}}]}).to_string()).unwrap();
    let store = Store::new(root.join("native"), electron).unwrap();
    (root, store)
}
#[test]
fn a_time_given_to_an_older_routine_counts_from_when_it_was_given() {
    let (root, store) = fixture();
    save(&store, json!({"name": "Older", "teammateId": "codec", "steps": ["One"]})).unwrap();
    let id = list(&store).unwrap()["routines"][0]["routineId"].as_str().unwrap().to_owned();
    let week_ago = (Local::now() - Duration::days(7)).to_rfc3339();
    mutate(&store, &id, |r| {
        r["createdAt"] = json!(week_ago);
        Ok(())
    })
    .unwrap();
    let every = json!({"kind": "every", "hours": 4});
    let edit = |schedule: &Value| save(&store, json!({"routineId": id, "name": "Older", "steps": ["One"], "schedule": schedule})).unwrap();
    edit(&every);
    let first = progress::get(&store, &id).unwrap().unwrap();
    let base = schedule::base(&first).unwrap();
    assert!(Local::now() - base < Duration::minutes(5), "counted from {base}");
    assert!(!schedule::is_due(&every, base, Local::now()), "a time given just now is not already due");
    assert!(schedule::is_due(&every, base, base + Duration::hours(4)));
    // Saving something else leaves its clock alone, and so does an edit that names no schedule.
    mutate(&store, &id, |r| {
        r["resumedAt"] = json!(week_ago);
        Ok(())
    })
    .unwrap();
    edit(&every);
    save(&store, json!({"routineId": id, "name": "Renamed", "steps": ["One"]})).unwrap();
    assert_eq!(progress::get(&store, &id).unwrap().unwrap()["resumedAt"], json!(week_ago));
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn seed_once_pause_resume_edit_and_remove_leave_electron_unchanged() {
    let (root, store) = fixture();
    let source = std::fs::read(store.electron().join("routines.json")).unwrap();
    save(&store,json!({"name":" Test ","teammateId":"codec","steps":["One","Two"],"schedule":{"kind":"every","hours":4}})).unwrap();
    let r = list(&store).unwrap()["routines"][0].clone();
    let id = r["routineId"].as_str().unwrap().to_owned();
    assert_eq!(r["name"], "Test");
    pause(&store, &id, true, &now()).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["paused"], true);
    let resumed = "2026-10-07T15:00:00.000Z";
    pause(&store, &id, false, resumed).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["resumedAt"], resumed);
    let mut edited = r;
    edited["name"] = json!("Edited");
    edited["runs"] = json!(999);
    let id = id.to_owned();
    save(&store, edited).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["runs"], 0);
    assert_eq!(
        std::fs::read(store.electron().join("routines.json")).unwrap(),
        source
    );
    remove(&store, &id).unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]));
    assert_eq!(
        std::fs::read(store.electron().join("routines.json")).unwrap(),
        source
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn unreadable_file_is_not_overwritten_and_step_budget_is_utf16() {
    let (root, store) = fixture();
    let entry = json!({"name":"Test","teammateId":"codec","steps":["😀".repeat(4001)]});
    assert!(save(&store, entry).unwrap_err().contains("8,002"));
    list(&store).unwrap();
    let path = store.root().join("routines.json");
    std::fs::write(&path, "broken").unwrap();
    assert_eq!(pause(&store, "rt_a", true, &now()).unwrap_err(), UNREADABLE);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn uncertain_progress_blocks_replay_removal_and_stale_acknowledgements() {
    let (root, store) = fixture();
    save(
        &store,
        json!({"name":"Test","teammateId":"codec","steps":["One"],"schedule":{"kind":"every","hours":4}}),
    )
    .unwrap();
    let id = list(&store).unwrap()["routines"][0]["routineId"]
        .as_str()
        .unwrap()
        .to_owned();
    mutate(&store, &id, |r| {
        // Electron routine-store.ts:232–251, 277–304: a real held
        // receipt includes its attempt's frozen route, steps and instants.
        // A status word alone is an unreadable receipt, not an attempt.
        r["execution"] = json!({"attemptId":"ra_a","status":"held","step":1,"of":1,
            "workspaceId":"ws_test","steps":r["steps"],"route":r["route"],
            "startedAt":r["createdAt"],"updatedAt":r["createdAt"]});
        Ok(())
    })
    .unwrap();
    assert!(awaits_review(&list(&store).unwrap()["routines"][0]));
    assert!(remove(&store, &id).unwrap_err().contains("review"));
    assert!(acknowledge(&store, &id, "stale").is_err());
    let kept_at = "2026-10-07T16:00:00.000Z";
    keep(&store, &id, "ra_a", kept_at).unwrap();
    let after_keep = list(&store).unwrap()["routines"][0].clone();
    assert!(after_keep.get("execution").is_none());
    assert_eq!(after_keep["lastRunAt"], kept_at);
    assert_eq!(after_keep["schedule"]["kind"], "every");
    mutate(&store, &id, |r| {
        r["execution"] = json!({"attemptId":"ra_b","status":"held","step":1,"of":1,
            "workspaceId":"ws_test","steps":r["steps"],"route":r["route"],
            "startedAt":r["createdAt"],"updatedAt":r["createdAt"]});
        Ok(())
    })
    .unwrap();
    acknowledge(&store, &id, "ra_b").unwrap();
    assert_eq!(
        list(&store).unwrap()["routines"][0]["execution"]["status"],
        "abandoned"
    );
    assert!(list(&store).unwrap()["routines"][0].get("schedule").is_none());
    remove(&store, &id).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn restart_holds_dispatch_and_paused_schedule_records_no_miss() {
    let (root, store) = fixture();
    save(
        &store,
        json!({"name":"Test","teammateId":"codec","steps":["One"],"schedule":{"kind":"every","hours":1}}),
    )
    .unwrap();
    let id = list(&store).unwrap()["routines"][0]["routineId"]
        .as_str()
        .unwrap()
        .to_owned();
    mutate(&store, &id, |r| {
        r["createdAt"] = json!((chrono::Utc::now() - Duration::days(7)).to_rfc3339());
        r["execution"] = json!({"attemptId":"ra_old","status":"dispatching"});
        Ok(())
    })
    .unwrap();
    record_misses(&store, Local::now()).unwrap();
    let r = list(&store).unwrap()["routines"][0].clone();
    assert_eq!(r["execution"]["status"], "held");
    assert_eq!(r["execution"]["canContinue"], false);
    assert!(r["missedAt"].is_null());
    assert!(awaits_review(&r));
    acknowledge(&store, &id, "ra_old").unwrap();
    mutate(&store, &id, |r| {
        r["schedule"] = json!({"kind":"every","hours":1});
        Ok(())
    })
    .unwrap();
    pause(&store, &id, true, &now()).unwrap();
    assert!(!record_misses(&store, Local::now()).unwrap());
    pause(&store, &id, false, &now()).unwrap();
    assert!(!record_misses(&store, Local::now()).unwrap());
    std::fs::remove_dir_all(root).unwrap();
}
// A routine whose finished copy still waits for Keep or Discard has not missed its time.
#[test]
fn a_routine_with_changes_waiting_to_be_kept_records_no_miss() {
    let (root, store) = fixture();
    save(&store, json!({"name":"Test","teammateId":"codec","steps":["One"],"schedule":{"kind":"every","hours":1}})).unwrap();
    let id = list(&store).unwrap()["routines"][0]["routineId"].as_str().unwrap().to_owned();
    let staged = json!({"attemptId": "a1", "finishedAt": "2026-10-01T10:00:00.000Z", "folder": "C:/work", "changed": ["receipt.txt"], "deleted": []});
    assert!(progress::valid_staged(&staged));
    mutate(&store, &id, |r| {
        r["createdAt"] = json!((chrono::Utc::now() - Duration::days(7)).to_rfc3339());
        r["staged"] = staged.clone();
        Ok(())
    }).unwrap();
    assert!(!record_misses(&store, Local::now()).unwrap());
    assert!(list(&store).unwrap()["routines"][0]["missedAt"].is_null());
    mutate(&store, &id, |r| { r.as_object_mut().unwrap().remove("staged"); Ok(()) }).unwrap();
    assert!(record_misses(&store, Local::now()).unwrap(), "the same routine without them has missed it");
    std::fs::remove_dir_all(root).unwrap();
}

// a-routine-hands-off-to-the-next-teammate.test.ts, "who takes each step, as the store keeps it", and
// a-routine-step-waits-for-your-ok.test.ts, "is kept by the store for one teammate too, from step 2 on".
fn made(store: &Store, extra: Value) -> Result<Value, String> {
    let mut entry = json!({"name": "Chain", "teammateId": "codec", "steps": ["One.", "Two.", "Three."]});
    for (k, v) in extra.as_object().unwrap() {
        entry[k] = v.clone();
    }
    save(store, entry)?;
    Ok(list(store).unwrap()["routines"].as_array().unwrap().last().unwrap().clone())
}
#[test]
fn keeps_hand_offs_that_line_up_with_the_steps_and_refuses_ones_that_do_not() {
    let (root, store) = fixture();
    let h = json!([{}, {"teammateId": "tm_atlas"}, {"teammateId": "tm_sable", "check": true}]);
    let r = made(&store, json!({"handOffs": h})).unwrap();
    assert_eq!(r["handOffs"], h);
    assert!(made(&store, json!({"handOffs": [{}, {"teammateId": "tm_atlas"}]})).unwrap_err().contains("does not line up"));
    assert!(made(&store, json!({"handOffs": [{}, {"teammateId": "../../x"}, {}]})).unwrap_err().contains("does not line up"));
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn stores_nothing_when_every_step_is_the_routines_own_teammates() {
    let (root, store) = fixture();
    assert!(made(&store, json!({"handOffs": [{}, {"teammateId": "codec"}, {}]})).unwrap().get("handOffs").is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn keeps_hand_offs_across_an_edit_that_does_not_name_them_only_while_the_steps_still_line_up() {
    let (root, store) = fixture();
    let h = json!([{}, {"teammateId": "tm_atlas"}, {}]);
    let r = made(&store, json!({"handOffs": h})).unwrap();
    let id = r["routineId"].clone();
    save(&store, json!({"routineId": id, "name": "Chain", "steps": ["One.", "Two!", "Three."]})).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["handOffs"], h);
    save(&store, json!({"routineId": id, "name": "Chain", "steps": ["One.", "Two."]})).unwrap();
    assert!(list(&store).unwrap()["routines"][0].get("handOffs").is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn changes_what_a_run_may_do_on_an_edit_and_refuses_a_mode_that_is_not_one() {
    let (root, store) = fixture();
    let r = made(&store, json!({"mode": "accept-edits"})).unwrap();
    assert_eq!(r["route"]["mode"], "accept-edits");
    let id = r["routineId"].clone();
    save(&store, json!({"routineId": id, "name": "Chain", "steps": ["One.", "Two.", "Three."], "mode": "ask"})).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["route"]["mode"], "ask");
    // Not given: kept.
    save(&store, json!({"routineId": id, "name": "Chain", "steps": ["One.", "Two.", "Three."]})).unwrap();
    assert_eq!(list(&store).unwrap()["routines"][0]["route"]["mode"], "ask");
    assert!(save(&store, json!({"routineId": id, "name": "Chain", "steps": ["One."], "mode": "root"})).unwrap_err().contains("route is invalid"));
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn a_wait_for_ok_is_kept_from_step_2_on_and_step_1_never_waits() {
    let (root, store) = fixture();
    let r = made(&store, json!({"handOffs": [{"askFirst": true}, {}, {"askFirst": true}]})).unwrap();
    assert_eq!(r["handOffs"], json!([{}, {}, {"askFirst": true}]));
    // Turned off again: nothing left to keep.
    save(&store, json!({"routineId": r["routineId"], "name": "Chain", "steps": ["One.", "Two.", "Three."], "handOffs": [{}, {}, {}]})).unwrap();
    assert!(list(&store).unwrap()["routines"][0].get("handOffs").is_none());
    let odd = save(&store, json!({"name": "Odd", "teammateId": "codec", "steps": ["One.", "Two."], "handOffs": [{}, {"askFirst": "yes"}]}));
    assert_eq!(odd.unwrap_err(), "Who takes each step does not line up with the steps");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn a_copy_and_a_goal_are_kept_and_a_goal_that_does_not_read_is_refused() {
    let (root, store) = fixture();
    let r = made(&store, json!({"inCopy": true, "untilCheck": {"tries": 3}})).unwrap();
    assert_eq!((&r["inCopy"], &r["untilCheck"]), (&json!(true), &json!({"tries": 3})));
    assert_eq!(made(&store, json!({"untilCheck": {"tries": 99}})).unwrap_err(), "Routine goal is invalid");
    save(&store, json!({"routineId": r["routineId"], "name": "Chain", "steps": ["One."], "inCopy": false, "untilCheck": null})).unwrap();
    let after = list(&store).unwrap()["routines"][0].clone();
    assert!(after.get("inCopy").is_none() && after.get("untilCheck").is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn keeps_pause_and_resume_in_the_routine_file_and_ignores_what_is_not_a_yes_or_no() {
    let (root, store) = fixture();
    save(
        &store,
        json!({
            "name": "Morning digest",
            "teammateId": "codec",
            "steps": ["Say good morning."],
            "schedule": {"kind": "daily", "at": "08:00"}
        }),
    )
    .unwrap();
    let id = list(&store).unwrap()["routines"][0]["routineId"]
        .as_str()
        .unwrap()
        .to_owned();
    let at = "2026-10-08T06:00:00.000Z";
    pause(&store, &id, true, at).unwrap();
    let reopened = || Store::new(root.join("native"), root.join("electron")).unwrap();
    assert_eq!(progress::get(&store, &id).unwrap().unwrap()["paused"], true);
    assert_eq!(progress::get(&reopened(), &id).unwrap().unwrap()["paused"], true);
    for odd in [json!("true"), json!(1), Value::Null] {
        let mut r = progress::get(&store, &id).unwrap().unwrap();
        r["paused"] = odd;
        assert!(progress::parsed(&r).unwrap().get("paused").is_none());
    }
    assert!(pause(&store, "rt_nobody", false, at).is_err());
    pause(&store, &id, false, at).unwrap();
    let resumed = progress::get(&store, &id).unwrap().unwrap();
    assert!(resumed.get("paused").is_none());
    assert_eq!(resumed["resumedAt"], at);
    let again = progress::get(&reopened(), &id).unwrap().unwrap();
    assert!(again.get("paused").is_none());
    assert_eq!(again["resumedAt"], at);
    assert_eq!(again["schedule"], json!({"kind": "daily", "at": "08:00"}));
    std::fs::remove_dir_all(root).unwrap();
}

// ---- routines round 2 (19 Nov): routineRunSummary and the folder a routine runs in ------------------------------

#[test]
fn a_routines_row_says_its_steps_and_where_a_run_of_it_stands() {
    let mut r = serde_json::json!({"steps": ["Fix the failing test.", "Push the branch."], "runs": 3});
    r["execution"] = serde_json::json!({"status": "held", "waitsForOk": true});
    assert_eq!(super::run_summary(&r), "2 steps · waiting for your OK · 3 completed runs");
    r["execution"] = serde_json::json!({"status": "held"});
    assert_eq!(super::run_summary(&r), "2 steps · waiting for review · 3 completed runs");
    r["execution"] = serde_json::json!({"status": "running"});
    assert_eq!(super::run_summary(&r), "2 steps · in progress · 3 completed runs");
    r["execution"] = serde_json::json!({"status": "abandoned"});
    assert_eq!(super::run_summary(&r), "2 steps · last attempt abandoned · 3 completed runs");
    let one = serde_json::json!({"steps": ["npm test"], "runs": 0});
    assert_eq!(super::run_summary(&one), "1 step · not run yet");
    assert_eq!(super::run_summary(&serde_json::json!({"steps": ["npm test"], "runs": 1})), "1 step · run 1 time");
    assert_eq!(super::run_summary(&serde_json::json!({"steps": ["a", "b"], "runs": 2})), "2 steps · run 2 times");
}

#[test]
fn a_routine_names_the_folder_it_runs_in_only_among_the_folders_locust_knows() {
    let here = std::path::PathBuf::from("/Users/x/sol-long-project");
    let other = std::path::PathBuf::from("/Users/x/elsewhere");
    let r = serde_json::json!({"workspaceId": crate::people::workspace_id(&here)});
    assert_eq!(
        super::routine_folder(&r, &[other.clone(), here.clone()]),
        Some(("sol-long-project".to_owned(), "/Users/x/sol-long-project".to_owned()))
    );
    assert_eq!(super::routine_folder(&r, &[other.clone()]), None, "a folder Locust does not know is not guessed at");
    assert_eq!(super::routine_folder(&serde_json::json!({}), &[here]), None, "a routine that names none says none");
}

// ---- routines.test.ts, "how a routine reads", "what a card says about a schedule" and Approve each ----------------

#[test]
fn says_which_step_is_running() {
    assert_eq!(super::step_label(2, 3), "routine · step 2 of 3");
}

#[test]
fn says_nothing_for_a_routine_that_only_runs_when_pressed() {
    let base = serde_json::json!({"createdAt": at(2026, 9, 4, 9, 0).to_rfc3339()});
    assert_eq!(schedule::summary(&base, at(2026, 9, 5, 8, 0)), None);
}

#[test]
fn names_the_rule_and_the_next_run_in_local_clock_words_today_tomorrow_a_weekday_or_due_now() {
    let now = at(2026, 9, 5, 8, 0);
    let with = |schedule: Value, last: Option<chrono::DateTime<Local>>| {
        let mut r = serde_json::json!({"createdAt": at(2026, 9, 4, 9, 0).to_rfc3339(), "schedule": schedule});
        if let Some(l) = last { r["lastRunAt"] = serde_json::json!(l.to_rfc3339()); }
        schedule::summary(&r, now)
    };
    assert_eq!(with(serde_json::json!({"kind": "daily", "at": "09:30"}), None).as_deref(), Some("daily at 9:30 AM · next 9:30 AM"));
    assert_eq!(with(serde_json::json!({"kind": "daily", "at": "07:00"}), Some(at(2026, 9, 5, 7, 1))).as_deref(), Some("daily at 7:00 AM · next tomorrow 7:00 AM"));
    assert_eq!(with(serde_json::json!({"kind": "every", "hours": 4}), Some(at(2026, 9, 5, 6, 0))).as_deref(), Some("every 4 hours · next 10:00 AM"));
    assert_eq!(with(serde_json::json!({"kind": "every", "hours": 168}), Some(at(2026, 9, 5, 6, 0))).as_deref(), Some("every 168 hours · next Sat 6:00 AM"));
    assert_eq!(with(serde_json::json!({"kind": "every", "hours": 1}), None).as_deref(), Some("every hour · due now"));
}

#[test]
fn says_it_waits_for_you_when_it_fires_unattended() {
    let r = serde_json::json!({"route": {"runtime": "codex", "model": "account-default", "mode": "approve-each"}, "schedule": {"kind": "daily", "at": "07:00"}});
    assert_eq!(super::waits_for_you(&r), Some("Runs in Approve each: fired while you are away, it waits for you on its first card. Ask or Accept edits runs through."));
}

#[test]
fn says_nothing_for_the_other_modes_or_for_a_routine_that_only_runs_when_pressed() {
    let r = |mode: &str, schedule: Value| serde_json::json!({"route": {"runtime": "codex", "model": "account-default", "mode": mode}, "schedule": schedule});
    assert_eq!(super::waits_for_you(&r("ask", serde_json::json!({"kind": "daily", "at": "07:00"}))), None);
    assert_eq!(super::waits_for_you(&r("accept-edits", serde_json::json!({"kind": "every", "hours": 2}))), None);
    assert_eq!(super::waits_for_you(&r("auto", serde_json::json!({"kind": "daily", "at": "07:00"}))), None);
    assert_eq!(super::waits_for_you(&r("approve-each", Value::Null)), None);
    let mut none = r("approve-each", Value::Null);
    none.as_object_mut().unwrap().remove("schedule");
    assert_eq!(super::waits_for_you(&none), None);
}

// routine-store.ts validLearnedFrom: a routine saved from a conversation keeps where it came from.
#[test]
fn keeps_the_turns_a_routine_was_learned_from_and_refuses_ids_that_are_not_ids() {
    let (root, store) = fixture();
    assert_eq!(made(&store, json!({"learnedFrom": ["mission_a", "mission_b"]})).unwrap()["learnedFrom"], json!(["mission_a", "mission_b"]));
    assert_eq!(made(&store, json!({})).unwrap()["learnedFrom"], json!([]));
    assert_eq!(made(&store, json!({"learnedFrom": null})).unwrap()["learnedFrom"], json!([]));
    assert_eq!(made(&store, json!({"learnedFrom": ["../x"]})).unwrap_err(), "Routine provenance is invalid");
    assert_eq!(made(&store, json!({"learnedFrom": "mission_a"})).unwrap_err(), "Routine provenance is invalid");
    let many: Vec<String> = (0..65).map(|i| format!("mission_{i}")).collect();
    assert_eq!(made(&store, json!({"learnedFrom": many})).unwrap_err(), "Routine provenance is invalid");
    let enough: Vec<String> = (0..64).map(|i| format!("mission_{i}")).collect();
    assert_eq!(made(&store, json!({"learnedFrom": enough})).unwrap()["learnedFrom"].as_array().unwrap().len(), 64);
    std::fs::remove_dir_all(root).unwrap();
}
#[path = "a_daily_routine_keeps_its_time_tests.rs"]
mod a_daily_routine_keeps_its_time_tests;
#[path = "a_routine_time_passed_while_it_ran_tests.rs"]
mod a_routine_time_passed_while_it_ran_tests;
#[path = "a_routine_due_while_closed_tests.rs"]
mod a_routine_due_while_closed_tests;
#[path = "a_routine_at_the_monthly_limit_tests.rs"]
mod a_routine_at_the_monthly_limit_tests;
#[path = "a_routine_step_on_a_held_session_tests.rs"]
mod a_routine_step_on_a_held_session_tests;

// apps/desktop/src/renderer/src/routines.test.ts:141–145; routines.ts:185.
// case: says how many steps and whether it has ever run
#[test]
fn a_routine_summary_reports_step_count_and_zero_one_or_many_runs() {
    for (steps, runs, expected) in [
        (vec!["a"], 0, "1 step · not run yet"),
        (vec!["a", "b"], 1, "2 steps · run 1 time"),
        (vec!["a", "b"], 4, "2 steps · run 4 times"),
    ] {
        assert_eq!(super::run_summary(&serde_json::json!({"steps":steps,"runs":runs})), expected,
            "a routine describes actual steps and run counts");
    }
}

#[test]
fn job200_edit_can_clear_last_input_by_null_or_empty_list_and_checks_new_placeholders() {
    // routine-store.ts:461–479: omitted keeps declarations, null/[] remove, only longstanding
    // markers in routines which never had inputs may stay undeclared.
    let (root, store) = fixture();
    for clear in [Value::Null, json!([])] {
        save(&store, json!({"name":"Read","teammateId":"codec","steps":["Read {{topic}}"],"inputs":[
            {"key":"topic","label":"Topic","kind":"text","required":false}
        ]})).unwrap();
        let row = list(&store).unwrap()["routines"][0].clone();
        let id = row["routineId"].clone();
        assert!(save(&store, json!({"routineId":id,"name":"Read","steps":["Read {{topic}}"],"inputs":clear})).unwrap_err().contains("not declared"));
        save(&store, json!({"routineId":id,"name":"Read","steps":["Read"]})).unwrap();
        assert_eq!(list(&store).unwrap()["routines"][0]["inputs"], row["inputs"]);
        save(&store, json!({"routineId":id,"name":"Read","steps":["Read"],"inputs":clear})).unwrap();
        let kept = list(&store).unwrap()["routines"][0].clone();
        assert!(kept.get("inputs").is_none(), "clearing inputs must remove their stored declaration");
        assert!(serde_json::from_slice::<Value>(&std::fs::read(store.root().join("routines.json")).unwrap()).unwrap()["routines"][0].get("inputs").is_none(), "not merely hidden on read");
        assert!(save(&store, json!({"routineId":id,"name":"Read","steps":["Read {{new}}"]})).unwrap_err().contains("not declared"));
        remove(&store, id.as_str().unwrap()).unwrap();
    }
    let old = json!({"routineId":"rt_legacy","name":"Read","teammateId":"codec",
        "steps":["Read {{literal}}"],"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"},
        "createdAt":"2026-09-05T00:00:00.000Z","runs":0,"learnedFrom":[]});
    store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[old]})).unwrap();
    save(&store, json!({"routineId":"rt_legacy","name":"New name","steps":["Read {{literal}}"],"inputs":[]})).unwrap();
    assert!(save(&store, json!({"routineId":"rt_legacy","name":"New name","steps":["Read {{literal}} {{new}}"]})).unwrap_err().contains("{{new}}"));
    std::fs::remove_dir_all(root).unwrap();
}

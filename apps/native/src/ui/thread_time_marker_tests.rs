//! Mounted timestamp evidence; the long scene loads the shared tape through ledger::Session.
use super::*;
use chrono::{TimeZone, Local};

fn mounted(mut s: State) -> rune::Runtime<State> {
    s.layout_pref = "wide".into();
    let mut rt = rune::Runtime::with_text(
        s, crate::view, (1219.0, 1200.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn fixture() -> State {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    s
}

fn word(rt: &rune::Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("missing {words:?}"))
}

const SHOWN: &str = "2026-12-18T15:03:00.000Z";

fn start_words(day: chrono::NaiveDateTime) -> String {
    format!("Started {}", locust_core::time_marker::started_label(SHOWN, day).unwrap())
}

// App.tsx:10720–10724, Thread.tsx:1688–1702, missionView.ts:905–919 at 3f8b2e0b2.
#[test]
fn the_reopened_turn_supplies_the_started_marker_above_the_first_bubble() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let day = chrono::DateTime::parse_from_rfc3339("2026-12-18T15:04:00.000Z").unwrap()
        .with_timezone(&Local).naive_local();
    let rt = mounted(fixture());
    let label = word(&rt, &start_words(day));
    let first_prompt = word(&rt, "Read the release checklist.");
    assert!(label.rect[1] + label.rect[3] <= first_prompt.rect[1]);
    assert_eq!(label.text_color, Some(crate::look::tokens(true).color("text-secondary")));
}

// App.tsx:10720–10724 leaves startedAt undefined for a run this window sent.
#[test]
fn a_run_sent_here_has_no_started_marker_even_with_a_timestamp() {
    let mut s = fixture();
    assert!(s.ledger.as_ref().unwrap().snapshot.started_label.is_some());
    s.ledger_restored = false;
    let rt = mounted(s);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("mission-started")));
}

// missionView.ts:905–919 labels yesterday with its date; a settled thread can age without a ledger reread.
#[test]
fn the_reopened_marker_keeps_its_own_turn_when_the_local_day_changes() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = fixture();
    let start = chrono::DateTime::parse_from_rfc3339(SHOWN).unwrap().with_timezone(&Local);
    let tomorrow = start.date_naive().succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap();
    let tomorrow = Local.from_local_datetime(&tomorrow).earliest().unwrap();
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.started_label_minute = tomorrow.timestamp().div_euclid(60) - 1;
    pane.due = f64::INFINITY;
    let previous = crate::LABEL_WALL_BASE.with(|base| base.replace(Some(tomorrow.timestamp() as f64)));
    crate::ledger_tick(&mut s, 0.0, &mut Tx::default());
    crate::LABEL_WALL_BASE.with(|base| base.set(previous));
    assert!(!s.ledger_job.is_pending());
    let rt = mounted(s);
    word(&rt, &start_words(tomorrow.naive_local()));
}

// missionView.ts:1017–1039 and Thread.tsx:1723–1734,1761–1763:
// below two minutes there is no break, exactly two earns one, and another day names its date.
#[test]
fn the_gap_rule_marks_two_minutes_and_names_the_other_day_above_its_prompt() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let iso = |d,h,m,sec| Local.with_ymd_and_hms(2026, 12, d, h, m, sec).single().unwrap().to_rfc3339();
    let mut s = fixture();
    let timings = &mut s.ledger.as_mut().unwrap().snapshot.timings;
    let spans = [
        (iso(17,22,0,0), iso(17,22,5,0)),
        (iso(17,22,6,59), iso(17,23,58,0)),
        (iso(18,0,0,0), iso(18,0,10,0)),
        (iso(18,0,15,0), iso(18,0,16,0)),
    ];
    for (t, (start, end)) in timings.iter_mut().zip(spans) {
        t.first_at = Some(start);
        t.last_at = Some(end);
    }
    let rt = mounted(s);
    let label = "Dec 18 · 12:00 AM · 2h in · waited 2 min";
    assert!(word(&rt, label).rect[1] < word(&rt, "Wait for the check to finish.").rect[1]);
    assert!(word(&rt, "Dec 18 · 12:15 AM · 2h 15m in · waited 5 min").rect[1] < word(&rt, "What should I do next?").rect[1]);
    assert_eq!(rt.elements().iter().filter(|e| e.role == "separator" &&
        e.label.as_deref().is_some_and(|s| s.ends_with("minutes in"))).count(), 2);
}

// Thread.tsx:682–688 and missionView.ts:1814–1817,4147–4162:
// the foot is only for turns with activity, and measures that turn's events, not the quiet between turns.
#[test]
fn each_finished_turn_and_the_stopped_turn_keep_their_own_elapsed_time() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let rt = mounted(fixture());
    assert_eq!(rt.elements().iter().filter(|e| e.text.as_deref() == Some("20s")).count(), 1,
        "the two reply-only turns have no turn foot");
    let duration = word(&rt, "20s").rect[1];
    assert!(duration > word(&rt, "Check the workspace.").rect[1]);
    let stopped = word(&rt, "stopped at 20s");
    assert!(duration < stopped.rect[1]);
    assert!(stopped.rect[1] > word(&rt, "Wait for the check to finish.").rect[1]);
    assert!(stopped.rect[1] < word(&rt, "What should I do next?").rect[1]);
}

// missionView.ts:5319–5343,1017–1036: a mid-turn switch is still one turn.
// TimeMarker belongs over that turn's prompt, not after the handoff seam.
#[test]
fn a_mid_turn_handoff_does_not_create_another_gap_marker() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = fixture();
    let pane = s.ledger.as_mut().unwrap();
    let snap = &mut pane.snapshot;
    let seam = snap.timings[1].before_item;
    pane.items.insert(seam, ledger::Item::Handoff {
        from: Box::new(snap.turn_metas[0].clone()), to: Box::new(snap.turn_metas[1].clone()),
    });
    // A transfer seven minutes later is internal to the first visible turn.
    // The next prompt starts five minutes after that same transfer finishes.
    for (i, timing) in snap.timings.iter_mut().enumerate().skip(1) {
        timing.before_item += 1;
        for at in [&mut timing.first_at, &mut timing.last_at] {
            *at = at.as_deref().map(|at| {
                let old = chrono::DateTime::parse_from_rfc3339(at).unwrap();
                (old + chrono::Duration::minutes(if i == 1 { 7 } else { 12 })).to_rfc3339()
            });
        }
    }
    snap.items.clone_from(&pane.items);
    let rt = mounted(s);
    let markers = rt.elements().into_iter().filter_map(|e| e.text.filter(|t| t.contains(" · waited "))).collect::<Vec<_>>();
    assert_eq!(markers.len(), 1, "{markers:?}");
    assert!(markers[0].ends_with(" · 6 min in · waited 5 min"), "{markers:?}");
}

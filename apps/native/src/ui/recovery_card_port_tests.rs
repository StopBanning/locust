use super::*;
use rune::{App, AppSpec, Env, Runtime};

const NOTE: &str = "One action started and never reported an outcome, so whether it took effect is unknown.";

fn state() -> State {
    let mut s = State::default();
    crate::scenes::recovery_scene(&mut s);
    s.engine = Some(Kind::Native);
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = format!("resume_card_fixture_{}", locust_core::invariants::unique_nanos());
    pane.snapshot.running = false;
    pane.snapshot.recovery = Some(Offer::Resume { epoch: 3, note: NOTE.into(), unverified: vec!["npm publish".into()] });
    pane.snapshot.turn_metas.push(ledger::Metadata {
        mission_id: pane.snapshot.tip.clone(),
        runtime: "codex".into(),
        ..Default::default()
    });
    s
}

fn card_only(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().padding(20.0).fill(Palette::new(true).bg)
        .children(card(s, &Palette::new(true)))
}

fn render(s: State, view: fn(&State, &mut Cx<State>) -> El, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    for _ in 0..40 {
        rt.frame(0.05);
    }
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn near(observed: f32, expected: f32) {
    assert!((observed - expected).abs() < 0.5, "observed {observed}, expected {expected}");
}

// ResumeCard.tsx:51–57, shell.css:1610–1639,9461–9465; tokens.css:575–585.
// No Electron window test pins the outline, insets and header geometry.
#[test]
fn the_resume_offer_has_an_outline_and_checkpoint_on_the_title_line() {
    let rt = render(state(), crate::view, (1100.0, 780.0));
    let l = Look::new(true);
    let card = item(&rt, "resume-card");
    assert_eq!(card.role, "group");
    assert_eq!(card.label.as_deref(), Some("Resume where it stopped"));
    near(card.radius, 10.0);
    near(card.border_width, 1.0);
    assert_eq!(card.border, l.c("border-card"));
    assert_eq!(card.fill.a, 0.0);
    let head = item(&rt, "resume-head").rect;
    let title = item(&rt, "resume-title").rect;
    let icon = item(&rt, "resume-title-icon").rect;
    let checkpoint = item(&rt, "resume-checkpoint");
    let note = item(&rt, "resume-note");
    near(head[0] - card.rect[0], 13.0);
    near(head[1] - card.rect[1], 13.0);
    near(icon[2], 13.0);
    assert_eq!(checkpoint.text.as_deref(), Some("time not recorded · checkpoint 3"));
    assert_eq!(checkpoint.text_color, Some(l.c("text-muted")));
    assert!(checkpoint.rect[0] > title[0] + title[2]);
    near(checkpoint.rect[0] + checkpoint.rect[2], head[0] + head[2]);
    near(note.rect[1] - head[1] - head[3], 8.0);
    assert_eq!(note.text.as_deref(), Some(NOTE));
    assert_eq!(note.text_color, Some(l.c("text-secondary")));
}

// ResumeCard.tsx:55–57 reads createdAt from resume.ts:113–120, not the mission's start.
#[test]
fn the_window_names_the_latest_checkpoints_local_time_from_the_ledger() {
    use chrono::TimeZone;
    use serde_json::json;

    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let temp = Temp(std::env::temp_dir().join(format!("locust-resume-label-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir(&temp.0).unwrap();
    let id = "resume_label_fixture";
    let now = chrono::Local.with_ymd_and_hms(2026, 9, 5, 16, 0, 0).single().unwrap().with_timezone(&chrono::Utc);
    let date = |hour| chrono::Local.with_ymd_and_hms(2026, 9, 5, hour, 41, 0).single().unwrap().to_rfc3339();
    for (latest_at, expected) in [
        (Some(date(14)), "2:41 PM · checkpoint 3"),
        (None, "time not recorded · checkpoint 3"),
    ] {
        let checkpoint = |epoch: u64, at: Option<String>| {
            let mut point = json!({"epoch": epoch, "reason": "shutdown", "resumeSafety": "safe",
                "safetyReason": "Every recorded action reported an outcome and the ledger was read to its end.",
                "unsettledActions": []});
            if let Some(at) = at {
                point["createdAt"] = json!(at);
            }
            json!({"schemaVersion": 27, "recordType": "mission.checkpoint", "checkpoint": point})
        };
        let records = [
            json!({"schemaVersion": 27, "recordType": "mission.created",
                "metadata": {"missionId": id, "prompt": "Check the notes", "runtime": "codex", "createdAt": date(12)}}),
            checkpoint(1, Some(date(13))),
            json!({"schemaVersion": 27, "recordType": "mission.event",
                "event": {"sequence": 1, "occurredAt": date(14), "type": "run.cancelled", "payload": {}}}),
            checkpoint(3, latest_at),
        ];
        let jsonl = records.iter().map(|r| format!("{r}\n")).collect::<String>();
        std::fs::write(temp.0.join(format!("{id}.jsonl")), jsonl).unwrap();
        let mut session = ledger::Session::new(temp.0.clone(), id.into())
            .with_headless_replay(Some(now), false);
        let mut s = state();
        s.ledger.as_mut().unwrap().snapshot = session.poll().unwrap();
        let rt = render(s, card_only, (800.0, 600.0));
        assert_eq!(item(&rt, "resume-checkpoint").text.as_deref(), Some(expected));
    }
}

// The existing core test covers the case at resume.test.ts:46–63. This measures
// its visible consequence in ResumeCard.tsx:64–80 and shell.css:1643–1662.
#[test]
fn uncertain_actions_are_named_in_a_muted_list_before_resume_anyway() {
    let rt = render(state(), card_only, (800.0, 600.0));
    let l = Look::new(true);
    let note = item(&rt, "resume-note");
    let bullet = item(&rt, "resume-bullet-0");
    let name = item(&rt, "resume-unverified-name-0");
    let button = item(&rt, "resume-from-checkpoint");
    let button_label = item(&rt, "resume-action-label");
    let icon = item(&rt, "resume-action-icon");
    let caution = item(&rt, "resume-caution");
    near(name.rect[0] - note.rect[0], 16.0);
    assert!(bullet.rect[0] < name.rect[0]);
    assert_eq!(bullet.text.as_deref(), Some("•"));
    assert_eq!(name.text.as_deref(), Some("npm publish"));
    assert_eq!(name.text_color, Some(l.c("text-muted")));
    assert!(note.rect[1] < name.rect[1] && name.rect[1] < button.rect[1]);
    near(button.rect[3], 30.0);
    near(icon.rect[2], 13.0);
    near(button_label.rect[0] - icon.rect[0] - icon.rect[2], 7.0);
    assert_eq!(button.label.as_deref(), Some("Resume anyway"));
    near(caution.rect[0] - button.rect[0] - button.rect[2], 8.0);
    assert_eq!(caution.text.as_deref(),
        Some("Check those first — the next run is told to verify them before building on them."));
}

// ResumeCard.tsx:36–45, shell.css:1898–1911,18229–18243. This is an
// informational refusal, not a prompt; resume.test.ts has the separate core cases.
#[test]
fn an_untrustworthy_record_has_a_standing_note_and_no_resume_or_discard() {
    let mut s = state();
    s.ledger.as_mut().unwrap().snapshot.recovery = Some(Offer::Refused("The ledger stopped short.".into()));
    let rt = render(s, card_only, (800.0, 600.0));
    let standing = item(&rt, "resume-standing");
    let bar = item(&rt, "resume-standing-rule");
    let title = item(&rt, "resume-standing-title");
    let l = Look::new(true);
    assert_eq!(standing.label.as_deref(), Some("This cannot be resumed"));
    assert_eq!(standing.fill.a, 0.0);
    near(standing.border_width, 0.0);
    near(bar.rect[2], 2.0);
    near(bar.rect[3], standing.rect[3]);
    near(title.rect[0] - bar.rect[0], 22.0);
    assert_eq!(bar.fill, l.c("border-card"));
    assert_eq!(title.text.as_deref(), Some("Cannot be resumed from here"));
    assert_eq!(title.text_color, Some(l.c("text-secondary")));
    assert_eq!(item(&rt, "resume-standing-note").text.as_deref(), Some("The ledger stopped short."));
    assert!(!rt.elements().iter().any(|e| e.role == "button"));
}

// ResumeCard.tsx:83–86 and shell.css:1665–1669 distinguish a press failure
// from the standing note. The mission scoping has its own pre-existing test.
#[test]
fn the_hosts_resume_failure_is_red_and_below_the_controls() {
    let mut s = state();
    let mission = s.ledger.as_ref().unwrap().snapshot.tip.clone();
    let refusal = Arc::new(OnceLock::new());
    refusal.set("The ledger stopped short.".into()).unwrap();
    s.turn_undo.resume_attempt = Some(Attempt { mission, refusal });
    let rt = render(s, card_only, (800.0, 600.0));
    let alert = item(&rt, "resume-refusal");
    assert_eq!(alert.role, "alert");
    assert_eq!(alert.text.as_deref(), Some("Not resumed: The ledger stopped short."));
    assert_eq!(alert.text_color, Some(Look::new(true).c("red-text")));
    assert!(alert.rect[1] > item(&rt, "resume-from-checkpoint").rect[1]);
}

// The full restore test uses the fake server; this tests only synchronous window dispatch.
// The unique, unrecorded mission cannot get past native::carry_with's ledger lookup.
#[test]
fn resume_press_records_the_displayed_turn_and_starts_one_flight() {
    let s = state();
    let pane = s.ledger.as_ref().unwrap();
    let mission = pane.snapshot.tip.clone();
    let teammate = pane.header.id.clone();
    let conversation = pane.conversation.conversation_id.clone();
    let mut rt = render(s, crate::view, (1100.0, 780.0));
    let (x, y) = rt.find("resume-from-checkpoint").expect("the window paints the resume button");
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.path().contains("resume-from-checkpoint")));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let flight = rt.state.flight.as_ref().expect("the painted button started no flight");
    assert_eq!(flight.after_tip.as_deref(), Some(mission.as_str()));
    assert_eq!(flight.teammate_id, teammate);
    assert_eq!(flight.conversation_id, conversation);
    assert!(
        rt.state.sending.is_pending() || rt.state.sending.take().is_some(),
        "the resume request was never queued"
    );
    assert_eq!(rt.state.turn_undo.resume_attempt.as_ref().unwrap().mission, mission);
}

fn assert_stale_press_ignored(change: impl FnOnce(&mut State)) {
    let mut rt = render(state(), crate::view, (1100.0, 780.0));
    let (x, y) = rt.find("resume-from-checkpoint").expect("the last frame painted a resume button");
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.path().contains("resume-from-checkpoint")));
    change(&mut rt.state);
    // Queue the click before any redraw. The frame drains input on the old handler first.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.flight.is_none(), "an old button started a flight");
    assert!(!rt.state.sending.is_pending(), "an old button queued a send");
    assert!(rt.state.turn_undo.resume_attempt.is_none(), "an old button recorded an attempt");
}

#[test]
fn a_press_cannot_resume_a_different_checkpoint_of_the_same_run() {
    assert_stale_press_ignored(|s| {
        s.ledger.as_mut().unwrap().snapshot.recovery =
            Some(Offer::Resume { epoch: 4, note: NOTE.into(), unverified: vec!["npm publish".into()] });
    });
}

#[test]
fn a_press_cannot_bypass_a_newly_unknown_action_at_the_same_checkpoint() {
    assert_stale_press_ignored(|s| {
        s.ledger.as_mut().unwrap().snapshot.recovery =
            Some(Offer::Resume { epoch: 3, note: NOTE.into(), unverified: vec!["upload report".into()] });
    });
}

#[test]
fn a_press_cannot_resume_after_switching_conversations_or_opening_home() {
    assert_stale_press_ignored(|s| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("another_conversation".into());
    });
    assert_stale_press_ignored(|s| crate::pages::show(s, crate::pages::Page::Home));
}

#[test]
fn a_press_cannot_duplicate_a_run_the_ledger_has_started() {
    assert_stale_press_ignored(|s| s.ledger.as_mut().unwrap().snapshot.running = true);
}

#[test]
fn a_press_cannot_resume_on_a_replaced_runtime() {
    assert_stale_press_ignored(|s| {
        let pane = s.ledger.as_mut().unwrap();
        for recorded in &mut pane.snapshot.turn_metas {
            if recorded.mission_id == pane.snapshot.tip {
                recorded.runtime = "claude".into();
            }
        }
    });
}

// The answer may land while the old actionable card is still drawn.
#[test]
fn job229_resume_a_stale_press_cannot_repeat_an_unconfirmed_request() {
    assert_stale_press_ignored(|s| {
        let mission=s.ledger.as_ref().unwrap().snapshot.tip.clone();
        locust_core::invariants::lock(&s.turn_undo.resume_unknown).insert(mission);
    });
}

// Only opted into by a selected test process: no app setup, fake engine or poll.
#[test]
fn render_resume_card_for_parity() {
    let Some(dir) = std::env::var_os("JOB56_RENDER_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let out = dir.join("resume.png");
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::families_for("geist"),
        ..AppSpec::new("Resume card parity", (800.0, 600.0), state, card_only)
    });
    let args = ["--scale", "1", "--at", "1", "--snap", out.to_str().unwrap(), "--crop", "resume-card"];
    rune::tooling::headless(crate::main_window_look(app), rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
    assert!(out.is_file());
}

// case: Thread.tsx:2185; ResumeCard.tsx:50–75 — the existing offer stays drawn during a flight, but cannot dispatch.
#[test]
fn a_resume_offer_stays_visible_but_is_disabled_during_a_flight() {
    let mut s = state();
    let pane = s.ledger.as_ref().unwrap();
    s.flight = Some(Flight {
        teammate_id: pane.header.id.clone(),
        conversation_id: pane.conversation.conversation_id.clone(),
        header: Some(pane.header.clone()),
        after_tip: Some(pane.snapshot.tip.clone()),
        message: None,
    });
    let mut rt = render(s, card_only, (800.0, 600.0));
    assert_eq!(item(&rt, "resume-card").label.as_deref(), Some("Resume where it stopped"));
    let control = item(&rt, "resume-from-checkpoint");
    assert_eq!(control.label.as_deref(), Some("Resume anyway"));
    assert!(!control.focusable, "Resume is disabled during the flight");
    let (x, y) = rt.find("resume-from-checkpoint").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.turn_undo.resume_attempt.is_none(), "the disabled press cannot resume");
    assert!(!rt.state.sending.is_pending(), "no send started");
}

// case: ResumeCard.tsx:31–46 — offer known to be unworkable dispatches no control and uses the named standing group.
#[test]
fn unsupported_resume_is_a_standing_group_not_a_partial_actionable_card() {
    for missing_engine in [true, false] {
        let mut s = state();
        if missing_engine { s.engine = None; }
        else { s.ledger.as_mut().unwrap().snapshot.turn_metas.clear(); }
        let rt = render(s, card_only, (800.0, 600.0));
        assert_eq!(item(&rt, "resume-standing").label.as_deref(), Some("This cannot be resumed"));
        assert_eq!(item(&rt, "resume-standing-title").text.as_deref(), Some("Cannot be resumed from here"));
        assert_eq!(item(&rt, "resume-standing-note").text.as_deref(), Some(NOTE));
        assert!(rt.find("resume-card").is_none() && rt.find("resume-from-checkpoint").is_none());
    }
}

//! A recovered run on the same synthetic wire tape as the Electron reference.
use super::*;
use rune::{Env, Runtime};

fn mounted(id: &str, tape: &str, at: &str, live: bool) -> Vec<rune::ElementInfo> {
    let dir = std::env::temp_dir().join(format!("locust-job167-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.jsonl")), tape).unwrap();
    let now = chrono::DateTime::parse_from_rfc3339(at).unwrap().to_utc();
    let mut session = ledger::Session::new(dir.clone(), id.to_owned()).with_headless_replay(Some(now), live);
    let recovered = session.poll();
    std::fs::remove_dir_all(dir).unwrap();
    let snapshot = recovered.unwrap();
    assert!(!snapshot.damaged);
    if live {
        assert!(snapshot.running && snapshot.run_end.is_none());
    } else {
        assert!(snapshot.failed && matches!(snapshot.run_end, Some(ledger::RunEnd::Failed { at_limit: true, .. })));
    }
    let mut s = crate::messages::tests_live_state();
    s.flight = None;
    s.own_turn = None;
    s.scene_live_now_ms = Some(now.timestamp_millis());
    s.ledger_restored = !live;
    let pane = s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id = Some(id.into());
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    let mut rt = Runtime::new(s, |s, cx| {
        crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(cx.system_dark()), s)
    }, (1219.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

// Electron Thread.tsx:548–564,668–688; missionView.ts:3830–3836,4141–4166;
// ActivityCard.tsx:950–1013 and shell.css:2127–2140,2352–2359. Before the
// recorded reset (15:00) the limit is current: Colin's amber card with Carry on
// inside (166954d27). After it, Electron's historical record, in this order.
#[test]
fn an_antigravity_limit_lands_above_the_edited_card_and_its_turn_foot() {
    let tape = include_str!("../../tests/fixtures/job167/mission_agy_limit.jsonl");
    let current = mounted("mission_agy_limit", tape, "2026-12-19T14:00:20Z", false);
    assert!(current.iter().any(|e| e.key.as_deref() == Some("limit-said")
        && e.text.as_deref().is_some_and(|t| t.starts_with("Antigravity reached its"))), "Colin's amber card before the reset");
    assert!(!current.iter().any(|e| e.text.as_deref() == Some("Usage limit reached")));
    let els = mounted("mission_agy_limit", tape, "2026-12-19T15:00:00Z", false);
    let locate = |words: &str| els.iter().position(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("missing {words:?}"));
    let limit = locate("Usage limit reached");
    let limit_tag = locate("Quota-exhausted");
    assert!(limit < limit_tag);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(els[limit_tag].text_color, Some(l.c("red-text")), "shell.css:1943–1946,26164–26175");
    let card = els.iter().find(|e| e.border == l.c("red-border") && e.border_width == 1.0).unwrap();
    assert_eq!(card.fill, l.c("red-tint"));
    assert_eq!(card.radius, l.t.px("radius-card"));
    assert!(els.iter().all(|e| !e.text.as_deref().is_some_and(|x| x.starts_with("Antigravity reached its"))));
    let fold = els.iter().position(|e| e.key.as_deref().is_some_and(|k| k.starts_with("fold-words/") && e.text.as_deref() == Some("Edited 2 files"))).unwrap();
    let edited = els.iter().position(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/files-title"))).unwrap_or_else(|| {
        els.iter().enumerate().skip(fold + 1).find(|(_,e)| e.text.as_deref() == Some("Edited 2 files")).unwrap().0
    });
    let edit = locate("main.ts");
    let absent = locate("Antigravity did not report the change");
    let foot = els.iter().position(|e| e.key.as_deref().is_some_and(|k| k.contains("/trace/"))).unwrap();
    assert!(limit < fold && fold < edited && edited < edit && edit < absent && absent < foot,
        "limit {limit}, steps {fold}, file card {edited}, named file {edit}, unreported {absent}, footer {foot}");
    let offer = els.iter().position(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Antigravity ran out of its plan."))).unwrap();
    let durable = locate("DURABLE RECEIPT");
    assert!(foot < offer && offer < durable, "Thread.tsx:2120–2132,2187: the carry-on offer follows the foot, before the durable receipt");
    let sty = type_::SIDEBAR_MONO_CAPTION;
    assert!((els[absent].rect[3] - sty.size * type_::LEADING).abs() < 0.08, "the result uses .lc-filerow's mono caption");
}

// Electron App.tsx:3166–3174 releases the current limit after the reset;
// Thread.tsx:548–564 still shows the historical event.
#[test]
fn the_expired_codex_limit_no_longer_draws_an_amber_current_offer() {
    let tape = include_str!("../../tests/fixtures/job167/mission_codex_reset.jsonl");
    let before = mounted("mission_codex_reset", tape, "2026-12-19T14:00:59Z", false);
    assert!(before.iter().any(|e| e.key.as_deref() == Some("limit-said")));
    assert!(!before.iter().any(|e| e.text.as_deref() == Some("Usage limit reached")));
    let after = mounted("mission_codex_reset", tape, "2026-12-19T14:01:00Z", false);
    assert!(after.iter().all(|e| e.key.as_deref() != Some("limit-said")), "the current amber offer expires at the recorded reset");
    let ordered = |words: &str| after.iter().position(|e| e.text.as_deref() == Some(words)).unwrap();
    let limit = ordered("Usage limit reached");
    let commands = ordered("Listed a folder");
    assert!(limit < commands && commands < ordered("DURABLE RECEIPT"), "Thread.tsx:548–564,2120–2132,2187: keep the record in event order");
    assert!(after.iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Codex CLI ran out of its plan."))), "a reset does not take away the repair action");
}

// Electron missionView.ts:4250–4298 and Thread.tsx:527–544 put the
// current tool and its clock after the held step group, not in its label.
#[test]
fn the_codex_command_after_a_finished_group_has_its_own_live_line_and_clock() {
    let tape = include_str!("../../tests/fixtures/job167/mission_codex_live.jsonl");
    let els = mounted("mission_codex_live", tape, "2026-12-19T14:00:20Z", true);
    let fold = els.iter().position(|e| e.key.as_ref().is_some_and(|k| k.starts_with("fold-words/"))).unwrap();
    let line = els.iter().position(|e| e.key.as_deref() == Some("live-step-label")
        && e.help.as_deref().is_some_and(|h| h.contains("cargo check"))).unwrap();
    let clock = els.iter().position(|e| e.key.as_deref() == Some("live-step-time")
        && e.text.as_deref().is_some_and(|t| t.ends_with("20s"))).unwrap();
    assert!(fold < line && line < clock);
}

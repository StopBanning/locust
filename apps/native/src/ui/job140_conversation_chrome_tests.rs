//! Reopen a stopped run and show a fresh decision before the sidebar history refresh.
use super::*;
use serde_json::{Value, json};

const THREAD: &str = include_str!("../../../desktop/src/renderer/src/components/Thread.tsx");
const SIDEBAR: &str = include_str!("../../../desktop/src/renderer/src/components/Sidebar.tsx");
const STATUS: &str = include_str!("../../../desktop/src/renderer/src/status.ts");
const APP: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const BOT: &str = include_str!("../../../desktop/src/renderer/src/components/TeammateBot.tsx");
const ASK: &str = "<locust-ask>\nWhich file is right?\n- Keep notes.md\n- Keep NOTES.txt\n</locust-ask>";
const AT: &str = "2026-12-04T16:00:00.000Z";
const TIP: &str = "mission_140";

fn quoted_after<'a>(source: &'a str, after: &str, quote: char) -> &'a str {
    source.split_once(after).unwrap().1.split_once(quote).unwrap().1.split(quote).next().unwrap()
}

fn snapshot(ask: bool) -> ledger::Snapshot {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let dir = Dir(std::env::temp_dir().join(format!("locust-job140-{}-{}", std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&dir.0).unwrap();
    let mut lines = vec![json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
        "missionId":TIP,"prompt":"Look at both files","runtime":"claude","model":"sonnet",
        "cliVersion":"2.1.322","createdAt":AT
    }})];
    let mut events: Vec<(&str, Value)> = vec![
        ("message.delta", json!({"itemId":"answer","operation":"append","text":if ask { ASK } else { "I looked at the first file." },"final":true})),
    ];
    events.push((if ask { "run.completed" } else { "run.cancelled" }, json!({})));
    for (i, (kind, payload)) in events.into_iter().enumerate() {
        lines.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{
            "id":format!("e{i}"),"sequence":i + 1,"occurredAt":AT,"sourceAdapter":"claude","type":kind,"payload":payload
        }}));
    }
    std::fs::write(dir.0.join(format!("{TIP}.jsonl")), lines.into_iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    ledger::Session::new(dir.0.clone(), TIP.into()).poll().expect("window's normal ledger projection")
}

fn state(ask: bool, restored: bool, listed_tip: bool) -> State {
    let snap = snapshot(ask);
    let owner = Teammate { id: "wren".into(), name: "Wren".into(), role: "Coder".into(), runtime: Some("claude".into()),
        model: Some("sonnet".into()), account: None, busy: false, runs_in: "local".into(), folder: None };
    let mut s = State::default();
    s.teammates.push(owner.clone());
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    s.ledger = Some(LedgerPane { cold_tip: None, header: owner,
        conversation: Conversation { conversation_id: Some(TIP.into()), turns: vec![] },
        items: snap.items.clone(), snapshot: snap, dir: Default::default(), worker: None,
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0 });
    s.ledger_restored = restored;
    for id in ["other", TIP].into_iter().filter(|id| listed_tip || *id != TIP) {
        s.recent.push(ConversationRow {
            id: id.into(), title: format!("Conversation {id}"), teammate: "Wren".into(),
            started_by: "native".into(), state: "completed".into(), updated: AT.into(),
        });
        s.ledger_summaries.insert(id.into(), ledger::Summary {
            mission_id: id.into(), title: format!("Conversation {id}"), runtime: "claude".into(),
            model: "sonnet".into(), created_at: AT.into(), updated: AT.into(), ..Default::default()
        });
    }
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s
}

fn window(s: State, dark: bool) -> rune::Runtime<State> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = rune::Runtime::with_text(s, crate::view, (1360.0, 1000.0), rune::Env::new(dark, 1.0), fonts);
    for _ in 0..5 { rt.frame(0.05); }
    rt
}

fn el(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key} in the mounted window"))
}

fn has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|el| !el.exiting && el.key.as_deref() == Some(key))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect("visible press");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

// case: Electron main c29efbfd1 Thread.tsx:738–775,789–800,2201–2206; status.ts:495–500; shell.css:1913–1916,1934–1937.
#[test]
fn a_cancelled_record_reopens_with_the_durable_receipt_under_the_stopped_card() {
    let body = THREAD.split_once("function ReceiptCard(").unwrap().1;
    let title = body.split_once("lc-mono lc-rail__meta\">").unwrap().1.split('<').next().unwrap();
    let restored = body.split_once("<span className=\"lc-rail__meta\">").unwrap().1.split('<').next().unwrap();
    let tag = quoted_after(STATUS, "if (phase === 'cancelled') return {", '\'');
    assert_eq!(tag.to_lowercase(), "cancelled");
    let tag = quoted_after(STATUS.split_once("if (phase === 'cancelled') return {").unwrap().1, "tag:", '\'');
    let none = quoted_after(body, "checkpoints.length === 0 ?", '\'');
    let readable = quoted_after(body, "verification ===", '\'');
    let separator = body.split_once("lc-separator\">").unwrap().1.split('<').next().unwrap();
    for dark in [true, false] {
        let live = window(state(false, false, false), dark);
        assert!(!has(&live, "durable-receipt"), "only a reopened record draws this block");
        let mut rt = window(state(false, true, false), dark);
        assert_eq!(el(&rt, "receipt-title").text.as_deref(), Some(title));
        // shell.css:26156–26188 lowers the tag's word, raises its first letter and paints a dot before it.
        let badge = el(&rt, "receipt-tag");
        assert_eq!(tag, "CANCELLED");
        assert_eq!(badge.text.as_deref(), Some("Cancelled"));
        assert_eq!(badge.text_color, Some(crate::look::tokens(dark).color("text-muted")));
        let title_box = el(&rt, "receipt-title").rect;
        let after = badge.rect[0] - (title_box[0] + title_box[2]);
        assert!((after - 15.5).abs() < 1.1, "one space and the dot's 12 px, as Electron: {after}");
        let dot = rt.elements().into_iter().find(|e| !e.exiting && e.rect[2] == 6.0 && e.rect[3] == 6.0
            && (e.rect[0] - (badge.rect[0] - 12.0)).abs() < 0.1 && (e.rect[1] - badge.rect[1]).abs() < 20.0).expect("the tag's dot");
        assert_eq!(dot.fill, crate::look::tokens(dark).color("text-muted"));
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(restored)));
        let line = format!("claude 2.1.322 / sonnet {separator} {none} {separator} {readable}");
        assert_eq!(el(&rt, "receipt-line").text.as_deref(), Some(line.as_str()));
        let card = el(&rt, "durable-receipt");
        // The thread may put its own item key on the card root.
        let elements = rt.elements();
        let head = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("stopped-head")).unwrap();
        let stopped = &elements[head.parent.expect("stopped head is inside its card")];
        assert!(card.rect[1] >= stopped.rect[1] + stopped.rect[3], "receipt sits under the stopped card");
        let rule = CSS.split_once("\n.lc-card.is-amber {").unwrap().1.split('}').next().unwrap();
        let border = rule.split_once("border-color: var(--lc-").unwrap().1.split(')').next().unwrap();
        assert_eq!(card.border, crate::look::tokens(dark).color(border));
        let recess = CSS.split_once("\n.lc-card.is-terminal {").unwrap().1
            .split_once("background: var(--lc-").unwrap().1.split(')').next().unwrap();
        assert_eq!(card.fill, crate::look::tokens(dark).color(recess), "terminal receipt stays recessed");
        assert!(!has(&rt, "receipt-details"), "an exceptional receipt is a block at rest");
        assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Checkpoints")), "the inner rows start folded");
        press(&mut rt, "receipt-summary");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Checkpoints")));
        press(&mut rt, "receipt-summary");
        assert!(has(&rt, "durable-receipt"), "folding it does not replace it with Details");
    }
}

// case: Electron main c29efbfd1 App.tsx:10334–10358.
#[test]
fn the_cancelled_header_names_the_model_and_the_recorded_phase() {
    let phase = quoted_after(STATUS, "if (phase === 'cancelled') return {", '\'').to_lowercase();
    let line = APP.split_once("liveRun.phase === 'completed'").unwrap().1;
    assert!(line.contains("liveRun.phase"));
    let rt = window(state(false, false, true), true);
    let route = el(&rt, "thread-header-route").text.unwrap();
    let model = locust_core::teammate_tooltip::route_model_name_earned("claude", "sonnet", None);
    assert_eq!(route, format!("{model} · {phase}"));
}

// case: Electron main c29efbfd1 Sidebar.tsx:976–984; status.ts:495–500; shell.css .lc-dot and .lc-tone-muted.
#[test]
fn the_selected_cancelled_conversation_has_its_muted_dot_before_history_refresh() {
    let muted = quoted_after(STATUS.split_once("if (phase === 'cancelled') return {").unwrap().1, "tone:", '\'');
    let tone = CSS.split_once(".lc-tone-muted.lc-tone-muted {").unwrap().1.split('}').next().unwrap();
    let ink = tone.split_once("var(--lc-").unwrap().1.split(')').next().unwrap();
    assert_eq!(muted, "muted");
    for listed_tip in [false, true] {
        let rt = window(state(false, false, listed_tip), true);
        let dot = el(&rt, &format!("conversation-dot-{TIP}"));
        assert_eq!(dot.fill, crate::look::tokens(true).color(ink), "a selected stop gets its quiet ink even before the list catches up");
        let title = el(&rt, &format!("conversation-title-{TIP}"));
        assert!(dot.rect[0] < title.rect[0], "the dot is on the leading side");
        assert_eq!(el(&rt, "conversation-dot-other").fill.a, 0.0, "do not mark other conversations");
    }
}

// case: Electron main c29efbfd1 App.tsx:8604–8649,9474; Sidebar.tsx:685,976–984,1033.
#[test]
fn a_decision_the_thread_has_just_shown_moves_only_its_own_sidebar_row() {
    let heading = SIDEBAR.split_once("lc-project__name lc-tone-amber\">").unwrap().1.split('<').next().unwrap();
    let label = SIDEBAR.split_once("lc-conv__age lc-tone-amber\">").unwrap().1.split('<').next().unwrap();
    let mut rt = window(state(true, false, true), true);
    assert!(has(&rt, "decision-option-1"), "a decision is already drawn in the thread");
    let h = el(&rt, "sidebar-needs-you");
    let row = el(&rt, &format!("recent-{TIP}"));
    assert!(h.rect[1] < row.rect[1] && row.rect[1] < el(&rt, "recent-other").rect[1], "{heading} first, then its row, then the rest");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(heading)));
    let tag = el(&rt, &format!("conversation-needs-you-{TIP}"));
    assert_eq!(tag.text.as_deref(), Some(label));
    assert!(!has(&rt, "conversation-needs-you-other"));
    assert_eq!(rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref() == Some(format!("recent-{TIP}").as_str())).count(), 1);
    let amber = CSS.split_once(".lc-tone-amber.lc-tone-amber {").unwrap().1
        .split_once("var(--lc-").unwrap().1.split(')').next().unwrap();
    let ink = crate::look::tokens(true).color(amber);
    assert_eq!(tag.text_color, Some(ink), "tag uses Electron's amber ink");
    assert_eq!(el(&rt, &format!("conversation-needs-you-dot-{TIP}")).fill, ink, "the dot stays amber too");

    rt.update(|s, _| {
        // The ledger has now replaced the old question, but history still holds it.
        s.ledger.as_mut().unwrap().snapshot.tip_decision = Some(None);
        s.ledger_summaries.get_mut(TIP).unwrap().waiting_question = Some("Which file is right?".into());
    });
    rt.frame(0.05);
    assert!(!has(&rt, "decision-option-1"), "the recovered question is no longer open");
    assert!(!has(&rt, "sidebar-needs-you"), "stale history must not keep the Needs you heading");
    assert!(!has(&rt, &format!("conversation-needs-you-{TIP}")), "its old tag is gone too");
    assert!(has(&rt, &format!("recent-{TIP}")), "it returns to the normal list");
}

// case: Electron main c29efbfd1 App.tsx:9149,9405–9419,10236–10259; TeammateBot.tsx:445,521; shell.css .lc-bot__ring.
#[test]
fn the_header_uses_the_waiting_face_for_its_own_decision_only() {
    use crate::look::bot_stage::PresenceDot;
    use locust_core::bot_rig::FaceActivity;
    assert!(BOT.contains("activity === 'waiting' && <span className=\"lc-bot__ring\""));
    let mut rt = window(state(true, false, true), true);
    assert!(has(&rt, "decision-option-1"), "the shown decision exists");
    assert!(has(&rt, "thread-header-face"), "mounted on the real header");
    assert_eq!(rt.state.bot_stage.desired_activity("thread-header-face"), Some(FaceActivity::Waiting));
    assert_eq!(crate::look::faces::drawn_presence("thread-header-face"), Some(Some(PresenceDot::Waiting)));
    assert!(has(&rt, "bot-thread-header-face"), "the waiting rig is drawn");
    let shape = crate::look::faces::drawn_shape("thread-header-face").expect("header rig painted");
    assert!(format!("{shape:?}").starts_with("Shape { ops: [Stroke"), "the existing face draws its waiting ring");
    let mut stopped = state(true, false, true);
    stopped.ledger.as_mut().unwrap().snapshot.run_end = Some(ledger::RunEnd::Cancelled);
    let stopped = window(stopped, true);
    assert!(has(&stopped, "bot-thread-header-face"), "Electron keeps the owner mounted when the run is cancelled");
    assert_eq!(crate::look::faces::drawn_presence("thread-header-face"), Some(None), "a cancelled turn's final text is not a waiting decision");
    assert_ne!(stopped.state.bot_stage.desired_activity("thread-header-face"), Some(FaceActivity::Waiting));
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.tip = "another".into();
        pane.conversation.conversation_id = Some("another".into());
        pane.snapshot.tip_decision = Some(None);
        pane.items.clear();
    });
    rt.frame(0.016);
    assert!(!has(&rt, "decision-option-1"), "a different conversation has no decision");
    assert!(has(&rt, "bot-thread-header-face"), "the next conversation still has its owner's face");
    assert_eq!(crate::look::faces::drawn_presence("thread-header-face"), Some(None), "the old waiting dot is gone");
    assert_ne!(rt.state.bot_stage.desired_activity("thread-header-face"), Some(FaceActivity::Waiting));
}

// case: Electron main c29efbfd1 needsYou.ts:154–160: only a completed turn's decision is an ask. A failed or interrupted
// reply that ends in a question puts nobody under Needs you and gives the header no waiting face.
#[test]
fn a_failed_or_interrupted_turns_question_is_not_waiting() {
    for (failed, interrupted) in [(true, false), (false, true)] {
        let mut s = state(true, false, true);
        let snap = &mut s.ledger.as_mut().unwrap().snapshot;
        snap.failed = failed;
        snap.interrupted = interrupted;
        let rt = window(s, true);
        assert!(has(&rt, "bot-thread-header-face"), "failed {failed} interrupted {interrupted}: the owner is still shown");
        assert_eq!(crate::look::faces::drawn_presence("thread-header-face"), Some(None),
            "failed {failed} interrupted {interrupted}: no waiting dot");
        assert_ne!(rt.state.bot_stage.desired_activity("thread-header-face"),
            Some(locust_core::bot_rig::FaceActivity::Waiting),
            "failed {failed} interrupted {interrupted}: no waiting pose");
        assert!(!has(&rt, "sidebar-needs-you"), "failed {failed} interrupted {interrupted}: no Needs you heading");
        assert!(!has(&rt, &format!("conversation-needs-you-{TIP}")), "failed {failed} interrupted {interrupted}: no tag");
    }
}

// case: Electron main c29efbfd1 Thread.tsx:757–758: only a routine receipt folds to Details, and a cancelled record is never
// routine. Rust also folds a receipt under a usage limit (review change 2); a stopped run that hit the limit still shows its
// whole receipt under the stopped card.
#[test]
fn a_stopped_run_that_hit_the_limit_keeps_its_whole_receipt() {
    let mut s = state(false, true, false);
    let limit = ledger::Item::Limit { kind: "quota-exhausted".into(), text: "You've reached your usage limit.".into() };
    let pane = s.ledger.as_mut().unwrap();
    pane.items.push(limit.clone());
    pane.snapshot.items.push(limit);
    let rt = window(s, true);
    assert!(has(&rt, "durable-receipt"), "the cancelled record's receipt is drawn whole");
    assert!(!has(&rt, "receipt-details"), "not folded to Details by the limit");
}

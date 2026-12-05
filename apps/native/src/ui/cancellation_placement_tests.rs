//! The stopped receipt after the work, as Thread.tsx:1738–1771,1926–1975 lays it out.
use super::*;
use serde_json::json;

fn fixture(with_tools: bool) -> State {
    let mut s = tests_live_state();
    s.scene_live_now_ms = Some(1794172080000);
    s.browser.initialized = true;
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    pane.snapshot.turn_metas[0].runtime = "codex".into();
    pane.header.runtime = Some("codex".into());
    let mut rows = vec![("run.started", json!({}))];
    if with_tools {
        rows.extend([
            ("tool.started", json!({"itemId":"a", "name":"Read", "command":"README.md"})),
            ("tool.completed", json!({"itemId":"a", "name":"Read"})),
            ("tool.started", json!({"itemId":"b", "name":"Read", "command":"src/one.rs"})),
            ("tool.completed", json!({"itemId":"b", "name":"Read"})),
            ("tool.started", json!({"itemId":"c", "name":"Bash", "command":"pnpm test"})),
            ("plan.updated", json!({"plan":[{"step":"One","status":"completed"},{"step":"Two","status":"in_progress"},
                {"step":"Three","status":"pending"},{"step":"Four","status":"pending"}]})),
        ]);
    }
    rows.push(("run.cancelled", json!({})));
    let mut record = ledger::Transcript::default();
    record.apply(rows.iter().enumerate().map(|(n,(kind,payload))|
        json!({"event":{"sequence":n+1,"type":kind,"sourceAdapter":"codex","occurredAt":"2026-11-08T21:08:00Z","payload":payload}})).collect());
    pane.items = std::iter::once(ledger::Item::User("Bring the tests up to date".into())).chain(record.items).collect();
    s
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(cx.system_dark()), s)
}

fn window(s: State, dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, view, (800.0, 1100.0), rune::Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

#[test]
fn a_later_notice_is_above_the_final_stopped_receipt() {
    let mut s = fixture(true);
    s.ledger.as_mut().unwrap().items.push(ledger::Item::Note { level: "warning".into(), text: "Notice from the route.".into() });
    let rt = window(s, true, rune::FontSmoothing::Off);
    let es = rt.elements();
    let notice = es.iter().find(|e| e.text.as_deref() == Some("Notice from the route.")).unwrap().rect;
    let stopped = es.iter().find(|e| e.key.as_deref() == Some("stopped-rule")).unwrap().rect;
    let gap = stopped[1] - (notice[1] + notice[3]);
    assert!((gap - 12.0).abs() < 0.6, "Thread.tsx:1963 and shell.css:741–747: notice {notice:?}; stopped receipt {stopped:?}");
    let details = es.iter().find(|e| e.key.as_deref() == Some("receipt-details")).unwrap().rect;
    assert!(details[1] >= stopped[1] + stopped[3], "Thread.tsx:2201 puts Details below the stopped receipt");
}

#[test]
fn an_older_turn_with_tool_activity_has_no_stopped_receipt() {
    let mut s = fixture(true);
    s.ledger.as_mut().unwrap().items.extend([
        ledger::Item::User("Try another way".into()),
        ledger::Item::Assistant { item_id: "current".into(), text: "Here is another way.".into(), r#final: true },
    ]);
    let rt = window(s, true, rune::FontSmoothing::Off);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("stopped-rule")));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Here is another way.")));
}

#[test]
fn a_stitched_new_tip_cannot_inherit_the_old_stopped_receipt() {
    let mut s = fixture(true);
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.timings.push(locust_core::time_marker::TurnTiming {
        before_item: 0, first_at: Some("2026-11-08T21:00:00Z".into()), last_at: Some("2026-11-08T21:08:00Z".into()),
    });
    pane.snapshot.timings.push(locust_core::time_marker::TurnTiming {
        before_item: pane.items.len(), first_at: Some("2026-11-08T21:10:00Z".into()), last_at: Some("2026-11-08T21:11:00Z".into()),
    });
    // A carried route's pieces can be adjacent without a second message from
    // the person. Their recorded turn boundary still separates the receipts.
    pane.items.push(ledger::Item::Assistant { item_id: "current".into(), text: "This is the current reply.".into(), r#final: true });
    let rt = window(s, true, rune::FontSmoothing::Off);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("stopped-rule")));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("This is the current reply.")));
}

#[test]
fn send_again_from_a_replaced_turn_leaves_the_draft_and_the_new_turn_alone() {
    let mut rt = window(fixture(false), true, rune::FontSmoothing::Off);
    let (x, y) = rt.find("send-again-button").unwrap();
    rt.pointer_down(x, y);
    rt.state.ledger.as_mut().unwrap().snapshot.tip = "replacement".into();
    rt.state.draft.replace_text("Don't send these words.");
    rt.pointer_up(x, y);
    // Rune dispatches the queued press at the start of this frame, to the
    // already drawn control. There is no redraw between replacement and press.
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.draft.text, "Don't send these words.");
    assert!(rt.state.flight.is_none(), "an old receipt cannot send into the replacement");
    assert!(!rt.state.sending.is_pending());
}

#[test]
fn stopped_head_aligns_its_title_and_badge_with_the_css_in_both_themes() {
    // shell.css:1898–1905,18229–18242,26156–26188, measured with Chromium.
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = window(fixture(true), dark, smoothing);
            let es = rt.elements();
            let rect = |key| es.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
            let head = rect("stopped-head");
            let title = rect("stopped-title");
            let tag = rect("stopped-tag");
            let rule = rect("stopped-rule");
            let near = |a: f32, b: f32| assert!((a-b).abs()<0.55, "{a} != Chromium {b}");
            near(head[0]-rule[0], 10.0);
            near(title[0]-head[0], 12.0);
            near(title[1]-head[1], 8.0);
            near(head[0]+head[2]-tag[0]-tag[2], 12.0);
            near(tag[1]+tag[3]/2.0, title[1]+title[3]/2.0);
        }
    }
}

#[test]
fn render_job75_stopped_evidence() {
    let Ok(path) = std::env::var("JOB75_STOP_PNG") else { return };
    let theme = std::env::var("JOB75_STOP_THEME").unwrap_or_else(|_| "dark".into());
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..AppSpec::new("Stopped receipt", (656.0, 750.0), || locust_core::cancellation::Summary {
            settled: vec!["README.md".into(), "src/one.rs".into()], interrupted: vec!["pnpm test".into()],
            never_started: 2, plan: Some((1, 1, 4)), ..Default::default()
        }, |summary: &locust_core::cancellation::Summary, cx| {
            let dark = cx.system_dark();
            let l = crate::look::controls::Look::new(dark);
            col().w_full().h_full().fill(l.c("bg-window")).px(24.0).pt(32.0)
                .child(crate::cancellation_card::card(summary, false, Some("5:08 PM"), &Palette::new(dark)))
        })
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap",&path,"--crop","stopped-card","--scale","1","--at","0","--theme",&theme].map(str::to_owned).into()
    ));
}

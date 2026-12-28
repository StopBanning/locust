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

// The same two lists as the Electron CancellationCard fixture, through the real
// thread's stopped-receipt call site (CancellationCard.tsx:45–52,86–130).
fn command_receipt() -> State {
    let mut s = fixture(false);
    let pane = s.ledger.as_mut().unwrap();
    let tool = |words: &str, status| ledger::Item::Tool {
        status,
        name: "Bash".into(),
        summary: words.into(),
        detail: Box::default(),
    };
    pane.items.splice(1..1, [
        tool("rg --files", ledger::Status::Done),
        tool("cargo test --locked", ledger::Status::Done),
        tool("cargo clippy --all-targets", ledger::Status::Running),
        tool("git diff --stat", ledger::Status::Running),
    ]);
    s
}

const STOPPED_SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

#[test]
fn stopped_receipt_uses_outside_discs_and_mono_list_lines_in_the_mounted_thread() {
    // The list CSS at 3f8b2e0b2 shell.css:15331–15337, and .lc-mono :54–56.
    let (_, list) = STOPPED_SHELL.split_once("\n.lc-cancel__list {").unwrap();
    let list = list.split_once('}').unwrap().0;
    let gap: f32 = list.split_once("gap: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
    assert!(list.contains("padding-left: var(--lc-space-6)"));
    let inset = crate::look::controls::Look::new(true).t.px("space-6");
    let near = |a: f32, b: f32| assert!((a-b).abs() < 0.55, "actual {a}, Electron {b}");
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        let rt = window(command_receipt(), dark, rune::FontSmoothing::Off);
        let es = rt.elements();
        let l = crate::look::controls::Look::new(dark);
        let rule = es.iter().find(|e| e.key.as_deref() == Some("stopped-rule")).unwrap();
        near(rule.rect[2], 2.0); // shell.css:18229–18238
        assert_eq!(rule.fill, l.c("border-card"));
        let card = &es[rule.parent.unwrap()];
        let marks = es.iter().filter(|e| e.key.as_deref() == Some("stopped-list-disc")
            && e.path.starts_with(&format!("{}/", card.path))).collect::<Vec<_>>();
        assert_eq!(marks.len(), 4, "the real cancellation receipt draws one outside disc per command");
        let font = type_::BODY.mono();
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(rune::FontSmoothing::Off);
        for (pair, ink) in [
            (["rg --files", "cargo test --locked"], "text-secondary"),
            (["cargo clippy --all-targets", "git diff --stat"], "amber-text"),
        ] {
            let mut last = None;
            for name in pair {
                // The normal command log may also draw this word; only read its receipt copy.
                let line = es.iter().find(|el| el.text.as_deref() == Some(name)
                    && el.path.starts_with(&format!("{}/", card.path))).unwrap();
                let dot = marks.iter().find(|e| e.parent == line.parent).expect("the marker shares its command's row");
                let d = 4.0; // Chromium's UA disc on a 13px Geist Mono li, measured in both themes.
                near(dot.rect[2], d);
                near(dot.rect[3], d);
                near(dot.radius, d / 2.0);
                // The capture starts each disc 8–8.5px below its line's top;
                // allow the single-pixel raster difference between the engines.
                let top = dot.rect[1] - line.rect[1];
                assert!((top - 8.25).abs() < 1.0, "the outside disc sits on the first line, got {top}px");
                near(line.rect[0] - dot.rect[0], inset);
                near(line.rect[3], font.line_px());
                // The list item is auto-filled across its grid cell. Read the rendered glyph extents
                // using its first and last printed characters, not the available box width.
                let span = fonts.measure(name, font, 1.0).0;
                let x = line.rect[0];
                let glyphs = rt.instances.iter().filter(|g| g.params[1] == rune::render::KIND_GLYPH
                    // A glyph is drawn on a whole pixel; its column begins on a fraction of one.
                    && g.rect[0] > x - 1.0 && g.rect[0] < x + span + 2.0
                    && g.rect[1] >= line.rect[1] && g.rect[1] < line.rect[1] + line.rect[3])
                    .collect::<Vec<_>>();
                assert_eq!(glyphs.len(), name.bytes().filter(|b| *b != b' ').count(), "the command's actual monospace glyphs");
                assert!(glyphs.iter().any(|g| g.rect[0] > x + span - 14.0), "mono draw reaches the expected end of {name}");
                assert_eq!(dot.fill, l.c(ink));
                assert_eq!(line.text_color, Some(l.c(ink)));
                if let Some(bottom) = last {
                    near(line.rect[1] - bottom, gap);
                }
                last = Some(line.rect[1] + line.rect[3]);
            }
        }
    }
}

#[test]
#[ignore = "opt-in Job 160 screenshot: set JOB160_STOP_PNG and JOB160_STOP_THEME"]
fn draw_job160_stopped_receipt() {
    let Ok(path) = std::env::var("JOB160_STOP_PNG") else { return };
    let theme = std::env::var("JOB160_STOP_THEME").unwrap_or_else(|_| "dark".into());
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..AppSpec::new("Stopped receipt", (720.0, 410.0), || locust_core::cancellation::Summary {
            settled: vec!["rg --files".into(), "cargo test --locked".into()],
            interrupted: vec!["cargo clippy --all-targets".into(), "git diff --stat".into()],
            ..Default::default()
        }, |summary, cx| {
            let dark = cx.system_dark();
            let l = crate::look::controls::Look::new(dark);
            col().w_full().h_full().fill(l.c("bg-window"))
                .child(crate::cancellation_card::card(summary, false, None, &Palette::new(dark)))
        })
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &path, "--scale", "1", "--at", "0", "--theme", &theme].map(str::to_owned).into()
    ));
}

const SLEEP_COMMAND: &str = "sleep 20 && echo done";
const SLEEP_RECORD: &str = "/bin/zsh -lc 'sleep 20 && echo done'";
const STAMP: &str = "2026-11-08T21:08:00Z";

fn recorded_shell(running: bool, title: Option<&str>) -> State {
    let mut s = fixture(false);
    let mut payload = json!({"itemId":"sleep-step","name":"shell","toolKind":"command_execution","command":SLEEP_RECORD});
    if let Some(title) = title { payload["title"] = json!(title); }
    let event = |sequence, kind, payload| json!({"sequence":sequence,"type":kind,"sourceAdapter":"codex",
        "occurredAt":STAMP,"payload":payload});
    let mut events = vec![event(1, "run.started", json!({})), event(2, "tool.started", payload)];
    if !running { events.push(event(3, "run.cancelled", json!({}))); }
    let mut transcript = ledger::Transcript::default();
    transcript.apply(events.iter().cloned().map(|event| json!({"event":event})).collect());
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.running = running;
    pane.snapshot.live = locust_core::thread_view::live_line(&events, running, STAMP, false);
    pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
        before_item: 1, first_at: Some(STAMP.into()), last_at: Some(STAMP.into()),
    }];
    pane.items = std::iter::once(ledger::Item::User("Wait, then say done.".into())).chain(transcript.items).collect();
    s
}

fn open_shell_steps(rt: &mut rune::Runtime<State>) {
    let key = rt.elements().into_iter().find_map(|e| e.key.filter(|k| k.starts_with("fold/") && k.ends_with("/sleep-step")))
        .expect("the recorded command's steps disclosure");
    let (x, y) = rt.find(&key).expect("the disclosure draws");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // The group reveals its children behind a moving clip. Press the nested
    // row only once the person could actually reach it.
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
}

// Electron missionView.ts:3441–3446 normalizes a Steps detail, ActivityCard.tsx:790–822
// draws its row, while cancellationSummary :4562–4583 uses the unmodified receipt command.
#[test]
fn a_stopped_steps_row_hides_the_launcher_but_cut_off_keeps_the_record() {
    let mut rt = window(recorded_shell(false, None), true, rune::FontSmoothing::Off);
    let before = rt.elements();
    let label = before.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("fold/") && k.ends_with("/sleep-step")))
        .and_then(|e| e.label.as_deref()).expect("the shell steps label");
    assert!(label.contains(SLEEP_COMMAND) && !label.contains("/bin/zsh"), "stopped steps label: {label}");
    open_shell_steps(&mut rt);
    let elements = rt.elements();
    let receipt = elements.iter().find(|e| e.key.as_deref() == Some("stopped-rule")).unwrap();
    let receipt = &elements[receipt.parent.unwrap()].path;
    let cut_off = elements.iter().find(|e| e.text.as_deref() == Some(SLEEP_RECORD)
        && e.path.starts_with(&format!("{receipt}/stopped-facts/stopped-fact-Cut off/")));
    assert!(cut_off.is_some(), "Cut off is a receipt of the raw recorded command");
    let labels = elements.iter().filter(|e| !e.path.starts_with(receipt)).filter_map(|e| e.text.as_deref()).collect::<Vec<_>>();
    let command = elements.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/sleep-step/command")))
        .expect("the open steps draw a shell row");
    assert_eq!(command.text.as_deref(), Some(SLEEP_COMMAND));
    assert_ne!(elements[command.parent.unwrap()].role, "button", "a raw copy of the one-line command isn't another disclosure");
    assert!(labels.contains(&SLEEP_COMMAND), "opened row: {labels:?}");
    assert!(!labels.contains(&SLEEP_RECORD), "there is no raw launcher in the activity row: {labels:?}");
}

// Electron missionView.ts:410–415 and ActivityCard.tsx:790–822: a real title
// heads the row, and the command behind it is still the normalized command.
#[test]
fn an_opened_stopped_shell_title_keeps_the_unwrapped_command_under_it() {
    let mut rt = window(recorded_shell(false, Some("Waiting for the check")), true, rune::FontSmoothing::Off);
    open_shell_steps(&mut rt);
    let key = rt.elements().into_iter().filter(|e| e.role == "button")
        .find_map(|e| e.key.filter(|k| !k.starts_with("fold/") && k.ends_with("/sleep-step")))
        .expect("the opened steps show the command row");
    let (x, y) = rt.find(&key).expect("the actual shell disclosure");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.activity_open.get(&key), Some(&true), "the person opened the nested shell row");
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("Waiting for the check")));
    assert!(elements.iter().any(|e| e.text.as_deref() == Some(SLEEP_COMMAND)), "the command preview leaves off the launcher");
    let raw: Vec<_> = elements.iter().filter(|e| e.text.as_deref() == Some(SLEEP_RECORD)).collect();
    assert_eq!(raw.len(), 1, "only the cancellation receipt keeps the raw launcher");
    let rule = elements.iter().find(|e| e.key.as_deref() == Some("stopped-rule")).unwrap();
    let receipt = &elements[rule.parent.unwrap()].path;
    assert!(raw[0].path.starts_with(&format!("{receipt}/stopped-facts/stopped-fact-Cut off/")));
}

// Electron missionView.ts:2025–2047,3441–3446, and Thread.tsx:682–688:
// the already-short live action and the finished turn foot say the same command.
#[test]
fn the_same_wrapped_shell_record_reads_short_live_and_in_the_stopped_foot() {
    let running = window(recorded_shell(true, None), true, rune::FontSmoothing::Off);
    assert!(running.elements().iter().any(|e| e.text.as_deref() == Some("Running sleep 20 && echo done")));
    let stopped = window(recorded_shell(false, None), true, rune::FontSmoothing::Off);
    let elements = stopped.elements();
    let footer = elements.iter().find(|e| e.key.as_deref().is_some_and(|k| k.contains("/trace-words/") && k.ends_with("/commands/words")))
        .and_then(|e| e.text.as_deref()).expect("the stopped run's command foot");
    assert!(footer.starts_with("ran sleep 20 && echo done") && !footer.contains("/bin/zsh"), "the command foot reads {footer}");
}

#[test]
#[ignore = "opt-in Job 161 screenshot: set JOB161_COMMAND_PNG and JOB161_COMMAND_THEME"]
fn draw_job161_stopped_shell_words() {
    let Ok(path) = std::env::var("JOB161_COMMAND_PNG") else { return };
    let theme = std::env::var("JOB161_COMMAND_THEME").unwrap_or_else(|_| "dark".into());
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..AppSpec::new("Stopped shell words", (720.0, 520.0), || {
            let mut s = recorded_shell(false, None);
            s.activity_open.insert("m_1/group/sleep-step".into(), true);
            s
        }, |s, cx| {
            let dark = cx.system_dark();
            let l = crate::look::controls::Look::new(dark);
            col().w_full().h_full().fill(l.c("bg-window")).child(view(s, cx))
        })
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &path, "--scale", "1", "--at", "0.35", "--theme", &theme].map(str::to_owned).into()
    ));
}

/// Electron Thread.tsx:745–764,2186–2191 and electron-refs.mjs's stopped
/// tape: a restored cancellation is news; it is not the quiet Details link.
#[test]
fn the_stopped_picture_record_opens_with_a_cancelled_durable_receipt() {
    let mut s = State::default();
    crate::scenes::thread_stopped_scene(&mut s);
    let els = window(s, true, rune::FontSmoothing::Off).elements();
    let keyed = |key| els.iter().find(|e| e.key.as_deref() == Some(key));
    let card = keyed("durable-receipt").expect("the restored stop has a card, not Details");
    let title = keyed("receipt-title").expect("the words in the card's head");
    assert_eq!(title.text.as_deref(), Some("DURABLE RECEIPT"));
    assert_eq!(keyed("receipt-tag").unwrap().text.as_deref(), Some("Cancelled"), "shell.css:26156–26180: not capitals");
    assert_eq!(keyed("receipt-line").unwrap().text.as_deref(), Some("codex / gpt-6.1-sol · no checkpoints · record readable"));
    assert!(keyed("receipt-details").is_none());
    let stopped = keyed("stopped-rule").expect("CancellationCard before ReceiptCard");
    assert!(card.rect[1] > stopped.rect[1] + stopped.rect[3]);
}

/// ActivityCard.tsx's closed steps line and shell.css:2018–2029,741–747:
/// the recorded stopped group's fold has prose leading. Its outcome is on
/// that same line, and TurnFoot follows at the ordinary column gap.
#[test]
fn stopped_fold_and_its_outcome_leave_the_css_room_before_the_turn_foot() {
    let mut s = State::default();
    crate::scenes::thread_stopped_scene(&mut s);
    let els = window(s, true, rune::FontSmoothing::Off).elements();
    let main = els.iter().find(|e| e.text.as_deref() == Some("Listed a folder, ran a command")).unwrap();
    let outcome = els.iter().find(|e| e.text.as_deref() == Some("1 did not report")).unwrap();
    let fold = els[main.parent.unwrap()].rect;
    let trace = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.contains("/trace/"))).unwrap().rect;
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let token = |name| TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1
        .split(';').next().unwrap().trim().trim_end_matches("px").parse::<f32>().unwrap();
    let padding = CSS.split_once("\n.lc-steps__line {").unwrap().1
        .split_once("padding: ").unwrap().1.split_once("px ").unwrap().0.parse::<f32>().unwrap();
    let line = crate::look::reading_size::line("standard"); // the step line is a paragraph's height
    let near = |actual: f32, expected: f32, label| {
        assert!((actual - expected).abs() < 0.1, "{label}: {actual} vs CSS {expected}")
    };
    near(fold[3], line + padding * 2.0, "closed stopped fold height");
    near(main.rect[1], fold[1] + padding, "start of fold's text");
    near(outcome.rect[1], main.rect[1], "outcome shares the headline's y");
    near(trace[1] - (fold[1] + fold[3]), token("space-5"), "turn foot follows at the column gap");
}

/// Thread.tsx:756–788 and CancellationCard.tsx:79–127. In the stopped
/// scene both cards are real children of the thread. The last label is one
/// line even when its value includes a command plus an explanatory line.
#[test]
fn the_stopped_cards_keep_electrons_title_summary_and_cut_off_row_heights() {
    let mut s = State::default();
    crate::scenes::thread_stopped_scene(&mut s);
    let els = window(s, true, rune::FontSmoothing::Off).elements();
    let rect = |key| els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let token = |name| TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1
        .split(';').next().unwrap().trim().trim_end_matches("px").parse::<f32>().unwrap();
    let px = |rule, property| CSS.split_once(rule).unwrap().1.split_once('}').unwrap().0
        .split_once(property).unwrap().1.split_once("px").unwrap().0.trim().parse::<f32>().unwrap();
    let gap = token("space-4");
    let leading = token("leading-prose");
    let card = rect("durable-receipt");
    let head = rect("receipt-head");
    let summary = rect("receipt-summary");
    let edge = px("\n.lc-card {", "border:");
    let near = |actual: f32, expected: f32| {
        assert!((actual - expected).abs() < 0.1, "{actual} vs CSS {expected}")
    };
    near(head[1] - card[1], edge);
    near(head[3], token("text-control") * leading + 2.0 * gap);
    near(summary[1] - head[1] - head[3], 0.0);
    near(summary[3], token("text-mono-caption") * leading + gap);
    near(card[1] + card[3] - summary[1] - summary[3], edge);

    let cut = rect("stopped-fact-Cut off");
    let label = els.iter().find(|e| e.text.as_deref() == Some("Cut off")).unwrap().rect;
    near(cut[1], label[1]);
    // shell.css:25929–25966 wins for .lc-receipt dt's 12px face; the
    // 2px top inset from :2838–2845 is still part of its box.
    near(label[3], crate::look::type_::FACT_LABEL.size * leading + px("\n.lc-receipt dt {", "padding-top:"));
    assert!(cut[3] > label[3], "the interrupted value includes more than one line");
}

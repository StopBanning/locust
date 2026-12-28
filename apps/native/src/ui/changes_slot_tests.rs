//! Probe the real workroom and its competing sibling surfaces, not the standalone Changes render.
use super::*;

const FOLDER: &str = "/work/review-fixture";

fn fixture(dark: bool, folder: &str) -> State {
    let mut s = crate::messages::tests_live_state();
    pages::show(&mut s, pages::Page::Conversation);
    s.appearance = Some(dark);
    s.layout_pref = "wide".into();
    s.browser.initialized = true;
    s.home.folder_path = Some(folder.into());
    s.home.splash_open = false;
    s.status = "Ready".into();
    s.composer_mode = Some("ask".into());
    let pane = s.ledger.as_mut().unwrap();
    pane.header.role = "Code & Migrations".into();
    pane.header.runtime = Some("codex".into());
    pane.header.model = Some("gpt-6.1-sol".into());
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    pane.snapshot.tip = "m_1".into();
    pane.items = vec![
        ledger::Item::User("Inspect the folder changes.".into()),
        ledger::Item::Assistant { item_id: "a1".into(), text: "The fixture is ready to review.".into(), r#final: true },
    ];
    pane.due = f64::INFINITY;
    s.teammates = vec![pane.header.clone()];
    s
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..15 { rt.frame(0.05); }
}

fn window(width: f32) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::with_text(fixture(true, FOLDER), crate::view, (width, 800.0),
        rune::Env::new(true, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn find(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    settle(rt);
}

fn open(rt: &mut rune::Runtime<State>) {
    click(rt, "thread-header-changes");
    assert_eq!(rt.state.page, pages::Page::Conversation, "Changes is not a page");
    assert!(find(rt, "changes-panel").is_some(), "the side slot is mounted");
    assert!(find(rt, "composer").is_some(), "the conversation is still mounted");
}

// case: apps/desktop/src/renderer/src/App.tsx:10398
// App.tsx:10398–10415 and :11366–11371; shell.css:7885–7887.
#[test]
fn changes_toggle_reserves_the_css_width_and_preserves_the_draft_and_thread() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = CSS.split_once(".lc-shell.has-changes {").unwrap().1.split_once("clamp(").unwrap().1
        .split_once(')').unwrap().0;
    let widths = rule.split(',').map(|v| v.trim().trim_end_matches("px").trim_end_matches("vw").parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    for width in [1219.0, 1550.0, 2370.0] {
        let mut rt = Box::new(window(width));
        rt.update(|s, _| s.draft.replace_text("Still here when Changes closes."));
        rt.frame(0.016);
        let before = find(&rt, "composer-box").unwrap().rect[2];
        open(&mut rt);
        let p = find(&rt, "changes-panel").unwrap();
        let composer = find(&rt, "composer-box").unwrap().rect;
        assert!((p.rect[2] - (width*widths[1]/100.0).clamp(widths[0],widths[2])).abs() < 0.6,
            "the panel owns the CSS width: {p:?}");
        assert!((p.rect[0] + p.rect[2] - width).abs() < 0.6, "the panel touches the right edge");
        assert!(composer[0]+composer[2] <= p.rect[0] + 0.6, "the box is not under the panel");
        assert!(find(&rt, "thread-header-changes").is_some());
        if width == 1219.0 { assert!(composer[2] < before, "only the one pane reservation constrains the box"); }
        click(&mut rt, "changes-close");
        assert!(find(&rt, "changes-panel").is_none());
        assert_eq!(rt.state.draft.text, "Still here when Changes closes.");
        assert_eq!(rt.state.page, pages::Page::Conversation);
        click(&mut rt, "thread-header-changes");
        click(&mut rt, "thread-header-changes");
        assert!(find(&rt, "changes-panel").is_none(), "the same header control closes it");
    }
}

// case: apps/desktop/src/renderer/src/App.tsx:11360
// Viewer, then Beside, then Review, then Changes, then Activity (App.tsx:11180–11400).
#[test]
fn changes_yields_to_viewer_beside_and_review_but_precedes_activity() {
    let mut rt = Box::new(window(1219.0));
    open(&mut rt);
    rt.update(|s, _| s.inspector_open = true);
    settle(&mut rt);
    assert!(find(&rt, "inspector-panel").is_none(), "Changes owns the slot before Activity");

    rt.update(|s, _| {
        s.beside = Some(crate::beside::BesideState {
            mission_id: "another".into(), title: "Another conversation".into(), owner_name: None,
            items: vec![ledger::Item::User("Look here too.".into())], ..Default::default()
        });
        s.file_view = Some((reply_actions::FileTarget { path: "readme.txt".into(), start: 1, end: 1 },
            Ok("A file in the viewer".into())));
    });
    settle(&mut rt);
    assert!(find(&rt, "file-reader").is_some());
    assert!(find(&rt, "beside-panel").is_none());
    assert!(find(&rt, "changes-panel").is_none(), "the viewer takes the slot");
    rt.update(|s, _| s.file_view = None);
    settle(&mut rt);
    assert!(find(&rt, "beside-panel").is_some());
    assert!(find(&rt, "changes-panel").is_none(), "Beside takes the slot");

    rt.update(|s, _| {
        s.beside = None;
        s.review = Some(crate::review_changes::Review {
            teammate_id: "tm_codec".into(), name: "Codec".into(), folder: FOLDER.into(),
            review: None, preview: None, problem: None, showing: None, turn_text: None,
            note: None, editing: false, message: Default::default(), working: false, was_running: false,
        });
    });
    settle(&mut rt);
    assert!(find(&rt, "review-changes").is_some());
    assert!(find(&rt, "changes-panel").is_none(), "Review takes the slot");
    rt.update(|s, _| s.review = None);
    settle(&mut rt);
    assert!(find(&rt, "changes-panel").is_some(), "closing the higher pane restores Changes");
    click(&mut rt, "changes-close");
    assert!(find(&rt, "inspector-panel").is_some(), "then the held Activity fills the slot");
}

// case: apps/desktop/src/renderer/src/App.tsx:2101
#[test]
fn the_terminal_press_closes_changes_and_returning_does_not_revive_it() {
    let mut rt = Box::new(window(1219.0));
    open(&mut rt);
    click(&mut rt, "terminal-toggle");
    assert!(rt.state.terminal.open);
    assert!(find(&rt, "changes-panel").is_none());
    click(&mut rt, "terminal-toggle");
    assert!(find(&rt, "changes-panel").is_none());
    assert_eq!(rt.state.page, pages::Page::Conversation);
}

// case: apps/desktop/src/renderer/src/App.tsx:2101
// App.tsx:2095–2109,10405–10411 and 11144–11146 keep Changes and Terminal
// from showing together. Give the slot an overlap to check its render guard
// independently of the existing test of the Terminal press.
#[test]
fn changes_slot_yields_when_terminal_is_open() {
    let mut rt = Box::new(window(1219.0));
    open(&mut rt);

    rt.update(|s, _| s.terminal.open = true);
    settle(&mut rt);
    assert!(rt.state.changes.open, "the outstanding Changes request still exercises the slot");
    assert!(find(&rt, "terminal-panel").is_some(), "Terminal is mounted");
    assert!(find(&rt, "changes-panel").is_none(), "Changes may not mount beside Terminal");
    assert!(find(&rt, "composer").is_some());
}

// case: apps/desktop/src/renderer/src/App.tsx:4167
// Ctrl+I holds Activity without closing Changes (4167–4170); Changes owns
// the slot before Inspector (11360–11371,11398–11400). The Activity header
// press is deliberately different (10373–10378).
#[test]
fn activity_shortcut_waits_behind_changes_unlike_the_header_press() {
    let size = (1219.0, 800.0);
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        on_key: Some(crate::on_key),
        ..rune::tooling::AppSpec::new("Changes and Activity", size, State::default, crate::view)
    };
    let mut rt = Box::new(rune::App::new(spec).init(|| fixture(true, FOLDER))
        .headless_runtime(size, rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    settle(&mut rt);
    open(&mut rt);

    rt.key(rune::KeyEvent {
        key: rune::Key::Command('i'),
        mods: rune::Mods {
            cmd: true, ctrl: !cfg!(target_os = "macos"), logo: cfg!(target_os = "macos"),
            ..Default::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.inspector_open, "the window shortcut toggles Activity");
    assert!(find(&rt, "changes-panel").is_some(), "the shortcut does not close Changes");
    assert!(find(&rt, "inspector-panel").is_none(), "the held Activity yields to Changes");
    click(&mut rt, "changes-close");
    assert!(find(&rt, "inspector-panel").is_some(), "closing Changes reveals the held Activity");

    open(&mut rt);
    click(&mut rt, "inspector-open");
    assert!(find(&rt, "changes-panel").is_none(), "the header press closes Changes");
    assert!(find(&rt, "inspector-panel").is_some(), "the header press shows Activity immediately");
}

// case: apps/desktop/src/renderer/src/App.tsx:7197
// App.tsx:7197 and 11360 require the side slot as well as the header to
// honor the repository answer for this very workspace, not a previous one.
#[test]
fn changes_slot_withdraws_when_its_workspace_is_known_not_to_be_a_repository() {
    let mut rt = Box::new(window(1219.0));
    open(&mut rt);

    rt.update(|s, _| s.changes_repo = Some(("/work/previous-folder".into(), false)));
    settle(&mut rt);
    assert!(find(&rt, "changes-panel").is_some(), "another workspace's answer does not close the slot");

    rt.update(|s, _| s.changes_repo = Some((FOLDER.into(), false)));
    settle(&mut rt);
    assert!(rt.state.changes.open, "an outstanding open request cannot bypass a known non-repository");
    assert!(find(&rt, "thread-header-changes").is_none());
    assert!(find(&rt, "changes-panel").is_none(), "the side slot itself refuses a known non-repository");
    assert!(find(&rt, "composer").is_some(), "the underlying workroom remains");

    rt.update(|s, _| s.changes_repo = Some((FOLDER.into(), true)));
    settle(&mut rt);
    assert!(find(&rt, "changes-panel").is_some(), "a successful repository probe restores the requested slot");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Capture the real window on a local fixture repository"]
fn capture_job163_changes() {
    let Ok(out) = std::env::var("LOCUST_JOB163_SNAP") else { return };
    let folder = std::env::var("LOCUST_JOB163_FOLDER").unwrap();
    let theme = std::env::var("LOCUST_JOB163_THEME").unwrap();
    let script = std::env::var("LOCUST_JOB163_SCRIPT").unwrap();
    let loading = std::env::var_os("LOCUST_JOB163_LOADING").is_some();
    let tree = std::path::Path::new(&out).with_extension("json");
    let dark = theme == "dark";
    let poll: Option<fn(&mut State, f64, &mut Tx) -> bool> =
        if loading { None } else { Some(|s, _, tx| changes_panel::poll(s, tx)) };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        poll,
        ..rune::tooling::AppSpec::new("Changes", (1219.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec).init(move || {
        let mut s = fixture(dark, &folder);
        let at = "2026-12-18T19:00:00.000Z";
        let prompt = "Inspect the folder changes.";
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.timings = vec![locust_core::time_marker::TurnTiming {
            before_item: 0, first_at: Some(at.into()), last_at: Some(at.into()),
        }];
        pane.snapshot.turn_metas = vec![ledger::Metadata {
            mission_id: "m_1".into(), prompt: prompt.into(), runtime: "codex".into(),
            model: "gpt-6.1-sol".into(), created_at: at.into(), ..Default::default()
        }];
        pane.header.id = "codec".into();
        s.teammates[0].id = "codec".into();
        pane.snapshot.started_at = at.into();
        // App.tsx:10720–10724: this picture reopens the saved run on the
        // same local day as its Electron pair. The fixture bypasses Session.
        let day = chrono::DateTime::parse_from_rfc3339(at).unwrap().with_timezone(&chrono::Local).naive_local();
        pane.snapshot.started_label = locust_core::time_marker::started_label(at, day);
        pane.snapshot.run_end = Some(ledger::RunEnd::Completed);
        s.ledger_restored = true;
        s.recent = vec![ConversationRow {
            id: "m_1".into(), title: prompt.into(), teammate: "Codec".into(),
            started_by: "the person".into(), state: "completed".into(), updated: at.into(),
        }];
        s.teammates.extend([
            Teammate {
                id: "argon".into(), name: "Argon".into(), role: "Code & Migrations".into(),
                runtime: Some("antigravity".into()), model: Some("Gemini 3.8 Flash".into()),
                ..pane.header.clone()
            },
            Teammate {
                id: "scout".into(), name: "Scout".into(), role: "Custom".into(),
                runtime: Some("opencode".into()), model: Some("deepseek-v4.1-flash-free".into()),
                ..pane.header.clone()
            },
        ]);
        crate::scenes::seed_picture_agents(&mut s);
        s
    })
        .srgb_blend(true).font_smoothing(type_::SMOOTHING);
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1",
        "--at", "2", "--theme", &theme, "--script", &script];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

fn activity_chord_window(s: State) -> Box<rune::Runtime<State>> {
    let size = (1219.0, 800.0);
    let spec = rune::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES, on_key: Some(crate::on_key),
        ..rune::AppSpec::new("Activity shortcut", size, State::default, crate::view)
    };
    let mut rt = Box::new(rune::App::new(spec).init(move || s).headless_runtime(size, rune::Env::new(true, 1.0)));
    settle(&mut rt);
    rt
}

fn press_activity_chord(rt: &mut rune::Runtime<State>) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('i'),
        mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), logo: cfg!(target_os = "macos"), ..Default::default() },
    });
    settle(rt);
}

// Electron App.tsx:4167–4170 only changes the inspector toggle; the terminal
// mounted separately at :11144–11146 stays open on both presses.
#[test]
fn the_activity_chord_does_not_close_the_terminal() {
    let mut s = fixture(true, FOLDER);
    s.terminal.open = true;
    let mut rt = activity_chord_window(s);
    assert!(find(&rt, "terminal-panel").is_some());
    assert!(!rt.state.inspector_open);
    press_activity_chord(&mut rt);
    assert!(rt.state.inspector_open);
    let terminal = find(&rt, "terminal-panel").expect("the Activity chord must not close Terminal");
    let activity = find(&rt, "inspector-panel").expect("both side panes mount after the chord");
    let window = find(&rt, "app-window").unwrap();
    let right = |e: &rune::ElementInfo| e.rect[0] + e.rect[2];
    let expected = crate::look::tokens(true).px("inspector-width");
    assert!((activity.rect[2] - expected).abs() < 0.51);
    assert!((right(&terminal) - activity.rect[0]).abs() < 0.51, "Terminal sits to the left of Activity");
    assert!((right(&window) - right(&activity)).abs() < 0.51,
        "the two panes still fit at the real Electron capture width: {:?}", activity.rect);
    press_activity_chord(&mut rt);
    assert!(!rt.state.inspector_open, "the same chord toggles Activity back off");
    assert!(find(&rt, "terminal-panel").is_some());
}

// Electron App.tsx:4167–4170,11382–11400: Review owns the slot before
// Inspector, but the shortcut still remembers the toggle behind Review.
#[test]
fn the_activity_chord_holds_inspector_behind_the_open_review() {
    let mut s = fixture(true, FOLDER);
    s.review = Some(crate::review_changes::Review {
        teammate_id: "tm_codec".into(), name: "Codec".into(), folder: FOLDER.into(),
        review: None, preview: None, problem: None, showing: None, turn_text: None,
        note: None, editing: false, message: Default::default(), working: false, was_running: false,
    });
    let mut rt = activity_chord_window(s);
    assert!(find(&rt, "review-changes").is_some());
    press_activity_chord(&mut rt);
    assert!(rt.state.inspector_open);
    assert!(find(&rt, "review-changes").is_some(), "the Activity chord must not clear Review");
    assert!(find(&rt, "inspector-panel").is_none(), "Review still owns the slot");
    click(&mut rt, "review-close");
    assert!(find(&rt, "review-changes").is_none());
    assert!(find(&rt, "inspector-panel").is_some(), "the held Activity appears as soon as Review closes");
}

// Electron App.tsx:4167–4170,11399: the shortcut still owns the toggle
// before any run is shown, but the pane requires a run in the workroom.
#[test]
fn the_activity_chord_remembers_the_toggle_even_with_no_selected_conversation() {
    let mut s = State::default();
    s.browser.initialized = true;
    pages::show(&mut s, pages::Page::Home);
    let mut rt = activity_chord_window(s);
    assert!(selected_conversation(&rt.state).is_none());
    press_activity_chord(&mut rt);
    assert!(rt.state.inspector_open, "no selected conversation does not swallow the shortcut");
    assert!(find(&rt, "inspector-panel").is_none(), "nothing is inspected on Home");
    press_activity_chord(&mut rt);
    assert!(!rt.state.inspector_open);
}


// App.tsx:4167–4170,11398–11400: the global chord doesn't mount Activity
// over Settings, even if the window is still holding the conversation record.
#[test]
fn the_activity_chord_remembers_activity_outside_the_workroom_without_mounting_it() {
    let mut s = fixture(true, FOLDER);
    pages::show(&mut s, pages::Page::Settings);
    let mut rt = activity_chord_window(s);
    assert!(selected_conversation(&rt.state).is_some(), "the record remains held while Settings is shown");
    press_activity_chord(&mut rt);
    assert!(rt.state.inspector_open, "the chord still toggles the held state");
    assert!(find(&rt, "inspector-panel").is_none(), "Activity cannot appear beside Settings");
    rt.update(|s, _| pages::show(s, pages::Page::Conversation));
    settle(&mut rt);
    assert!(find(&rt, "inspector-panel").is_some(), "the held request follows the same conversation back");
}

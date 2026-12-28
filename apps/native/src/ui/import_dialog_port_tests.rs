use super::*;

fn session(id: &str) -> ImportableSession {
    ImportableSession { runtime: ImportRuntime::Claude, session_id: id.into(), title: format!("Session {id}"),
        cwd: "/work/app".into(), folder_name: "app".into(), updated_at: "2026-11-29T14:00:00Z".into(),
        bytes: 10, open_now: false, folder_missing: false }
}
fn runtime() -> rune::Runtime<State> {
    let mut s=State::default();
    s.import_dialog.open=true;
    let mut b = session("b");
    b.runtime = ImportRuntime::Codex;
    s.import_dialog.sessions=Some(vec![session("a"),b]);
    let mut rt=rune::Runtime::new(s, |s,_| view_at(s,&Palette::new(true), 1_795_961_600_000), (800.0,700.0),rune::Env::new(true,1.0));
    rt.frame(0.0);rt
}
fn info(rt:&rune::Runtime<State>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}
fn press(rt:&mut rune::Runtime<State>,key:&str) {
    let(x,y)=rt.find(key).unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
}

#[test]
fn the_import_list_shares_one_frame_and_uses_a_neutral_button_and_runtime_mark() {
    // ImportDialog.tsx:102–118; shell.css:22438–22475.
    let rt=runtime();
    let l=Look::new(true);
    assert_eq!(info(&rt,"import-dialog").radius,14.0);
    assert_eq!(info(&rt,"import-dialog").rect[2],640.0);
    assert_eq!(info(&rt,"import-dialog-list").radius,8.0);
    assert_eq!(info(&rt,"import-dialog-list").border_width,1.0);
    assert_eq!(&info(&rt,"import-dialog-mark-0").rect[2..],&[14.0,14.0]);
    let button=info(&rt,"import-session-a");
    assert_eq!(button.rect[3],30.0);
    assert_eq!(button.fill,l.c("bg-control"));
    assert_eq!(info(&rt,"import-dialog-search").rect[3],34.0);
    assert_eq!(info(&rt,"import-dialog-close").rect[3],30.0);
    assert!(rt.elements().iter().any(|element| {
        element.text.as_deref().is_some_and(|line| line.starts_with("Codex CLI · app ·"))
    }), "ImportDialog.tsx:109 uses the full runtime name");
}

// case: ImportDialog.tsx:83–91 and shell.css:10821–10829 — the 34px search centers its text vertically.
#[test]
fn the_import_search_centres_the_placeholder_in_its_34_point_field() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = CSS.split_once("\n.lc-input {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("height: 34px") && rule.contains("font-size: var(--lc-text-control)"));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s=State::default();
            s.import_dialog.open=true;
            let mut rt=rune::Runtime::new(s, |s,cx| view_at(s,&Palette::new(cx.system_dark()),0),
                (800.0,700.0),rune::Env::new(dark,1.0));
            rt.set_font_smoothing(smoothing);
            rt.frame(0.0);
            let [x,y,w,h] = info(&rt,"import-dialog-search").rect;
            let glyphs: Vec<_> = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= x && i.rect[0] < x+w
                && i.rect[1] >= y && i.rect[1]+i.rect[3] <= y+h).collect();
            assert!(!glyphs.is_empty(), "the search placeholder was not painted");
            let top = glyphs.iter().map(|i| i.rect[1]).fold(f32::INFINITY, f32::min);
            let bottom = glyphs.iter().map(|i| i.rect[1]+i.rect[3]).fold(0.0, f32::max);
            assert!(((top+bottom)/2.0 - (y+h/2.0)).abs() <= 2.0,
                "glyph midpoint {}, input midpoint {}", (top+bottom)/2.0, y+h/2.0);
        }
    }
}

// case: shell.css:10821–10829 (.lc-input: 34px tall, border-box, 1px edge): the line box sits in the middle of the
// 32 points inside the edge, so the caret's midpoint is the field's own, not a point below it.
#[test]
fn the_import_search_caret_sits_on_the_field_midline_inside_its_edge() {
    let mut s=State::default();
    s.import_dialog.open=true;
    s.import_dialog.query.focused=true;
    let mut rt=rune::Runtime::new(s, |s,cx| view_at(s,&Palette::new(cx.system_dark()),0),
        (800.0,700.0),rune::Env::new(true,1.0));
    rt.frame(0.0);
    let search = info(&rt,"import-dialog-search");
    let caret = search.caret.expect("the focused search draws a caret");
    let [_,y,_,h] = search.rect;
    assert!(((caret[1]+caret[3]/2.0) - (y+h/2.0)).abs() < 0.5,
        "caret midpoint {}, field midpoint {}", caret[1]+caret[3]/2.0, y+h/2.0);
}

#[test]
fn a_missing_folder_reported_after_the_frame_cannot_start_the_old_import() {
    let mut rt=runtime();
    rt.state.import_dialog.sessions.as_mut().unwrap()[0].folder_missing=true;
    press(&mut rt,"import-session-a");
    assert!(rt.state.import_dialog.problem.is_none() && rt.state.import_dialog.importing.is_none());
}

#[test]
fn a_busy_import_disallows_a_press_from_the_last_enabled_frame() {
    let mut rt=runtime();
    rt.state.import_dialog.importing=Some("b".into());
    press(&mut rt,"import-session-a");
    assert_eq!(rt.state.import_dialog.importing.as_deref(),Some("b"));
    assert!(rt.state.import_dialog.problem.is_none());
}

#[test]
fn an_old_button_cannot_import_from_a_reopened_dialog() {
    let mut rt=runtime();
    rt.state.import_dialog.generation+=1;
    press(&mut rt,"import-session-a");
    assert!(rt.state.import_dialog.problem.is_none());
}
/// App.tsx:11654-11662: the dialog's handler outlives it, so an import still under way when it is closed is named and
/// opened when it lands. One that fails says nothing in a dialog opened since.
#[test]
fn closing_the_dialog_does_not_call_off_an_import_under_way() {
    let mut rt = runtime();
    let landed = |rt: &mut rune::Runtime<State>, result: Result<ImportSuccess, String>, reopen: bool| {
        let (done, ready) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        rt.state.import_dialog.import_job.set_waker(std::sync::Arc::new(move || {
            let _ = done.send(());
        }));
        rt.state.import_dialog.open = true;
        rt.state.import_dialog.importing_for = rt.state.import_dialog.generation;
        rt.state.import_dialog.importing = Some("a".into());
        rt.state.import_dialog.import_job.request((), move |()| {
            wait.recv().unwrap();
            result
        });
        rt.frame(0.0);
        press(rt, "import-dialog-x");
        assert!(!rt.state.import_dialog.open);
        if reopen {
            open(&mut rt.state);
            assert_eq!(rt.state.import_dialog.importing.as_deref(), Some("a"), "a second import waits for the first");
        }
        go.send(()).unwrap();
        ready.recv_timeout(std::time::Duration::from_secs(5)).expect("the import still lands");
        poll(&mut rt.state);
    };
    let made = ImportSuccess { mission_id: "mission_b".into(), first_mission_id: "mission_a".into(), title: "Session a".into(), turns: 2, skipped: 0 };
    landed(&mut rt, Ok(made), false);
    assert_eq!(rt.state.import_dialog.open_after_import.as_deref(), Some("mission_b"));
    landed(&mut rt, Err("Its folder is gone.".into()), true);
    assert!(rt.state.import_dialog.open && rt.state.import_dialog.problem.is_none() && rt.state.import_dialog.importing.is_none());
}
#[test]
fn import_refusal_is_amber_and_close_runs_the_real_handler() {
    let mut rt=runtime();
    // Without a native store the live handler refuses, rather than writing to a real account.
    press(&mut rt,"import-session-a");
    let refusal=info(&rt,"import-dialog-problem");
    assert_eq!(refusal.text.as_deref(),Some("It could not be brought in."));
    assert_eq!(refusal.role,"alert");
    assert_eq!(refusal.text_color,Some(Look::new(true).c("amber")));
    press(&mut rt,"import-dialog-x");
    assert!(!rt.state.import_dialog.open);
}

#[test]
fn import_dialog_caps_its_scroll_view_by_the_shorter_of_css_limits() {
    // case: shell.css:22438–22446 uses min(420px, 55vh) and scrolls.
    for (height, expected) in [(400.0, 220.0), (900.0, 420.0)] {
        let mut state = State::default();
        state.import_dialog.open = true;
        state.import_dialog.sessions = Some((0..30).map(|n| session(&n.to_string())).collect());
        let mut rt = rune::Runtime::new(state, |s, _| {
            // The same keyed full-height scrim that mounts Import in main.rs.
            col().key("dialog-scrim-import").w_full().h_full()
                .child(view_at(s, &Palette::new(true), 1_795_961_600_000))
        }, (800.0, height), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.016);
        assert_eq!(info(&rt, "import-dialog-list").rect[3], expected);
    }
}

#[test]
fn import_dialog_measures_its_list_by_the_window_not_by_the_dim_under_the_title_bar() {
    // shell.css:22442 `max-height: min(420px, 55vh)`: `vh` is the window's height, the title bar's 38 points included.
    let mut state = State::default();
    state.import_dialog.open = true;
    state.import_dialog.sessions = Some((0..30).map(|n| session(&n.to_string())).collect());
    let mut rt = rune::Runtime::new(state, |s, _| {
        let p = Palette::new(true);
        rune::el().w_full().h_full().child(crate::dialog_scrim("import", s, &p).child(view_at(s, &p, 1_795_961_600_000)))
    }, (1120.0, 720.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert_eq!(info(&rt, "dialog-scrim-import").rect[1], 38.0);
    assert!((info(&rt, "import-dialog-list").rect[3] - 720.0 * 0.55).abs() < 0.01);
}

#[test]
fn import_dialog_keeps_button_padding_inside_its_border() {
    // case: shell.css:686–698: 30px height, 12px padding, 1px border.
    let rt = runtime();
    let tree = rt.elements();
    for (key, label) in [("import-session-a", "Import"), ("import-dialog-close", "Close")] {
        let button = tree.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        let children = format!("{}/", button.path);
        let text = tree.iter().find(|e| e.path.starts_with(&children) && e.text.as_deref() == Some(label)).unwrap();
        assert_eq!(button.rect[3], 30.0);
        assert_eq!(button.border_width, 1.0);
        assert_eq!(text.rect[0] - button.rect[0], 13.0);
        assert_eq!(text.text_color, Some(Look::new(true).c("text-secondary")));
    }
}

#[test]
fn import_dialog_wraps_the_loading_and_empty_copy_at_a_narrow_width() {
    // case: ImportDialog.tsx:93–100 and shell.css:22478–22484 keep ordinary paragraph wrapping.
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            for empty in [false, true] {
                let mut state = State::default();
                state.import_dialog.open = true;
                state.import_dialog.sessions = empty.then(Vec::new);
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
                fonts.set_font_smoothing(smoothing);
                let mut rt = rune::Runtime::with_text(
                    state, |s, cx| view_at(s, &Palette::new(cx.system_dark()), 1_795_961_600_000),
                    (250.0, 650.0), rune::Env::new(dark, 1.0), fonts,
                );
                rt.frame(0.0);
                let message = info(&rt, if empty { "import-dialog-empty" } else { "import-dialog-loading" });
                assert!(message.rect[3] > type_::BODY.size * 2.0, "the paragraph needs more than one line: {:?}", message.rect);
                assert_eq!(message.text_color, Some(Look::new(dark).c("text-muted")));
            }
        }
    }
}

#[test]
fn import_dialog_footer_close_dismisses_the_dialog() {
    // case: ImportDialog.tsx:130 calls onCancel from the footer's Close button.
    let mut rt = runtime();
    press(&mut rt, "import-dialog-close");
    assert!(!rt.state.import_dialog.open);
}

#[test]
fn import_dialog_runtime_marks_inherit_ink_except_for_the_claude_mark() {
    // case: ImportDialog.tsx:105; RuntimeMark.tsx:60–63; shell.css:24–29, 409–417.
    for dark in [false, true] {
        let mut state = State::default();
        let mut codex = session("b");
        codex.runtime = ImportRuntime::Codex;
        state.import_dialog.sessions = Some(vec![session("a"), codex]);
        let mut rt = rune::Runtime::new(
            state, |s, cx| view_at(s, &Palette::new(cx.system_dark()), 1_795_961_600_000),
            (800.0, 700.0), rune::Env::new(dark, 1.0),
        );
        rt.frame(0.0);
        let look = Look::new(dark);
        assert_eq!(info(&rt, "import-dialog-mark-0").text_color, Some(look.c("mark-claude")));
        assert_eq!(info(&rt, "import-dialog-mark-1").text_color, Some(look.c("text-primary")));
    }
}

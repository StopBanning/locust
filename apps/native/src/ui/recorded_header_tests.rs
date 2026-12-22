//! App.tsx:10255–10358, shell.css:409–421,610–679: the actual workroom's two different rows.
use super::*;

fn state() -> State {
    let mut s = crate::messages::tests_live_state();
    s.browser.initialized = true;
    s.scene_live_now_ms = Some(1_762_620_240_000);
    let pane = s.ledger.as_mut().unwrap();
    pane.header.id = LEDGER_TARGET.into();
    pane.header.runtime = Some("codex".into());
    pane.header.model = Some("gpt-6.1-sol".into());
    pane.conversation.turns = vec![("You".into(), "locust.tv".into())];
    pane.items = vec![ledger::Item::User("locust.tv".into())];
    pane.snapshot.tip = "parity-job75-header".into();
    pane.snapshot.running = false;
    pane.snapshot.failed = false;
    pane.snapshot.interrupted = false;
    pane.snapshot.run_end = Some(ledger::RunEnd::Completed);
    pane.snapshot.live = None;
    pane.snapshot.cost = None;
    pane.snapshot.turn_metas = vec![ledger::Metadata {
        mission_id: pane.snapshot.tip.clone(), runtime: "claude".into(), model: "sonnet".into(),
        cwd: Some("/work/locust.tv".into()), ..Default::default()
    }];
    s
}

fn window(s: State, width: f32, dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, |s,cx| thread_view_with_layout(s, &Palette::new(cx.system_dark()), Some(cx)),
        (width, 800.0), rune::Env::new(dark, 1.0), fonts);
    for _ in 0..3 { rt.frame(1.0/60.0); }
    rt
}

fn part(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("not drawn: {key}"))
}

// CSS and App.tsx fixture: no Electron test asserts the recorded Claude mark beside an anonymous title.
#[test]
fn the_anonymous_header_reads_the_recorded_runtime_upstairs_and_model_below() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let w = window(state(), 947.0, dark, smoothing);
            let title = part(&w, "thread-header-name");
            // App.tsx:10179-10192: one span, the mark inline before the runtime's name.
            let word = part(&w, "thread-header-role");
            let model = part(&w, "thread-header-route");
            assert_eq!(title.text.as_deref(), Some("locust.tv"));
            assert_eq!(word.text.as_deref(), Some("Claude Code"));
            assert_eq!(model.text.as_deref(), Some("Sonnet 5.5"));
            // The 12px mark and its 0.42em gap take room inside the line, before the words.
            // Measured with the window's own fonts: rune::text::advance reads whatever fonts this process noted last,
            // which under `cargo test` is another thread's (Linux CI read 79.7 for 75.5 here).
            let words = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)
                .layout_rich("Claude Code", &[], type_::BODY, 1.0, None).full_width();
            assert!((word.rect[2] - (12.0 + 0.42 * 13.0 + words)).abs() < 1.0, "{:?} for {words}", word.rect);
            assert!(title.rect[0] < word.rect[0]);
            assert!(word.rect[1] + word.rect[3] <= model.rect[1] + 0.5);
            assert_eq!(word.text_color.unwrap(), crate::look::controls::Look::new(dark).c("text-muted"));
        }
    }
}

// case: gives the header's name the room beside the face, and in a narrow header the name before the role
#[test]
fn the_narrow_workroom_gives_the_name_the_room_before_the_role() {
    for (width, narrow) in [(600.0, true), (601.0, false), (947.0, false)] {
        let mut s = state();
        let long = "An unusually long conversation name ".repeat(8);
        let pane = s.ledger.as_mut().unwrap();
        pane.header.name = long.clone();
        pane.conversation.turns[0].1 = long.clone();
        pane.items[0] = ledger::Item::User(long.clone());
        pane.snapshot.turn_metas[0].prompt = long.clone();
        let rt = window(s, width, true, rune::FontSmoothing::Off);
        assert_eq!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("thread-header-role")), !narrow);
        let name = part(&rt, "thread-header-name");
        let line = part(&rt, "thread-header-titleline");
        assert!(name.text.as_deref().unwrap_or("").starts_with("An unusually"), "{name:?}");
        let expected_width = line.rect[2] * if narrow { 1.0 } else { 0.6 };
        assert!((name.rect[2] - expected_width).abs() < 1.0,
            "header {width}: name {:?}, line {:?}, expected {expected_width}", name.rect, line.rect);

        // The Electron case's last rule (:66), shell.css:681: Commit is its icon there, under the same name and title.
        let mut s = state();
        s.commit.changes = Some(("/work/locust.tv".into(), crate::folder_commit::FolderChanges::Changes {
            branch: "main".into(),
            files: vec![crate::folder_commit::ChangedFile {
                path: "src/cart.ts".into(), status: crate::folder_commit::ChangeStatus::Modified,
            }],
            remote: None,
        }));
        let rt = window(s, width, true, rune::FontSmoothing::Off);
        let commit = part(&rt, "commit-header");
        assert_eq!((commit.role, commit.label.as_deref()), ("button", Some("Commit")), "header {width}");
        assert_eq!(commit.help.as_deref(), Some("1 file changed in this folder and not committed"));
        assert_eq!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Commit")), !narrow,
            "header {width}: the word on the Commit button");
        // .lc-button (shell.css:686-690): 12 of padding and a 1px border on each side of the 13px icon.
        assert_eq!((commit.rect[2] - 39.0).abs() < 0.5, narrow, "header {width}: {:?}", commit.rect);
    }
}

#[test]
fn the_header_leaves_an_account_default_unspoken_and_names_a_model_of_your_own() {
    for (model, top, bottom) in [("account-default","Claude Code",""), ("own-0123abcd/local","Your model","local")] {
        let mut s = state();
        s.ledger.as_mut().unwrap().snapshot.turn_metas[0].model = model.into();
        let rt = window(s, 947.0, true, rune::FontSmoothing::Off);
        assert_eq!(part(&rt,"thread-header-role").text.as_deref(), Some(top));
        let lower = rt.elements().into_iter().filter(|e| !e.exiting)
            .find(|e| e.key.as_deref() == Some("thread-header-route")).and_then(|e| e.text).unwrap_or_default();
        assert_eq!(lower.to_lowercase(), bottom);
        if bottom.is_empty() {
            assert_eq!(part(&rt, "thread-header-mission").rect[3], 0.0, "a default without news takes no second line");
        }
    }
}

#[test]
fn render_job75_header_evidence() {
    let Ok(path) = std::env::var("JOB75_HEADER_PNG") else { return };
    let theme = std::env::var("JOB75_HEADER_THEME").unwrap_or_else(|_| "dark".into());
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..AppSpec::new("Recorded header", (947.0, 620.0), state,
           |s, cx| thread_view_with_layout(s, &Palette::new(cx.system_dark()), Some(cx)))
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap",&path,"--crop","thread-header-who","--scale","1","--at","0","--theme",&theme].map(str::to_owned).into()
    ));
}

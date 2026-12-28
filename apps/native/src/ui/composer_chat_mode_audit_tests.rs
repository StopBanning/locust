//! Live composer Chat Mode menu, including the out-of-flow mount above the chip.
use super::*;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPOSER: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");

fn run_windows(mut check: impl FnMut(&mut rune::Runtime<State>, bool)) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for (w, h) in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                let mut s = State::default();
                crate::scenes::empty_scene(&mut s);
                s.browser.initialized = true;
                s.appearance = Some(dark);
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = rune::Runtime::with_text(s, crate::view, (w, h), rune::Env::new(dark, 1.0), fonts);
                rt.settle_all();
                rt.frame(0.0);
                check(&mut rt, dark);
            }
        }
    }
}

fn node(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} must be in the drawn composer"))
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    for _ in 0..12 { rt.frame(1.0 / 60.0); }
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} must be on screen"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(1.0 / 60.0); }
}

fn css_rule<'a>(source: &'a str, selector: &str) -> &'a str {
    let rule = source.lines().position(|line| line.trim() == format!("{selector} {{")).unwrap();
    let offset = source.lines().take(rule).map(|line| line.len() + 1).sum::<usize>();
    source[offset..].split_once('}').unwrap().0
}

// case: Composer.tsx:505–507,2428 names and descriptions for Direct, Compare and Blind
#[test]
fn chat_mode_menu_uses_electrons_name_and_explains_its_three_local_choices() {
    run_windows(|rt, _| {
        assert_eq!(node(rt, "compare-mode-chip").help.as_deref(), Some("Chat with one model at a time"));
        click(rt, "compare-mode-chip");
        assert_eq!(node(rt, "compare-mode-menu").label.as_deref(), Some("Direct or compare"));
        assert!(COMPOSER.contains("aria-label=\"Direct or compare\""));
        for (name, desc) in [
            ("Direct", "Chat with one model at a time"),
            ("Compare", "Two or three models of your choice, side by side"),
            ("Blind", "Compare with the names hidden until you keep one"),
        ] {
            assert!(COMPOSER.contains(desc), "{name} description belongs to Electron");
            let item = node(rt, &format!("compare-mode-{}", name.to_lowercase()));
            assert_eq!(item.role, "menuitemradio");
            assert_eq!(item.label.as_deref(), Some(name));
            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(desc)), "{name} description missing");
        }
        for label in ["Cloud computer", "Background"] {
            assert!(!rt.elements().iter().any(|e| e.role == "menuitemradio" && e.label.as_deref() == Some(label)),
                "never show a launch choice the window cannot run: {label}");
        }
    });
}

// case: Composer.tsx:2480–2485 the choice glyphs lead the text; the check is beside the chosen words
#[test]
fn chat_mode_choice_glyphs_lead_and_the_check_follows_the_selected_row() {
    run_windows(|rt, _| {
        click(rt, "compare-mode-chip");
        for choice in ["direct", "compare", "blind"] {
            let key = format!("compare-mode-{choice}");
            let item = node(rt, &key).rect;
            let glyph = node(rt, &format!("{key}-glyph")).rect;
            assert_eq!((glyph[2], glyph[3]), (15.0, 15.0), "{choice} glyph takes 15px");
            assert!((glyph[0] - item[0] - 12.0).abs() < 0.5 && (glyph[1] - item[1] - 12.0).abs() < 0.5,
                "{choice} glyph starts at the row's leading inset");
        }
        let glyph = node(rt, "compare-mode-direct-glyph").rect;
        let check = node(rt, "compare-mode-direct-check").rect;
        assert_eq!((check[2], check[3]), (13.0, 13.0));
        assert!(check[0] > glyph[0] + glyph[2]);
        assert!(rt.find("compare-mode-blind-check").is_none());
        click(rt, "compare-mode-blind");
        assert_eq!(rt.state.compare.composer_mode, CompareComposerMode::Blind);
    });
}

// case: shell.css:13389–13418 the menu is a 306px absolute box and its rows start just inside the border
#[test]
fn chat_mode_mount_stays_above_its_chip_without_moving_the_message_box() {
    assert!(css_rule(SHELL, ".lc-menu").contains("width: 306px;"));
    assert!(css_rule(SHELL, ".lc-menu").contains("border-radius: 11px;"));
    run_windows(|rt, dark| {
        let before = node(rt, "composer-box").rect;
        click(rt, "compare-mode-chip");
        let menu = node(rt, "compare-mode-menu");
        let chip = node(rt, "compare-mode-chip");
        let row = node(rt, "compare-mode-direct");
        assert_eq!(menu.rect[2], 306.0, "menu outer width");
        assert_eq!(menu.radius, 11.0);
        assert_eq!(menu.border_width, 1.0);
        let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() < 0.6, "{what}: {a} vs {b}");
        near(menu.rect[0], chip.rect[0], "menu meets the chip on the left");
        near(menu.rect[1] + menu.rect[3] + 8.0, chip.rect[1], "menu sits one space-4 above its chip");
        near(row.rect[0], menu.rect[0] + 1.0, "no extra inner padding");
        near(row.rect[1], menu.rect[1] + 1.0, "the first row starts inside the border");
        assert_eq!(row.radius, 0.0);
        let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Direct"))
            .expect("the Direct menu row draws its name");
        assert!((title.rect[3] - 21.7).abs() < 0.5, "name inherits 1.55 leading at 14px: {}", title.rect[3]);
        assert_eq!(menu.fill, crate::look::controls::Look::new(dark).c("bg-raised-2"));
        assert_eq!(node(rt, "composer-box").rect, before, "no menu height in the composer's flow");
    });
}

// case: shell.css:13413,13416–13418 the row fades to the strong hover surface and then rests
#[test]
fn chat_mode_row_hover_moves_and_stops_at_the_electron_tone() {
    assert!(css_rule(SHELL, ".lc-menu__item:hover").contains("var(--lc-hover-surface-strong)"));
    run_windows(|rt, dark| {
        click(rt, "compare-mode-chip");
        let key = "compare-mode-direct";
        // Start explicitly away from every row; the chip's old center isn't a hover sample.
        rt.pointer_move(1.0, 1.0);
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        let resting = node(rt, key).hover;
        assert_eq!(resting, 0.0);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.035);
        let during = node(rt, key).hover;
        assert!(during > 0.0 && during < 1.0, "the hover is part-way through at 35ms: {during}");
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        let tone = crate::look::controls::Look::new(dark).c("hover-surface-strong");
        assert_eq!(rt.painted_fill(key).map(|c| c.hex()), Some(tone.hex()), "the settled row paints the strong surface");
        assert_eq!(node(rt, key).hover, 1.0);
        // The starters drawn under the open menu stay as they were: `:hover` goes to what the pointer can reach.
        let lit: Vec<_> = rt.elements().into_iter()
            .filter(|e| e.hover > 0.0 && e.key.as_deref().is_some_and(|k| k.starts_with("idle-starter")))
            .filter_map(|e| e.key).collect();
        assert!(lit.is_empty(), "lit under the menu: {lit:?}");
        rt.pointer_move(1.0, 1.0);
        rt.frame(0.0);
        rt.frame(0.035);
        assert!(node(rt, key).hover > 0.0);
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        assert_eq!(node(rt, key).hover, resting);
        assert!(!rt.frame(1.0 / 60.0), "the finished hover does not keep the window drawing");
    });
}

// case: App.tsx:11029–11040; Composer.tsx:2428–2438,2458–2463,2480–2485: say a refusal on the Cloud row and its press.
#[test]
fn another_runtime_names_why_cloud_cannot_be_picked_here() {
    let source = include_str!("../../../desktop/src/renderer/src/App.tsx");
    let reason = source.split_once("refusal: 'Cloud runs on ").unwrap().1.split_once("'").unwrap().0;
    let reason = format!("Cloud runs on {reason}");
    run_windows(|rt, _| {
        rt.update(|s, _| {
            let id = composer_target(s).unwrap().teammate.id.clone();
            crate::pick_composer_model(s, &id, TurnPick { runtime: Some("cursor".into()), model: "cursor-model".into(), effort: None, account: None });
        });
        click(rt, "compare-mode-chip");
        let cloud = node(rt, "compare-mode-cloud");
        assert_eq!(cloud.label.as_deref(), Some("Cloud"));
        assert!(rt.find("compare-mode-cloud-check").is_none());
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(reason.as_str())));
        click(rt, "compare-mode-cloud");
        assert_eq!(rt.state.composer_note.as_deref(), Some(reason.as_str()));
        assert!(!rt.state.compare.mode_menu);
        assert!(!rt.state.cloud.on && !rt.state.cloud.codex.on);
    });
}

struct BackgroundFixtureDir(std::path::PathBuf);

impl BackgroundFixtureDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("locust-bg-composer-{}-{}", std::process::id(),
            locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path { &self.0 }
}

impl Drop for BackgroundFixtureDir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[test]
fn claude_background_choice_mounts_on_the_real_composer_and_presses_send_without_a_local_flight() {
    // case: App.tsx:10980–10993 supplies Background only to Claude, opens the panel, and closes Cloud.
    // Composer.tsx:1150–1153,2430–2449 draws its row and selected placeholder.
    // App.tsx:5064–5089 / main/index.ts:6090–6120 dispatches it as a background receipt, not a normal turn.
    use locust_core::claude_background::{BackgroundSandbox, StartBackgroundOutcome};
    let dir = BackgroundFixtureDir::new();
    let store = store::Store::new(dir.path().join("native"), dir.path().join("electron")).unwrap();
    let mut s = State::default();
    crate::scenes::empty_scene(&mut s);
    s.demo = false;
    s.teammates[s.selected].runtime = Some("claude".into());
    crate::scenes::seed_picture_agents(&mut s);
    s.data = Some(store);
    s.browser.initialized = true;
    s.home.folder_path = Some(dir.path().to_string_lossy().into_owned());
    let id = composer_target(&s).unwrap().teammate.id.clone();
    let model = "claude-sonnet-4-6";
    s.models.insert(id.clone(), vec![engine::Models {
        teammate: None, runtime: "claude".into(), model: None, effort: None,
        models: vec![engine::Model { id: model.into(), name: "Claude Sonnet 4.6".into(), efforts: vec!["medium".into()] }],
    }]);
    crate::pick_composer_model(&mut s, &id, TurnPick {
        runtime: Some("claude".into()), model: model.into(), effort: Some("medium".into()),
        account: Some(Some("a_fixture".into())),
    });
    crate::pick_composer_mode(&mut s, "approve-each".into());
    let (sent, received) = std::sync::mpsc::channel();
    let refusal = "Claude Code has not been told to trust this folder, so it will not work here in the background yet. Open Claude Code in this folder once, answer its question, then send again.";
    s.background_runs.start_fixture = Some(Arc::new(move |request| {
        sent.send(request).unwrap();
        StartBackgroundOutcome::Refused { message: refusal.into(), needs_trust: true }
    }));
    let mut rt = rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0));
    rt.settle_all();
    rt.frame(0.0);
    click(&mut rt, "compare-mode-chip");
    assert_eq!(node(&rt, "compare-mode-background").label.as_deref(), Some("Background"));
    assert!(COMPOSER.contains(crate::background_runs::DESCRIPTION));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(crate::background_runs::DESCRIPTION)));
    assert!(rt.find("compare-mode-computer").is_none(), "no nonfunctional Codespace launch row");
    click(&mut rt, "compare-mode-background");
    assert!(rt.state.background_runs.open);
    assert!(crate::background_runs::chosen(&rt.state));
    assert_eq!(node(&rt, "compare-mode-chip").label.as_deref(), Some("Chat mode: Background"));
    assert!(COMPOSER.contains(crate::background_runs::PLACEHOLDER));
    assert_eq!(crate::composer_wiring::composer_placeholder(&rt.state), crate::background_runs::PLACEHOLDER);
    rt.update(|s, _| s.draft.replace_text("Review my changes"));
    click(&mut rt, "send");
    let asked = received.recv_timeout(std::time::Duration::from_secs(2)).expect("background start through the composer send boundary");
    assert_eq!(asked.prompt, "Review my changes");
    assert_eq!(asked.folder, dir.path().to_string_lossy());
    assert_eq!(asked.sandbox, BackgroundSandbox::WorkspaceWrite);
    assert!(asked.ask_each);
    assert_eq!(asked.model.as_deref(), Some(model));
    assert_eq!(asked.effort.as_deref(), Some("medium"));
    assert_eq!(asked.account.as_deref(), Some("a_fixture"));
    assert!(!rt.state.sending.is_pending() && rt.state.flight.is_none());
    assert!(rt.state.draft.text.is_empty());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while crate::background_runs::pending(&rt.state) {
        rt.update(|s, tx| { crate::background_runs::poll(s, 0.0, tx); });
        assert!(std::time::Instant::now() < deadline, "background refusal never landed");
        std::thread::yield_now();
    }
    assert_eq!(rt.state.draft.text, "Review my changes");
    let note = rt.state.background_runs.note.as_ref().unwrap();
    assert_eq!(note.text, refusal);
    assert!(note.set_up);
}

#[test]
fn background_send_leaves_other_boxes_alone_and_does_not_replace_an_active_start() {
    // case: Composer.tsx:1320–1340 restores the originating draft on refusal, and
    // App.tsx:5087–5089 clears the selected Background destination on success.
    use locust_core::claude_background::{BackgroundRun, BackgroundState, StartBackgroundOutcome};
    let dir = BackgroundFixtureDir::new();
    let mut s = State::default();
    crate::scenes::empty_scene(&mut s);
    s.demo = false;
    s.teammates[s.selected].runtime = Some("claude".into());
    crate::scenes::seed_picture_agents(&mut s);
    s.data = Some(store::Store::new(dir.path().join("native"), dir.path().join("electron")).unwrap());
    s.home.folder_path = Some(dir.path().to_string_lossy().into_owned());
    let id = composer_target(&s).unwrap().teammate.id.clone();
    crate::pick_composer_model(&mut s, &id, TurnPick {
        runtime: Some("claude".into()), model: "account-default".into(), effort: None, account: None,
    });
    s.draft.replace_text("Give it to Claude");
    let (sent, received) = std::sync::mpsc::channel();
    s.background_runs.start_fixture = Some(Arc::new(move |request| {
        sent.send(request.prompt.clone()).unwrap();
        StartBackgroundOutcome::Started(BackgroundRun {
            account: None, id: "background-fixture".into(), session_id: None,
            folder: request.folder, prompt: request.prompt, started_at: "2026-12-20T00:00:00Z".into(),
            conversation: None, teammate_id: None, model: None, state: BackgroundState::Working,
            waiting_for: None, name: None, brought_in: None, not_brought_in: None,
        })
    }));
    crate::background_runs::choose(&mut s, true);
    s.flight = Some(Flight { teammate_id: id, conversation_id: None, header: None, after_tip: None, message: None });
    crate::composer_wiring::submit_composer(&mut s, &mut Tx::default(), false);
    assert!(received.try_recv().is_err());
    assert!(!crate::background_runs::pending(&s));
    assert_eq!(s.draft.text, "Give it to Claude");
    s.flight = None;
    let (_read_never_completes, obsolete_read) = std::sync::mpsc::channel();
    s.background_runs.agents_answer = Some(obsolete_read);
    crate::composer_wiring::submit_composer(&mut s, &mut Tx::default(), false);
    assert!(s.background_runs.agents_answer.is_none(), "a background list must not consume Send");
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(2)).unwrap(), "Give it to Claude");
    s.draft.replace_text("Someone's next draft");
    crate::composer_wiring::submit_composer(&mut s, &mut Tx::default(), false);
    assert_eq!(s.draft.text, "Someone's next draft");
    assert_eq!(s.composer_note.as_deref(), Some("Your background turn is still starting. Send this in a moment."));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while crate::background_runs::pending(&s) {
        crate::background_runs::poll(&mut s, 0.0, &mut Tx::default());
        assert!(std::time::Instant::now() < deadline, "background receipt never landed");
        std::thread::yield_now();
    }
    assert_eq!(s.draft.text, "Someone's next draft");
    assert_eq!(s.background_runs.runs[0].id, "background-fixture");
    assert!(!crate::background_runs::chosen(&s));
}

#[test]
fn a_background_launch_with_a_missing_named_account_refuses_instead_of_switching_accounts() {
    // case: App.tsx:5068–5075 and main/index.ts:6103–6117 forward the chosen named account
    // through the same start, never changing it to the machine's sign-in.
    use locust_core::claude_background::BackgroundHost;
    let dir = BackgroundFixtureDir::new();
    let store = store::Store::new(dir.path().join("native"), dir.path().join("electron")).unwrap();
    let account = Some("a_missing_for_background");
    let refused = native::account_launch_env(&store, "claude", account).unwrap_err();
    let watcher = native::background_runs_for_with_program(
        &store, "/__locust_never_run_a_different_background_account__", vec![], vec![],
    );
    let result = watcher.host().run_claude(&["--bg".into()], dir.path(), account);
    assert_ne!(result.code, 0);
    assert_eq!(result.stderr, refused, "stop at account authority before reaching the executable");
}

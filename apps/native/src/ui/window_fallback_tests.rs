use super::*;
use rune::{Env, Runtime};
use std::sync::Arc;

fn window() -> Runtime<State> {
    let spec = main_window_spec((850.0, 570.0));
    Runtime::new((spec.init)(), spec.view, spec.size, Env::new(true, 1.0))
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

// case: draws its children while nothing has failed
#[test]
fn the_main_entry_draws_its_app_without_a_failure() {
    let mut rt = window();
    rt.frame(0.0);
    assert!(rt.find("app-body").is_some());
    assert!(rt.find("window-failed").is_none());
}

// case: once a render throws, says what happened and offers the reload
#[test]
fn a_fault_replaces_the_window_and_has_no_native_panic_details() {
    let mut rt = window();
    rt.frame(0.0);
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    assert_eq!(
        words(&rt),
        [
            "Locust could not draw this window",
            "Your conversations and teammates are saved. Reloading draws the window again.",
            "Reload the window",
        ],
    );
    assert!(rt.find("app-body").is_none());
    assert!(rt.find("window-reload").is_some());
}

#[test]
fn unrelated_redraws_do_not_try_the_failed_view_again() {
    let mut rt = window();
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    rt.update(|s, _| s.appearance = Some(false));
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());
    assert!(rt.find("app-body").is_none());
}

// The child owns its profile and does not start the app's process-wide hosts.
fn isolated_store(test: &str) -> Option<store::Store> {
    const CHILD: &str = "LOCUST_WINDOW_FALLBACK_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = std::env::temp_dir().join(format!("locust-window-fallback-{}-{test}", std::process::id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .env("LOCUST_NATIVE_ENGINE", "1")
            .env("LOCUST_NATIVE_DATA", root.join("native"))
            .env("LOCUST_ELECTRON_DATA", root.join("electron"))
            .status().unwrap();
        let _ = std::fs::remove_dir_all(root);
        assert!(status.success(), "isolated main window profile test: {test}");
        return None;
    }
    Some(store::Store::local().unwrap())
}

fn saved_row() -> composer::QueuedRow {
    composer::QueuedRow {
        id: "waiting-new-profile".into(),
        key: "mission-saved".into(),
        text: "a queued draft stays on disk".into(),
        origin: composer::Origin::Person,
        attachments: Vec::new(), issue: None, restored: false,
        held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    }
}

fn wait_for_queue_read(rt: &mut Runtime<State>, wake: &std::sync::mpsc::Receiver<()>, what: &str) {
    assert!(rt.state.queue_io.reading(), "{what} never started the saved-queue read");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.queue_io.reading() {
        // Other startup jobs share this waker; only the real queue poll can finish the read.
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(!left.is_zero(), "{what}: saved-queue read did not finish");
        wake.recv_timeout(left).unwrap_or_else(|e| panic!("{what}: saved-queue read did not finish: {e}"));
        rt.update(|s, tx| { crate::composer_wiring::poll_queue_io(s, tx); });
    }
    rt.frame(0.0);
}

#[test]
fn reload_reads_saved_state_and_keeps_the_browser_host() {
    // case: WindowFallback.tsx:37; conversationQueue.ts:15–20; a-restored-queue-waits-for-send.test.ts:21 — Reload reads, but does not send, the saved queue.
    let Some(store) = isolated_store("window_fallback::tests::reload_reads_saved_state_and_keeps_the_browser_host") else { return; };
    let (wake, ready) = std::sync::mpsc::channel();
    let mut rt = window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(move || { let _ = wake.send(()); }), false);
    });
    let browser = rt.state.browser.host.clone();
    rt.update(|s, _| {
        use locust_core::updates::{NoFeedUpdater, app_update_service};
        s.settings_panel.update_service = Some(app_update_service(None, |_| None::<NoFeedUpdater>, "9.9.9", Arc::new(|| 0), Arc::new(|_| {})));
        s.draft.replace_text("old window state");
        s.window_fallback.fail_next.set(true);
    });
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());

    // A saved change between the fault and Reload proves we do not just retry the same State.
    let mut prefs = workspace_settings::load_appearance(&store);
    prefs.theme = workspace_settings::ThemeChoice::Light;
    workspace_settings::save_appearance(&store, prefs).unwrap();
    composer::write_queue(&store, &[saved_row()]).unwrap();
    let (x, y) = rt.find("window-reload").expect("Reload button on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);

    assert!(rt.find("window-failed").is_none());
    assert!(rt.find("app-body").is_some());
    assert_eq!(rt.state.appearance, Some(false));
    assert_eq!(rt.state.engine, Some(Kind::Native), "Reload does not replace the running engine");
    assert_eq!(rt.state.draft.text, "old window state");
    wait_for_queue_read(&mut rt, &ready, "Reload");
    assert_eq!(rt.state.queue_rows.len(), 1);
    assert_eq!(rt.state.queue_rows[0].text, "a queued draft stays on disk");
    assert!(rt.state.queue_rows[0].restored, "a reload does not auto-send the saved draft");
    assert_eq!(composer::read_queue(&store).unwrap()[0].text, "a queued draft stays on disk");
    assert!(Arc::ptr_eq(&browser, &rt.state.browser.host));
    let updates = rt.state.settings_panel.update_service.as_ref().expect("Reload keeps the update service");
    assert_eq!(updates.state().current_version, "9.9.9", "the same one, so nothing looks for updates twice");
    assert_eq!(workspace_settings::load_appearance(&store), prefs);
}

// case: useConversationQueue.ts:9–18; conversationQueue.ts:15–19 — mounting starts the real disk read and publishes restored rows.
#[test]
fn starting_the_window_reads_its_saved_queue_without_a_send() {
    let Some(store) = isolated_store("window_fallback::tests::starting_the_window_reads_its_saved_queue_without_a_send") else { return; };
    let expected = saved_row();
    composer::write_queue(&store, &[expected.clone()]).unwrap();
    let (wake, ready) = std::sync::mpsc::channel();
    let mut rt = window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(move || { let _ = wake.send(()); }), true);
    });
    wait_for_queue_read(&mut rt, &ready, "the window's startup");
    let [restored] = rt.state.queue_rows.as_slice() else { panic!("startup did not restore exactly one row"); };
    assert_eq!(restored.id, expected.id);
    assert_eq!(restored.key, expected.key);
    assert_eq!(restored.text, expected.text);
    assert!(restored.restored);
    assert!(rt.state.flight.is_none());
    assert!(!rt.state.sending.is_pending());
    assert_eq!(composer::read_queue(&store).unwrap()[0].id, expected.id);
}

#[test]
fn a_failed_window_does_not_poll_its_hidden_tools() {
    let mut rt = window();
    rt.update(|s, _| {
        s.demo = true;
        s.browser.initialized = true;
        s.window_fallback.fail_next.set(true);
    });
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());
    let poll = main_window_spec((850.0, 570.0)).poll.unwrap();
    rt.update(|s, tx| {
        let before = s.frame_clock;
        assert!(!poll(s, 42.0, tx));
        assert_eq!(s.frame_clock, before, "the hidden main view was not polled");
    });
}

#[test]
fn the_recovery_screen_centres_its_single_outlined_button() {
    // Source-only look check: Electron shell.css:23019–23065 and tokens.css:223,231,234,583.
    let mut rt = window();
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    let all = rt.elements();
    let node = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let screen = node("window-failed");
    let button = node("window-reload");
    assert_eq!(screen.role, "alert");
    assert_eq!(screen.rect[2..], [850.0, 570.0]);
    assert_eq!(button.role, "button");
    assert_eq!(button.opacity, 1.0, "the recovery control shows in the first frame");
    assert!(button.focusable);
    assert_eq!(button.radius, 7.0);
    assert_eq!(button.border_width, 1.0);
    let centered = |rect: [f32; 4]| (rect[0] + rect[2] / 2.0 - 425.0).abs() < 0.5;
    assert!(centered(node("window-failed-title").rect));
    assert!(centered(node("window-failed-body").rect));
    assert!(centered(button.rect));
    assert!(node("window-failed-title").rect[1] < node("window-failed-body").rect[1]);
    assert!(node("window-failed-body").rect[1] < button.rect[1]);
    assert_eq!(all.iter().filter(|e| e.role == "button").count(), 1);
}

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/WindowFallback.tsx");
const SCREEN: &str = ".lc-windowfailed";
const TITLE: &str = ".lc-windowfailed__title";
const BODY: &str = ".lc-windowfailed__body";
const BUTTON: &str = ".lc-windowfailed__reload";
const SIZE: (f32, f32) = (850.0, 570.0);

fn electron_rule(selector: &str, property: &str) -> &'static str {
    let opener = format!("\n{selector} {{");
    let (_, rest) = CSS.split_once(&opener).expect(selector);
    let (declarations, _) = rest.split_once('}').expect(selector);
    declarations.lines().find_map(|line| {
        let (name, value) = line.trim().split_once(':')?;
        (name == property).then_some(value.trim().trim_end_matches(';'))
    }).expect(property)
}

fn electron_token(value: &str) -> &str {
    value.strip_prefix("var(--lc-").and_then(|s| s.strip_suffix(')')).expect(value)
}

fn px(value: &str) -> f32 {
    value.strip_suffix("px").expect(value).parse().expect(value)
}

fn node(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.6, "{actual} vs Electron's {expected}");
}

fn window_with_fonts(dark: bool) -> Runtime<State> {
    let spec = main_window_spec(SIZE);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    Runtime::with_text((spec.init)(), spec.view, spec.size, Env::new(dark, 1.0), fonts)
}

#[test]
fn the_failed_main_view_uses_electrons_words_geometry_and_both_palettes() {
    // WindowFallback.tsx:30–39, shell.css:23019–23065, tokens.css:453,496,500,576,579.
    // Mounted through the same main-window AppSpec view selected by main_window_app.
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let jsx_text = |class: &str| {
        let opener = format!("className=\"{class}\"");
        let (_, after_class) = COMPONENT.split_once(&opener).expect(class);
        let (_, after_tag) = after_class.split_once(if class == "lc-windowfailed__reload" { "}>"} else { ">" }).unwrap();
        after_tag.split_once('<').unwrap().0.trim()
    };
    let title = jsx_text("lc-windowfailed__title");
    let body = jsx_text("lc-windowfailed__body");
    let button_words = jsx_text("lc-windowfailed__reload");
    for dark in [true, false] {
        let tokens = crate::look::tokens(dark);
        let color = |selector: &str, property: &str| {
            tokens.color(electron_token(electron_rule(selector, property)))
        };
        let size = |selector: &str, property: &str| {
            tokens.px(electron_token(electron_rule(selector, property)))
        };
        let mut rt = window_with_fonts(dark);
        rt.frame(0.0);
        assert!(rt.find("app-body").is_some());
        rt.update(|s, _| s.window_fallback.fail_next.set(true));
        rt.frame(0.016);

        assert_eq!(words(&rt), [title, body, button_words]);
        assert!(rt.state.window_fallback.failed());
        assert!(rt.find("app-body").is_none());
        let root = node(&rt, "window-failed");
        let heading = node(&rt, "window-failed-title");
        let paragraph = node(&rt, "window-failed-body");
        let button = node(&rt, "window-reload");
        let button_label = rt.elements().into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(button_words)).unwrap();
        assert_eq!(root.role, "alert");
        assert_eq!(root.rect, [0.0, 0.0, SIZE.0, SIZE.1]);
        assert_eq!(root.fill, color(SCREEN, "background"));
        assert_eq!((heading.role, heading.level), ("heading", Some(1)));
        assert_eq!(heading.text_color, Some(color(SCREEN, "color")));
        assert_eq!(paragraph.text_color, Some(color(BODY, "color")));
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some(button_words));
        assert!(button.focusable);
        assert_eq!(button.fill, color(BUTTON, "background"));
        assert_eq!(button_label.text_color, Some(color(BUTTON, "color")));
        assert_eq!(button.radius, size(BUTTON, "border-radius"));
        let mut border_css = electron_rule(BUTTON, "border").split_whitespace();
        assert_eq!(button.border_width, px(border_css.next().unwrap()));
        assert_eq!(border_css.next(), Some("solid"));
        assert_eq!(button.border, tokens.color(electron_token(border_css.next().unwrap())));

        let gap = size(SCREEN, "gap");
        near(paragraph.rect[1] - (heading.rect[1] + heading.rect[3]), gap);
        near(button.rect[1] - (paragraph.rect[1] + paragraph.rect[3]), gap);
        for rect in [heading.rect, paragraph.rect, button.rect] {
            near(rect[0] + rect[2] / 2.0, SIZE.0 / 2.0);
        }
        near((heading.rect[1] + button.rect[1] + button.rect[3]) / 2.0, SIZE.1 / 2.0);

        let mut font_system = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let title_weight = electron_rule(TITLE, "font-weight").parse().unwrap();
        let title_font = rune::TextStyle { size: size(TITLE, "font-size"), weight: title_weight, ..crate::look::type_::BODY };
        near(heading.rect[2], font_system.measure(title, title_font, 1.0).0);
        // Both the h1 and the button inherit body’s unitless leading (shell.css:25,23053).
        let leading = tokens.raw(electron_token(electron_rule("body", "line-height"))).parse::<f32>().unwrap();
        near(heading.rect[3], size(TITLE, "font-size") * leading);
        let max_chars = electron_rule(BODY, "max-width").strip_suffix("ch").unwrap().parse::<f32>().unwrap();
        let body_size = size(BODY, "font-size");
        let body_font = rune::TextStyle { size: body_size, ..crate::look::type_::BODY };
        let measure = max_chars * font_system.measure("0", body_font, 1.0).0;
        assert!(paragraph.rect[2] <= measure + 0.6, "body must keep Electron's {max_chars}ch measure");
        let line_height = electron_rule(BODY, "line-height").parse::<f32>().unwrap() * body_size;
        near(paragraph.rect[3], 2.0 * line_height);
        let [pad_y, pad_x] = electron_rule(BUTTON, "padding").split_whitespace().map(px)
            .collect::<Vec<_>>().try_into().unwrap();
        near(button_label.rect[0] - button.rect[0], pad_x + button.border_width);
        near(button_label.rect[1] - button.rect[1], pad_y + button.border_width);
        near(button.rect[3], size(BUTTON, "font-size") * leading + 2.0 * (pad_y + button.border_width));
    }
}

#[test]
fn the_failed_main_window_holds_the_saved_profile_until_keyboard_reload() {
    // WindowFallback.tsx:16–26,32,37–39: keep the boundary failed until the native
    // button is activated, then discard the broken view and reload the saved profile.
    let Some(store) = isolated_store("window_fallback::tests::the_failed_main_window_holds_the_saved_profile_until_keyboard_reload") else {
        return;
    };
    composer::write_queue(&store, &[saved_row()]).unwrap();
    let prefs_before = workspace_settings::load_appearance(&store);
    let mut prefs_after = prefs_before;
    prefs_after.theme = workspace_settings::ThemeChoice::Light;
    let (wake, ready) = std::sync::mpsc::channel();
    let mut rt = window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(move || { let _ = wake.send(()); }), false);
    });
    wait_for_queue_read(&mut rt, &ready, "startup");
    assert!(rt.find("app-body").is_some());
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.016);
    assert!(rt.find("window-failed").is_some());
    assert!(rt.find("app-body").is_none());
    assert_eq!(workspace_settings::load_appearance(&store), prefs_before);
    assert_eq!(composer::read_queue(&store).unwrap()[0].id, saved_row().id);

    // The injected failure was one-shot; an ordinary redraw would now succeed were the boundary not sticky.
    workspace_settings::save_appearance(&store, prefs_after).unwrap();
    rt.update(|s, _| s.appearance = Some(true));
    rt.frame(0.032);
    assert!(rt.find("window-failed").is_some());
    assert!(rt.find("app-body").is_none());

    rt.key(rune::Key::Enter.into());
    rt.frame(0.048);
    assert!(rt.find("window-failed").is_some(), "Enter does not reload without focus");

    rt.key(rune::Key::Tab.into());
    rt.frame(0.064);
    let reload = node(&rt, "window-reload");
    assert!(reload.focused && reload.focus_visible, "Reload is reachable and visibly focused by Tab");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.080);
    assert!(rt.find("window-failed").is_none(), "Enter reloads the focused window");
    assert!(rt.find("app-body").is_some());
    assert_eq!(rt.state.appearance, Some(false), "Reload draws the saved appearance, not the failed view state");
    wait_for_queue_read(&mut rt, &ready, "keyboard Reload");
    assert_eq!(rt.state.queue_rows[0].id, saved_row().id);
    assert!(rt.state.queue_rows[0].restored);
    assert_eq!(workspace_settings::load_appearance(&store), prefs_after);
    assert_eq!(composer::read_queue(&store).unwrap()[0].id, saved_row().id);
}

#[test]
fn render_job151_fallback_evidence() {
    let Some(dir) = std::env::var_os("JOB151_FALLBACK_RENDER_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    fn panic_on_first_view() -> State {
        let state = State::default();
        state.window_fallback.fail_next.set(true);
        state
    }
    // Real main-window draw callback and fallback, without startup jobs or a running engine.
    let base = main_window_spec(SIZE);
    let app = crate::main_window_look(App::new(AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..AppSpec::new("Locust", SIZE, panic_on_first_view, base.view)
    }));
    let out = dir.join("rust-fallback.png");
    rune::tooling::headless(app, rune::tooling::Args::parse_from(vec![
        "locust-native".into(), "--snap".into(), out.to_string_lossy().into_owned(),
        "--size".into(), format!("{}x{}", SIZE.0, SIZE.1), "--theme".into(), "dark".into(),
        "--scale".into(), "1".into(), "--at".into(), "1".into(),
    ]));
    assert!(out.is_file(), "fallback capture was not written: {out:?}");
}

#[test]
fn job256_c202_reload_keeps_active_and_other_conversations_drafts_with_their_files() {
    let Some(_store) = isolated_store("window_fallback::tests::job256_c202_reload_keeps_active_and_other_conversations_drafts_with_their_files") else { return; };
    let mut rt = Box::new(window());
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(|| {}), false);
        // An empty profile's first Conversation has no selected teammate.
        // Home is the real mounted, addressed draft even before discovery.
        crate::pages::show(s, crate::pages::Page::Home);
    });
    let active = rt.state.drafts.current().expect("Home has its own draft owner");
    assert_ne!(active, "mission-parked-fixture");
    rt.update(|s, _| {
        s.draft.replace_text("The active draft");
        s.attached = vec!["active-fixture.txt".into()];
        s.from_link = true;
        s.diff_notes.waiting.push(locust_core::diff_notes::DiffNote {
            key: "made-up-note".into(), path: "a.txt".into(), line: Some(1), kind: '+', code: "x".into(), text: "a note".into(),
        });
        s.drafts.fill_at("mission-parked-fixture", "Another draft".into(), vec!["other-fixture.txt".into()]);
        s.window_fallback.fail_next.set(true);
    });
    rt.frame(0.0);
    let (x,y) = rt.find("window-reload").expect("Reload button");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_none());
    // Recovery may have mounted a different page. Visit the original box
    // through the same owner switch as a real conversation selection.
    rt.update(|s,_| {
        let previous = s.drafts.current();
        crate::composer_wiring::switch_draft_box(s, previous, Some(active.clone()));
    });
    assert_eq!(rt.state.draft.text, "The active draft");
    assert_eq!(rt.state.attached, ["active-fixture.txt"]);
    assert!(rt.state.from_link, "the warning on a link's words stays with them");
    assert_eq!(rt.state.diff_notes.waiting.len() + rt.state.diff_notes.by_conversation.values().map(Vec::len).sum::<usize>(), 1);
    rt.update(|s,_| crate::composer_wiring::switch_draft_box(s, Some(active.clone()), Some("mission-parked-fixture".into())));
    assert_eq!(rt.state.draft.text, "Another draft");
    assert_eq!(rt.state.attached, ["other-fixture.txt"]);
    rt.update(|s,_| crate::composer_wiring::switch_draft_box(s, Some("mission-parked-fixture".into()), Some(active.clone())));
    assert_eq!(rt.state.draft.text, "The active draft");
    assert_eq!(rt.state.attached, ["active-fixture.txt"]);
}


#[test]
fn job256_a1_reload_keeps_the_beta_choice_queued_behind_a_real_held_check() {
    let Some(store) = isolated_store("window_fallback::tests::job256_a1_reload_keeps_the_beta_choice_queued_behind_a_real_held_check") else { return; };
    let (svc, host) = crate::settings_panel::fake_reload_update(false, false);
    #[inline(never)]
    fn tall_window() -> Box<Runtime<State>> {
        let spec = main_window_spec((1215.0, 5000.0));
        Box::new(Runtime::new((spec.init)(), spec.view, spec.size, Env::new(true, 1.0)))
    }
    let mut rt = tall_window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native); s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(|| {}), false);
        crate::pages::show(s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        s.settings_panel.update = svc.state(); s.settings_panel.update_service = Some(svc.clone());
    });
    rt.frame(0.0);
    let click = |rt: &mut Runtime<State>, key: &str| {
        let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
    };
    click(&mut rt, "settings-update-check");
    host.active.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    click(&mut rt, "settings-update-beta-builds");
    assert!(!svc.state().every_build);
    rt.update(|s,_| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    click(&mut rt, "window-reload");
    assert!(rt.find("window-failed").is_none());
    host.finish.send(()).unwrap();
    rt.update(crate::settings_panel::wait_for_reload_update);
    assert!(svc.state().every_build);
    let file=store.root().join(locust_core::updates::UPDATE_LANE_FILE);
    assert!(locust_core::updates::read_update_lane(&file).every_build);
}

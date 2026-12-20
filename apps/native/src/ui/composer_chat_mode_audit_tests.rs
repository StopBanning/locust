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

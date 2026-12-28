//! Footer chip appearance, using the actual window and the pinned Electron CSS.
use super::*;

const CHIPS: [&str; 3] = ["mode-chip", "folder-chip", "model-chip"];

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

fn each_window(mut test: impl FnMut(&mut rune::Runtime<State>, bool, (f32, f32), rune::FontSmoothing)) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                let mut state = State::default();
                crate::scenes::empty_scene(&mut state);
                state.appearance = Some(dark);
                state.browser.initialized = true;
                let mut rt = rune::Runtime::with_text(state, crate::view, size, rune::Env::new(dark, 1.0), fonts(smoothing));
                settle(&mut rt);
                test(&mut rt, dark, size, smoothing);
            }
        }
    }
}

fn settle(rt: &mut rune::Runtime<State>) {
    rt.frame(0.0);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn item(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn lettering(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    if key == "model-chip" {
        return item(rt, "model-chip-name");
    }
    let path = item(rt, key).path + "/";
    rt.elements().into_iter().find(|e| !e.exiting && e.path.starts_with(&path) && e.text.is_some())
        .unwrap_or_else(|| panic!("{key} has words"))
}

fn muted(dark: bool) -> &'static str { if dark { "#8b9190ff" } else { "#5f6563ff" } }
fn secondary(dark: bool) -> &'static str { if dark { "#c7c3bcff" } else { "#3a3e3dff" } }

fn quiet(rt: &rune::Runtime<State>, key: &str, dark: bool) {
    let chip = item(rt, key);
    assert_eq!(chip.fill, rune::Color::TRANSPARENT, "{key} has no resting fill");
    assert_eq!(chip.hover, 0.0, "{key} shows no hover wash at rest");
    assert_eq!(chip.border_width, 0.0, "{key} has no border");
    assert_eq!(chip.radius, 6.0, "{key} has the 6px radius");
    assert!((chip.rect[3] - 26.0).abs() < 0.5, "{key} is at least as tall as the 26px footer control");
    assert_eq!(lettering(rt, key).text_color.unwrap().hex(), muted(dark), "{key} has muted resting ink");
}

// Composer.tsx:2605–2624,2691–2712,2944–2969; shell.css:25141–25161.
// tokens.css:259–260,706,845–846,923. CSS behavior; no Electron interaction test pins paint.
#[test]
fn the_footer_chips_are_quiet_at_rest_and_lift_on_hover() {
    each_window(|rt, dark, _, _| {
        for key in CHIPS {
            quiet(rt, key, dark);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            settle(rt);
            // shell.css:9158–9161 and :25210: a named model stays muted when its button is hovered.
            let ink = if key == "model-chip" { muted(dark) } else { secondary(dark) };
            assert_eq!(lettering(rt, key).text_color.unwrap().hex(), ink, "{key} uses Electron hover ink");
            // The wash is the window's hover over the transparent fill, so it can fade (look::press, Big Brother M2):
            // read what it paints, at the precision of the hex it was pinned at.
            let chip = item(rt, key);
            assert!(chip.hover > 0.999, "{key} is fully hovered");
            let want = rune::color::hex(if dark { "#ffffff12" } else { "#1c1e1d12" }).unwrap().premul(1.0);
            let drawn = rt.instances.iter()
                .find(|i| (0..4).all(|k| (i.rect[k] - chip.rect[k]).abs() < 0.75) && i.fill[3] > 0.0)
                .unwrap_or_else(|| panic!("{key} paints its hover wash")).fill;
            assert!(drawn.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.5 / 255.0), "{key} uses the chip hover fill: {drawn:?}");
            rt.pointer_move(1.0, 1.0);
            settle(rt);
            quiet(rt, key, dark);
        }
    });
}

// Buttons inherit the UI face (shell.css:24–37) and wear --lc-text-control
// (:9095–9107; tokens.css:453,544). Empty's Chromium DOM text width was 59.33.
#[test]
fn the_folder_words_have_electrons_fourteen_pixel_measure() {
    each_window(|rt, dark, size, smoothing| {
        let words = lettering(rt, "folder-chip");
        assert_eq!(words.text.as_deref(), Some("No folder"));
        // Chromium lays out at fractional width (59.33); compare the pinned CSS type
        // with the same font shaping and rounding that the real Rune window received.
        let style = rune::TextStyle { size: 14.0, weight: 400.0, ..type_::BODY };
        let mut reference = rune::Runtime::with_text(style,
            |style, _| row().items_start().child(text("No folder").key("css-reference").font(*style)),
            size, rune::Env::new(dark, 1.0), fonts(smoothing));
        reference.frame(0.0);
        let expected = reference.elements().into_iter().find(|e| e.key.as_deref() == Some("css-reference")).unwrap();
        assert_eq!(words.rect[2], expected.rect[2], "the No folder advance matches Electron's CSS type");
    });
}

// Composer.tsx:2609,2695,2968: opening sets aria-expanded but no chip look rule keys off it.
// Set the menu-open model directly so no model catalogue read is needed by this demo fixture.
#[test]
fn opening_a_footer_menu_does_not_latch_the_chips_hover_paint() {
    each_window(|rt, dark, _, _| {
        for key in CHIPS {
            rt.update(|s, _| {
                s.mode_menu = key == "mode-chip";
                s.reference_menu = key == "folder-chip";
                s.model_menu = (key == "model-chip").then(|| selected_conversation(s).unwrap().0.id.clone());
            });
            settle(rt);
            assert_eq!(item(rt, key).expanded, Some(true), "{key} says its menu is open");
            quiet(rt, key, dark);
        }
    });
}

// Electron shell.css:8624–8625,25125–25140 and tokens.css:578; checked on both actual viewport sizes.
#[test]
fn the_under_box_chips_have_their_own_group_spacing_and_insets() {
    each_window(|rt, _, _, _| {
        let form = item(rt, "composer-box").rect;
        let chat = item(rt, "compare-mode-chip").rect;
        let mode = item(rt, "mode-chip").rect;
        let folder = item(rt, "folder-chip").rect;
        let model = item(rt, "model-chip").rect;
        let close = |a: f32, b: f32, what: &str| assert!((a-b).abs() <= 0.25, "{what}: {a} != {b}");
        close(chat[0] - form[0], 8.0, "left footer inset");
        close(form[0] + form[2] - model[0] - model[2], 8.0, "right footer inset");
        close(mode[0] - chat[0] - chat[2], 2.0, "chat to mode gap");
        close(folder[0] - mode[0] - mode[2], 2.0, "mode to folder gap");
        close(chat[1] - form[1] - form[3], 4.0, "gap below the box");
    });
}

const COLLISION_SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COLLISION_FOLDER: &str = "locust-long-folder-name-for-a-terminal-composer-layout-probe";
const COLLISION_MODEL: &str = "Mystic Nova Workshop Contributor Special Release Free";

pub(super) fn terminal_collision_scene() -> State {
    let mut s = State::default();
    s.appearance = None;
    s.layout_pref = "wide".into();
    s.demo = true;
    s.browser.initialized = true;
    s.home.folder_path = Some(format!("/Users/person/{COLLISION_FOLDER}"));
    let id = "tm_terminal_footer";
    let model = "opencode/example-contributor-free";
    s.teammates.push(Teammate {
        id: id.into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("opencode".into()),
        model: Some(model.into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.conversations.insert(id.into(), Conversation::default());
    s.models.insert(id.into(), vec![engine::Models {
        teammate: Some("Wren".into()), runtime: "opencode".into(), model: None, effort: Some("high".into()),
        models: vec![engine::Model { id: model.into(), name: COLLISION_MODEL.into(), efforts: vec!["high".into()] }],
    }]);
    s.terminal.open = true;
    s
}

fn collision_window(dark: bool, terminal: bool, no_folder: bool) -> rune::Runtime<State> {
    let mut s = terminal_collision_scene();
    s.terminal.open = terminal;
    if no_folder { s.home.folder_path = None; }
    let mut rt = rune::Runtime::with_text(s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0), fonts(type_::SMOOTHING));
    settle(&mut rt);
    rt
}

fn folder_words(rt: &rune::Runtime<State>) -> Option<rune::ElementInfo> {
    let path = item(rt, "folder-chip").path + "/";
    rt.elements().into_iter().find(|e| !e.exiting && e.path.starts_with(&path) && e.text.is_some())
}

fn collision_css(selector: &str, property: &str, source: &str) -> f32 {
    let mark = format!("\n{selector} {{");
    source.split_once(&mark).unwrap().1.split('}').next().unwrap()
        .split_once(property).unwrap().1.trim_start_matches(':').trim_start()
        .split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap().parse().unwrap()
}

// Composer.tsx's under-box groups + shell.css:25139–25154,25224–25265: the
// workroom's actual composer width after Terminal opens, not the window width.
#[test]
fn terminal_narrows_the_real_composer_and_the_folder_steps_down_to_its_icon() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let (before, compact) = COLLISION_SHELL.rsplit_once("@container (max-width: 480px)").unwrap();
    assert!(compact.contains(".lc-control--folder:not(.is-missing) .lc-control__folder"));
    let gap = collision_css(".lc-composer__under", "gap", before);
    let cap = collision_css("  .lc-composer__under .lc-control__model", "max-width",
        compact.split_once(".lc-composer__under .lc-control--folder").unwrap().1);
    let seat = collision_css(".lc-control__anchor--folder", "min-width", before);
    for dark in [true, false] {
        let mut rt = collision_window(dark, false, false);
        let advance = rune::text::advance("0", type_::COMPOSER_CHIP);
        assert!(item(&rt, "composer-box").rect[2] > 480.0);
        assert_eq!(folder_words(&rt).unwrap().text.as_deref(), Some(COLLISION_FOLDER));
        assert!(rt.find("model-chip-free").is_some());

        rt.update(|s, _| s.terminal.open = true);
        settle(&mut rt);
        let workroom = item(&rt, "composer-box").rect;
        let terminal = item(&rt, "terminal-panel").rect;
        assert!(workroom[2] <= 480.0 && workroom[2] < terminal[2], "Terminal reduced the actual composer: {workroom:?}");
        let folder = item(&rt, "folder-chip");
        let model = item(&rt, "model-chip");
        assert!(folder_words(&rt).is_none(), "a real folder keeps only its icon in Electron's narrow composer");
        assert_eq!(item(&rt, "composer-folder-anchor").rect[2], seat, "the icon keeps Electron’s reserved folder seat");
        assert_eq!(folder.label.as_deref(), Some(COLLISION_FOLDER));
        assert!(folder.help.as_deref().unwrap().contains(COLLISION_FOLDER), "the full folder path is still available");
        assert!(folder.rect[0] + folder.rect[2] + gap <= model.rect[0] + 0.5, "the groups never collide");
        assert!(model.rect[0] + model.rect[2] <= workroom[0] + workroom[2] + 0.5);
        assert!((item(&rt, "model-chip-name").rect[2] - cap * advance).abs() < 1.0);
        assert!(rt.find("model-chip-free").is_none(), "the narrow model badge is hidden, not the route");
        let (x, y) = rt.find("folder-chip").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.state.reference_menu && rt.find("folder-menu").is_some(), "the icon still opens the real folder menu");

        rt.update(|s, _| { s.terminal.open = false; s.reference_menu = false; });
        settle(&mut rt);
        assert_eq!(folder_words(&rt).unwrap().text.as_deref(), Some(COLLISION_FOLDER));
        assert!(rt.find("model-chip-free").is_some());
    }
}

// shell.css:8765 `field-sizing: content`: an empty box is as tall as its hint wraps. Beside an open Terminal at a
// larger window size the hint takes a second line, which used to be cut in half.
#[test]
fn a_narrow_empty_message_box_shows_its_whole_hint_and_shrinks_back_for_a_typed_letter() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut rt = collision_window(true, true, false);
    let line = type_::COMPOSER_INPUT.line_height;
    let field = |rt: &rune::Runtime<State>| item(rt, "composer").rect;
    assert!((field(&rt)[3] - (line + 24.0)).abs() < 0.5, "one line in a box with room: {:?}", field(&rt));
    rt.update(|s, _| s.teammates[0].name = "Wren from the evening shift".into()); // "Message Wren from the evening shift…"
    rt.set_view_zoom(2.0736);
    settle(&mut rt);
    settle(&mut rt);
    let narrow = field(&rt);
    let lines = (narrow[3] - 24.0) / line;
    assert!(lines > 1.5 && (lines - lines.round()).abs() < 0.05, "whole lines of the hint, got {lines}: {narrow:?}");
    let around = item(&rt, "composer-box").rect;
    assert!(narrow[1] >= around[1] - 0.5 && narrow[1] + narrow[3] <= around[1] + around[3] + 0.5, "inside its box: {narrow:?} in {around:?}");
    rt.update(|s, _| s.draft = TextEdit::new("a"));
    settle(&mut rt);
    settle(&mut rt);
    assert!((field(&rt)[3] - (line + 24.0)).abs() < 0.5, "a letter takes one line: {:?}", field(&rt));
}

// shell.css:9224–9246 caps the long word before it competes for space;
// shell.css:13375–13387 gives the anchor its own shrinkable seat.
#[test]
fn the_wide_footer_caps_the_long_folder_without_hiding_it() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let cap = collision_css(".lc-control__folder", "max-width", COLLISION_SHELL);
    let rt = collision_window(true, false, false);
    let words = folder_words(&rt).unwrap();
    assert_eq!(words.text.as_deref(), Some(COLLISION_FOLDER));
    assert!((words.rect[2] - rune::text::advance("0", type_::COMPOSER_CHIP) * cap).abs() < 1.0,
        "Electron limits the caption to {cap}ch, got {:?}", words.rect);
}

// Composer.tsx renders the is-missing class only without a folder, which the
// narrow container rule explicitly excludes.
#[test]
fn a_narrow_terminal_footer_still_says_no_folder_if_none_is_chosen() {
    let rt = collision_window(false, true, true);
    assert!(item(&rt, "composer-box").rect[2] <= 480.0);
    let words = folder_words(&rt).unwrap();
    assert_eq!(words.text.as_deref(), Some("No folder"));
    let route = item(&rt, "model-chip").rect;
    assert!(words.rect[0] + words.rect[2] <= route[0], "the missing-folder notice must not run into the route");
}

#[test]
#[ignore = "optional Job 158 renderer proof; run with LOCUST_JOB158_FOOTER_PNG"]
fn draw_job158_terminal_footer() {
    let Ok(path) = std::env::var("LOCUST_JOB158_FOOTER_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB158_THEME").unwrap_or_else(|_| "dark".to_owned());
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Terminal and composer", (1215.0, 800.0), terminal_collision_scene, crate::view)
    };
    let tree = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--scale", "1", "--theme", &theme, "--at", "0.8"];
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// shell.css:25225–25229 and :13375–13387. Just outside the 480px container,
// the folder span can become shorter than its 16ch cap without being hidden.
#[test]
fn terminal_lets_the_folder_caption_shrink_before_the_compact_rule() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut rt = collision_window(true, true, false);
    rt.set_viewport((1475.0, 800.0), 1.0);
    settle(&mut rt);
    let composer = item(&rt, "composer-box").rect;
    assert!(composer[2] > 480.0, "this assertion exercises flex shrink, not the icon-only branch: {composer:?}");
    let folder = item(&rt, "folder-chip").rect;
    let model = item(&rt, "model-chip").rect;
    let words = folder_words(&rt).expect("outside the narrow rule the caption remains");
    let cap = rune::text::advance("0", type_::COMPOSER_CHIP)
        * collision_css(".lc-control__folder", "max-width", COLLISION_SHELL);
    assert_eq!(words.text.as_deref(), Some(COLLISION_FOLDER));
    assert!(words.rect[2] > 0.0 && words.rect[2] + 2.0 < cap,
        "the folder gives more than its normal cap, but is not hidden: {:?}", words.rect);
    let gap = collision_css(".lc-composer__under", "gap", COLLISION_SHELL);
    assert!(folder[0] + folder[2] + gap <= model[0] + 0.5, "shrink leaves the model its own group: {folder:?} {model:?}");
}

const BREAKPOINT_FOLDER: &str = "Workshop";
const BREAKPOINT_MODEL: &str = "Mystic Nova";

fn footer_container_rule() -> (f32, &'static str) {
    let (_, rule) = COLLISION_SHELL.rsplit_once("@container (max-width: ").unwrap();
    let (width, rules) = rule.split_once("px) {").unwrap();
    let (rules, _) = rules.split_once("\n}\n").unwrap();
    assert!(rules.contains(".lc-composer__under .lc-control--folder:not(.is-missing) .lc-control__folder"));
    (width.parse().unwrap(), rules)
}

// Resize the mounted window, not the box: Terminal and the sidebar take their
// real share of the window. Select the fixture by the box's measured width.
fn terminal_at_composer_width(min: f32, max: f32) -> rune::Runtime<State> {
    let mut rt = collision_window(true, true, false);
    rt.update(|s, _| {
        // Isolate the container switch from the long-caption flex shrink case.
        s.home.folder_path = Some(format!("/Users/person/{BREAKPOINT_FOLDER}"));
        s.models.get_mut("tm_terminal_footer").unwrap()[0].models[0].name = format!("{BREAKPOINT_MODEL} Free");
    });
    let (mut lo, mut hi) = (1215, 1475);
    let mut measured = item(&rt, "composer-box").rect[2];
    while lo <= hi {
        let window = lo + (hi - lo) / 2;
        rt.set_viewport((window as f32, 800.0), 1.0);
        settle(&mut rt);
        measured = item(&rt, "composer-box").rect[2];
        if (min..=max).contains(&measured) {
            item(&rt, "terminal-panel");
            return rt;
        }
        if measured < min { lo = window + 1; } else { hi = window - 1; }
    }
    panic!("expected a mounted composer in {min}..={max}px; last measured {measured}px");
}

fn assert_footer_model_cap(rt: &rune::Runtime<State>, cap: f32) {
    let model = item(rt, "model-chip-name");
    assert_eq!(model.text.as_deref(), Some(BREAKPOINT_MODEL));
    let style = type_::COMPOSER_CHIP;
    let expected = (cap * rune::text::advance("0", style)).min(rune::text::advance(BREAKPOINT_MODEL, style));
    assert!((model.rect[2] - expected).abs() < 1.0, "model text should measure {cap}ch: {:?}", model.rect);
}

// Electron 3f8b2e0b2 shell.css:25228–25246: the footer hides the folder caption and Free, and shortens the model.
#[test]
fn the_footer_is_compact_at_a_composer_width_inside_electrons_480px_rule() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (cutoff, compact) = footer_container_rule();
    let rt = terminal_at_composer_width(cutoff - 21.0, cutoff - 19.0);
    let width = item(&rt, "composer-box").rect[2];
    assert!(folder_words(&rt).is_none(), "a real folder is icon-only at {width}px, inside Electron's {cutoff}px rule");
    assert_eq!(item(&rt, "folder-chip").label.as_deref(), Some(BREAKPOINT_FOLDER));
    assert!(rt.find("model-chip-free").is_none(), "the compact footer hides Free");
    assert_footer_model_cap(&rt, collision_css("  .lc-composer__under .lc-control__model", "max-width", compact));
}

// Electron 3f8b2e0b2 shell.css:25162,25215,25228–25246: outside the rule the caption and Free remain.
#[test]
fn the_footer_is_wide_just_above_electrons_480px_composer_rule() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (cutoff, _) = footer_container_rule();
    let rt = terminal_at_composer_width(cutoff + 1.0, cutoff + 2.0);
    let width = item(&rt, "composer-box").rect[2];
    let words = folder_words(&rt).unwrap_or_else(|| panic!("the folder caption stays at {width}px, above Electron's {cutoff}px rule"));
    assert_eq!(words.text.as_deref(), Some(BREAKPOINT_FOLDER));
    assert!(words.visible[2] > 0.0, "the wide footer paints the caption: {:?} at {width}px", words.rect);
    assert!(rt.find("model-chip-free").is_some(), "the wide footer keeps Free");
    assert_footer_model_cap(&rt, collision_css(".lc-composer__under .lc-control__model", "max-width", COLLISION_SHELL));
}

#[test]
fn a_window_zoomed_until_the_row_does_not_fit_puts_the_model_under_the_mode_and_never_over_it() {
    let mut lines = Vec::new();
    for zoom in [1.0, 1.0954, 1.2, 1.3145, 1.44] {
        let mut rt = collision_window(true, false, false);
        rt.update(|s, tx| {
            s.layout_pref = "auto".into();
            crate::invariants::lock(&s.browser.host).open = true;
            tx.set_view_zoom(zoom);
        });
        settle(&mut rt);
        let [bx, _, bw, _] = item(&rt, "composer-box").rect;
        let (folder, model) = (item(&rt, "folder-chip").rect, item(&rt, "model-chip").rect);
        let under = model[1] >= folder[1] + folder[3];
        assert!(under || folder[0] + folder[2] <= model[0], "at {zoom} in {bw}: {folder:?} {model:?}");
        assert!(model[0] >= bx - 0.5 && model[0] + model[2] <= bx + bw + 0.5, "at {zoom} it stays with its box: {model:?}");
        assert!(bx + bw - model[0] - model[2] < 12.0, "at {zoom} it keeps to the right: {model:?}");
        lines.push((bw, under));
    }
    assert!(!lines[0].1 && lines[4].1, "one row while it fits: {lines:?}");
}

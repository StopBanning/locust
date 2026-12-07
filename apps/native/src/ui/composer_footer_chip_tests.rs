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

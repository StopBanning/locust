//! ZoomableImage.tsx at 3f8b2e0b2, drawn in the file viewer the window builds (`reply_actions::viewer`), read back from
//! what it lays out and paints and driven with the pointer, wheel, pinch and keys. Electron's cases are in
//! picture_viewer_tests.rs; these measure what ZoomableImage.tsx and `.lc-zoomimage*` (shell.css:21612-21673 at that
//! commit, written beside each value: the repository's copy has moved) decide.
use super::*;
use super::tests::{state_in_folder, Folder};

/// A plain picture of `w` x `h` written into the conversation's folder as `name`.
fn picture(dir: &std::path::Path, name: &str, w: u32, h: u32) {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(w, h, image::Rgba([90, 140, 200, 255]))).write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(dir.join(name), png.into_inner()).unwrap();
}

fn viewer(s: &State, _: &mut rune::Cx<State>) -> El {
    row().w_full().h_full().child(el().grow(1.0)).child(crate::reply_actions::viewer(s, &Palette::new(true)).unwrap_or_else(el))
}

/// The viewer open on `name` (`w` x `h`), in a window `height` high, after its pane has been measured.
fn open(name: &str, w: u32, h: u32, height: f32) -> (rune::Runtime<State>, Folder) {
    let (mut s, dir) = state_in_folder();
    picture(&dir.0, name, w, h);
    s.file_view = Some((crate::reply_actions::FileTarget { path: name.into(), start: 0, end: 0 }, Ok(String::new())));
    let mut rt = rune::Runtime::new(s, viewer, (1100.0, height), rune::Env::new(true, 1.0));
    settle(&mut rt);
    (rt, dir)
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
}

fn info(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

/// A token written as `rgba(r, g, b, a)` in tokens.css, as Rune holds it.
fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    let d = rune::color::srgb_decode;
    Color { r: d(r / 255.0), g: d(g / 255.0), b: d(b / 255.0), a }
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// `.lc-zoomimage { position: relative; height: 100%; min-height: 240px }` and `.lc-zoomimage__pane { position:
/// absolute; inset: 0 }` (shell.css:21612-21622), measured as it resizes (ZoomableImage.tsx:54-66): the pane takes the
/// viewer's width and what height is left, never under 240, and the picture opens fitted to what was measured.
#[test]
fn the_pane_fills_the_rest_of_the_viewer_at_least_240_and_fits_the_picture_to_what_it_measured() {
    let (rt, _dir) = open("wide.png", 1200, 600, 800.0);
    let reader = info(&rt, "file-reader").rect;
    let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
    // FileViewer.tsx:337–349,387 and shell.css:20901,21192–21198:
    // one viewer left rule and the scroll pane's own --lc-space-5 inset.
    let pad = crate::look::tokens(true).px("space-5");
    assert!((pane[2] - (reader[2] - 1.0 - pad * 2.0)).abs() < 0.5, "the reader's width inside its rule and padding: {pane:?}");
    let register = info(&rt, "file-reader/register").rect;
    assert!((register[1] - pad - (pane[1] + pane[3])).abs() < 0.5, "down to the register line with its scroll inset: {pane:?} {register:?}");
    assert!(pane[3] > 420.0 + 1.0, "taller than the old fixed 420: {}", pane[3]);
    assert_eq!(rt.state.viewer_pane, Some((pane[2], pane[3])), "measured");
    let picture = info(&rt, "viewer-picture:wide.png").rect;
    assert!((picture[2] - pane[2]).abs() < 0.5, "fitted to the measured width: {picture:?}");
    let (short, _dir) = open("wide.png", 1200, 600, 300.0);
    let pane = info(&short, "viewer-picture-pane:wide.png").rect;
    assert!((pane[3] - 240.0).abs() < 0.5, "never under 240: {}", pane[3]);
}

/// `keepInPane` applied to the drawn picture (ZoomableImage.tsx:23-25,135-142 `translate(x, y) scale(s)`): a small
/// picture sits in the middle of the pane, a tall one at the top, centred across.
#[test]
fn the_picture_is_drawn_where_keep_in_pane_puts_it() {
    let (rt, _dir) = open("small.png", 40, 20, 800.0);
    let pane = info(&rt, "viewer-picture-pane:small.png").rect;
    let p = info(&rt, "viewer-picture:small.png").rect;
    assert!((p[2] - 40.0).abs() < 0.01 && (p[3] - 20.0).abs() < 0.01, "its own pixels: {p:?}");
    assert!((p[0] + p[2] / 2.0 - (pane[0] + pane[2] / 2.0)).abs() < 0.5 && (p[1] + p[3] / 2.0 - (pane[1] + pane[3] / 2.0)).abs() < 0.5, "in the middle: {p:?} in {pane:?}");
    let (rt, _dir) = open("tall.png", 200, 3000, 800.0);
    let pane = info(&rt, "viewer-picture-pane:tall.png").rect;
    let p = info(&rt, "viewer-picture:tall.png").rect;
    assert!((p[1] - pane[1]).abs() < 0.5, "a tall one at the top");
    assert!((p[0] + p[2] / 2.0 - (pane[0] + pane[2] / 2.0)).abs() < 0.5, "centred across");
}

/// ZoomableImage.tsx:80-92: Ctrl (or Command) with the wheel zooms by `exp(-deltaY * 0.01)` around the pointer, and a
/// pinch zooms around it too; the point under the pointer stays where it was.
#[test]
fn ctrl_or_command_with_the_wheel_and_a_pinch_zoom_around_the_pointer() {
    for mods in [rune::Mods { ctrl: true, ..Default::default() }, rune::Mods { cmd: true, logo: true, ..Default::default() }] {
        let (mut rt, _dir) = open("wide.png", 1200, 600, 800.0);
        let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
        let before = rt.state.viewer_image_view;
        assert!(before.is_none());
        let p0 = info(&rt, "viewer-picture:wide.png").rect;
        let (x, y) = (pane[0] + 60.0, pane[1] + 50.0);
        let image_x = (x - p0[0]) / p0[2];
        rt.wheel_event(rune::WheelEvent::new(0.0, 50.0).at(x, y).mods(mods));
        settle(&mut rt);
        let v = rt.state.viewer_image_view.expect("zoomed");
        let fit = f64::from(pane[2]) / 1200.0;
        assert!((v.scale - fit * (0.5f64).exp()).abs() < 1e-6, "exp(0.5) of the fit: {}", v.scale);
        let p1 = info(&rt, "viewer-picture:wide.png").rect;
        assert!((p1[0] + image_x * p1[2] - x).abs() < 0.75, "the point under the pointer stays: {p0:?} {p1:?}");
    }
    let (mut rt, _dir) = open("wide.png", 1200, 600, 800.0);
    let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
    rt.magnify_event(rune::MagnifyEvent::new(0.5).at(pane[0] + 10.0, pane[1] + 10.0));
    settle(&mut rt);
    let fit = f64::from(pane[2]) / 1200.0;
    assert!((rt.state.viewer_image_view.expect("pinched").scale - fit * 1.5).abs() < 1e-6);
}

/// ZoomableImage.tsx:93-101,122-133 and `.is-pannable { cursor: grab }` (shell.css:21628-21629): a picture larger than
/// the pane moves with a plain wheel on both axes and with a drag, under the grab hand; one that fits lets the wheel
/// pass by.
#[test]
fn a_larger_picture_pans_with_the_wheel_and_a_drag_and_one_that_fits_lets_the_wheel_by() {
    let (mut rt, _dir) = open("big.png", 1200, 1600, 800.0);
    let pane = info(&rt, "viewer-picture-pane:big.png").rect;
    rt.wheel_event(rune::WheelEvent::new(0.0, -30.0).at(pane[0] + 20.0, pane[1] + 20.0));
    settle(&mut rt);
    assert!(rt.state.viewer_image_view.is_none(), "fitted, the wheel passes by");
    click(&mut rt, "viewer-zoom-actual");
    let at = rt.state.viewer_image_view.unwrap();
    rt.wheel_event(rune::WheelEvent::new(-40.0, -30.0).at(pane[0] + 20.0, pane[1] + 20.0));
    settle(&mut rt);
    let moved = rt.state.viewer_image_view.unwrap();
    assert!((moved.x - (at.x - 40.0)).abs() < 1e-6 && (moved.y - (at.y - 30.0)).abs() < 1e-6, "{at:?} then {moved:?}");
    let (x, y) = (pane[0] + pane[2] / 2.0, pane[1] + pane[3] / 2.0);
    rt.pointer_move(x, y);
    assert_eq!(rt.cursor(), rune::Cursor::Grab);
    rt.pointer_down(x, y);
    for k in 1..=5 {
        rt.pointer_move(x + 10.0 * k as f32, y + 4.0 * k as f32);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.cursor(), rune::Cursor::Grabbing, "held, the grabbing hand");
    rt.pointer_up(x + 50.0, y + 20.0);
    settle(&mut rt);
    let dragged = rt.state.viewer_image_view.unwrap();
    assert!((dragged.x - (moved.x + 50.0)).abs() < 0.75 && (dragged.y - (moved.y + 20.0)).abs() < 0.75, "{moved:?} then {dragged:?}");
}

/// ZoomableImage.tsx:110 `onDoubleClick={() => (atFit ? actual() : fit())}`.
#[test]
fn a_double_click_shows_a_fitted_picture_at_its_own_pixels_and_fits_any_other() {
    let (mut rt, _dir) = open("wide.png", 1200, 600, 800.0);
    let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
    let (x, y) = (pane[0] + 30.0, pane[1] + 30.0);
    let twice = |rt: &mut rune::Runtime<State>| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };
    twice(&mut rt);
    assert!((rt.state.viewer_image_view.expect("its own pixels").scale - 1.0).abs() < 1e-9);
    rt.frame(1.0);
    twice(&mut rt);
    assert!(rt.state.viewer_image_view.is_none(), "fitted again");
}

/// `.lc-zoomimage__pane { border-radius: var(--lc-radius-card); overflow: hidden }` and `:focus-visible { outline: 2px
/// solid var(--lc-focus-ring); outline-offset: 2px }` (shell.css:21617-21627; tokens.css:585, :741 the lime); the
/// picture's own 10 corner and 1-point hairline (shell.css:21631-21639; tokens.css:233 `rgba(255, 255, 255, 0.06)`) are
/// inside its scale, so at its own pixels they are 10 and 1 and at half they are 5 and a half.
#[test]
fn the_pane_clips_at_ten_with_a_lime_ring_two_out_and_the_pictures_corner_and_edge_scale_with_it() {
    let (mut rt, _dir) = open("wide.png", 1200, 600, 800.0);
    let pane = info(&rt, "viewer-picture-pane:wide.png");
    assert!((pane.radius - 10.0).abs() < 1e-3, "pane radius {}", pane.radius);
    let p = info(&rt, "viewer-picture:wide.png");
    assert!(p.visible[2] <= pane.rect[2] + 0.5, "clipped to the pane");
    click(&mut rt, "viewer-zoom-actual");
    let p = info(&rt, "viewer-picture:wide.png");
    assert!((p.radius - 10.0).abs() < 1e-3 && (p.border_width - 1.0).abs() < 1e-3, "at 100%: {} {}", p.radius, p.border_width);
    assert!(same(p.border, rgba(255.0, 255.0, 255.0, 0.06)));
    rt.update(|s, _| s.viewer_image_view = Some(crate::step_pictures::ImageView { scale: 0.5, x: 0.0, y: 0.0 }));
    settle(&mut rt);
    let p = info(&rt, "viewer-picture:wide.png");
    assert!((p.radius - 5.0).abs() < 1e-3 && (p.border_width - 0.5).abs() < 1e-3, "at 50%: {} {}", p.radius, p.border_width);
    // From the keyboard, the ring.
    let lime = crate::look::controls::Look::new(true).c("focus-ring");
    let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
    for _ in 0..40 {
        rt.key(KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        if info(&rt, "viewer-picture-pane:wide.png").focused {
            break;
        }
    }
    settle(&mut rt);
    assert!(info(&rt, "viewer-picture-pane:wide.png").focus_visible, "Tab reaches the pane");
    let want = lime.premul(1.0);
    let ring = rt.instances.iter().find(|i| (i.params[0] - 2.0).abs() < 0.01 && (0..3).all(|k| (i.border[k] - want[k]).abs() < 3e-3));
    let ring = ring.expect("a 2-point lime ring");
    assert!((pane[0] - ring.rect[0] - 4.0).abs() < 0.5, "2 out and 2 wide: {:?} around {pane:?}", ring.rect);
}

/// `.lc-zoomimage__tools` (shell.css:21641-21652): over the pane's lower right, 6 in; the four 2 apart inside 2 of
/// padding; a hairline, the control radius (7), the raised ground (tokens.css:224 `#191c1d`) and the dropdown's shadow
/// (:592 `0 8px 24px rgba(0, 0, 0, 0.35)`).
#[test]
fn the_tools_float_over_the_lower_right_six_in_two_apart_on_the_raised_ground_with_the_dropdowns_shadow() {
    let (rt, _dir) = open("wide.png", 1200, 600, 800.0);
    let pane = info(&rt, "viewer-picture-pane:wide.png").rect;
    let tools = info(&rt, "viewer-zoom-tools");
    let t = tools.rect;
    assert!((pane[0] + pane[2] - (t[0] + t[2]) - 6.0).abs() < 0.5 && (pane[1] + pane[3] - (t[1] + t[3]) - 6.0).abs() < 0.5, "6 in from the lower right: {t:?} in {pane:?}");
    assert!(same(tools.fill, color("#191c1d")));
    assert!((tools.radius - 7.0).abs() < 1e-3 && (tools.border_width - 1.0).abs() < 1e-3);
    assert!(same(tools.border, rgba(255.0, 255.0, 255.0, 0.06)));
    let keys = ["viewer-zoom-out", "viewer-zoom-fit", "viewer-zoom-in", "viewer-zoom-actual"];
    let r: Vec<[f32; 4]> = keys.iter().map(|k| info(&rt, k).rect).collect();
    assert!((r[0][0] - t[0] - (1.0 + 2.0)).abs() < 0.5, "2 of padding inside the hairline: {:?} in {t:?}", r[0]);
    for w in r.windows(2) {
        assert!((w[1][0] - (w[0][0] + w[0][2]) - 2.0).abs() < 0.5, "2 apart: {w:?}");
    }
    // 24 of blur is a sigma of 12, 8 down, centred under the tools.
    let mid = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let shadow = rt.instances.iter().find(|i| {
        let (sx, sy) = mid(i.rect);
        (i.params[2] - 12.0).abs() < 0.6 && (sx - mid(t).0).abs() < 1.0 && (sy - mid(t).1 - 8.0).abs() < 1.0
    });
    let sigmas: Vec<f32> = rt.instances.iter().filter(|i| i.params[2] > 0.5).map(|i| i.params[2]).collect();
    assert!(shadow.is_some(), "the dropdown's shadow under the tools; shadows painted: {sigmas:?}");
}

/// `.lc-zoomimage__percent, .lc-zoomimage__actual` (shell.css:21654-21673): at least 44 wide, 4 by 8 of padding, radius
/// 7, bare, secondary (`#c7c3bc`) at 13 in figures of one width; under the pointer primary (`#f2efe9`) on the control
/// fill (`#1d2122`). `.lc-viewer__action` (shell.css:21173-21190): 3 of padding, bare, muted (`#8b9190`).
#[test]
fn fit_and_100_are_forty_four_wide_secondary_at_thirteen_and_minus_and_plus_three_of_padding_in_muted() {
    let (mut rt, _dir) = open("wide.png", 1200, 600, 800.0);
    for (key, words) in [("viewer-zoom-fit", "Fit"), ("viewer-zoom-actual", "100%")] {
        let b = info(&rt, key);
        assert!(b.rect[2] >= 44.0 - 0.01, "{key} at least 44: {}", b.rect[2]);
        assert!((b.radius - 7.0).abs() < 1e-3 && b.fill.a < 1e-3, "{key} bare, radius 7");
        let w = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap();
        assert!((w.rect[1] - b.rect[1] - 4.0).abs() < 0.5, "{key}: 4 above the words");
        assert!(same(w.text_color.unwrap(), color("#c7c3bc")), "{key} secondary");
    }
    assert_eq!((type_::ZOOM_FIGURES.size, type_::ZOOM_FIGURES.features), (13.0, "'tnum' 1"));
    for (key, words) in [("viewer-zoom-out", "−"), ("viewer-zoom-in", "+")] {
        let b = info(&rt, key);
        let w = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap();
        assert!((w.rect[0] - b.rect[0] - 3.0).abs() < 0.5 && (w.rect[1] - b.rect[1] - 3.0).abs() < 0.5, "{key}: 3 of padding");
        assert!(same(w.text_color.unwrap(), color("#8b9190")), "{key} muted");
    }
    let b = info(&rt, "viewer-zoom-actual").rect;
    rt.pointer_move(b[0] + 5.0, b[1] + 5.0);
    settle(&mut rt);
    let lit = rt.instances.iter().find(|i| (0..4).all(|k| (i.rect[k] - b[k]).abs() < 0.75) && i.fill[3] > 0.0).expect("lit");
    let c = color("#1d2122");
    assert!((lit.fill[0] - c.r).abs() < 3e-3 && (lit.fill[1] - c.g).abs() < 3e-3, "the control fill: {:?}", lit.fill);
    let primary = color("#f2efe9");
    let ink = rt.instances.iter().filter(|i| i.rect[0] > b[0] + 1.0 && i.rect[0] < b[0] + b[2] - 1.0 && i.rect[1] > b[1] && i.fill[3] > 0.0).max_by(|a, b| a.fill[3].total_cmp(&b.fill[3])).map(|i| i.fill).unwrap();
    assert!((ink[0] / ink[3] - primary.r).abs() < 0.02, "primary words: {ink:?}");
}

/// ZoomableImage.tsx:145-148: at the whole picture minus is disabled, at eight times plus is; each tool's hover says
/// its key.
#[test]
fn at_a_limit_minus_or_plus_is_disabled_and_each_tool_says_its_key() {
    let (mut rt, _dir) = open("small.png", 40, 20, 800.0);
    let tree = rt.accessibility_json().to_string();
    let states = |rt: &rune::Runtime<State>, key: &str| {
        fn node<'a>(t: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
            if t["key"] == key {
                return Some(t);
            }
            t["children"].as_array()?.iter().find_map(|c| node(c, key))
        }
        let tree = rt.accessibility_json();
        node(&tree, key).map(|n| n["states"].to_string()).unwrap_or_default()
    };
    assert!(!tree.is_empty());
    assert!(states(&rt, "viewer-zoom-out").contains("disabled"), "at its whole size, minus is disabled");
    assert!(!states(&rt, "viewer-zoom-in").contains("disabled"));
    rt.update(|s, _| s.viewer_image_view = Some(crate::step_pictures::ImageView { scale: 8.0, x: 0.0, y: 0.0 }));
    settle(&mut rt);
    assert!(states(&rt, "viewer-zoom-in").contains("disabled"), "at eight times, plus is disabled");
    for (key, tip) in [
        ("viewer-zoom-out", "Zoom out (-)"),
        ("viewer-zoom-fit", "Fit to the pane (0, or double-click)"),
        ("viewer-zoom-in", "Zoom in (+)"),
        ("viewer-zoom-actual", "Its own pixels (1)"),
    ] {
        assert_eq!(info(&rt, key).help.as_deref(), Some(tip));
    }
}

/// FileViewer.tsx:349 `alt={path...split('/').pop()}` and ZoomableImage.tsx:113 `aria-label={`${alt}, ${percent}%`}`: the
/// pane is named by the file's own name and its percentage, the picture by the name alone.
#[test]
fn the_pane_says_the_files_name_and_its_percentage_and_the_picture_its_name() {
    let (s, dir) = state_in_folder();
    std::fs::create_dir_all(dir.0.join("shots")).unwrap();
    picture(&dir.0.join("shots"), "after.png", 40, 20);
    let mut s = s;
    s.file_view = Some((crate::reply_actions::FileTarget { path: "shots/after.png".into(), start: 0, end: 0 }, Ok(String::new())));
    let mut rt = rune::Runtime::new(s, viewer, (1100.0, 800.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    assert_eq!(info(&rt, "viewer-picture-pane:shots/after.png").label.as_deref(), Some("after.png, 100%"));
    assert_eq!(info(&rt, "viewer-picture:shots/after.png").label.as_deref(), Some("after.png"));
}


/// ZoomableImage.tsx:23–25,80–95,122–148 and shell.css:21641–21652: the
/// mounted viewer retains the pointer's image point on both axes, pans the
/// painted image without exposing empty space, and keeps Zoom above the pane.
#[test]
fn mounted_zoom_pan_and_toolbar_follow_the_electron_viewport() {
    const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/ZoomableImage.tsx");
    let token = |name: &str| {
        TOKENS.split_once(&format!("--lc-{name}: ")).unwrap().1
            .split_once("px;").unwrap().0.parse::<f32>().unwrap()
    };
    let tools_rule = SHELL.split_once(".lc-zoomimage__tools {").unwrap().1.split_once('}').unwrap().0;
    assert!(tools_rule.contains("position: absolute;"));
    assert!(tools_rule.contains("right: var(--lc-space-3);"));
    assert!(tools_rule.contains("bottom: var(--lc-space-3);"));
    let inset = token("space-3");
    let wheel_gain = COMPONENT.split_once("Math.exp(-event.deltaY * ").unwrap().1
        .split_once(')').unwrap().0.parse::<f32>().unwrap();

    // Match the fixture’s aspect to the actual pane. An image that is still
    // smaller on one axis after zoom must be centred, not pointer-anchored.
    let pane_aspect = {
        let (fixture, _dir) = open("measure.png", 40, 30, 800.0);
        info(&fixture, "viewer-picture-pane:measure.png").rect
    };
    let (mut rt, _dir) = open("audit.png", (pane_aspect[2] * 2.0).round() as u32,
        (pane_aspect[3] * 2.0).round() as u32, 800.0);
    let pane = info(&rt, "viewer-picture-pane:audit.png").rect;
    let painted = |rt: &rune::Runtime<State>| info(rt, "viewer-picture:audit.png").rect;
    let close = |got: f32, expected: f32, what: &str| {
        assert!((got - expected).abs() < 0.75, "{what}: got {got}, expected {expected}");
    };
    let toolbar_is_fixed = |rt: &rune::Runtime<State>| {
        let tools = info(rt, "viewer-zoom-tools").rect;
        close(tools[0] + tools[2], pane[0] + pane[2] - inset, "toolbar right");
        close(tools[1] + tools[3], pane[1] + pane[3] - inset, "toolbar bottom");
    };
    toolbar_is_fixed(&rt);

    let before = painted(&rt);
    let xy = [pane[0] + pane[2] * 0.32, pane[1] + pane[3] * 0.27];
    let delta = 60.0;
    rt.wheel_event(rune::WheelEvent::new(0.0, delta).at(xy[0], xy[1])
        .mods(rune::Mods { ctrl: true, ..Default::default() }));
    settle(&mut rt);
    let zoomed = painted(&rt);
    let gain = (delta * wheel_gain).exp();
    for axis in 0..2 {
        close(zoomed[axis + 2], before[axis + 2] * gain, "wheel zoom size");
        let unit = (xy[axis] - before[axis]) / before[axis + 2];
        close(zoomed[axis] + unit * zoomed[axis + 2], xy[axis], "wheel zoom anchor");
    }
    toolbar_is_fixed(&rt);

    // Take the grab seat inside the pane, then move both axes without reaching
    // an edge. Later moves carry the same grab outside the pane to both limits.
    rt.pointer_move(xy[0], xy[1]);
    rt.pointer_down(xy[0], xy[1]);
    rt.pointer_move(xy[0] - 16.0, xy[1] - 24.0);
    settle(&mut rt);
    let dragged = painted(&rt);
    close(dragged[0], zoomed[0] - 16.0, "drag x");
    close(dragged[1], zoomed[1] - 24.0, "drag y");
    let far = (xy[0] - pane[2] * 4.0, xy[1] - pane[3] * 4.0);
    rt.pointer_move(far.0, far.1);
    settle(&mut rt);
    let low = painted(&rt);
    close(low[0] + low[2], pane[0] + pane[2], "drag clamps to right edge");
    close(low[1] + low[3], pane[1] + pane[3], "drag clamps to bottom edge");
    let far = (xy[0] + pane[2] * 4.0, xy[1] + pane[3] * 4.0);
    rt.pointer_move(far.0, far.1);
    rt.pointer_up(far.0, far.1);
    settle(&mut rt);
    let high = painted(&rt);
    close(high[0], pane[0], "drag clamps to left edge");
    close(high[1], pane[1], "drag clamps to top edge");
    assert!(rt.state.viewer_grab.is_none(), "pointer release clears capture");
    toolbar_is_fixed(&rt);
}

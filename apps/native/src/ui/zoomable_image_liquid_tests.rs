use super::*;
use locust_core::workspace_settings::LookChoice;

// These declarations are unchanged from Electron 3f8b2e0b2 shell.css:25376-25418,25479-25487.
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn declaration<'a>(css: &'a str, selector: &str, property: &str) -> &'a str {
    let block = css.split_once(selector).unwrap().1.split_once('}').unwrap().0;
    block.lines().find_map(|line| line.trim().strip_prefix(property))
        .unwrap().trim().trim_end_matches(';')
}

fn rgba(value: &str) -> Color {
    let channels: Vec<f32> = value.strip_prefix("rgba(").unwrap().trim_end_matches(')')
        .split(',').map(|v| v.trim().parse().unwrap()).collect();
    let decode = rune::color::srgb_decode;
    Color { r: decode(channels[0] / 255.0), g: decode(channels[1] / 255.0), b: decode(channels[2] / 255.0), a: channels[3] }
}

fn matching_color(actual: Color, expected: Color) {
    assert!((actual.r - expected.r).abs() < 1e-4
        && (actual.g - expected.g).abs() < 1e-4
        && (actual.b - expected.b).abs() < 1e-4
        && (actual.a - expected.a).abs() < 1e-4,
        "{actual:?}, expected {expected:?}");
}

fn dark_viewer(s: &State, _: &mut rune::Cx<State>) -> El {
    crate::reply_actions::viewer(s, &Palette::new(true)).unwrap_or_else(el)
}

fn light_viewer(s: &State, _: &mut rune::Cx<State>) -> El {
    crate::reply_actions::viewer(s, &Palette::new(false)).unwrap_or_else(el)
}

fn component(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap()
}

// No Electron test pins the material: check the real viewer's toolbar against the Liquid CSS
// and ensure Standard is still opaque, with no backdrop pass.
#[test]
fn the_tools_frost_the_picture_only_in_liquid_with_each_themes_tint_rim_and_hover() {
    let scopes = [":root[data-look='liquid'] {", ":root[data-look='liquid'][data-theme='light'] {"];
    assert!(CSS.contains(".lc-promptrail__tip, .lc-zoomimage__tools"));
    assert!(CSS.contains("backdrop-filter: var(--lc-liquid-blur)"));
    let sigma: f32 = declaration(CSS, scopes[0], "--lc-liquid-blur:").split_once('(').unwrap().1
        .split_once("px").unwrap().0.parse().unwrap();
    let saturation: f32 = declaration(CSS, scopes[0], "--lc-liquid-blur:").split_once("saturate(").unwrap().1
        .split_once(')').unwrap().0.parse().unwrap();
    for (dark, skin) in [(true, scopes[0]), (false, scopes[1])] {
        let viewer = |look| {
            let (mut s, dir) = super::tests::state_in_folder();
            s.mac_glass = true;
            s.settings_panel.liquid_offered = true;
            s.settings_panel.look = look;
            s.file_view = Some((crate::reply_actions::FileTarget { path: "chart.png".into(), start: 0, end: 0 }, Ok(String::new())));
            let mut rt =
                rune::Runtime::new(s, if dark { dark_viewer } else { light_viewer }, (900.0, 700.0), rune::Env::new(dark, 1.0));
            rt.frame(0.0);
            (rt, dir)
        };
        let (rt, _standard_files) = viewer(LookChoice::Standard);
        let standard = component(&rt, "viewer-zoom-tools");
        let standard_scope = if dark { ":root {" } else { ":root[data-theme='light'] {" };
        matching_color(standard.fill, color(declaration(TOKENS, standard_scope, "--lc-bg-raised:")));
        assert!(!rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR));

        // Start with Liquid selected so the CSS measurement does not sample an in-flight theme transition.
        let (mut rt, _liquid_files) = viewer(LookChoice::Liquid);
        let tools = component(&rt, "viewer-zoom-tools");
        matching_color(tools.fill, rgba(declaration(CSS, skin, "--lc-liquid-float:")));
        matching_color(tools.border, rgba(declaration(CSS, skin, "--lc-liquid-rim:")));
        assert_eq!(tools.border_width, 1.0);
        let backdrops = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR).collect::<Vec<_>>();
        assert_eq!(backdrops.len(), 1, "the Liquid toolbar is this viewer's only frosted surface");
        let blur = backdrops[0];
        let pixels_per_point = blur.params[3];
        assert!((blur.params[0] / pixels_per_point - sigma).abs() < 0.01);
        assert!((blur.fill[0] - saturation).abs() < 0.01, "and its `saturate()`");
        // Rune reports layout in points but rounds its paint rectangle to device pixels.
        assert!(blur.rect.iter().zip(tools.rect).all(|(px, pt)| (px / pixels_per_point - pt).abs() <= 1.0),
            "blur paint {:?} is behind toolbar {:?}", blur.rect, tools.rect);

        let actual = component(&rt, "viewer-zoom-actual").rect;
        rt.pointer_move(actual[0] + 5.0, actual[1] + 5.0);
        // Step the hover transition with the same virtual frames as zoomable_image_port_tests.rs.
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        let hover = rgba(declaration(CSS, skin, "--lc-bg-control:")).premul(1.0);
        assert!(rt.instances.iter().any(|i| {
            i.rect.iter().zip(actual).all(|(drawn, layout)| (drawn - layout).abs() <= 1.0)
                && i.fill.iter().zip(hover).all(|(paint, css)| (paint - css).abs() < 0.003)
        }), "Actual size lights with the Liquid control fill");
    }
}

// No Electron case pins the glyph button height: measure the live viewer against the CSS inheritance and padding.
#[test]
fn the_zoom_glyph_buttons_keep_the_body_line_with_three_points_above_and_below() {
    let (mut s, _dir) = super::tests::state_in_folder();
    s.file_view = Some((crate::reply_actions::FileTarget { path: "chart.png".into(), start: 0, end: 0 }, Ok(String::new())));
    let mut rt = rune::Runtime::new(s, dark_viewer, (900.0, 700.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(declaration(CSS, "\nbody {", "line-height:"), "var(--lc-leading-prose)");
    let numeric = |value: &str| value.trim_end_matches("px").parse::<f32>().unwrap();
    let size = numeric(declaration(TOKENS, ":root {", "--lc-text-body:"));
    let leading = numeric(declaration(TOKENS, ":root {", "--lc-leading-prose:"));
    let inset = numeric(declaration(CSS, ".lc-viewer__action,", "padding:"));
    let height = size * leading + 2.0 * inset;
    for key in ["viewer-zoom-out", "viewer-zoom-in"] {
        let h = component(&rt, key).rect[3];
        assert!((h - height).abs() < 0.5, "{key} is {h}pt tall; Electron uses {height}pt");
    }
}

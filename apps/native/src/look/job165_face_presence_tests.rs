//! The two live working marks in the matched rich window, not a detached dot specimen.
use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn declaration<'a>(block: &'a str, key: &str) -> &'a str {
    // Match a property, not a substring such as inline-size or border-width.
    block.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(':'))
        .unwrap().trim().trim_end_matches(';')
}

fn token(s: &str) -> &str {
    s.split_once("var(--lc-").unwrap().1.split_once(')').unwrap().0
}

fn px(s: &str) -> f32 {
    s.split_whitespace().next().unwrap().strip_suffix("px").unwrap().parse().unwrap()
}

fn settles(dark: bool) -> Box<rune::Runtime<crate::State>> {
    let mut state = crate::State::default();
    crate::scenes::thread_rich_scene(&mut state);
    // Match the Electron fixture opened through its sidebar row (Sidebar.tsx:1236).
    state.selected = state.teammates.iter().position(|mate| mate.id == "codec").unwrap();
    state.browser.initialized = true;
    state.appearance = Some(dark);
    state.layout_pref = "wide".into();
    let mut rt = Box::new(rune::Runtime::with_text(
        state, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    for _ in 0..12 { rt.frame(1.0/60.0); }
    rt
}

// Electron TeammateBot.tsx:521, shell.css:5308–5315,15739–15763.
// The 40px header face and the supersampled 32px roster face share the CSS
// content diameter, ink, rim and independent centre anchored to the body.
#[test]
fn working_faces_paint_electrons_fixed_diameter_and_sidebar_coloured_rim() {
    use crate::look::faces::{drawn_look, drawn_presence, drawn_shape};
    let presence = rule("\n.lc-presence {");
    let radius = px(declaration(presence, "width")) / 2.0;
    assert_eq!(px(declaration(presence, "height")), radius * 2.0);
    let border = declaration(presence, "border");
    let live = declaration(rule("\n.lc-presence--live {"), "background");
    for dark in [true, false] {
        let rt = settles(dark);
        let colors = crate::look::tokens(dark);
        for (slot, face_key) in [
            ("thread-header-face", "thread-header-face"),
            ("roster-codec", "bot-roster-codec"),
        ] {
            let measured = rt.elements().into_iter()
                .find(|e| e.key.as_deref() == Some(face_key)).unwrap_or_else(|| panic!("missing {face_key}")).target[2];
            assert_eq!(drawn_presence(slot), Some(Some(PresenceDot::Working)), "{slot} is the real working face");
            let size = draw_size_for(measured);
            let (name, _) = drawn_look(slot).unwrap();
            let bounds = bounds_of_subpaths(&parse_svg_subpaths(&outline_of(&name).body));
            let anchor = anchors_of(bounds).dot;
            let (x, y) = (anchor.x as f32 * size, anchor.y as f32 * size);
            let inside = radius * (size / measured);
            let outside = inside + px(border) * (size / measured);
            let witness = Shape::new()
                .fill(disc_points(x, y, outside, outside, 24), colors.color(token(border)))
                .fill(disc_points(x, y, inside, inside, 24), colors.color(token(live)));
            // Rune's Shape has an opaque paint list. Its debug witness lets us
            // check the last two performed fills in the real canvas without
            // guessing from antialiased edge pixels.
            let witness = format!("{witness:?}");
            let expected = witness.split_once("ops: [").unwrap().1.split_once("], view_box").unwrap().0;
            let shape = drawn_shape(slot).expect("the actual canvas was built");
            let shape = format!("{shape:?}");
            let painted = shape.split_once("ops: [").unwrap().1.split_once("], view_box").unwrap().0;
            assert!(painted.ends_with(expected), "{slot} must paint the CSS disc and rim, dark={dark}");
        }
    }
}

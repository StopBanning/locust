use super::*;
use rune::{Env, Runtime, TextStyle};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn css(selector: &str, property: &str) -> &'static str {
    let body = SHELL.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    body.split(';').find_map(|d| d.trim().strip_prefix(&format!("{property}:")).map(str::trim)).unwrap()
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)
}

fn window(s: State, dark: bool) -> Runtime<State> {
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0), fonts());
    settle(&mut rt);
    rt
}

fn settle<S: 'static>(rt: &mut Runtime<S>) {
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
}

fn rect_for(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap().rect
}

fn glyphs<S: 'static>(rt: &Runtime<S>, rect: [f32; 4]) -> Vec<&rune::render::Instance> {
    let [x, y, w, h] = rect;
    rt.instances.iter().filter(|i| {
        let [gx, gy, gw, gh] = i.rect;
        i.params[1] == rune::render::KIND_GLYPH
            && gx >= x - 2.0 && gx + gw <= x + w + 2.0
            && gy >= y - 2.0 && gy + gh <= y + h + 2.0
    }).collect()
}

fn glyph_form<S: 'static>(rt: &Runtime<S>, rect: [f32; 4]) -> Vec<[f32; 2]> {
    glyphs(rt, rect).iter().map(|i| [i.rect[2], i.rect[3]]).collect()
}

fn bare_reference(name: String, style: TextStyle, dark: bool) -> Runtime<(String, TextStyle)> {
    let mut rt = Runtime::with_text((name, style), |(name, style), _| {
        col().child(text(name.clone()).font(*style).key("typography-probe"))
    }, (300.0, 80.0), Env::new(dark, 1.0), fonts());
    rt.frame(0.0);
    rt
}

// Electron Screens.tsx:699–713,900–905 at 3f8b2e0b2: both titles use .lc-rostercard__name.
// shell.css:12181–12185 gives the teammate-name token and weight 500.
#[test]
fn job170_team_names_and_new_teammate_use_electrons_painted_weight() {
    for dark in [true, false] {
        let mut s = State::default();
        crate::scenes::people_scene(&mut s);
        s.appearance = Some(dark);
        s.people_panel.team["teammates"][0]["name"] = serde_json::json!("Wide Team MMMW");
        let rt = window(s, dark);
        let l = crate::look::controls::Look::new(dark);
        let size_token = css(".lc-rostercard__name", "font-size").strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
        let size = l.t.px(size_token);
        let weight = css(".lc-rostercard__name", "font-weight").parse().unwrap();
        for name in ["Wide Team MMMW", "New teammate"] {
            let node = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(name) && e.rect[0] > 268.0)
                .unwrap_or_else(|| panic!("missing Team card title {name}"));
            let actual = glyph_form(&rt, node.rect);
            let expected = bare_reference(name.into(), TextStyle::new(size, weight).lh(size * type_::LEADING), dark);
            let expected_rect = expected.elements().into_iter().find(|e| e.key.as_deref() == Some("typography-probe")).unwrap().rect;
            let expected = glyph_form(&expected, expected_rect);
            assert!(!actual.is_empty() && actual.len() == expected.len(), "{name}: {actual:?} versus {expected:?}");
            assert_eq!(actual, expected, "{name}: the mounted text should paint the CSS-weight glyphs");
        }
    }
}

fn segment_glyph_ink(rt: &Runtime<State>, key: &str, ink: Color) {
    let gs = glyphs(rt, rect_for(rt, key));
    let want = ink.premul(1.0);
    assert!(!gs.is_empty(), "{key}: actual glyphs");
    for g in gs {
        assert!(g.fill.iter().zip(want).all(|(a,b)| (*a-b).abs() < 0.005),
            "{key}: paint {:?}, CSS {:?}", g.fill, want);
    }
}

// Electron Screens.tsx:3131–3158 mounts the code-face choices as .lc-segmented .lc-button.
// shell.css:3624–3644 at 3f8b2e0b2: only the unselected segment lifts from muted to secondary.
#[test]
fn job170_appearance_code_face_preview_uses_electrons_idle_hover_and_selected_ink() {
    let token = |v: &'static str| v.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let muted = l.c(token(css(".lc-segmented > .lc-button", "color")));
        let secondary = l.c(token(css(".lc-segmented > .lc-button:hover:not(:disabled):not(.is-active)", "color")));
        let primary = l.c(token(css(".lc-segmented > .lc-button.is-active,\n.lc-segmented > .lc-button.is-active:hover:not(:disabled)", "color")));
        for selected in ["geist", "paper"] {
            let choice = |id| format!("settings-code-font-{id}");
            let other = if selected == "geist" { "paper" } else { "geist" };
            let mut s = State::default();
            crate::settings_panel::scene(&mut s);
            s.appearance = Some(dark);
            s.settings_panel.settings.code_font = selected.into();
            let mut rt = window(s, dark);
            segment_glyph_ink(&rt, &choice(other), muted);
            segment_glyph_ink(&rt, &choice(selected), primary);
            let (x,y) = rt.find(&choice(other)).unwrap();
            rt.pointer_move(x,y);
            settle(&mut rt);
            segment_glyph_ink(&rt, &choice(other), secondary);
            segment_glyph_ink(&rt, &choice(selected), primary);
            let (x,y) = rt.find(&choice(selected)).unwrap();
            rt.pointer_move(x,y);
            settle(&mut rt);
            segment_glyph_ink(&rt, &choice(selected), primary);
            segment_glyph_ink(&rt, &choice(other), muted);
        }
    }
}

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

fn glyph_form<S: 'static>(rt: &Runtime<S>, rect: [f32; 4], ink: Color) -> Vec<[f32; 2]> {
    let ink = ink.premul(1.0);
    // The Team heading flexes across the three action marks. Icons are
    // atlas instances too; compare exactly the name ink, not those marks.
    glyphs(rt, rect).into_iter()
        .filter(|i| i.fill.iter().zip(ink).all(|(a,b)| (*a-b).abs() < 0.002))
        .map(|i| [i.rect[2], i.rect[3]]).collect()
}

fn bare_reference(name: String, style: TextStyle, ink: Color, dark: bool) -> Runtime<(String, TextStyle, Color)> {
    let mut rt = Runtime::with_text((name, style, ink), |(name, style, ink), _| {
        col().child(text(name.clone()).font(*style).color(*ink).key("typography-probe"))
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
        let ink = l.c(css(".lc-rostercard__name", "color").strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap());
        for name in ["Wide Team MMMW", "New teammate"] {
            let node = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(name) && e.rect[0] > 268.0)
                .unwrap_or_else(|| panic!("missing Team card title {name}"));
            let actual = glyph_form(&rt, node.rect, ink);
            let expected = bare_reference(name.into(), TextStyle { size, weight, ..type_::BODY }.lh(size * type_::LEADING), ink, dark);
            let expected_rect = expected.elements().into_iter().find(|e| e.key.as_deref() == Some("typography-probe")).unwrap().rect;
            let expected = glyph_form(&expected, expected_rect, ink);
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
// Screens.tsx:3147–3155 puts onClick on that same named radio, not on the segment's wrapper.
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
            let dir = crate::tests::TempDir::new();
            let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
            let settings = crate::workspace_settings::write_settings(&store, &serde_json::json!({ "codeFont": selected })).unwrap();
            s.settings_panel.settings = settings;
            s.data = Some(store.clone());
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

            // Press the unselected radio only after its preview has reached the hover ink.
            let (x, y) = rt.find(&choice(other)).unwrap();
            rt.pointer_move(x, y);
            settle(&mut rt);
            segment_glyph_ink(&rt, &choice(other), secondary);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(&mut rt);
            // The save lands on its own worker.
            crate::settings_panel::finish_io_test(&mut rt.state);
            settle(&mut rt);
            assert_eq!(crate::workspace_settings::load(&store).unwrap().code_font, other);
            assert_eq!(crate::look_picker::tests::checked_in(&rt, "settings-code-font"),
                [if other == "paper" { "Paper Mono" } else { "Geist Mono" }]);
            segment_glyph_ink(&rt, &choice(other), primary);
            segment_glyph_ink(&rt, &choice(selected), muted);
        }
    }
}

// Electron Screens.tsx:732–759. The later .lc-iconbutton (shell.css:17683–17699) wins over the
// roster's 26px declaration. .lc-ghostbutton (11272–11282) transitions background only; the
// primary mark and scale land and return at once (shell.css:267–269).
#[test]
fn job170_team_action_buttons_have_electrons_instant_press_and_tweened_wash() {
    fn scene_node(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap()
    }
    let width: f32 = css(".lc-iconbutton", "width").trim_end_matches("px").parse().unwrap();
    let active = css(".lc-iconbutton:active:not(:disabled)", "transform");
    let scale: f32 = active.strip_prefix("scale(").unwrap().trim_end_matches(')').parse().unwrap();
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let wash_time = l.t.raw("motion-hover").trim_end_matches("ms").parse::<f32>().unwrap() / 1000.0;
        let mut s = State::default();
        crate::scenes::people_scene(&mut s);
        s.appearance = Some(dark);
        let mut rt = window(s, dark);
        let mut last: Option<f32> = None;
        for action in ["message", "edit", "remove"] {
            let key = format!("team-{action}-argon");
            let node = scene_node(&rt, &key);
            let [x, _, w, h] = node.rect;
            assert_eq!([w,h], [width,width], "{action} button in the mounted Team card");
            if let Some(right) = last {
                assert!((x - right - l.t.px("space-1")).abs() < 0.02, "Electron's gap between the actions");
            }
            last = Some(x+w);
            let wash = |rt: &Runtime<State>| {
                rt.elements().into_iter().find(|e| e.path.starts_with(&node.path)
                    && e.key.as_deref() == Some("team-action-wash") && !e.exiting).unwrap().hover
            };
            let (cx,cy) = rt.find(&key).unwrap();
            rt.pointer_move(cx,cy);
            rt.frame(f64::from(wash_time / 4.0));
            let early = wash(&rt);
            assert!(early > 0.02 && early < 0.98, "{action} wash must still be fading: {early}");
            rt.frame(f64::from(wash_time));
            assert!((wash(&rt) - 1.0).abs() < 0.002, "Electron completes its timed wash");
            rt.pointer_down(cx,cy);
            rt.frame(0.0);
            assert!((scene_node(&rt,&key).scale - scale).abs() < 0.002, "the down snaps to Electron's active scale");
            rt.pointer_move(1000.0,700.0);
            rt.pointer_up(1000.0,700.0);
            rt.frame(0.0);
            assert!((scene_node(&rt,&key).scale - 1.0).abs() < 0.002, "release has no scale transition");
            rt.frame(f64::from(wash_time / 4.0));
            let leaving = wash(&rt);
            assert!(leaving > 0.02 && leaving < 0.98, "{action} wash must still be leaving: {leaving}");
            settle(&mut rt);
        }
    }
}

// Screens.tsx:701–710 and :3228–3232 use the stock bot. Bot.tsx:2272–2279
// only supplies a glass screen when enabled, not a dark plate behind stock eyes.
#[test]
fn team_and_appearance_paint_stock_eyes_without_the_legacy_visor() {
    let legacy = format!("{:?}", rune::color::hex("#0e121ae8").unwrap());
    for dark in [true, false] {
        for key in ["team-face-argon", "settings-plush-bot-clover"] {
            let mut s = State::default();
            if key.starts_with("team") { crate::scenes::people_scene(&mut s); }
            else { crate::settings_panel::scene(&mut s); }
            s.appearance = Some(dark);
            s.settings_panel.settings.terminal_faces = false;
            let mut rt = window(s, dark);
            let shape = crate::look::faces::drawn_shape(key).expect("the mounted view painted the real vector face");
            let paint = format!("{shape:?}");
            assert!(!shape.is_empty() && !paint.contains(&legacy), "{key} drew the old solid visor");
            if key.starts_with("team") {
                rt.update(|s, tx| {
                    s.bot_stage.set_hover(key, true);
                    for frame in 1..=12 {
                        let _ = s.bot_stage.poll(f64::from(frame) / 12.0, false, true, tx);
                    }
                });
                let next = crate::look::faces::drawn_shape(key).unwrap();
                assert_ne!(shape, next, "the actual Team rig advanced without rebuilding the window");
                assert!(!format!("{next:?}").contains(&legacy), "the live paint put the old visor back");
            }
        }
    }
}

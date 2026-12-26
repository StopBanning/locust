//! Measured from the pinned Electron renderer, not a picture assertion.
use super::*;

const ELECTRON: &str = include_str!("thread_header_electron_geometry.json");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn electron_face_lift() -> f32 {
    let bounce = SHELL.split_once("@keyframes lcBotBounce {").unwrap().1
        .split_once("\n}").unwrap().0;
    bounce.split("translateY(").skip(1)
        .filter_map(|step| step.split_once("%)"))
        .map(|(value, _)| -value.parse::<f32>().unwrap() / 100.0)
        .fold(0.0, f32::max)
}
const SMOOTHING: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

fn near(got: f32, expected: f32, what: &str) {
    assert!((got - expected).abs() <= 0.65, "{what}: Native {got:.2}, Electron {expected:.2}");
}

fn right(r: [f32; 4]) -> f32 { r[0] + r[2] }
fn bottom(r: [f32; 4]) -> f32 { r[1] + r[3] }
fn mid_y(r: [f32; 4]) -> f32 { r[1] + r[3] / 2.0 }

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

fn window(size: (f32, f32), dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    struct TestClock(Option<i64>);
    impl Drop for TestClock {
        fn drop(&mut self) {
            crate::messages::TEST_NOW_MS.set(self.0);
        }
    }
    let _restore = TestClock(crate::messages::TEST_NOW_MS.replace(Some(1_762_620_240_000)));
    let mut s = State::default();
    if dark {
        crate::scenes::thread_rich_scene(&mut s);
    } else {
        crate::scenes::thread_rich_light_scene(&mut s);
    }
    s.browser.initialized = true;
    let mut rt = rune::Runtime::with_text(s, crate::view, size, rune::Env::new(dark, 1.0), fonts(smoothing));
    for _ in 0..25 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn item(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("window did not draw {key}"))
}

fn rect(value: &serde_json::Value) -> [f32; 4] {
    std::array::from_fn(|i| value["rect"][i].as_f64().expect("measured Electron rect") as f32)
}

fn computed(value: &serde_json::Value, name: &str) -> f32 {
    value[name].as_str().unwrap_or_else(|| panic!("missing computed {name}"))
        .trim_end_matches("px").parse().unwrap()
}

fn measured(dump: &serde_json::Value, dark: bool, width: f32) -> &serde_json::Value {
    let scene = if dark { "thread-rich" } else { "thread-rich-light" };
    &dump[scene][(width as u32).to_string().as_str()]
}

// No Electron interaction case: App.tsx:10161–10209 + shell.css:569–579,610–629,644–647,658–663.
// Compare the actual header boxes from the real window at both capture sizes and both font smoothings.
#[test]
fn the_conversation_header_matches_electrons_box_at_both_widths() {
    let dump: serde_json::Value = serde_json::from_str(ELECTRON).unwrap();
    let lift_limit = electron_face_lift();
    assert!(lift_limit > 0.0, "Electron's working face has a bounce");
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            let e = measured(&dump, dark, size.0);
            let eh = rect(&e["header"]);
            let ef = rect(&e["face"]);
            let ew = rect(&e["who"]);
            let ea = rect(&e["actions"]);
            for smoothing in SMOOTHING {
                let rt = window(size, dark, smoothing);
                let h = item(&rt, "thread-header");
                let shown_face = item(&rt, "thread-header-face");
                // App.tsx:10166–10188 mounts the live face. TeammateBot.tsx:432–435
                // gives it a fixed layout box; shell.css:5466–5499 translates the
                // painted face without moving that box. The two clocks are not in phase.
                let face = shown_face.target;
                let who = item(&rt, "thread-header-who").rect;
                let actions = item(&rt, "thread-header-actions").rect;
                near(h.rect[3], eh[3], "header height");
                near(face[0] - h.rect[0], ef[0] - eh[0], "left inset");
                near(right(h.rect) - right(actions), right(eh) - right(ea), "right inset");
                near(face[2], ef[2], "teammate face size");
                near(who[0] - right(face), ew[0] - right(ef), "face-to-title gap");
                near(mid_y(face) - h.rect[1], mid_y(ef) - eh[1], "face layout vertical centre");
                near(shown_face.rect[0], face[0], "bounce preserves the face's x");
                near(shown_face.rect[2], face[2], "bounce preserves the face's width");
                near(shown_face.rect[3], face[3], "bounce preserves the face's height");
                let lift = mid_y(face) - mid_y(shown_face.rect);
                assert!((-0.05..=face[3] * lift_limit + 0.05).contains(&lift),
                    "the painted face stays inside Electron's bounce: lift {lift:.2}");
                near(mid_y(who) - h.rect[1], mid_y(ew) - eh[1], "two-line title vertical centre");
                near(mid_y(actions) - h.rect[1], mid_y(ea) - eh[1], "actions vertical centre");
                assert_eq!(h.fill.hex(), e["header"]["backgroundColor"].as_str().unwrap());
                let keys = ["inspector-open", "terminal-toggle", "browser-toggle", "thread-header-more"];
                let mut previous: Option<[f32; 4]> = None;
                for key in keys {
                    let control = item(&rt, key);
                    near(control.rect[2], ea[3], "icon's layout width");
                    near(control.rect[3], ea[3], "icon's layout height");
                    if let Some(before) = previous {
                        near(control.rect[0] - right(before), computed(&e["actions"], "columnGap"),
                            "space between present actions");
                    }
                    previous = Some(control.rect);
                    assert!(control.rect[0] >= actions[0] && right(control.rect) <= right(actions) + 0.01,
                        "header still offers {key}");
                }
            }
        }
    }
}

// The title line and mission line inherit the body leading, with no extra row gap.
// Electron shell.css:29,610–629,644–647,658–663; tokens.css:499,545,570,576.
#[test]
fn the_conversation_header_keeps_the_two_measured_type_lines() {
    let dump: serde_json::Value = serde_json::from_str(ELECTRON).unwrap();
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            let e = measured(&dump, dark, size.0);
            let titleline = rect(&e["titleline"]);
            let mission = rect(&e["mission"]);
            for smoothing in SMOOTHING {
                let rt = window(size, dark, smoothing);
                let title = item(&rt, "thread-header-titleline").rect;
                let line = item(&rt, "thread-header-mission").rect;
                let name = item(&rt, "thread-header-name");
                let role = item(&rt, "thread-header-role");
                let route = item(&rt, "thread-header-route");
                near(title[3], titleline[3], "name line height");
                near(line[3], mission[3], "runtime/model line height");
                near(line[1] - bottom(title), mission[1] - bottom(titleline), "line gap");
                let en = rect(&e["name"]);
                let er = rect(&e["role"]);
                near(role.rect[0] - right(name.rect), er[0] - right(en), "name-to-role gap");
                near(role.rect[1] - name.rect[1], er[1] - en[1], "role sits on the title baseline");
                assert_eq!(name.text.as_deref(), Some("Codec"));
                // App.tsx:10255–10358 puts the role and the runtime on the first
                // line and keeps the model (and news) on the second.
                // One span (App.tsx:10179-10192): the role, the separator, the mark inline, the runtime.
                assert_eq!(role.text.as_deref(), Some("Code & Migrations · Codex CLI"));
                near(role.rect[2], er[2], "the role span's width, its mark inline");
                assert!(route.text.as_deref().is_some_and(|t| t.starts_with("GPT-6.1 Sol")));
                assert!(!route.text.as_deref().unwrap().contains("Codex"));
                for (actual, css) in [(&name, &e["name"]), (&role, &e["role"]), (&route, &e["mission"])] {
                    let style = rune::TextStyle {
                        size: computed(css, "fontSize"),
                        weight: computed(css, "fontWeight"),
                        line_height: computed(css, "lineHeight"),
                        ..type_::BODY
                    };
                    let mut reference = rune::Runtime::with_text(
                        (actual.text.clone().unwrap(), style),
                        |(word, style), _| row().items_start().child(text(word.clone()).key("reference").font(*style)),
                        size, rune::Env::new(dark, 1.0), fonts(smoothing),
                    );
                    reference.frame(0.0);
                    let wanted = reference.elements().into_iter().find(|e| e.key.as_deref() == Some("reference")).unwrap();
                    // The role span holds the runtime's 12px mark and its 0.42em gap inline (App.tsx:10179-10192,
                    // shell.css:409-421): its width is Electron's measured span, not the words' alone.
                    let inline_mark = if std::ptr::eq(actual, &role) { 12.0 + 0.42 * style.size } else { 0.0 };
                    near(actual.rect[2], wanted.rect[2] + inline_mark, "glyph measure at Electron's size and weight");
                    near(actual.rect[3], wanted.rect[3], "computed line height");
                    assert_eq!(actual.text_color.unwrap().hex(), css["color"].as_str().unwrap());
                }
            }
        }
    }
}

// case: App.tsx:10191–10207, shell.css:610–614,627–649 — the runtime line is on the name's baseline.
#[test]
fn the_header_name_and_runtime_have_one_baseline() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let rule = SHELL.split_once(".lc-workroom__titleline {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("align-items: baseline;"));
    let dump: serde_json::Value = serde_json::from_str(ELECTRON).unwrap();
    for dark in [true, false] {
        let rt = window((1219., 800.), dark, rune::FontSmoothing::Off);
        let css = measured(&dump, dark, 1215.);
        let pair = |key, css: &serde_json::Value| {
            let font = rune::TextStyle {
                size: computed(css, "fontSize"),
                weight: computed(css, "fontWeight"),
                line_height: computed(css, "lineHeight"),
                ..type_::BODY
            };
            bottom(item(&rt, key).rect) - rune::text::line_descent(font)
        };
        let name = pair("thread-header-name", &css["name"]);
        let role = pair("thread-header-role", &css["role"]);
        assert!((name - role).abs() < 0.05, "shared name/runtime baseline: {name} vs {role}");
    }
}

// Job232: the hanging face in a narrow transcript must not hug the
// sidebar. The real workroom, with each side-panel fixture, measures the
// same eight-point reserve outside the existing hanging gutter.
#[test]
fn job232_sidebar_clearance_survives_each_real_side_pane(){
    #[inline(never)]
    fn measure(seed:fn(&mut State),panel:&str){
        let mut s=State::default();
        seed(&mut s);
        // Preserve each panel and use one real reply in the main pane.
        crate::scenes::reply_code_scene(&mut s);
        s.browser.initialized=true;
        s.layout_pref="wide".into();
        let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1240.0,860.0),rune::Env::new(true,1.0)));
        for _ in 0..20{rt.frame(1.0/60.0);}
        let drawn=rt.elements();
        let messages=drawn.iter().find(|e|e.key.as_deref()==Some("messages")).unwrap();
        let face=drawn.iter().find(|e|e.key.as_deref().is_some_and(|k|k.starts_with("thread-face-")&&!k.starts_with("thread-face-live-"))).expect("a real reply face");
        assert!(drawn.iter().any(|e|e.key.as_deref()==Some(panel)),"{panel} was not drawn");
        assert!(face.rect[0]-messages.rect[0]>=15.5, "{panel}: face {:?}, transcript {:?}",face.rect,messages.rect);
        let box_=drawn.iter().find(|e|e.key.as_deref()==Some("composer-box")).unwrap();
        assert!((box_.rect[0]-face.rect[0]-16.0).abs()<0.6, "{panel}: hanging face {:?}, composer {:?}",face.rect,box_.rect);
    }
    measure(crate::scenes::file_viewer_scene,"file-reader");
    measure(crate::browser_panel::scene,"browser-panel");
    measure(crate::terminal_panel::scene,"terminal-panel");
    measure(crate::scenes::org_beside_scene,"beside-panel");
}

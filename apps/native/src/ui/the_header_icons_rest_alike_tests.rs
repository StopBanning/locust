//! Big Brother M3: the conversation header's four icons (Activity, Terminal, Browser, More) rest in one tone. Electron
//! draws all four with one rule, `.lc-headicon` (shell.css:15965-15997): `--lc-text-muted` at rest (:15974),
//! `--lc-text-primary` under the pointer (:15980-15983), a 15-point glyph each (App.tsx:10364 Activity,
//! TerminalToggle.tsx:17, BrowserToggle.tsx:28, App.tsx:10435 More), and 0.4 only while disabled (:15990-15993), which
//! only the organization's refusal makes them (TerminalToggle.tsx:13, BrowserToggle.tsx:24). Activity and Browser were
//! the kit's icon button: a 16-point glyph that stayed muted under the pointer while Terminal and More lit up. Read from
//! what the window paints, in the real window.
use super::*;
use rune::{Env, Runtime};

const ICONS: [&str; 4] = ["inspector-open", "terminal-toggle", "browser-toggle", "thread-header-more"];

fn window(dark: bool) -> Runtime<State> {
    let mut s = State::default();
    if dark {
        crate::scenes::thread_rich_scene(&mut s);
    } else {
        crate::scenes::thread_rich_light_scene(&mut s);
    }
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0));
    for _ in 0..5 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The glyph inside `key`'s box.
fn glyph(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    let all = rt.elements();
    let at = all.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    all.into_iter().find(|e| !e.exiting && e.parent == Some(at) && e.text_color.is_some()).unwrap_or_else(|| panic!("no glyph in {key}"))
}

/// The ink `key`'s glyph is painted in, straight: the most opaque paint inside the glyph's own 15-point square.
fn ink(rt: &Runtime<State>, key: &str) -> [f32; 3] {
    let g = glyph(rt, key).rect;
    let paint = rt
        .instances
        .iter()
        .filter(|i| i.rect[0] >= g[0] - 0.5 && i.rect[1] >= g[1] - 0.5 && i.rect[0] + i.rect[2] <= g[0] + g[2] + 0.5 && i.rect[1] + i.rect[3] <= g[1] + g[3] + 0.5 && i.fill[3] > 0.0)
        .max_by(|a, b| a.fill[3].total_cmp(&b.fill[3]))
        .unwrap_or_else(|| panic!("{key}'s glyph paints nothing"));
    let f = paint.fill;
    [f[0] / f[3], f[1] / f[3], f[2] / f[3]]
}

fn same_ink(got: [f32; 3], want: Color) -> bool {
    (got[0] - want.r).abs() < 0.02 && (got[1] - want.g).abs() < 0.02 && (got[2] - want.b).abs() < 0.02
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

// case: shell.css:15965-15977 (`.lc-headicon`: 30 square, `--lc-text-muted`) with a 15-point glyph in each
// (App.tsx:10364, TerminalToggle.tsx:17, BrowserToggle.tsx:28, App.tsx:10435): all four header icons have the same
// resting colour, at the same size, none of them dimmed (Big Brother M3).
#[test]
fn all_four_header_icons_rest_in_the_same_colour_at_the_same_size() {
    for dark in [true, false] {
        let rt = window(dark);
        let l = crate::look::controls::Look::new(dark);
        let muted = l.c("text-muted");
        for key in ICONS {
            let g = glyph(&rt, key);
            assert_eq!(g.text_color, Some(muted), "{key} (dark {dark}) rests in --lc-text-muted");
            assert!(same_ink(ink(&rt, key), muted), "{key} (dark {dark}) paints --lc-text-muted: {:?}", ink(&rt, key));
            assert!((g.rect[2] - 15.0).abs() < 0.01 && (g.rect[3] - 15.0).abs() < 0.01, "{key} (dark {dark}): 15-point glyph, {:?}", g.rect);
            let b = info(&rt, key).rect;
            assert!((b[2] - 30.0).abs() < 0.01 && (b[3] - 30.0).abs() < 0.01, "{key} (dark {dark}): 30-point box, {:?}", b);
            assert_eq!(info(&rt, key).opacity, 1.0, "{key} (dark {dark}) is not dimmed");
        }
    }
}

// case: shell.css:15980-15983 (`.lc-headicon:hover:not(:disabled)`: `--lc-text-primary` on `--lc-hover-surface`): each of
// the four lights the same way under the pointer, so none reads as off beside the others.
#[test]
fn each_header_icon_lights_to_primary_under_the_pointer() {
    let mut rt = window(true);
    let l = crate::look::controls::Look::new(true);
    for key in ICONS {
        let r = info(&rt, key).rect;
        rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        settle(&mut rt);
        assert!(same_ink(ink(&rt, key), l.c("text-primary")), "{key} lights to --lc-text-primary: {:?}", ink(&rt, key));
        rt.pointer_move(5.0, 790.0);
        settle(&mut rt);
        assert!(same_ink(ink(&rt, key), l.c("text-muted")), "{key} goes back to --lc-text-muted: {:?}", ink(&rt, key));
    }
}

fn refuse(features: &[&str]) {
    let policy = features.iter().map(|k| (k.to_string(), serde_json::json!(false))).collect();
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/test/policy.json".into(),
        present: true,
        policy,
        error: None,
    }));
}

struct Back;
impl Drop for Back {
    fn drop(&mut self) {
        locust_core::org_policy::use_policy_on_this_thread(None);
    }
}

// case: shell.css:15990-15993 (`.lc-headicon:disabled { opacity: 0.4 }`), disabled only by a refusal
// (TerminalToggle.tsx:13, BrowserToggle.tsx:24): only an icon that cannot be used is dimmed, the rest stay whole.
#[test]
fn only_an_icon_the_organization_turned_off_is_dimmed() {
    let _back = Back;
    refuse(&["terminal", "browser"]);
    let rt = window(true);
    for key in ICONS {
        let want = if matches!(key, "terminal-toggle" | "browser-toggle") { 0.4 } else { 1.0 };
        assert!((info(&rt, key).opacity - want).abs() < 1e-3, "{key}: opacity {} (want {want})", info(&rt, key).opacity);
    }
    let l = crate::look::controls::Look::new(true);
    for key in ICONS {
        assert_eq!(glyph(&rt, key).text_color, Some(l.c("text-muted")), "{key}: the same tone under the dimming");
    }
}

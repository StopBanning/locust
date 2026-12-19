use super::*;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn number_after(source: &str, marker: &str) -> f32 {
    source.split_once(marker).unwrap().1.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next().unwrap().parse().unwrap()
}

fn near(a: f32, b: f32, tolerance: f32) {
    assert!((a - b).abs() <= tolerance, "{a} versus {b}");
}

fn elt(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in mounted window"))
}

fn window(dark: bool, reduce: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.appearance = Some(dark);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.on_key = Some(crate::on_key);
    rt.set_system_reduced_motion(reduce);
    rt.frame(0.0);
    rt
}

fn open(rt: &mut Runtime<State>) {
    rt.key(KeyEvent { key: Key::Command('k'), mods: Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() } });
    rt.frame(0.0);
    assert!(rt.state.palette_open, "the window's real palette shortcut");
}

#[test]
fn palette_opens_on_electrons_tween_and_stays_pinned() {
    // shell.css:10670–10690,13268–13285, tokens.css:784; CommandPalette.tsx:127–129.
    let sheet = SHELL.split_once(".lc-scrim--top {").unwrap().1;
    let top = number_after(sheet, "padding-top: calc(");
    let panel_time = number_after(sheet, "animation: lcDialogIn ") / 1000.0;
    let scrim_time = number_after(SHELL, "animation: lcScrimIn ") / 1000.0;
    let travel = number_after(SHELL, "transform: translateY(8px) scale(");
    let y_step = number_after(SHELL, "from { opacity: 0; transform: translateY(");
    let ease = TOKENS.split_once("--lc-ease-out: cubic-bezier(").unwrap().1.split_once(')').unwrap().0
        .split(',').map(|x| x.trim().parse::<f32>().unwrap()).collect::<Vec<_>>();
    let ease = rune::Easing::cubic(ease[0], ease[1], ease[2], ease[3]);
    for dark in [true, false] {
        let mut rt = window(dark, false);
        open(&mut rt);
        let panel = elt(&rt, "command-palette");
        near(panel.target[1], top, 0.05);
        near(panel.scale, travel, 0.002);
        near(panel.rect[1], top + y_step + panel.target[3] * (1.0 - travel) * 0.5, 0.1);
        near(elt(&rt, "dialog-scrim-palette").opacity, 0.0, 0.002);
        let t = (panel_time * 0.4) as f64;
        rt.frame(t);
        let scrim = elt(&rt, "dialog-scrim-palette");
        let panel = elt(&rt, "command-palette");
        let surface = ease.eval(t as f32 / panel_time);
        near(scrim.opacity, ease.eval(t as f32 / scrim_time), 0.04);
        near(panel.opacity / scrim.opacity, surface, 0.04);
        // The CSS animates the whole panel, not its input or the results a second time.
        near(elt(&rt, "palette-query").opacity, panel.opacity, 0.004);
        near(panel.scale, travel + (1.0 - travel) * surface, 0.002);
        near(panel.target[1], top, 0.05);

        for _ in 0..20 { rt.frame(0.02); }
        let full = elt(&rt, "command-palette").rect;
        near(full[1], top, 0.05);
        for ch in "settings".chars() { rt.key(Key::Text(ch.to_string()).into()); }
        for _ in 0..10 { rt.frame(0.02); near(elt(&rt, "command-palette").rect[1], top, 0.05); }
        assert!(elt(&rt, "command-palette").rect[3] < full[3]);
        for _ in "settings".chars() { rt.key(Key::Backspace.into()); }
        for _ in 0..10 { rt.frame(0.02); near(elt(&rt, "command-palette").rect[1], top, 0.05); }
        near(elt(&rt, "command-palette").rect[3], full[3], 0.1);
    }
}

#[test]
fn palette_reduced_motion_and_escape_are_cuts() {
    // shell.css:10685–10690; CommandPalette.tsx:91–103; no exit animation in :13276–13285.
    let mut rt = window(false, true);
    open(&mut rt);
    near(elt(&rt, "dialog-scrim-palette").opacity, 1.0, 0.001);
    near(elt(&rt, "command-palette").scale, 1.0, 0.001);
    near(elt(&rt, "palette-query").opacity, 1.0, 0.001);
    rt.key(Key::Escape.into());
    rt.frame(0.0);
    assert!(!rt.state.palette_open);
    assert!(rt.presented("command-palette").is_none());
    assert!(rt.presented("dialog-scrim-palette").is_none());

    drop(rt);
    let mut normal = window(true, false);
    open(&mut normal);
    for _ in 0..5 { normal.frame(0.02); }
    normal.key(Key::Escape.into());
    normal.frame(0.0);
    assert!(normal.presented("command-palette").is_none());
    assert!(normal.presented("dialog-scrim-palette").is_none());
}

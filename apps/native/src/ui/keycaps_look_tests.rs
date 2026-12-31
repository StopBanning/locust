//! A key to a cap, drawn headless in the shortcuts sheet and the command palette against Keycaps.tsx and shell.css at
//! main 3f8b2e0b2 (`.lc-keycaps`, `.lc-keycaps__chord`, `.lc-keycaps__or`, `.lc-keycaps kbd`). Electron's tests pin the
//! keys (keyboard_sheet_tests.rs); these measure what its stylesheet decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const KEYCAPS_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/Keycaps.tsx");

/// A rule written on one line (`.lc-keycaps { … }`) or over several.
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .split([';', '\n'])
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(str::trim)
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn px(v: &str) -> f32 {
    v.trim().strip_suffix("px").unwrap_or_else(|| panic!("{v} is not px")).parse().unwrap()
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-4 && (a.g - b.g).abs() < 2e-4 && (a.b - b.b).abs() < 2e-4 && (a.a - b.a).abs() < 2e-4
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn sheet(platform: &'static str) -> Runtime<State> {
    let mut rt = match platform {
        "darwin" => Runtime::new(State::default(), |s, _| view_on(s, &Palette::new(true), "darwin"), (760.0, 4000.0), Env::new(true, 1.0)),
        _ => Runtime::new(State::default(), |s, _| view_on(s, &Palette::new(true), "win32"), (760.0, 4000.0), Env::new(true, 1.0)),
    };
    rt.frame(0.0);
    rt
}

/// The caps and "or" words under the sheet row that does `does`, in drawn order, with their boxes.
fn drawn_under(rt: &Runtime<State>, does: &str) -> (ElementInfo, Vec<ElementInfo>) {
    use crate::keyboard_shortcuts::SHORTCUTS;
    let row = SHORTCUTS.iter().find(|r| r.does == does).expect("a row that does it");
    let nth = SHORTCUTS.iter().filter(|r| r.group == row.group).position(|r| r.does == does).unwrap();
    let key = format!("keys-{}-{nth}", row.group.label());
    let els = rt.elements();
    let top = els.iter().position(|e| e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("no {key}"));
    let under = |mut at: usize| loop {
        if at == top {
            break true;
        }
        match els[at].parent {
            Some(up) => at = up,
            None => break false,
        }
    };
    let words = els.iter().enumerate().filter(|(at, e)| *at != top && e.text.is_some() && under(*at)).map(|(_, e)| e.clone()).collect();
    (els[top].clone(), words)
}

#[test]
fn a_cap_is_a_small_raised_key_on_the_chip_ground_corners_of_6() {
    // `.lc-keycaps kbd` (shell.css:25270-25285).
    let l = Look::new(true);
    let rt = sheet("darwin");
    let (_, words) = drawn_under(&rt, "Home");
    let cap = words.iter().find(|e| e.text.as_deref() == Some("1")).expect("the 1 cap");
    assert_eq!(cap.role, "kbd");
    assert!(near(cap.rect[2], px(decl(".lc-keycaps kbd", "min-width"))), "a one-character key at the minimum: {:?}", cap.rect);
    assert!(near(cap.rect[3], px(decl(".lc-keycaps kbd", "height"))), "height: {:?}", cap.rect);
    assert!(near(cap.radius, px(decl(".lc-keycaps kbd", "border-radius"))), "radius {}", cap.radius);
    assert!(same(cap.fill, l.c(token(decl(".lc-keycaps kbd", "background")))), "the chip ground: {:?}", cap.fill);
    let edge = decl(".lc-keycaps kbd", "border");
    assert!(near(cap.border_width, px(edge.split_whitespace().next().unwrap())));
    assert!(same(cap.border, l.c(token(edge.split_whitespace().nth(2).unwrap()))), "the control edge");
    assert!(same(cap.text_color.unwrap(), l.c(token(decl(".lc-keycaps kbd", "color")))), "secondary words");
    assert_eq!(decl(".lc-keycaps kbd", "box-shadow"), "inset 0 -1px 0 var(--lc-border-control)", "the key's lip");
    let lip_color = l.c("border-control");
    let lip_fills = [lip_color.premul(1.0), lip_color.premul_srgb(1.0)];
    let has_lip = rt.instances.iter().any(|i| {
        i.params[1] == rune::render::KIND_INSET
            && (i.uv[0] - 0.0).abs() < 0.05
            && (i.uv[1] + 1.0).abs() < 0.05
            && (i.rect[0] - (cap.rect[0] + 1.0)).abs() < 0.75
            && (i.rect[1] - (cap.rect[1] + 1.0)).abs() < 0.75
            && (i.rect[2] - (cap.rect[2] - 2.0)).abs() < 0.75
            && (i.rect[3] - (cap.rect[3] - 2.0)).abs() < 0.75
            && lip_fills.iter().any(|want| (0..4).all(|k| (i.fill[k] - want[k]).abs() < 2e-3))
    });
    assert!(has_lip, "the drawn 1 cap must paint its inset bottom lip inside {:?}", cap.rect);
    // A wider key grows past the minimum by its padding and edge, centred.
    let pc = sheet("win32");
    let (_, words) = drawn_under(&pc, "Home");
    let ctrl = words.iter().find(|e| e.text.as_deref() == Some("Ctrl")).expect("the Ctrl cap");
    assert!(ctrl.rect[2] > px(decl(".lc-keycaps kbd", "min-width")) + 1.0, "Ctrl is wider than the minimum: {:?}", ctrl.rect);
    assert!(near(ctrl.rect[3], px(decl(".lc-keycaps kbd", "height"))));
}

#[test]
fn a_chords_caps_sit_3_apart_and_chords_8_with_or_and_5_after_it() {
    // `.lc-keycaps` `gap: 4px 8px` (:25267), `.lc-keycaps__chord` `gap: 3px` (:25268), `.lc-keycaps__or`
    // `margin-right: 5px`, mono-caption size, muted (:25269); Keycaps.tsx:22 puts "or" first in each later chord.
    let l = Look::new(true);
    let chord_gap = px(decl(".lc-keycaps__chord", "gap"));
    let across = px(decl(".lc-keycaps", "gap").split_whitespace().nth(1).unwrap());
    let or_after = px(decl(".lc-keycaps__or", "margin-right"));
    assert!(KEYCAPS_TSX.contains("{at > 0 && <span className=\"lc-keycaps__or\">or</span>}"));
    let rt = sheet("win32");
    let (_, words) = drawn_under(&rt, "Previous or next conversation");
    let said: Vec<&str> = words.iter().map(|e| e.text.as_deref().unwrap()).collect();
    assert_eq!(said, ["Alt", "Up", "or", "Alt", "Down"].map(|k| match k {
        "Up" => "↑",
        "Down" => "↓",
        k => k,
    }));
    let right = |e: &ElementInfo| e.rect[0] + e.rect[2];
    assert!(near(words[1].rect[0] - right(&words[0]), chord_gap), "{chord_gap} between a chord's caps");
    assert!(near(words[2].rect[0] - right(&words[1]), across), "{across} between chords, before the or");
    assert!(near(words[3].rect[0] - right(&words[2]), or_after + chord_gap), "{or_after} after the or, and the chord's gap");
    assert!(near(words[4].rect[0] - right(&words[3]), chord_gap));
    let or = &words[2];
    assert_ne!(or.role, "kbd", "the or is not a cap");
    assert!(same(or.text_color.unwrap(), l.c(token(decl(".lc-keycaps__or", "color")))), "muted");
    let size = l.t.px(token(decl(".lc-keycaps__or", "font-size")));
    let line = rune::TextStyle { size, weight: 400.0, line_height: 0.0, ..l.ty.body }.line_px();
    assert!(near(or.rect[3], line), "the mono caption's size: {:?} against {line}", or.rect);
}

#[test]
fn the_caps_sit_at_the_end_of_their_room() {
    // `.lc-keycaps { justify-content: flex-end }` (:25267): the group's last cap ends where its room ends.
    assert!(rule(".lc-keycaps").contains("justify-content: flex-end"));
    // KeyboardSheet.tsx:39–42 and shell.css:25167,25267 give the sheet's inline-flex caps
    // their intrinsic width (capped), not a full lane. Give the shared caps a wider room
    // here to exercise justify-content; the sheet's own trailing position is tested separately.
    let mut rt = Runtime::new((), |_, _| {
        let shortcut = crate::keyboard_shortcuts::SHORTCUTS.iter()
            .find(|item| item.does == "Open the command palette").unwrap();
        let keys = keys_on(shortcut.keys, "darwin", shortcut.control_on_mac);
        caps(&keys, true, "keycaps-with-room".into(), &Palette::new(true)).w_full()
    }, (220.0, 80.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let nodes = rt.elements();
    let group = nodes.iter().find(|el| el.key.as_deref() == Some("keycaps-with-room")).unwrap();
    let words: Vec<_> = nodes.iter().filter(|el| el.text.is_some()).collect();
    let last = words.last().unwrap();
    assert!(near(last.rect[0] + last.rect[2], group.rect[0] + group.rect[2]), "at the end: {:?} in {:?}", last.rect, group.rect);
    assert!(words[0].rect[0] > group.rect[0] + 1.0, "not at the start");
}

#[test]
fn a_lone_character_is_one_key_and_a_chord_splits_at_plus_and_space() {
    // Keycaps.tsx:20 `chord.length === 1 ? [chord] : chord.split(/[+ ]/)`: "+" stays one key; "Ctrl+/" and "Ctrl 1"
    // are two each; " / " parts chords.
    assert!(KEYCAPS_TSX.contains("(chord.length === 1 ? [chord] : chord.split(/[+ ]/))"));
    let keys = |k: &str| crate::keyboard_shortcuts::keycaps(k, false);
    assert_eq!(keys("+"), vec![vec!["+".to_owned()]]);
    assert_eq!(keys("Ctrl+/"), vec![vec!["Ctrl".to_owned(), "/".to_owned()]]);
    assert_eq!(keys("Ctrl 1"), vec![vec!["Ctrl".to_owned(), "1".to_owned()]]);
    assert_eq!(keys("+ / −"), vec![vec!["+".to_owned()], vec!["−".to_owned()]]);
}

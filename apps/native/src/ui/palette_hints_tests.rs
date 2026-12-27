//! The command palette's shortcut hints, its pointer and its place on the window, against Electron at main 3f8b2e0b2:
//! CommandPalette.tsx (the hint as keycaps, a Mac's marks only on a Mac, the row under the pointer chosen), App.tsx
//! (each hint written through `windowKeys`), Keycaps.tsx (a key to a cap) and shell.css (`.lc-scrim--top`). Electron
//! has no test of its own for these; each test measures what Electron's code decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const APP_TSX: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const PALETTE_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/CommandPalette.tsx");
const KEYCAPS_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/Keycaps.tsx");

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

/// The dark theme's value of a token, read from tokens.css's first (dark) block.
fn dark_token(name: &str) -> &'static str {
    let head = format!("--lc-{name}:");
    let at = TOKENS.find(&head).unwrap_or_else(|| panic!("no --lc-{name}"));
    TOKENS[at + head.len()..].split(';').next().unwrap().trim()
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-4 && (a.g - b.g).abs() < 2e-4 && (a.b - b.b).abs() < 2e-4 && (a.a - b.a).abs() < 2e-4
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn state(platform: &str) -> State {
    let mut s = State::default();
    s.palette_actions = default_palette_actions_on(&[], true, true, platform);
    s.palette_open = true;
    s.palette_query.focused = true;
    s
}

fn draw_on(s: State, platform: &'static str) -> Runtime<State> {
    let mut rt = match platform {
        "darwin" => Runtime::new(s, |s, _| col().w_full().child(command_palette_on(s, &Palette::new(true), "darwin")), (900.0, 900.0), Env::new(true, 1.0)),
        "win32" => Runtime::new(s, |s, _| col().w_full().child(command_palette_on(s, &Palette::new(true), "win32")), (900.0, 900.0), Env::new(true, 1.0)),
        other => panic!("no palette drawn for {other}"),
    };
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

/// The caps drawn under a row's hint, in order (every `kbd` below `palette-hint-<id>`).
fn caps_under(rt: &Runtime<State>, id: &str) -> Vec<String> {
    let els = rt.elements();
    let key = format!("palette-hint-{id}");
    let top = els.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("no {key}"));
    let under = |mut at: usize| loop {
        if at == top {
            break true;
        }
        match els[at].parent {
            Some(up) => at = up,
            None => break false,
        }
    };
    els.iter().enumerate().filter(|(at, e)| e.role == "kbd" && under(*at)).filter_map(|(_, e)| e.text.clone()).collect()
}

/// App.tsx's own hint for an action (`hint: windowKeys('…')`) at 3f8b2e0b2, found by its id.
fn electron_keys(id: &str) -> &'static str {
    let from = APP_TSX.find(&format!("id: '{id}'")).unwrap_or_else(|| panic!("no {id} in App.tsx"));
    let after = &APP_TSX[from..];
    let hint = after.find("hint: windowKeys('").unwrap_or_else(|| panic!("{id} has no windowKeys hint"));
    assert!(hint < after.find("run:").unwrap(), "{id}'s hint is its own");
    after[hint + "hint: windowKeys('".len()..].split('\'').next().unwrap()
}

/// Rust's ids beside Electron's (App.tsx:11430-11505 at 3f8b2e0b2), for the actions whose hint is a chord.
const CHORDS: &[(&str, &str)] = &[
    ("keyboard", "keyboard-shortcuts"),
    ("go-missions", "go-missions"),
    ("go-teammates", "go-teammates"),
    ("settings", "go-settings"),
    ("go-rooms", "go-rooms"),
    ("go-memory", "go-memory"),
    ("inspector", "inspector"),
];

#[test]
fn a_shortcut_hint_is_keycaps_in_a_macs_marks_on_a_mac() {
    // App.tsx (3f8b2e0b2) :11445 `windowKeys('Ctrl+/')`, :11454 'Ctrl 1', :11459 'Ctrl 2', :11466 'Ctrl 3', :11474 'Ctrl 4',
    // :11475 'Ctrl 5', :11491 'Ctrl I'; keyboardShortcuts.ts:22 turns Ctrl into Cmd on a Mac; Keycaps.tsx:4 draws Cmd
    // as ⌘; CommandPalette.tsx:168 passes `mac` only on darwin.
    let want: &[(&str, &[&str])] = &[
        ("keyboard", &["⌘", "/"]),
        ("go-missions", &["⌘", "1"]),
        ("go-teammates", &["⌘", "2"]),
        ("settings", &["⌘", "3"]),
        ("go-rooms", &["⌘", "4"]),
        ("go-memory", &["⌘", "5"]),
        ("inspector", &["⌘", "I"]),
    ];
    assert!(KEYCAPS_TSX.contains("Cmd: '⌘'"), "Keycaps.tsx's mark for Cmd");
    let rt = draw_on(state("darwin"), "darwin");
    for ((id, caps), (rust_id, electron_id)) in want.iter().zip(CHORDS) {
        assert_eq!(id, rust_id);
        let keys = electron_keys(electron_id);
        assert_eq!(keys.replace('+', " ").split(' ').nth(1), caps.get(1).copied(), "{electron_id}: App.tsx says {keys}");
        assert!(keys.starts_with("Ctrl"), "{electron_id}: {keys}");
        assert_eq!(caps_under(&rt, id), *caps, "{id}'s caps on a Mac");
    }
    // Words stay words: the muted `.lc-palette__hint`, never a cap.
    assert!(caps_under(&rt, "usage").is_empty());
    assert_eq!(info(&rt, "palette-hint-usage").text.as_deref(), Some("every agent and model"));
    let said: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!said.iter().any(|w| w.contains("Ctrl") || w.contains("Cmd")), "a Mac's palette says neither word: {said:?}");
}

#[test]
fn a_pcs_palette_keeps_the_words_a_key_to_a_cap() {
    // Keycaps.tsx:24 `mac ? MAC_MARKS[key] ?? key : key`: off a Mac each key keeps its word; "Ctrl 1" is two keys.
    let rt = draw_on(state("win32"), "win32");
    for (id, electron_id) in CHORDS {
        let keys = electron_keys(electron_id);
        let want: Vec<String> = keys.split(['+', ' ']).map(str::to_owned).collect();
        assert_eq!(caps_under(&rt, id), want, "{id}: App.tsx's {keys}, a key to a cap");
    }
    for cap in rt.elements().into_iter().filter(|e| e.role == "kbd") {
        assert!(cap.key.is_none() || !cap.key.as_deref().unwrap().starts_with("palette-label"), "a cap is not the label");
    }
}

#[test]
fn the_window_draws_its_own_computers_keys() {
    // App.tsx builds the hints through `windowKeys`, the window's own platform, and the palette draws them with the
    // window's `mac` (CommandPalette.tsx:168): the actions the app opens with and the palette it draws agree.
    let host = host_platform();
    let mut s = State::default();
    s.palette_actions = default_palette_actions(&[], true, true);
    s.palette_open = true;
    let mut rt = Runtime::new(s, |s, _| col().w_full().child(command_palette(s, &Palette::new(true))), (900.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let want: &[&str] = if host == "darwin" { &["⌘", "1"] } else { &["Ctrl", "1"] };
    assert_eq!(caps_under(&rt, "go-missions"), want, "on {host}");
}

#[test]
fn the_caps_sit_at_the_rows_right_after_the_growing_label() {
    // `.lc-palette__label { flex: 1 }` (shell.css:13365-13369) pushes the hint to the row's end, inside its padding
    // (`.lc-palette__item` padding 9px 10px, :13346-13358), `gap: 10px` from the label.
    let rt = draw_on(state("darwin"), "darwin");
    let row = info(&rt, "palette-go-missions");
    let label = info(&rt, "palette-label-go-missions");
    let caps = info(&rt, "palette-hint-go-missions");
    let pad: f32 = decl(".lc-palette__item", "padding").split_whitespace().nth(1).unwrap().trim_end_matches("px").parse().unwrap();
    let gap: f32 = decl(".lc-palette__item", "gap").trim_end_matches("px").parse().unwrap();
    assert!(near(row.rect[0] + row.rect[2] - (caps.rect[0] + caps.rect[2]), pad), "{pad} from the right: {:?} {:?}", row.rect, caps.rect);
    assert!(near(caps.rect[0] - (label.rect[0] + label.rect[2]), gap), "{gap} after the label: {:?} {:?}", label.rect, caps.rect);
    assert!(caps.rect[1] >= row.rect[1] && caps.rect[1] + caps.rect[3] <= row.rect[1] + row.rect[3], "inside the row");
}

#[test]
fn the_row_under_the_pointer_becomes_the_chosen_one_and_enter_runs_it() {
    // CommandPalette.tsx:157 `onMouseEnter={() => setIndex(position)}`, and Enter runs `grouped[index]` (:118-124);
    // `:hover, .is-active` share `--lc-hover-surface-strong` (shell.css:13360-13363).
    let l = Look::new(true);
    let mut rt = Runtime::new(state(host_platform()), crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert_eq!(rt.state.palette_index, 0);
    let team = info(&rt, "palette-go-teammates").rect;
    rt.pointer_move(team[0] + team[2] / 2.0, team[1] + team[3] / 2.0);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert_eq!(rt.state.palette_index, 3, "the pointer's row is chosen (Team is the fourth)");
    let lit = decl(".lc-palette__item.is-active", "background").trim_start_matches("var(--lc-").trim_end_matches(')');
    assert!(same(info(&rt, "palette-go-teammates").fill, l.c(lit)), "lit");
    assert!(info(&rt, "palette-back").fill.a < 0.01, "the first row is no longer lit");
    rt.key(rune::Key::Enter.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(!rt.state.palette_open, "Enter closed it");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.tab == 0 && !rt.state.people_panel.memory_tab, "and ran Team, the lit row");
}

#[test]
fn escape_closes_it_with_the_focus_elsewhere() {
    // CommandPalette.tsx:88-97: the document listens too, so Escape closes the palette when focus is not in it.
    let mut s = state(host_platform());
    s.palette_query.focused = false;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(rt.elements().into_iter().any(|e| e.key.as_deref() == Some("command-palette")));
    // Tab walks on to the × (CommandPalette.tsx:140): the box no longer holds the focus.
    rt.key(rune::Key::Tab.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(rt.state.palette_open);
    assert!(!rt.elements().into_iter().any(|e| e.key.as_deref() == Some("palette-query") && e.focused), "focus is elsewhere");
    rt.key(rune::Key::Escape.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(!rt.state.palette_open, "Escape closed it");
}

#[test]
fn the_dim_starts_under_the_title_bar_and_holds_the_box_120_from_the_windows_top() {
    // `.lc-scrim` (shell.css:10670-10680): `inset: var(--lc-titlebar-height) 0 0 0`, `--lc-overlay-scrim`;
    // `.lc-scrim--top` (13277-13283): at the top, `padding-top: calc(120px - var(--lc-titlebar-height))`; across,
    // `place-items: center`.
    let l = Look::new(true);
    let mut rt = Runtime::new(
        state(host_platform()),
        |s, _| el().w_full().h_full().child(palette_scrim(&Palette::new(true)).child(command_palette(s, &Palette::new(true)))),
        (1200.0, 900.0),
        Env::new(true, 1.0),
    );
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let inset = decl(".lc-scrim", "inset");
    assert_eq!(inset, "var(--lc-titlebar-height) 0 0 0");
    let bar: f32 = dark_token("titlebar-height").trim_end_matches("px").parse().unwrap();
    let scrim = info(&rt, "dialog-scrim-palette");
    assert!(near(scrim.rect[1], bar) && near(scrim.rect[0], 0.0), "under the title bar: {:?}", scrim.rect);
    assert!(near(scrim.rect[3], 900.0 - bar) && near(scrim.rect[2], 1200.0), "to the window's other edges: {:?}", scrim.rect);
    let ground = decl(".lc-scrim", "background").trim_start_matches("var(--lc-").trim_end_matches(')');
    assert!(same(scrim.fill, l.c(ground)), "the overlay scrim");
    let top = decl(".lc-scrim--top", "padding-top");
    let from_top: f32 = top.strip_prefix("calc(").unwrap().split("px").next().unwrap().parse().unwrap();
    assert!(top.contains("- var(--lc-titlebar-height)"), "{top}");
    let palette = info(&rt, "command-palette");
    assert!(near(palette.rect[1], from_top), "{from_top} from the window's top: {:?}", palette.rect);
    assert!(near(palette.rect[0] + palette.rect[2] / 2.0, 600.0), "centred across: {:?}", palette.rect);
    assert!(PALETTE_TSX.contains("className=\"lc-scrim lc-scrim--top\""), "the palette's scrim is the top one");
}

#[test]
fn the_first_row_is_chosen_again_only_when_the_words_change() {
    // CommandPalette.tsx:78-80 `useEffect(() => setIndex(0), [query])`: a chosen row stays chosen through frames and
    // other events, and typing chooses the first match again.
    let mut rt = Runtime::new(state(host_platform()), crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt.key(rune::Key::Down.into());
    rt.key(rune::Key::Down.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let (x, y) = rt.find("palette-close").expect("the close button");
    rt.pointer_move(x, y);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert_eq!(rt.state.palette_index, 2, "the chosen row stays through frames and a pointer elsewhere");
    for letter in ["s", "e"] {
        rt.key(rune::KeyEvent { key: rune::Key::Text(letter.into()), mods: Default::default() });
    }
    for _ in 0..5 {
        rt.frame(0.05);
    }
    assert_eq!(rt.state.palette_query.text, "se");
    assert_eq!(rt.state.palette_index, 0, "new words choose the first match");
}

#[test]
fn job173_the_window_palette_close_fades_and_presses_like_electrons_close() {
    // CommandPalette.tsx:128–144: name the dialog for accessibility,
    // but draw only the search and close controls. shell.css:10753–10783
    // gives that close button its hover and active states.
    assert!(PALETTE_TSX.contains("className=\"lc-dialog__close\" aria-label=\"Close palette\""));
    let fade = dark_token("motion-hover").trim_end_matches("ms").parse::<f64>().unwrap() / 1000.0;
    let l = Look::new(true);
    let mut rt = draw_on(state("darwin"), "darwin");
    assert_eq!(info(&rt, "command-palette").label.as_deref(), Some("Command palette"));
    assert!(!rt.elements().iter().any(|el| el.text.as_deref() == Some("Command palette")));
    let key = "palette-close";
    let button = info(&rt, key);
    let px = |field| decl(".lc-dialog__close", field).trim_end_matches("px").parse::<f32>().unwrap();
    assert_eq!(button.rect[2..], [px("width"), px("height")]);
    let x = button.rect[0] + button.rect[2] / 2.0;
    let y = button.rect[1] + button.rect[3] / 2.0;
    let hover = decl(".lc-dialog__close:hover", "background").trim_start_matches("var(--lc-").trim_end_matches(')');
    let active = decl(".lc-dialog__close:active", "background").trim_start_matches("var(--lc-").trim_end_matches(')');
    assert!(same(rt.painted_fill(key).expect("painted Close"), Color::TRANSPARENT));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(fade / 2.0);
    let ramp = info(&rt, key).hover;
    assert!(ramp > 0.0 && ramp < 1.0, "there is a hover fade, not a snap ({ramp})");
    rt.frame(fade);
    assert!(same(rt.painted_fill(key).expect("painted Close"), l.c(hover)));
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.frame(fade);
    assert!(same(rt.painted_fill(key).expect("painted Close"), l.c(active)), "the rendered close gains the active wash");
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(!rt.state.palette_open, "release closes the palette");
}

/// The first Cmd+K of every start took a quarter of a second or more: a keycap asked for `-apple-system` and `Segoe UI`,
/// which are no Mac's fonts, and the first look for a font that is not loaded reads all the computer has.
#[cfg(target_os = "macos")]
#[test]
fn keycaps_and_the_working_mark_look_through_no_fonts_on_a_mac() {
    let before = rune::text::installed_font_lookups();
    let rt = draw_on(state("darwin"), "darwin");
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("palette-hint-"))));
    let mut mark = Runtime::new((), |_, _| rune::text("\u{2736}").font(crate::look::type_::WORKING_SPARK), (100.0, 100.0), Env::new(true, 1.0));
    mark.frame(0.05);
    assert_eq!(rune::text::installed_font_lookups() - before, 0);
    // The count is of the real thing.
    let mut absent = Runtime::new((), |_, _| rune::text("a").font(crate::look::type_::BODY.family(rune::Family::Named("No Such Face, sans-serif"))), (100.0, 100.0), Env::new(true, 1.0));
    absent.frame(0.05);
    assert_eq!(rune::text::installed_font_lookups() - before, 1);
}

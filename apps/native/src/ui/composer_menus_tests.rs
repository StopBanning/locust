//! The composer's footer menus as Electron opens them (Composer.tsx, RoutePicker.tsx; shell.css `.lc-menu*`,
//! `.lc-picker*`): each over its own chip, out of the flow, so the message box and the thread never move. Electron has no
//! test of where they open, so each test measures what the drawn menu does against the rule it reads from shell.css,
//! tokens.css or the component.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const COMPOSER_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");

/// The LAST rule of `selector` in shell.css, the one the cascade keeps.
fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

fn value(selector: &str, property: &str) -> &'static str {
    let body = rule(selector);
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with(&format!("{property}:")))
        .unwrap_or_else(|| panic!("{selector} sets no {property}: {body}"));
    line[property.len() + 1..].trim().trim_end_matches(';')
}

/// A tokens.css length (`--lc-space-4: 8px`), dark theme's first.
fn token(name: &str) -> f32 {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("tokens.css has no {key}"));
    let rest = &TOKENS_CSS[at + key.len()..];
    rest[..rest.find("px").expect("px")].trim().parse().expect("a number")
}

/// One length as shell.css writes it: `306px`, `var(--lc-space-4)`, or the gap in `calc(100% + <length>)`.
fn length(written: &str) -> f32 {
    let written = written.trim();
    if let Some(inner) = written.strip_prefix("calc(100% + ").and_then(|w| w.strip_suffix(')')) {
        return length(inner);
    }
    if let Some(name) = written.strip_prefix("var(--lc-").and_then(|w| w.strip_suffix(')')) {
        return token(name);
    }
    written.strip_suffix("px").unwrap_or_else(|| panic!("a length: {written}")).parse().expect("a number")
}

/// Each length of a shorthand (`padding: 10px 12px` is [10, 12]).
fn lengths(selector: &str, property: &str) -> Vec<f32> {
    let written = value(selector, property);
    let mut out = Vec::new();
    let mut depth = 0;
    let mut word = String::new();
    for c in written.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ' ' if depth == 0 => {
                if !word.is_empty() {
                    out.push(length(&word));
                }
                word.clear();
                continue;
            }
            _ => {}
        }
        word.push(c);
    }
    if !word.is_empty() {
        out.push(length(&word));
    }
    out
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: {got} where Electron's rule gives {want}");
}

/// The thread-next conversation with `open` setting one menu, drawn dark and 1200 wide.
fn drawn(open: fn(&mut State)) -> Vec<rune::ElementInfo> {
    drawn_at(open, 1200.0)
}

fn drawn_at(open: fn(&mut State), width: f32) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    open(&mut s);
    let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find<'a>(all: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("nothing keyed {key}"))
}

fn words<'a>(all: &'a [rune::ElementInfo], said: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("no words {said:?}"))
}

/// The thread's and the message box's place, which no menu may move.
fn still(all: &[rune::ElementInfo]) -> [f32; 4] {
    find(all, "composer-box").rect
}

#[test]
fn the_mode_menu_opens_over_its_chip_from_its_left_edge_306_wide_and_moves_nothing() {
    let all = drawn(crate::scenes::menu_mode_scene);
    let (menu, chip) = (find(&all, "mode-menu").rect, find(&all, "mode-chip").rect);
    near(menu[2], length(value(".lc-menu", "width")), "the menu's width");
    near(menu[0], chip[0], "the menu's left edge, at its chip's (left: 0)");
    near(menu[1] + menu[3], chip[1] - length(value(".lc-menu", "bottom")), "the menu's foot, over its chip");
    assert_eq!(still(&all), still(&drawn(crate::scenes::thread_next_scene)), "the message box stays where it was");
}

#[test]
fn a_menu_item_sets_its_words_in_by_its_padding_and_ticks_the_chosen_mode() {
    let all = drawn(crate::scenes::menu_mode_scene);
    let item = find(&all, "mode-ask").rect;
    let pad = lengths(".lc-menu__item", "padding");
    // The item's own "Ask", not the footer chip's.
    let name = all
        .iter()
        .find(|e| e.text.as_deref() == Some("Ask") && e.rect[1] >= item[1] && e.rect[1] < item[1] + item[3])
        .expect("the item's name")
        .rect;
    near(name[0], item[0] + pad[1], "the name's left edge");
    near(name[1], item[1] + pad[0], "the name's top");
    let menu = find(&all, "mode-menu").rect;
    near(item[2], menu[2] - 2.0, "an item spans the menu inside its edge");
    near(item[0], menu[0] + 1.0, "an item starts inside the menu's edge, no inset of its own");
}

#[test]
fn the_folder_menu_is_360_wide_over_the_folder_chip_with_electrons_two_rows() {
    let all = drawn(crate::scenes::menu_folder_scene);
    let (menu, chip) = (find(&all, "folder-menu").rect, find(&all, "folder-chip").rect);
    near(menu[2], length(value(".lc-menu--folders", "width")), "the folder menu's width");
    near(menu[0], chip[0], "its left edge, at the folder chip's");
    near(menu[1] + menu[3], chip[1] - length(value(".lc-menu", "bottom")), "its foot, over the chip");
    for said in ["Add a reference...", "Read another folder or GitHub repository", "Choose a folder..."] {
        assert!(COMPOSER_TSX.contains(said), "Composer.tsx says {said:?}");
        words(&all, said);
    }
    let (add, choose) = (find(&all, "folder-menu-reference").rect, find(&all, "folder-menu-choose").rect);
    assert!(add[1] < choose[1], "Add a reference comes first, Choose a folder last");
    assert_eq!(still(&all), still(&drawn(crate::scenes::thread_next_scene)), "the message box stays where it was");
}

#[test]
fn the_model_picker_opens_420_wide_10_over_the_model_chip_from_its_right_edge() {
    // Wide enough that the thread's column stops short of the window's edge: at 1200 the chip ends 8 from it, where a
    // card from the chip's left edge is pushed back too, and both rules draw the same picture.
    let all = drawn_at(crate::scenes::menu_model_scene, 1800.0);
    let window_edge = 1800.0 - 8.0;
    let chip_right = find(&all, "model-chip").rect;
    assert!(chip_right[0] + chip_right[2] < window_edge - 40.0, "the chip sits clear of the window's edge: {chip_right:?}");
    let (card, chip) = (find(&all, "model-picker").rect, find(&all, "model-chip").rect);
    near(card[2], length(value(".lc-picker", "width")), "the picker's width");
    near(card[0] + card[2], chip[0] + chip[2], "its right edge, at the chip's (right: 0)");
    near(card[1] + card[3], chip[1] - length(value(".lc-picker", "bottom")), "its foot, 10 over the chip");
    assert_eq!(still(&all), still(&drawn_at(crate::scenes::thread_next_scene, 1800.0)), "the message box stays where it was");
}

#[test]
fn the_pickers_groups_and_rows_take_their_sizes_from_lc_picker() {
    let all = drawn(crate::scenes::menu_model_scene);
    let group = find(&all, "picker-group-codex");
    let head = all.iter().find(|e| e.text.as_deref() == Some("Codex CLI · your account")).expect("codex's group says whose account");
    assert_eq!(group.text, head.text);
    let caption = length(value(".lc-picker__group", "font-size"));
    let style = rune::TextStyle { size: caption, weight: value(".lc-picker__group", "font-weight").parse().unwrap(), line_height: 0.0, ..type_::BODY };
    // Drawn text widths land on whole points.
    let want = rune::text::advance("Codex CLI · your account", style);
    assert!((head.rect[2] - want).abs() <= 1.0, "the heading at the mono caption, 600: {} where {want}", head.rect[2]);
    // The heading's top: the list's padding (`.lc-picker__list`), the group's own top padding, after the head.
    let list = find(&all, "model-menu").rect;
    let first = all
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picker-group-") && !k.starts_with("picker-group-mark")))
        .map(|e| e.rect[1])
        .fold(f32::MAX, f32::min);
    let top = length(value(".lc-picker__list", "padding")) + lengths(".lc-picker__group", "padding")[0];
    assert!(first >= list[1] + top - 0.5, "the first heading sits {top} into the list: {first} vs {}", list[1]);
}

// case: RoutePicker.tsx `group`: `${displayName} · your account`, but the free starter, Kilo and Apple bare
#[test]
fn a_group_on_the_persons_own_sign_in_says_your_account_but_the_free_ones() {
    assert_eq!(own_group_name("codex", "Codex CLI"), "Codex CLI · your account");
    assert_eq!(own_group_name("antigravity", "Antigravity"), "Antigravity · your account");
    for bare in [locust_core::connectors_off::FREE_START_RUNTIME, "kilo", "apple"] {
        assert_eq!(own_group_name(bare, "Name"), "Name", "{bare}");
    }
}

#[test]
fn the_picker_lists_routes_and_nothing_before_them() {
    let all = drawn(crate::scenes::menu_model_scene);
    assert!(!all.iter().any(|e| e.text.as_deref() == Some("Teammate’s own")), "RoutePicker.tsx has no row before the routes");
}

// case: Composer.tsx:2654–2672; shell.css:13413,13416–13418: recent folders use the same animated hover as menu actions.
#[test]
fn a_recent_folder_fades_to_the_menu_hover_ink() {
    assert_eq!(value(".lc-menu__item:hover", "background"), "var(--lc-hover-surface-strong)");
    let mut s = State::default();
    crate::scenes::menu_folder_scene(&mut s);
    s.browser.initialized = true;
    s.reference_work.recent_folders = vec![locust_core::folders::KnownFolder {
        id: "recent-fixture".into(), path: "/work/a-folder".into(), name: "a-folder".into(),
        previous_path: None, remote: None, last_used_at: None,
    }];
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    rt.settle_all();
    rt.frame(0.0);
    let key = "folder-menu-recent-recent-fixture";
    let (x, y) = rt.find(key).expect("the recent folder in the mounted menu");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.035);
    let during = rt.elements().into_iter().find(|node| node.key.as_deref() == Some(key)).unwrap().hover;
    assert!(during > 0.0 && during < 1.0, "hover must be part way through, got {during}");
    for _ in 0..12 { rt.frame(1.0 / 60.0); }
    let ink = crate::look::controls::Look::new(true).c("hover-surface-strong");
    assert_eq!(rt.painted_fill(key), Some(ink));
}

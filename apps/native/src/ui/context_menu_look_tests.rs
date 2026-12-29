//! The right-click menu's panel, rows and lists drawn headless against shell.css at main 3f8b2e0b2 (`.lc-context`,
//! `.lc-context__item`, `.lc-context__sub`, `.lc-context__tick`, `.lc-context__more`). Electron's own test pins the
//! words and the placement (context_menu_tests.rs); these measure what its stylesheet decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const VIEW: (f32, f32) = (1477.0, 920.0);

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

fn menu(items: Vec<Item>, at: (f32, f32)) -> Runtime<State> {
    menu_in(items, at, true)
}

fn menu_in(items: Vec<Item>, at: (f32, f32), dark: bool) -> Runtime<State> {
    let mut s = State::default();
    s.row_menu = Some(MenuState { x: at.0, y: at.1, title: "Rows".into(), target: "m_one".into(), anchor: None, items, armed: None, open_sub: None, ..Default::default() });
    let mut rt = Runtime::new(
        s,
        |s, cx| {
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            col().w_full().h_full().children(view(s, &Palette::new(cx.system_dark()), VIEW, measured))
        },
        VIEW,
        Env::new(dark, 1.0),
    );
    for _ in 0..4 {
        rt.frame(0.016);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn open_list(rt: &mut Runtime<State>, row: &str) {
    let (x, y) = rt.find(row).unwrap_or_else(|| panic!("no {row}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

fn short_items() -> Vec<Item> {
    vec![
        Item::new("Open", "open").key('o'),
        Item::new("Move to group", "").divided().list(vec![Item::new("Work", "group:g_work").checked(true), Item::new("Home", "group:g_home")]),
        Item::new("Delete", "delete").key('d').divided().danger("Delete for good?"),
    ]
}

#[test]
fn the_menu_is_the_second_raised_ground_with_corners_of_8_and_a_strong_edge() {
    // `.lc-context` (shell.css:16007-16018): background, border, border-radius.
    let l = Look::new(true);
    let rt = menu(short_items(), (10.0, 10.0));
    let panel = info(&rt, "row-menu");
    assert!(same(panel.fill, l.c(token(decl(".lc-context", "background")))), "the second raised ground: {:?}", panel.fill);
    assert!(near(panel.radius, px(decl(".lc-context", "border-radius"))), "radius {}", panel.radius);
    let edge = decl(".lc-context", "border");
    assert!(near(panel.border_width, px(edge.split_whitespace().next().unwrap())));
    assert!(same(panel.border, l.c(token(edge.split_whitespace().nth(2).unwrap()))));
    assert_eq!(decl(".lc-context", "box-shadow"), "var(--lc-shadow-popover)", "the popover's shadow, as the code says");
}

#[test]
fn the_menu_is_as_wide_as_its_longest_row_between_208_and_320() {
    // `.lc-context` `min-width: 208px; max-width: 320px` (shell.css:16010-16011), border-box (shell.css:14).
    let min = px(decl(".lc-context", "min-width"));
    let max = px(decl(".lc-context", "max-width"));
    assert!(SHELL[..SHELL.find(".lc-context {").unwrap()].contains("box-sizing: border-box"));
    let rt = menu(short_items(), (10.0, 10.0));
    assert!(near(info(&rt, "row-menu").rect[2], min), "short rows: the minimum, {:?}", info(&rt, "row-menu").rect);

    let medium = "Copy as Markdown with every step";
    let rt = menu(vec![Item::new("Open", "open").key('o'), Item::new(medium, "copy").key('c')], (10.0, 10.0));
    let panel = info(&rt, "row-menu");
    let row = info(&rt, "row-menu-item-copy-as-markdown-with-every-step");
    let label = info(&rt, "row-menu-item-copy-as-markdown-with-every-step-label");
    let key = info(&rt, "row-menu-item-copy-as-markdown-with-every-step-key");
    assert!(panel.rect[2] > min + 1.0 && panel.rect[2] < max - 1.0, "grows past the minimum to the label: {:?}", panel.rect);
    let gap = px(decl(".lc-context__item", "column-gap"));
    let pad_x = px(decl(".lc-context__item", "padding").split_whitespace().nth(1).unwrap());
    assert!(near(row.rect[2], pad_x + label.rect[2] + gap + key.rect[2] + pad_x), "the whole label, not cut: {:?} {:?} {:?}", row.rect, label.rect, key.rect);

    let long = "Copy the whole conversation as Markdown, with every step and every file it touched";
    let rt = menu(vec![Item::new(long, "copy")], (10.0, 10.0));
    assert!(near(info(&rt, "row-menu").rect[2], max), "a longer one stops at the maximum: {:?}", info(&rt, "row-menu").rect);
}

#[test]
fn a_row_is_padded_4_8_with_corners_of_5() {
    // `.lc-context__item` (shell.css:16020-16037): `min-height: 28px; padding: 4px 8px; border-radius: 5px`.
    let rt = menu(short_items(), (10.0, 10.0));
    let row = info(&rt, "row-menu-item-open");
    let label = info(&rt, "row-menu-item-open-label");
    let key = info(&rt, "row-menu-item-open-key");
    let pad: Vec<f32> = decl(".lc-context__item", "padding").split_whitespace().map(px).collect();
    assert!(near(label.rect[0] - row.rect[0], pad[1]), "{} in: {:?} {:?}", pad[1], row.rect, label.rect);
    assert!(near(row.rect[0] + row.rect[2] - (key.rect[0] + key.rect[2]), pad[1]), "the key {} from the end", pad[1]);
    assert!(near(row.radius, px(decl(".lc-context__item", "border-radius"))), "radius {}", row.radius);
    assert!(row.rect[3] >= px(decl(".lc-context__item", "min-height")) - 0.5);
    assert!(label.rect[1] - row.rect[1] >= pad[0] - 0.5, "{} above", pad[0]);
}

#[test]
fn a_lists_tick_is_lime_and_its_arrow_muted_both_at_the_rows_size() {
    // `.lc-context__tick` (shell.css:20914-20917) lime; `.lc-context__more` (20886-20889) muted; neither sets a size, so
    // both are the row's `--lc-text-control`.
    let l = Look::new(true);
    let mut rt = menu(short_items(), (10.0, 10.0));
    let arrow = info(&rt, "row-menu-item-move-to-group-more");
    let label = info(&rt, "row-menu-item-move-to-group-label");
    assert!(same(arrow.text_color.unwrap(), l.c(token(decl(".lc-context__more", "color")))));
    assert!(!rule(".lc-context__more").contains("font-size"));
    assert!(near(arrow.rect[3], label.rect[3]), "the arrow at the label's size: {:?} {:?}", arrow.rect, label.rect);
    open_list(&mut rt, "row-menu-item-move-to-group");
    let tick = info(&rt, "row-menu-tick-work");
    let work = info(&rt, "row-menu-sub-item-work-label");
    assert!(same(tick.text_color.unwrap(), l.c(token(decl(".lc-context__tick", "color")))), "lime: {:?}", tick.text_color);
    assert!(!rule(".lc-context__tick").contains("font-size"));
    assert!(near(tick.rect[3], work.rect[3]), "the tick at the row's size: {:?} {:?}", tick.rect, work.rect);
}

#[test]
fn a_list_is_at_least_180_wide_grows_to_its_rows_and_scrolls_past_320() {
    // `.lc-context__sub` (shell.css:20893-20907): `min-width: 180px; max-height: 320px; overflow-y: auto`.
    let min = px(decl(".lc-context__sub", "min-width"));
    let max_h = px(decl(".lc-context__sub", "max-height"));
    assert_eq!(decl(".lc-context__sub", "overflow-y"), "auto");
    let mut rt = menu(short_items(), (10.0, 10.0));
    open_list(&mut rt, "row-menu-item-move-to-group");
    assert!(near(info(&rt, "row-menu-sub-move-to-group").rect[2], min), "short rows: {min}");

    let wide = "Quarterly reporting for the northern accounts";
    let many: Vec<Item> = (0..20).map(|n| Item::new(&format!("Project {n}"), &format!("group:g{n}"))).chain([Item::new(wide, "group:wide")]).collect();
    let mut rt = menu(vec![Item::new("Move to group", "").list(many)], (10.0, 10.0));
    open_list(&mut rt, "row-menu-item-move-to-group");
    let sub = info(&rt, "row-menu-sub-move-to-group");
    assert!(sub.rect[2] > min + 1.0, "grows to its widest row: {:?}", sub.rect);
    assert!(near(sub.rect[3], max_h), "stops at {max_h} and scrolls: {:?}", sub.rect);
}

#[test]
fn a_list_with_no_room_on_the_right_opens_on_the_left_a_pixel_over_the_menu() {
    // `.lc-context__sub.is-left` (shell.css:20909-20912): `right: calc(100% - 1px)`.
    assert_eq!(decl(".lc-context__sub.is-left", "right"), "calc(100% - 1px)");
    let mut rt = menu(short_items(), (VIEW.0 - 240.0, 10.0));
    open_list(&mut rt, "row-menu-item-move-to-group");
    let panel = info(&rt, "row-menu");
    let sub = info(&rt, "row-menu-sub-move-to-group");
    assert!(near(sub.rect[0] + sub.rect[2], panel.rect[0] + 1.0), "its right edge a pixel over the menu's left: {:?} {:?}", sub.rect, panel.rect);
    assert!(sub.rect[0] >= 8.0);
}


// case: shell.css:15898–15909 and :20800–20814 — both context panels' padding starts inside their 1px border.
#[test]
fn the_menu_and_submenu_reserve_the_border_before_their_padding() {
    for dark in [true, false] {
        let mut rt = menu_in(short_items(), (35.0, 40.0), dark);
        let assert_inset = |rt: &Runtime<State>, panel: &str, first: &str, css: &str| {
            let panel = info(rt, panel);
            let first = info(rt, first);
            let border = px(decl(css, "border").split_whitespace().next().unwrap());
            let padding = px(decl(css, "padding"));
            assert!(near(first.rect[0] - panel.rect[0], border + padding), "{css}: row starts inside the border and padding: {:?} {:?}", first.rect, panel.rect);
            assert!(near(first.rect[1] - panel.rect[1], border + padding), "{css}: row starts under the border and padding: {:?} {:?}", first.rect, panel.rect);
        };
        assert_inset(&rt, "row-menu", "row-menu-item-open", ".lc-context");
        open_list(&mut rt, "row-menu-item-move-to-group");
        assert_inset(&rt, "row-menu-sub-move-to-group", "row-menu-sub-item-work", ".lc-context__sub");
    }
}

// case: shell.css:15911–15928, :15946–15954, :20793–20796 and :20821–20824 — the row sets a unitless 1.35
// leading; its shortcut inherits that ratio at its own size and the tick and arrow use the actual row face.
#[test]
fn menu_rows_and_their_marks_use_electrons_line_height() {
    let ratio: f32 = decl(".lc-context__item", "line-height").parse().unwrap();
    let size = token(decl(".lc-context__item", "font-size"));
    let mono = token(decl(".lc-context__key", "font-size"));
    for dark in [true, false] {
        let look = Look::new(dark);
        let mut rt = menu_in(short_items(), (35.0, 40.0), dark);
        let row_line = look.t.px(size) * ratio;
        let shortcut_line = look.t.px(mono) * ratio;
        for key in ["row-menu-item-open-label", "row-menu-item-move-to-group-more"] {
            let e = info(&rt, key);
            assert!(near(e.rect[3], row_line), "{key}: the row's CSS line height is {row_line}, not {:?}", e.rect);
        }
        let key = info(&rt, "row-menu-item-open-key");
        assert!(near(key.rect[3], shortcut_line), "the shortcut inherits the ratio, at its own font size: {:?}", key.rect);
        open_list(&mut rt, "row-menu-item-move-to-group");
        let tick = info(&rt, "row-menu-tick-work");
        assert!(near(tick.rect[3], row_line), "the tick inherits the row's CSS line height: {:?}", tick.rect);
    }
}

// case: shell.css:15911–15928 and :15953–15967 — a refused row keeps the same row padding and corners, with
// its reason on the next line and no actionable shortcut.
#[test]
fn refused_rows_keep_the_same_padding_and_radius_and_say_why_below() {
    for dark in [true, false] {
        let rt = menu_in(vec![Item::new("Assign to", "assign").key('a').refused(Some("Wait for this run."))], (35.0, 40.0), dark);
        let row = info(&rt, "row-menu-item-assign-to");
        let label = info(&rt, "row-menu-item-assign-to-label");
        let reason = info(&rt, "row-menu-item-assign-to-why");
        let pad: Vec<_> = decl(".lc-context__item", "padding").split_whitespace().map(px).collect();
        assert!(near(label.rect[1] - row.rect[1], pad[0]), "the refused row has the same top padding: {:?} {:?}", label.rect, row.rect);
        assert!(near(label.rect[0] - row.rect[0], pad[1]));
        assert!(near(row.radius, px(decl(".lc-context__item", "border-radius"))));
        assert!(near(reason.rect[1] - (label.rect[1] + label.rect[3]), px(decl(".lc-context__item", "row-gap"))));
        assert_eq!(reason.text.as_deref(), Some("Wait for this run."));
        assert!(rt.find("row-menu-item-assign-to-key").is_none(), "a refusal never exposes a dead key");
    }
}

/// `.lc-context__item:focus-visible` (shell.css): the row the keyboard is on carries the pointer's wash, and only it.
#[test]
fn the_row_the_keyboard_is_on_is_drawn_as_the_one_under_the_pointer() {
    assert!(SHELL.contains(".lc-context__item:hover:not(:disabled),\n.lc-context__item:focus-visible,"));
    let mut rt = menu(short_items(), (40.0, 40.0));
    let lit = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting && e.role == "menuitem" && e.hover > 0.0)
        .filter_map(|e| e.key).collect::<Vec<_>>();
    assert!(lit(&rt).is_empty());
    let mut seen = Vec::new();
    for _ in 0..2 {
        rt.key(rune::KeyEvent { key: rune::Key::Down, mods: Default::default() });
        for _ in 0..12 {
            rt.frame(0.05);
        }
        let on = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).expect("no row has the keyboard");
        assert_eq!(lit(&rt), [on.clone()]);
        seen.push(on);
    }
    assert_ne!(seen[0], seen[1]);
}

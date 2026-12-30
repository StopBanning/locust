//! Layout and presses through the mounted KeyboardSheet.tsx surface. These are CSS/markup checks;
//! Electron's four platform cases and its handler list are already in keyboard_sheet_tests.rs.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn sheet(size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.appearance = Some(true);
    s.browser.initialized = true;
    open(&mut s);
    let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn part(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("not drawn: {key}"))
}

fn near(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() <= 1.0, "{what}: {actual} != {expected}");
}

#[test]
fn the_mounted_sheet_has_a_rounded_frame_and_a_separate_header() {
    // shell.css:10705–10717, 10719–10735, 25163; KeyboardSheet.tsx:28–31.
    let rt = sheet((820.0, 720.0));
    let frame = part(&rt, "keyboard-sheet");
    let header = part(&rt, "keyboard-head");
    let title = part(&rt, "keyboard-title");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(frame.role, "dialog");
    assert_eq!(frame.label.as_deref(), Some("Keyboard shortcuts"));
    near(frame.rect[2], 540.0, "shortcuts width");
    assert_eq!(frame.radius, 14.0);
    assert_eq!(frame.fill, l.c("bg-raised-2"));
    assert_eq!(frame.border_width, 1.0);
    assert_eq!(frame.border, l.c("dialog-edge"));
    near(header.rect[3], 56.0, "fixed header");
    near(title.rect[0] - header.rect[0], 20.0, "title inset");
    assert_eq!(title.text_color, Some(l.c("text-name")));
    assert_eq!(title.text.as_deref(), Some("Keyboard shortcuts"));
}

#[test]
fn a_short_window_scrolls_the_sheet_body_without_losing_the_header() {
    // shell.css:10707–10708, 10721, 10785–10793.
    let mut rt = sheet((480.0, 330.0));
    let frame = part(&rt, "keyboard-sheet");
    let header = part(&rt, "keyboard-head");
    let scroll = part(&rt, "keyboard-scroll");
    let body = part(&rt, "keyboard-body");
    near(frame.rect[2], 448.0, "window less the 32px margins");
    assert!(frame.rect[3] <= 299.0, "the frame must fit the window: {:?}", frame.rect);
    near(header.rect[3], 56.0, "fixed header");
    assert!(body.rect[3] > scroll.rect[3], "the backing list scrolls inside the frame");
    let (x, y) = rt.find("keyboard-scroll").unwrap();
    rt.wheel_xy(x, y, 0.0, 120.0);
    rt.frame(0.1);
    assert_eq!(part(&rt, "keyboard-head").rect, header.rect, "the head does not scroll");
    // Negative dy moves content upward (scrolling down from the top); verify the body actually scrolls.
    rt.wheel_xy(x, y, 0.0, -120.0);
    rt.frame(0.1);
    let scrolled_body = part(&rt, "keyboard-body");
    assert!(
        scrolled_body.rect[1] < body.rect[1] - 1.0,
        "the body must scroll inside the short frame: {:?} vs {:?}",
        scrolled_body.rect,
        body.rect
    );
    assert_eq!(part(&rt, "keyboard-head").rect, header.rect, "the head stays pinned while the body scrolls");
}

#[test]
fn the_action_is_before_its_caps_and_the_rows_and_groups_have_different_gaps() {
    // shell.css:25164–25173; KeyboardSheet.tsx:34–45. Source of rows is unchanged.
    let rt = sheet((820.0, 1600.0));
    let els = rt.elements();
    let first = part(&rt, "keyboard-row-Conversations-0");
    let second = part(&rt, "keyboard-row-Conversations-1");
    let keys = part(&rt, "keys-Conversations-0");
    let action = els.into_iter().find(|e| e.text.as_deref() == Some("Find in this conversation")).unwrap();
    let l = crate::look::controls::Look::new(true);
    assert!(action.rect[0] < keys.rect[0], "read the action first");
    near(first.rect[3], 26.0, "short row");
    near(second.rect[1] - first.rect[1] - first.rect[3], 4.0, "list gap");
    near(keys.rect[0] + keys.rect[2], first.rect[0] + first.rect[2], "trailing keycaps");
    let a = part(&rt, "keyboard-group-Conversations");
    let b = part(&rt, "keyboard-group-The message box");
    near(b.rect[1] - a.rect[1] - a.rect[3], 16.0, "group gap");
    let heading = rt.elements().into_iter().find(|e| {
        e.text.as_deref() == Some("Conversations") && e.path.contains("keyboard-group-Conversations")
    }).unwrap();
    let list = part(&rt, "keyboard-list-Conversations");
    near(list.rect[1] - heading.rect[1] - heading.rect[3], 6.0, "space under group name");
    assert_eq!(heading.text_color, Some(l.c("text-secondary")));
}

#[test]
fn pressing_close_shortcuts_dismisses_only_the_sheet() {
    // KeyboardSheet.tsx:31, shell.css:10753–10783. Electron has no direct test of this close.
    let mut rt = sheet((820.0, 720.0));
    let close = part(&rt, "keyboard-close");
    assert_eq!(close.role, "button");
    assert_eq!(close.label.as_deref(), Some("Close shortcuts"));
    near(close.rect[2], 28.0, "close width");
    near(close.rect[3], 28.0, "close height");
    assert_eq!(part(&rt, "keyboard-close-icon").rect[2..], [14.0, 14.0]);
    let (x, y) = rt.find("keyboard-close").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(!rt.state.keyboard_sheet.open);
    assert!(rt.find("keyboard-sheet").is_none());
}

#[test]
fn escape_but_not_a_press_in_the_scrim_closes_the_sheet() {
    let mut rt = sheet((820.0, 720.0));
    rt.key(KeyEvent { key: Key::Escape, mods: Default::default() });
    rt.frame(0.016);
    assert!(!rt.state.keyboard_sheet.open);
    let mut rt = sheet((820.0, 720.0));
    rt.pointer_down(3.0, 420.0);
    rt.pointer_up(3.0, 420.0);
    rt.frame(0.016);
    assert!(rt.state.keyboard_sheet.open, "KeyboardSheet.tsx:27: the scrim has no close handler");
}

#[test]
fn a_close_already_under_the_pointer_does_not_close_a_reopened_sheet() {
    let mut rt = sheet((820.0, 720.0));
    let (x, y) = rt.find("keyboard-close").unwrap();
    rt.pointer_down(x, y);
    // A new palette open arrived between press and release, before the old frame is redrawn.
    rt.state.keyboard_sheet.open = false;
    open(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.keyboard_sheet.open, "the old press cannot close the new opening");
    assert!(rt.find("keyboard-sheet").is_some());
}

// case: shell.css:25173–25185 at 3f8b2e0b2 — a wide shortcut wraps at 60% of its row, right-aligned.
#[test]
fn a_wide_shortcut_wraps_inside_sixty_percent_of_its_row() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let at = CSS.find(".lc-keycaps { flex: none;").unwrap();
    let wanted: f32 = CSS[at..].split_once("max-width: ").unwrap().1.split_once('%').unwrap().0.parse().unwrap();
    let chord = "Cmd+Shift+M / Cmd+Shift+M / Cmd+Shift+M";
    for dark in [false, true] {
        let mut rt = Runtime::new((chord, dark), |(chord, dark), _|
            row().key("keys-fixture").w_full().h_full().justify_end()
                .child(caps(chord, true, "keys".to_owned(), &Palette::new(*dark))),
            (240.0, 300.0), Env::new(dark, 1.0));
        rt.frame(0.0);
        let items = rt.elements();
        let bounds = |key: &str| items.iter().find(|i| i.key.as_deref() == Some(key)).unwrap().rect;
        let parent = bounds("keys-fixture");
        let keys = bounds("keys");
        assert!(keys[2] <= parent[2] * wanted / 100.0 + 0.01, "keycaps occupy {keys:?} in {parent:?}");
        near(keys[0] + keys[2], parent[0] + parent[2], "keycaps aligned at the right");
        let caps: Vec<_> = items.iter().filter(|i| i.role == "kbd").collect();
        assert_eq!(caps.len(), 9);
        near(caps[1].rect[0] - (caps[0].rect[0] + caps[0].rect[2]), 3.0, "gap within a chord");
        assert!(caps[6].rect[1] > caps[0].rect[1], "alternative chord wraps");
        let n = &caps[0];
        near(n.rect[3], 21.0, "key height");
        near(n.radius, 6.0, "key corner");
        assert!(n.rect[2] >= 22.0);
        assert_eq!(n.fill, crate::look::tokens(dark).color("chip-bg"));
        assert_eq!(n.border, crate::look::tokens(dark).color("border-control"));
    }
}

// case: Keycaps.tsx:20–24 — a lone plus key is a single cap, never a delimiter.
#[test]
fn a_plus_key_keeps_its_single_cap() {
    assert_eq!(keycaps("+", true), vec![vec!["+".to_owned()]]);
    assert_eq!(keycaps("+", false), vec![vec!["+".to_owned()]]);
}

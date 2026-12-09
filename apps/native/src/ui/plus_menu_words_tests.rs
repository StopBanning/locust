//! the-plus-menu-says-what-each-droplet-does.test.tsx (3 cases), on the gooey + as PlusMenu.tsx draws it: open, the +
//! is a × and two satellites stand at SATELLITES' offsets, each with its words beside it, outside the liquid, on the
//! liquid's own surface. Drawn headless through the conversation view.
use super::*;
use crate::scenes::composer_base_scene;

type Rt = rune::Runtime<State>;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const PLUS_MENU_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/PlusMenu.tsx");

fn drawn(open: bool, light: bool) -> Rt {
    let mut s = State::default();
    composer_base_scene(&mut s, light);
    s.plus_menu = open;
    let mut rt = rune::Runtime::new(s, |s, _| thread_view(s, &Palette::new(s.appearance.unwrap_or(true))), (1200.0, 1000.0), rune::Env::new(!light, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn find(rt: &Rt, key: &str) -> Option<(usize, rune::ElementInfo)> {
    rt.elements().into_iter().enumerate().find(|(_, e)| e.key.as_deref() == Some(key))
}

fn inside(rt: &Rt, child: usize, ancestor: usize) -> bool {
    let all = rt.elements();
    let mut at = all[child].parent;
    while let Some(i) = at {
        if i == ancestor {
            return true;
        }
        at = all[i].parent;
    }
    false
}

/// The px numbers of `property` in the LAST rule of `selector`.
fn px(selector: &str, property: &str) -> Vec<f32> {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let body = &SHELL_CSS[at..at + SHELL_CSS[at..].find('}').unwrap()];
    let line = body.lines().map(str::trim).find(|l| l.starts_with(&format!("{property}:"))).unwrap_or_else(|| panic!("{selector} {property}"));
    line[property.len() + 1..].trim_end_matches(';').split_whitespace().filter_map(|w| w.strip_suffix("px")).map(|n| n.parse().unwrap()).collect()
}

/// PlusMenu.tsx's SATELLITES offset for `key` (`x: 54,\n    y: -34`).
fn satellite(key: &str) -> (f32, f32) {
    let list = PLUS_MENU_TSX.find("const SATELLITES").expect("PlusMenu.tsx's SATELLITES");
    let at = list + PLUS_MENU_TSX[list..].find(&format!("key: '{key}',")).unwrap_or_else(|| panic!("no satellite {key}"));
    let num = |name: &str| -> f32 {
        // At a line's start: `key: ` also ends in "y: ".
        let field = format!("\n    {name}: ");
        let from = at + PLUS_MENU_TSX[at..].find(&field).unwrap() + field.len();
        let end = PLUS_MENU_TSX[from..].find([',', '\n']).unwrap();
        PLUS_MENU_TSX[from..from + end].trim().parse().unwrap()
    };
    (num("x"), num("y"))
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: {got} where Electron's gives {want}");
}

// case: names each droplet in words, after the liquid and outside it
#[test]
fn names_each_droplet_in_words_after_the_liquid_and_outside_it() {
    let rt = drawn(true, false);
    let (plus, p) = find(&rt, "plus").expect("the + droplet");
    let (_, a) = find(&rt, "plus-attach").expect("the Attach files droplet");
    let (_, f) = find(&rt, "plus-folder").expect("the Choose a folder droplet");
    assert_eq!(a.label.as_deref(), Some("Attach files"));
    assert_eq!(f.label.as_deref(), Some("Choose a folder — none is chosen yet"), "no folder yet, as folderMissing says");
    for (key, sat) in [("plus-attach", "attach"), ("plus-folder", "folder")] {
        let (_, d) = find(&rt, key).unwrap();
        let (x, y) = satellite(sat);
        near(d.rect[0], p.rect[0] + x, &format!("{sat}'s droplet left of the +"));
        near(d.rect[1], p.rect[1] + y, &format!("{sat}'s droplet above the +"));
        near(d.rect[2], px(".lc-plusmenu__button", "width")[0], "a droplet's width");
    }
    for (key, said, sat) in [("plus-attach-words", "Attach files", "attach"), ("plus-folder-words", "Choose a folder", "folder")] {
        let (words, w) = find(&rt, key).expect("the words");
        assert!(!inside(&rt, words, plus), "{said}: outside the + droplet");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)), "{said}");
        let rule = format!(".lc-plusmenu__label[data-satellite='{sat}']");
        near(w.rect[0], p.rect[0] + px(&rule, "left")[0], &format!("{said}: left"));
        near(w.rect[1] + w.rect[3] / 2.0, p.rect[1] + px(&rule, "top")[0], &format!("{said}: middle (translateY(-50%))"));
    }
    let all = rt.elements();
    let (_, words) = find(&rt, "plus-attach-words").unwrap();
    let main_at = all.iter().position(|e| e.key.as_deref() == Some("plus")).unwrap();
    let words_at = all.iter().position(|e| e.key.as_deref() == Some("plus-attach-words")).unwrap();
    assert!(words_at > main_at, "the words come after the + itself: {words:?}");
}

// case: shows the words only while the menu is open, and lets a press through only then
#[test]
fn shows_the_words_only_while_the_menu_is_open_and_lets_a_press_through_only_then() {
    let closed = drawn(false, false);
    assert!(find(&closed, "plus").is_some());
    for key in ["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"] {
        assert!(find(&closed, key).is_none(), "{key} closed");
    }
    let open = drawn(true, false);
    let (_, a) = find(&open, "plus-attach").unwrap();
    // PlusMenu.tsx:186–195 uses a native button without a menuitem role override.
    assert_eq!(a.role, "button", "open, a droplet takes a press");
    let (_, plus) = find(&open, "plus").unwrap();
    assert_eq!(plus.label.as_deref(), Some("Close the menu"), "open, the + is the menu's close");
}

// case: draws the words on the liquid’s own surface, in both themes
#[test]
fn draws_the_words_on_the_liquids_own_surface_in_both_themes() {
    let fills: Vec<rune::Color> = [false, true]
        .into_iter()
        .map(|light| {
            let rt = drawn(true, light);
            let l = crate::look::controls::Look::new(!light);
            let surface = l.c("plusmenu-fill");
            let (_, w) = find(&rt, "plus-attach-words").unwrap();
            let (_, d) = find(&rt, "plus-attach").unwrap();
            let (_, p) = find(&rt, "plus").unwrap();
            assert_eq!(w.fill, surface, "the words on --lc-plusmenu-fill, light={light}");
            assert_eq!(d.fill, surface, "the droplet on the same fill");
            assert_eq!(p.fill, surface, "the + on the same fill");
            surface
        })
        .collect();
    assert_ne!(fills[0], fills[1], "each theme draws its own surface");
}

//! The chosen row of the right-click menu flashes as the menu closes (Big Brother, 6 Dec, M12), in the real window.
//!
//! Electron: `.lc-context__item` has a hover (`--lc-bg-selected`, shell.css:16039-16044; `--lc-red-tint` on a danger
//! row, :16082-16085) and no `:active` rule (:16020-16085), so the flash is `look::press`'s: Electron's one pressed
//! wash, `--lc-lime-tint-strong` (`.lc-dialog__close:active`, shell.css:10790-10792), over the hover, landing on the
//! down and let go over `--lc-motion-press` (tokens.css:585) while the menu fades out.
use super::*;
use rune::{Color, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const STEP: f64 = 1.0 / 60.0;
const ROW: &str = "row-menu-item-copy-its-record-id";

fn window(dark: bool) -> Runtime<State> {
    let mut s = State { demo: true, appearance: Some(dark), layout_pref: "wide".into(), ..State::default() };
    s.row_menu = Some(MenuState {
        x: 300.0,
        y: 200.0,
        title: "Rows".into(),
        target: "m_one".into(),
        anchor: None,
        items: vec![Item::new("Open", "").key('o'), Item::new("Copy its record id", "copy-id").key('c')],
        armed: None,
        open_sub: None,
        ..Default::default()
    });
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    run(&mut rt, 0.6);
    rt
}

fn run(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        rt.frame(STEP);
    }
}

/// The row as drawn this frame, leaving or not.
fn row_now(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(ROW))
}

/// The premultiplied fill painted exactly on the row's rect.
fn painted(rt: &Runtime<State>, r: [f32; 4]) -> [f32; 4] {
    rt.instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.fill)
        .expect("the row paints its ground")
}

/// `top` over `under`, premultiplied, in either of Rune's blend spaces.
fn over(under: Color, top: Color) -> [[f32; 4]; 2] {
    let mix = |u: [f32; 4], t: [f32; 4]| [0, 1, 2, 3].map(|k| t[k] + u[k] * (1.0 - t[3]));
    [mix(under.premul(1.0), top.premul(1.0)), mix(under.premul_srgb(1.0), top.premul_srgb(1.0))]
}

fn near(a: [f32; 4], b: [f32; 4], tol: f32) -> bool {
    (0..4).all(|k| (a[k] - b[k]).abs() < tol)
}

// case: shell.css:16020-16085 and :10790-10792, in both themes. Hovered, the row shows `--lc-bg-selected`; on the down
// it shows `--lc-lime-tint-strong` over it at once; let go, the menu closes, and the chosen row keeps that flash on
// the leaving menu, letting it go over 120 ms while the menu fades; then nothing is drawn and no frame is asked for.
#[test]
fn the_chosen_row_flashes_its_pressed_wash_as_the_menu_closes() {
    assert!(!SHELL.contains(".lc-context__item:active"), "Electron has no pressed state of its own here");
    assert!(SHELL.contains(".lc-context__item:hover:not(:disabled),\n.lc-context__item:focus-visible,\n.lc-context__item.is-open {\n  background: var(--lc-bg-selected);"));
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let (hover, wash) = (l.c("bg-selected"), l.c("lime-tint-strong"));
        let mut rt = window(dark);
        let r = row_now(&rt).expect("the menu shows the row").rect;
        let (x, y) = (r[0] + 20.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        run(&mut rt, 0.3);
        let rest = painted(&rt, r);
        assert!(over(Color::TRANSPARENT, hover).iter().any(|w| near(rest, *w, 2e-3)), "dark {dark}: hovered, --lc-bg-selected: {rest:?}");
        rt.pointer_down(x, y);
        rt.frame(STEP);
        assert!(row_now(&rt).unwrap().press > 0.99, "dark {dark}: the press lands on the down");
        let down = painted(&rt, r);
        assert!(over(hover, wash).iter().any(|w| near(down, *w, 3e-3)), "dark {dark}: lime-tint-strong over the hover: {down:?}");
        rt.pointer_up(x, y);
        rt.frame(STEP);
        let first = row_now(&rt).expect("the chosen row leaves with the menu");
        assert!(first.exiting, "dark {dark}: the menu closed on the press");
        assert!(first.press > 0.5, "dark {dark}: the flash is still there as the menu starts to close: {}", first.press);
        let flash = painted(&rt, first.rect);
        assert!(!near(flash, rest, 0.01), "dark {dark}: the leaving row shows the flash, not its hover: {flash:?}");
        // Let go over --lc-motion-press (0.12 s) on the leaving menu, which is still on screen after it.
        run(&mut rt, crate::look::motion::PRESS_RELEASE_SECONDS as f64 + 2.0 * STEP);
        let later = row_now(&rt).expect("the menu is still fading out");
        assert!(later.exiting && later.press < 0.01, "dark {dark}: the flash is let go by 120 ms: {}", later.press);
        assert!(later.opacity > 0.0, "dark {dark}: the menu fades out after the flash, not with it");
        let mut t = 0.0;
        while rt.frame(STEP) {
            t += STEP;
            assert!(t < 0.6, "dark {dark}: the menu still asks for frames at {t:.2} s");
        }
        assert!(row_now(&rt).is_none(), "dark {dark}: the menu is gone");
        assert!(!rt.frame(STEP), "dark {dark}: at rest once it has gone");
        assert_eq!(rt.wake_deadline(), None, "dark {dark}: and no wake waits");
    }
}

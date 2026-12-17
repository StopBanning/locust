//! THIS COMPUTER'S WINDOW WHILE A BROWSER HAS IT (Electron `ElsewhereApp.tsx` + `TitleBar.tsx`, 0.830).
//!
//! While a paired browser has the window, this computer shows a cover saying so and offering
//! "Use Locust here" to take it back, with no app behind it. In a browser (and on macOS, where
//! the system draws traffic lights), the window draws no Minimize / Maximize / Close controls of
//! its own.

#[cfg(test)]
use rune::{El, col, row, text};
use std::sync::Arc;

#[cfg(test)]
use crate::look::controls::{Look, ghost_button};
use crate::State;
#[cfg(test)]
use crate::{Palette, type_};

#[cfg(test)]
pub(crate) const COVER_TITLE: &str = "Locust is open in a browser";
#[cfg(test)]
pub(crate) const COVER_BODY_BASE: &str =
    "Your teammates keep working on this computer, and the browser shows what they do.";
#[cfg(test)]
pub(crate) const TAKE_BACK_LABEL: &str = "Use Locust here";

#[derive(Default)]
pub(crate) struct ElsewhereCover {
    pub(crate) covered: bool,
    pub(crate) device: Option<String>,
    pub(crate) busy: bool,
    #[cfg(test)]
    hovered: bool,
    pub(crate) on_take_back: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[cfg(test)]
/// Whether the title bar draws Locust's own Minimize / Maximize / Close controls.
/// In a browser the browser's own window has them; on macOS (`darwin`) macOS draws its own.
pub(crate) fn show_window_controls(in_browser: bool, platform: &str) -> bool {
    !in_browser && platform != "darwin"
}

#[cfg(test)]
/// The window controls strip (`lc-windowcontrols`), or `None` in a browser or on macOS.
pub(crate) fn window_controls_bar(in_browser: bool, platform: &str, p: &Palette) -> Option<El> {
    if !show_window_controls(in_browser, platform) {
        return None;
    }
    let l = Look::new(p.dark);
    Some(
        row()
            .key("window-controls")
            .gap(4.0)
            .child(ghost_button(&l, "Minimize").key("window-control-minimize").label("Minimize"))
            .child(ghost_button(&l, "Maximize").key("window-control-maximize").label("Maximize"))
            .child(ghost_button(&l, "Close").key("window-control-close").label("Close")),
    )
}

#[cfg(test)]
/// The cover's sentence: names the browser/device when known, and always says teammates keep working here.
pub(crate) fn cover_body(device: Option<&str>) -> String {
    match device {
        Some(name) if !name.is_empty() => format!("{name} has it now. {COVER_BODY_BASE}"),
        _ => COVER_BODY_BASE.to_owned(),
    }
}

/// Update the cover state when `DeskHost` hands the window to a browser (`covered = true`) or takes it back.
pub(crate) fn apply_cover(s: &mut State, covered: bool, device: Option<String>) {
    s.elsewhere_cover.covered = covered;
    s.elsewhere_cover.device = if covered { device } else { None };
    s.elsewhere_cover.busy = false;
    #[cfg(test)]
    {
        s.elsewhere_cover.hovered = false;
    }
}

#[cfg(test)]
/// Take the window back to this computer (`desk:take-back` / `DeskHost::take_back`).
pub(crate) fn take_back(s: &mut State) {
    if s.elsewhere_cover.busy || !s.elsewhere_cover.covered {
        return;
    }
    s.elsewhere_cover.busy = true;
    let cb = s.elsewhere_cover.on_take_back.clone();
    if let Some(cb) = cb {
        cb();
    }
    s.elsewhere_cover.covered = false;
    s.elsewhere_cover.device = None;
    s.elsewhere_cover.busy = false;
}

#[cfg(test)]
/// Full-window cover shown on this computer while a browser has the window (ElsewhereApp.tsx:17–26).
pub(crate) fn view(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    let body = cover_body(s.elsewhere_cover.device.as_deref());
    let disabled = s.elsewhere_cover.busy;
    let hovered = !disabled && s.elsewhere_cover.hovered;
    // .lc-control, .lc-control--boxed (shell.css:9095–9131,9149–9156; ElsewhereApp.tsx:23).
    // Button line-height comes from body (shell.css:29), via the font inheritance at :34–36.
    let control = type_::COMPOSER_CHIP.lh(l.t.px("text-control") * type_::LEADING);
    let control_border = 1.0; // .lc-control--boxed, shell.css:9124 (Rune paints its border inside the box).
    let back = row()
        .key("elsewhere-take-back")
        .label(TAKE_BACK_LABEL)
        .role("button")
        .disabled(disabled)
        .focusable(!disabled)
        .self_center()
        .center()
        .px(l.t.px("space-3") + control_border)
        .py(l.t.px("space-2") + control_border)
        .radius(l.t.px("radius-control"))
        .fill(l.c(if hovered { "hover-surface" } else { "bg-control" }))
        .border(control_border, l.c(if disabled { "border-hairline" } else if hovered { "border-hover" } else { "border-control" }))
        .instant_changes()
        .child(text(TAKE_BACK_LABEL).key("elsewhere-back-word").font(control).exact_lines()
            .color(l.c(if disabled { "text-muted" } else { "text-secondary" })));
    let back = if disabled { back } else {
        back.cursor(rune::Cursor::Pointer)
            .on_hover_change(|s: &mut State, over, _| s.elsewhere_cover.hovered = over)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .on_press(|s: &mut State| take_back(s))
    };
    // .lc-elsewhere{,__box,__title,__said,__back} (shell.css:25111–25115).
    col()
        .key("elsewhere-cover")
        .role("main")
        .label(COVER_TITLE)
        .w_full()
        .h_full()
        .fill(l.c("bg-app"))
        .padding(32.0)
        .center()
        .window_drag()
        .child(
            col()
                .key("elsewhere-box")
                .w_full()
                .max_w(460.0)
                .gap(14.0)
                .no_window_drag()
                .child(
                    text(COVER_TITLE)
                        .key("elsewhere-title")
                        .role("heading")
                        .level(1)
                        .font(type_::ELSEWHERE_COVER_TITLE)
                        .color(l.c("text-primary"))
                        .balance_lines()
                        .align(rune::Align::Center)
                        .exact_lines(),
                )
                .child(
                    text(body)
                        .key("elsewhere-said")
                        .font(type_::BODY_INHERITED.lh(l.t.px("text-body") * type_::LEADING))
                        .color(l.c("text-secondary"))
                        .pretty_lines()
                        .align(rune::Align::Center)
                        .exact_lines(),
                )
                .child(back),
        )
}

#[cfg(test)]
#[path = "elsewhere_cover_tests.rs"]
mod elsewhere_cover_tests;

#[cfg(test)]
mod elsewhere_parity_tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn window(dark: bool, width: f32, smoothing: rune::FontSmoothing) -> Runtime<State> {
        let mut state = State::default();
        apply_cover(&mut state, true, None);
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(state, |s, cx: &mut Cx<State>| view(s, &Palette::new(cx.system_dark())),
            (width, 600.0), Env::new(dark, 1.0), fonts);
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        rt
    }

    fn node(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("the cover draws {key}"))
    }

    // case: shell.css:25111–25112. The note has no card ground, corner or border.
    #[test]
    fn the_browser_cover_has_the_app_ground_but_the_note_has_no_card() {
        for dark in [true, false] {
            let rt = window(dark, 800.0, rune::FontSmoothing::Off);
            let page = node(&rt, "elsewhere-cover");
            let note = node(&rt, "elsewhere-box");
            assert_eq!(page.fill, Look::new(dark).c("bg-app"));
            assert_eq!((note.fill.a, note.radius, note.border_width), (0.0, 0.0, 0.0), "the note is not a card");
        }
    }

    // case: shell.css:25111–25115. A 460px-max column and its button share the window centre.
    #[test]
    fn the_browser_cover_centres_the_note_and_button_and_honours_the_side_inset() {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                for width in [800.0, 400.0] {
                    let rt = window(dark, width, smoothing);
                    let [x, y, w, h] = node(&rt, "elsewhere-box").rect;
                    assert!((x + w / 2.0 - width / 2.0).abs() <= 1.0, "note centre x, got {x} + {w} / 2 at {width}");
                    assert!((y + h / 2.0 - 300.0).abs() <= 1.0, "note centre y, got {y} + {h} / 2");
                    assert!((w - (width - 64.0).min(460.0)).abs() <= 1.0, "CSS max-width and 32px side inset");
                    let [bx, _, bw, _] = node(&rt, "elsewhere-take-back").rect;
                    assert!((bx + bw / 2.0 - width / 2.0).abs() <= 1.0, "button stays at the centre");
                }
            }
        }
    }

    // case: shell.css:25112–25115,9095–9131 and tokens.css:500,544,570,574–575.
    #[test]
    fn the_browser_cover_has_the_electron_type_leading_and_two_fourteen_point_gaps() {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = window(true, 800.0, smoothing);
            let title = node(&rt, "elsewhere-title");
            let said = node(&rt, "elsewhere-said");
            let back = node(&rt, "elsewhere-take-back");
            let words = node(&rt, "elsewhere-back-word");
            // The accessibility mirror flattens the heading into its role/name.
            // Measure each painted line box below, including the heading.
            assert!((words.rect[3] - 21.7).abs() <= 1.0, "14px button text inherits 1.55 leading");
            assert!((title.rect[3] - 31.0).abs() <= 1.0, "one title line at 20 × 1.55");
            assert!((said.rect[3] - 41.85).abs() <= 1.0, "two explanation lines at 13.5 × 1.55");
            assert!((back.rect[3] - 31.7).abs() <= 1.0 && back.border_width == 1.0, "boxed control uses CSS line, padding and border");
            assert!((back.rect[2] - words.rect[2] - 14.0).abs() <= 1.0, "control reserves both 6px pads and its own 1px border");
            assert!((said.rect[1] - title.rect[1] - title.rect[3] - 14.0).abs() <= 1.0, "gap under the title");
            assert!((back.rect[1] - said.rect[1] - said.rect[3] - 14.0).abs() <= 1.0, "gap under the sentence");
        }
    }

    // case: shell.css:25111–25115. Blank cover moves the window; the note and its button do not.
    #[test]
    fn the_browser_cover_background_drags_but_the_note_and_take_back_do_not() {
        let mut rt = window(true, 800.0, rune::FontSmoothing::Off);
        let [x, y, _, _] = node(&rt, "elsewhere-box").rect;
        let [bx, by, bw, bh] = node(&rt, "elsewhere-take-back").rect;
        for (px, py, expected) in [(64.0, 64.0, true), (x + 4.0, y + 35.0, false), (bx + bw / 2.0, by + bh / 2.0, false)] {
            rt.pointer_move(px, py);
            rt.pointer_down(px, py);
            assert_eq!(rt.take_titlebar_action() == Some(rune::TitlebarAction::Drag), expected, "window drag at {px}, {py}");
            rt.pointer_up(px, py);
        }
        rt.frame(0.0);
        assert!(!rt.state.elsewhere_cover.covered, "the excluded button still takes the window back");
    }

    // case: ElsewhereApp.tsx:23–24; shell.css:9123–9131,9149–9156.
    #[test]
    fn the_cover_button_replaces_its_hover_ground_and_keeps_its_busy_border_and_ink() {
        for dark in [true, false] {
            let mut rt = window(dark, 800.0, rune::FontSmoothing::Off);
            let look = Look::new(dark);
            let b = node(&rt, "elsewhere-take-back");
            assert_eq!((b.fill, b.border), (look.c("bg-control"), look.c("border-control")));
            let [x, y, w, h] = b.rect;
            rt.pointer_move(x + w / 2.0, y + h / 2.0);
            for _ in 0..12 { rt.frame(1.0 / 60.0); }
            rt.settle_all();
            rt.frame(0.0);
            let b = node(&rt, "elsewhere-take-back");
            assert_eq!((b.fill.hex(), b.border.hex()), (look.c("hover-surface").hex(), look.c("border-hover").hex()), "hover replaces, not overlays, the ground");
            rt.update(|s, _| s.elsewhere_cover.busy = true);
            rt.settle_all();
            rt.frame(0.0);
            let b = node(&rt, "elsewhere-take-back");
            assert_eq!((b.fill.hex(), b.border.hex()), (look.c("bg-control").hex(), look.c("border-hairline").hex()), "busy makes hover ineligible");
            assert_eq!(node(&rt, "elsewhere-back-word").text_color.map(|c| c.hex()), Some(look.c("text-muted").hex()));
            assert!(!b.focusable);
        }
    }

    // case: ElsewhereApp.tsx:5–8,23–24; desk-host.ts:164–170, a handed-back cover is no longer active.
    #[test]
    fn a_take_back_press_drawn_before_the_browser_left_calls_no_host() {
        let mut rt = window(true, 800.0, rune::FontSmoothing::Off);
        rt.state.elsewhere_cover.on_take_back = Some(Arc::new(|| panic!("stale press called the host")));
        let [x, y, w, h] = node(&rt, "elsewhere-take-back").rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        apply_cover(&mut rt.state, false, None);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.0);
        assert!(!rt.state.elsewhere_cover.covered);
    }
}

//! Keyboard shortcut sheet (Area 11).

use super::*;
use crate::keyboard_shortcuts::{SHEET_TITLE, keycaps, keys_on, lacking_note, shortcut_groups};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    generation: u64,
}

pub(super) fn open(s: &mut State) {
    s.keyboard_sheet.generation = s.keyboard_sheet.generation.wrapping_add(1);
    s.keyboard_sheet.open = true;
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "other"
    };
    view_on(s, p, platform).key("keyboard-sheet-boundary")
}

/// Keycaps.tsx `isChord`: a hint that is a chord to press ("Ctrl 1", "Cmd+/"), not words about the action ("every agent
/// and model"): it starts with a modifier's word and a space or "+" (`/^(Ctrl|Cmd|Alt|Option|Shift)[ +]/`).
pub(super) fn is_chord(hint: &str) -> bool {
    ["Ctrl", "Cmd", "Alt", "Option", "Shift"]
        .iter()
        .any(|word| hint.strip_prefix(word).is_some_and(|rest| rest.starts_with([' ', '+'])))
}

/// A shortcut's keys as keycaps (Keycaps.tsx): a cap to a key, "or" between chords, a Mac's marks on a Mac. The
/// shortcuts sheet and the command palette draw them alike (`.lc-keycaps`, shell.css:25267-25286): the chords wrap and
/// sit at the end (`justify-content: flex-end`), 8 apart across and 4 between lines; a chord's caps 3 apart, its "or"
/// first with 5 after it.
pub(super) fn caps(keys: &str, mac: bool, at: String, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    // `.lc-keycaps__or` (:25269): `font-size: var(--lc-text-mono-caption)` in the face around it, muted.
    let or_face = rune::TextStyle { size: l.t.px("text-mono-caption"), weight: 400.0, line_height: 0.0, ..l.ty.body };
    // `.lc-keycaps kbd` (:25270-25285): the computer's own face (`system-ui, -apple-system, 'Segoe UI'`, then the
    // interface face), 11.5px at 500, `line-height: 1`.
    let cap_face = rune::TextStyle {
        size: crate::look::type_::KEYBOARD_SHEET_CAP_PX,
        weight: 500.0,
        line_height: 11.5,
        family: rune::Family::Named("system-ui, -apple-system, Segoe UI"),
        ..l.ty.body
    };
    // `min-width: 22px; height: 21px; padding: 0 6px`, a 1px `--lc-border-control` edge inside them (border-box), the
    // words centred; corners of 6 on `--lc-chip-bg`, and the key's lip, `inset 0 -1px 0 var(--lc-border-control)`.
    let (min_w, h, pad_x, edge) = (22.0, 21.0, 6.0, 1.0);
    // `.lc-keycaps` (shell.css:25173 at 3f8b2e0b2) caps the group at 60% of its row.
    let mut line = row().key(at).max_w_frac(0.6).flex_wrap().justify_end().center_y().gaps(4.0, 8.0);
    for (n, chord) in keycaps(keys, mac).into_iter().enumerate() {
        let mut keys_row = row().center_y().gap(3.0);
        if n > 0 {
            keys_row = keys_row.child(text("or".to_owned()).font(or_face).color(l.c("text-muted")).mr(5.0));
        }
        for key in chord {
            keys_row = keys_row.child(
                text(key)
                    .font(cap_face)
                    .color(l.c("text-secondary"))
                    .align(Align::Center)
                    .role("kbd")
                    .min_w(min_w)
                    .h(h)
                    .px(pad_x)
                    .py((h - 2.0 * edge - cap_face.line_height) / 2.0)
                    .radius(crate::look::shape::KEYBOARD_SHEET_CAPS_CORNER)
                    .fill(l.c("chip-bg"))
                    .border(edge, l.c("border-control"))
                    .border_layout()
                    .box_shadow(rune::Shadow { y: -1.0, inset: true, color: l.c("border-control"), ..rune::Shadow::default() }),
            );
        }
        line = line.child(keys_row);
    }
    line
}

// Icon.tsx:92 draws these two strokes; shell.css:10769–10774 thickens just
// the dialog's close glyph to 2. Keep the standard X at 1.7 elsewhere.
static SHEET_CLOSE: rune::Icon = rune::Icon {
    name: "keyboard-sheet-close",
    view: 24.0,
    body: r#"<path d="m7 7 10 10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M17 7 7 17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn heading_style(l: &crate::look::controls::Look) -> rune::TextStyle {
    // shell.css:10729–10735: the dialog title is 15/600 and tracks -0.01em.
    let size = type_::DIALOG_FRAME_TITLE_PX;
    rune::TextStyle { size, weight: 600.0, ..l.ty.body }.lh(size * type_::LEADING).tracking(-0.01 * size)
}

/// The sheet with `platform`'s keys (KeyboardSheet's `platform`): a Mac says Cmd and Option, in its own marks.
pub(super) fn view_on(s: &State, p: &Palette, platform: &str) -> El {
    use crate::look::controls::{Look, glyph};

    let l = Look::new(p.dark);
    let generation = s.keyboard_sheet.generation;
    // shell.css:10753–10783 and tokens.css:600. Hover changes the ground and X ink on the same ease.
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    // KeyboardSheet.tsx:28–33. shell.css:10719–10783.
    let header = row()
        .key("keyboard-head")
        .w_full()
        .h(56.0)
        .pl(20.0)
        .pr(12.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(SHEET_TITLE.to_owned()).key("keyboard-title")
            .font(heading_style(&l)).color(l.c("text-name")))
        .child(rune::spacer())
        .child(el()
            .key("keyboard-close")
            .role("button")
            .label("Close shortcuts")
            .focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .size(28.0, 28.0)
            .radius(l.t.px("radius-button"))
            .hover_group()
            .hover(l.c("hover-surface-strong")).hover_motion(hover, hover)
            .press(l.c("lime-tint-strong"))
            .center()
            .child(glyph(&l, &SHEET_CLOSE, 14.0, Some(l.c("text-muted"))).key("keyboard-close-icon").group_color(l.c("text-primary")))
            .on_press(move |s: &mut State| close(s, generation)));

    // .lc-dialog__body, .lc-shortcuts__body and group rules (shell.css:10785–10794, 25164–25173).
    let mut body = col().key("keyboard-body").w_full().gap(16.0).padding(18.0);
    for (group, rows) in shortcut_groups() {
        let mut list = col().key(format!("keyboard-list-{}", group.label())).w_full().gap(4.0);
        for (i, shortcut) in rows.into_iter().enumerate() {
            let keys = keys_on(shortcut.keys, platform, shortcut.control_on_mac);
            let at = format!("keys-{}-{i}", group.label());
            let action = text(shortcut.does.to_owned())
                .font(type_::BODY_INHERITED.lh(13.5 * type_::LEADING))
                .color(l.c("text-primary"))
                .shrink()
                .wrap();
            let line = row().key(format!("keyboard-row-{}-{i}", group.label()))
                .w_full().min_h(26.0).gap(16.0).center_y().justify_between()
                .child(action)
                .child(caps(&keys, platform == "darwin", at, p));
            // The native reference already promises to distinguish shortcuts not bound here
            // (PARITY.md; keyboard_sheet_tests::groups_them_for_a_person_and_every_row_is_a_key_the_code_actually_handles).
            let entry = if let Some(note) = lacking_note(shortcut.native) {
                col().w_full().child(line).child(text(note.to_owned()).font(type_::LABEL).color(p.muted))
            } else {
                line
            };
            list = list.child(entry);
        }
        body = body.child(col().key(format!("keyboard-group-{}", group.label())).w_full().gap(6.0)
            .child(text(group.label().to_owned()).font(type_::GROUP_LABEL.lh(12.0 * type_::LEADING))
                .color(l.c("text-secondary")))
            .child(list));
    }

    // .lc-dialog and .lc-shortcuts (shell.css:10705–10717, 25163). The scrim is still the window's own.
    let mut frame = col()
        .key("keyboard-sheet")
        .role("dialog")
        .label(SHEET_TITLE)
        .w_full()
        .max_w(540.0)
        .shrink()
        .min_h(0.0)
        .radius(crate::look::shape::KEYBOARD_SHEET_VIEW_ON_CORNER)
        .clip_rounded(crate::look::shape::KEYBOARD_SHEET_VIEW_ON_CORNER)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("dialog-edge"))
        .border_layout()
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..rune::Shadow::default() });
    for shadow in l.t.shadows("shadow-palette") {
        frame = frame.box_shadow(shadow);
    }
    // Keep focus, outside dismissal and the entrance on the inner frame, not on this sizing box.
    col().w_full().h_full().padding(l.t.px("space-8") / 2.0).center().transition(rune::Transition::none())
        .child(crate::look::motion::rises_in(crate::window_glass::frosted_surface(s, p.dark, frame), s.reduced_motion.get())
        .modal(false, move |s: &mut State| close(s, generation))
        .child(header)
        .child(col().key("keyboard-scroll").w_full().min_h(0.0).shrink()
            .scroll(ScrollSpec { stick_bottom: false }).child(body)))
}

fn close(s: &mut State, generation: u64) {
    if s.keyboard_sheet.generation == generation {
        s.keyboard_sheet.open = false;
    }
}

pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    open(s);
}

pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    use rune::{ElementInfo, Env, FontSmoothing, Runtime};

    fn sheet(dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
        let mut s = State::default();
        open(&mut s);
        let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(s, |s, cx| view_on(s, &Palette::new(cx.system_dark()), "win32"),
            (820.0, 1080.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn part(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("the sheet should mount {key}"))
    }

    fn near(measured: f32, expected: f32) {
        assert!((measured - expected).abs() < 0.15, "{measured} points, expected {expected}");
    }

    #[test]
    fn the_shortcuts_header_uses_the_dialog_title_edge_and_close_icon() {
        // case: KeyboardSheet.tsx:28–32, Icon.tsx:92, shell.css:10719–10735,10753–10774 — the 56px title band and its ×.
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                let rt = sheet(dark, smoothing);
                let l = crate::look::controls::Look::new(dark);
                let header = part(&rt, "keyboard-head");
                let title = part(&rt, "keyboard-title");
                let close = part(&rt, "keyboard-close");
                let cross = part(&rt, "keyboard-close-icon");
                assert_eq!((heading_style(&l).size, heading_style(&l).weight), (15.0, 600.0));
                assert!((heading_style(&l).tracking + 0.15).abs() < 0.0001);
                assert_eq!(title.text.as_deref(), Some("Keyboard shortcuts"));
                assert_eq!(title.text_color, Some(l.c("text-name")));
                near(title.rect[3], 15.0 * 1.55);
                near(header.rect[3], 56.0);
                near(title.rect[0] - header.rect[0], 20.0);
                // CSS's bottom border consumes one point of the inner height.
                near(close.rect[1] + close.rect[3] / 2.0 - header.rect[1], (56.0 - 1.0) / 2.0);
                near(header.rect[0] + header.rect[2] - close.rect[0] - close.rect[2], 12.0);
                near(close.rect[2], 28.0);
                near(cross.rect[2], 14.0);
                assert_eq!(close.label.as_deref(), Some("Close shortcuts"));
                assert!(close.focusable);
            }
        }
        assert_eq!(SHEET_CLOSE.body.matches(r#"stroke-width="2""#).count(), 2, "CSS thickens both paths of this ×");
    }

    #[test]
    fn the_close_button_shows_an_intermediate_hover_then_stops_drawing() {
        // case: shell.css:10753–10782 and tokens.css:600 — hover transitions ground and ink, not an endless animation.
        let key = "keyboard-close";
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                let mut rt = sheet(dark, smoothing);
                let l = crate::look::controls::Look::new(dark);
                let (x, y) = rt.find(key).unwrap();
                assert_eq!(rt.painted_fill(key), Some(rune::Color::TRANSPARENT));
                rt.pointer_move(x, y);
                rt.frame(0.0);
                rt.frame(f64::from(crate::look::motion::CONTROL_HOVER_SECONDS) / 2.0);
                let halfway = part(&rt, key).hover;
                assert!(halfway > 0.0 && halfway < 1.0, "close hover should ease, got {halfway}");
                for _ in 0..20 { rt.frame(0.02); }
                assert_eq!(part(&rt, key).hover, 1.0);
                assert_eq!(rt.painted_fill(key), Some(l.c("hover-surface-strong")));
                assert!(!rt.frame(0.02), "no work is requested while holding the finished hover");
                rt.pointer_move(2.0, 2.0);
                for _ in 0..20 { rt.frame(0.02); }
                assert_eq!(rt.painted_fill(key), Some(rune::Color::TRANSPARENT));
                assert!(!rt.frame(0.02), "no work is requested after leaving the close button");
            }
        }
    }

    #[test]
    fn sheet_lists_electron_groups() {
        assert_eq!(shortcut_groups().len(), 4);
        let mut s = State::default();
        scene(&mut s);
        assert!(s.keyboard_sheet.open);
    }
}

#[cfg(test)]
#[path = "keyboard_sheet_tests.rs"]
mod keyboard_sheet_tests;
#[cfg(test)]
#[path = "keycaps_look_tests.rs"]
mod keycaps_look_tests;

#[cfg(test)]
#[path = "keyboard_sheet_port_tests.rs"]
mod keyboard_sheet_port_tests;

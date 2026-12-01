//! Keyboard shortcut sheet (Area 11).

use super::*;
use crate::keyboard_shortcuts::{SHEET_TITLE, keycaps, keys_on, lacking_note, shortcut_groups};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
}

fn button(label: impl Into<String>, p: &Palette) -> El {
    text(label.into())
        .font(type_::LABEL)
        .color(p.secondary)
        .padding(7.0)
}

pub(super) fn open(s: &mut State) {
    s.keyboard_sheet.open = true;
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "other"
    };
    view_on(s, p, platform)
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
        size: 11.5,
        weight: 500.0,
        line_height: 11.5,
        family: rune::Family::Named("system-ui, -apple-system, Segoe UI"),
        ..l.ty.body
    };
    // `min-width: 22px; height: 21px; padding: 0 6px`, a 1px `--lc-border-control` edge inside them (border-box), the
    // words centred; corners of 6 on `--lc-chip-bg`, and the key's lip, `inset 0 -1px 0 var(--lc-border-control)`.
    let (min_w, h, pad_x, edge) = (22.0, 21.0, 6.0, 1.0);
    let mut line = row().key(at).flex_wrap().justify_end().center_y().gaps(4.0, 8.0);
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
                    .radius(6.0)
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

/// The sheet with `platform`'s keys (KeyboardSheet's `platform`): a Mac says Cmd and Option, in its own marks.
pub(super) fn view_on(_s: &State, p: &Palette, platform: &str) -> El {
    let mut body = col().w_full().gap(10.0).padding(16.0);
    body = body.child(
        row()
            .w_full()
            .center_y()
            .child(
                text(SHEET_TITLE.to_owned())
                    .font(type_::TITLE)
                    .color(p.text)
                    .grow(1.0),
            )
            .child(button("Close", p).on_press(|s: &mut State| s.keyboard_sheet.open = false)),
    );

    for (group, rows) in shortcut_groups() {
        body = body.child(
            text(group.label().to_owned())
                .font(type_::TITLE)
                .color(p.text),
        );
        for (i, shortcut) in rows.into_iter().enumerate() {
            let keys = keys_on(shortcut.keys, platform, shortcut.control_on_mac);
            let at = format!("keys-{}-{i}", group.label());
            let mut line = col().w_full().gap(2.0).padding(6.0);
            line = line.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .child(caps(&keys, platform == "darwin", at, p).w(220.0))
                    .child(
                        text(shortcut.does.to_owned())
                            .font(type_::LABEL)
                            .color(p.secondary)
                            .grow(1.0)
                            .wrap(),
                    ),
            );
            if let Some(note) = lacking_note(shortcut.native) {
                line = line.child(
                    row().w_full().child(col().w(232.0)).child(
                        text(note.to_owned())
                            .font(type_::LABEL)
                            .color(p.muted)
                            .grow(1.0)
                            .wrap(),
                    ),
                );
            }
            body = body.child(line);
        }
    }

    col()
        .key("keyboard-sheet")
        .w(720.0)
        .h(780.0)
        .radius(10.0)
        .fill(p.raised)
        .border(1.0, p.hairline)
        .child(
            col()
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
}

pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    s.keyboard_sheet.open = true;
}

pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    use super::*;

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

//! The seam either side of what was typed in a runtime's own terminal (Electron `TerminalDivider.tsx`, 0.391). Those
//! turns came back from the runtime's own record of the session, so they are the person's words and the runtime's
//! answers -- but Locust did not run them, and the runtime ran them with its own permissions. A boundary with a label,
//! as a handoff is, not another thing an agent produced.

use super::*;
use locust_core::conversation_turns::TerminalSeam;

/// The rule's words: its title, and the note under it when there is one.
pub(super) fn words(seam: &TerminalSeam) -> (String, Option<String>) {
    match seam {
        TerminalSeam::Back => ("Back in Locust".into(), None),
        TerminalSeam::Into(runtime) => {
            let name = locust_core::inspector::runtime_display_name(runtime);
            (
                format!("In {name}'s terminal"),
                Some(format!("Typed there and brought back. {name} ran it with its own permissions, not this conversation's mode.")),
            )
        }
    }
}

/// The words of the background seam (TerminalDivider.tsx:30-45): a turn sent from Locust to the runtime's own background
/// session (W10).
pub(super) fn background_words(runtime: &str) -> (String, String) {
    let name = locust_core::inspector::runtime_display_name(runtime);
    ("In the background".into(), format!("Sent from Locust to {name}'s own background session, which ran it with {name}'s own permissions."))
}

/// Whether the turn `mission_id` was brought in from a background run (App.tsx:2220 `backgroundTurnIds`, the runs'
/// `broughtIn`), as Thread.tsx:1738 and :1814 pass `background` to the seam above it.
pub(super) fn brought_in_from_background(s: &State, mission_id: &str) -> bool {
    s.background_runs.runs.iter().any(|run| run.brought_in.as_deref() == Some(mission_id))
}

#[cfg(test)]
pub(super) fn view(seam: &TerminalSeam, p: &Palette) -> El {
    view_with(seam, false, p)
}

/// TerminalDivider.tsx in `.lc-handoff` (shell.css:15389-15470 at 3f8b2e0b2): a rule each side of a centred body no
/// wider than 46ch, 12 from each rule (`--lc-space-5`, tokens.css:577), 6 above and below (`--lc-space-3`, :575). The
/// title is muted at the body's own 13.5, with the runtime's name in primary between "In " and "'s terminal", after
/// a 12 code glyph (a 12 clock in the background); the note is muted at 13 (`--lc-text-description`), 4 under it
/// (`--lc-space-2`, :574). "Back in Locust" has no glyph and no note.
pub(super) fn view_with(seam: &TerminalSeam, background: bool, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let muted = l.c("text-muted");
    let inherited = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let said = |words: String, ink: Color| text(words).font(inherited).color(ink);
    let (label, title, note) = match seam {
        TerminalSeam::Back => ("Back in Locust".to_owned(), row().child(said("Back in Locust".into(), muted)), None),
        TerminalSeam::Into(runtime) if background => {
            let (title, note) = background_words(runtime);
            let words = row().gap(l.t.px("space-3")).center_y()
                .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOCK, 12.0, Some(muted)))
                .child(said(title.clone(), muted));
            (title, words, Some(note))
        }
        TerminalSeam::Into(runtime) => {
            let name = locust_core::inspector::runtime_display_name(runtime);
            let (label, note) = words(seam);
            let words = row().gap(l.t.px("space-3")).center_y()
                .child(crate::look::controls::glyph(&l, &crate::look::icons::CODE, 12.0, Some(muted)))
                // One line of words, "In " and "'s terminal" muted and the name primary (`.lc-handoff__to`).
                .child(rune::rich(label.clone(), vec![rune::Span::new(3, 3 + name.len()).color(l.c("text-primary"))]).font(inherited).color(muted));
            (label, words, note)
        }
    };
    // `max-width: 46ch` of the body's own text: 46 widths of its "0".
    let widest = 46.0 * rune::text::advance("0", type_::BODY_INHERITED);
    let mut body = col().key("terminal-seam-body").center().gap(l.t.px("space-2")).max_w(widest).shrink().child(title);
    if let Some(note) = note {
        body = body.child(text(note).font(type_::BODY).color(muted).wrap().align(rune::Align::Center));
    }
    let rule = || el().grow(1.0).h(1.0).fill(l.c("border-hairline"));
    row()
        .w_full()
        .gap(l.t.px("space-5"))
        .my(l.t.px("space-3"))
        .center_y()
        .role("separator")
        .label(label)
        .child(rule())
        .child(body)
        .child(rule())
}

#[cfg(test)]
#[path = "terminal_divider_port_tests.rs"]
mod terminal_divider_port_tests;

//! Settings › General › Help (Electron `Screens.tsx`, the `Help` section, 0.593): where a person reaches Locust's makers
//! -- one private address, the public bug page, and what each carries. Words for words Electron's; the address is
//! `report_problem::SUPPORT_ADDRESS` (shared/support.ts). What it names is in Report a problem above: Send feedback opens
//! the GitHub issue, Email fills the address in, Save as a file keeps a long conversation (`feedback_dialog`).

use super::*;
use locust_core::report_problem::SUPPORT_ADDRESS;

pub(crate) const HEADING: &str = "Help";
const LEDE: &str = "Stuck, or something looks wrong? Two ways to reach the people who make Locust.";

/// The receipt's terms and what each says (`<dl className="lc-receipt">`); the address is drawn in the code face.
pub(crate) const RECEIPT: &[(&str, &str)] = &[
    ("Email", SUPPORT_ADDRESS),
    ("Who reads it", "Only Locust\u{2019}s makers. Send feedback above fills the email in: what you wrote, your Locust version and system, and a conversation only if you include it."),
    ("Bug reports", "Send feedback above also opens a GitHub issue, filled in the same way. Issues are public and need a GitHub account."),
    ("Long reports", "An email cuts off a long conversation. Save as a file keeps all of it; attach the file to the email or the issue."),
];

pub(crate) fn section(_s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    use crate::settings_panel::components::{setting_lede, settings_box};

    // shell.css:2826–2851 and 9514–9516. Settings' more specific rule keeps
    // the 13px UI face (13161–13167) and the later receipt rule sets its weight and ink.
    let term_face = rune::TextStyle { weight: 600.0, ..type_::BODY };
    let label_width = RECEIPT.iter().map(|(term, _)| rune::text::advance(term, term_face))
        .fold(0.0, f32::max);
    let value_width = 60.0 * rune::text::advance("0", type_::BODY);
    let secondary = l.c("text-secondary");
    let receipt = col().w_full().key("settings-help-receipt").gap(l.t.px("space-3"))
        .mt(type_::BODY.size).children(RECEIPT.iter().map(|&(term, said)| {
            let face = if term == "Email" { type_::BODY.mono() } else { type_::BODY };
            row().key(format!("help-receipt-{term}")).w_full().gap(l.t.px("space-6"))
                .child(text(term).font(term_face).color(secondary).w(label_width))
                .child(text(said).font(face).color(secondary).max_w(value_width)
                    .grow(1.0).shrink().min_w(0.0).wrap_anywhere())
        }));
    settings_box(&l, "settings-help", col().w_full()
        .child(text(HEADING).key("settings-help-title").role("heading").level(2)
            .font(type_::TITLE.lh(type_::BODY.line_height)).color(p.text).mb(4.0))
        .child(setting_lede(&l, "settings-help-lede", LEDE))
        .child(receipt))
}

#[cfg(test)]
#[path = "help_section_tests.rs"]
mod tests;

//! A stopped run's receipt (Electron `CancellationCard.tsx`): what reported finishing, what was open when it stopped,
//! what of the plan never started, and the one thing a stop cannot promise. Standing, not amber: it reports a run that
//! already stopped and asks for nothing. Only a Stop pressed in this window reads "You stopped this run"; the title ends
//! with the time of the turn's last event when the record has one (CancellationCard.tsx `stoppedAt`).

use super::*;
use locust_core::cancellation::{self, Summary};

pub(super) fn card(summary: &Summary, by_person: bool, stopped_at: Option<&str>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let opencode = summary.tools_reported_when_done;
    let activity = !summary.settled.is_empty() || !summary.interrupted.is_empty();
    let who = if by_person { "You stopped this run" } else { "This run was stopped" };
    let title = match stopped_at {
        Some(at) => format!("{who} at {at}"),
        None => who.to_owned(),
    };
    // shell.css .lc-card.is-standing uses only a left rule. The head, receipt and foot
    // keep their own insets instead of padding the whole card an equal amount.
    let outer = l.t.px("space-4");
    let inset = l.t.px("space-5");
    // The tags and facts inherit body's 1.55 unitless line height (shell.css:24–31; tokens.css:570).
    let caption = type_::BODY;
    let description = caption.size;
    let title_style = l.ty.control.lh(l.ty.control.size * type_::LEADING);
    let tag_style = type_::STOPPED_STATUS_TAG;
    let dot_y = tag_style.line_height * 0.55 - 3.0;
    let secondary = l.c("text-secondary");
    let muted = l.c("text-muted");
    let amber = l.c("amber-text");
    let mut out = col()
        .w_full()
        .pl(2.0 + outer)
        .key("stopped-card")
        .child(row().w(2.0).pin(Some(0.0), Some(0.0), None, Some(0.0))
            .fill(l.c("border-card")).key("stopped-rule"))
        .child(
            row().key("stopped-head").w_full().gap(inset).px(inset).py(outer).center_y()
                .child(text(title).key("stopped-title").font(title_style).color(amber).grow(1.0).shrink().wrap())
                // shell.css:26169–26175 paints the dot at x=3px, y=55% of the badge, with 12px before the words.
                .child(row().pl(12.0).key("stopped-tag")
                    .child(row().size(6.0, 6.0).radius(crate::look::shape::CANCELLATION_CARD_CARD_STOPPED_DOT).absolute(0.0, dot_y)
                        .fill(amber).key("stopped-dot").a11y_hidden())
                    .child(text("Stopped").font(tag_style).color(amber))),
        );
    if summary.in_codex_cloud {
        out = out.child(text(cancellation::IN_CODEX_CLOUD).font(caption).color(secondary).wrap().px(inset).pb(inset));
    } else if cancellation::stopped_before_any_tool(summary) && !opencode {
        out = out.child(text(cancellation::BEFORE_ANY_TOOL).font(caption).color(secondary).wrap().px(inset).pb(inset));
    } else {
        let mut labels = vec!["Finished", "Cut off"];
        if summary.plan.is_some() {
            labels.push("Plan");
        } else if summary.never_started > 0 {
            labels.push("Never started");
        }
        let label = type_::FACT_LABEL.lh(type_::FACT_LABEL.size * type_::LEADING);
        let label_width = labels.into_iter()
            .map(|label_text| rune::text::advance(label_text, label))
            .fold(0.0, f32::max);
        // .lc-receipt: one shared max-content label column, then the 60ch-limited value column.
        let value_cap = crate::look::controls::ch_width(caption,60.0);
        let line = |words: &str, body: El| {
            row().key(format!("stopped-fact-{words}")).w_full().gap(l.t.px("space-6"))
                // A one-line label starts the value's row, but does not occupy
                // the height of all its commands and notes (shell.css:2838–2849).
                .child(text(words.to_owned()).font(label).color(secondary).w(label_width).pt(2.0).self_start())
                .child(body.grow(1.0).shrink().max_w(value_cap))
        };
        let list = |names: &[String], colour| {
            // .lc-cancel__list leaves Chromium's outside disc in the li's mono
            // face. It draws a circle on the first baseline, not a prose glyph.
            let font = caption.mono();
            let [d, lift] = type_::STOPPED_LIST_BULLET;
            let baseline = rune::text::ink("H", font).map_or(font.line_px() * 0.78, |i| i.bounds[1] + i.bounds[3]);
            let top = (baseline - lift - d).max(0.0);
            names.iter().fold(col().gap(2.0), |c, n| {
                let marker = el().key("stopped-list-disc").size(d, d).radius(crate::look::shape::disc_radius(d))
                    .fill(colour).absolute(0.0, top).a11y_hidden();
                c.child(row().pl(l.t.px("space-6"))
                    .child(marker)
                    .child(text(n.clone()).font(font).color(colour).wrap_anywhere().shrink().grow(1.0)))
            })
        };
        // .lc-receipt leaves Chromium's default dl block margins intact: 1em at its own 13px.
        let mut facts = col().key("stopped-facts").w_full().px(inset).pb(inset).mt(description).mb(description).gap(l.t.px("space-3"));
        if let Some(plan) = cancellation::plan_line(summary) {
            facts = facts.child(line("Plan", text(plan).font(caption).color(secondary).wrap_anywhere()));
        }
        let finished = if summary.settled.is_empty() {
            text(cancellation::NOTHING_FINISHED).font(caption).color(secondary).wrap_anywhere()
        } else {
            list(&summary.settled, secondary)
        };
        facts = facts.child(line("Finished", finished));
        let cut = if summary.interrupted.is_empty() {
            text(if opencode { cancellation::UNREPORTED_COMMAND } else { cancellation::NONE_OPEN })
                .font(caption).color(if opencode { amber } else { secondary }).wrap_anywhere()
        } else {
            let note = |words| text(words).font(caption).color(muted).pretty_lines().mt(l.t.px("space-3"));
            let mut c = col().child(list(&summary.interrupted, amber)).child(note(cancellation::UNKNOWN_EFFECT));
            if opencode {
                c = c.child(note(cancellation::UNREPORTED_COMMAND));
            }
            c
        };
        facts = facts.child(line("Cut off", cut));
        if summary.plan.is_none() && summary.never_started > 0 {
            let n = summary.never_started;
            facts = facts.child(line("Never started", text(format!("{n} planned step{}", if n == 1 { "" } else { "s" }))
                .font(caption).color(secondary).wrap_anywhere()));
        }
        out = out.child(facts);
    }
    if activity {
        // CancellationCard.tsx:160–188, shell.css:15317–15323: the
        // paragraph has side and bottom padding, not the measured words.
        let note = |key, words, colour| col().key(key).w_full().px(inset).pb(inset)
            .child(text(words).font(caption).color(colour).pretty_lines());
        out = out.child(note("stopped-record-note", cancellation::IN_THE_RECORD, muted));
        if !opencode {
            out = out.child(note("stopped-command-warning", cancellation::MAY_STILL_FINISH, amber));
        }
    }
    out
}

#[cfg(test)]
#[path = "stop_card_words_tests.rs"]
mod stop_card_words_tests;

#[cfg(test)]
#[path = "stopped_card_tests.rs"]
mod stopped_card_tests;

#[cfg(test)]
#[path = "cancellation_card_port_tests.rs"]
mod cancellation_card_port_tests;

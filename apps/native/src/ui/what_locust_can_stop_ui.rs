//! Settings > AI agents, "What Locust can stop" (WhatLocustCanStop.tsx, 0.617): the lede, then one folded row per AI
//! agent, named, with how much a card can stop (green only where each action can), opening to what it asks first,
//! what it does without asking, and who keeps an Always. The sentences are core's `what_locust_can_stop`, read off
//! this engine's own run code.
use super::*;
use crate::look::controls::{Look, agent_mark};
use crate::settings_panel::components::{setting_lede, settings_box};
use locust_core::what_locust_can_stop::{StopReach, StopRow, WHAT_LOCUST_CAN_STOP, WHAT_LOCUST_CAN_STOP_LEDE};

pub(super) const HEADING: &str = "What Locust can stop";

fn open_key(runtime: &str) -> String {
    format!("stops/{runtime}")
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    // Screens.tsx:2721–2727 mounts the list inside a later Settings section, not
    // as the first page section. shell.css:25606–25623 boxes the outer section;
    // :12945–12952,25775–25779 keep the inner list transparent and unboxed.
    let list = col().w_full().key("stop-rules-card").children(
        WHAT_LOCUST_CAN_STOP.iter()
            // The on-device runtime is described in Native's runtime document; Electron's
            // shared/what-locust-can-stop.ts:50–114 lists no Apple row in this Settings section.
            .filter(|r| r.runtime != "apple")
            .enumerate()
            .map(|(i, r)| details(s, &l, r, i == 0)),
    );
    // shell.css:25714–25719 on this heading; the lede's 10px bottom margin
    // (:25738–25739) takes precedence over the list's collapsed 4px top margin.
    let heading = rune::TextStyle {
        size: type_::SETTINGS_BOX_HEADING_PX, weight: 600.0, tracking: 0.0,
        line_height: type_::SETTINGS_BOX_HEADING_PX * type_::LEADING, ..l.ty.body
    };
    settings_box(&l, "what-locust-can-stop", col().w_full()
        .child(text(HEADING).role("heading").level(2).font(heading)
            .color(l.c("text-primary")).mb(4.0).key("stop-rules-heading"))
        .child(setting_lede(&l, "stop-rules-lede", WHAT_LOCUST_CAN_STOP_LEDE).pretty_lines().mb(10.0))
        .child(list))
}

fn details(s: &State, l: &Look, r: &StopRow, first: bool) -> El {
    let key = open_key(r.runtime);
    let open = s.activity_open.get(&key).copied().unwrap_or(false);
    let green = r.reach == StopReach::EachAction;
    let name = locust_core::carry_on::display_name(r.runtime);
    let ink = l.c(if green { "green-text" } else { "text-muted" });
    // The late badge-system rule replaces the old outlined mono pills in all panes (shell.css:26142–26175).
    let tag_style = crate::look::controls::status_tag_style();
    let tag = row().gap(l.t.px("space-3")).center_y().key(format!("{key}/reach"))
        .child(el().size(6.0, 6.0).radius(crate::look::shape::WHAT_LOCUST_CAN_STOP_UI_DETAILS_STOPS).mt(tag_style.line_px() * 0.1).fill(ink).a11y_hidden().key(format!("{key}/dot")))
        .child(text(r.reach.label()).key(format!("stops-{}-reach", r.runtime))
            .font(tag_style).color(ink));

    // shell.css:12515–12518: pointer hover and keyboard focus both take the
    // same tint, but pointer motion does not move focus to this summary.
    let head = row()
        .w_full()
        .gap(l.t.px("space-3"))
        .py(l.t.px("space-4"))
        .px(l.t.px("space-5"))
        .center_y()
        .key(format!("stops-{}", r.runtime))
        .role("button")
        .label(format!("{name}: {}", r.reach.label()))
        .expanded(open)
        .focusable(true)
        .hover_group_focus()
        .child(summary_focus_ring())
        .hover(l.c("hover-surface"))
        .cursor(rune::Cursor::Pointer)
        .children(agent_mark(l, r.runtime, 14.0, l.c("text-primary")).map(|m| m.mr(0.42 * l.t.px("text-body")).key(format!("{key}/mark"))))
        .child(text(name).font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING))
            .color(l.c("text-primary")).grow(1.0).shrink().key(format!("{key}/name")))
        .child(tag)
        .on_press(move |s: &mut State| {
            let now = s.activity_open.get(&key).copied().unwrap_or(false);
            s.activity_open.insert(key.clone(), !now);
        });
    let mut entry = col().w_full().key(format!("stop-rules-row-{}", r.runtime)).child(head);
    if !first {
        entry = entry.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card")).border_layout();
    }
    if open {
        entry = entry.child(facts(l, r));
    }
    entry
}

// <summary> keeps Chromium's native outline (shell.css:12515–12518 only
// changes the wash). In the Electron 44.7 capture both themes have a two-
// pixel amber band straddling the edge, backed by one white pixel outside.
fn summary_focus_ring() -> El {
    let stretch = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(crate::look::shape::STOP_SUMMARY_FOCUS_CORNER)
        .a11y_hidden();
    stretch().key("stop-summary-focus-outer")
        .focus_ring(1.0, 1.0, Color::WHITE)
        .child(stretch().key("stop-summary-focus-inner")
            .focus_ring(2.0, -1.0, rune::color::hex("#e59700").expect("captured Chromium focus amber")))
}

fn facts(l: &Look, r: &StopRow) -> El {
    // shell.css:12527–12547: a max-content label column, then the value column.
    let style = l.ty.mono.lh(l.t.px("text-mono-caption") * type_::LEADING);
    let width = rune::text::advance("Without asking", style);
    let value_size = l.t.px("text-description");
    let term = |label: &'static str, said: &'static str| {
        row().w_full().gap(l.t.px("space-5"))
            .child(text(label).font(style).color(l.c("text-muted")).w(width))
            .child(col().grow(1.0).shrink().child(
                text(said).font(l.ty.body.lh(value_size * 1.5)).color(l.c("text-secondary")).pretty_lines(),
            ))
    };
    let mut body = col()
        .w_full()
        .gap(l.t.px("space-2"))
        .pl(l.t.px("space-5") + 14.0 + l.t.px("space-3"))
        .pr(l.t.px("space-5"))
        .pb(l.t.px("space-4"))
        .key(format!("stops-{}-open", r.runtime))
        .child(term("Asks first", r.asks))
        .child(term("Without asking", r.without));
    if let Some(always) = r.always {
        body = body.child(term("Always", always));
    }
    body
}

#[cfg(test)]
#[path = "what_locust_can_stop_ui_tests.rs"]
mod tests;

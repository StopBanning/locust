//! Settings > AI agents, "What Locust can stop" (WhatLocustCanStop.tsx, 0.617): the lede, then one folded row per AI
//! agent, named, with how much a card can stop (green only where each action can), opening to what it asks first,
//! what it does without asking, and who keeps an Always. The sentences are core's `what_locust_can_stop`, read off
//! this engine's own run code.
use super::*;
use crate::look::controls::{Look, agent_mark};
use locust_core::what_locust_can_stop::{StopReach, StopRow, WHAT_LOCUST_CAN_STOP, WHAT_LOCUST_CAN_STOP_LEDE};

pub(super) const HEADING: &str = "What Locust can stop";

fn open_key(runtime: &str) -> String {
    format!("stops/{runtime}")
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    let lede_style = rune::TextStyle::new(12.0, 400.0).lh(12.0 * 1.42);
    let lede_measure = 58.0 * rune::text::advance("0", lede_style);

    // Screens.tsx:2721–2727 is not the first section. Its settingcard is transparent and frameless
    // inside the Settings pane (shell.css:12945–12952,25774–25779), not the standalone raised card.
    // The card’s 4px top margin collapses against the lede’s 10px bottom margin.
    let mut list = col().w_full().gap(0.0).key("stop-rules-card");
    for (i, r) in WHAT_LOCUST_CAN_STOP.iter().enumerate() {
        list = list.child(details(s, &l, r, i == 0));
    }
    // shell.css:25606–25623 (section), 25714–25719,25730–25740 (heading and lede).
    col()
        .w_full()
        .max_w(680.0)
        .py(14.0)
        .px(16.0)
        .radius(12.0)
        .fill(l.c("text-primary").alpha(0.035))
        .box_shadow(rune::Shadow { spread: 0.5, color: l.c("text-primary").alpha(0.07), inset: true, ..Default::default() })
        .key("what-locust-can-stop")
        .child(text(HEADING).role("heading").level(2).font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-primary")).mb(4.0))
        .child(text(WHAT_LOCUST_CAN_STOP_LEDE).font(lede_style).color(l.c("text-secondary"))
            .max_w(lede_measure).wrap().mb(10.0).key("stop-rules-lede"))
        .child(list)
}

fn details(s: &State, l: &Look, r: &StopRow, first: bool) -> El {
    let key = open_key(r.runtime);
    let open = s.activity_open.get(&key).copied().unwrap_or(false);
    let green = r.reach == StopReach::EachAction;
    let name = locust_core::carry_on::display_name(r.runtime);
    let ink = l.c(if green { "green-text" } else { "text-muted" });
    // The late badge-system rule replaces the old outlined mono pills in all panes (shell.css:26142–26175).
    let tag = row().gap(l.t.px("space-3")).center_y().key(format!("{key}/reach"))
        .child(el().size(6.0, 6.0).radius(3.0).mt(1.86).fill(ink).a11y_hidden().key(format!("{key}/dot")))
        .child(text(r.reach.label()).key(format!("stops-{}-reach", r.runtime))
            .font(rune::TextStyle::new(12.0, 500.0).lh(12.0 * type_::LEADING)).color(ink));

    // shell.css:12498–12525,419–421. Keyboard focus and pointer hover both take the hover tint.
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
        .focus_highlight(l.c("hover-surface"))
        .cursor(rune::Cursor::Pointer)
        .children(agent_mark(l, r.runtime, 14.0, l.c("text-primary")).map(|m| m.mr(0.42 * l.t.px("text-body")).key(format!("{key}/mark"))))
        .child(text(name).font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING))
            .color(l.c("text-primary")).grow(1.0).shrink().key(format!("{key}/name")))
        .child(tag)
        .on_press(move |s: &mut State| {
            let now = s.activity_open.get(&key).copied().unwrap_or(false);
            s.activity_open.insert(key.clone(), !now);
        });
    let mut entry = col().w_full().child(head);
    if !first {
        entry = entry.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card")).border_layout();
    }
    if open {
        entry = entry.child(facts(l, r));
    }
    entry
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
                text(said).font(l.ty.body.lh(value_size * 1.5)).color(l.c("text-secondary")).wrap(),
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

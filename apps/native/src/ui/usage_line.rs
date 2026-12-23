//! Usage on Home (Electron `UsageLine.tsx`, 0.714): one line, the last 30 days' turns, tokens and money, a bar a day,
//! and Details, which opens the usage dialog. Drawn only once there is something to count, so a new person's Home is
//! unchanged. The ledgers are read off the window's thread when Home opens.

use super::*;
use locust_core::usage::{UsageRange, UsageSummary, day_label, plural, spark_bars, usage_line_facts, usage_summary};

const OPEN_TITLE: &str = "Every agent and model: limits, activity and what each used";

/// Read the last 30 days, once per opening of Home.
pub(super) fn request(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    if s.usage_line_job.is_pending() {
        return;
    }
    s.usage_line_job.request(store, |store| {
        locust_core::usage_ledger::usage_turns_with_carried(&store).ok().map(|turns| usage_summary(&turns, UsageRange::Days30, chrono::Local::now()))
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(summary) = s.usage_line_job.take() else { return false };
    s.usage_line = summary;
    true
}

pub(super) fn line(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let summary: &UsageSummary = s.usage_line.as_ref().filter(|u| u.turns > 0)?;
    let tall = 14.0_f32;
    let facts = usage_line_facts(summary);
    let mut spark = row().gap(1.5).h(tall).items_end().key("usage-line-spark").a11y_hidden();
    for bar in spark_bars(&summary.days, &summary.today) {
        let h = if bar.turns == 0 { 1.5 } else { (bar.height as f32 * tall).max(2.0) };
        let colour = if bar.today { l.c("text-primary") } else if bar.turns == 0 { l.c("border-hairline") } else { l.c("text-muted") };
        let title = format!("{}: {}", day_label(&bar.date), plural(bar.turns, "turn"));
        spark = spark.child(el().w(3.0).h(h).radius(crate::look::shape::USAGE_LINE_LINE_SPARK).fill(colour)
            .key(format!("usage-line-day-{}", bar.date)).label(title.clone()).help(title));
    }
    Some(
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .key("usage-line")
            .child(text("Usage").font(l.ty.control).color(l.c("text-primary")))
            .child(text("last 30 days").font(l.ty.body).color(l.c("text-muted")))
            .child(rune::spacer())
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .key("usage-line-open")
                    .role("button")
                    .label(format!("{facts} Details"))
                    .description(OPEN_TITLE)
                    .help(format!("{facts} in the last 30 days. {OPEN_TITLE}"))
                    .focusable(true)
                    .child(text(facts).font(l.ty.body).color(l.c("text-secondary")))
                    .child(spark)
                    .child(text("Details").font(l.ty.body).color(l.c("text-primary")))
                    .child(crate::look::controls::glyph(l, &crate::look::icons::CHEVRON_RIGHT, 12.0, Some(l.c("text-muted"))))
                    .on_press(crate::usage_panel::open),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};
    use locust_core::usage::UsageTurn;
    use rune::{Env, Runtime, accesskit::{Action, Role}};

    fn drawn(dark: bool) -> Runtime<State> {
        let now = Local.with_ymd_and_hms(2026, 10, 9, 18, 0, 0).single().unwrap();
        let turn = UsageTurn {
            conversation: "usage-fixture".into(), at: now.to_rfc3339(), runtime: "claude".into(),
            model: "claude-opus-4-6".into(), input_tokens: Some(5_000), output_tokens: Some(500),
            cache_read_tokens: None, cache_write_tokens: None, usd: None, premium_requests: None, plan: false,
        };
        let mut state = State::default();
        state.usage_line = Some(usage_summary(&[turn], UsageRange::Days30, now));
        let mut rt = Runtime::new(state, |s, cx| col().w_full().children(line(s, &crate::look::controls::Look::new(cx.system_dark()))),
            (1215., 800.), Env::new(dark, 1.));
        rt.frame(0.);
        rt
    }

    // case: UsageLine.tsx:60,69–76: the facts and Details name the button; the explanation is its title.
    #[test]
    fn usage_details_names_the_facts_and_opens_from_its_focusable_button() {
        for dark in [true, false] {
            let mut rt = drawn(dark);
            let tree = rt.accessibility_tree();
            let button = tree.nodes.iter().find_map(|(_, n)| (n.author_id() == Some("usage-line-open")).then_some(n)).unwrap();
            assert_eq!(button.role(), Role::Button);
            assert_eq!(button.label(), Some("1 turn · 5.5k tokens Details"));
            assert_eq!(button.description(), Some("Every agent and model: limits, activity and what each used"));
            // UsageLine.tsx:85: the pointer title retains the period and the facts.
            assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("usage-line-open")).unwrap().help.as_deref(),
                Some("1 turn · 5.5k tokens in the last 30 days. Every agent and model: limits, activity and what each used"));
            assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("usage-line-open") && e.focusable));
            assert!(!rt.state.usage_panel.open);
            assert!(rt.accessibility_action("usage-line-open", Action::Click, None));
            rt.frame(0.);
            assert!(rt.state.usage_panel.open, "Details opens the usage dialog");
            assert_eq!(rt.state.usage_panel.range, UsageRange::Days30);
        }
    }

    // case: UsageLine.tsx:45–55: decorative daily bars stay out of accessibility but have per-day pointer titles.
    #[test]
    fn usage_spark_keeps_daily_titles_without_thirty_accessibility_nodes() {
        for dark in [true, false] {
            let mut rt = drawn(dark);
            let items = rt.elements();
            let bars: Vec<_> = items.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("usage-line-day-"))).collect();
            assert_eq!(bars.len(), 30);
            for (bar, expected) in [
                (bars[0], ("usage-line-day-2026-09-10", "Sep 10: 0 turns")),
                (bars[28], ("usage-line-day-2026-10-08", "Oct 8: 0 turns")),
                (bars[29], ("usage-line-day-2026-10-09", "Oct 9: 1 turn")),
            ] {
                assert_eq!((bar.key.as_deref(), bar.help.as_deref()), (Some(expected.0), Some(expected.1)));
            }
            let tree = rt.accessibility_tree();
            assert!(tree.nodes.iter().all(|(_, n)| {
                !n.author_id().is_some_and(|k| k == "usage-line-spark" || k.starts_with("usage-line-day-"))
                    && !n.label().is_some_and(|l| l.starts_with("Oct 9:"))
            }));
            let [x, y, w, h] = bars[29].rect;
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.frame(0.);
            rt.frame(1.);
            assert_eq!(rt.help_tooltip().map(|(title, _)| title), Some("Oct 9: 1 turn"));
        }
    }
}

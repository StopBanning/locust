//! Usage dialog (Area 11).

use super::*;
use crate::context_usage::compact_count;
use crate::usage::{
    self, USAGE_ACTIVITY, USAGE_ADDING, USAGE_COUNTED, USAGE_FOOT_TITLE, USAGE_LIMITS,
    USAGE_LIMITS_EMPTY, USAGE_LIMITS_NOTE, USAGE_MODELS, USAGE_MODELS_NOTE, USAGE_PERCENT_LEFT,
    USAGE_READ_FAIL, USAGE_RESET_SINCE, USAGE_SUBTITLE, USAGE_TITLE, UsageRange, UsageSummary,
    cached_text, paid_by, parse_plan_windows, range_phrase, share_of, spent_sentence,
    streak_text, total_tokens, usage_line_facts, usage_summary,
};
use crate::usage_ledger;
use locust_core::usage_words::{UsageWindow, usage_read_line, usage_windows_of};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub range: UsageRange,
    pub summary: Option<Result<UsageSummary, String>>,
    readings: Vec<(String, String)>,
    pub loading: bool,
}

fn button(label: impl Into<String>, p: &Palette) -> El {
    text(label.into())
        .font(type_::LABEL)
        .color(p.secondary)
        .padding(7.0)
}

fn active(label: impl Into<String>, p: &Palette, on: bool) -> El {
    text(label.into())
        .font(type_::LABEL)
        .color(if on { p.text } else { p.secondary })
        .padding(7.0)
        .fill(if on { p.selected } else { p.field })
        .radius(crate::look::shape::USAGE_PANEL_ACTIVE_CORNER)
}

pub(super) fn open(s: &mut State) {
    s.usage_panel.open = true;
    s.usage_panel.range = UsageRange::from_str("30d").unwrap_or(UsageRange::Days30);
    crate::agent_accounts_card::reload(s);
    refresh(s);
}

fn refresh(s: &mut State) {
    s.usage_panel.loading = true;
    let range = s.usage_panel.range;
    match &s.data {
        None => {
            s.usage_panel.summary = Some(Err(USAGE_READ_FAIL.into()));
            s.usage_panel.loading = false;
        }
        Some(store) => match usage_ledger::usage_turns_with_carried(store) {
            Ok(turns) => {
                let summary = usage_summary(&turns, range, chrono::Local::now());
                // The receipts' readings, then the model catalog's over them (App.tsx `adoptCatalogUsage`): Antigravity's
                // `/usage`, read beside its models (a late one too), is shown here though no turn reported it.
                let mut readings = usage_ledger::usage_windows(store);
                readings.extend(locust_core::models::catalog_usage_windows());
                let now = chrono::Utc::now();
                let mut readings: Vec<_> = readings.into_iter()
                    .filter(|(key, said)| {
                        if account_meter_runtime(key) {
                            !usage_windows_of(said, now).is_empty()
                        } else {
                            !parse_plan_windows(said, now).is_empty()
                        }
                    })
                    .collect();
                readings.sort_by(|a, b| a.0.cmp(&b.0));
                s.usage_panel.readings = readings;
                s.usage_panel.summary = Some(Ok(summary));
                s.usage_panel.loading = false;
            }
            Err(e) => {
                s.usage_panel.summary = Some(Err(e));
                s.usage_panel.loading = false;
            }
        },
    }
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let mut body = col().w_full().gap(10.0).padding(16.0);
    body = body
        .child(
            text(USAGE_TITLE.to_owned())
                .font(type_::TITLE)
                .color(p.text),
        )
        .child(
            text(USAGE_SUBTITLE.to_owned())
                .font(type_::LABEL)
                .color(p.muted),
        )
        .child(
            row()
                .gap(6.0)
                .child(
                    active(
                        UsageRange::Days7.name(),
                        p,
                        s.usage_panel.range == UsageRange::Days7,
                    )
                    .on_press(|s: &mut State| {
                        s.usage_panel.range = UsageRange::Days7;
                        refresh(s);
                    }),
                )
                .child(
                    active(
                        UsageRange::Days30.name(),
                        p,
                        s.usage_panel.range == UsageRange::Days30,
                    )
                    .on_press(|s: &mut State| {
                        s.usage_panel.range = UsageRange::Days30;
                        refresh(s);
                    }),
                )
                .child(
                    active(
                        UsageRange::All.name(),
                        p,
                        s.usage_panel.range == UsageRange::All,
                    )
                    .on_press(|s: &mut State| {
                        s.usage_panel.range = UsageRange::All;
                        refresh(s);
                    }),
                ),
        );

    if s.usage_panel.loading {
        body = body.child(
            text(USAGE_ADDING.to_owned())
                .font(type_::LABEL)
                .color(p.muted),
        );
    } else {
        match &s.usage_panel.summary {
            Some(Err(e)) => {
                body = body.child(text(e.clone()).font(type_::LABEL).color(p.red).wrap());
            }
            Some(Ok(summary)) => {
                body = body
                    .child(
                        text(USAGE_ACTIVITY.to_owned())
                            .font(type_::TITLE)
                            .color(p.text),
                    )
                    .child(
                        text(range_phrase(summary.range))
                            .font(type_::LABEL)
                            .color(p.muted),
                    )
                    .child(stat_row("Turns", &usage::number(summary.turns as f64), p))
                    .child(stat_row(
                        "Conversations",
                        &usage::number(summary.conversations as f64),
                        p,
                    ))
                    .child(stat_row(
                        "Active days",
                        &format!("{} of {}", summary.active_days, summary.range_days),
                        p,
                    ))
                    .child(stat_row(
                        "Busiest day",
                        &summary
                            .busiest
                            .as_ref()
                            .map(|d| {
                                format!(
                                    "{} · {}",
                                    usage::day_label(&d.date),
                                    usage::plural(d.turns, "turn")
                                )
                            })
                            .unwrap_or_else(|| "none".into()),
                        p,
                    ))
                    .child(stat_row(
                        "Current streak",
                        &streak_text(summary.streak_current),
                        p,
                    ))
                    .child(stat_row(
                        "Longest streak",
                        &streak_text(summary.streak_longest),
                        p,
                    ))
                    .child(stat_row(
                        "Tokens",
                        &{
                            let n = total_tokens(&summary.tokens);
                            if n == 0 {
                                "none reported".into()
                            } else {
                                compact_count(n)
                            }
                        },
                        p,
                    ));
                body = body.child(stat_row(
                    "From the cache",
                    &usage::cached_percent(&summary.tokens)
                        .map(|n| format!("{n}%"))
                        .unwrap_or_else(|| "—".into()),
                    p,
                ));
                body = body.child(heatmap(summary, p));
                let _ = summary.range.as_str();

                body = body
                    .child(
                        text(USAGE_LIMITS.to_owned())
                            .font(type_::TITLE)
                            .color(p.text),
                    )
                    .child(
                        text(USAGE_LIMITS_NOTE.to_owned())
                            .font(type_::LABEL)
                            .color(p.muted),
                    );
                if s.usage_panel.readings.is_empty() {
                    body = body.child(
                        text(USAGE_LIMITS_EMPTY.to_owned())
                            .font(type_::LABEL)
                            .color(p.secondary)
                            .wrap(),
                    );
                } else {
                    let now = chrono::Utc::now();
                    for (account, said) in &s.usage_panel.readings {
                        if account_meter_runtime(account) {
                            body = body.child(plan_limit(s, p, account, said, now));
                        } else {
                            // Leave the other runtime presentations alone, including multi-model catalog readings.
                            body = body.child(text(account.clone()).font(type_::LABEL).color(p.text));
                            for window in parse_plan_windows(said, now) {
                                let line = if window.expired {
                                    format!("{} · {USAGE_RESET_SINCE}", window.name)
                                } else {
                                    format!("{} · {}{USAGE_PERCENT_LEFT}", window.name, window.percent_left)
                                };
                                body = body.child(text(line).font(type_::LABEL).color(p.secondary));
                            }
                        }
                    }
                }

                body = body
                    .child(
                        text(USAGE_MODELS.to_owned())
                            .font(type_::TITLE)
                            .color(p.text),
                    )
                    .child(
                        text(USAGE_MODELS_NOTE.to_owned())
                            .font(type_::LABEL)
                            .color(p.muted),
                    );
                if summary.models.is_empty() {
                    body = body.child(
                        text(format!("Nothing ran in {}.", range_phrase(summary.range)))
                            .font(type_::LABEL)
                            .color(p.secondary),
                    );
                } else {
                    body = body.child(
                        text(
                            "Model · Share of turns · Turns · Tokens · Cached · Paid by".to_owned(),
                        )
                        .font(type_::LABEL)
                        .color(p.muted),
                    );
                    for model in &summary.models {
                        let line = format!(
                            "{} · {}% · {} · {} · {} · {}",
                            model.model,
                            share_of(model, summary),
                            model.turns,
                            compact_count(total_tokens(&model.tokens)),
                            cached_text(model),
                            paid_by(model),
                        );
                        body = body.child(text(line).font(type_::LABEL).color(p.text).wrap());
                    }
                }

                body = body
                    .child(
                        text(usage_line_facts(summary))
                            .font(type_::LABEL)
                            .color(p.text)
                            .wrap(),
                    )
                    .child(
                        text(spent_sentence(summary))
                            .font(type_::LABEL)
                            .color(p.secondary)
                            .wrap(),
                    )
                    .child(
                        text(USAGE_COUNTED.to_owned())
                            .font(type_::LABEL)
                            .color(p.muted)
                            .wrap(),
                    )
                    .child(
                        text(USAGE_FOOT_TITLE.to_owned())
                            .font(type_::LABEL)
                            .color(p.muted)
                            .wrap(),
                    );
            }
            None => {}
        }
    }

    body = body.child(button("Close", p).on_press(|s: &mut State| s.usage_panel.open = false));

    col()
        .key("usage-dialog")
        .w(640.0)
        .h(720.0)
        .radius(crate::look::shape::USAGE_PANEL_USAGE_DIALOG)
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

fn account_meter_runtime(key: &str) -> bool {
    matches!(key.split(':').next(), Some("claude" | "codex"))
}

/// UsageDialog.tsx's Limits section. The account key stays separate from the display name; it never identifies a
/// different account's readings. A meter shows used quota, while the number beside it says what is left.
fn plan_limit(s: &State, p: &Palette, key: &str, reading: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    let (runtime, account) = key.split_once(':').map_or((key, None), |(runtime, account)| (runtime, Some(account)));
    let runtime_name = locust_core::inspector::runtime_display_name(runtime);
    let label = account.map_or_else(|| runtime_name.to_owned(), |id| {
        let name = s.agent_accounts.accounts.iter().find(|a| a.id == id && a.agent.as_str() == runtime)
            .map_or("Removed account", |account| account.name.as_str());
        format!("{runtime_name} · {name}")
    });
    let l = crate::look::controls::Look::new(p.dark);
    let head = row().gap(6.0).center_y()
        .children(crate::look::controls::agent_mark(&l, runtime, 15.0, l.c("text-secondary")))
        .child(text(label).font(type_::LABEL).color(p.text));
    col().gap(6.0).w_full().key(format!("usage-limit-{key}"))
        .child(head)
        .children(usage_windows_of(reading, now).into_iter().map(|window| plan_meter(&l, key, window)))
        .children(usage_read_line(reading, now).map(|said| text(said).font(type_::LABEL).color(p.muted).wrap()))
}

fn plan_meter(l: &crate::look::controls::Look, account: &str, window: UsageWindow) -> El {
    use locust_core::agent_card::Tone;
    let mut chars = window.name.chars();
    let name: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
    let left = window.remaining.unwrap_or(100 - window.percent);
    let figure = if window.expired { USAGE_RESET_SINCE.to_owned() } else { format!("{left}{USAGE_PERCENT_LEFT}") };
    let key = format!("usage-limit-{account}-{}", window.name);
    let mut line = col().gap(4.0).w_full().child(
        row().w_full().gap(8.0).center_y()
            .child(text(name.clone()).font(l.ty.body).color(l.c("text-primary")).grow(1.0))
            .child(text(figure).font(l.ty.body).color(l.c("text-secondary"))),
    );
    if !window.expired {
        let tone = if window.percent >= 100 { Tone::Spent } else if window.percent >= 80 { Tone::Pressing } else { Tone::Calm };
        let fill = crate::agent_card_ui::bar_colour(l, tone);
        line = line.child(row().h(5.0).w_full().radius(crate::look::shape::USAGE_PANEL_PLAN_METER_CORNER).fill(l.c("border-hairline"))
            .key(&key).role("meter").label(format!("{name} used")).range_value(f64::from(window.percent), 0., 100.)
            .child(el().w_frac(window.percent as f32 / 100.).h(5.0).radius(crate::look::shape::USAGE_PANEL_PLAN_METER_CORNER).fill(fill).key(format!("{key}-fill")).a11y_hidden()));
    }
    line.children(window.resets.map(|at| {
        text(if window.expired { format!("reset {at}") } else { format!("Resets {at}") })
            .font(l.ty.body).color(l.c("text-muted"))
    }))
}

/// UsageDialog.tsx `Heatmap`: twelve weeks of cells, Sunday first, months over the weeks they start in, Mon, Wed and Fri
/// beside the rows, a cell one of five shades by steps of the busiest day, today ringed, the days to come left out
/// (an empty cell), and a Less-to-More key under it.
pub(super) fn heatmap(summary: &usage::UsageSummary, p: &Palette) -> El {
    const CELL: f32 = 11.0;
    const GAP: f32 = 3.0;
    let columns = usage::heat_columns(&summary.heatmap);
    let busiest = summary.heatmap.iter().map(|d| d.turns).max().unwrap_or(0);
    let shade = |level: u8| match level {
        0 => p.hairline,
        1 => p.text.alpha(0.25),
        2 => p.text.alpha(0.45),
        3 => p.text.alpha(0.7),
        _ => p.text,
    };
    let cell = |level: u8| el().size(CELL, CELL).radius(crate::look::shape::USAGE_PANEL_HEATMAP_MONTHS).fill(shade(level));
    let mut months = row().gap(GAP).child(el().w(26.0));
    let mut grid = row().gap(GAP);
    for (index, column) in columns.iter().enumerate() {
        months = months.child(el().w(CELL).child(text(column.month.clone().unwrap_or_default()).font(type_::LABEL).color(p.muted)));
        let mut week = col().gap(GAP).key(format!("heat-week-{index}"));
        for (at, day) in column.days.iter().enumerate() {
            week = week.child(match day {
                None => el().size(CELL, CELL).key(format!("heat-future-{index}-{at}")),
                Some(day) => {
                    let said = if day.turns == 0 { "nothing".to_owned() } else { usage::plural(day.turns, "turn") };
                    let mut c = cell(usage::heat_level(day.turns, busiest)).key(format!("heat-cell-{}", day.date)).label(format!("{}: {said}", usage::day_label(&day.date)));
                    if day.date == summary.today {
                        c = c.child(el().key("heat-today").size(CELL, CELL).radius(crate::look::shape::USAGE_PANEL_HEATMAP_HEAT_TODAY).border(1.5, p.text));
                    }
                    c
                }
            });
        }
        grid = grid.child(week);
    }
    let weekdays = col().gap(GAP).w(26.0).children(["", "Mon", "", "Wed", "", "Fri", ""].into_iter().map(|d| el().h(CELL).child(text(d.to_owned()).font(type_::LABEL).color(p.muted))));
    let mut legend = row().gap(GAP).center_y().child(text("Less".to_owned()).font(type_::LABEL).color(p.muted));
    for level in 0..=4u8 {
        legend = legend.child(cell(level).key(format!("heat-legend-{level}")));
    }
    legend = legend.child(text("More".to_owned()).font(type_::LABEL).color(p.muted));
    col()
        .gap(6.0)
        .key("usage-heatmap")
        .role("img")
        .label(format!("Turns a day over the last twelve weeks; the busiest day had {}.", usage::plural(busiest, "turn")))
        .child(months)
        .child(row().gap(0.0).child(weekdays).child(grid))
        .child(legend)
}

fn stat_row(label: &str, value: &str, p: &Palette) -> El {
    row()
        .w_full()
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(p.secondary)
                .grow(1.0),
        )
        .child(text(value.to_owned()).font(type_::LABEL).color(p.text))
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    let turns = demo_turns();
    let summary = usage_summary(&turns, UsageRange::Days30, chrono::Local::now());
    s.usage_panel = Panel {
        open: true,
        range: UsageRange::Days30,
        summary: Some(Ok(summary)),
        readings: vec![("codex".into(), "5-hour window 40% used · week window 22% left".into())],
        loading: false,
    };
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
fn demo_turns() -> Vec<crate::usage::UsageTurn> {
    use crate::usage::UsageTurn;
    vec![
        UsageTurn {
            at: "2026-11-10T12:00:00.000Z".into(),
            runtime: "codex".into(),
            model: "gpt-5.6-sol".into(),
            conversation: "c1".into(),
            input_tokens: Some(12_000),
            output_tokens: Some(800),
            cache_read_tokens: None,
            cache_write_tokens: None,
            usd: None,
            premium_requests: None,
            plan: true,
        },
        UsageTurn {
            at: "2026-11-09T15:00:00.000Z".into(),
            runtime: "claude".into(),
            model: "opus".into(),
            conversation: "c2".into(),
            input_tokens: Some(4_000),
            output_tokens: Some(1_200),
            cache_read_tokens: Some(2_000),
            cache_write_tokens: Some(100),
            usd: Some(0.37),
            premium_requests: None,
            plan: false,
        },
        UsageTurn {
            at: "2026-11-08T09:00:00.000Z".into(),
            runtime: "opencode".into(),
            model: "deepseek-v4.1-flash-free".into(),
            conversation: "c3".into(),
            input_tokens: Some(900),
            output_tokens: Some(200),
            cache_read_tokens: None,
            cache_write_tokens: None,
            usd: None,
            premium_requests: None,
            plan: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_seeds_activity() {
        let mut s = State::default();
        scene(&mut s);
        assert!(s.usage_panel.open);
        assert_eq!(s.usage_panel.range.as_str(), "30d");
        assert_eq!(UsageRange::from_str("7d"), Some(UsageRange::Days7));
        let summary = s.usage_panel.summary.as_ref().unwrap().as_ref().unwrap();
        assert!(summary.turns >= 1);
        assert!(!usage_line_facts(summary).is_empty());
    }
}

#[cfg(test)]
#[path = "usage_drawn_tests.rs"]
mod usage_drawn_tests;

#[cfg(test)]
#[path = "catalog_usage_shown_tests.rs"]
mod catalog_usage_shown_tests;

#[cfg(test)]
#[path = "usage_limits_window_tests.rs"]
mod usage_limits_window_tests;

#[cfg(test)]
#[path = "usage_meter_tone_tests.rs"]
mod usage_meter_tone_tests;

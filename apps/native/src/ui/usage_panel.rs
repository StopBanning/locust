//! Usage dialog (Area 11).

use super::*;
use crate::context_usage::compact_count;
use crate::usage::{
    self, USAGE_ACTIVITY, USAGE_ADDING, USAGE_COUNTED, USAGE_FOOT_TITLE, USAGE_LIMITS,
    USAGE_LIMITS_EMPTY, USAGE_LIMITS_NOTE, USAGE_MODELS, USAGE_MODELS_NOTE, USAGE_PERCENT_LEFT,
    USAGE_READ_FAIL, USAGE_RESET_SINCE, USAGE_SUBTITLE, USAGE_TITLE, UsageRange, UsageSummary,
    cached_text, paid_by, range_phrase, share_of, spent_sentence,
    streak_text, total_tokens, usage_summary,
};
use crate::usage_ledger;
#[cfg(test)]
use crate::usage::usage_line_facts;
use locust_core::usage_words::{UsageWindow, usage_read_line, usage_windows_of};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub range: UsageRange,
    pub summary: Option<Result<UsageSummary, String>>,
    readings: Vec<(String, String)>,
    late_usage_revision: u64,
    body_width: f32,
    pub loading: bool,
    saved: [Option<UsageSummary>; 3],
    problem: Option<String>,
    read_job: rune::Latest<ReadAnswer>,
}

// Electron's host refusal (main/index.ts:7365–7375), distinct from a rejected bridge call.
const RECORD_UNAVAILABLE: &str = "Usage could not be read from the record on this machine.";

type ReadAnswer = (UsageRange, Result<(UsageSummary, Vec<(String, String)>), String>);

fn slot(range: UsageRange) -> usize {
    match range {
        UsageRange::Days7 => 0,
        UsageRange::Days30 => 1,
        UsageRange::All => 2,
    }
}

pub(super) fn set_waker(s: &State, waker: rune::Waker) {
    s.usage_panel.read_job.set_waker(waker);
}

// UsageDialog.tsx:55–75: mount starts a new 30-day visit. A range change keeps the results
// already received in this visit, and supersedes a read that did not finish.
pub(super) fn open(s: &mut State) {
    let panel = &mut s.usage_panel;
    if panel.open {
        return;
    }
    panel.open = true;
    panel.range = UsageRange::Days30;
    panel.summary = None;
    panel.saved = Default::default();
    panel.problem = None;
    panel.readings.clear();
    crate::agent_accounts_card::reload(s);
    refresh(s);
}

fn refresh(s: &mut State) {
    let panel = &mut s.usage_panel;
    let range = panel.range;
    let Some(store) = s.data.clone() else {
        settle(panel, (range, Err(USAGE_READ_FAIL.into())));
        return;
    };
    panel.loading = true;
    panel.read_job.request((store, range), |(store, range)| {
        let answer = usage_ledger::usage_turns_with_carried(&store)
            .map_err(|_| RECORD_UNAVAILABLE.to_owned())
            .map(|turns| {
                let summary = usage_summary(&turns, range, chrono::Local::now());
                // The catalog's account readings override the historical receipts (App.tsx: adoptCatalogUsage).
                // The existing Native APIs supply maps, not the receipt arrival order.
                let mut readings = usage_ledger::usage_windows(&store);
                readings.extend(locust_core::models::catalog_usage_windows());
                let mut readings: Vec<_> = readings.into_iter().collect();
                readings.sort_by(|a, b| a.0.cmp(&b.0));
                (summary, readings)
            });
        (range, answer)
    });
}

fn settle(panel: &mut Panel, (range, result): ReadAnswer) {
    if !panel.open || panel.range != range {
        return;
    }
    panel.loading = false;
    match result {
        Ok((summary, readings)) => {
            panel.summary = Some(Ok(summary));
            panel.readings = readings;
        }
        Err(message) => {
            panel.problem = Some(message.clone());
            if !matches!(panel.summary, Some(Ok(_))) {
                panel.summary = Some(Err(message));
            }
        }
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let panel = &mut s.usage_panel;
    let landed = panel.read_job.take().map(|answer| settle(panel, answer)).is_some();
    let revision = locust_core::antigravity_usage::late_usage_revision();
    let fresh = panel.late_usage_revision != revision;
    panel.late_usage_revision = revision;
    let mut changed = landed && panel.open;
    if panel.open && (fresh || landed)
        && let Some(reading) = locust_core::antigravity_usage::cached_usage_text()
    {
        if let Some((_, old)) = panel.readings.iter_mut().find(|(key, _)| key == "antigravity") {
            if *old != reading { *old = reading; changed = true; }
        } else {
            panel.readings.push(("antigravity".into(), reading));
            panel.readings.sort_by(|a,b| a.0.cmp(&b.0));
            changed = true;
        }
    }
    changed
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    view_at(s, p, chrono::Utc::now())
}

fn select_range(s: &mut State, range: UsageRange) {
    let panel = &mut s.usage_panel;
    if panel.open && panel.range != range {
        if let Some(Ok(summary)) = panel.summary.take() {
            panel.saved[slot(panel.range)] = Some(summary);
        }
        panel.range = range;
        panel.summary = panel.saved[slot(range)].take().map(Ok);
        refresh(s);
    }
}

pub(super) fn close(s: &mut State) {
    s.usage_panel.open = false;
    s.usage_panel.loading = false;
    s.usage_panel.read_job.cancel();
}

/// Electron's scrim starts below the titlebar, includes the viewport clearance and has no press action.
pub(super) fn layer(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let still = s.reduced_motion.get();
    crate::look::motion::dims_in(col().key("dialog-scrim-usage"), still)
        .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .padding(l.t.px("space-8") / 2.0)
        .fill(l.c("overlay-scrim")).backdrop_blur(l.t.px("scrim-blur")).center()
        .child(crate::look::motion::rises_in(view(s, p), still).modal(true, close))
}

fn description(l: &crate::look::controls::Look) -> rune::TextStyle {
    l.ty.body.lh(l.t.px("text-description") * 1.55)
}

fn view_at(s: &State, p: &Palette, now: chrono::DateTime<chrono::Utc>) -> El {
    use crate::look::controls;
    let l = crate::window_glass::dialog_look(s, p.dark);
    let choices = [UsageRange::Days7, UsageRange::Days30, UsageRange::All].into_iter().map(|range| {
        crate::settings_panel::components::segmented_choice(
            &l, &format!("usage-range-{}", range.as_str()), range.name(), s.usage_panel.range == range,
        ).on_press(move |s: &mut State| select_range(s, range))
    });
    // UsageDialog.tsx:83–104; shell.css:10719–10783,24032–24038.
    let title_px = type_::DIALOG_FRAME_TITLE_PX;
    let head = row().key("usage-head").w_full().min_h(56.0).pl(20.0).pr(12.0).py(12.0).gap(10.0).center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(USAGE_TITLE).key("usage-title")
            .font(rune::TextStyle { size: title_px, weight: 600.0, ..l.ty.body }.tracking(-0.15).lh(title_px * 1.55))
            .color(l.c("text-name")))
        .child(text(USAGE_SUBTITLE).key("usage-subtitle").font(description(&l)).color(l.c("text-muted"))
            .grow(1.0).shrink().min_w(0.0).truncate())
        .child(crate::settings_panel::components::segmented(&l, "usage-range", "Which days", choices))
        .child(controls::dialog_close_motion(&l, row().key("usage-close-head").ml(4.0).size(28.0, 28.0).center().radius(l.t.px("radius-button"))
            .role("button").label("Close").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(controls::glyph(&l, &crate::look::icons::CLOSE, 13.0, Some(l.c("text-muted"))).key("usage-close-glyph")
                .group_color(l.c("text-primary"))))
            .on_press(close));

    let mut body = col().key("usage-body").w_full().gap(30.0)
        .on_layout_tx(|s: &mut State, [_, _, width, _], tx| {
            if width != s.usage_panel.body_width {
                s.usage_panel.body_width = width;
                tx.instant();
            } else {
                tx.live_only();
            }
        });
    let shown = s.usage_panel.summary.as_ref().and_then(|result| result.as_ref().ok());
    if let Some(summary) = shown {
        body = body.child(activity(summary, p))
            .child(limits(s, p, now))
            .child(models(summary, p, &l, s.usage_panel.body_width));
    } else {
        let problem = s.usage_panel.problem.as_deref()
            .or_else(|| s.usage_panel.summary.as_ref().and_then(|r| r.as_ref().err().map(String::as_str)));
        let words = text(problem.unwrap_or(USAGE_ADDING).to_owned()).key("usage-status")
            .font(description(&l)).color(l.c("text-muted")).wrap();
        body = body.child(if problem.is_some() { words.role("alert") } else { words });
    }

    // shell.css:10705–10717,10785–10794,24028–24043. Only the body can shrink and scroll.
    let radius = crate::look::shape::CONTROLS_DIALOG_SURFACE;
    let mut frame = col().key("usage-dialog").role("dialog").label(USAGE_TITLE)
        .w_full().max_w(820.0).min_h(0.0).shrink().radius(radius)
        .fill(l.c("bg-raised-2")).border(1.0, l.c("dialog-edge")).border_layout()
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Default::default() });
    for shadow in l.t.shadows("shadow-palette") {
        frame = frame.box_shadow(shadow);
    }
    // Clip the interior, not the dialog's shadow.
    crate::window_glass::frosted_surface(s, p.dark, frame).child(col().w_full().shrink().min_h(0.0).clip_rounded(crate::look::shape::USAGE_PANEL_DIALOG_CLIP)
        .child(head)
        .child(col().key("usage-scroll").w_full().shrink().min_h(0.0).px(24.0).pt(22.0).pb(26.0)
            .scroll(ScrollSpec { stick_bottom: false }).child(body))
        .child(footer(shown, &l)))
}

// UsageDialog.tsx:113–116,133–136,182–185; the heading and note share a baseline (shell.css:24045–24069).
fn section(p: &Palette, title: &str, note: &str) -> El {
    let l = crate::look::controls::Look::of(p);
    let px = l.t.px("text-body");
    let heading = rune::TextStyle { size: px, weight: 600.0, ..type_::BODY }.lh(px * type_::LEADING);
    col().key(format!("usage-section-{title}")).role("region").label(title.to_owned()).w_full().gap(14.0)
        .child(row().w_full().items_baseline().gap(8.0)
            .child(text(title.to_owned()).role("heading").level(3).font(heading).color(l.c("text-name")))
            .child(text(note.to_owned()).font(type_::BODY).color(l.c("text-muted")).shrink().wrap()))
}

fn activity(summary: &UsageSummary, p: &Palette) -> El {
    let busiest = summary.busiest.as_ref().map(|d| {
        format!("{} · {}", usage::day_label(&d.date), usage::plural(d.turns, "turn"))
    }).unwrap_or_else(|| "none".into());
    let tokens = total_tokens(&summary.tokens);
    let facts = [
        ("Turns", usage::number(summary.turns as f64)),
        ("Conversations", usage::number(summary.conversations as f64)),
        ("Active days", format!("{} of {}", summary.active_days, summary.range_days)),
        ("Busiest day", busiest),
        ("Current streak", streak_text(summary.streak_current)),
        ("Longest streak", streak_text(summary.streak_longest)),
        ("Tokens", if tokens == 0 { "none reported".into() } else { compact_count(tokens) }),
        ("From the cache", usage::cached_percent(&summary.tokens)
            .map(|n| format!("{n}%")).unwrap_or_else(|| "—".into())),
    ];
    // shell.css:24175–24180,24283–24316: the heatmap does not shrink. A 400px-basis, two-column
    // grid follows it, flowing below on narrow viewports.
    let stats = col().key("usage-activity-facts").grow(1.0).shrink().flex_basis(400.0).min_w(300.0)
        .equal_columns(2).gaps(16.0, 28.0)
        .children(facts.into_iter().map(|(label, value)| stat_row(label, &value, p)));
    // UsageDialog.tsx:113–130: the named heatmap comes before the facts in reading order.
    section(p, USAGE_ACTIVITY, &range_phrase(summary.range))
        .child(row().w_full().gaps(22.0, 40.0).items_start().flex_wrap().child(heatmap(summary, p)).child(stats))
}

fn limits(s: &State, p: &Palette, now: chrono::DateTime<chrono::Utc>) -> El {
    let part = section(p, USAGE_LIMITS, USAGE_LIMITS_NOTE);
    let mut accounts = s.usage_panel.readings.iter().filter_map(|(key, said)| {
        let windows = usage_windows_of(said, now);
        (!windows.is_empty()).then_some((key, said, windows))
    }).peekable();
    if accounts.peek().is_none() {
        return part.child(text(USAGE_LIMITS_EMPTY).font(type_::BODY).color(p.muted).wrap());
    }
    // shell.css:24076–24081: CSS auto-fill reserves a column even when the last card doesn't fill it.
    const MIN_CARD: f32 = 226.0;
    const ROW_GAP: f32 = 20.0;
    const COLUMN_GAP: f32 = 28.0;
    let columns = (((s.usage_panel.body_width + COLUMN_GAP) / (MIN_CARD + COLUMN_GAP)) as usize).max(1);
    part.child(col().key("usage-limits-grid").w_full().equal_columns(columns).gaps(ROW_GAP, COLUMN_GAP)
        .children(accounts.map(|(key, said, windows)| limit_card(s, p, key, said, windows, now))))
}


// UsageDialog.tsx:190–224, using the renderer's established raw-ID and display-name paths.
const MODEL_HEADERS: [&str; 6] = ["Model", "Share of turns", "Turns", "Tokens", "Cached", "Paid by"];

fn models(summary: &UsageSummary, p: &Palette, l: &crate::look::controls::Look, body_width: f32) -> El {
    use crate::look::controls::agent_mark;
    let part = section(p, USAGE_MODELS, USAGE_MODELS_NOTE);
    let description = l.t.px("text-description");
    let caption = l.t.px("text-mono-caption");
    let face = l.ty.body.lh(description * type_::LEADING);
    let caption_face = rune::TextStyle { size: caption, ..face }.lh(caption * type_::LEADING);
    let head_face = rune::TextStyle { weight: 500.0, ..caption_face };
    let numeric_face = face.features("'tnum' 1");
    // UsageDialog.tsx:187–190 + shell.css:24071–24075.
    if summary.models.is_empty() {
        return part.child(text(format!("Nothing ran in {}.", range_phrase(summary.range)))
            .font(face).color(l.c("text-muted")).wrap());
    }

    // shell.css:24325–24361. The first column takes the remaining width; the name
    // (not the mark or maker's name) gives way when business columns need it.
    let end_pad = |i| if i + 1 == MODEL_HEADERS.len() { 0.0 } else { 12.0 };
    let numbered = |i| (2..=4).contains(&i);
    let align = |i| if numbered(i) { Align::End } else { Align::Start };
    let cell_face = |i| if numbered(i) { numeric_face } else { face };
    const MARK: f32 = 14.0; // UsageDialog.tsx:209.
    const INLINE_GAP: f32 = 8.0; // shell.css:24366,24386.
    const SHARE_WIDTH: f32 = 72.0; // shell.css:24390.
    const SHARE_HEIGHT: f32 = 5.0; // shell.css:24391.
    use crate::look::shape::USAGE_MODEL_SHARE_RADIUS;
    const SHARE_NUMBER_MIN: f32 = 30.0; // shell.css:24405.
    let minimum_name = rune::text::advance("…", face);
    let mut widths = std::array::from_fn::<_, 6, _>(|i| {
        rune::text::advance(MODEL_HEADERS[i], head_face) + end_pad(i)
    });
    let rows: Vec<_> = summary.models.iter().map(|model| {
        let tokens = total_tokens(&model.tokens);
        let share = share_of(model, summary);
        let runtime = locust_core::carry_on::display_name(&model.runtime);
        let mark = agent_mark(l, &model.runtime, MARK, l.c("text-secondary")).map(|mark| mark.key("usage-model-mark"));
        let words = [
            locust_core::teammate_tooltip::model_display_name(&model.runtime, &model.model),
            format!("{share}%"),
            usage::number(model.turns as f64),
            if tokens == 0 { "—".into() } else { compact_count(tokens) },
            cached_text(model),
            paid_by(model),
        ];
        for (i, (width, word)) in widths.iter_mut().zip(&words).enumerate() {
            let measured = match i {
                0 => minimum_name + INLINE_GAP + rune::text::advance(runtime, caption_face)
                    + if mark.is_some() { MARK + INLINE_GAP } else { 0.0 },
                1 => SHARE_WIDTH + INLINE_GAP + rune::text::advance(word, numeric_face).max(SHARE_NUMBER_MIN),
                _ => rune::text::advance(word, cell_face(i)),
            };
            *width = width.max(measured + end_pad(i));
        }
        (model, share, runtime, mark, words)
    }).collect();

    let size_cell = |element: El, i: usize| {
        let element = element.pr(end_pad(i));
        if i == 0 { element.grow(1.0).shrink().min_w(widths[0]) } else { element.w(widths[i]) }
    };
    let rule = |line: El| line.border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout();
    let title = rule(row().role("row").w_full().pb(8.0).children(MODEL_HEADERS.into_iter().enumerate().map(|(i, header)| {
        let font = if numbered(i) { head_face.features("'tnum' 1") } else { head_face };
        size_cell(text(header).role("columnheader").font(font).align(align(i)).color(l.c("text-muted")), i)
    })));
    let last = rows.len() - 1;
    let table = col().key("usage-model-table").w_full().role("table").child(title)
        .children(rows.into_iter().enumerate().map(|(index, (model, share, runtime, mark, words))| {
            let who = row().role("cell").center_y().gap(INLINE_GAP).children(mark)
                .child(text(words[0].clone()).font(face).color(l.c("text-primary"))
                    .min_w(0.0).shrink().truncate().help(model.model.clone()))
                .child(text(runtime.to_owned()).font(caption_face).color(l.c("text-muted")));
            let track = row().key("usage-model-share-track").size(SHARE_WIDTH, SHARE_HEIGHT)
                .radius(USAGE_MODEL_SHARE_RADIUS).clip_rounded(USAGE_MODEL_SHARE_RADIUS)
                .fill(l.c("border-card")).a11y_hidden()
                .child(el().key("usage-model-share-fill").w_frac(share as f32 / 100.0).h_full()
                    .radius(USAGE_MODEL_SHARE_RADIUS).fill(l.c("text-secondary")));
            let ratio = row().role("cell").center_y().gap(INLINE_GAP).child(track)
                .child(text(words[1].clone()).min_w(SHARE_NUMBER_MIN).font(numeric_face).color(l.c("text-muted")));
            let line = row().key(format!("usage-model-{}:{}", model.runtime, model.model))
                .role("row").w_full().py(10.0).center_y()
                .child(size_cell(who, 0)).child(size_cell(ratio, 1))
                .children(words.into_iter().enumerate().skip(2).map(|(i, word)| {
                    size_cell(text(word).role("cell").font(cell_face(i)).align(align(i)).color(l.c("text-secondary")), i)
                }));
            if index == last { line } else { rule(line) }
        }));
    // As in a scrollable Electron body, narrow viewports may scroll to the remaining
    // columns once they no longer fit; the growing name never covers other cells.
    part.child(col().w_full().scroll_x().child(table.w(body_width.max(widths.iter().sum()))))
}

// UsageDialog.tsx:234–239; shell.css:11262–11269 and 24410–24419.
// This sibling stays pinned even if the scrolling body has no summary.
fn footer(summary: Option<&UsageSummary>, l: &crate::look::controls::Look) -> El {
    use crate::look::controls::{self, Tone};
    let receipt = match summary {
        Some(summary) => format!("{} {USAGE_COUNTED}", spent_sentence(summary)),
        None => USAGE_COUNTED.to_owned(),
    };
    row().key("usage-foot").w_full().gap(10.0).center_y()
        .pl(20.0).pr(16.0).py(12.0)
        .fill(l.c("bg-raised"))
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(receipt).key("usage-counted").font(l.ty.body.lh(l.t.px("text-description") * 1.45))
            .color(l.c("text-muted")).grow(1.0).shrink().min_w(0.0).wrap().help(USAGE_FOOT_TITLE))
        .child(controls::button(l, "Close", Tone::Neutral, false).border_layout()
            .key("usage-close-foot").on_press(close))
}

/// UsageDialog.tsx's Limits section. The account key stays separate from the display name; it never identifies a
/// different account's readings. A meter shows used quota, while the number beside it says what is left.
#[cfg(test)]
fn plan_limit(s: &State, p: &Palette, key: &str, reading: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    limit_card(s, p, key, reading, usage_windows_of(reading, now), now)
}

fn limit_card(
    s: &State, p: &Palette, key: &str, reading: &str, windows: Vec<UsageWindow>, now: chrono::DateTime<chrono::Utc>,
) -> El {
    // UsageDialog.tsx:142–176, shell.css:24083–24102,24165–24172.
    let (runtime, account) = key.split_once(':').map_or((key, None), |(runtime, account)| (runtime, Some(account)));
    let runtime_name = locust_core::carry_on::display_name(runtime);
    let label = account.map_or_else(|| runtime_name.to_owned(), |id| {
        let name = s.agent_accounts.accounts.iter().find(|a| a.id == id && a.agent.as_str() == runtime)
            .map_or("Removed account", |account| account.name.as_str());
        format!("{runtime_name} · {name}")
    });
    let l = crate::look::controls::Look::of(p);
    let key = format!("usage-limit-{key}");
    let head = row().key(format!("{key}-head")).w_full().gap(8.0).center_y()
        .children(crate::look::controls::agent_mark(&l, runtime, 15.0, l.c("text-name"))
            .map(|mark| mark.key(format!("{key}-mark"))))
        .child(text(label).font(type_::TITLE.lh(type_::BODY.line_height)).color(l.c("text-name")).shrink().min_w(0.0).wrap());
    col().key(&key).w_full().min_w(0.0).gap(12.0).px(16.0).pt(14.0).pb(13.0)
        .radius(l.t.px("radius-card")).border(1.0, l.c("border-hairline")).border_layout().fill(l.c("chip-bg"))
        .child(head)
        .children(windows.into_iter().map(|window| plan_meter(&l, &key, window)))
        .children(usage_read_line(reading, now).map(|said| {
            let caption = type_::SIDEBAR_CAPTION;
            text(said).key(format!("{key}-read")).w_full().mt(-2.0).pt(10.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
                .font(caption.lh(caption.size * 1.4)).color(l.c("text-muted")).wrap()
        }))
}

fn plan_meter(l: &crate::look::controls::Look, account_key: &str, window: UsageWindow) -> El {
    use locust_core::agent_card::Tone;
    // UsageDialog.tsx:150–173 and shell.css:24104–24163. Text is the UI face, not mono; digits are tabular.
    let mut chars = window.name.chars();
    let name: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
    let left = window.remaining.unwrap_or(100 - window.percent);
    let figure = if window.expired { USAGE_RESET_SINCE.to_owned() } else { format!("{left}{USAGE_PERCENT_LEFT}") };
    let key = format!("{account_key}-{}", window.name);
    let mut line = col().gap(6.0).w_full().child(
        row().key(format!("{key}-head")).w_full().gap(12.0).items_baseline()
            .child(text(name.clone()).font(type_::BODY).color(l.c("text-secondary")).grow(1.0).shrink().min_w(0.0).wrap())
            .child(text(figure).font((rune::TextStyle { weight: 500.0, ..type_::BODY }).features("'tnum' 1")).color(l.c("text-secondary"))),
    );
    if !window.expired {
        const BAR_HEIGHT: f32 = 6.0; // shell.css:24123–24128
        let radius = crate::look::shape::USAGE_PANEL_PLAN_METER_CORNER;
        let tone = if window.percent >= 100 { Tone::Spent } else if window.percent >= 80 { Tone::Pressing } else { Tone::Calm };
        let fill = crate::agent_card_ui::bar_colour(l, tone);
        line = line.child(row().h(BAR_HEIGHT).w_full().radius(radius).fill(l.c("hover-surface-strong")).clip_rounded(radius)
            .key(&key).role("meter").label(format!("{name} used")).range_value(f64::from(window.percent), 0., 100.)
            .child(el().w_frac(window.percent as f32 / 100.).h(BAR_HEIGHT).radius(radius).fill(fill).key(format!("{key}-fill")).a11y_hidden()));
    }
    line.children(window.resets.map(|at| {
        let caption = type_::SIDEBAR_CAPTION;
        text(if window.expired { format!("reset {at}") } else { format!("Resets {at}") })
            .key(format!("{key}-resets")).font(caption.lh(caption.size * type_::LEADING).features("'tnum' 1"))
            .color(l.c(if window.expired { "text-secondary" } else { "text-muted" })).wrap()
    }))
}

/// UsageDialog.tsx `Heatmap`: twelve weeks of cells, Sunday first, months over the weeks they start in, Mon, Wed and Fri
/// beside the rows, a cell one of five shades by steps of the busiest day, today ringed, the days to come left out
/// (an empty cell), and a Less-to-More key under it.
pub(super) fn heatmap(summary: &usage::UsageSummary, p: &Palette) -> El {
    // shell.css:24182–24281, tokens.css:323–327,886–890. Month labels may overflow
    // their column because heat_columns reserves enough following columns for the name.
    const CELL: f32 = 13.0;
    const GAP: f32 = 3.0;
    const LABEL_TRACK: f32 = 24.0;
    const LABEL_GAP: f32 = 6.0;
    const OFFSET: f32 = LABEL_TRACK + LABEL_GAP;
    let l = crate::look::controls::Look::of(p);
    let muted = l.c("text-muted");
    let month_face = rune::TextStyle { size: type_::USAGE_HEAT_MONTH_PX, ..type_::BODY }.lh(12.0);
    let weekday_face = rune::TextStyle { size: type_::USAGE_HEAT_WEEKDAY_PX, ..type_::BODY }.lh(CELL);
    let legend_face = month_face.lh(type_::USAGE_HEAT_MONTH_PX * type_::LEADING);
    let columns = usage::heat_columns(&summary.heatmap);
    let busiest = summary.heatmap.iter().map(|d| d.turns).max().unwrap_or(0);
    let shades = ["heat-0", "heat-1", "heat-2", "heat-3", "heat-4"].map(|token| l.c(token));
    let cell = |level: u8| el().size(CELL, CELL)
        .radius(crate::look::shape::USAGE_PANEL_HEATMAP_MONTHS).fill(shades[usize::from(level)]);
    let mut months = row().gap(GAP).ml(OFFSET).h(12.0).a11y_hidden();
    let mut grid = row().gap(GAP);
    for (index, column) in columns.iter().enumerate() {
        months = months.child(el().w(CELL).children(column.month.as_ref().map(|month|
            text(month.clone()).font(month_face).color(muted))));
        let mut week = col().gap(GAP).key(format!("heat-week-{index}"));
        for (at, day) in column.days.iter().enumerate() {
            week = week.child(match day {
                None => el().size(CELL, CELL).key(format!("heat-future-{index}-{at}")),
                Some(day) => {
                    let said = if day.turns == 0 { "nothing".to_owned() } else { usage::plural(day.turns, "turn") };
                    let title = format!("{}: {said}", usage::day_label(&day.date));
                    let mut c = cell(usage::heat_level(day.turns, busiest))
                        .key(format!("heat-cell-{}", day.date)).label(title.clone()).help(title);
                    if day.date == summary.today {
                        c = c.child(el().key("heat-today").size(CELL, CELL)
                            .radius(crate::look::shape::USAGE_PANEL_HEATMAP_MONTHS)
                            .box_shadow(rune::Shadow { spread: 1.0, color: l.c("focus-edge-box"), ..Default::default() }));
                    }
                    c
                }
            });
        }
        grid = grid.child(week);
    }
    let weekdays = col().gap(GAP).w(LABEL_TRACK).a11y_hidden()
        .children(["", "Mon", "", "Wed", "", "Fri", ""].into_iter().map(|day|
            text(day).w_full().h(CELL).align(Align::End).font(weekday_face).color(muted)));
    let mut legend = row().gap(GAP).ml(OFFSET).center_y().a11y_hidden()
        .child(text("Less").mr(4.0).font(legend_face).color(muted));
    for level in 0..=4u8 {
        legend = legend.child(cell(level).key(format!("heat-legend-{level}")));
    }
    legend = legend.child(text("More").ml(4.0).font(legend_face).color(muted));
    col()
        .gap(6.0)
        .key("usage-heatmap")
        .role("img")
        .label(format!("Turns a day over the last twelve weeks; the busiest day had {}.", usage::plural(busiest, "turn")))
        .child(months)
        .child(row().gap(LABEL_GAP).child(weekdays).child(grid))
        .child(legend)
}

fn stat_row(label: &str, value: &str, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    // shell.css:24305–24316: 17px, semibold, tighter tabular figures on a 1.2× line.
    const VALUE_PX: f32 = 17.0;
    let figures = rune::TextStyle { size: VALUE_PX, weight: 600.0, ..type_::BODY }
        .lh(VALUE_PX * 1.2).tracking(-0.01 * VALUE_PX).features("'tnum' 1");
    col().min_w(0.0).gap(3.0)
        .child(text(label.to_owned()).font(type_::BODY).color(l.c("text-muted")))
        .child(text(value.to_owned()).w_full().truncate().font(figures).color(l.c("text-name")))
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    let now = chrono::Local::now();
    let summary = usage_summary(&demo_turns(now), UsageRange::Days30, now);
    s.usage_panel = Panel {
        open: true,
        range: UsageRange::Days30,
        summary: Some(Ok(summary)),
        readings: vec![("codex".into(), "5-hour window 40% used · week window 22% left".into())],
        ..Panel::default()
    };
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
fn demo_turns(now: chrono::DateTime<chrono::Local>) -> Vec<crate::usage::UsageTurn> {
    use crate::usage::UsageTurn;
    // Dated from now, so the scene's turns stay inside its 30-day range whatever the day (fixed November dates fell out
    // of it on 10 Dec 2026 and the scene showed no activity).
    let days_ago = |days: i64, hour: u32| {
        let day = (now - chrono::Duration::days(days)).with_timezone(&chrono::Utc).date_naive();
        format!("{}T{hour:02}:00:00.000Z", day.format("%Y-%m-%d"))
    };
    vec![
        UsageTurn {
            at: days_ago(1, 12),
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
            at: days_ago(2, 15),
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
            at: days_ago(3, 9),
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

#[cfg(test)]
#[path = "usage_dialog_port_tests.rs"]
mod usage_dialog_port_tests;

#[cfg(test)]
#[path = "usage_frame_152_tests.rs"]
mod usage_frame_152_tests;

#[cfg(test)]
#[path = "usage_activity_geometry_tests.rs"]
mod usage_activity_geometry_tests;

#[cfg(test)]
#[path = "usage_dialog_table_tests.rs"]
mod usage_dialog_table_tests;

#[cfg(test)]
#[path = "usage_limits_grid_port_tests.rs"]
mod usage_limits_grid_port_tests;

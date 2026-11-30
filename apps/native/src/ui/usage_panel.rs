//! Usage dialog (Area 11).

use super::*;
use crate::context_usage::compact_count;
use crate::usage::{
    self, USAGE_ACTIVITY, USAGE_ADDING, USAGE_COUNTED, USAGE_FOOT_TITLE, USAGE_LIMITS,
    USAGE_LIMITS_EMPTY, USAGE_LIMITS_NOTE, USAGE_MODELS, USAGE_MODELS_NOTE, USAGE_PERCENT_LEFT,
    USAGE_READ_FAIL, USAGE_RESET_SINCE, USAGE_SUBTITLE, USAGE_TITLE, UsageRange, UsageSummary,
    UsageTurn, cached_text, paid_by, range_phrase, share_of, spent_sentence,
    streak_text, total_tokens, usage_summary,
};
use crate::usage_ledger;
use locust_core::usage_words::{UsageWindow, usage_read_line, usage_windows_of};
use rune::{Shadow, TextStyle};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub range: UsageRange,
    /// What the shown range added up to, or why it could not be read.
    pub summary: Option<Result<UsageSummary, String>>,
    /// Every range read since the dialog opened (UsageDialog.tsx:57-75 `summaries`): a range already read shows at once.
    held: Vec<(UsageRange, UsageSummary)>,
    readings: Vec<(String, String)>,
    pub loading: bool,
}

pub(super) fn open(s: &mut State) {
    s.usage_panel.open = true;
    s.usage_panel.held.clear();
    s.usage_panel.range = UsageRange::from_str("30d").unwrap_or(UsageRange::Days30);
    crate::agent_accounts_card::reload(s);
    refresh(s);
}

fn pick(s: &mut State, range: UsageRange) {
    s.usage_panel.range = range;
    // A range read before shows what it held while it is read again (UsageDialog.tsx:58,76 `summaries[range]`).
    if let Some((_, held)) = s.usage_panel.held.iter().find(|(r, _)| *r == range) {
        s.usage_panel.summary = Some(Ok(held.clone()));
    }
    refresh(s);
}

fn refresh(s: &mut State) {
    s.usage_panel.loading = true;
    let range = s.usage_panel.range;
    match &s.data {
        None => {
            if !s.usage_panel.held.iter().any(|(r, _)| *r == range) {
                s.usage_panel.summary = Some(Err(USAGE_READ_FAIL.into()));
            }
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
                // UsageDialog.tsx:78-80: every reading with a window it can read, whatever the runtime.
                let mut readings: Vec<_> = readings.into_iter().filter(|(_, said)| !usage_windows_of(said, now).is_empty()).collect();
                // Electron keeps the host map's own order; the native readings come from a hash map, so by key.
                readings.sort_by(|a, b| a.0.cmp(&b.0));
                s.usage_panel.readings = readings;
                s.usage_panel.held.retain(|(r, _)| *r != range);
                s.usage_panel.held.push((range, summary.clone()));
                s.usage_panel.summary = Some(Ok(summary));
                s.usage_panel.loading = false;
            }
            Err(e) => {
                // A range already read keeps showing; a problem only takes the place of nothing (UsageDialog.tsx:107).
                if !s.usage_panel.held.iter().any(|(r, _)| *r == range) {
                    s.usage_panel.summary = Some(Err(e));
                }
                s.usage_panel.loading = false;
            }
        },
    }
}

// ---- The dialog frame (`.lc-scrim > .lc-dialog`), shared by Usage, Share your team and What's new ----------------

/// shell.css:10705-10717 `.lc-dialog`: raised-2, the dialog edge, radius 14, an inner top highlight over the palette's
/// shadow, never wider or taller than the window less `--lc-space-8`; the head and the foot stay, the body scrolls.
/// The scrim centres it (main.rs `dialog_scrim`); `width` is the dialog's own (`.lc-usage { width: 820px }`, ...).
pub(crate) fn dialog_frame(l: &crate::look::controls::Look, key: &str, width: f32, label: &str, head: El, body: El, foot: Option<El>) -> El {
    let margin = l.t.px("space-8") / 2.0; // `max-width / max-height: calc(100% - var(--lc-space-8))`
    let mut card = col()
        .key(key)
        .w_full()
        .shrink()
        .min_h(0.0)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("dialog-edge"))
        // The edge is inside the box, as `box-sizing: border-box` has it: the head, body and foot start 1 in.
        .padding(1.0)
        .radius(DIALOG_RADIUS)
        .clip_rounded(DIALOG_RADIUS)
        // `box-shadow: inset 0 1px 0 var(--lc-dialog-highlight), var(--lc-shadow-palette)`
        .box_shadow(Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Shadow::default() });
    for shadow in l.t.shadows("shadow-palette") {
        card = card.box_shadow(shadow);
    }
    card = card
        .role("dialog")
        .label(label.to_owned())
        .child(head)
        .child(col().w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body));
    if let Some(foot) = foot {
        card = card.child(foot);
    }
    // The bounds: `width` across, less the window's margin, and the window's height less its margin.
    col().key(format!("{key}-bounds")).w(width).shrink().mx(margin).self_stretch().my(margin).justify_center().child(card)
}

const DIALOG_RADIUS: f32 = 14.0; // shell.css:10713 `border-radius: 14px`

/// shell.css:10719-10727 `.lc-dialog__head`: 56 high at least, 12/12/12/20 padding, 10 between, a hairline under it.
pub(crate) fn dialog_head(l: &crate::look::controls::Look, title: &str, sub: Option<&str>) -> El {
    row()
        .w_full()
        .min_h(56.0)
        .pt(12.0)
        .pr(12.0)
        .pb(12.0)
        .pl(20.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(text(title.to_owned()).key("dialog-title").font(type_::DIALOG_TITLE).color(l.c("text-name")))
        .children(sub.map(|sub| {
            // `.lc-dialog__sub`: the reading face at `--lc-text-description`, muted, one line.
            text(sub.to_owned()).key("dialog-sub").font(l.ty.body).color(l.c("text-muted")).shrink().truncate()
        }))
}

/// shell.css:10753-10783 `.lc-dialog__close`: a 14px X centred in a 28px target, radius `--lc-radius-button`, muted;
/// the strong hover surface and primary ink under the pointer, the lime tint pressed.
pub(crate) fn dialog_close<S: 'static>(l: &crate::look::controls::Look, key: &str, press: impl Fn(&mut S) + 'static) -> El {
    let muted = l.c("text-muted");
    row()
        .key(key)
        .size(28.0, 28.0)
        .center()
        .radius(l.t.px("radius-button"))
        .hover(l.c("hover-surface-strong"))
        .press(l.c("lime-tint-strong"))
        .child(crate::look::controls::glyph(l, &crate::look::icons::CLOSE, 14.0, Some(muted)))
        .role("button")
        .label("Close")
        .on_press(press)
}

/// shell.css:11262-11270 `.lc-dialog__foot`: 12/16/12/20 padding, 10 between, a hairline over it, on the raised fill.
pub(crate) fn dialog_foot(l: &crate::look::controls::Look) -> El {
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .pt(12.0)
        .pr(16.0)
        .pb(12.0)
        .pl(20.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
        .fill(l.c("bg-raised"))
}

/// shell.css:686-699 `.lc-button`: 30 high, `--lc-space-5` across, the control edge and fill, secondary words at
/// `--lc-text-description`; the hover surface and edge under the pointer.
pub(crate) fn plain_button<S: 'static>(l: &crate::look::controls::Look, key: &str, words: &str, press: impl Fn(&mut S) + 'static) -> El {
    row()
        .key(key)
        .h(30.0)
        .px(l.t.px("space-5"))
        .gap(7.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-control"))
        .border(1.0, l.c("border-control"))
        .hover(l.c("hover-surface"))
        .hover_border(l.c("hover-border"))
        .child(text(words.to_owned()).font(l.ty.body).color(l.c("text-secondary")))
        .role("button")
        .label(words.to_owned())
        .on_press(press)
}

/// shell.css:11317-11340 `.lc-primarybutton`: the one filled control in a dialog, 32 high, `--lc-space-6` across inside
/// its 1px transparent edge (Rune's edge takes no room, so the 1 is in the padding), radius button, the primary fill
/// with its words at the control size, 600; brighter under the pointer and 0.98 pressed; disabled, at 0.38 and inert.
pub(crate) fn dialog_primary(l: &crate::look::controls::Look, key: &str, words: &str, disabled: bool) -> El {
    let button = row()
        .key(key)
        .h(32.0)
        .px(l.t.px("space-6") + 1.0)
        .center_y()
        .radius(l.t.px("radius-button"))
        .border(1.0, Color::TRANSPARENT)
        .fill(l.c("primary-bg"))
        .child(text(words.to_owned()).font(type_::CONTROL_STRONG).color(l.c("primary-fg")))
        .role("button")
        .label(words.to_owned());
    if disabled { button.opacity(0.38).disabled(true) } else { button.hover(l.c("primary-bg-hover")).press_scale(0.98) }
}

// ---- Usage ---------------------------------------------------------------------------------------------------------

/// shell.css:3612-3622 `.lc-segmented`: 2 between and around, radius 9, the segment track with a hairline ring; each
/// button 24 high, 34 wide at least, `--lc-space-5` across, radius 7, muted at weight 500; the chosen one on the thumb
/// with its shadow in primary ink (3640-3645); a radio group (UsageDialog.tsx:87-98).
fn range_picker(l: &crate::look::controls::Look, chosen: UsageRange) -> El {
    let mut track = row()
        .key("usage-range")
        .gap(2.0)
        .padding(2.0)
        .center_y()
        .radius(9.0)
        .fill(l.c("segment-track"))
        .box_shadow(Shadow { spread: 1.0, color: l.c("border-hairline"), inset: true, ..Shadow::default() })
        .role("radiogroup")
        .label("Which days");
    for range in [UsageRange::Days7, UsageRange::Days30, UsageRange::All] {
        let on = range == chosen;
        let mut b = row()
            .key(format!("usage-range-{}", range.as_str()))
            .h(24.0)
            .min_w(34.0)
            .px(l.t.px("space-5"))
            .center()
            .radius(7.0)
            .child(text(range.name().to_owned()).font(type_::MEDIUM).color(l.c(if on { "text-primary" } else { "text-muted" })))
            .role("radio")
            .checked(on)
            .label(range.name().to_owned())
            .on_press(move |s: &mut State| pick(s, range));
        if on {
            b = b.fill(l.c("segment-thumb"));
            for shadow in l.t.shadows("segment-thumb-shadow") {
                b = b.box_shadow(shadow);
            }
        } else {
            b = b.hover(l.c("hover-surface"));
        }
        track = track.child(b);
    }
    track
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let close = |s: &mut State| s.usage_panel.open = false;
    let head = dialog_head(&l, USAGE_TITLE, Some(USAGE_SUBTITLE))
        // `.lc-usage__range { margin-left: auto }`, then the X 4 after it (`.lc-usage__range + .lc-dialog__close`).
        .child(el().grow(1.0))
        .child(range_picker(&l, s.usage_panel.range))
        .child(dialog_close(&l, "usage-close", close).ml(4.0 - 10.0));

    // `.lc-usage__body`: 22/24/26 padding, 30 between sections.
    let mut body = col().w_full().gap(30.0).pt(22.0).px(24.0).pb(26.0);
    let summary = s.usage_panel.summary.as_ref();
    match summary {
        Some(Err(problem)) => {
            body = body.child(empty(&l, problem).key("usage-problem").role("alert"));
        }
        None => {
            body = body.child(empty(&l, USAGE_ADDING).key("usage-adding"));
        }
        Some(Ok(summary)) => {
            body = body
                .child(section(&l, "usage-activity", USAGE_ACTIVITY, &range_phrase(summary.range), activity(&l, summary)))
                .child(section(&l, "usage-limits", USAGE_LIMITS, USAGE_LIMITS_NOTE, limits(s, &l)))
                .child(section(&l, "usage-models", USAGE_MODELS, USAGE_MODELS_NOTE, models(&l, summary)));
        }
    }

    // The foot: the spend and the record in one note, the scope its hover; Close on the right, loading or not.
    let said = match summary {
        Some(Ok(summary)) => format!("{} {USAGE_COUNTED}", spent_sentence(summary)),
        _ => USAGE_COUNTED.to_owned(),
    };
    let foot = dialog_foot(&l)
        .child(text(said).key("usage-note").font(type_::BODY.lh(13.0 * 1.45)).color(l.c("text-muted")).wrap().shrink().help(USAGE_FOOT_TITLE))
        .child(el().grow(1.0))
        .child(plain_button(&l, "usage-foot-close", "Close", close));

    dialog_frame(&l, "usage-dialog", USAGE_WIDTH, USAGE_TITLE, head, body, Some(foot))
}

const USAGE_WIDTH: f32 = 820.0; // shell.css:24014-24016 `.lc-usage { width: 820px }`

/// `.lc-usage__empty`: `--lc-text-description`, muted.
fn empty(l: &crate::look::controls::Look, words: &str) -> El {
    text(words.to_owned()).font(l.ty.body).color(l.c("text-muted")).wrap()
}

/// `.lc-usage__section`: the head (heading, then its muted note on the same baseline, 8 between), 14 above the rest.
fn section(l: &crate::look::controls::Look, key: &str, heading: &str, note: &str, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(14.0)
        .child(
            row()
                .gap(8.0)
                .items_end()
                .child(text(heading.to_owned()).key(format!("{key}-heading")).font(type_::SECTION_HEADING).color(l.c("text-name")))
                .child(text(note.to_owned()).key(format!("{key}-note")).font(l.ty.body).color(l.c("text-muted")).shrink().wrap()),
        )
        .child(content)
}

/// `.lc-usage__activity`: the heatmap first, the numbers beside it (wrapping under it when narrow), 22 by 40 apart.
fn activity(l: &crate::look::controls::Look, summary: &UsageSummary) -> El {
    let busiest = summary
        .busiest
        .as_ref()
        .map(|d| format!("{} · {}", usage::day_label(&d.date), usage::plural(d.turns, "turn")))
        .unwrap_or_else(|| "none".into());
    let tokens = total_tokens(&summary.tokens);
    let stats = [
        ("Turns", usage::number(summary.turns as f64)),
        ("Conversations", usage::number(summary.conversations as f64)),
        ("Active days", format!("{} of {}", summary.active_days, summary.range_days)),
        ("Busiest day", busiest),
        ("Current streak", streak_text(summary.streak_current)),
        ("Longest streak", streak_text(summary.streak_longest)),
        ("Tokens", if tokens == 0 { "none reported".into() } else { compact_count(tokens) }),
        ("From the cache", usage::cached_percent(&summary.tokens).map_or_else(|| "—".to_owned(), |n| format!("{n}%"))),
    ];
    // `.lc-usage__stats`: two columns, 16 by 28 apart, at least 300 wide; each the muted label over its figure.
    let mut grid = col().key("usage-stats").grow(1.0).min_w(300.0).gap(16.0);
    for pair in stats.chunks(2) {
        let mut line = row().w_full().gap(28.0);
        for (label, value) in pair {
            line = line.child(
                col()
                    .key(format!("usage-stat-{}", label.to_lowercase().replace(' ', "-")))
                    .grow(1.0)
                    .shrink()
                    .gap(3.0)
                    .child(text((*label).to_owned()).font(l.ty.body).color(l.c("text-muted")))
                    .child(text(value.clone()).font(type_::STAT_FIGURE).color(l.c("text-name")).truncate()),
            );
        }
        grid = grid.child(line);
    }
    row().key("usage-activity-row").w_full().flex_wrap().items_start().gaps(22.0, 40.0).child(heatmap_drawn(l, summary)).child(grid)
}

/// `.lc-usage__limits`: a card each, as many 226-wide-or-more columns as fit, 20 by 28 apart.
fn limits(s: &State, l: &crate::look::controls::Look) -> El {
    if s.usage_panel.readings.is_empty() {
        return empty(l, USAGE_LIMITS_EMPTY).key("usage-limits-empty");
    }
    let now = chrono::Utc::now();
    let cards: Vec<El> = s.usage_panel.readings.iter().map(|(key, said)| plan_limit_card(s, l, key, said, now)).collect();
    // `repeat(auto-fill, minmax(226px, 1fr))` in the body's width: the dialog less its edge and the body's padding.
    let inner = USAGE_WIDTH - 2.0 - 48.0;
    let columns = (((inner + 28.0) / (226.0 + 28.0)).floor() as usize).max(1);
    let mut grid = col().key("usage-limits-grid").w_full().gap(20.0);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut line = row().w_full().gap(28.0).items_start();
        for _ in 0..columns {
            line = line.child(match cards.next() {
                Some(card) => card.grow(1.0).shrink().w(0.0),
                None => el().grow(1.0).shrink().w(0.0),
            });
        }
        grid = grid.child(line);
    }
    grid
}

/// UsageDialog.tsx's Limits card for one reading (claude, codex or any other runtime). The account key stays separate
/// from the display name; it never identifies a different account's readings. A meter shows used quota, while the
/// number beside it says what is left.
fn plan_limit_card(s: &State, l: &crate::look::controls::Look, key: &str, reading: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    let (runtime, account) = key.split_once(':').map_or((key, None), |(runtime, account)| (runtime, Some(account)));
    let runtime_name = locust_core::carry_on::display_name(runtime);
    let label = account.map_or_else(|| runtime_name.to_owned(), |id| {
        let name = s.agent_accounts.accounts.iter().find(|a| a.id == id && a.agent.as_str() == runtime)
            .map_or("Removed account", |account| account.name.as_str());
        format!("{runtime_name} · {name}")
    });
    // `.lc-usage__agentname`: a 15px mark, 8 on, the name at `--lc-text-description` 600 in name ink.
    let head = row().gap(8.0).center_y()
        .children(crate::look::controls::agent_mark(l, runtime, 15.0, l.c("text-secondary")))
        .child(text(label).font(TextStyle { weight: 600.0, ..l.ty.body }).color(l.c("text-name")).shrink().truncate());
    // `.lc-usage__agent`: 14/16/13 padding, 12 between, a hairline edge, radius card, the chip fill.
    col().gap(12.0).pt(14.0).px(16.0).pb(13.0).min_w(0.0).key(format!("usage-limit-{key}"))
        .border(1.0, l.c("border-hairline"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("chip-bg"))
        .child(head)
        .children(usage_windows_of(reading, now).into_iter().map(|window| plan_meter(l, key, window)))
        .children(usage_read_line(reading, now).map(|said| {
            // `.lc-usage__read`: a hairline over it, 10 under that (less 2), the caption on a 1.4 line, muted.
            text(said).key(format!("usage-limit-{key}-read")).font(type_::CAPTION.lh(11.5 * 1.4)).color(l.c("text-muted")).wrap()
                .w_full().mt(-2.0).pt(10.0).border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
        }))
}

/// For the tests that draw one reading's card on its own.
#[cfg(test)]
fn plan_limit(s: &State, p: &Palette, key: &str, reading: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    plan_limit_card(s, &crate::look::controls::Look::new(p.dark), key, reading, now)
}

fn plan_meter(l: &crate::look::controls::Look, account: &str, window: UsageWindow) -> El {
    use locust_core::agent_card::Tone;
    let mut chars = window.name.chars();
    let name: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
    let left = window.remaining.unwrap_or(100u32.saturating_sub(window.percent));
    let figure = if window.expired { USAGE_RESET_SINCE.to_owned() } else { format!("{left}{USAGE_PERCENT_LEFT}") };
    let key = format!("usage-limit-{account}-{}", window.name);
    // `.lc-usage__windowhead`: the name and the figure at either end, on one baseline, 12 apart.
    let mut line = col().gap(6.0).w_full().key(format!("{key}-window")).child(
        row().w_full().gap(12.0).items_end()
            .child(text(name.clone()).key(format!("{key}-name")).font(l.ty.body).color(l.c("text-secondary")).grow(1.0).shrink())
            .child(text(figure).key(format!("{key}-figure")).font(type_::MEDIUM.features("'tnum' 1")).color(l.c("text-secondary"))),
    );
    if !window.expired {
        let tone = if window.percent >= 100 { Tone::Spent } else if window.percent >= 80 { Tone::Pressing } else { Tone::Calm };
        let fill = crate::agent_card_ui::bar_colour(l, tone);
        // `.lc-usage__bar`: 6 high, radius 3, on the strong hover surface.
        line = line.child(row().h(6.0).w_full().radius(3.0).clip_rounded(3.0).fill(l.c("hover-surface-strong"))
            .key(&key).role("meter").label(format!("{name} used")).range_value(f64::from(window.percent), 0., 100.)
            .child(el().w_frac(window.percent.min(100) as f32 / 100.).h(6.0).radius(3.0).fill(fill).key(format!("{key}-fill")).a11y_hidden()));
    }
    // `.lc-usage__resets`: the caption, tabular, muted; secondary once the window has reset (`.is-reset`).
    line.children(window.resets.map(|at| {
        text(if window.expired { format!("reset {at}") } else { format!("Resets {at}") })
            .key(format!("{key}-resets"))
            .font(type_::CAPTION.features("'tnum' 1")).color(l.c(if window.expired { "text-secondary" } else { "text-muted" }))
    }))
}

/// `.lc-usage__models`: six columns -- the model (its 14px mark, the friendly name with the id on hover, the runtime),
/// its share of turns (a 72 by 5 bar and the figure), then turns, tokens and cached right-aligned, and what paid.
fn models(l: &crate::look::controls::Look, summary: &UsageSummary) -> El {
    if summary.models.is_empty() {
        return empty(l, &format!("Nothing ran in {}.", range_phrase(summary.range))).key("usage-models-empty");
    }
    let cell = l.ty.body;
    let head = type_::CAPTION_MEDIUM;
    let tnum = l.ty.body.features("'tnum' 1");
    let rows: Vec<[String; 5]> = summary
        .models
        .iter()
        .map(|m| {
            let tokens = total_tokens(&m.tokens);
            [
                format!("{}%", share_of(m, summary)),
                usage::number(m.turns as f64),
                if tokens == 0 { "—".to_owned() } else { compact_count(tokens) },
                cached_text(m),
                paid_by(m),
            ]
        })
        .collect();
    let width = |words: &str, style: TextStyle| rune::text::content_widths(words, &[], style).1.ceil();
    let heads = ["Share of turns", "Turns", "Tokens", "Cached", "Paid by"];
    // `table-layout: auto`: each column as wide as its widest cell; the model's column takes what is left.
    let mut widths = [0.0f32; 5];
    for (i, h) in heads.iter().enumerate() {
        widths[i] = width(h, head);
    }
    for r in &rows {
        // The share cell: the 72 bar, 8, and its figure at least 30 wide.
        widths[0] = widths[0].max(72.0 + 8.0 + width(&r[0], tnum).max(30.0));
        for i in 1..5 {
            widths[i] = widths[i].max(width(&r[i], if i == 4 { cell } else { tnum }));
        }
    }
    // Every cell but the last carries 12 on its right (`padding: … 12px … 0`; `:last-child { padding-right: 0 }`).
    let pad = |i: usize| if i == 4 { 0.0 } else { 12.0 };
    let number = |i: usize| (1..=3).contains(&i);
    let mut table = col().key("usage-models-table").w_full();
    let mut th = row().w_full().pb(8.0).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(text("Model".to_owned()).font(head).color(l.c("text-muted")).grow(1.0).shrink().w(0.0).pr(12.0));
    for (i, h) in heads.iter().enumerate() {
        let words = text((*h).to_owned()).font(head).color(l.c("text-muted"));
        th = th.child(row().w(widths[i] + pad(i)).pr(pad(i)).child(if number(i) { row().w_full().justify_end().child(words) } else { words }));
    }
    table = table.child(th.key("usage-models-head"));
    let last = summary.models.len() - 1;
    for (n, (m, r)) in summary.models.iter().zip(&rows).enumerate() {
        let share = share_of(m, summary);
        let runtime = if locust_core::carry_on::display_name(&m.runtime) != m.runtime { locust_core::carry_on::display_name(&m.runtime).to_owned() } else { m.runtime.clone() };
        let model = row().grow(1.0).shrink().w(0.0).pr(12.0).gap(8.0).center_y()
            .children(crate::look::controls::agent_mark(l, &m.runtime, 14.0, l.c("text-secondary")))
            .child(text(locust_core::teammate_tooltip::model_display_name(&m.runtime, &m.model)).key(format!("usage-model-{n}-name")).font(cell).color(l.c("text-primary")).shrink().truncate().help(m.model.clone()))
            .child(text(runtime).key(format!("usage-model-{n}-runtime")).font(type_::CAPTION).color(l.c("text-muted")));
        let mut tr = row().w_full().py(10.0).center_y().key(format!("usage-model-{n}")).child(model);
        if n != last {
            tr = tr.border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"));
        }
        // `.lc-usage__share`: the bar (72 by 5, radius 3, on the card edge; secondary fill), 8, the muted figure.
        tr = tr.child(row().w(widths[0] + pad(0)).pr(pad(0)).gap(8.0).center_y()
            .child(el().key(format!("usage-model-{n}-share")).w(72.0).h(5.0).radius(3.0).clip_rounded(3.0).fill(l.c("border-card"))
                .child(el().w_frac(share as f32 / 100.0).h(5.0).radius(3.0).fill(l.c("text-secondary"))))
            .child(text(r[0].clone()).font(tnum).color(l.c("text-muted")).min_w(30.0)));
        for i in 1..5 {
            let words = text(r[i].clone()).key(format!("usage-model-{n}-c{i}")).font(if number(i) { tnum } else { cell }).color(l.c("text-secondary"));
            tr = tr.child(row().w(widths[i] + pad(i)).pr(pad(i)).child(if number(i) { row().w_full().justify_end().child(words) } else { words }));
        }
        table = table.child(tr);
    }
    table
}

/// UsageDialog.tsx `Heatmap`, in the dialog's sizes (shell.css:24168-24267): 13px cells 3 apart, radius 3, months over
/// the weeks they start in and the legend 30 in from the left, Mon, Wed and Fri right-aligned in a 24-wide column 6
/// from the grid, a cell one of five heat tokens, today ringed in 1px of the focus edge, and each day's own tooltip.
#[cfg(test)]
pub(super) fn heatmap(summary: &usage::UsageSummary, p: &Palette) -> El {
    heatmap_drawn(&crate::look::controls::Look::new(p.dark), summary)
}

fn heatmap_drawn(l: &crate::look::controls::Look, summary: &usage::UsageSummary) -> El {
    const CELL: f32 = 13.0; // shell.css:24225-24226 `.lc-heat__cell { width: 13px; height: 13px }`
    const GAP: f32 = 3.0; // shell.css:24178 `column-gap: 3px`, :24202, :24212, :24218
    const RADIUS: f32 = 3.0; // shell.css:24227 `border-radius: 3px`
    const INDENT: f32 = 30.0; // shell.css:24180 / :24255 `margin-left: 30px`
    const WEEKDAYS_W: f32 = 24.0; // shell.css:24202 `width: 24px`
    const BODY_GAP: f32 = 6.0; // shell.css:24195 `.lc-heat__body { gap: 6px }`
    let columns = usage::heat_columns(&summary.heatmap);
    let busiest = summary.heatmap.iter().map(|d| d.turns).max().unwrap_or(0);
    let shade = |level: u8| l.c(&format!("heat-{level}"));
    let cell = |level: u8| el().size(CELL, CELL).radius(RADIUS).fill(shade(level));
    let mut months = row().h(12.0).ml(INDENT).gap(GAP);
    let mut grid = row().gap(GAP);
    for (index, column) in columns.iter().enumerate() {
        months = months.child(el().w(CELL).child(text(column.month.clone().unwrap_or_default()).font(type_::HEAT_LABEL).color(l.c("text-muted")).no_wrap()));
        let mut week = col().gap(GAP).key(format!("heat-week-{index}"));
        for (at, day) in column.days.iter().enumerate() {
            week = week.child(match day {
                None => el().size(CELL, CELL).key(format!("heat-future-{index}-{at}")),
                Some(day) => {
                    let said = if day.turns == 0 { "nothing".to_owned() } else { usage::plural(day.turns, "turn") };
                    let tip = format!("{}: {said}", usage::day_label(&day.date));
                    let mut c = cell(usage::heat_level(day.turns, busiest)).key(format!("heat-cell-{}", day.date)).label(tip.clone()).help(tip);
                    if day.date == summary.today {
                        // `box-shadow: 0 0 0 1px var(--lc-focus-edge-box)`: a ring outside the cell.
                        c = c.child(el().key("heat-today").absolute(-1.0, -1.0).size(CELL + 2.0, CELL + 2.0).radius(RADIUS + 1.0).border(1.0, l.c("focus-edge-box")));
                    }
                    c
                }
            });
        }
        grid = grid.child(week);
    }
    let weekdays = col().gap(GAP).w(WEEKDAYS_W).children(["", "Mon", "", "Wed", "", "Fri", ""].into_iter().map(|d| {
        row().h(CELL).w_full().justify_end().center_y().child(text(d.to_owned()).font(type_::HEAT_WEEKDAY).color(l.c("text-muted")))
    }));
    // `.lc-heat__legend`: Less, 4, the five shades 3 apart, 4, More.
    let mut legend = row().ml(INDENT).gap(GAP).center_y().key("heat-legend")
        .child(text("Less".to_owned()).font(type_::HEAT_LABEL).color(l.c("text-muted")).mr(4.0));
    for level in 0..=4u8 {
        legend = legend.child(cell(level).key(format!("heat-legend-{level}")));
    }
    legend = legend.child(text("More".to_owned()).font(type_::HEAT_LABEL).color(l.c("text-muted")).ml(4.0));
    col()
        .gap(6.0)
        .key("usage-heatmap")
        .role("img")
        .label(format!("Turns a day over the last twelve weeks; the busiest day had {}.", usage::plural(busiest, "turn")))
        .child(months)
        .child(row().gap(BODY_GAP).child(weekdays).child(grid))
        .child(legend)
}

pub(super) fn scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    let turns = demo_turns();
    let summary = usage_summary(&turns, UsageRange::Days30, chrono::Local::now());
    s.usage_panel = Panel {
        open: true,
        range: UsageRange::Days30,
        held: vec![(UsageRange::Days30, summary.clone())],
        summary: Some(Ok(summary)),
        readings: vec![("codex".into(), "5-hour window 40% used · week window 22% left".into())],
        loading: false,
    };
}

pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

fn demo_turns() -> Vec<UsageTurn> {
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
        assert!(!crate::usage::usage_line_facts(summary).is_empty());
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
#[path = "usage_dialog_look_tests.rs"]
mod usage_dialog_look_tests;

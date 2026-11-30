//! An agent's card, drawn (Electron `AgentMark.tsx`'s `AgentCard`, and the model chip in `Composer.tsx`): over the chat
//! box's model chip on hover, above it and aligned to its right edge, because the chip sits at the window's right. The
//! card's content is `locust_core::agent_card`; this draws it and keeps the readings it draws.
//!
//! The readings are the ledger's, read off the window's thread once the pointer first rests on a chip.

use super::*;
use locust_core::agent_card::{AgentCard, CardWindow, Tone, agent_card, chip_version, ready_state};

/// Read every account's latest usage reading, once per ask.
pub(super) fn request(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    if s.usage_readings_job.is_pending() {
        return;
    }
    s.usage_readings_job.request(store, |store| locust_core::usage_ledger::usage_windows(&store));
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(readings) = s.usage_readings_job.take() else { return false };
    s.usage_readings = readings;
    true
}

/// The card over the model chip, or None: no reading for this account, or the picker is open (it opens in the same
/// place) -- Electron draws it for neither.
pub(super) fn chip_card(s: &State, l: &crate::look::controls::Look, runtime: &str, account: Option<&str>) -> Option<El> {
    if !s.chip_hover || s.model_menu.is_some() {
        return None;
    }
    let key = locust_core::agent_accounts::usage_key(runtime, account);
    let reading = s.usage_readings.get(&key)?;
    let version = s.home.boot.probes.iter().find(|p| p.id == runtime).and_then(|p| p.version.as_deref()).map(chip_version);
    let now = chrono::Utc::now();
    let card = agent_card(locust_core::carry_on::display_name(runtime), &ready_state(version.as_deref()), Some(reading), now);
    Some(draw(l, runtime, &card, reading, now).key("model-chip-card").anchored_fit("model-chip", rune::Side::Top, rune::Align::End, 8.0))
}

/// `.lc-agentcard`: 232 wide, the raised fill, a card edge and the pending shadow; a head (the mark, the name and under
/// it the state), a block for each window, and the reading's source.
fn draw(l: &crate::look::controls::Look, runtime: &str, card: &AgentCard, said: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    let mut head = row().gap(8.0).center_y();
    if let Some(mark) = crate::look::controls::agent_mark(l, runtime, 16.0, l.c("text-secondary")) {
        head = head.child(mark);
    }
    head = head.child(
        col()
            .grow(1.0)
            .shrink()
            .gap(1.0)
            .child(text(card.name.clone()).font(l.ty.control).color(l.c("text-primary")).truncate())
            .child(text(card.state.clone()).font(l.ty.body).color(l.c("text-muted")).truncate()),
    );
    let mut body = col().w(232.0).px(12.0).pt(10.0).pb(11.0).gap(9.0).radius(l.t.px("radius-card")).fill(l.c("bg-raised")).border(1.0, l.c("border-card")).child(head);
    if !card.windows.is_empty() {
        body = body.child(usage_meters(l, MeterReading::Card(said, card), now));
    }
    body
}

/// shell.css `.lc-agentcard__fill`: a usage bar in the app's own tones, quiet, amber from 80% (`is-pressing`), red when
/// spent (`is-spent`).
pub(crate) fn bar_colour(l: &crate::look::controls::Look, tone: Tone) -> Color {
    match tone {
        Tone::Spent => l.c("red"),
        Tone::Pressing => l.c("amber"),
        Tone::Calm => l.c("text-secondary"),
    }
}

pub(crate) enum MeterReading<'a> {
    Inline(&'a str),
    Card(&'a str, &'a AgentCard),
}

impl<'a> From<&'a str> for MeterReading<'a> {
    fn from(said: &'a str) -> Self {
        Self::Inline(said)
    }
}

/// UsageMeters.tsx: one meter per window and the whole reading as its tooltip. Inline (Settings > AI agents' rows and
/// the added accounts) it is `.lc-meters`' small table; the chip card gives each meter one line across its width and
/// keeps the runtime's reading source and reset time.
pub(crate) fn usage_meters<'a>(
    l: &crate::look::controls::Look,
    reading: impl Into<MeterReading<'a>>,
    now: chrono::DateTime<chrono::Utc>,
) -> El {
    let (said, card) = match reading.into() {
        MeterReading::Inline(said) => return inline_meters(l, said, now),
        MeterReading::Card(said, card) => (said, card),
    };
    let mut meters = col().w_full().gap(9.0).key("usage-meters").help(locust_core::usage_words::usage_window_sentence(said, now));
    for (i, window) in card.windows.iter().enumerate() {
        let meter_key = format!("usage-meter-{i}");
        let name = text(card_label(window.label()))
            .key(format!("{meter_key}-name")).font(l.ty.body).color(l.c("text-secondary"));
        let mut meter = col().w_full().gap(3.0).key(&meter_key);
        match window {
            CardWindow::Reset { .. } => {
                meter = meter.child(name).child(
                    text(window.reset_since().unwrap_or_default()).font(l.ty.body).color(l.c("text-muted"))
                );
            }
            CardWindow::Bar { value, fill, tone, .. } => {
                let colour = bar_colour(l, *tone);
                let figure = text(value.clone()).key(format!("{meter_key}-figure")).font(l.ty.body).color(colour);
                let fraction = (*fill).min(100) as f32 / 100.0;
                let bar = el().h(4.0).radius(2.0).fill(l.c("border-hairline")).a11y_hidden()
                    .child(el().w_frac(fraction).h(4.0).radius(2.0).fill(colour));
                meter = meter
                    .child(row().gap(8.0).child(name.grow(1.0).shrink().truncate()).child(figure))
                    .child(bar.w_full())
                    .children(window.resets_line().map(|said| text(said).font(l.ty.body).color(l.c("text-muted"))));
            }
        }
        meters = meters.child(meter);
    }
    meters.children(card.read.clone().map(|read| {
        text(read).key("usage-meters-read").font(l.ty.body).color(l.c("text-muted")).wrap()
    }))
}

/// shell.css `.lc-meter__figure` (24586): Geist Mono at `--lc-text-mono-caption`, tabular figures, on the line height
/// the page inherits from `body` (shell.css:29 `line-height: var(--lc-leading-prose)`).
pub(crate) fn meter_figure_type(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.ty.mono.size;
    l.ty.mono.features("'tnum' 1").lh(size * type_::LEADING)
}

/// shell.css `.lc-meter.is-pressing .lc-meter__figure` / `.is-spent` (24597-24607): the figure's own ink, lighter than
/// the bar in dark and darker in light; muted while the window is calm (`.lc-meter__figure`).
pub(crate) fn meter_figure_ink(l: &crate::look::controls::Look, tone: Tone) -> Color {
    match tone {
        Tone::Spent => l.c("red-text"),
        Tone::Pressing => l.c("amber-text"),
        Tone::Calm => l.c("text-muted"),
    }
}

/// `.lc-meters` (shell.css:24549-24555): a grid of `max-content 44px max-content`, 3 between rows and 10 across, 3 above.
/// Each `.lc-meter` is `display: contents`, so the windows' names share one column, the bars start after the longest
/// name and the figures after them. Rune has no max-content grid, so the columns are each as wide as their widest cell.
const METERS_BAR_W: f32 = 44.0; // shell.css:24551 `grid-template-columns: max-content 44px max-content`, :24572 `.lc-meter__bar { width: 44px }`
const METERS_ROW_GAP: f32 = 3.0; // shell.css:24553 `gap: 3px 10px`
const METERS_COL_GAP: f32 = 10.0; // shell.css:24553 `gap: 3px 10px`
const METERS_TOP: f32 = 3.0; // shell.css:24554 `margin-top: 3px`
const METER_BAR_H: f32 = 4.0; // shell.css:24573 `height: 4px`
const METER_BAR_RADIUS: f32 = 2.0; // shell.css:24575 `border-radius: 2px`

fn inline_meters(l: &crate::look::controls::Look, said: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    use locust_core::usage_words::{ReadOf, usage_read_of, usage_window_label, usage_window_sentence};

    let card = agent_card("", "", Some(said), now);
    // `.lc-meter__name`: `--lc-text-description`, secondary, on the inherited body line. The figure: mono caption, tabular.
    let name_type = type_::BODY;
    let figure_type = meter_figure_type(l);
    let labels: Vec<String> = card.windows.iter().map(|w| card_label(w.label())).collect();
    let figures: Vec<Option<String>> = card
        .windows
        .iter()
        .map(|w| match w {
            CardWindow::Reset { .. } => None,
            // UsageMeters.tsx:38: `${remaining ?? max(0, 100 - percent)}% left`.
            CardWindow::Bar { value, fill, .. } => {
                Some(if value.ends_with(" left") { value.clone() } else { format!("{}% left", 100u32.saturating_sub(*fill)) })
            }
        })
        .collect();
    let widest = |words: &mut dyn Iterator<Item = &str>, style: rune::TextStyle| {
        words.map(|w| rune::text::content_widths(w, &[], style).1.ceil()).fold(0.0f32, f32::max)
    };
    let name_w = widest(&mut labels.iter().map(String::as_str), name_type);
    let figure_w = widest(&mut figures.iter().flatten().map(String::as_str), figure_type);
    // A reset window's words take the bar's place too (`.lc-meter.is-reset .lc-meter__figure { grid-column: 2 / -1 }`).
    let tail_w = METERS_BAR_W + METERS_COL_GAP + figure_w;

    let mut meters = col().gap(METERS_ROW_GAP).mt(METERS_TOP).key("usage-meters").help(usage_window_sentence(said, now));
    for (i, window) in card.windows.iter().enumerate() {
        let meter_key = format!("usage-meter-{i}");
        let name = text(labels[i].clone()).key(format!("{meter_key}-name")).font(name_type).color(l.c("text-secondary")).w(name_w);
        let mut meter = row().gap(METERS_COL_GAP).center_y().key(&meter_key).child(name);
        match window {
            CardWindow::Reset { .. } => {
                // UsageMeters.tsx:27: "reset since", in secondary; the reset time is the tooltip's.
                meter = meter.child(
                    text("reset since").key(format!("{meter_key}-figure")).font(figure_type).color(l.c("text-secondary")).w(tail_w.max(METERS_BAR_W)),
                );
            }
            CardWindow::Bar { fill, tone, .. } => {
                let fraction = (*fill).min(100) as f32 / 100.0;
                let bar = el()
                    .key(format!("{meter_key}-bar"))
                    .w(METERS_BAR_W)
                    .h(METER_BAR_H)
                    .radius(METER_BAR_RADIUS)
                    .clip_rounded(METER_BAR_RADIUS)
                    .fill(l.c("border-card"))
                    .a11y_hidden()
                    .child(el().key(format!("{meter_key}-fill")).w_frac(fraction).h(METER_BAR_H).radius(METER_BAR_RADIUS).fill(bar_colour(l, *tone)));
                let figure = text(figures[i].clone().unwrap_or_default())
                    .key(format!("{meter_key}-figure"))
                    .font(figure_type)
                    .color(meter_figure_ink(l, *tone))
                    .w(figure_w);
                meter = meter.child(bar).child(figure);
            }
        }
        meters = meters.child(meter);
    }
    // `.lc-meters__read`: its own row across every column, mono caption, muted.
    let read = usage_read_of(said).map(|read| {
        let at = match read {
            ReadOf::Run(at) | ReadOf::Account(at) => at,
        };
        format!("as of {}", usage_window_label(&at, now))
    });
    meters.children(read.map(|read| text(read).key("usage-meters-read").font(figure_type).color(l.c("text-muted"))))
}

/// AgentMark.tsx's `cardLabel`: a window on the card is named without a trailing " window", first letter capital, so
/// "5-hour window" reads "5-hour" and "weekly window" reads "Weekly".
pub(crate) fn card_label(name: &str) -> String {
    let short = name.strip_suffix(" window").unwrap_or(name);
    let mut chars = short.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
#[path = "agent_card_ui_meters_tests.rs"]
mod meters_tests;

#[cfg(test)]
#[path = "agent_usage_parity_tests.rs"]
mod agent_usage_parity_tests;

#[cfg(test)]
#[path = "usage_meters_grid_tests.rs"]
mod usage_meters_grid_tests;

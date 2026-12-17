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
    Some(crate::window_glass::frosted_surface(s, l.dark, draw(l, runtime, &card, reading, now)).key("model-chip-card").anchored_fit("model-chip", rune::Side::Top, rune::Align::End, 8.0).a11y_hidden())
}

/// FirstLaunch.tsx:675–690 and AgentMark.tsx:32–39: a mark names its own account's reading.
pub(super) fn home_mark(
    s: &State,
    l: &crate::look::controls::Look,
    found: &locust_core::agents::Found,
    anchor: &str,
    show: bool,
) -> (String, Option<El>) {
    let key = locust_core::agent_accounts::usage_key(&found.id, None);
    let reading = s.usage_readings.get(&key).map(String::as_str);
    let version = found.version.as_deref().map(chip_version);
    let state = ready_state(version.as_deref());
    let now = s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis)
        .unwrap_or_else(chrono::Utc::now);
    let said = locust_core::agent_card::mark_said(&found.display_name, &state, reading, now);
    let card = show.then(|| {
        let card = agent_card(&found.display_name, &state, reading, now);
        crate::window_glass::frosted_surface(s, l.dark, draw(l, &found.id, &card, reading.unwrap_or_default(), now))
            .key(format!("{anchor}-details")).anchored_fit(anchor, rune::Side::Top, rune::Align::Center, 8.0)
            .a11y_hidden()
    });
    (said, card)
}

/// `.lc-agentcard`: 232 wide, the raised fill, a card edge and the pending shadow; a head (the mark, the name and under
/// it the state), a block for each window, and the reading's source.
fn draw(l: &crate::look::controls::Look, runtime: &str, card: &AgentCard, said: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    // AgentMark's head: shell.css:6849–6880 at Electron 3f8b2e0b2.
    let state_font = crate::look::type_::SIDEBAR_MONO_CAPTION;
    let name_font = crate::look::type_::TITLE.lh(l.ty.body.size * crate::look::type_::LEADING);
    let mut head = row().gap(8.0).center_y();
    if let Some(mark) = crate::look::controls::agent_mark(l, runtime, 16.0, l.c("text-secondary")) {
        head = head.child(mark);
    }
    head = head.child(
        col()
            .grow(1.0)
            .shrink()
            .gap(1.0)
            .child(text(card.name.clone()).key("agent-card-name")
                .font(name_font).color(l.c("text-name")).truncate())
            .child(text(card.state.clone()).key("agent-card-state")
                .font(state_font.lh(state_font.size * crate::look::type_::LEADING))
                .color(l.c("green-text")).truncate()),
    );
    let mut body = col().w(232.0).px(12.0).pt(10.0).pb(11.0).gap(9.0).radius(l.t.px("radius-card")).fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout().child(head);
    for shadow in l.t.shadows("shadow-pending") {
        body = body.box_shadow(shadow);
    }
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

/// UsageMeters.tsx: one meter per window and the whole reading as its tooltip. The chip card gives each meter
/// one line across its width and keeps the runtime's reading source and reset time.
pub(crate) fn usage_meters<'a>(
    l: &crate::look::controls::Look,
    reading: impl Into<MeterReading<'a>>,
    now: chrono::DateTime<chrono::Utc>,
) -> El {
    use locust_core::usage_words::{ReadOf, usage_read_of, usage_window_label, usage_window_sentence};

    let inline_card;
    let (said, card, inline) = match reading.into() {
        MeterReading::Inline(said) => {
            inline_card = agent_card("", "", Some(said), now);
            (said, &inline_card, true)
        }
        MeterReading::Card(said, card) => (said, card, false),
    };
    let mut meters = if inline {
        row().flex_wrap().gap(10.0).center_y()
    } else {
        col().w_full().gap(9.0)
    }.key("usage-meters").help(usage_window_sentence(said, now));

    // Unlike the inline settings meters, the card has its own types and ink. In particular only the figure is mono;
    // reset/read captions have the same size but inherit the UI font (shell.css:6894–6945 at Electron 3f8b2e0b2).
    let caption = crate::look::type_::SIDEBAR_CAPTION;
    let card_caption = caption.lh(caption.size * crate::look::type_::LEADING);
    let figure_font = card_caption.mono().features("'tnum' 1");
    for (i, window) in card.windows.iter().enumerate() {
        let meter_key = format!("usage-meter-{i}");
        let label = window.label();
        let label = if inline { label.strip_suffix(" window").unwrap_or(label).to_owned() } else { card_label(label) };
        let name = text(label)
            .key(format!("{meter_key}-name"))
            .font(if inline { l.ty.body } else { l.ty.body.lh(l.ty.body.size * crate::look::type_::LEADING) })
            .color(l.c("text-secondary"));
        let mut meter = if inline { row().gap(6.0).center_y() } else { col().w_full().gap(4.0) };
        meter = meter.key(&meter_key);
        match window {
            CardWindow::Reset { .. } => {
                meter = meter.child(name).child(
                    text(window.reset_since().unwrap_or_default())
                        .font(if inline { l.ty.body } else { card_caption })
                        .color(l.c(if inline { "text-muted" } else { "text-secondary" }))
                );
            }
            CardWindow::Bar { value, fill, tone, .. } => {
                let colour = bar_colour(l, *tone);
                let figure = if inline && !value.ends_with(" left") {
                    format!("{}% left", 100u32.saturating_sub(*fill))
                } else {
                    value.clone()
                };
                let figure = text(figure).key(format!("{meter_key}-figure"))
                    .font(if inline { l.ty.body } else { figure_font })
                    .color(if inline { colour } else { l.c("text-secondary") });
                let fraction = (*fill).min(100) as f32 / 100.0;
                let bar = el().key(format!("{meter_key}-track")).h(4.0).radius(crate::look::shape::USAGE_METER_TRACK)
                    .fill(l.c(if inline { "border-hairline" } else { "border-card" })).a11y_hidden()
                    .child(el().key(format!("{meter_key}-fill")).w_frac(fraction).h(4.0).radius(crate::look::shape::USAGE_METER_FILL).fill(colour));
                meter = if inline {
                    meter.child(name).child(bar.w(48.0)).child(figure)
                } else {
                    meter
                        .child(row().gap(8.0).items_baseline().child(name.grow(1.0).shrink().truncate()).child(figure))
                        .child(bar.w_full())
                        .children(window.resets_line().map(|said| text(said).font(card_caption).color(l.c("text-muted"))))
                };
            }
        }
        meters = meters.child(meter);
    }

    let read = if inline {
        usage_read_of(said).map(|read| {
            let at = match read {
                ReadOf::Run(at) | ReadOf::Account(at) => at,
            };
            format!("as of {}", usage_window_label(&at, now))
        })
    } else {
        card.read.clone()
    };
    meters.children(read.map(|read| {
        let read = text(read).key("usage-meters-read").color(l.c("text-muted")).wrap();
        if inline {
            read.font(l.ty.body)
        } else {
            let font = card_caption.lh(caption.size * 1.4);
            // CSS ch is the advance of the zero in the current face, not a pixel constant.
            let zero = rune::text::measure("0", &[], font, None).0;
            read.font(font).max_w(30.0 * zero).mt(4.0)
        }
    }))
}

// UsageMeters.tsx:16–41; shell.css:24563–24634. This is the three-column
// Settings-row presentation. The named-account cards keep their existing flow.
const SETTINGS_METER_TOP: f32 = 3.0;
const SETTINGS_METER_ROW_GAP: f32 = 3.0;
const SETTINGS_METER_COLUMN_GAP: f32 = 10.0;
const SETTINGS_METER_BAR_WIDTH: f32 = 44.0;
const SETTINGS_METER_BAR_HEIGHT: f32 = 4.0;

pub(super) fn settings_meters(l: &crate::look::controls::Look, said: &str, now: chrono::DateTime<chrono::Utc>) -> El {
    use locust_core::usage_words::{ReadOf, usage_read_of, usage_window_label, usage_window_sentence, usage_windows_of};

    let windows = usage_windows_of(said, now);
    let windows: Vec<_> = windows.iter().map(|w| (card_label(&w.name), w)).collect();
    let leading = crate::look::type_::LEADING;
    let name_font = l.ty.body.lh(l.ty.body.size * leading);
    let mono = l.ty.mono.lh(l.ty.mono.size * leading);
    let figure_font = mono.features("'tnum' 1");
    let name_width = windows.iter().map(|(label, _)| rune::text::measure(label, &[], name_font, None).0).fold(0.0f32, f32::max);
    let mut meters = col().mt(SETTINGS_METER_TOP).gap(SETTINGS_METER_ROW_GAP)
        .help(usage_window_sentence(said, now));
    for (i, (label, window)) in windows.into_iter().enumerate() {
        let key = format!("settings-meter-{i}");
        let name = text(label).key(format!("{key}-name")).font(name_font)
            .color(l.c("text-secondary")).w(name_width);
        let row = row().gap(SETTINGS_METER_COLUMN_GAP).center_y().child(name).key(&key);
        if window.expired {
            meters = meters.child(row.child(
                text("reset since").key(format!("{key}-figure")).font(figure_font).color(l.c("text-secondary"))
            ));
            continue;
        }
        let tone = locust_core::agent_card::tone_of(window.percent);
        let figure_ink = l.c(match tone {
            Tone::Calm => "text-muted",
            Tone::Pressing => "amber-text",
            Tone::Spent => "red-text",
        });
        let bar = el().key(format!("{key}-track")).size(SETTINGS_METER_BAR_WIDTH, SETTINGS_METER_BAR_HEIGHT)
            .radius(crate::look::shape::USAGE_METER_TRACK).fill(l.c("border-card")).a11y_hidden()
            .child(el().key(format!("{key}-fill"))
                .w_frac(window.percent.min(100) as f32 / 100.0).h(SETTINGS_METER_BAR_HEIGHT)
                .radius(crate::look::shape::USAGE_METER_FILL).fill(bar_colour(l, tone)));
        let remaining = window.remaining.unwrap_or(100u32.saturating_sub(window.percent));
        meters = meters.child(row.child(bar).child(
            text(format!("{remaining}% left")).key(format!("{key}-figure")).font(figure_font).color(figure_ink)
        ));
    }
    meters.children(usage_read_of(said).map(|read| {
        let at = match read {
            ReadOf::Run(at) | ReadOf::Account(at) => at,
        };
        text(format!("as of {}", usage_window_label(&at, now)))
            .key("settings-meters-read").font(mono).color(l.c("text-muted"))
    }))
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
#[path = "agent_mark_port_tests.rs"]
mod agent_mark_port_tests;

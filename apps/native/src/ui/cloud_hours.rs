//! Local cloud-hours readout. Deliberately not mounted until the cloud-computer
//! provider is reviewed. The caller supplies an external-link handler and the
//! host's short local date format; this component cannot contact GitHub.
use chrono::{DateTime, Local};
use locust_core::cloud_turns::CloudUsage;
use rune::{El, Span, TextStyle, col, el, rich, row, text};

const FREE_HOURS: f64 = 60.0; // shared/cloud-computer.ts:145.
const PRO_HOURS: u32 = 90; // shared/cloud-computer.ts:146.
const USAGE_PAGE: &str = "https://github.com/settings/billing/summary"; // shared/cloud-computer.ts:151.
const EXACT: &str = "Exact hours on GitHub"; // CloudComputers.tsx:33.
const NOTE: &str = "Locust counts its own time there: its turns, sign-ins and changes, and the 10 minutes each computer stays on after. Your own terminal there and your other codespaces count only on GitHub."; // CloudComputers.tsx:39.

/// CloudComputers.tsx:27–40,168–177; render only supplied data and never open
/// anything unaided. In Settings, pass the recorded report only when a nonempty
/// computer listing is present. Match the host locale's abbreviated month/day.
pub(super) fn view<S: 'static>(
    usage: Option<&CloudUsage>,
    dark: bool,
    short_local_date: impl FnOnce(DateTime<Local>) -> String,
    open_external: fn(&mut S, &'static str),
) -> Option<El> {
    let usage = usage?;
    let l = crate::look::controls::Look::new(dark);
    let t = l.t;
    let leading: f32 = t.raw("leading-prose").parse().expect("unitless prose leading");
    let description = t.px("text-description");
    let body = t.px("text-body");
    let mono = t.px("text-mono-label");
    let tracking: f32 = t.raw("tracking-label").trim_end_matches("em").parse().expect("label tracking in em");
    let normal = TextStyle::new(description, 400.0).lh(description * leading);
    let label = TextStyle::new(mono, 400.0).mono().lh(mono * leading).tracking(mono * tracking);
    // shell.css:11272–11288 ghost button with .lc-cloudhours__exact description override (:22940).
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let exact = row().key("cloud-hours-exact").role("button").label(EXACT).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer)
        .h(32.0).px(15.0).center().radius(t.px("radius-control")).border(1.0, l.c("border-strong"))
        .hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border")).hover_motion(hover, hover)
        .child(text(EXACT).font(normal).color(l.c("text-secondary")))
        .on_press(move |state: &mut S| open_external(state, USAGE_PAGE));
    let lead = format!("About {}", usage.words);
    let line = format!("{lead} of the {FREE_HOURS} GitHub includes free, or {PRO_HOURS} with Pro");
    let emphasis = Span::new(0, lead.len()).size(body).weight(500.0).color(l.c("text-primary"));
    let share = (usage.hours / FREE_HOURS).min(1.0).max(if usage.hours > 0.0 { 0.01 } else { 0.0 });
    let spoken = (usage.hours * 10.0).round() / 10.0;
    let mut note = NOTE.to_owned();
    if let Some(since) = usage.since.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok()) {
        note.push_str(&format!(" Counted since {}.", short_local_date(since.with_timezone(&Local))));
    }
    // shell.css:22938–22946; tokens.css:500,545,566–585. Meter is clipped to
    // a six-point track and uses one percent minimum only when positive.
    const TRACK_HEIGHT: f32 = 6.0;
    const TRACK_RADIUS: f32 = 3.0;
    const CARD_BORDER: f32 = 1.0; // CSS borders participate in layout; Rune paints its border over the box.
    Some(col().key("cloud-hours").role("region").label("Locust's hours on its cloud computers this month")
        .w_full().gap(t.px("space-3")).px(t.px("space-6") + CARD_BORDER).py(t.px("space-5") + CARD_BORDER)
        .border(CARD_BORDER, l.c("border-card")).radius(t.px("radius-card")).fill(l.c("bg-raised"))
        .child(row().key("cloud-hours-head").w_full().min_h(24.0).gap(t.px("space-4")).center_y()
            .child(text("THIS MONTH").key("cloud-hours-label").font(label).color(l.c("text-muted")).grow(1.0))
            .child(exact))
        .child(rich(line, vec![emphasis]).key("cloud-hours-line").role("paragraph")
            .font(normal.features("'tnum' 1")).color(l.c("text-secondary")).w_full().wrap())
        .child(row().key("cloud-hours-meter").role("meter").label("Hours used this month")
            .range_value(spoken, 0.0, FREE_HOURS).w_full().h(TRACK_HEIGHT)
            .radius(TRACK_RADIUS).fill(l.c("bg-control")).clip_rounded(TRACK_RADIUS)
            .child(el().key("cloud-hours-meter-fill").a11y_hidden().w_frac(share as f32)
                .h(TRACK_HEIGHT).radius(TRACK_RADIUS).fill(l.c("green"))))
        .child(text(note).key("cloud-hours-note").role("paragraph").font(normal).color(l.c("text-muted"))
            .w_full().wrap().pretty_lines()))
}

#[cfg(test)]
#[path = "cloud_hours_tests.rs"]
mod tests;

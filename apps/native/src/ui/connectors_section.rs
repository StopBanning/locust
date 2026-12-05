//! Settings › Connectors › "Connectors" (Electron `ConnectorHealth.tsx`, W8, 0.567): the connectors this machine has,
//! read from the person's Claude Code (`claude mcp list`), each one's state in words and what to do, when it last
//! worked, and Copy report for someone helping. Check again asks again; the reading is held for five minutes.

use super::*;
use crate::look::controls::{self, Look, Tone};
use locust_core::connector_reader::{self, Connector};

#[derive(Default)]
pub(super) struct Card {
    pub connectors: Option<Vec<Connector>>,
    pub reading: bool,
    pub notice: Option<String>,
    /// "Add a connector": the form, what each agent said, and Undo.
    pub add: crate::add_connector::Form,
    /// A window test reads only what that window's own fake gives it.
    #[cfg(test)]
    pub(super) reader: Option<std::sync::Arc<connector_reader::Reader>>,
    #[cfg(test)]
    clock_ms: Option<i64>,
}

// The pre-existing window drive supplies a fake before it constructs its State. Hand it over once on
// that test's own thread rather than replacing the process's shared connector reader.
#[cfg(test)]
thread_local! {
    static NEXT_READER: std::cell::RefCell<Option<std::sync::Arc<connector_reader::Reader>>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(test)]
pub(super) fn use_reader(reader: std::sync::Arc<connector_reader::Reader>) {
    NEXT_READER.with(|next| next.replace(Some(reader)));
}

fn now_ms(_card: &Card) -> i64 {
    #[cfg(test)]
    if let Some(ms) = _card.clock_ms {
        return ms;
    }
    chrono::Utc::now().timestamp_millis()
}

/// Read the connectors off the window's thread. A successful add or remove counts the held reading as stale.
pub(super) fn request(s: &mut State, fresh: bool) {
    crate::add_connector::request_installed(s);
    request_health(s, fresh);
}

fn request_health(s: &mut State, invalidate: bool) {
    if s.connectors_job.is_pending() || (s.connectors.reading && !invalidate) {
        return;
    }
    #[cfg(test)]
    if s.connectors.reader.is_none() {
        s.connectors.reader = NEXT_READER.with(|next| next.take());
    }
    #[cfg(test)]
    let Some(reader) = s.connectors.reader.clone() else {
        return;
    };
    #[cfg(not(test))]
    let reader = connector_reader::shared();
    s.connectors.reading = true;
    s.connectors_job.request(invalidate, move |invalidate| {
        if invalidate {
            reader.forget();
        }
        reader.refresh()
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    let added = crate::add_connector::poll(s);
    added | match s.connectors_job.take() {
        Some(found) => {
            s.connectors.connectors = Some(found);
            s.connectors.reading = false;
            true
        }
        None => false,
    }
}

fn copy_report(s: &mut State, tx: &mut Tx) {
    // The list can become unavailable after the still-enabled control was drawn.
    let Some(all) = s.connectors.connectors.as_deref() else {
        return;
    };
    let now = now_ms(&s.connectors);
    let iso = chrono::DateTime::from_timestamp_millis(now).expect("current time")
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let report = connector_reader::report(all, &iso, now);
    s.connectors.notice = Some("Report copied: names, states, timings and hosts only.".into());
    tx.copy(report.clone());
    tx.read_clipboard(move |s: &mut State, content, _| {
        s.connectors.notice = Some(if content.text() == report {
            "Report copied: names, states, timings and hosts only."
        } else {
            "The report could not be copied; your connectors are as listed above. Press Copy report again."
        }
        .into());
    });
}

/// shell.css:25730–25736, the max width of a Settings note is 58 zero glyphs in its own face.
fn note(l: &Look, words: impl Into<String>) -> El {
    let size = l.t.px("text-ask");
    let style = rune::TextStyle { size, ..type_::LABEL }.lh(size * 1.42);
    let ch = rune::text::measure("0", &[], style, None).0;
    text(words.into()).font(style).color(l.c("text-secondary")).max_w(ch * 58.0).wrap()
}

fn separator(l: &Look) -> El {
    col().w_full().h(1.0).fill(l.c("border-hairline"))
}

fn connector_row(c: &Connector, l: &Look, now: i64) -> El {
    // shell.css:7790–7835, 13254–13259, 26142–26175: unboxed 112px / flexible / auto grid with its detail
    // spanning the last two columns. Line up the first text baseline, not the centers of their line boxes.
    let (state, _, tone) = connector_reader::state_words(c);
    let ink = l.c(match tone {
        "good" => "green-text",
        "red" => "red-text",
        _ => "amber-text",
    });
    let gap = l.t.px("space-4");
    let state_word = rune::TextStyle { weight: 500.0, ..type_::LABEL };
    // The status slot's text provides its baseline. The dot is the background decoration
    // (shell.css:26143–26175), not another baseline in the first grid track.
    let tone_dot = col().size(6.0, 6.0).radius(3.0).fill(ink)
        .absolute(0.0, state_word.line_height * 0.55 - 3.0)
        .key(format!("connector-{}-dot", c.name));
    let status = row().w(112.0)
        .key(format!("connector-{}-state", c.name))
        .child(text(state).label(state).font(state_word).color(ink).pl(12.0).exact_lines()
            .key(format!("connector-{}-state-word", c.name)))
        .child(tone_dot);
    let body_size = l.t.px("text-body");
    let name = text(c.name.clone())
        .font(rune::TextStyle { size: body_size, ..type_::BODY }.lh(body_size * type_::LEADING)).exact_lines()
        .color(l.c("text-primary"))
        .min_w(0.0)
        .grow(1.0)
        .shrink()
        .truncate()
        .key(format!("connector-{}-name", c.name));
    let place = text(connector_reader::where_it_lives(&c.location))
        .font(type_::BODY.mono()).exact_lines()
        .color(l.c("text-muted"))
        .key(format!("connector-{}-where", c.name));
    let mut words = col().w_full().gap(2.0).py(10.0)
        .child(row().w_full().gap(gap).items_baseline().child(status).child(name).child(place));
    if let Some(detail) = connector_reader::detail(c, now) {
        words = words.child(
            text(detail).font(type_::BODY).exact_lines().color(l.c("text-muted")).ml(112.0 + gap).wrap()
                .key(format!("connector-{}-detail", c.name)),
        );
    }
    col().w_full().key(format!("connector-{}", c.name)).child(words).child(separator(l))
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let card = &s.connectors;
    let l = Look::new(p.dark);
    // shell.css:7774–7779, 7837–7840, 13243–13246; this section is mounted in the Settings pane.
    let mut body = col().w_full().mt(l.t.px("space-6")).gap(l.t.px("space-4"))
        .key("connectors-health").label("Connectors on this machine");
    body = body.child(match &card.connectors {
        None => note(&l, if card.reading {
            "Reading your connectors…"
        } else {
            "Your connectors could not be read just now; your teammates keep the ones that last worked. Check again in a moment."
        }).key("connector-reading-note"),
        Some(all) if all.is_empty() => note(&l, "Your Claude Code has no connectors.").key("connector-empty-note"),
        Some(all) => {
            let now = now_ms(card);
            col().w_full().key("connector-health-list").child(separator(&l))
                .children(all.iter().map(|c| connector_row(c, &l, now)))
        }
    });
    // ConnectorHealth.tsx:66–73 uses a disabled .lc-button for each action. Check again uses the same cached
    // read as opening the pane (main/index.ts:5075–5082), rather than forcing a new Claude Code command.
    let check_label = if card.reading { "Checking…" } else { "Check again" };
    let check = controls::button(&l, check_label, Tone::Neutral, card.reading).key("connectors-check-again");
    let can_copy = card.connectors.is_some();
    let copy = controls::button(&l, "Copy report", Tone::Neutral, !can_copy).key("connectors-copy-report");
    body = body.child(
        row().gap(l.t.px("space-3"))
            .child(if card.reading { check } else { check.on_press(|s: &mut State| request_health(s, false)) })
            .child(if can_copy { copy.on_press_tx(copy_report) } else { copy }),
    );
    if let Some(notice) = &card.notice {
        body = body.child(note(&l, notice.clone()).key("connector-notice"));
    }
    body
}

#[cfg(test)]
#[path = "connectors_section_port_tests.rs"]
mod port_tests;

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
    // An Add/Undo succeeded while the old health read was out. Its answer
    // is not the new listing; ask once more when that worker returns.
    refresh_after_read: bool,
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
    // Opening the page looks for the agents too. After an add or a remove they are the same ones.
    if !fresh { crate::add_connector::request_installed(s); }
    request_health(s, fresh);
}

fn request_health(s: &mut State, invalidate: bool) {
    if s.connectors_job.is_pending() {
        s.connectors.refresh_after_read |= invalidate;
        return;
    }
    if s.connectors.reading && !invalidate { return; }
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
    s.connectors.refresh_after_read = false;
    s.connectors.reading = true;
    s.connectors_job.request(invalidate, move |invalidate| {
        if invalidate {
            reader.forget();
        }
        reader.refresh_checked()
    });
}

/// Share the window's existing connector reader instead of starting
/// another health-checker. This handler is executed on DeskHost's worker.
pub(super) fn register_desk_read(s:&State,handlers:&mut std::collections::HashMap<String,locust_core::desk_host::DeskHandler>,
    store:locust_core::store::Store,desk:crate::desk_reads::Shared){
    #[cfg(test)]
    let reader=s.connectors.reader.clone();
    #[cfg(not(test))]
    let reader=connector_reader::shared();
    #[cfg(not(test))]
    let _=s;
    handlers.insert("connectors:list".into(),std::sync::Arc::new(move|_,args|{
        if !args.is_empty(){return Err("That request was rejected.".into());}
        crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|{
            #[cfg(test)]
            let Some(reader)=reader.as_ref() else{return Err("That request was rejected.".into())};
            Ok(locust_core::desk_host::DeskValue::Json(reader.desk_list()))
        },"connectors:list")
    }));
}

pub(super) fn poll(s: &mut State) -> bool {
    let added = crate::add_connector::poll(s);
    added | match s.connectors_job.take() {
        Some(found) => {
            s.connectors.reading = false;
            if std::mem::take(&mut s.connectors.refresh_after_read) {
                request_health(s, true);
            } else {
                s.connectors.connectors = found;
            }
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

/// A paragraph in the health fold: the 12px note still has a block's 1em margins. Electron shell.css:25730–25736; ConnectorHealth.tsx:48,50,74 uses a paragraph.
fn note(l: &Look, words: impl Into<String>) -> El {
    crate::settings_panel::components::note(l, words).my(type_::LABEL.size)
}

fn separator(l: &Look) -> El {
    col().w_full().h(1.0).fill(l.c("border-hairline"))
}

/// shell.css:13243–13246, 26142–26175. The result receipts use the same ruled list and tone words.
pub(super) fn connector_status(l: &Look, key: &str, state: &str, tone: &str, inset_word: bool) -> El {
    let ink = l.c(match tone {
        "good" => "green-text",
        "amber" => "amber-text",
        "red" => "red-text",
        _ => "text-muted",
    });
    let face = rune::TextStyle { weight: 500.0, ..type_::LABEL };
    // The status word provides its baseline; the radial dot supplies no line box of its own.
    let word = text(state.to_owned()).label(state.to_owned()).font(face).color(ink).exact_lines()
        .key(format!("{key}-state-word"));
    // Health exposes the whole padded status element to the tree; receipts keep the inset word as its own node.
    row().w(112.0).key(format!("{key}-state"))
        .child(if inset_word { word.ml(12.0) } else { word.pl(12.0) })
        .child(col().size(6.0, 6.0).radius(crate::look::shape::CONNECTORS_SECTION_CONNECTOR_ROW_TONE_DOT).fill(ink)
            .absolute(0.0, face.line_height * 0.55 - 3.0).key(format!("{key}-dot")))
}

fn connector_row(c: &Connector, l: &Look, now: i64) -> El {
    // shell.css:7790–7835, 13254–13259: unboxed 112px / flexible / auto grid, with
    // its detail spanning the last two columns and the first lines aligned by baseline.
    let (state, _, tone) = connector_reader::state_words(c);
    let gap = l.t.px("space-4");
    let status = connector_status(l, &format!("connector-{}", c.name), state, tone, false);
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

const ASK_LEDE: &str = "Asking. A Claude Code teammate stops and asks before every connector call.";
const USE_LEDE: &str = "Not asking. A teammate may use any connector your Claude Code can reach, without asking.";
const ASK_NOTE: &str = "On. Every connector call raises an approval card first.";
const USE_NOTE: &str = "Off. Connectors you have are used without asking.";
const ASK_LABEL: &str = "Ask before every connector call";
const STOP_LABEL: &str = "Stop asking before connector calls";
const FOLD_KEY: &str = "connectors";

fn pane_open(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Connectors)
}

fn change_asking(s: &mut State, was_asking: bool, store_root: Option<&std::path::Path>) {
    if !pane_open(s) || s.settings_panel.settings.ask_connectors != was_asking {
        return;
    }
    let store = s.data.as_ref();
    if store.map(|store| store.root()) != store_root {
        return;
    }
    // App.tsx:9867–9872 writes only this preference, and a refused write keeps the prior state.
    let changed = store.ok_or_else(|| "Native data folder could not be determined.".to_owned())
        .and_then(|store| locust_core::workspace_settings::write_settings(
            store, &serde_json::json!({ "askConnectors": !was_asking }),
        ));
    match changed {
        Ok(saved) => {
            s.settings_panel.settings.ask_connectors = saved.ask_connectors;
            s.settings_panel.error.clear();
        }
        Err(e) => s.settings_panel.error = e,
    }
}

fn explanation(s: &State, l: &Look) -> El {
    // Screens.tsx:1395–1400,2654–2665; shell.css:12436–12469,13125–13131,25771–25778.
    let open = s.settings_panel.folds.is_open(FOLD_KEY);
    let summary = type_::LABEL;
    let colour = l.c("text-muted");
    // The pane-scoped rule at 25775 wins over the earlier hover color at 12461.
    let symbol = text("›").font(summary).color(colour).w(10.0)
        .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
        .rotate_motion(rune::Curve::tween(crate::look::motion::CONNECTOR_DISCLOSURE_SECONDS, rune::Easing::EASE)).a11y_hidden();
    let button = row().gap(6.0).center_y().hover_group()
        .key("how-it-works-connectors").role("button").label("How it works").expanded(open)
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(symbol).child(text("How it works").key("settings-connectors-more-label").font(summary).color(colour))
        .on_press(move |s: &mut State| {
            if pane_open(s) && s.settings_panel.folds.is_open(FOLD_KEY) == open {
                s.settings_panel.folds.toggle(FOLD_KEY);
            }
        });
    // CSS summary is inline-flex inside the details' normal 13px line; preserve its inherited baseline strut.
    let line = row().key("settings-connectors-more-line").items_baseline()
        .child(text("\u{200b}").font(type_::BODY).w(0.0).a11y_hidden()).child(button);
    let mut disclosure = col().w_full().items_start().child(line);
    if open {
        let mut words = col().w_full().key("how-it-works-connectors-text").mt(l.t.px("space-3"))
            .gap(l.t.px("space-3"));
        for paragraph in [
            "A connector is not on this machine: it acts on the service it reaches, so no permission mode governs it. By default a teammate may use whichever connectors your own Claude Code has, the way you can — the question was answered when you connected them.",
            "Switch this on and every connector call stops the run and asks you first, with the exact input it would send. Approve once, allow that connector for the rest of the run, or deny with a reason the teammate reads. It is checked when a run starts, so the next run follows the switch without a restart. Auto never asks either way.",
        ] {
            words = words.child(text(paragraph).font(type_::BODY).color(colour).pretty_lines());
        }
        disclosure = disclosure.child(words);
    }
    disclosure
}

/// The permission row and existing health list in one Connectors section, Screens.tsx:2647–2689.
pub(super) fn settings_section(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    let asking = s.settings_panel.settings.ask_connectors;
    let store_root = s.data.as_ref().map(|store| store.root().to_owned());
    let knob = controls::switch(&l, asking, if asking { STOP_LABEL } else { ASK_LABEL }, false)
        .key("settings-ask-connectors")
        .on_press(move |s: &mut State| change_asking(s, asking, store_root.as_deref()));
    // The ordinary section's setting row is bare. The 13px note grows and the switch stays 32px.
    // shell.css:12584–12597,12945–12972,25789–25812. The lede margin of 10px absorbs the disclosure's 6px.
    let words = text(if asking { ASK_NOTE } else { USE_NOTE }).key("settings-ask-connectors-note")
        .font(type_::BODY.lh(type_::BODY.size * 1.42)).color(l.c("text-primary")).grow(1.0)
        .min_w(0.0).shrink().wrap();
    let line = row().key("settings-ask-connectors-row").w_full().min_h(44.0).py(11.0)
        .gap(l.t.px("space-6")).center_y().child(words).child(knob);
    let lede = crate::settings_panel::components::setting_lede(
        &l, "settings-connectors-lede", if asking { ASK_LEDE } else { USE_LEDE },
    ).pretty_lines();
    // The pane overrides its ordinary heading to 13px/600 and 4px below (shell.css:25728–25733).
    let heading = text("Connectors").role("heading").level(2)
        .font(type_::TITLE.lh(type_::TITLE.size * 1.55)).color(l.c("text-primary"));
    crate::settings_panel::components::settings_box(&l, "settings-connectors-box",
        col().w_full().child(heading.mb(4.0)).child(lede.mb(10.0)).child(explanation(s, &l))
            .child(line.mt(l.t.px("space-4"))).child(section(s, p)))
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let card = &s.connectors;
    let l = Look::of(p);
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
    // ConnectorHealth.tsx:66–73 uses a disabled .lc-button for each action. Unlike the
    // Electron cached read on opening (main/index.ts:5075–5082), an explicit Check again
    // really reads now. A still-painted action cannot enqueue another invalidation.
    let check_label = if card.reading { "Checking…" } else { "Check again" };
    let check = controls::button(&l, check_label, Tone::Neutral, card.reading).border_layout().key("connectors-check-again");
    let can_copy = card.connectors.is_some();
    let copy = controls::button(&l, "Copy report", Tone::Neutral, !can_copy).border_layout().key("connectors-copy-report");
    body = body.child(
        row().gap(l.t.px("space-3"))
            .child(if card.reading { check } else { check.on_press(|s: &mut State| {
                if !s.connectors.reading { request_health(s, true); }
            }) })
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

#[cfg(test)]
#[path = "connectors_permission_tests.rs"]
mod permission_tests;

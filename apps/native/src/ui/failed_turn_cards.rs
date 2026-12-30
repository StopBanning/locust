//! What a turn that did not go through says under it, as Electron's `Thread.tsx` draws it (live hour 1, faults 15-17):
//! a usage limit as a red "Usage limit reached" card with its tag and the reset in a person's words; a notice or an
//! error as a line in its own colour with no "error:" label; and the durable receipt, the card under a turn that failed,
//! was cut off, or whose record could not be read to its end.

use super::*;
use locust_core::ledger::Item;
use locust_core::inspector::{checkpoint_label, ledger_verification_label, short_mission_id};

/// What a turn begins with: the person's words, a failed check sent back, or, where another agent carried the work on
/// with no words of its own, the row that says so.
fn starts_a_turn(item: &Item) -> bool {
    matches!(item, Item::User(_) | Item::CheckFix { .. } | Item::Handoff { .. })
}

/// The turn an item belongs to: from what began it to what begins the next.
fn turn_of(items: &[Item], index: usize) -> std::ops::Range<usize> {
    let from = items[..index].iter().rposition(starts_a_turn).map_or(0, |at| at + 1);
    let to = items[index..].iter().position(starts_a_turn).map_or(items.len(), |n| index + n);
    from..to
}

fn is_the_limit(item: &Item) -> bool {
    matches!(item, Item::Limit { kind, .. } if kind != "temporary-rate-limit")
}

/// Whether the turn this item is in ended on a usage limit (`quota-exhausted`): the run could not go on, and says so once.
pub(super) fn ended_on_limit(items: &[Item], index: usize) -> bool {
    items[turn_of(items, index)].iter().any(is_the_limit)
}

/// An item the limit card already says: the error line repeating the limit, and the carry-on card that now sits inside
/// the limit card (review change 2: "no second line repeating the limit").
pub(super) fn said_by_the_limit_card(s: &State, items: &[Item], index: usize) -> bool {
    match &items[index] {
        Item::Note { level, .. } if level == "error" => ended_on_limit(items, index),
        Item::CarryOn { why, .. } if why == "plan" => ended_on_limit(items, index)
            && !turn_of(items, index).any(|at| recorded_limit(s, items, at)),
        _ => false,
    }
}

/// The agent the turn this item is in ran on, as Locust names it in a sentence.
fn runtime_of<'a>(s: &'a State, items: &'a [Item], index: usize) -> Option<&'a str> {
    // A carried-on turn stands in the list of turns in place of the one it carried on, so only the row between them
    // still names both agents.
    let span = turn_of(items, index);
    let named = match (items.get(span.end), span.start.checked_sub(1).and_then(|at| items.get(at))) {
        (Some(Item::Handoff { from, .. }), _) => Some(from.runtime.as_str()),
        (_, Some(Item::Handoff { to, .. })) => Some(to.runtime.as_str()),
        _ => None,
    };
    if let Some(named) = named.filter(|runtime| !runtime.is_empty()) { return Some(named); }
    let metas = s.ledger.as_ref().map(|pane| pane.snapshot.turn_metas.as_slice()).unwrap_or(&[]);
    let person_turns = items[..index].iter().filter(|i| matches!(i, Item::User(_))).count();
    let meta = person_turns
        .checked_sub(1)
        .and_then(|ui| metas.iter().filter(|m| locust_core::conversation_turns::fix_of_turn(m).is_none()).nth(ui))
        .or_else(|| metas.last());
    meta.map(|m| m.runtime.as_str()).filter(|r| !r.is_empty())
}

/// A quota on a stopped Antigravity or Codex turn whose named window has
/// since reset: Electron's historical record (Thread.tsx:548–564). Until
/// that reset the limit is current and stays Colin's one amber card with
/// Carry on inside it (166954d27, approved 26 Nov over Electron's
/// Thread.tsx:557–564). Only the current offer folds the carry-on row in.
pub(super) fn recorded_limit(s: &State, items: &[Item], index: usize) -> bool {
    let Item::Limit { kind, text } = &items[index] else { return false };
    if kind != "quota-exhausted" || live_turn_item(s, items, index) {
        return false;
    }
    match runtime_of(s, items, index) {
        Some("antigravity" | "codex") => locust_core::limits::limit_has_reset(text, s.scene_live_now_ms.unwrap_or_else(crate::messages::wall_now_ms)),
        _ => false,
    }
}

/// The separate historical carry-on offer belongs below its own finished work.
pub(super) fn carry_after_foot(s: &State, items: &[Item], index: usize) -> bool {
    let mut span = turn_of(items, index);
    items[index + 1..span.end].iter().any(|item| matches!(item, Item::Trace(_)))
        && span.any(|at| recorded_limit(s, items, at))
}

fn live_turn_item(s: &State, items: &[Item], index: usize) -> bool {
    s.ledger.as_ref().is_some_and(|pane| pane.snapshot.running)
        && !items[index + 1..].iter().any(|item| matches!(item, Item::User(_) | Item::CheckFix { .. } | Item::Handoff { .. }))
}

/// "Claude Code reached its 5-hour limit · resets Wed 8:30 PM": the window that ran out, from the ledger's own
/// reading, and its reset said once in a person's words (`usageWindowLabel`).
pub(super) fn limit_sentence(agent: &str, said: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let windows = locust_core::usage_words::usage_windows_of(said, now);
    let fullest = windows.iter().max_by_key(|w| w.percent);
    let named = if fullest.is_none() { locust_core::usage_words::limit_named(said, now) } else { (None, None) };
    let which = fullest.map(|w| w.name.trim_end_matches(" window").to_lowercase()).filter(|w| !w.is_empty()).or(named.0);
    let mut line = match which {
        Some(which) => format!("{agent} reached its {which} limit"),
        None => format!("{agent} reached its usage limit"),
    };
    if let Some(resets) = fullest.and_then(|w| w.resets.clone()).or(named.1) {
        line.push_str(&format!(" \u{b7} resets {resets}"));
    }
    line
}

/// Whether the carry-on offer is held back: a turn is under way, or about to be.
// App.tsx:6576–6587 distinguishes the failed turn's requested carry-on
// from an already running turn (Thread.tsx:2128). The flight's captured tip,
// rather than a global busy flag, identifies the exact failed offer.
fn carry_on_starting(s: &State, mission: &str) -> bool {
    s.send_origin.is_none() && s.flight.as_ref().is_some_and(|f|
        f.message.is_none() && f.after_tip.as_deref() == Some(mission)
        && s.ledger.as_ref().is_some_and(|p| !p.snapshot.running && p.snapshot.tip == mission
            && p.conversation.conversation_id == f.conversation_id))
}

pub(super) fn carry_on_held_back(s: &State, mission: &str) -> bool {
    !carry_on_starting(s, mission) && (s.flight.is_some() || s.sending.is_pending()
        || s.ledger.as_ref().is_some_and(|pane| pane.snapshot.running || pane.after_tip.is_some()))
}

/// The agents a person could still hand this turn to by hand: connected ones other than the one that stopped, those at
/// their own limit included.
fn others_to_choose(s: &State, from: &str) -> bool {
    s.settings_panel.agents.as_deref().unwrap_or(&[]).iter().any(|found| found.id != from
        && locust_core::agents::connected(found) && locust_core::route_at_start::is_mission_runtime(&found.id))
}

/// What a turn that ran out of its plan says when nobody can carry it on: that its work is kept, and when to try again.
/// `None` while anything could still offer more: an agent or account to carry on with, a free model to switch to, a turn
/// starting, or the check for installed agents not yet answered, whose offer would replace the line at once. `said` is
/// the limit's own reading, where the turn has one.
fn nobody_carries_on(s: &State, mission: &str, said: Option<&str>, now_ms: i64) -> Option<&'static str> {
    let checked = s.settings_panel.agents.as_ref().is_some_and(|found| !found.iter().any(|found| found.checking))
        && !s.limits_job.is_pending() && !s.ended_turns_job.is_pending();
    if !checked || s.carry_offer.is_some() || carry_on_starting(s, mission)
        || crate::free_offer::limit_replacement(s, now_ms).is_some() {
        return None;
    }
    let now = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_default();
    let windows = said.map(|said| locust_core::usage_words::usage_windows_of(said, now)).unwrap_or_default();
    let fullest = windows.iter().max_by_key(|w| w.percent);
    let past = fullest.map_or_else(|| said.is_some_and(|said| locust_core::limits::limit_has_reset(said, now_ms)), |w| w.expired);
    Some(if past {
        "What it did is kept. The reset time has passed, so you can try again."
    } else if fullest.map_or_else(|| said.is_some_and(|said| locust_core::limits::reset_millis(said).is_some()), |w| w.resets.is_some()) {
        "What it did is kept. Try again when your usage resets, or connect another AI agent in Settings to carry on now."
    } else {
        "What it did is kept. Try again when usage is available, or connect another AI agent in Settings to carry on now."
    })
}

/// The error line of a turn that ran out of its plan, without its own "Pick another model, or try again ..." where the
/// row under it says what to do instead: the advice is given once, and another model is mostly the same spent plan.
pub(super) fn without_the_limits_advice<'a>(s: &State, items: &[Item], index: usize, said: &'a str) -> &'a str {
    let Some(short) = said.strip_suffix(locust_core::provider_error::USAGE_LIMIT_ADVICE) else { return said };
    let alone = items[turn_of(items, index)].iter().any(|item| matches!(item, Item::CarryOn { conversation_id, why, .. }
        if why == "plan" && !carry_on_held_back(s, conversation_id)
            && nobody_carries_on(s, conversation_id, None, s.scene_live_now_ms.unwrap_or_else(crate::messages::wall_now_ms)).is_some()));
    if alone { short.trim_end() } else { said }
}

/// The carry-on row of a turn that ran out of its plan. With nobody to carry it on it says so, and "Choose another
/// agent" stays only where its list would hold one. `limit_said` is whether the card above already said the first half.
pub(super) fn plan_carry_on(s: &State, items: &[Item], index: usize, mission: &str, from: &str, limit_said: bool, key: &str, p: &Palette) -> El {
    let now_ms = s.scene_live_now_ms.unwrap_or_else(crate::messages::wall_now_ms);
    let said = items[turn_of(items, index)].iter().rev().find_map(|item| match item {
        Item::Limit { kind, text } if kind != "temporary-rate-limit" => Some(text.as_str()),
        _ => None,
    });
    let sentence = locust_core::carry_on::stopped_sentence(from, "plan");
    let (limit, kept) = sentence.split_once(". ").unwrap_or(("", &sentence));
    let alone = nobody_carries_on(s, mission, said, now_ms);
    let kept = alone.unwrap_or(kept);
    let words = if limit_said || limit.is_empty() { kept.to_owned() } else { format!("{limit}. {kept}") };
    carry_on_body(s, mission, from, &words, alone.is_none() || others_to_choose(s, from), key, p)
}

/// What carrying a stopped turn on says and offers: the sentence, one press for the agent Locust suggests, "Choose
/// another agent", and that menu when it is open. Under a limit it sits inside the limit card; after any other stop it
/// is the card of its own (messages.rs).
pub(super) fn carry_on_body(s: &State, conversation_id: &str, from: &str, sentence: &str, choose: bool, key: &str, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let starting = carry_on_starting(s, conversation_id);
    let mut line = row().w_full().gap(12.0).center_y().child(crate::rerun_note::said(&l, sentence));
    if let Some((runtime, model, account)) = &s.carry_offer {
        let mut label = format!("Carry on with {}", model.clone().unwrap_or_else(|| locust_core::carry_on::display_name(runtime).to_owned()));
        if let Some(account) = account {
            let account = s.agent_accounts.accounts.iter().find(|a| a.id == *account).map_or("Removed account", |a| a.name.as_str());
            label.push_str(&format!(" · {account}"));
        }
        let account = account.clone();
        let (id, runtime, model) = (conversation_id.to_owned(), runtime.clone(), model.clone().unwrap_or_default());
        line = line.child(
            crate::rerun_note::press(&l, Some(&crate::look::icons::PLAY), if starting { "Starting…" } else { &label }, starting)
                .key("carry-on-button")
                .on_press(move |s: &mut State| crate::carry_on_account(s, id.clone(), runtime.clone(), model.clone(), account.clone())),
        );
    }
    let mut body = col().w_full().gap(6.0).child(line);
    if !starting && let Some(why) = locust_core::invariants::lock(&s.carry_refusals).get(conversation_id) {
        body = body.child(crate::rerun_note::said(&l, why.as_str()).key("carry-on-refused"));
    }
    if !choose {
        return body;
    }
    body = body.child(
        text("Choose another agent")
            .key("carry-on-choose-another")
            .disabled(starting)
            .font(l.ty.body)
            .color(l.c("text-muted"))
            .hover(l.c("hover-surface"))
            .py(2.0)
            .role("button")
            .on_press(|s: &mut State| { if s.flight.is_none() && !s.sending.is_pending() { crate::open_models(s, crate::CARRY_TARGET.into()); } }),
    );
    if s.model_menu.as_deref() == Some(crate::CARRY_TARGET) {
        // An empty list is an answer: `open_models` takes the old one away before it asks.
        if s.models.get(crate::CARRY_TARGET).is_some_and(|agents| agents.is_empty()) {
            body = body.child(text("No models found.").color(p.muted));
        } else if let Some(agents) = s.models.get(crate::CARRY_TARGET) {
            let mut list = col().key(format!("{key}-carry-menu")).w_full().max_h(180.0).scroll(ScrollSpec { stick_bottom: false }).gap(4.0);
            for agent in agents.iter().filter(|a| a.runtime != from) {
                for model in &agent.models {
                    let (id, runtime, model_id) = (conversation_id.to_owned(), agent.runtime.clone(), model.id.clone());
                    list = list.child(
                        el().padding(8.0)
                            .disabled(s.flight.is_some())
                            .child(text(format!("{} \u{b7} {}", crate::engine::runtime_name(&agent.runtime), model.name)).color(p.text))
                            .on_press(move |s: &mut State| crate::carry(s, id.clone(), runtime.clone(), model_id.clone())),
                    );
                }
            }
            body = body.child(list);
        } else {
            body = body.child(text("Loading models\u{2026}").color(p.muted));
        }
    }
    body
}

/// Electron's live quota card, including the runtime's usage reading and its reset in local time (Thread.tsx:557-562).
fn live_limit(kind: &str, reading: &str, now: chrono::DateTime<chrono::Utc>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let border = l.c("red-border");
    let pad_x = l.t.px("space-5");
    let radius = l.t.px("radius-card");
    // `.lc-card.is-terminal` (shell.css:1931-1942, tokens.css:340,892).
    let shadow = if p.dark {
        Color::BLACK.alpha(0.35)
    } else {
        rune::color::hex("#1c1e1d").unwrap().alpha(0.06)
    };
    let tag = el()
        .px(l.t.px("space-3")).py(1.0) // shell.css:2843-2853
        .radius(l.t.px("radius-control"))
        .border(1.0, border) // shell.css:2848,2881-2883
        .child(text(kind.to_ascii_uppercase()).font(l.ty.label).color(l.c("red-text")));
    col().w_full()
        .fill(l.c("red-tint"))
        .border(1.0, border) // shell.css:1888-1892
        .radius(radius).clip_rounded(radius)
        .box_shadow(rune::Shadow { y: 1.0, color: shadow, inset: true, ..Default::default() }) // tokens.css:340,892
        .child(row().w_full().center_y().justify_between().gap(pad_x).px(pad_x).py(l.t.px("space-4")) // shell.css:1895-1901
            .child(text("Usage limit reached").font(l.ty.control).color(l.c("text-primary")).shrink().wrap())
            .child(tag))
        .child(col().w_full().px(pad_x).pb(pad_x) // shell.css:1904-1907
            .child(text(locust_core::usage_words::usage_window_label(reading, now))
                .font(l.ty.body).color(l.c("text-secondary")).wrap_anywhere()))
}

/// A status word as shell.css:26156–26180 draws it: lowered, then only its first letter raised.
fn status_word(word: &str) -> String {
    let word = word.to_lowercase();
    word.chars().next().map_or(String::new(), |first| format!("{}{}", first.to_ascii_uppercase(), &word[first.len_utf8()..]))
}

/// `.lc-tag` (shell.css:26156–26188): a dot in the state's colour, 12 px before the word in the interface's face.
fn status_badge(l: &crate::look::controls::Look, word: El, ink: Color) -> El {
    let font = type_::STOPPED_STATUS_TAG;
    let dot = l.t.px("space-3");
    row().pl(l.t.px("space-5"))
        .child(el().size(dot, dot).radius(crate::look::shape::disc_radius(dot))
            .absolute(0.0, font.line_px() * 0.55 - dot / 2.0).fill(ink).a11y_hidden())
        .child(word.font(font).color(ink))
}

/// The historical quota line: Thread.tsx:548–564 and shell.css:
/// 1888–1907,1934–1947,26142–26175. The badge is a dot and a word,
/// and the record has no action inside it.
fn recorded_quota(kind: &str, said: &str, now: chrono::DateTime<chrono::Utc>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let ink = l.c("red-text");
    let control = l.ty.control.lh(l.ty.control.size * type_::LEADING);
    let inset = l.t.px("space-5");
    let pad = l.t.px("space-4");
    let badge = status_badge(&l, text(status_word(kind)), ink);
    let card = col().w_full().fill(l.c("red-tint")).border(1.0, l.c("red-border")).border_layout()
        .radius(l.t.px("radius-card"))
        .child(row().w_full().center_y().justify_between().gap(inset).px(inset).py(pad)
            .child(text("Usage limit reached").font(control).color(l.c("text-primary")).shrink().wrap())
            .child(badge))
        .child(text(locust_core::usage_words::usage_window_label(said, now)).font(type_::BODY)
            .color(l.c("text-secondary")).px(inset).pb(inset).wrap_anywhere());
    l.t.shadows("shadow-terminal").into_iter().fold(card, El::box_shadow)
}

/// A temporary warning stays a line. A quota reading stays visible alongside live work, and a stopped turn shows
/// its amber card with the carry-on offer inside when available.
pub(super) fn limit(s: &State, items: &[Item], index: usize, key: &str, p: &Palette) -> El {
    let Item::Limit { kind, text: said } = &items[index] else { return el() };
    let now_ms = s.scene_live_now_ms.unwrap_or_else(crate::messages::wall_now_ms);
    let now = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_else(chrono::Utc::now);
    if kind == "temporary-rate-limit" {
        return diagnostic("warning", &locust_core::usage_words::usage_window_label(said, now), p);
    }
    if recorded_limit(s, items, index) {
        return recorded_quota(kind, said, now, p);
    }
    if live_turn_item(s, items, index) {
        return live_limit(kind, said, now, p);
    }
    let l = crate::look::controls::Look::of(p);
    let mut card = col()
        .key("limit-card")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(l.t.px("radius-card"))
        .fill(l.c("amber-tint"))
        .border(1.0, l.c("amber-border"))
        .child(text(limit_sentence(runtime_of(s, items, index).map_or("The agent", locust_core::carry_on::display_name), said, now)).key("limit-said").font(l.ty.control).color(l.c("text-primary")).wrap_anywhere());
    // The carry-on offer for this turn, when its card was about to follow: inside, not beside, this card.
    let span = turn_of(items, index);
    let offer = items[span.start..span.end].iter().find_map(|i| match i {
        Item::CarryOn { conversation_id, from, why } if why == "plan" => Some((conversation_id.as_str(), from.as_str())),
        _ => None,
    });
    if let Some((id, from)) = offer.filter(|(id, _)| !carry_on_held_back(s, id)) {
        // The first half of the sentence is the limit, said above: what is left to say is what is kept.
        card = card.child(plan_carry_on(s, items, index, id, from, true, key, p));
    }
    card
}

// Thread.tsx:1971–2046: a persistence error is one terminal red card,
// not a generic warning or a retry. A first admission refusal has no record.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PersistenceFailure {
    scope: String,
    sentence: String,
    nothing_written: bool,
}

fn persistence_failure(s: &State) -> Option<PersistenceFailure> {
    if let Some(sentence) = crate::send_away::refusal(s).or(s.draft_return_note.as_ref())
        .filter(|words| locust_core::ledger_failure::is_start_refusal(words))
        && !s.sending.is_pending() && s.flight.is_none()
    {
        return Some(PersistenceFailure { scope: crate::conversation_draft_key(s)?, sentence: sentence.clone(), nothing_written: true });
    }
    let pane = s.ledger.as_ref()?;
    let mission = &pane.snapshot.tip;
    if mission.is_empty() || pane.after_tip.is_some() || crate::thread_view::follow_up_on_screen(s, &pane.header.id).is_some() { return None; }
    s.ledger_failures.get(mission).map(|sentence| PersistenceFailure {
        scope: mission.clone(), sentence: sentence.clone(), nothing_written: false,
    })
}

pub(super) fn persistence_start_here(s: &State) -> bool {
    persistence_failure(s).is_some_and(|failure| failure.nothing_written)
}

// The legacy engine notices still carry the same warning lines for older
// clients. Do not paint them a second time beside the typed card.
pub(super) fn persistence_says_notice(s: &State, notice: &native::RelayNotice) -> bool {
    let Some(failure) = persistence_failure(s) else { return false; };
    if failure.nothing_written || failure.scope != notice.mission_id { return false; }
    notice.message == locust_core::ledger_failure::TITLE
        || locust_core::ledger_failure::is_start_refusal(&notice.message)
        || locust_core::ledger_failure::rows(None, false).iter().any(|row| notice.message == format!("{}: {}", row.label, row.text))
}

pub(super) fn persistence_card(s: &State, p: &Palette) -> Option<El> {
    let failure = persistence_failure(s)?;
    let l = crate::look::controls::Look::of(p);
    let gap = l.t.px("space-5");
    let small = l.t.px("space-3");
    let mut body = col().w_full()
        .child(text(failure.sentence.clone()).font(type_::BODY).color(l.c("text-secondary")).wrap_anywhere().mb(gap));
    // shell.css:18111–18143 and tokens.css:565–568. The grid label column
    // uses the widest label (NOT UNDONE, or AT RISK before admission).
    let label_font = type_::LEDGER_FAILURE_LABEL;
    let rows = locust_core::ledger_failure::rows(None, failure.nothing_written);
    let label_width = rows.iter().map(|row| row.label.chars().count()).max().unwrap_or(0) as f32 * label_font.size * (0.6 + 0.14);
    let mut grid = col().w_full().gap(small).mb(gap);
    for row in rows {
        let color = l.c(if row.tone == "safe" { "green-text" } else { "red-text" });
        grid = grid.child(crate::row().w_full().gap(gap).items_start()
            .child(text(row.label.to_ascii_uppercase()).font(label_font).color(color).w(label_width))
            .child(text(row.text).font(type_::BODY).color(l.c("text-secondary")).grow(1.0).shrink().wrap_anywhere()));
    }
    body = body.child(grid);
    // App.tsx:3607,10683 supplies the app's ledger DIRECTORY, not a
    // runtime-supplied path. Computing the label does not check disk.
    if let Some(store) = s.data.clone() {
        let root = store.root().to_owned();
        let label = root.join("mission-ledger").to_string_lossy().into_owned();
        let button = crate::look::controls::button(&l, "Show the ledger folder", crate::look::controls::Tone::Neutral, false)
            .key("show-ledger-folder")
            .on_press(move |s: &mut State| {
                // An old drawn control cannot act for a different draft,
                // mission or profile. Resolve the owned folder on a worker.
                if persistence_failure(s).as_ref() != Some(&failure)
                    || s.data.as_ref().is_none_or(|current| current.root() != root) { return; }
                let store = store.clone();
                #[cfg(test)]
                let capture = { s.ledger_reveal_test_requests += 1; s.ledger_reveal_test.clone() };
                s.ledger_reveal.request(store, move |store| {
                    let shown = store.ledger_dir().map_err(|why| why.to_string()).and_then(|folder| {
                        #[cfg(test)]
                        { if let Some(capture) = capture { capture(folder); } Ok(()) }
                        #[cfg(not(test))]
                        { crate::file_menu::reveal_path(&folder) }
                    });
                    shown.is_err().then(|| "The ledger folder could not be opened.".to_owned())
                });
            });
        body = body.child(row().w_full().gap(small).center_y().flex_wrap().mt(small)
            .child(button).child(text(label).font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")).shrink().wrap_anywhere().selectable(true)));
    }
    Some(red_card("ledger-persistence-card", locust_core::ledger_failure::TITLE, body, &l))
}

/// The answer to "Show the ledger folder", said only when it could not be shown.
pub(super) fn ledger_reveal_answered(s: &mut State) -> bool {
    let Some(Some(why)) = s.ledger_reveal.take() else { return false };
    s.composer_note = Some(why);
    true
}

/// Whether this note is the host's word on why the newest turn ended (Thread.tsx:1972, 2050-2057). The agent's own
/// last word and its notices are lines (missionView.ts:4186-4197).
pub(super) fn ended_the_run(s: &State, items: &[Item], index: usize) -> bool {
    let Item::Note { level, text } = &items[index] else { return false };
    s.ledger.as_ref().is_some_and(|pane| {
        let snap = &pane.snapshot;
        level == "error" && snap.failed && !snap.running && snap.host_card.as_deref() == Some(text.as_str())
            && turn_of(items, index).end == items.len()
    })
}

/// "The run could not continue", and why in the host's own words (Thread.tsx:2050-2057). `press` is
/// the one thing the person can do about it.
pub(super) fn could_not_continue(why: &str, press: Option<El>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let mut body = col().w_full().gap(l.t.px("space-3"))
        .child(text(why.to_owned()).font(type_::BODY).color(l.c("text-secondary")).w_full().wrap_anywhere().selectable(true));
    if let Some(press) = press { body = body.child(row().child(press)); }
    red_card("run-could-not-continue", "The run could not continue", body, &l)
}

/// `.lc-card.is-terminal.is-red` with its head and body (shell.css:1890-1957).
fn red_card(key: &str, title: &str, body: El, l: &crate::look::controls::Look) -> El {
    let gap = l.t.px("space-5");
    let card = col().key(key.to_owned()).w_full()
        .fill(l.c("red-tint")).border(1.0, l.c("red-border")).border_layout().radius(l.t.px("radius-card"))
        // Thread.tsx:1984–1991,2051–2054: one inline SVG and a literal
        // space in the span. The SVG's bottom is on the span's baseline.
        .child(row().w_full().gap(rune::text::advance(" ",l.ty.control)).items_baseline().px(gap).py(l.t.px("space-4"))
            .child(crate::look::controls::glyph(l, &crate::look::icons::SHIELD, 13.0, Some(l.c("text-primary"))).key(format!("{key}-shield")))
            .child(text(title.to_owned()).font(l.ty.control).color(l.c("text-primary")).shrink().wrap().key(format!("{key}-title"))))
        .child(col().w_full().px(gap).pb(gap).child(body));
    l.t.shadows("shadow-terminal").into_iter().fold(card, El::box_shadow)
}

/// `DiagnosticLine`: the notice's sentence beside the card rule, the shield before it, nothing like "error:" in
/// front. An error is red, a warning amber, anything else quiet.
pub(super) fn diagnostic(level: &str, said: &str, p: &Palette) -> El {
    diagnostic_with(level, said, None, p)
}

/// `diagnostic`, with the one thing the person can do about it under its words (`.lc-diagnostic__body`,
/// shell.css:10621-10626).
pub(super) fn diagnostic_with(level: &str, said: &str, press: Option<El>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    // ThreadItems.tsx:1456 `lc-tone-red` / `lc-tone-amber` / `lc-tone-muted`: the tone colours the words and the shield;
    // the rule is `.lc-diagnostic`'s own `border-left: 2px solid var(--lc-border-card)` (shell.css:10609-10617) at
    // every level.
    let ink = match level {
        "error" => l.c("red-text"),
        "warning" => l.c("amber-text"),
        _ => l.c("text-muted"),
    };
    // `.lc-diagnostic { font-size: var(--lc-text-description) }`: 13, on the thread's prose leading.
    let words = text(said.to_owned()).font(type_::BODY).color(ink).shrink().wrap_anywhere().selectable(true);
    let body = match press {
        None => words.grow(1.0),
        Some(press) => col().grow(1.0).min_w(0.0).shrink().items_start().gap(l.t.px("space-3")).child(words).child(press),
    };
    row()
        .w_full()
        .items_start()
        .gap(l.t.px("space-4"))
        .pl(l.t.px("space-4"))
        .border_sides([0.0, 0.0, 0.0, DIAGNOSTIC_RULE], l.c("border-card"))
        .border_layout()
        .child(crate::look::controls::glyph(&l, &crate::look::icons::SHIELD, 12.0, Some(ink)))
        .child(body)
}

/// `.lc-diagnostic { border-left: 2px solid ... }` (shell.css:10615).
const DIAGNOSTIC_RULE: f32 = 2.0;

/// What the receipt of the turn at the end of the thread holds, from the ledger's own projection of it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Receipt {
    pub tag: &'static str,
    pub tone: &'static str,
    pub runtime: String,
    pub model: String,
    pub cli_version: String,
    pub mission: String,
    pub checkpoints: usize,
    pub last_checkpoint: Option<u64>,
    pub unsettled: usize,
    pub ledger: &'static str,
    /// Electron's `routine` (Thread.tsx `ReceiptCard`): finished, the record readable, nothing unverified. A receipt with
    /// no news is a link, not a card: a quiet "Details" that opens it.
    pub routine: bool,
}

/// The receipt of the newest turn once it has finished. One that carries news (a run that failed or was cut off, a
/// record that did not read to its end, an action that never reported back) is a card at rest; a routine one
/// (Electron's `routine`) is the quiet "Details" link until pressed. A cancelled record is exceptional too:
/// the stopped card says what the stop did; the receipt says what was recovered (Thread.tsx:738–775).
pub(super) fn receipt_of(snap: &locust_core::ledger::Snapshot) -> Option<Receipt> {
    if snap.running {
        return None;
    }
    let meta = snap.turn_metas.last()?;
    let phase = if snap.interrupted { "interrupted" }
        else if snap.failed { "failed" }
        else if matches!(snap.run_end, Some(ledger::RunEnd::Cancelled)) { "cancelled" }
        else { "completed" };
    let view = crate::missions_screen::mission_phase_view(phase, snap.damaged);
    let last_checkpoint = meta.checkpoint_unsettled.keys().next_back().copied();
    let unsettled = last_checkpoint.and_then(|epoch| meta.checkpoint_unsettled.get(&epoch).copied()).unwrap_or(0);
    let ledger = ledger_verification_label(usize::from(snap.damaged));
    let routine = view.tone == "blue" && ledger == "record readable" && unsettled == 0;
    Some(Receipt {
        tag: view.tag,
        tone: view.tone,
        runtime: meta.runtime.clone(),
        model: meta.model.clone(),
        cli_version: meta.cli_version.clone().unwrap_or_default(),
        mission: short_mission_id(&meta.mission_id),
        checkpoints: meta.checkpoint_unsettled.len(),
        last_checkpoint,
        unsettled,
        ledger,
        routine,
    })
}

/// The line under the head: "claude 2.1.322 / opus · no checkpoints · record readable" (`lc-receipt__line`).
pub(super) fn receipt_line(r: &Receipt) -> String {
    let who = format!("{} {} / {}", r.runtime, r.cli_version, r.model).replace("  ", " ");
    let checkpoints = if r.checkpoints == 0 { "no checkpoints".to_owned() } else { format!("{} checkpoints", r.checkpoints) };
    let mut line = format!("{who} \u{b7} {checkpoints} \u{b7} {}", r.ledger);
    match r.unsettled {
        0 => {}
        1 => line.push_str(" \u{b7} 1 unverified"),
        n => line.push_str(&format!(" \u{b7} {n} unverified")),
    }
    line
}

/// A run seen while the conversation is open makes it live (App.tsx: any update for a restored run sets `restored:
/// false`), so its receipt waits until the conversation is opened again. Called from the window's poll.
pub(super) fn note_live(s: &mut State) {
    if s.ledger_restored && crate::composer_wiring::turn_running(s) {
        s.ledger_restored = false;
    }
}

/// The durable receipt under the newest turn. A routine one is the quiet "Details" link under the reply, on the reply's
/// own edge, and pressing it puts the card in its place (Thread.tsx `routine && !open`, `.lc-receipt__quiet`). Under a
/// current usage limit the compact offer still folds the receipt (review change 2).
/// A recorded failure keeps the durable receipt visible (Thread.tsx:745–760,2187).
pub(super) fn receipt(s: &State, items: &[Item], p: &Palette) -> Option<El> {
    let snap = &s.ledger.as_ref()?.snapshot;
    let r = receipt_of(snap)?;
    let routine = r.routine;
    let cancelled = r.tone == "muted";
    let card = receipt_card(s, p, r)?;
    let newest = items.iter().rposition(starts_a_turn).map_or(0, |at| at + 1);
    let limit = !cancelled && (newest..items.len()).any(|at| is_the_limit(&items[at]) && !recorded_limit(s, items, at));
    if !routine && !limit {
        return Some(card);
    }
    let l = crate::look::controls::Look::of(p);
    // ONE open state, as Electron's ReceiptCard has (`open`): "Details" opens the card with its rows already showing, and
    // the card's summary folds it back to "Details" (the dot's job 39: Rust took two presses). The same under a limit,
    // where the receipt folds to Details too (review change 2).
    let key = format!("receipt:{}", snap.tip);
    let shown = s.activity_open.get(&key).copied().unwrap_or(false);
    if routine && !limit && shown {
        return Some(card);
    }
    let toggle = key.clone();
    let chevron = if shown { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
    // `.lc-receipt__details`: muted words at the description size, 3 before an 11 chevron; its 6 of padding sits in the
    // margin, so the word starts where the reply's words start, 16 inside the column (`.lc-receipt__quiet`).
    let details = row()
        .key("receipt-details")
        .role("button").focusable(true).expanded(shown)
        .gap(3.0)
        .py(2.0)
        .px(6.0)
        .radius(l.t.px("radius-control"))
        .hover(l.c("hover-surface"))
        .center_y()
        .on_press(move |s: &mut State| {
            let now = s.activity_open.get(&toggle).copied().unwrap_or(false);
            s.activity_open.insert(toggle.clone(), !now);
        })
        .child(text("Details").font(type_::BODY).color(l.c("text-muted")))
        .child(crate::look::controls::glyph(&l, chevron, 11.0, Some(l.c("text-muted"))));
    let quiet = row().w_full().pl(16.0 - 6.0).child(details);
    Some(if shown { col().w_full().gap(8.0).child(quiet).child(card) } else { col().w_full().child(quiet) })
}

/// The durable receipt card (`ReceiptCard`), at rest: its head and its line; the line opens the rest.
fn receipt_card(s: &State, p: &Palette, r: Receipt) -> Option<El> {
    let snap = &s.ledger.as_ref()?.snapshot;
    let l = crate::look::controls::Look::of(p);
    let (border, tag_ink) = match r.tone {
        "red" => (l.c("red-border"), l.c("red-text")),
        "amber" => (l.c("amber-border"), l.c("amber-text")),
        // Thread.tsx:769,773: the terminal card's edge is amber but the cancelled tag is muted.
        "muted" => (l.c("amber-border"), l.c("text-muted")),
        _ => (l.c("blue-border"), l.c("blue-text")),
    };
    let open_key = format!("receipt:{}", snap.tip);
    let open = s.activity_open.get(&open_key).copied().unwrap_or(false);
    let toggle = open_key.clone();
    let chevron = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
    let summary = receipt_line(&r);
    let mut summary_ink = Vec::new();
    {
        // Thread.tsx:783–795: every folded receipt keeps verification
        // and the unverified count in their own ink, not only a Stop.
        if let Some(at) = summary.rfind(r.ledger) {
            summary_ink.push(rune::Span::new(at, at + r.ledger.len())
                .color(l.c(if r.ledger == "record readable" { "green-text" } else { "amber-text" })));
            if r.unsettled > 0 && let Some(tail) = summary.rfind('·') {
                summary_ink.push(rune::Span::new(tail + '·'.len_utf8(), summary.len()).color(l.c("amber-text")));
            }
        }
    }
    // The terminal card sits inside its one-pixel edge. The head's own
    // control-size line is taller than either metadata caption in it.
    // shell.css:1898–1905,1934–1937,2817–2823,9461–9465.
    let rail = type_::COMMAND_NOTE.mono();
    let head_line = l.ty.control.size * type_::LEADING;
    let vertical = l.t.px("space-4");
    let mut head = row().key("receipt-head").w_full().py(vertical).px(l.t.px("space-5")).gap(vertical).center_y();
    head = head.min_h(head_line + 2.0 * vertical);
    let mut card = col()
        .key("durable-receipt")
        .w_full()
        .radius(l.t.px("radius-card"))
        .border(1.0, border)
        .child(
            head
                .child(
                    // Thread.tsx:772: one space between the title and the tag.
                    row().gap(rune::text::advance(" ", l.ty.control)).center_y().grow(1.0)
                        .child(text("DURABLE RECEIPT").key("receipt-title").font(rail).color(l.c("text-muted")))
                        .child(status_badge(&l, text(status_word(r.tag)).key("receipt-tag"), tag_ink)),
                )
                .child(text("restored from local ledger").font(rail).color(l.c("text-muted"))),
        )
        .child(
            row().key("receipt-summary").role("button").focusable(true).expanded(open).w_full().px(12.0).pb(8.0).gap(10.0).center_y()
                .on_press(move |s: &mut State| {
                    let now = s.activity_open.get(&toggle).copied().unwrap_or(false);
                    s.activity_open.insert(toggle.clone(), !now);
                })
                .child(text(summary).spans(summary_ink).key("receipt-line").font(rail).color(l.c("text-muted")).grow(1.0).shrink().wrap_anywhere())
                .child(crate::look::controls::glyph(&l, chevron, 12.0, Some(l.c("text-muted")))),
        );
    // shell.css:1934–1947: all durable receipts are terminal, with
    // the later red/blue variants' own tint above the terminal shadow.
    card=l.t.shadows("shadow-terminal").into_iter().fold(
        card.border_layout().fill(l.c(match r.tone {"red"=>"red-tint","blue"=>"blue-tint",_=>"bg-terminal"})),
        El::box_shadow);
    if open {
        let ran_on = {
            let platform = match std::env::consts::OS { "macos" => "darwin", "windows" => "win32", other => other };
            let folder = snap.turn_metas.last().and_then(|m| locust_core::ran_on::folder_name(m.cwd.as_deref()));
            locust_core::ran_on::ran_on_line(platform, folder.as_deref())
        };
        let checkpoints = match (r.checkpoints, r.last_checkpoint) {
            (0, _) => "none written".to_owned(),
            (n, Some(epoch)) => format!("{n} written \u{b7} last {}", checkpoint_label(epoch)),
            (n, None) => format!("{n} written"),
        };
        let secondary=l.c("text-secondary");
        let amber=l.c("amber-text");
        let green=l.c("green-text");
        let cost=snap.tip_receipt.as_ref().and_then(|r|r.cost.as_ref());
        let cost_label=if cost.is_some_and(|c|c.usd.is_some()||c.premium_requests.is_some()||c.plan) {"Cost"}else{"Usage"};
        let cost_line=locust_core::benchmark::cost_line(cost).unwrap_or_else(||"not reported by the runtime".into());
        let mut facts=vec![
            ("Runtime",format!("{} {} · {}",r.runtime,r.cli_version,r.model).replace("  "," "),true,secondary),
            ("Ran on",ran_on,true,secondary),
            ("Run",r.mission.clone(),true,secondary),
            ("Checkpoints",checkpoints,false,secondary),
        ];
        if r.unsettled>0 {
            facts.push(("Unverified",if r.unsettled==1{"1 action started and never reported an outcome".into()}
                else{format!("{} actions started and never reported an outcome",r.unsettled)},false,amber));
        }
        if let Some(held)=&snap.tip_receipt {
            facts.push(("Events",format!("{} recorded{}",held.events,if held.truncated{" · window truncated for display"}else{""}),false,secondary));
        }
        facts.push((cost_label,cost_line,true,secondary));
        facts.push(("Ledger",r.ledger.to_owned(),false,if r.ledger=="record readable"{green}else{amber}));
        // The same max-content label column and 60ch limit as Approval
        // (shell.css:2826–2851,25915–25922). No invented number for a
        // synthetic/old snapshot not carrying a tip's receipt.
        let label_face=type_::FACT_LABEL.lh(type_::FACT_LABEL.size*type_::LEADING);
        let cap=crate::look::controls::ch_width(type_::BODY,60.0);
        let label_width=facts.iter().map(|(label,..)|rune::text::advance(label,label_face)).fold(0.0,f32::max);
        let mut list=col().key("receipt-facts").w_full().my(type_::BODY.size).px(l.t.px("space-5"))
            .pb(l.t.px("space-5")).gap(l.t.px("space-3"));
        for (label,value,mono,ink) in facts {
            list=list.child(row().w_full().gap(l.t.px("space-6")).key(format!("receipt-fact-{label}"))
                .child(text(label).font(label_face).color(l.c("text-muted")).w(label_width).pt(2.0).self_start())
                .child(text(value).key(format!("receipt-value-{label}")).font(if mono{type_::BODY.mono()}else{type_::BODY})
                    .color(ink).grow(1.0).shrink().max_w(cap).wrap_anywhere()));
        }
        card=card.child(list);
    }
    Some(card)
}

#[cfg(test)]
#[path = "failed_turn_cards_tests.rs"]
mod failed_turn_cards_tests;

#[cfg(test)]
#[path = "ledger_usage_limit_tests.rs"]
mod ledger_usage_limit_tests;

#[cfg(test)]
#[path = "receipt_on_reopen_only_tests.rs"]
mod receipt_on_reopen_only_tests;

#[cfg(test)]
#[path = "codex_live_quota_129_tests.rs"]
mod codex_live_quota_129_tests;

#[cfg(test)]
#[path = "job167_limit_parity_tests.rs"]
mod job167_limit_parity_tests;

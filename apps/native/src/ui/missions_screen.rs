//! The Conversations screen (Electron's `MissionsScreen` in `Screens.tsx`): every conversation on one list, a row each
//! standing where its newest turn stood, named by its first; when, who, on what, how many turns and how long, what it
//! cost and where it stands. Opened by Ctrl 1, the palette's "Go to → Conversations", and a teammate's own list.
//!
//! Its checkboxes sit beside each row, never inside it, and pick conversations to delete together: the bar appears
//! once something is picked, Delete asks again before it acts, and each conversation goes through the sidebar's own
//! Delete (`sidebar::delete_conversation`). A conversation still running is never offered, and the set is read again
//! at the moment of deleting, not only at the moment of picking.
use super::*;
use crate::conversation_list::SidebarMission;
use std::collections::{BTreeSet, HashSet};

/// `Screens.tsx` `FILTERS`.
pub(crate) const FILTERS: [&str; 4] = ["All", "Running", "Interrupted", "Completed"];
/// Said on a running conversation's box (Screens.tsx), which is drawn but cannot be ticked.
pub(crate) const STILL_RUNNING: &str = "Still running — stop it first";
/// Hover title on the cost column (`Screens.tsx:596`).
pub(crate) const COST_TITLE: &str = "What the runtime reported this run cost";

#[derive(Default)]
pub(crate) struct Screen {
    /// Only this teammate's conversations (a teammate id), as a teammate's card asks for; `None` is everyone's.
    pub(crate) owner: Option<String>,
    /// One of `FILTERS`; empty reads as "All".
    pub(crate) filter: String,
    /// Picked conversations, by key (their first turn's id).
    pub(crate) picked: BTreeSet<String>,
    /// Delete was pressed once and now asks "… for good?".
    pub(crate) armed: bool,
    /// When it was: the second click of a double-click is not a second decision.
    pub(crate) armed_at: Option<std::time::Instant>,
    /// The turns the engine is running, read on opening and with each fresh list (never every frame).
    pub(crate) running: HashSet<String>,
}

/// One conversation (`missionsList.ts` `conversationsOf`), from the sidebar's own grouping (`recent_as_missions`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    /// Its first turn's id: the row's key.
    pub(crate) key: String,
    pub(crate) root: String,
    /// Its newest turn, where the row stands and what a press opens.
    pub(crate) leaf: String,
    /// Every turn, oldest first.
    pub(crate) members: Vec<String>,
    pub(crate) title: String,
}

/// Every conversation, a row each, in the order of their newest turns in the listing (newest first).
pub(crate) fn conversations(s: &State) -> Vec<Entry> {
    let rows: Vec<SidebarMission> = recent_as_missions(s);
    let mut places = std::collections::HashMap::with_capacity(s.recent.len());
    for (at, one) in s.recent.iter().enumerate() {
        places.entry(one.id.as_str()).or_insert(at);
    }
    let position = |id: &str| places.get(id).copied().unwrap_or(usize::MAX);
    let mut entries: Vec<(usize, Entry)> = rows
        .into_iter()
        .map(|row| {
            let root = row.root_id.clone().unwrap_or_else(|| row.mission_id.clone());
            let members = if row.member_ids.is_empty() { vec![row.mission_id.clone()] } else { row.member_ids.clone() };
            let newest = members.iter().map(|id| position(id)).min().unwrap_or(usize::MAX);
            (newest, Entry { key: root.clone(), root, leaf: row.mission_id, members, title: row.title })
        })
        .collect();
    entries.sort_by_key(|(at, _)| *at);
    entries.into_iter().map(|(_, entry)| entry).collect()
}

/// `missionRowPhase`: running when the engine runs it now, else what its record says.
pub(crate) fn phase(s: &State, mission_id: &str, running: &HashSet<String>) -> &'static str {
    if running.contains(mission_id) {
        return "running";
    }
    match s.ledger_summaries.get(mission_id) {
        Some(m) if m.cancelled => "cancelled",
        Some(m) if m.failed => "failed",
        // No end in its record and not running now: it stopped short.
        Some(m) if m.running && crate::startup_running_unknown(s) => "unknown",
        Some(m) if m.running => "interrupted",
        Some(_) => "completed",
        None => match s.recent.iter().find(|r| r.id == mission_id).map(|r| r.state.as_str()) {
            Some("failed") => "failed",
            Some("running") if crate::startup_running_unknown(s) => "unknown",
            Some("running") => "interrupted",
            _ => "completed",
        },
    }
}

/// `MissionPhaseView` (status.ts): the label, receipt tone, and uppercase tag for one turn's phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MissionPhaseView {
    pub(crate) label: &'static str,
    pub(crate) tone: &'static str,
    pub(crate) tag: &'static str,
}

/// `missionPhaseView` (status.ts): a single turn's receipt still says Completed in blue unless its record is incomplete.
pub(crate) fn mission_phase_view(phase: &str, has_integrity_issues: bool) -> MissionPhaseView {
    match phase {
        "running" => MissionPhaseView { label: "Running", tone: "live", tag: "RUNNING" },
        "unknown" => MissionPhaseView { label: "Not known yet", tone: "amber", tag: "NOT KNOWN YET" },
        "interrupted" => MissionPhaseView { label: "Interrupted", tone: "red", tag: "INTERRUPTED" },
        "failed" => MissionPhaseView { label: "Failed", tone: "red", tag: "FAILED" },
        "cancelled" => MissionPhaseView { label: "Cancelled", tone: "muted", tag: "CANCELLED" },
        _ if has_integrity_issues => MissionPhaseView {
            label: "Completed · receipt incomplete",
            tone: "amber",
            tag: "COMPLETED",
        },
        _ => MissionPhaseView { label: "Completed", tone: "blue", tag: "COMPLETED" },
    }
}

/// `listTone` (status.ts): a finished turn is muted in a list; the ones that need a look keep their colour.
pub(crate) fn list_tone(view: MissionPhaseView) -> &'static str {
    if view.tone == "blue" && view.label == "Completed" {
        "muted"
    } else {
        view.tone
    }
}

/// `missionPhaseView` + `listTone`: the tag's word and its colour token (a settled Completed is quiet in a list).
fn phase_tag(phase: &str, integrity_issues: bool) -> (&'static str, &'static str) {
    let view = mission_phase_view(phase, integrity_issues);
    let color = match list_tone(view) {
        "live" => "text-primary",
        "red" => "red-text",
        "amber" => "amber",
        _ => "text-muted",
    };
    (view.label, color)
}

#[cfg(test)]
pub(crate) fn tag(phase: &str) -> (&'static str, &'static str) {
    phase_tag(phase, false)
}

/// `matchesFilter`.
fn matches(filter: &str, phase: &str) -> bool {
    match filter {
        "Running" => phase == "running",
        "Interrupted" => phase == "interrupted",
        "Completed" => phase == "completed",
        _ => true,
    }
}

/// Whose conversation it is: the first of its turns with an owner (`ownerOfEntry`), a teammate id.
fn owner_of<'a>(s: &'a State, entry: &Entry) -> Option<&'a str> {
    entry.members.iter().find_map(|id| s.mission_owners.get(id)).map(String::as_str)
}

/// A conversation remains live while any of its turns is actually running.
fn entry_phase(s: &State, entry: &Entry, running: &HashSet<String>) -> &'static str {
    if entry.members.iter().any(|id| running.contains(id)) {
        "running"
    } else {
        phase(s, &entry.leaf, running)
    }
}

/// What the filters and the owner leave on screen.
pub(crate) fn shown(s: &State, entries: &[Entry], running: &HashSet<String>) -> Vec<Entry> {
    entries
        .iter()
        .filter(|entry| matches(&s.missions.filter, entry_phase(s, entry, running)))
        .filter(|entry| s.missions.owner.as_deref().is_none_or(|owner| owner_of(s, entry) == Some(owner)))
        .cloned()
        .collect()
}

/// What may be deleted of what is shown: no conversation any of whose turns runs.
pub(crate) fn deletable(shown: &[Entry], running: &HashSet<String>) -> Vec<Entry> {
    shown.iter().filter(|entry| !entry.members.iter().any(|id| running.contains(id))).cloned().collect()
}

/// Whether the screen can delete at all (Electron's `onDeleteMissions`): with no data folder it offers no selection.
fn can_delete(s: &State) -> bool {
    !crate::startup_running_unknown(s) && (s.data.is_some() || s.demo)
}

pub(crate) fn refresh_running(s: &mut State) {
    if let Some(answer) = crate::read_engine_presentation(s) {
        s.missions.running = answer.running.iter().cloned().collect();
    }
}

/// Ctrl 1 and the palette's Conversations: everyone's, or the teammate it was last narrowed to.
pub(crate) fn open(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Missions);
    s.missions.armed = false;
    refresh_running(s);
}

#[cfg(test)]
/// Only this teammate's conversations (`missionsOwner`), as a teammate's card asks for.
pub(crate) fn open_for(s: &mut State, teammate_id: &str) {
    open(s);
    s.missions.owner = Some(teammate_id.to_owned());
}

pub(crate) fn close(s: &mut State) {
    s.missions.armed = false;
}

fn toggle(s: &mut State, key: &str) {
    s.missions.armed = false;
    if !s.missions.picked.remove(key) {
        s.missions.picked.insert(key.to_owned());
    }
}

/// The second press of Delete: only what is still deletable NOW goes, each conversation with every turn, through
/// the sidebar's own delete. A pick the filter hides stays picked; the first refusal is said in its own words.
fn delete_picked(s: &mut State) {
    s.missions.armed = false;
    if s.conversation_delete_waiting { return; }
    let entries = conversations(s);
    let going: Vec<_> = deletable(&shown(s, &entries, &s.missions.running), &s.missions.running)
        .into_iter().filter(|entry| s.missions.picked.contains(&entry.key))
        .map(|entry| (Some(entry.key), entry.members)).collect();
    let Some(store) = s.data.clone() else {
        s.status = "No native data folder for conversation organization.".into();
        s.status_tone = StatusTone::Amber;
        return;
    };
    crate::sidebar::begin_delete(s, store, going);
}

/// The header's one line (`ScreenHeader` meta): how many, the records' damage, what was priced, and how much is listed.
pub(crate) fn meta(s: &State, entries: &[Entry], shown: &[Entry]) -> String {
    let n = entries.len();
    let mut line = format!("{n} {}", if n == 1 { "conversation" } else { "conversations" });
    // The screen is the whole ledger and the sidebar only the open folder: how many of these are the folder's is said
    // when the two differ (Screens.tsx:376-386); a conversation stands where its newest turn ran.
    if let Some(here) = s.home.folder_path.as_deref().map(|folder| locust_core::people::workspace_id(std::path::Path::new(folder))) {
        let elsewhere = entries
            .iter()
            .filter(|e| s.ledger_summaries.get(&e.leaf).and_then(|m| m.workspace_id.as_deref()) != Some(here.as_str()))
            .count();
        if elsewhere > 0 {
            line.push_str(&format!(", {} in this folder", n - elsewhere));
        }
    }
    if let Some(damage) = s.recent_damage.words() {
        line.push_str(" · ");
        line.push_str(&damage);
    }
    let costs: Vec<_> = shown
        .iter()
        .flat_map(|e| e.members.iter())
        .map(|id| s.ledger_summaries.get(id).and_then(|m| m.cost.clone()))
        .collect();
    if let Some(total) = locust_core::benchmark::cost_total(&costs)
        && total.word == "priced"
    {
        line.push_str(&format!(" · {} across {} priced", total.line, total.runs));
    }
    if let Some(listed) = locust_core::native::listed_words(s.recent.len(), s.recent_total) {
        // The sidebar's sentence, inside this line as a clause.
        let mut chars = listed.chars();
        let first = chars.next().map(|c| c.to_lowercase().collect::<String>()).unwrap_or_default();
        line.push_str(&format!(" · {first}{}", chars.as_str()));
    }
    line
}

fn parse_ms(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|t| t.timestamp_millis())
}

/// The row's time column: every turn's span, summed (`durationText`), from its record's first write to its last.
pub(crate) fn elapsed(s: &State, entry: &Entry) -> String {
    let ms: i64 = entry
        .members
        .iter()
        .filter_map(|id| s.ledger_summaries.get(id))
        .map(|m| match (parse_ms(&m.created_at), parse_ms(&m.updated)) {
            (Some(a), Some(b)) => (b - a).max(0),
            _ => 0,
        })
        .sum();
    locust_core::ledger::duration_text(ms.max(0) as u64)
}

/// The counts cell: `3 turns · 1m 39s`; one turn says its checkpoints (`2 checkpoints · 41s`), or its time alone (a count
/// of none says nothing).
pub(crate) fn stats(s: &State, entry: &Entry) -> String {
    let elapsed = elapsed(s, entry);
    if entry.members.len() > 1 {
        return format!("{} turns · {elapsed}", entry.members.len());
    }
    match s.ledger_summaries.get(&entry.leaf).map_or(0, |m| m.checkpoints) {
        0 => elapsed,
        n => format!("{n} checkpoint{} · {elapsed}", if n == 1 { "" } else { "s" }),
    }
}

/// `costGlanceCell`: money, else `free` on a free model, else nothing (counted tokens say nothing).
pub(crate) fn cost_glance_cell(costs: &[Option<locust_core::benchmark::RunCost>], model: &str) -> String {
    // The turns' costs summed (`sumCosts`), said only when that sum is money (`moneyLine`).
    locust_core::benchmark::cost_total(costs)
        .filter(|total| total.word == "priced")
        .map(|total| total.line)
        .unwrap_or_else(|| if model.to_ascii_lowercase().ends_with("-free") { "free".into() } else { String::new() })
}

/// `costGlanceCell`: money, else `free` on a free model, else nothing.
fn cost(s: &State, entry: &Entry) -> String {
    let costs: Vec<_> = entry.members.iter().map(|id| s.ledger_summaries.get(id).and_then(|m| m.cost.clone())).collect();
    let model = s.ledger_summaries.get(&entry.leaf).map(|m| m.model.as_str()).unwrap_or("");
    cost_glance_cell(&costs, model)
}

/// The route as the composer's chip spells it (`routeChrome`).
fn route(s: &State, entry: &Entry) -> String {
    let Some(m) = s.ledger_summaries.get(&entry.leaf) else { return String::new() };
    if m.runtime.is_empty() {
        return String::new();
    }
    let name = locust_core::teammate_tooltip::model_display_name(&m.runtime, &m.model);
    locust_core::teammate_tooltip::route_chrome(&m.runtime, &m.model, &name, " / ")
}

/// The leaf's newest write, for its "when" (`shortAgo`).
fn last_at<'a>(s: &'a State, entry: &Entry) -> Option<&'a str> {
    s.recent.iter().find(|r| r.id == entry.leaf).map(|r| r.updated.as_str())
}

/// Hover title on the "when" column (`Screens.tsx:574` `new Date(mission.lastUpdatedAt).toLocaleString()`).
fn when_title(iso: Option<&str>) -> Option<String> {
    iso.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|at| at.with_timezone(&chrono::Local).format("%-m/%-d/%Y, %-I:%M:%S %p").to_string())
}

fn open_row(s: &mut State, leaf: &str, tx: &mut Tx) {
    if crate::send_away::open_row(s, leaf, tx) { return; }
    if let Some(row) = s.recent.iter().find(|r| r.id == leaf).cloned() {
        close(s);
        open_recent(s, row, tx);
    }
}

/// The list is narrower than its fixed columns allow (shell.css:11710 `@container (max-width: 1240px)`; 960 before
/// 0.415 gave the row its "when"): rows take two lines.
pub(crate) const NARROW_BELOW: f32 = 1240.0;

/// Whether the rows take two lines: the list's own width once it has been laid out, and before that what the window
/// leaves it, so opening the screen doesn't draw one line and then two.
pub(crate) fn narrow(rows: Option<f32>, window: Option<f32>, sidebar: f32, l: &crate::look::controls::Look) -> bool {
    rows.or_else(|| window.map(|w| w - sidebar - l.t.px("space-7") * 2.0)).is_some_and(|w| w <= NARROW_BELOW)
}

#[cfg(test)]
pub(crate) fn view(s: &State, p: &Palette, narrow: bool) -> El {
    view_with_viewport(s, p, narrow, 800.0)
}

/// `narrow`: the rows take two lines ([`narrow`]). `viewport_height` is the window's, for the empty state's 14vh.
pub(crate) fn view_with_viewport(s: &State, p: &Palette, narrow: bool, viewport_height: f32) -> El {
    let l = crate::look::controls::Look::of(p);
    let running = &s.missions.running;
    let entries = conversations(s);
    let shown = shown(s, &entries, running);
    let deletable = deletable(&shown, running);
    let picked_here: Vec<&Entry> = deletable.iter().filter(|e| s.missions.picked.contains(&e.key)).collect();
    let all_picked = !deletable.is_empty() && picked_here.len() == deletable.len();
    let can_delete = can_delete(s);
    let now_ms = chrono::Utc::now().timestamp_millis();

    // `.lc-screen`: the title bar, then each band with its own padding, the list scrolling under them.
    let mut body = col().key("missions-screen").w_full().h_full().min_h(0.0)
        .child(crate::conversation_board::screen_header(&l, "missions", "Conversations", &meta(s, &entries, &shown)));
    // shell.css:11639 `.lc-filters`.
    let band = || row().w_full().gap(l.t.px("space-3")).pt(14.0).px(l.t.px("space-7"));
    let caption = caption(&l);
    if let Some(owner) = &s.missions.owner {
        let name = s.teammates.iter().find(|t| &t.id == owner).map(|t| t.name.clone()).unwrap_or_else(|| owner.clone());
        let show_everyone = |s: &mut State, _: &mut Tx| s.missions.owner = None;
        body = body.child(
            band().key("missions-owner-band").role("status").child(
                filter_chip(&l, &format!("Only {name}’s · Show everyone’s"), true)
                    .key("missions-everyone")
                    .on_press_tx(show_everyone)
                    .on_key(crate::sidebar::enter_on_conversation_button(show_everyone)),
            ),
        );
    }
    if !s.recent.is_empty() {
        let mut filters = band().key("missions-filters");
        for name in FILTERS {
            let on = s.missions.filter.as_str() == name || (name == "All" && s.missions.filter.is_empty());
            let choose = move |s: &mut State, _: &mut Tx| s.missions.filter = name.to_owned();
            filters = filters.child(
                filter_chip(&l, name, on)
                    .key(format!("missions-filter-{}", name.to_lowercase()))
                    .on_press_tx(choose)
                    .on_key(crate::sidebar::enter_on_conversation_button(choose)),
            );
        }
        body = body.child(filters);
    }
    if can_delete && !picked_here.is_empty() {
        let count = picked_here.len();
        let armed = s.missions.armed;
        let delete_words = if armed { format!("Delete {count} for good?") } else { format!("Delete {count}") };
        let select_words = if all_picked { "Select none".to_owned() } else { format!("Select all {}", deletable.len()) };
        let every: Vec<String> = deletable.iter().map(|e| e.key.clone()).collect();
        let delete = row().key("missions-delete")
            .px(l.t.px("space-4")).py(4.0).radius(l.t.px("radius-control"))
            .border(1.0, l.c("red-border"))
            .fill(if armed { l.c("red-tint") } else { Color::TRANSPARENT })
            .role("button").label(delete_words.clone()).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(text(delete_words).font(caption).color(l.c("red-text")));
        let delete = if s.conversation_delete_waiting {
            delete.disabled(true).cursor(rune::Cursor::Default).hit()
        } else {
            let press = |s: &mut State, tx: &mut Tx| {
                if s.conversation_delete_waiting { return; }
                let now = tx.input_time().unwrap_or_else(std::time::Instant::now);
                if !s.missions.armed {
                    s.missions.armed = true;
                    s.missions.armed_at = Some(now);
                } else if s.missions.armed_at.is_none_or(|at| now.saturating_duration_since(at) >= std::time::Duration::from_millis(400)) {
                    delete_picked(s);
                }
            };
            delete.hover(l.c("red-tint")).on_press_tx(press)
                .on_key(crate::sidebar::enter_on_conversation_button(press))
        };
        let clear = |s: &mut State, _: &mut Tx| {
            s.missions.picked.clear();
            s.missions.armed = false;
        };
        let choose_all = move |s: &mut State, _: &mut Tx| {
            s.missions.armed = false;
            if all_picked {
                s.missions.picked.clear();
            } else {
                s.missions.picked = every.iter().cloned().collect();
            }
        };
        body = body.child(
            // shell.css:20333 `.lc-pickbar`.
            row()
                .key("missions-pickbar")
                // The list/filter band uses space-7. Give it its own room below
                // the filters; the referee's zero top margin also crowded them.
                .mx(l.t.px("space-7"))
                .mt(l.t.px("space-3"))
                .mb(l.t.px("space-3"))
                .gap(l.t.px("space-4"))
                .px(l.t.px("space-4"))
                .py(l.t.px("space-3"))
                .center_y()
                .radius(l.t.px("radius-control"))
                .fill(l.c("bg-raised"))
                .border(1.0, l.c("border-hairline"))
                .role("status")
                .child(text(format!("{count} selected")).key("missions-pickbar-count").font(l.ty.body).color(l.c("text-name")))
                .child(
                    text("Clear".to_owned())
                        .key("missions-clear").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
                        .font(caption)
                        .color(l.c("text-muted"))
                        .hover_group()
                        .group_color(l.c("text-secondary"))
                        .role("button")
                        .on_press_tx(clear)
                        .on_key(crate::sidebar::enter_on_conversation_button(clear)),
                )
                .child(
                    text(select_words)
                        .key("missions-select-all").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
                        .font(caption)
                        .color(l.c("text-muted"))
                        .hover_group()
                        .group_color(l.c("text-secondary"))
                        .role("button")
                        .on_press_tx(choose_all.clone())
                        .on_key(crate::sidebar::enter_on_conversation_button(choose_all)),
                )
                // Pushed to the far end, away from Clear: not under the pointer that just did something harmless.
                .child(row().grow(1.0))
                .child(delete),
        );
    }

    let unknown = crate::startup_running_unknown(s);
    if unknown {
        body = body.child(band().key("missions-running-unanswered").role("status")
            .child(text("Running conversations are not known yet.").font(type_::BODY).color(p.muted)));
    }
    let list: El = if shown.is_empty() && unknown {
        // No answer cannot prove that there are no running conversations,
        // even if the roster/history reader has not brought any rows yet.
        col()
    } else if shown.is_empty() && s.recent.is_empty() {
        crate::conversation_board::empty_state(
            &l,
            "missions-empty",
            &crate::look::icons::INBOX,
            "No conversations yet",
            "Start one from Home, or pick a teammate on the left. Every conversation is kept here, on this computer.",
            viewport_height,
        )
    } else if shown.is_empty() {
        text("No conversations match this filter.".to_owned()).key("missions-none-match").font(l.ty.body).color(p.muted)
    } else {
        let mut rows = col()
            .key("missions-rows")
            .w_full()
            .radius(crate::look::shape::MISSIONS_SCREEN_MISSIONS_ROWS)
            .fill(l.c("bg-raised"))
            .border(1.0, l.c("border-hairline"))
            .clip_rounded(crate::look::shape::MISSIONS_SCREEN_MISSIONS_ROWS);
        for (i, entry) in shown.iter().enumerate() {
            rows = rows.child(mission_row(s, &l, entry, running, can_delete, now_ms, i > 0, narrow, !picked_here.is_empty()));
        }
        rows
    };
    // shell.css:11666 `.lc-screen__scroll`.
    body.child(
        col()
            .key("missions-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pt(14.0)
            .px(l.t.px("space-7"))
            .pb(22.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list),
    )
}

/// The interface's face at `--lc-text-mono-caption`: the selection bar's words and what a conversation is doing.
fn caption(l: &crate::look::controls::Look) -> rune::TextStyle {
    type_::missions_words(l.t.px("text-mono-caption"))
}

/// shell.css:11646-11664 `.lc-filter`: the pointer's wash is for the ones not chosen.
fn filter_chip(l: &crate::look::controls::Look, label: &str, on: bool) -> El {
    let chip = row()
        .px(11.0)
        .py(5.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(if on { l.c("bg-bubble-user") } else { Color::TRANSPARENT })
        .border(1.0, if on { l.c("border-card") } else { Color::TRANSPARENT })
        .border_layout()
        .role("button").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .label(label.to_owned()).checked(on) // Screens.tsx:397,414: aria-pressed.
        .child(text(label.to_owned()).font(type_::BODY).color(l.c(if on { "text-primary" } else { "text-muted" })));
    if on { chip } else { chip.hover(l.c("bg-raised-2")) }
}

/// What a row's conversation waits on (App.tsx:9049-9053 `missionDoing`), under its title: "Pending: Run npm test".
fn pending(s: &State, entry: &Entry) -> Option<String> {
    s.pending_approvals.iter().find(|r| r.mission_id == entry.leaf).map(|r| format!("Pending: {}", r.summary))
}

/// Electron's `missionDoing` (App.tsx:9056-9060) with `REGISTER_WORD` (ThreadItems.tsx:1309-1318):
/// `word · label · detail`, omitting a label that is only thinking/working/starting and any empty part.
fn format_live_doing(register: &str, label: Option<&str>, detail: Option<&str>) -> Option<String> {
    let word = locust_core::thread_view::register_word(register);
    let said = label.map(str::trim).filter(|l| {
        !l.is_empty()
            && !l.eq_ignore_ascii_case("thinking")
            && !l.eq_ignore_ascii_case("working")
            && !l.eq_ignore_ascii_case("starting")
    });
    let detail = detail.filter(|d| !d.is_empty());
    let parts: Vec<&str> = [(!word.is_empty()).then_some(word), said, detail]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Whether `pane` already holds the snapshot for `mission_id` (without touching disk).
fn pane_matches(pane: &LedgerPane, mission_id: &str) -> bool {
    if !pane.snapshot.tip.is_empty() {
        pane.snapshot.tip == mission_id
    } else {
        pane.conversation.conversation_id.as_deref() == Some(mission_id)
    }
}

/// The same live reading already held by the window. Home needs its
/// action; Missions needs the register/label/detail. Neither reads a ledger.
enum HeldLiveTurn<'a> {
    Ledger(&'a locust_core::thread_view::LiveLine),
    Room(&'a locust_core::room_exchange::LiveTurn),
}

fn held_live_turn<'a>(s: &'a State, mission_id: &str) -> Option<HeldLiveTurn<'a>> {
    if let Some(live) = s
        .ledger
        .iter()
        .chain(s.parked_ledgers.iter().rev())
        .find(|pane| pane_matches(pane, mission_id))
        .filter(|pane| pane.snapshot.running)
        .and_then(|pane| pane.snapshot.live.as_ref())
    {
        return Some(HeldLiveTurn::Ledger(live));
    }
    if let Some(live) = s
        .compare
        .snapshots
        .get(mission_id)
        .filter(|snap| snap.running)
        .and_then(|snap| snap.live.as_ref())
    {
        return Some(HeldLiveTurn::Ledger(live));
    }
    s.rooms.transcripts.get(mission_id)
        .filter(|tr| tr.phase == "running")
        .and_then(|tr| tr.live.as_ref())
        .map(HeldLiveTurn::Room)
}

/// App.tsx:8966–8982,10098–10102: an outer Some means this active run
/// has a held live step, whose action is itself optional.
pub(super) fn held_live_action<'a>(s: &'a State, mission_id: &str) -> Option<Option<&'a str>> {
    Some(match held_live_turn(s, mission_id)? {
        HeldLiveTurn::Ledger(live) => live.action.as_deref(),
        HeldLiveTurn::Room(live) => live.action.as_deref(),
    })
}

/// App.tsx:9049-9060 missionDoing, passed as secondaryOf at :9594.
fn live_doing(s: &State, mission_id: &str) -> Option<String> {
    match held_live_turn(s, mission_id)? {
        HeldLiveTurn::Ledger(live) => format_live_doing(&live.register, Some(&live.label), live.detail.as_deref()),
        HeldLiveTurn::Room(live) => format_live_doing(&live.register, live.label.as_deref(), live.detail.as_deref()),
    }
}

/// The line under a conversation's title (`secondaryOf={missionDoing}`, App.tsx:9049-9060, App.tsx:9594):
/// a waiting approval beats what the run is doing; otherwise a running conversation whose transcript the
/// window already holds says its live line, and a finished or unheld conversation says nothing.
fn doing(s: &State, entry: &Entry, running: &HashSet<String>) -> Option<String> {
    if let Some(words) = pending(s, entry) {
        return Some(words);
    }
    if !running.contains(&entry.leaf) {
        return None;
    }
    live_doing(s, &entry.leaf)
}

#[allow(clippy::too_many_arguments)]
fn mission_row(
    s: &State,
    l: &crate::look::controls::Look,
    entry: &Entry,
    running: &HashSet<String>,
    can_delete: bool,
    now_ms: i64,
    ruled: bool,
    narrow: bool,
    selecting: bool,
) -> El {
    let key = entry.key.clone();
    let is_picked = s.missions.picked.contains(&key);
    let phase = entry_phase(s, entry, running);
    let live = phase == "running";
    let integrity_issues = entry.members.iter()
        .any(|id| s.ledger_summaries.get(id).is_some_and(|mission| mission.integrity_issues));
    let (word, ink) = phase_tag(phase, integrity_issues);
    let owner = owner_of(s, entry).and_then(|id| s.teammates.iter().find(|t| t.id == id)).map(|t| t.name.clone());
    let mut wrap = row()
        .key(format!("missions-row-{key}"))
        .w_full()
        .center_y()
        .pl(l.t.px("space-6"))
        .hover_group_focus()
        .fill(if is_picked { l.c("bg-selected") } else { Color::TRANSPARENT });
    if !is_picked {
        wrap = wrap.hover(l.c("hover-surface"));
    }
    if ruled {
        wrap = wrap.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
    }
    // Beside the row, never inside it: the row is a button, and a box inside one is neither valid nor reachable.
    if can_delete {
        let label = if live { format!("{} is still running", entry.title) } else { format!("Select {}", entry.title) };
        let mut boxed = row()
            .key(format!("missions-pick-{key}"))
            .w(14.0)
            .h(14.0)
            .shrink_weight(0.0)
            .center()
            .radius(crate::look::shape::MISSIONS_SCREEN_MISSION_ROW_MISSIONS_PICK)
            .border(1.0, if is_picked { l.c("lime") } else { l.c("border-control") })
            .fill(if is_picked { l.c("lime") } else { Color::TRANSPARENT })
            .role("checkbox")
            .label(label)
            .checked(is_picked);
        if is_picked {
            // The tick is cut out of the lime in the solid ground's colour, in Liquid glass too: Electron's box is the
            // system's own checkbox, whose tick no token of the page's reaches.
            let tick = crate::look::tokens(l.dark).color("bg-raised");
            boxed = boxed.child(text("✓".to_owned()).font(l.ty.mono).color(tick));
        }
        if live {
            boxed = crate::hover::tip(s, l, &format!("missions-pick-tip-{key}"), STILL_RUNNING, boxed.group_opacity(0.0, 0.35).disabled(true));
        } else {
            let key = key.clone();
            // shell.css:26226-26241: a box shows on the row pointed at, and on every row once one is picked, as Mail
            // and Finder show selection only while selecting.
            boxed = boxed.focusable(true).group_opacity(if selecting { 1.0 } else { 0.0 }, 1.0)
                .on_press(move |s: &mut State| toggle(s, &key));
        }
        wrap = wrap.child(boxed);
    }
    let leaf = entry.leaf.clone();
    let cell = |words: String, k: &str, width: f32| {
        text(words).key(format!("missions-{k}-{key}")).font(l.ty.mono).color(l.c("text-muted")).w(width).truncate()
    };
    // `.lc-rail__dot` (shell.css:9434), 7 across, in the grid's 14-point first column.
    let dot = row().w(14.0).shrink_weight(0.0).child(
        el().size(7.0, 7.0).radius(crate::look::shape::MISSIONS_SCREEN_MISSION_ROW_MISSIONS).fill(l.c(ink)));
    let mut title = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(entry.title.clone())
            .key(format!("missions-title-{key}"))
            .font(type_::missions_words(l.t.px("text-body")))
            .color(l.c("text-primary"))
            .w_full()
            .truncate());
    if let Some(words) = doing(s, entry, running) {
        title = title.child(text(words).key(format!("missions-doing-{key}")).font(caption(l)).color(l.c("text-muted")).w_full().truncate());
    }
    let when_at = last_at(s, entry);
    let mut when = text(crate::rail::short_ago(when_at, now_ms).unwrap_or_default())
        .key(format!("missions-when-{key}"))
        .font(type_::MISSIONS_WHEN)
        .color(l.c("text-muted"))
        .w(56.0)
        .align(rune::Align::End);
    if let Some(title) = when_title(when_at) {
        when = when.help(title);
    }
    // The narrow form's third and fourth columns are wider (170/128): the counts and the cost sit under them.
    let (who_w, tag_w) = if narrow { (170.0, 128.0) } else { (130.0, 104.0) };
    let who = text(owner.unwrap_or_else(|| "—".into()))
        .key(format!("missions-owner-{key}"))
        .font(l.ty.body)
        .color(l.c("text-control-fg"))
        .w(who_w)
        .truncate();
    let state = text(word.to_owned())
        .key(format!("missions-tag-{key}"))
        .font(l.ty.body)
        .color(l.c(ink))
        .w(tag_w)
        .align(rune::Align::End)
        .truncate();
    // The model in the interface's face behind its agent's mark (an own model stands by its own name alone).
    let meta = s.ledger_summaries.get(&entry.leaf);
    let mut on = row().key(format!("missions-route-{key}")).center_y().min_w(0.0);
    if let Some(m) = meta.filter(|m| !locust_core::teammate_tooltip::is_own_route(&m.model))
        && let Some(mark) = crate::look::controls::agent_mark(l, &m.runtime, 11.0, l.c("text-muted"))
    {
        // `.lc-runtimemark.is-inline`: 0.42em after it.
        on = on.child(mark.shrink_weight(0.0).mr(0.42 * type_::MISSIONS_ROUTE_PX));
    }
    let on = on.child(
        text(route(s, entry))
            .key(format!("missions-route-words-{key}"))
            .font(type_::MISSIONS_ROUTE)
            .color(l.c("text-muted"))
            .min_w(0.0)
            .shrink()
            .truncate());
    let open = move |s: &mut State, tx: &mut Tx| open_row(s, &leaf, tx);
    let button = row()
        .key(format!("missions-open-{key}"))
        .grow(1.0)
        .min_w(0.0)
        .px(l.t.px("space-6"))
        .py(13.0)
        .role("button").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .label(entry.title.clone())
        .on_press_tx(open.clone())
        .on_key(crate::sidebar::enter_on_conversation_button(open));
    let button = if narrow {
        // Below `NARROW_BELOW` points of list (shell.css's container query): who and what on the first line, the route, the
        // counts and the cost under them, so the title is never the column squeezed to nothing.
        let first = row().w_full().gap(14.0).center_y().child(dot).child(title).child(when).child(who).child(state);
        let second = row()
            .w_full()
            .gap(14.0)
            .center_y()
            .child(row().w(14.0).shrink_weight(0.0))
            .child(on.grow(1.0))
            .child(row().w(56.0))
            .child(cell(stats(s, entry), "stats", 170.0))
            .child(cell(cost(s, entry), "cost", 128.0).align(rune::Align::End).help(COST_TITLE));
        button.child(col().w_full().min_w(0.0).gap(4.0).child(first).child(second))
    } else {
        button
            .gap(14.0)
            .center_y()
            .child(dot)
            .child(title)
            .child(when)
            .child(who)
            .child(on.w(190.0))
            .child(cell(stats(s, entry), "stats", 124.0))
            .child(cell(cost(s, entry), "cost", 118.0).help(COST_TITLE))
            .child(state)
    };
    wrap.child(button)
}

#[cfg(test)]
#[path = "missions_screen_tests.rs"]
mod missions_screen_tests;

#[cfg(test)]
#[path = "missions_screen_look_tests.rs"]
mod look_tests;

#[cfg(test)]
#[path = "design_pass_holds_tests.rs"]
mod design_pass_holds_tests;

#[cfg(test)]
#[path = "missions_screen_integrity_tests.rs"]
mod integrity_tests;

#[cfg(test)]
#[path = "one_fact_one_surface_tests.rs"]
mod one_fact_one_surface_tests;

#[cfg(test)]
#[path = "torn_ledger_header_tests.rs"]
mod torn_ledger_header_tests;

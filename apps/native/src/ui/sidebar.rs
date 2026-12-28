use super::*;
use rune_kit::ScrollBar as _;
use crate::conversation_list::{
    SidebarMission, conversation_keys, held_for, narrowing_line, needs_you_pinned_and_recent, rows_with_children,
};
use crate::conversation_search::missions_matching;
use crate::settled::is_put_away;

/// A run that is never a conversation: Scout's own looks and a comparison's judge (App.tsx `isHiddenRun`). Scout names
/// its looks' turns in its state (`lookIds`); a turn that says it was started by Scout or a judge is one too.
pub(super) fn is_background_run(s: &State, id: &str) -> bool {
    s.scout.state.as_ref().is_some_and(|scout| scout.look_ids.iter().any(|look| look == id))
        || matches!(
            s.ledger_summaries.get(id).and_then(|m| m.started_by_kind.as_deref()),
            Some("scout" | "judge")
        )
}

/// Electron's `listedAsMission` (`apps/desktop/src/renderer/src/status.ts:1528-1533` at `3f8b2e0b2`):
/// a run belongs in the sidebar once it has a mission id (settled or live), or while it is still starting
/// (active without an id yet, so the teammate reads as working from the moment Send is pressed).
/// A refused send that settled without ever being given an id is dropped.
pub(super) fn listed_as_mission(mission_id: Option<&str>, active: bool) -> bool {
    mission_id.is_some_and(|id| !id.is_empty()) || active
}

/// Deterministic timestamp one second newer than the newest row in `s.recent` (never reading the wall clock),
/// so a newly sent or open conversation with no timestamp yet sorts first in the sidebar and in `faces_by_recency`.
fn newer_than_recent(recent: &[ConversationRow]) -> Option<String> {
    recent
        .iter()
        .filter_map(|r| chrono::DateTime::parse_from_rfc3339(&r.updated).ok())
        .max()
        .map(|dt| (dt + chrono::Duration::seconds(1)).to_rfc3339())
}

/// The open or starting conversation row when `s.recent` has not listed it yet (`App.tsx:8263-8362` at `3f8b2e0b2`).
fn append_open_conversations(
    s: &State,
    by_id: &HashMap<&str, &ConversationRow>,
    judges: &std::collections::HashSet<String>,
    reruns: &std::collections::HashSet<String>,
    rows: &mut Vec<SidebarMission>,
) {
    let is_listed_or_hidden = |id: &str, rows: &[SidebarMission]| -> bool {
        by_id.contains_key(id)
            || judges.contains(id)
            || reruns.contains(id)
            || is_background_run(s, id)
            || rows.iter().any(|r| conversation_keys(r).iter().any(|k| k == id))
    };

    if let Some(pane) = &s.ledger {
        let tip = (!pane.snapshot.tip.is_empty()).then_some(pane.snapshot.tip.as_str());
        let conv_id = pane.conversation.conversation_id.as_deref().filter(|id| !id.is_empty());
        let mission_id = tip.or(conv_id);
        let active = pane.snapshot.running
            || pane.after_tip.is_some()
            || s.flight.as_ref().is_some_and(|f| {
                f.teammate_id == pane.header.id
                    && (f.conversation_id.as_deref() == conv_id || f.conversation_id.as_deref() == tip)
            });
        let mut member_ids: Vec<String> = Vec::new();
        for id in pane
            .snapshot
            .turn_metas
            .iter()
            .map(|m| m.mission_id.as_str())
            .chain(conv_id)
            .chain(tip)
        {
            if !id.is_empty() && !member_ids.iter().any(|k| k == id) {
                member_ids.push(id.to_owned());
            }
        }
        if (active || !s.demo)
            && listed_as_mission(mission_id, active)
            && !member_ids.iter().any(|id| is_listed_or_hidden(id, rows))
        {
            let id = mission_id
                .map(str::to_owned)
                .unwrap_or_else(|| format!("pending:{}", pane.header.id));
            if member_ids.is_empty() {
                member_ids.push(id.clone());
            }
            let root_id = pane
                .snapshot
                .turn_metas
                .first()
                .map(|m| m.mission_id.as_str())
                .filter(|id| !id.is_empty())
                .or(conv_id)
                .unwrap_or(id.as_str())
                .to_owned();
            let prompt = pane
                .snapshot
                .turn_metas
                .first()
                .map(|m| m.prompt.as_str())
                .filter(|t| !t.trim().is_empty())
                .or_else(|| {
                    pane.items.iter().find_map(|item| match item {
                        ledger::Item::User(words) if !words.trim().is_empty() => Some(words.as_str()),
                        _ => None,
                    })
                })
                .or_else(|| {
                    pane.conversation
                        .turns
                        .iter()
                        .find(|(who, text)| who == "You" && !text.trim().is_empty())
                        .map(|(_, text)| text.as_str())
                })
                .or_else(|| s.flight.as_ref().and_then(|f| f.message.as_deref()).filter(|t| !t.trim().is_empty()))
                .unwrap_or("");
            let title = locust_core::ledger::mission_title(prompt);
            let title = if title.is_empty() { "Conversation".into() } else { title };
            let last_at = pane
                .snapshot
                .timings
                .last()
                .and_then(|t| t.last_at.as_deref().or(t.first_at.as_deref()))
                .filter(|t| !t.is_empty())
                .or_else(|| pane.snapshot.live.as_ref().map(|l| l.started_at.as_str()).filter(|t| !t.is_empty()))
                .or_else(|| pane.snapshot.turn_metas.last().map(|m| m.created_at.as_str()).filter(|t| !t.is_empty()))
                .map(str::to_owned)
                .or_else(|| newer_than_recent(&s.recent));
            let phase = if active {
                "running"
            } else if pane.snapshot.failed {
                "failed"
            } else {
                "completed"
            };
            let mut mission = SidebarMission {
                mission_id: id,
                title,
                phase: phase.into(),
                last_at,
                root_id: Some(root_id),
                member_ids,
                owner_id: (pane.header.id != LEDGER_TARGET).then(|| pane.header.id.clone()),
                said: prompt.to_owned(),
                nested_under: None,
                integrity_issue_count: 0,
                needs_you: false,
                app_started: pane
                    .snapshot
                    .turn_metas
                    .first()
                    .and_then(|m| m.started_by_kind.as_deref())
                    == Some("mcp"),
            };
            if let Some(named) = crate::auto_names::name_for(s, &mission) {
                mission.title = named.clone();
            }
            rows.push(mission);
        }
    }

    // Every start has a row until it takes an id (App.tsx:8330-8347), the ones left behind too, in the order they were
    // sent: opening one must not move it under the pointer.
    let mut starts: Vec<(u64, SidebarMission)> = s.detached_sends.iter()
        .filter_map(|send| {
            let (id, flight) = send.row()?;
            Some((send.attempt(), live_row(s, id, flight, flight.message.as_deref().unwrap_or(""))))
        })
        .collect();
    if let Some(flight) = &s.flight {
        let mission_id = flight.conversation_id.as_deref().filter(|id| !id.is_empty());
        let active = s.sending.is_pending() || flight.message.is_some() || mission_id.is_some();
        let covered = mission_id.is_some_and(|id| is_listed_or_hidden(id, rows))
            || (mission_id.is_none() && is_listed_or_hidden(&format!("pending:{}", flight.teammate_id), rows));
        if listed_as_mission(mission_id, active) && !covered {
            let id = mission_id
                .map(str::to_owned)
                .unwrap_or_else(|| format!("pending:{}", flight.teammate_id));
            let prompt = flight
                .message
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .or_else(|| {
                    s.conversations.get(&flight.teammate_id).and_then(|c| {
                        c.turns
                            .iter()
                            .find(|(who, text)| who == "You" && !text.trim().is_empty())
                            .map(|(_, text)| text.as_str())
                    })
                })
                .unwrap_or("");
            starts.push((crate::send_away::attempt_on_screen(s), live_row(s, id, flight, prompt)));
        }
    }
    for admitted in &s.send_admitted_rows {
        if !is_listed_or_hidden(&admitted.conversation, rows)
            && !is_listed_or_hidden(&admitted.turn, rows)
            && !starts.iter().any(|(_, row)| row.mission_id == admitted.conversation)
        {
            let prompt = admitted.flight.message.as_deref().unwrap_or("");
            starts.push((admitted.attempt, live_row(s, admitted.conversation.clone(), &admitted.flight, prompt)));
        }
    }
    starts.sort_by_key(|(attempt, _)| std::cmp::Reverse(*attempt));
    rows.extend(starts.into_iter().map(|(_, row)| row));
}

/// A running row for a send the list has no record of yet.
fn live_row(s: &State, id: String, flight: &Flight, prompt: &str) -> SidebarMission {
    let title = locust_core::ledger::mission_title(prompt);
    let title = if title.is_empty() { "Conversation".into() } else { title };
    let mut mission = SidebarMission {
        mission_id: id.clone(),
        title,
        phase: "running".into(),
        last_at: newer_than_recent(&s.recent),
        root_id: Some(id.clone()),
        member_ids: vec![id],
        owner_id: (flight.teammate_id != LEDGER_TARGET).then(|| flight.teammate_id.clone()),
        said: prompt.to_owned(),
        nested_under: None,
        integrity_issue_count: 0,
        needs_you: false,
        app_started: false,
    };
    if let Some(named) = crate::auto_names::name_for(s, &mission) {
        mission.title = named.clone();
    }
    mission
}

/// The identical Native send may reach the list before its worker's reply gives the flight a mission ID.
fn awaiting_send_id(s: &State) -> Option<&str> {
    let flight = s.flight.as_ref()?;
    if flight.conversation_id.is_none() && flight.message.is_some() {
        s.window_send_id.as_deref()
    } else {
        None
    }
}

pub(super) fn recent_as_missions(s: &State) -> Vec<SidebarMission> {
    recent_missions(s).as_ref().clone()
}

/// The sidebar's conversations, built once per window build (view_memo.rs) and shared: read this where a borrow will do.
pub(super) fn recent_missions(s: &State) -> std::rc::Rc<Vec<SidebarMission>> {
    s.view_memo.recent(|| build_recent_missions(s))
}

fn build_recent_missions(s: &State) -> Vec<SidebarMission> {
    recent_list_built();
    let judges = locust_core::compare::judge_mission_ids(&s.compare.compares);
    let reruns = locust_core::compare::rerun_mission_ids(&s.compare.compares);
    let mut rows = Vec::new();
    let by_id: HashMap<_, _> = s.recent.iter().map(|m| (m.id.as_str(), m)).collect();
    let mut groups: Vec<(String, Vec<&ConversationRow>)> = Vec::new();
    // Each root's place in `groups`: a find over every group for every row was hashing and comparing strings by the
    // thousand on every build (perf pass, 11 Dec).
    let mut group_at: HashMap<&str, usize> = HashMap::new();
    let awaiting_sends: Vec<&str> = awaiting_send_id(s).into_iter()
        .chain(s.detached_sends.iter().filter_map(|send| send.awaiting_send_id()))
        .collect();
    // Where each conversation walked so far starts, or None while its own chain is being walked. Every turn of a chain
    // starts where the first one walked did, so a parent is followed once: 300 turns used to follow 44,850 (job 203 C).
    let mut root_of: HashMap<&str, Option<&str>> = HashMap::new();
    for item in &s.recent {
        // Electron's live row outranks the same history row (App.tsx:8360-8364). Until the
        // receipt gives this flight a mission id, only its exact Native send marker can match.
        if !awaiting_sends.is_empty()
            && s.ledger_summaries.get(&item.id).and_then(|m| m.window_send_id.as_deref())
                .is_some_and(|id| awaiting_sends.contains(&id))
        {
            continue;
        }
        if judges.contains(&item.id) || reruns.contains(&item.id) || is_background_run(s, &item.id) {
            continue;
        }
        let mut root = item.id.as_str();
        // The chain walked so far, oldest last; a parent already on it is a cycle, starting where it first stood.
        let mut path = Vec::new();
        loop {
            match root_of.get(root) {
                Some(Some(known)) => {
                    root = *known;
                    break;
                }
                Some(None) => {
                    // Electron groups such a record by its stored rootId (status.ts:1528–1569).
                    // Native stores only parent links: use the oldest member of the cycle
                    // (stable ID for equal timestamps), never a branch leading to it.
                    let cycle_start = path.iter().position(|id| *id == root).unwrap_or(0);
                    root = path[cycle_start..]
                        .iter()
                        .copied()
                        .min_by_key(|id| (s.ledger_summaries.get(*id).map_or("", |m| m.created_at.as_str()), *id))
                        .unwrap_or(root);
                    break;
                }
                None => {}
            }
            root_of.insert(root, None);
            path.push(root);
            parent_followed();
            match s.ledger_summaries.get(root).and_then(|m| m.parent.as_deref()) {
                Some(parent) if by_id.contains_key(parent) => root = parent,
                _ => break,
            }
        }
        for id in path {
            root_of.insert(id, Some(root));
        }
        if let Some(&at) = group_at.get(root) {
            groups[at].1.push(item);
        } else {
            group_at.insert(root, groups.len());
            groups.push((root.to_owned(), vec![item]));
        }
    }
    for (root, mut members) in groups {
        members.sort_by_key(|m| {
            s.ledger_summaries
                .get(&m.id)
                .map(|m| m.created_at.as_str())
                .unwrap_or("")
        });
        let continued: std::collections::HashSet<_> = members
            .iter()
            .filter_map(|m| s.ledger_summaries.get(&m.id)?.parent.as_deref())
            .collect();
        let Some(leaf) = members
            .iter()
            .rev()
            .find(|m| !continued.contains(m.id.as_str()))
            .or_else(|| members.last())
        else {
            continue;
        };
        let mut mission = SidebarMission {
            mission_id: leaf.id.clone(),
            title: by_id
                .get(root.as_str())
                .map(|m| m.title.clone())
                .unwrap_or_else(|| leaf.title.clone()),
            phase: leaf.state.clone(),
            last_at: Some(leaf.updated.clone()),
            root_id: Some(root),
            member_ids: members.iter().map(|m| m.id.clone()).collect(),
            owner_id: None,
            said: members
                .iter()
                .filter_map(|m| s.ledger_summaries.get(&m.id).map(|m| m.words.as_str()))
                .collect::<Vec<_>>()
                .join(" · "),
            nested_under: None,
            integrity_issue_count: 0,
            needs_you: false,
            app_started: false,
        };
        if let Some(title) = crate::auto_names::name_for(s, &mission) {
            mission.title = title.clone();
        }
        // Who started its first turn: the root's record, else the earliest turn listed, else this one.
        let kind = |id: &str| s.ledger_summaries.get(id).map(|m| m.started_by_kind.as_deref());
        mission.app_started = crate::conversation_list::app_started_conversation(
            kind(&leaf.id).flatten(),
            members.first().and_then(|m| kind(&m.id)),
            mission.root_id.as_deref().and_then(kind),
        );
        rows.push(mission);
    }
    append_open_conversations(s, &by_id, &judges, &reruns, &mut rows);
    let mut list = crate::conversation_list::conversation_rows(&rows);
    let nested_rows: Vec<locust_core::relay::NestedRow> = list
        .iter()
        .map(|m| locust_core::relay::NestedRow {
            mission_id: m.mission_id.clone(),
            member_ids: m.member_ids.clone(),
        })
        .collect();
    // The first row of each id, as the find it replaced took.
    let mut row_of: HashMap<&str, &SidebarMission> = HashMap::new();
    for r in &list {
        row_of.entry(r.mission_id.as_str()).or_insert(r);
    }
    let parents = locust_core::relay::nested_under(&nested_rows, |nr| {
        let row = *row_of.get(nr.mission_id.as_str())?;
        let root_id = row.root_id.as_deref().unwrap_or(&row.mission_id);
        let summary = s.ledger_summaries.get(root_id)?;
        if summary.started_by_kind.as_deref() != Some("relay") {
            return None;
        }
        summary
            .peer_links
            .iter()
            .find(|l| l.direction == "received")
            .and_then(|l| {
                s.workroom_messages
                    .get(&l.message_id)
                    .map(|msg| msg.from_mission.clone())
            })
            .or_else(|| summary.relay.as_ref().and_then(|r| r.root_mission_id.clone()))
    });
    drop(row_of);
    let shown = s.ledger.as_ref().filter(|pane| !pane.loading && !pane.snapshot.tip.is_empty());
    // The just-drawn turn can settle before the history job publishes its next list.
    // Read that event only for the matching tip, never for an older turn or another row.
    let shown_cancelled = shown.is_some_and(|pane| !turn_running(s)
        && matches!(pane.snapshot.run_end, Some(ledger::RunEnd::Cancelled)));
    let shown_decision = shown.is_some_and(|_| crate::decision_card::waits_for_completed_decision(s));
    for m in &mut list {
        if let Some(parent) = parents.get(&m.mission_id) {
            m.nested_under = Some(parent.clone());
        }
        let shown_tip = shown.filter(|pane| pane.snapshot.tip == m.mission_id);
        if shown_tip.is_some() && shown_cancelled {
            m.phase = "cancelled".into();
        }
        // The pane can already be drawing a decision even though the history projection has not caught up.
        // With a real projected tip, let the same guard as the mounted card decide whether that question is open.
        let decision = if shown_tip.is_some_and(|p| p.snapshot.tip_decision.is_some()) {
            shown_decision
        } else {
            recorded_waiting_question(s, m).is_some()
        };
        m.needs_you = conversation_keys(m).iter().any(|key| s.home.waiting_for.contains_key(key)) || decision;
    }
    list
}

/// Only the newest turn can still ask a question; a follow-up answers the older one.
pub(super) fn recorded_waiting_question<'a>(s: &'a State, mission: &SidebarMission) -> Option<&'a str> {
    (mission.phase == "completed").then_some(())?;
    s.ledger_summaries.get(&mission.mission_id)?.waiting_question.as_deref()
}

/// Find the comparison through any turn, including an answer that was replaced by a retry.
fn comparison_slot<'a>(
    compares: &'a [locust_core::compare::Compare],
    ids: &[String],
) -> Option<(&'a locust_core::compare::Compare, &'a locust_core::compare::CompareSlot)> {
    compares.iter().find_map(|compare| {
        let slot = compare.slots.iter().find(|slot| {
            slot.mission_ids.iter().chain(&slot.retried).any(|id| ids.contains(id))
        })?;
        Some((compare, slot))
    })
}

pub(super) fn comparison_of<'a>(s: &'a State, ids: &[String]) -> Option<&'a locust_core::compare::Compare> {
    comparison_slot(&s.compare.compares, ids).map(|(compare, _)| compare)
}

fn comparison_member_ids(row: &SidebarMission) -> &[String] {
    if row.member_ids.is_empty() { std::slice::from_ref(&row.mission_id) } else { &row.member_ids }
}

pub(super) fn comparison_row_visible(s: &State, row: &SidebarMission) -> bool {
    let ids = comparison_member_ids(row);
    let Some((compare, slot)) = comparison_slot(&s.compare.compares, ids) else { return true };
    let visible = compare.kept.as_ref().map(|kept| kept.slot)
        .or_else(|| compare.slots.iter().find(|slot| !slot.mission_ids.is_empty()).map(|slot| slot.slot));
    Some(slot.slot) == visible && slot.mission_ids.iter().any(|id| ids.contains(id))
}

pub(super) fn open_comparison(s: &mut State, id: &str) {
    crate::pages::show(s, crate::pages::Page::Compare);
    s.compare.active_id = Some(id.to_owned());
    sync_draft_key(s);
    crate::compare_view::read_catalog_if_needed(s);
}

fn undecided_comparison<'a>(s: &'a State, row: &SidebarMission) -> Option<&'a locust_core::compare::Compare> {
    comparison_of(s, comparison_member_ids(row)).filter(|compare| compare.kept.is_none())
}

pub(super) fn open_sidebar_mission(s: &mut State, row: &SidebarMission, tx: &mut Tx) {
    if crate::send_away::open_row(s, &row.mission_id, tx) { return; }
    let compare_id = undecided_comparison(s, row).map(|compare| compare.compare_id.clone());
    if let Some(item) = s.recent.iter().find(|item| item.id == row.mission_id).cloned() {
        s.compare.active_id = None;
        open_recent(s, item, tx);
    }
    if let Some(id) = compare_id {
        open_comparison(s, &id);
    }
}

/// Sidebar.tsx:546–552. One alarm for the earliest future snooze;
/// the list holds the same clock reading until the alarm lands.
#[derive(Default)]
pub(super) struct SnoozeClock {
    shown_ms: Option<i64>,
    alarm: Option<(i64, f64)>,
}

pub(super) fn poll_snoozes(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    const SNOOZE_LATE_MS: i64 = 500;
    const MAX_TIMEOUT_MS: i64 = 2_147_000_000;
    let hidden = crate::pages::is(s, crate::pages::Page::Boot) || !tx.shown();
    let clock = &mut s.sidebar_snooze;
    if hidden {
        // A hidden list asks for no more timer wakes. Retain its prior
        // reading so the first shown frame detects an expiry while away.
        clock.alarm = None;
        return false;
    }
    let wall = (crate::label_wall_seconds(now) * 1000.0).round() as i64;
    let landed = clock.alarm.is_some_and(|(_, due)| now >= due - 1e-6);
    if landed {
        clock.alarm = None;
    }
    let previous = clock.shown_ms;
    if clock.alarm.is_none() {
        clock.shown_ms = Some(wall);
    }
    // Read only on data polls (not every animation frame). An expiry or
    // a change to the earliest snooze replaces this one-shot alarm.
    let shown = clock.shown_ms.unwrap_or(wall);
    let (mut end, mut caught_up) = (None, false);
    for at in s.org.settled.values()
        .filter_map(|entry| chrono::DateTime::parse_from_rfc3339(entry.until.as_deref()?).ok())
        .map(|at| at.timestamp_millis())
    {
        if at > shown {
            end = Some(end.map_or(at, |before: i64| before.min(at)));
        } else if previous.is_some_and(|before| before < at) {
            caught_up = true;
        }
    }
    if end != clock.alarm.map(|(end, _)| end) {
        clock.alarm = end.map(|end| {
            let wait_ms = end.saturating_sub(wall).saturating_add(SNOOZE_LATE_MS).clamp(1, MAX_TIMEOUT_MS);
            let wait = std::time::Duration::from_millis(wait_ms as u64);
            tx.wake_after(wait);
            (end, now + wait.as_secs_f64())
        });
    }
    landed || caught_up
}

pub(super) fn sidebar_missions_now(s: &State) -> Vec<SidebarMission> {
    let now_ms = s.sidebar_snooze.shown_ms.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    let selected = selected_conversation(s)
        .and_then(|(_, c)| c.conversation_id.clone())
        .or_else(|| s.ledger.as_ref().map(|p| p.snapshot.tip.clone()));
    let query = s.sidebar_query.text.clone();
    let searching = !query.trim().is_empty();
    let missions = recent_missions(s);
    let visible: Vec<SidebarMission> = missions
        .iter()
        .filter(|m| comparison_row_visible(s, m))
        .filter(|m| {
            let entry = held_for(m, &s.org.settled);
            let put_away = is_put_away(m.last_at.as_deref(), entry, now_ms);
            // A settled conversation that waits on the person is still listed (Sidebar.tsx `mission.needsYou ||`).
            if !put_away || m.needs_you {
                return true;
            }
            // Settled rows hide unless selected or searching (Electron Sidebar).
            searching
                || selected
                    .as_deref()
                    .is_some_and(|id| conversation_keys(m).iter().any(|k| k == id))
        })
        .cloned()
        .collect();
    let visible: Vec<SidebarMission> =
        visible.into_iter().filter(|m| crate::conversation_list::conversation_source_matches(m, s.sidebar_source)).collect();
    // A face's filter narrows the list to that teammate's conversations (Sidebar.tsx `faceFilter`).
    let visible: Vec<SidebarMission> = match s.sidebar_face_filter.as_deref() {
        Some(face) => visible.into_iter().filter(|m| row_owner(s, m).as_deref() == Some(face)).collect(),
        None => visible,
    };
    let matched: Vec<SidebarMission> = missions_matching(
        &visible,
        &query,
        Some(|row: &SidebarMission| {
            s.recent
                .iter()
                .find(|r| r.id == row.mission_id)
                .map(|r| r.teammate.clone())
        }),
    )
    .into_iter()
    .cloned()
    .collect();
    matched
}

/// The teammate a conversation belongs to (conversationList.ts `ownerOf`): the row's own owner, the team file's, else
/// the teammate its turns were listed under.
pub(super) fn row_owner(s: &State, item: &SidebarMission) -> Option<String> {
    item.owner_id.clone()
        .or_else(|| known_owner(s, &item.mission_id).map(str::to_owned))
        .or_else(|| {
            let keys = conversation_keys(item);
            let name = s.recent.iter().find(|r| keys.contains(&r.id) && !r.teammate.is_empty())?.teammate.as_str();
            s.teammates.iter().find(|mate| mate.name == name).map(|mate| mate.id.clone())
        })
}

/// Faces drawn in the strip when the whole team fits, and when a `+N` count shares the row (Sidebar.tsx).
pub(super) const FACES_WITHOUT_CHIP: usize = 5;
pub(super) const FACES_WITH_CHIP: usize = 4;

/// How many faces the strip draws for a team of `team`: all of five or fewer, else four and a count.
pub(super) fn shown_face_count(team: usize) -> usize {
    if team <= FACES_WITHOUT_CHIP { team } else { FACES_WITH_CHIP }
}

/// The team, the ones being worked with first (Sidebar.tsx `facesByRecency`): each by its newest conversation's time,
/// one with none (or none that is a time) last, ties kept in roster order.
pub(super) fn faces_by_recency<'a>(teammates: &'a [Teammate], owned: &[(Option<String>, Option<String>)]) -> Vec<&'a Teammate> {
    let newest = |id: &str| {
        owned.iter()
            .filter(|(owner, _)| owner.as_deref() == Some(id))
            .filter_map(|(_, at)| chrono::DateTime::parse_from_rfc3339(at.as_deref()?).ok())
            .map(|at| at.timestamp_millis())
            .fold(0, i64::max)
    };
    let mut order: Vec<&Teammate> = teammates.iter().collect();
    order.sort_by_key(|mate| std::cmp::Reverse(newest(&mate.id)));
    order
}

/// The routine whose replay began this conversation (App.tsx `routineOf(run.startedBy) ?? routineOf(root.startedBy)`).
pub(super) fn row_routine(s: &State, item: &SidebarMission) -> Option<String> {
    let of = |id: &str| s.ledger_summaries.get(id)
        .and_then(|m| crate::conversation_list::routine_of(m.started_by_kind.as_deref(), m.started_by_routine.as_deref()));
    of(&item.mission_id).or_else(|| item.root_id.as_deref().and_then(of))
}

/// Who a run belongs to: the owners the list was read with, the team file's, else the teammate it was listed under.
pub(super) fn known_owner<'a>(s: &'a State, id: &str) -> Option<&'a str> {
    // App.tsx:1579–1586,8092–8095: the renderer's owner map and roster
    // are already held when the row draws. Never stat either profile here.
    s.mission_owners.get(id).map(String::as_str)
        .or_else(|| (!s.mission_owners_known).then(|| s.people_panel.team["missionOwners"][id].as_str()).flatten())
}

fn run_owner(s: &State, id: &str) -> Option<String> {
    known_owner(s, id).map(str::to_owned)
        .or_else(|| {
            let name = s.recent.iter().find(|r| r.id == id && !r.teammate.is_empty())?.teammate.as_str();
            s.teammates.iter().find(|mate| mate.name == name).map(|mate| mate.id.clone())
        })
}

/// App.tsx `routineStepByTeammate`: the routine step a teammate is replaying right now -- its name, the step, and of
/// how many -- from a running run a saved routine started.
pub(super) fn routine_step_of(s: &State, teammate: &str) -> Option<(String, usize, usize)> {
    s.ledger_summaries.values().filter(|m| m.running).find_map(|m| {
        let id = crate::conversation_list::routine_of(m.started_by_kind.as_deref(), m.started_by_routine.as_deref())?;
        let routine = s.org.routines.iter().find(|r| r.id == id)?;
        (run_owner(s, &m.mission_id).as_deref() == Some(teammate)).then_some((routine.name.clone(), m.started_by_step?, routine.steps))
    })
}

/// The teammate's live activity is handing work to a subagent (App.tsx `liveActivity[teammateId] === 'delegating'`),
/// read as their face reads it (teammate_faces.rs `view_of`).
fn teammate_delegating(s: &State, teammate: &str) -> bool {
    s.seen_live.iter()
        .filter(|id| s.mission_owners.get(*id).is_some_and(|owner| owner == teammate))
        .find_map(|id| s.live_faces.by_mission.get(id).copied())
        == Some(locust_core::bot_rig::LiveActivity::Delegating)
}

// routeName.ts's own-model identity, rather than any model beginning with "own-".
fn is_own_mark_model(model: &str) -> bool {
    model.strip_prefix("own-").and_then(|rest| rest.split_once('/'))
        .is_some_and(|(id, name)| id.len() == 8 && !name.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// The runtime id a conversation without a teammate ran on: from its ledger summary (ignoring custom `own-` models),
/// else from its `recent` row's runtime display name (as `main.rs` writes via `engine::runtime_name` and `native-live`
/// sets `"Codex"`). Returns `None` when no known runtime mark applies.
pub(crate) fn row_runtime<'a>(s: &'a State, item: &SidebarMission) -> Option<&'a str> {
    if let Some(m) = s.ledger_summaries.get(&item.mission_id) {
        return (!m.runtime.is_empty() && !m.model.is_empty() && !is_own_mark_model(&m.model))
            .then_some(m.runtime.as_str());
    }
    let keys = conversation_keys(item);
    let name = s.recent.iter().find(|r| keys.contains(&r.id) && !r.teammate.is_empty())?.teammate.as_str();
    match name.to_ascii_lowercase().as_str() {
        "codex" => Some("codex"),
        "claude" | "claude code" => Some("claude"),
        "cursor" | "cursor agent" => Some("cursor"),
        "copilot" | "github copilot" | "copilot cli" => Some("copilot"),
        "opencode" => Some("opencode"),
        "antigravity" => Some("antigravity"),
        "muse" | "muse code" => Some("muse"),
        "apple" | "apple intelligence" => Some("apple"),
        "kilo" => Some("kilo"),
        "gemini" | "gemini cli" => Some("gemini"),
        _ => None,
    }
}

/// CSS white-space:nowrap collapses ASCII whitespace in a title before
/// its one line is ellipsized. Keep the actual recorded name and the row's
/// accessible label untouched (shell.css:19998–20007,18648–18654).
pub(super) fn conversation_row_title(title:&str)->std::borrow::Cow<'_,str> {
    if !title.bytes().any(|b|b.is_ascii_whitespace()&&b!=b' ')
        && !title.contains("  ") && !title.starts_with(' ') && !title.ends_with(' ')
    {
        std::borrow::Cow::Borrowed(title)
    } else {
        std::borrow::Cow::Owned(title.split_ascii_whitespace().collect::<Vec<_>>().join(" "))
    }
}

fn mission_row(s: &State, p: &Palette, item: &SidebarMission, picked: bool) -> El {
    let l = crate::window_glass::sidebar_look(s, p.dark);
    if let Some(id) = s.rename_id.as_deref().filter(|id| conversation_keys(item).iter().any(|key| key == id)) {
        // Sidebar.tsx:878–910; shell.css:20248–20255. The field replaces this row, not the foot of the list.
        return row().key(format!("recent-{}", item.mission_id)).w_full().h(CONVERSATION_ROW_HEIGHT).center_y()
            .child(inline_name(s, &l, id, "rename-draft".into(), "Name this conversation")
                .h(28.0).ml(l.t.px("space-3")).mr(32.0));
    }
    let compare = undecided_comparison(s, item);
    let blind = compare.is_some_and(|compare| compare.blind);
    let picked = compare.map_or(picked, |compare| s.compare.active_id.as_deref() == Some(&compare.compare_id));
    // `.lc-conv`: one line, 32 high, whatever the title (the-flat-sidebar-is-written-down), 6 in at each end and 6
    // between its parts (`padding: 0 var(--lc-space-3)`, `gap: var(--lc-space-3)`), with no strip held for the `⋯`
    // (row 53 of Colin's 28 Nov look).
    let mut title = row().w_full().h(CONVERSATION_ROW_HEIGHT).px(ROW_END).center_y().gap(ROW_GAP);
    let owner = row_owner(s, item);
    let by = owner.as_deref().and_then(|id| s.teammates.iter().find(|mate| mate.id == id));
    // THE DOT, at the row's left before its face, on every row (Sidebar.tsx:976-985; row 52 of Colin's 28 Nov look):
    // amber when it waits, empty while it runs, else the phase's tone. A clean finish not opened yet wears the text's
    // own colour until it is (Colin, 21 Dec; KNOWN-DIFFERENCES.md), where Electron draws nothing.
    let unseen = !s.home.to_look_at.is_empty()
        && crate::conversation_list::conversation_keys(item).iter().any(|key| s.home.to_look_at.contains(key));
    let dot = match row_dot_of(&item.phase, item.needs_you, item.integrity_issue_count) {
        RowDot::Quiet if unseen => RowDot::Unseen,
        dot => dot,
    };
    title = title.child(row_dot(p, &item.mission_id, dot));
    // Every row's mark takes the owner's face footprint (`BOT_SIZE.conversationOwner`), so titles start on one x.
    if blind {
    } else if let Some(mate) = by {
        title = title.child(row().size(OWNER_FACE, OWNER_FACE).center()
            .child(roster_face(s, "conversation-owner", mate, None, None, OWNER_FACE, &l))
            // The face names its teammate rather than hiding from a screen reader (Sidebar.tsx `TeammateBot name`).
            .role("img").label(mate.name.clone())
            .key(format!("conversation-owner-{}", item.mission_id)));
    } else {
        let mark = row_runtime(s, item)
            .and_then(|runtime| crate::look::controls::agent_mark(&l, runtime, 13.0, l.c("text-muted"))
                .map(|mark| row().size(OWNER_FACE, OWNER_FACE).center().child(mark)
                    .key(format!("conversation-runtime-{}", item.mission_id))
                    .role("img").label(locust_core::inspector::runtime_display_name(runtime))));
        // `.lc-conv__nobody`: a 16 box, 2 either side, centred in the face's 20.
        title = title.child(mark.unwrap_or_else(|| el().size(16.0, 16.0).mx((OWNER_FACE - 16.0) / 2.0).radius(crate::look::shape::SIDEBAR_MISSION_ROW_CONVERSATION_RUNTIME)
            .border(1.0, l.c("border-hairline")).border_dash(3.0, 2.0).a11y_hidden()
            .key(format!("conversation-nobody-{}", item.mission_id))));
    }
    // A routine's run wears the Routines clock before its title, said to a screen reader; the conversation it was
    // saved from does not (Sidebar.tsx `lc-conv__routine`, the 0.271 recheck). A deleted routine is still "a routine".
    let from_routine = row_routine(s, item).map(|id| match s.org.routines.iter().find(|r| r.id == id) {
        Some(r) => format!("from the routine {}", r.name),
        None => "from a routine".to_owned(),
    });
    if let Some(from) = &from_routine {
        let said = format!("{}{}", from[..1].to_uppercase(), &from[1..]);
        // `.lc-conv__routine`: 12 square, 2 drawn into the gap after it.
        title = title.child(row().size(ROW_MARK, ROW_MARK).mr(-ROW_MARK_TUCK).center()
            .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOCK, 11.0, Some(l.c("text-muted"))))
            .role("img").label(said).key(format!("conversation-routine-{}", item.mission_id)));
    }
    // A comparison's "vs", before the title, boxed (Sidebar.tsx:1016 `lc-conv__vs lc-mono`; shell.css `.lc-conv__vs`):
    // the routine's clock, then this, then an app's plug, then the title (Sidebar.tsx:1011-1026).
    if compare.is_some() {
        title = title.child(
            text("vs")
                .font(type_::SIDEBAR_VS)
                .color(l.c("text-primary"))
                .border(VS_EDGE, l.c("lime-border"))
                .radius(VS_RADIUS)
                .px(VS_PAD + VS_EDGE)
                .label("A comparison")
                .key(format!("conversation-vs-{}", item.mission_id)),
        );
    }
    // Another app started it: a plug before the title, as a routine wears its clock, said to a screen reader and on
    // hover, and no words after the title (Sidebar.tsx `lc-conv__routine lc-conv__app`, 0.872).
    if item.app_started {
        title = title.child(app_origin_mark(s, &l, format!("conversation-app-{}", item.mission_id)));
    }
    // A working row's title shimmers instead of wearing a dot (Sidebar.tsx `lc-conv__title is-working`).
    let working = item.phase == "running";
    if working {
        s.view_memo.drew_shimmer();
    }
    let drawn_title=conversation_row_title(&item.title);
    let name = if working {
        crate::working_shimmer::title(drawn_title.as_ref(), l.c("text-primary"), s.reduced_motion.get(), s.frame_clock, &s.peaks)
    } else {
        // `.lc-conv { color: var(--lc-text-secondary) }` at rest; `:hover` and `.is-active` raise it to text-name.
        text(drawn_title.as_ref())
            .color(if picked { l.c("text-name") } else { l.c("text-secondary") })
            .group_color(l.c("text-name"))
    };
    title = title.child(
        name.font(rune::TextStyle::new(crate::look::type_::SIDEBAR_CONVERSATION_NAME_PX, 400.0))
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .truncate()
            .key(format!("conversation-title-{}", item.mission_id)),
    );
    // What follows the title, in the age's slot (`.lc-conv__age`), which steps out of sight while the `⋯` is over it.
    let mut tail: Vec<El> = Vec::new();
    if item.needs_you {
        // Waiting on the person: amber words where the age goes (Sidebar.tsx `lc-conv__age lc-tone-amber` "needs you");
        // its amber dot is the row's left one.
        tail.push(text("needs you").font(rune::TextStyle::new(crate::look::type_::SIDEBAR_NEEDS_YOU_PX, 400.0)).color(l.c("amber-text")).key(format!("conversation-needs-you-{}", item.mission_id)));
    } else if conversation_keys(item).iter().any(|id| crate::voice_panel::calling(s, id)) {
        // `lc-conv__age lc-mono lc-conv__oncall`: an 11 waveform, then the words, 4 apart, mono caption, muted.
        tail.push(on_a_call(&l, &item.mission_id));
    } else if working && by.is_some_and(|mate| teammate_delegating(s, &mate.id)) {
        // A subagent at work is said on the conversation that sent it (Sidebar.tsx `delegating`, Yurt's #17).
        tail.push(text("subagent working").font(l.ty.mono).color(p.muted).key(format!("conversation-age-{}", item.mission_id)));
    } else if let Some((name, step, of)) =
        by.filter(|_| working && from_routine.is_some()).and_then(|mate| routine_step_of(s, &mate.id))
    {
        // A routine's run says which step it is on while it runs, where its age would be (Sidebar.tsx `runningStep`).
        tail.push(text(format!("step {step} of {of}")).font(l.ty.mono).color(p.muted)
            .help(format!("{name}: step {step} of {of}")).key(format!("conversation-age-{}", item.mission_id)));
    }
    let id = item.mission_id.clone();
    // Whose it is goes in the hover with the title, as a second line no longer says it (Sidebar.tsx `hover`).
    let hover = std::iter::once(item.title.clone())
        .chain(crate::auto_names::first_line(s, item))
        .chain(by.filter(|_| !blind).map(|mate| mate.name.clone()))
        .chain(from_routine.clone())
        .collect::<Vec<_>>()
        .join(" · ");
    // Sidebar.tsx renders sibling buttons, not a button inside a button. The motion review keeps
    // one Tab stop per row; Shift+F10 or Menu opens the same Actions. Shell.css:20190–20198
    // swaps Actions for the age on hover or focus within, never just because the conversation is open.
    for part in tail {
        title = title.child(part.group_opacity(1.0, 0.0));
    }
    let mission = item.clone();
    let open_key = format!("conversation-open-{id}");
    let keep_open_row = open_key.clone();
    let open = move |s: &mut State, tx: &mut Tx| {
        // Sidebar.tsx:549–552,901–912: opening can take the previous, put-away row out of the
        // list, but does not reveal or centre the one already under the pointer.
        tx.keep_on_screen(keep_open_row.clone());
        open_sidebar_mission(s, &mission, tx);
    };
    let menu_id = id.clone();
    let show_actions = move |s: &mut State, _: &mut Tx| s.org_menu_id = Some(menu_id.clone());
    let row_key = compare.map_or_else(|| format!("recent-{id}"), |compare| format!("sidebar-compare-{}", compare.compare_id));
    let open_from_key = enter_on_conversation_button(open.clone());
    let actions_from_key = show_actions.clone();
    let shortcut_menu_id = id.clone();
    // M1: the row takes the press, so its wash goes on the title, over the row's own hover (look::press).
    // The title button takes pointer hover. The enclosing group also sees focus,
    // which reveals Actions and hides the age without painting a row wash.
    let title = if picked { title } else { title.hover(l.c("hover-surface")) };
    let title = crate::look::press::hover_fade(title, crate::look::press::Fade::CONVERSATION_ROW);
    let title = crate::look::press::pressed_wash(&l, title, l.c("hover-surface"))
        .key(open_key)
        .role("button")
        .label(item.title.clone())
        .focusable(true)
        .radius(ROW_RADIUS)
        .focus_ring(2.0, 2.0, l.c("focus-ring")) // tokens.css:727,984–992, keyboard only
        .arrow_list_item()
        .on_key(move |s: &mut State, key, tx| {
            let actions_key = (key.key == rune::Key::ContextMenu && key.mods == rune::Mods::default())
                || (key.key == rune::Key::Function(10) && key.mods == rune::Mods { shift: true, ..Default::default() });
            if actions_key {
                if !tx.key_repeat() { actions_from_key(s, tx); }
                true
            } else if org_menu_key(s, &shortcut_menu_id, key, tx) {
                true
            } else {
                open_from_key(s, key, tx)
            }
        })
        .on_press_tx(open);
    let actions =
        crate::look::controls::head_icon(&crate::look::icons::DOTS, &format!("Actions for {}", item.title), ROW_MENU_HOVER)
            .control_size(rune_kit::ControlSize::Small)
            .on_press_tx(show_actions.clone());
    let actions = crate::look::press::head_icon(&l, actions)
            .on_key(enter_on_conversation_button(show_actions))
            .tab_index(-1)
            .key(format!("org-menu-open-{id}"))
            .size(ROW_MENU, ROW_MENU)
            .pin(None, Some((CONVERSATION_ROW_HEIGHT - ROW_MENU) / 2.0), Some(ROW_MENU_RIGHT), None)
            .group_opacity(0.0, 1.0);
    let mut row_el = col()
        .key(row_key)
        .w_full()
        .radius(ROW_RADIUS)
        .fill(if picked { crate::window_glass::sidebar_open_row(s, p, &l) } else { crate::window_glass::sidebar_row_ground(s, p) })
        .hover_group_focus_within()
        .help(hover)
        .child(title)
        .child(actions)
        // Right-click: the conversation's menu at the pointer (Sidebar.tsx onContextMenu -> App.tsx openMissionMenu).
        .on_secondary_press({
            let (menu_id, menu_title) = (item.mission_id.clone(), item.title.clone());
            move |s: &mut State, at: rune::PointerPress, _| {
                s.org_menu_id = None;
                s.row_menu = Some(crate::context_menu::conversation_menu(s, &menu_id, &menu_title, (at.x, at.y)));
            }
        });
    if s.org_menu_id.as_deref() == Some(item.mission_id.as_str()) {
        row_el = row_el.child(org_menu(s, p, &item.mission_id));
    }
    // M2: the wash, and the `⋯` and the age riding on its track, fade as `.lc-conv`'s background does.
    crate::look::press::hover_fade(row_el, crate::look::press::Fade::CONVERSATION_ROW)
}

// HTML buttons take Enter as well as Space. A local key handler also keeps the
// control reachable without enabling full keyboard access for the entire app.
pub(super) fn enter_on_conversation_button(
    action: impl Fn(&mut State, &mut Tx) + 'static,
) -> impl Fn(&mut State, &rune::KeyEvent, &mut Tx) -> bool {
    move |s, key, tx| {
        if key.key != rune::Key::Enter || key.mods != rune::Mods::default() { return false; }
        if !tx.key_repeat() { action(s, tx); }
        true
    }
}

/// What a conversation row's left dot says (Sidebar.tsx:976-985 over status.ts `missionPhaseView`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowDot {
    /// `lc-dot lc-tone-amber`: it waits on the person.
    NeedsYou,
    /// `.lc-conv__working`: the dot's footprint, empty, while the title shimmers.
    Working,
    /// Failed or interrupted (`lc-tone-red`).
    Red,
    /// Completed, but its record did not read to its end (`lc-tone-amber`, "receipt incomplete").
    Incomplete,
    /// Cancelled (`lc-tone-muted`).
    Cancelled,
    /// Completed, and nothing to say (`lc-tone-blue is-quiet`: the footprint stays, the colour goes).
    Quiet,
    /// Completed while it was not open, and not opened since: ours, not Electron's.
    Unseen,
}

/// Electron's order (Sidebar.tsx:976-985): waiting first, then running, then the phase's tone (`missionPhaseView`:
/// interrupted and failed red, cancelled muted, an incomplete record amber, else the quiet completed). The row turns a
/// quiet finish nobody has opened into [`RowDot::Unseen`].
pub(super) fn row_dot_of(phase: &str, needs_you: bool, integrity_issues: u32) -> RowDot {
    if needs_you {
        return RowDot::NeedsYou;
    }
    match phase {
        "running" => RowDot::Working,
        "interrupted" | "failed" => RowDot::Red,
        "cancelled" => RowDot::Cancelled,
        _ if integrity_issues > 0 => RowDot::Incomplete,
        _ => RowDot::Quiet,
    }
}

/// `.lc-dot` (6 round) in its row's left slot, `.lc-conv > .lc-dot { flex: none }`; a running row's is empty.
pub(super) const ROW_DOT: f32 = 6.0;

/// The row's left dot, drawn: hidden from a screen reader as Electron's spans are.
pub(super) fn row_dot(p: &Palette, id: &str, dot: RowDot) -> El {
    let l = crate::look::controls::Look::of(p);
    let spot = |fill: rune::Color, key: String| {
        el().size(ROW_DOT, ROW_DOT).radius(crate::look::shape::disc_radius(ROW_DOT)).fill(fill).a11y_hidden().key(key)
    };
    match dot {
        RowDot::NeedsYou => spot(l.c("amber-text"), format!("conversation-needs-you-dot-{id}")),
        RowDot::Working => el().size(ROW_DOT, ROW_DOT).a11y_hidden().key(format!("conversation-working-{id}")),
        RowDot::Red => spot(l.c("red-text"), format!("conversation-dot-{id}")),
        RowDot::Incomplete => spot(l.c("amber-text"), format!("conversation-dot-{id}")),
        // `--lc-text-muted`, as the sidebar has it.
        RowDot::Cancelled => spot(p.muted, format!("conversation-dot-{id}")),
        RowDot::Quiet => spot(rune::Color::TRANSPARENT, format!("conversation-dot-{id}")),
        RowDot::Unseen => spot(l.c("text-primary"), format!("conversation-unseen-dot-{id}")),
    }
}

/// What sits in the age's slot while a call is in the conversation (Sidebar.tsx:1034,
/// `lc-conv__age lc-mono lc-conv__oncall`): an 11 waveform, then "on a call", 4 apart, mono caption, muted.
pub(super) fn on_a_call(l: &crate::look::controls::Look, id: &str) -> El {
    row().gap(ONCALL_GAP).center_y()
        .child(crate::look::controls::glyph(l, &crate::look::icons::WAVEFORM, ONCALL_ICON, Some(l.c("text-muted")))
            .key(format!("conversation-call-icon-{id}")))
        .child(text("on a call").font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted"))
            .key(format!("conversation-on-call-{id}")))
        .key(format!("conversation-call-{id}"))
}

/// `.lc-conv`'s height: one line, never two.
pub(super) const CONVERSATION_ROW_HEIGHT: f32 = 32.0;
/// `.lc-conv { border-radius: var(--lc-radius-control) }` (shell.css:19913 at 3f8b2e0b2; tokens.css `--lc-radius-control:
/// 7px`).
pub(super) const ROW_RADIUS: f32 = crate::look::shape::SIDEBAR_CONVERSATION_ROW;
/// `.lc-conv__vs` (shell.css:15157): 10px mono, a 1px lime-border box, radius 4, padding 0 4.
pub(super) const VS_RADIUS: f32 = crate::look::shape::SIDEBAR_VS_BADGE;
pub(super) const VS_PAD: f32 = 4.0;
/// `border: 1px solid`. Rune draws an edge inside the box, taking no room, where a CSS edge adds to it; the room is
/// given back as padding wherever an edge is ported.
pub(super) const VS_EDGE: f32 = 1.0;
/// `.lc-conv__oncall { gap: 4px }` (shell.css:20064) and its `<Icon name="waveform" size={11} />` (Sidebar.tsx:1034).
pub(super) const ONCALL_GAP: f32 = 4.0;
pub(super) const ONCALL_ICON: f32 = 11.0;
/// The `⋯` button's `title` (Sidebar.tsx:1048).
pub(super) const ROW_MENU_HOVER: &str = "Actions — including Save as routine";
/// `.lc-conv`'s padding at each end (`var(--lc-space-3)`).
pub(super) const ROW_END: f32 = 6.0;
/// `.lc-conv`'s gap between its parts (`var(--lc-space-3)`).
pub(super) const ROW_GAP: f32 = 6.0;
/// The list's inset from the column's sides: `.lc-sidebar__scroll`'s 8 and `.lc-convlist`'s 6.
pub(super) const LIST_INSET: f32 = 14.0;
/// The row's `⋯` (`.lc-teammate__missionmenu`): 22 square, `right: 4px`.
pub(super) const ROW_MENU: f32 = 22.0;
pub(super) const ROW_MENU_RIGHT: f32 = 4.0;
/// A routine's clock and an app's plug before the title (`.lc-conv__routine`): 12 square, `margin-right: calc(-1 *
/// var(--lc-space-1))`.
pub(super) const ROW_MARK: f32 = 12.0;
pub(super) const ROW_MARK_TUCK: f32 = 2.0;
/// `BOT_SIZE.conversationOwner`: the owner's face on a row, and the footprint every stand-in for it takes.
pub(super) const OWNER_FACE: f32 = 20.0;

/// What the plug on an app-started row says (Sidebar.tsx's aria-label and title).
const APP_STARTED: &str = "Started by another app through Locust";

/// The plug is shared by the wide sidebar and the compact rail’s conversation flyout (both `.lc-conv__routine
/// .lc-conv__app`: 12 square, 2 drawn into the gap after it).
pub(super) fn app_origin_mark(s: &State, l: &crate::look::controls::Look, key: String) -> El {
    let plug = row().size(ROW_MARK, ROW_MARK).center()
        .child(crate::look::controls::glyph(l, &crate::look::icons::PLUG, 11.0, Some(l.c("text-muted"))))
        .role("img").label(APP_STARTED).key(key.clone());
    crate::hover::tip(s, l, &key, APP_STARTED, plug).mr(-ROW_MARK_TUCK)
}

/// Sidebar.tsx's Conversation source menu: offered once any conversation came from another app, or while it narrows.
fn source_menu_shown(s: &State) -> bool {
    s.sidebar_source != crate::conversation_list::ConversationSource::All || recent_missions(s).iter().any(|m| m.app_started)
}

fn source_select(s: &State) -> rune_kit::Select {
    use crate::conversation_list::ConversationSource;
    let words: Vec<&str> = ConversationSource::ALL.iter().map(|(_, w)| *w).collect();
    let highlighted = usize::try_from(s.sidebar_source_active).ok().and_then(|i| words.get(i).copied());
    rune_kit::Select::new("sidebar-source", &words)
        .label("Conversation source")
        .current(Some(s.sidebar_source.words()))
        .highlighted(if s.sidebar_source_open { highlighted } else { None })
        .open(s.sidebar_source_open)
        .on_toggle(|s: &mut State| {
            s.sidebar_source_open = !s.sidebar_source_open;
            s.sidebar_source_active = source_index(s.sidebar_source);
        })
        .on_close(|s: &mut State| s.sidebar_source_open = false)
        .on_choose(|s: &mut State, words: &str, _tx: &mut Tx| {
            if let Some(source) = ConversationSource::from_words(words) {
                s.sidebar_source = source;
            }
            s.sidebar_source_open = false;
        })
}

fn source_index(source: crate::conversation_list::ConversationSource) -> i64 {
    crate::conversation_list::ConversationSource::ALL.iter().position(|(s, _)| *s == source).map_or(-1, |i| i as i64)
}

/// The source select's keyboard, open or closed (Select.tsx `onKeyDown` over `applySelectKey`): arrows, Home, End and a
/// typed letter move the highlight, Enter and Space choose it, 1-9 choose a row, Escape and Tab close and keep the value.
pub(super) fn source_key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    use crate::conversation_list::ConversationSource;
    use crate::look::select_keys::{SelectKeyInput, TYPEAHEAD_SECONDS, apply_select_key, dom_key};
    let Some(key) = dom_key(&event.key) else { return false };
    let labels: Vec<&str> = ConversationSource::ALL.iter().map(|(_, w)| *w).collect();
    let enabled: Vec<i64> = (0..labels.len() as i64).collect();
    let now = std::time::Instant::now();
    let live = s.sidebar_source_typed.1.is_some_and(|at| now.duration_since(at).as_secs_f64() < TYPEAHEAD_SECONDS);
    let result = apply_select_key(&SelectKeyInput {
        open: s.sidebar_source_open,
        active: s.sidebar_source_active,
        selected: source_index(s.sidebar_source),
        enabled: &enabled,
        labels: &labels,
        key: &key,
        alt: event.mods.alt,
        ctrl: event.mods.ctrl,
        meta: event.mods.cmd,
        query: &s.sidebar_source_typed.0,
        query_live: live,
    });
    if !result.prevent && result.open == s.sidebar_source_open {
        return false;
    }
    s.sidebar_source_typed = (result.query, Some(now));
    s.sidebar_source_active = result.active;
    // A choice closes it: `apply_select_key` answers closed whenever it chooses.
    s.sidebar_source_open = result.open;
    if result.choose && let Some((source, _)) = usize::try_from(result.active).ok().and_then(|i| ConversationSource::ALL.get(i)) {
        s.sidebar_source = *source;
    }
    result.prevent
}

/// The source menu's field, in the sidebar under the search.
fn source_menu(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    source_menu_shown(s).then(|| {
        let mut quiet = (*l.k).clone();
        quiet.c.text_base = l.c("text-muted");
        quiet.ty.ui_medium = l.ty.body;
        // Search stands 14 in (`.lc-search { margin: 0 14px }`); the inline select's own padding takes eight of those
        // points, so its words start on the search box's edge (`.lc-sidebar__source`: 14px less the control's padding).
        row().key("sidebar-source-row").w_full().pl(SEARCH_SIDE - SOURCE_TRIGGER_PAD).pr(SEARCH_SIDE)
            .child(source_select(s).trigger(&quiet).on_key(source_key))
    })
}

/// Its open listbox, over the whole window as the right-click menu is (main.rs `view`): drawn inside the sidebar it
/// would be clipped by the list's scroll and could not be pressed.
pub(super) fn source_menu_layer(s: &State, p: &Palette) -> Vec<El> {
    let mut layer = Vec::new();
    if s.sidebar_source_open && source_menu_shown(s) {
        let l = crate::look::controls::Look::of(p);
        source_select(s).build(&l.k, &mut layer);
        // The list itself, the last laid (rune-kit select.rs `build`), and not the clear press target under it: Select.tsx
        // draws it as `.lc-menu`.
        if let Some(list) = layer.pop() {
            // Select's kit surface has a shadow but no edge. Like Electron's
            // .lc-menu, give it a visible one without moving its contents.
            layer.push(crate::window_glass::frosted_surface(s, p.dark, list.border(1.0, l.c("border-strong"))));
        }
    }
    layer.into_iter().map(|e| e.on_key(source_key)).collect()
}

/// App.tsx:1209–1223, ContextMenu.tsx:308: the Actions menu's Rename,
/// Pin, Settle and Bring back have letter shortcuts. The keyboard-opener
/// keeps the focus on the conversation row, so give its inline menu the
/// same direct choices as the pointer context menu. When closed (or the
/// focus is in another row) the shortcut must not reach the conversation.
fn org_menu_key(s: &mut State, mission_id: &str, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if s.org_menu_id.as_deref() != Some(mission_id)
        || event.mods.ctrl || event.mods.alt || event.mods.cmd || event.mods.logo
    {
        return false;
    }
    let rune::Key::Text(typed) = &event.key else { return false };
    let action = match typed.to_ascii_lowercase().as_str() {
        "r" => "rename",
        "p" => "pin",
        "t" | "k" => {
            let brought_back = recent_missions(s).iter().find(|m| m.mission_id == mission_id)
                .is_some_and(|m| held_for(m, &s.org.settled).is_some());
            if brought_back != typed.eq_ignore_ascii_case("k") { return false; }
            "settle"
        }
        _ => return false,
    };
    if !tx.key_repeat() {
        apply_org_action(s, mission_id, action);
    }
    true
}

fn org_menu(s: &State, p: &Palette, mission_id: &str) -> El {
    let pinned = s.org.pins.iter().any(|k| {
        let missions = recent_missions(s);
        missions
            .iter()
            .any(|m| m.mission_id == mission_id && conversation_keys(m).iter().any(|id| id == k))
            || k == mission_id
    });
    let settled = recent_missions(s)
        .iter()
        .find(|m| m.mission_id == mission_id)
        .is_some_and(|m| held_for(m, &s.org.settled).is_some());
    let id = mission_id.to_owned();
    let mut menu = col().w_full().gap(4.0).pt(6.0);
    let actions: [(&str, &str); 6] = [
        ("Open beside", "beside"),
        ("Rename", "rename"),
        (if pinned { "Unpin" } else { "Pin to top" }, "pin"),
        (if settled { "Bring back" } else { "Settle" }, "settle"),
        ("Save the record…", "save-record"),
        ("Delete", "delete"),
    ];
    for (label, action) in actions {
        let id = id.clone();
        let action = action.to_owned();
        let disabled = action == "delete" && s.conversation_delete_waiting;
        let item = text(label.to_owned()).key(format!("org-{action}-{id}")).font(type_::LABEL)
            .color(if disabled { p.muted } else { p.secondary });
        menu = menu.child(if disabled { item.hit().disabled(true) } else {
            item.on_press(move |s: &mut State| { apply_org_action(s, &id, &action); })
        });
    }
    menu = menu.child(text("Snooze").font(type_::LABEL).color(p.muted));
    for choice in settled::snooze_choices(chrono::Local::now()) {
        let id = id.clone();
        menu = menu.child(
            text(choice.label)
                .font(type_::LABEL)
                .color(p.secondary)
                .on_press(move |s: &mut State| {
                    apply_org_action(s, &id, &format!("snooze:{}", choice.until));
                }),
        );
    }
    menu = menu.child(text("Move to project").font(type_::LABEL).color(p.muted));
    for (gid, label) in std::iter::once((String::new(), "Ungrouped".to_owned())).chain(
        s.org
            .groups
            .iter()
            .map(|g| (g.group_id.clone(), g.name.clone())),
    ) {
        let id = id.clone();
        menu = menu.child(text(label).font(type_::LABEL).color(p.secondary).on_press(
            move |s: &mut State| {
                apply_org_action(s, &id, &format!("group:{gid}"));
            },
        ));
    }
    let id = id.clone();
    menu.child(
        text("New project…")
            .font(type_::LABEL)
            .color(p.secondary)
            .on_press(move |s: &mut State| {
                apply_org_action(s, &id, "new-project");
            }),
    )
}

pub(super) fn apply_org_action(s: &mut State, mission_id: &str, action: &str) {
    if action == "save-record" {
        crate::save_record::open(s, mission_id);
        s.org_menu_id = None;
        return;
    }
    let Some(store) = s.data.clone() else {
        s.status = "No native data folder for conversation organization.".into();
        s.status_tone = StatusTone::Amber;
        s.org_menu_id = None;
        return;
    };
    let row = recent_missions(s)
        .iter()
        .find(|m| conversation_keys(m).iter().any(|k| k == mission_id))
        .cloned();
    let stable_id = row
        .as_ref()
        .and_then(|m| m.root_id.clone())
        .unwrap_or_else(|| mission_id.to_owned());
    let mission_id = if action == "beside" {
        mission_id
    } else {
        stable_id.as_str()
    };
    let result = match action {
        "beside" => {
            let title = row
                .as_ref()
                .map(|r| r.title.clone())
                .unwrap_or_else(|| "Conversation".into());
            let owner_name = s
                .recent
                .iter()
                .find(|r| r.id == mission_id)
                .map(|r| r.teammate.clone());
            let middle = selected_conversation(s)
                .and_then(|(_, c)| c.conversation_id.clone())
                .or_else(|| s.ledger.as_ref().map(|p| p.snapshot.tip.clone()));
            if beside::beside_allowed(middle.as_deref(), mission_id) {
                // Drawn at once, and read off the window's thread (`beside::poll`).
                s.beside = Some(beside::BesideState {
                    mission_id: mission_id.into(),
                    title,
                    owner_name,
                    reader: ledger_dir().map(|dir| native::session(dir, mission_id.into())),
                    ..Default::default()
                });
            }
            Ok(())
        }
        "new-project" => {
            s.rename_id = Some(format!("@new-project:{mission_id}"));
            s.rename_draft.clear();
            s.rename_draft.focused = true;
            Ok(())
        }
        "rename" => {
            s.rename_id = Some(mission_id.into());
            let current = row.as_ref().map(|row| row.title.clone())
                .or_else(|| s.org.titles.get(mission_id).cloned()).unwrap_or_default();
            s.rename_draft.replace_text(&current);
            s.rename_draft.focused = true;
            Ok(())
        }
        "pin" => {
            let keys = row
                .as_ref()
                .map(conversation_keys)
                .unwrap_or_else(|| vec![mission_id.into()]);
            org::change(&store, &mut s.org, |store, org| org::toggle_conversation_pin(store, org, mission_id, &keys))
        }
        "settle" => {
            let keys = row
                .as_ref()
                .map(conversation_keys)
                .unwrap_or_else(|| vec![mission_id.into()]);
            org::change(&store, &mut s.org, |store, org| org::toggle_conversation_settled(store, org, mission_id, &keys))
        }
        "delete" => {
            // Every turn of the conversation goes, as Electron's App deletes each of the row's `memberIds`: an earlier
            // turn left behind would bring the conversation back as that turn.
            let keys = row.as_ref().map(conversation_keys).unwrap_or_else(|| vec![mission_id.into()]);
            begin_delete(s, store, vec![(None, keys)]);
            Ok(())
        }
        action if action.starts_with("snooze:") => org::change(&store, &mut s.org, |store, org| {
            org::settle_mission(store, org, mission_id, Some(Some(action[7..].into())))
        }),
        action if action.starts_with("group:") => {
            let gid = (action.len() > 6).then_some(&action[6..]);
            let keys = row
                .as_ref()
                .map(conversation_keys)
                .unwrap_or_else(|| vec![mission_id.into()]);
            let res = org::assign_conversation(&store, &mut s.org, mission_id, &keys, gid);
            if res.is_ok()
                && let Some(gid) = gid
                && let Some(route) = s
                    .org
                    .groups
                    .iter()
                    .find(|g| g.group_id == gid)
                    .and_then(|g| g.route.as_ref())
                    .cloned()
            {
                let shown = selected_conversation(s)
                    .and_then(|(_, c)| c.conversation_id.as_deref())
                    .or_else(|| {
                        s.ledger
                            .as_ref()
                            .filter(|pane| !pane.snapshot.tip.is_empty())
                            .map(|pane| pane.snapshot.tip.as_str())
                    });
                if shown.is_none_or(|id| keys.iter().any(|k| k == id)) {
                    crate::group_settings_dialog::seed_route_from_group(s, &route);
                }
            }
            res
        }
        _ => Ok(()),
    };
    if let Err(words) = result {
        s.status = words;
        s.status_tone = StatusTone::Amber;
    }
    s.org_menu_id = None;
}

/// Delete one conversation, every turn of it (`keys`): the one path the row menu's Delete and the Conversations
/// screen's bar both take. Refused whole while any turn runs; a conversation only in Electron's record is said so.
pub(super) struct DeleteReceipt {
    store: crate::store::Store,
    rows: Vec<(Option<String>, Vec<String>, Result<(), String>)>,
}

fn delete_files(store: &crate::store::Store, keys: &[String], running: &[String]) -> (Vec<String>, Result<(), String>) {
    if keys.iter().any(|k| running.contains(k)) {
        return (Vec::new(), Err(locust_core::trash::STILL_RUNNING.to_owned()));
    }
    let dir = match store.ledger_dir() {
        Ok(dir) => dir,
        Err(why) => return (Vec::new(), Err(why.to_string())),
    };
    let mut deleted = Vec::new();
    let mut trash_error = None;
    for key in keys {
        match locust_core::trash::delete_mission(&dir, key, running) {
            Ok(true) => {
                locust_core::diagnostic_log::this_session().deleted(store.root(), key);
                deleted.push(key.clone());
            }
            Ok(false) => {}
            Err(error) => { trash_error = Some(error); break; }
        }
    }
    if deleted.is_empty() {
        return (deleted, Err(trash_error.unwrap_or_else(|| locust_core::trash::ELECTRON_ONLY.to_owned())));
    }
    (deleted, trash_error.map_or(Ok(()), Err))
}

/// App.tsx's Delete uses the live set at the action, never a stale picture.
/// One worker accepts the exact captured conversation members. A lost read
/// refuses every selected row; it is never a list with no live turns.
pub(super) fn begin_delete(s: &mut State, store: crate::store::Store, groups: Vec<(Option<String>, Vec<String>)>) {
    if s.conversation_delete_waiting || groups.is_empty() { return; }
    s.conversation_delete_waiting = true;
    s.conversation_delete.request((store, groups), |(store, groups)| {
        let running = locust_core::engine_api::api().running_now();
        let rows = groups.into_iter().map(|(key, members)| {
            let (deleted, result) = match &running {
                Ok(running) => delete_files(&store, &members, running),
                Err(why) => (Vec::new(), Err(why.clone())),
            };
            (key, deleted, result)
        }).collect();
        DeleteReceipt { store, rows }
    });
}

fn apply_deleted(s: &mut State, store: &crate::store::Store, deleted: &[String]) -> Result<(), String> {
    if deleted.is_empty() { return Ok(()); }
    let ids: Vec<_> = deleted.iter().map(String::as_str).collect();
    // The small pin/settled settings write uses the window's CURRENT
    // organisation, not a snapshot which can overwrite a later rename.
    let cleared = org::change(store, &mut s.org, |store, org| org::clear_org_for_deleted(store, org, &ids));
    let shown = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_ref());
    if shown.is_some_and(|id| deleted.contains(id)) { s.ledger = None; }
    s.parked_ledgers.retain(|kept| !kept.conversation.conversation_id.as_ref().is_some_and(|id| deleted.contains(id)));
    cleared.map_err(|why| format!("Moved to Trash, but its pins and put-away marks could not be cleared: {why}"))
}

pub(super) fn poll_deleting(s: &mut State) -> bool {
    if s.conversation_delete.is_pending() { return false; }
    let Some(receipt) = s.conversation_delete.take() else {
        if s.conversation_delete_waiting {
            s.conversation_delete_waiting = false;
            s.status = "The deletion did not answer. Read the conversation list again.".into();
            s.conversation_delete_error = Some(s.status.clone());
            s.status_tone = StatusTone::Amber;
            refresh_recent(s);
            return true;
        }
        return false;
    };
    s.conversation_delete_waiting = false;
    let mut any = false;
    let mut refusal = None;
    for (key, deleted, result) in receipt.rows {
        if !deleted.is_empty() {
            any = true;
            if let Err(why) = apply_deleted(s, &receipt.store, &deleted) { refusal.get_or_insert(why); }
            s.recent.retain(|row| !deleted.contains(&row.id));
            if let Some(key) = key { s.missions.picked.remove(&key); }
        }
        if let Err(why) = result { refusal.get_or_insert(why); }
    }
    if any { after_deleting(s); }
    s.conversation_delete_error = refusal.clone();
    if let Some(why) = refusal { s.status = why; s.status_tone = StatusTone::Amber; }
    true
}

// App.tsx:10733–10745 shows this refusal in the main pane, even when the
// deleted conversation was never open. Reuse the same .lc-diagnostic rule.
pub(super) fn delete_error_view(s: &State, p: &Palette) -> Option<El> {
    s.conversation_delete_error.as_deref().map(|why|
        crate::failed_turn_cards::diagnostic("error", why, p).key("conversation-delete-error").role("alert"))
}

/// What follows a delete, once however many conversations went: the trash and storage lines, and the list read again.
pub(super) fn after_deleting(s: &mut State) {
    crate::backup_section::reload(s);
    load_team(s);
}

/// The runtime a roster face wears the mark of: its teammate's, unless the teammate runs on a model of the person's own
/// (an OpenCode route through their own key, which no maker's mark is true of) or has no route.
pub(crate) fn roster_runtime(teammate: &Teammate) -> Option<&str> {
    let runtime = teammate.runtime.as_deref()?;
    let own = teammate.model.as_deref().is_some_and(|model| locust_core::spend::is_own_model(runtime, model));
    (!own).then_some(runtime)
}

/// A roster face (Sidebar.tsx 1511-1519, TeammateBot): the live rig showing the teammate's one state
/// (`teammate_faces`), turned toward a teammate it is handing a message to or getting one from.
pub(super) fn roster_face(
    s: &State,
    surface: &str,
    teammate: &Teammate,
    view: Option<&locust_core::face_status::StatusView>,
    glance: Option<locust_core::bot_rig::GlanceSide>,
    size: f32,
    l: &crate::look::controls::Look,
) -> El {
    use locust_core::bot_rig::FaceActivity;
    crate::look::faces::bot_face(
        s,
        &format!("{surface}-{}", teammate.id),
        &teammate.id,
        size,
        crate::look::faces::BotFaceOpts {
            activity: view.map_or(FaceActivity::Idle, |v| v.activity),
            presence: view.and_then(crate::teammate_faces::presence_dot),
            glance,
            motion: locust_core::bot_rig::BotMotionLevel::Subtle,
            // Which model is who: the runtime's mark, and none on a model of the person's own (Sidebar.tsx).
            runtime: roster_runtime(teammate),
            sidebar_mark: surface == "roster",
            ..Default::default()
        },
        l,
    )
}

/// A room is working while a conversation one of its posts started is running.
pub(super) fn room_working(room: &locust_core::room_store::PublicRoom, running: &[String]) -> bool {
    room.posts.iter().any(|post| post.missions.values().any(|mission| running.contains(mission)))
}

/// Whether a drawn row shimmers, so the window keeps moving the band (and stops asking for frames once none does).
/// `shimmering` as the last build of the window answered it, for the poll; before any build, asked now.
pub(super) fn shimmering_as_built(s: &State) -> bool {
    s.view_memo.shimmer().unwrap_or_else(|| shimmering(s))
}

pub(super) fn shimmering(s: &State) -> bool {
    // The narrow rail draws no titles.
    if s.layout_compact.get() {
        return false;
    }
    // A drawn row is running only when the turn it shows, a listed row, is (`recent_as_missions` takes a row's phase
    // from its leaf's state, or from an unlisted open/starting conversation): with none running the drawn list is not
    // built at all, so a resting window's every poll costs a scan of the list, not the whole sidebar's work (speed-2 row 4).
    let may_run = s.recent.iter().any(|row| row.state == "running")
        || s.flight.is_some()
        || !s.detached_sends.is_empty()
        || s.ledger.as_ref().is_some_and(|p| p.snapshot.running || p.after_tip.is_some());
    if may_run && drawn_missions(s).iter().any(|item| item.phase == "running") {
        return true;
    }
    let known = crate::drawn_engine_presentation(s);
    let running = known.as_ref().map_or(s.seen_live.as_slice(), |answer| answer.running.as_slice());
    !running.is_empty() && s.rooms.rooms.iter().any(|room| room_working(room, running))
}

/// `.lc-project__head` (shell.css:20415 at 3f8b2e0b2): `padding: var(--lc-space-4) var(--lc-space-6) var(--lc-space-2)`
/// (8 16 4), `font-size: var(--lc-text-control)` (14), `color: var(--lc-text-muted)`; its `.lc-project__name`
/// (:20437) weight 400, cut with an ellipsis, in the words' own case.
pub(super) const HEAD_TOP: f32 = 8.0;
pub(super) const HEAD_SIDE: f32 = 16.0;
pub(super) const HEAD_BOTTOM: f32 = 4.0;
/// Its words sit on the page's own line height (shell.css:29,36), as a heading sets none.
const HEAD_WORDS: rune::TextStyle = type_::SIDEBAR_HEAD.lh(type_::SIDEBAR_HEAD.size * type_::LEADING);

/// A list heading as Sidebar.tsx:685-788 draws it (`lc-project__head is-plain` around `lc-project__name`): Needs you
/// (`lc-tone-amber`), Pinned, Ungrouped, Recents.
fn section_name(words: &str, colour: Color) -> El {
    row().w_full().pt(HEAD_TOP).px(HEAD_SIDE).pb(HEAD_BOTTOM).center_y()
        .child(text(words.to_owned()).font(HEAD_WORDS).color(colour).min_w(0.0).shrink().truncate())
}

/// Same nesting order for drawing and keyboard navigation; folded groups never enter it.
fn nested_order<'a>(list: &'a [SidebarMission], all: &'a [SidebarMission]) -> Vec<&'a SidebarMission> {
    rows_with_children(list, all).into_iter().map(|(m, _)| m).collect()
}

fn drawn_missions(s: &State) -> Vec<SidebarMission> {
    drawn_list_built();
    let missions = sidebar_missions_now(s);
    let (waiting, pinned, recent) = needs_you_pinned_and_recent(&missions, &s.org.pins);
    let mut out: Vec<_> = nested_order(&waiting, &missions).into_iter().cloned().collect();
    out.extend(nested_order(&pinned, &missions).into_iter().cloned());
    let groups_shown = !s.org.groups.is_empty() && !s.org.groups_unreadable;
    if groups_shown {
        for group in &s.org.groups {
            if s.folded_groups.contains(&group.group_id) { continue; }
            let members: Vec<_> = recent.iter().filter(|m| held_for(m, &s.org.members).is_some_and(|mem| mem.group_id == group.group_id)).cloned().collect();
            out.extend(nested_order(&members, &missions).into_iter().cloned());
        }
    }
    let rest: Vec<_> = recent.into_iter().filter(|m| !groups_shown || held_for(m, &s.org.members).is_none()).collect();
    out.extend(nested_order(&rest, &missions).into_iter().cloned());
    out
}

pub(super) fn step_from_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let accel = if cfg!(target_os = "macos") { event.mods.cmd } else { event.mods.ctrl };
    if !event.mods.alt || accel || !matches!(event.key, Key::Up | Key::Down) { return false; }
    let rows = drawn_missions(s);
    // App.tsx:4185–4197 steps from the row marked current, including an unnamed flight.
    let shown = selected_conversation(s).and_then(|(mate, c)| c.conversation_id.clone().or_else(|| {
        s.flight.as_ref().filter(|flight| flight.teammate_id == mate.id && flight.conversation_id.is_none())
            .map(|flight| format!("pending:{}", flight.teammate_id))
    })).or_else(|| s.ledger.as_ref().map(|p| p.snapshot.tip.clone()));
    let shown = rows.iter().find(|r| {
        if let Some(active) = &s.compare.active_id {
            undecided_comparison(s, r).is_some_and(|compare| &compare.compare_id == active)
        } else {
            shown.as_deref().is_some_and(|id| conversation_keys(r).iter().any(|key| key == id))
        }
    }).map(|r| r.mission_id.as_str());
    let ids: Vec<_> = rows.iter().map(|r|r.mission_id.clone()).collect();
    let next = crate::conversation_list::step_conversation(&ids, shown, event.key == Key::Down, |id| {
        !event.mods.shift || rows.iter().find(|r| r.mission_id == id).is_some_and(|r| conversation_keys(r).iter().any(|key| s.home.waiting_for.contains_key(key)))
    });
    if let Some(row) = next.and_then(|id| rows.iter().find(|r| r.mission_id == id)) {
        open_sidebar_mission(s, row, tx);
    }
    true
}

/// How many rows a page of the sidebar's long conversation list draws (ListWindow.tsx `LIST_PAGE`).
pub(super) const LIST_PAGE: usize = 80;

/// How many ungrouped rows to draw: at least `budget` (one page at a time), and always far enough to hold the one open
/// (`Sidebar.tsx`: `Math.max(listBudget, openAt + 1)`), capped at `total`.
pub(super) fn list_window_count(total: usize, budget: usize, open_at: Option<usize>) -> usize {
    let want = budget.max(open_at.map_or(0, |i| i + 1));
    total.min(want)
}

/// The footer button's words for the rows not drawn yet (ListWindow.tsx `ListMore`).
pub(super) fn list_more_label(remaining: usize) -> String {
    if remaining == 1 {
        "1 more conversation".to_owned()
    } else {
        format!("{remaining} more conversations")
    }
}

/// ListWindow.tsx:23,26–28,43–49 at 3f8b2e0b2: observe the pagination button against the
/// sidebar's own scroll box, extended by the 600px root margin. Subscribe to a boolean on
/// the button so scrolling that stays on the same side of the margin does not rebuild rows.
fn list_more_near() -> bool {
    const NEAR: f32 = 600.0;
    let Some([_, top, _, height]) = rune::memo::window_layout("team-list") else { return false };
    rune::memo::window_layout_with("sidebar-list-more", move |[_, y, _, h]| {
        y <= top + height + NEAR && y + h >= top - NEAR
    }).unwrap_or(false)
}

fn list_more_button(l: &crate::look::controls::Look, remaining: usize, budget: usize) -> El {
    // ListWindow.tsx:42,51: re-observe when the number left changes. Keying the watch rather
    // than the button preserves keyboard focus. An automatic page and a press from the
    // same view consume the same budget only once.
    let more = move |s: &mut State, tx: &mut Tx| {
        if s.sidebar_list_budget.max(LIST_PAGE) == budget {
            s.sidebar_list_budget = budget + LIST_PAGE;
        } else {
            tx.live_only();
        }
    };

    // .lc-listmore and :hover/:focus-visible (shell.css:20505–20526 at 3f8b2e0b2);
    // padding-right: --lc-space-3; typography: .lc-row__meta, shell.css:383–389.
    row()
        .key("sidebar-list-more")
        .role("button")
        .label(list_more_label(remaining))
        .focusable(true)
        .focus_ring(2.0, -2.0, l.c("focus-ring"))
        .w_full()
        .h(28.0)
        .pl(28.0)
        .pr(l.t.px("space-3"))
        .center_y()
        .radius(l.t.px("radius-control"))
        .hover(l.c("hover-surface"))
        .hover_group()
        .child(
            text(list_more_label(remaining))
                .key("sidebar-list-more-text")
                // The button inherits body's unitless leading (shell.css:29,36).
                .font(rune::TextStyle::new(crate::look::type_::SIDEBAR_LIST_MORE_PX, 400.0).lh(
                    crate::look::type_::SIDEBAR_LIST_MORE_PX
                        * l.t.raw("leading-prose").parse::<f32>().expect("unitless prose leading")))
                .color(l.c("text-muted"))
                .group_color(l.c("text-name"))
                .truncate(),
        )
        .children(list_more_near().then(|| {
            row().key(format!("sidebar-list-more-watch-{remaining}")).size(0.0, 0.0)
                .on_layout_tx(move |s: &mut State, _, tx| more(s, tx))
        }))
        .on_key(enter_on_conversation_button(more))
        .on_press_tx(more)
}

/// Sidebar.tsx: a search that matches nothing says so, rather than emptying into what reads as "you have none". The
/// noun is the list's own: it holds conversations, which the Missions screen does not filter.
const NO_MATCH: &str = "No conversations match that.";

/// `.lc-sidebar__nav.lc-sidebar__places` (shell.css:9562 at 3f8b2e0b2): `padding: var(--lc-space-2) var(--lc-space-3)
/// var(--lc-space-3)` (4 6 6). The pinned rows' own `padding-top: 0` (:9623) is one class against two, so it loses and
/// they keep the 4.
pub(super) const PLACES_TOP: f32 = 4.0;
pub(super) const PLACES_SIDE: f32 = 6.0;
pub(super) const PLACES_BOTTOM: f32 = 6.0;
/// `.lc-sidebar__places button` (:9589): `padding: 6px 3px`, `gap: var(--lc-space-2)` (4), radius 7, its words
/// `font-size: 12px` (:25957), a 14 icon (Sidebar.tsx `<Icon size={14} />`), both text-secondary, text-primary under the
/// pointer (:9617) with no fill. A pinned one starts at `padding-left: var(--lc-space-3)` (6, :9631).
pub(super) const PLACE_PAD_Y: f32 = 6.0;
pub(super) const PLACE_PAD_X: f32 = 3.0;
pub(super) const PLACE_PINNED_LEFT: f32 = 6.0;
pub(super) const PLACE_GAP: f32 = 4.0;
pub(super) const PLACE_RADIUS: f32 = crate::look::shape::SIDEBAR_PLACE_ROW;
pub(super) const PLACE_WORDS: f32 = type_::SIDEBAR_SMALL.size;
pub(super) const PLACE_ICON: f32 = 14.0;
/// `.lc-sidebar__count` (:9638): pushed to the end, 4 from it, muted.
pub(super) const COUNT_RIGHT: f32 = 4.0;

/// keyboardShortcuts.ts `windowKeys`: the keys as this computer says them (a Mac's Ctrl is Cmd).
pub(super) fn window_keys(keys: &str) -> String {
    let platform = if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS };
    crate::keyboard_shortcuts::keys_on(keys, platform, false)
}

/// One place's button: the icon and its words in text-secondary, both text-primary under the pointer.
fn place_button(l: &crate::look::controls::Look, icon: &'static rune::Icon, words: &str) -> El {
    row()
        .gap(PLACE_GAP)
        .py(PLACE_PAD_Y)
        .px(PLACE_PAD_X)
        .center_y()
        .radius(PLACE_RADIUS)
        .hover_group()
        .child(crate::look::controls::glyph(l, icon, PLACE_ICON, Some(l.c("text-secondary"))).group_color(l.c("text-primary")))
        .child(text(words.to_owned()).font(type_::SIDEBAR_SMALL).color(l.c("text-secondary"))
            .group_color(l.c("text-primary")).min_w(0.0).shrink().truncate())
        // Sidebar.tsx:1168–1179,1183–1205: each place is an ordinary
        // HTML button, including the optional pinned places. The compact
        // rail's same controls already take keyboard focus.
        .role("button").focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring")) // tokens.css:1007–1015, keyboard only
        .label(words.to_owned())
}

/// The three places in one row, each word with a third of the spare room around it, a hairline between them
/// (Sidebar.tsx:1129-1142; `.lc-sidebar__places button + button { border-left }`).
fn places_tabs(l: &crate::look::controls::Look) -> El {
    let tab = |icon: &'static rune::Icon, words: &'static str, help: String, press: fn(&mut State), first: bool| {
        place_button(l, icon, words)
            // shell.css:24–37,9589–9603,25957–25959 and tokens.css:570: the inherited
            // line box is taller than the icon. Apply it to the three tabs, not the separate pinned rows.
            .h(PLACE_WORDS * 1.55 + 2.0 * PLACE_PAD_Y)
            // `flex: 1 1 auto` and `justify-content: center` (:9592): each place starts as wide as its word and takes a
            // third of the spare room, so its line stands halfway between two words.
            .grow_from_content(1.0)
            .min_w(0.0)
            .center()
            .border_sides([0.0, 0.0, 0.0, if first { 0.0 } else { 1.0 }], l.c("border-hairline"))
            .border_layout()
            // `.lc-sidebar__places button + button` (:9584): square, so the line does not curl at its ends.
            .radius(if first { PLACE_RADIUS } else { crate::look::shape::SIDEBAR_PLACE_AFTER_A_LINE })
            .help(help)
            .key(format!("sidebar-place-{}", words.to_lowercase()))
            .on_press(press)
    };
    row()
        .key("sidebar-places")
        .w_full()
        .pt(PLACES_TOP)
        .px(PLACES_SIDE)
        .pb(PLACES_BOTTOM)
        .center_y()
        .child(tab(&crate::look::icons::INBOX, "Conversations", format!("All conversations ({})", window_keys("Ctrl 1")), crate::missions_screen::open, true))
        .child(tab(&crate::look::icons::USERS, "Rooms", format!("Rooms — ask several teammates at once ({})", window_keys("Ctrl 4")), crate::room_screen::open_list, false))
        .child(tab(&crate::look::icons::CLOCK, "Routines", "Routines — work that repeats".to_owned(), crate::routines_panel::open, false))
}

/// A pinned place under the bar (`lc-sidebar__places--pinned`, Sidebar.tsx:1182-1208): its own row, the button
/// left-aligned across it, the count at its end.
fn pinned_place(
    l: &crate::look::controls::Look,
    icon: &'static rune::Icon,
    words: &str,
    help: &str,
    count: usize,
    key: &str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(format!("sidebar-place-{key}-row"))
        .w_full()
        .pt(PLACES_TOP)
        .px(PLACES_SIDE)
        .pb(PLACES_BOTTOM)
        .child(
            place_button(l, icon, words)
                .grow(1.0)
                .pl(PLACE_PINNED_LEFT)
                .help(help.to_owned())
                .key(format!("sidebar-place-{key}"))
                .on_press(press)
                .child(rune::spacer())
                .child(text(count.to_string()).font(type_::SIDEBAR_SMALL).color(l.c("text-muted"))
                    .pr(COUNT_RIGHT).key(format!("sidebar-{key}-count"))),
        )
}

/// `background.onOpen` (App.tsx:9402): the workroom, the cloud panel shut, the background panel open.
pub(super) fn open_background(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Conversation);
    s.cloud.open = false;
    s.background_runs.open = true;
}

/// Sidebar.tsx:703–722,890–910,1774–1790: one name editor, Enter
/// commits its current value and Escape abandons it. An old field's
/// queued event cannot act for the next editor.
fn cancel_name(s: &mut State, id: &str) {
    if s.rename_id.as_deref() == Some(id) {
        s.rename_id = None;
        s.rename_draft.clear();
    }
}

fn save_name(s: &mut State, id: &str) {
    if s.rename_id.as_deref() != Some(id) { return; }
    let title = s.rename_draft.text.clone();
    cancel_name(s, id);
    if let Some(store) = s.data.clone() {
        let result = if let Some(group) = id.strip_prefix("@rename-group:") {
            if title.trim().is_empty() { Ok(()) } else { org::rename_group(&store, &mut s.org, group, &title) }
        } else if let Some(mission) = id.strip_prefix("@new-project:") {
            if title.trim().is_empty() { Ok(()) } else {
                org::create_group(&store, &mut s.org, &title).and_then(|gid| {
                    if mission.is_empty() { Ok(()) }
                    else { org::assign_to_group(&store, &mut s.org, mission, Some(&gid)) }
                })
            }
        } else {
            let keys = recent_missions(s).iter().find(|m| conversation_keys(m).iter().any(|key| key == id))
                .map(conversation_keys).unwrap_or_else(|| vec![id.to_owned()]);
            org::change(&store, &mut s.org, |store, org| org::rename_conversation(store, org, id, &keys, &title))
        };
        if let Err(words) = result {
            s.status = words;
            s.status_tone = StatusTone::Amber;
        }
    }
}

fn name_keys(input: El, id: &str) -> El {
    let save_id = id.to_owned();
    let cancel_id = id.to_owned();
    input.on_submit(move |s: &mut State, tx| {
        save_name(s, &save_id);
        tx.blur();
    }).on_input_key(move |s: &mut State, event, tx| {
        if event.key != Key::Escape || s.rename_id.as_deref() != Some(cancel_id.as_str()) {
            return false;
        }
        cancel_name(s, &cancel_id);
        tx.blur();
        true
    })
}

/// All three names use the same lc-input frame. shell.css:10821–10830,
/// 10846–10862 and :20248–20255/:20751–20757 override only the field
/// height and horizontal padding, not its edge, raised ground or soft glow.
fn sidebar_name_field(s: &State, l: &crate::look::controls::Look, id: &str, key: String, label: &str) -> El {
    let focused=s.rename_draft.focused;
    let mut field=text_input(&s.rename_draft, type_::BODY)
        .key(key).label(label.to_owned()).grow(1.0).shrink().min_w(0.0)
        .single_line().color(l.c("text-primary")).placeholder(label.to_owned(), l.c("text-muted"))
        .px(l.t.px("space-3")).py(0.0).radius(l.t.px("radius-button"))
        .fill(l.c("bg-raised")).border(1.0,l.c(if focused {"focus-edge"}else{"border-card"})).border_layout()
        .no_focus_ring().on_edit(|s: &mut State| &mut s.rename_draft);
    if focused {
        field=field.box_shadow(rune::Shadow{spread:3.0,color:l.c("focus-glow"),..Default::default()});
    }
    name_keys(field,id)
}

// Both inline edits commit on blur, just as their actual Enter does. Escape clears the
// id first, so the blur cannot save an abandoned name.
fn inline_name(s: &State, l: &crate::look::controls::Look, id: &str, key: String, label: &str) -> El {
    let on_blur = id.to_owned();
    sidebar_name_field(s,l,id,key,label)
        .on_focus_change_before_next_input(move |s: &mut State, focused, _| { if !focused { save_name(s, &on_blur); } })
}

/// Sidebar.tsx:1774–1791: the new-name field is the first item in the
/// conversation list, with the group-name frame; it has no separate Save
/// button or caption. Enter creates it, Escape or blur abandons it.
fn new_project_name(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let id=s.rename_id.as_deref().filter(|id|id.starts_with("@new-project:"))?;
    let on_blur=id.to_owned();
    Some(row().key("sidebar-new-project-row").w_full().px(l.t.px("space-3"))
        .pt(l.t.px("space-2")).pb(l.t.px("space-2")-2.0) // the list itself has a 2pt gap
        .child(sidebar_name_field(s,l,id,"rename-draft".into(),"Name this project").h(26.0)
            .on_focus_change_before_next_input(move |s: &mut State, focused, _| {
                if !focused {cancel_name(s,&on_blur);}
            })))
}

// Sidebar.tsx:773,1929,1942 and shell.css:383–389: these are the
// sidebar's 11.5px meta words, not its ordinary 12px label. The group
// is a single cut line; the empty-list note explicitly opts into pretty wrapping.
fn sidebar_meta_note(words: String, key: String, group: bool, p: &Palette, l: &crate::look::controls::Look) -> El {
    let note = text(words).key(key).font(type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * type_::LEADING))
        .color(p.muted).w_full();
    if group {
        // shell.css:20499–20501.
        note.pl(28.0).pr(l.t.px("space-3")).pt(l.t.px("space-2")).pb(l.t.px("space-3")).truncate()
    } else {
        // shell.css:11513–11517.
        note.px(10.0).pb(l.t.px("space-4")).pretty_lines()
    }
}

pub(super) fn sidebar(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::sidebar_look(s, p.dark);
    let p = &crate::window_glass::sidebar_palette(s, p.dark);
    // The three regular destinations share one bar; Cloud tasks, In the background and Benchmarks each take a row
    // under it, only while they hold something (App.tsx:9399-9403).
    // The places, like the search above them, stand inside the sidebar's right hairline.
    let mut places = col().w_full().pr(1.0).child(places_tabs(&l));
    let cloud_count = crate::cloud_tasks::sidebar_count(s);
    if cloud_count > 0 {
        places = places.child(
            pinned_place(&l, &crate::look::icons::CLOUD, "Cloud tasks",
                "Cloud tasks — what Codex Cloud is doing, or did, for this folder", cloud_count, "cloud-tasks",
                crate::cloud_tasks::open_from_sidebar),
        );
    }
    // In the background: every Claude `--bg` turn Locust watches, counted by the live ones (App.tsx:9401-9403).
    if !s.background_runs.runs.is_empty() {
        let live = crate::background_runs::live_count(&s.background_runs.runs);
        places = places.child(
            pinned_place(&l, &crate::look::icons::CLOCK, "In the background",
                "In the background — Claude turns that keep going if you close Locust", live, "background",
                open_background),
        );
    }
    // Benchmarks only once a comparison has been run again (Sidebar.tsx:1200), counted by them (`listBenchmarks`).
    let benchmarks = crate::compare_view::benchmark_entries(s).len();
    if benchmarks > 0 {
        places = places.child(
            pinned_place(&l, &crate::look::icons::TARGET, "Benchmarks",
                "Benchmarks — every comparison you ran again, and which model leads it", benchmarks, "benchmarks",
                crate::benchmarks_panel::open),
        );
    }
    let missions = sidebar_missions_now(s);
    let all_rows: Vec<SidebarMission> = recent_missions(s).iter().filter(|m| comparison_row_visible(s, m)).cloned().collect();
    let all_count = all_rows.len();
    let owned: Vec<(Option<String>, Option<String>)> = all_rows.iter().map(|m| (row_owner(s, m), m.last_at.clone())).collect();
    let (waiting, pinned, recent_rows) = needs_you_pinned_and_recent(&missions, &s.org.pins);
    let show_sections = !s.org.pins.is_empty();
    let groups_shown = !s.org.groups.is_empty() && !s.org.groups_unreadable;

    // An ungrouped list has no extra heading or refresh control (Sidebar.tsx).
    // `.lc-sidebar__scroll { padding: 0 var(--lc-space-4) }` and `.lc-convlist { padding: … var(--lc-space-3) }`: the
    // list, its rows and its notes stand 14 in from the column's sides; .lc-convlist starts with 4px top
    // padding (shell.css:19900–19904), distinct from the roster padding above it.
    let mut recent = col().arrow_list().w_full().px(LIST_INSET).pt(4.0).pb(16.0).gap(2.0)
        .children(new_project_name(s,&l));

    // A source narrowing says which, before the rest of the line or the count (Sidebar.tsx `narrowing`): one sentence
    // for the face and the search together, with the count, and one Clear for both.
    let filtered_to = s.sidebar_face_filter.as_deref().and_then(|id| s.teammates.iter().find(|mate| mate.id == id));
    let in_face = owned.iter().filter(|(owner, _)| owner.is_some() && owner.as_deref() == s.sidebar_face_filter.as_deref()).count();
    let query_line = narrowing_line(filtered_to.map(|mate| mate.name.as_str()), &s.sidebar_query.text, missions.len(), in_face, all_count);
    let narrowing = match s.sidebar_source {
        crate::conversation_list::ConversationSource::All => query_line,
        source => Some(format!(
            "{} · {}",
            if source == crate::conversation_list::ConversationSource::App { "Via apps" } else { "Started here" },
            query_line.unwrap_or_else(|| format!("{} of {} conversations", missions.len(), all_count)),
        )),
    };
    let clear = narrowing.map(|line| {
        // `.lc-faces__clear` (shell.css:20190 at 3f8b2e0b2): the sentence on the left, the way out on the right; margin
        // 0 6 4, padding 4 6, gap 6, radius 7, the hover surface, 11.5 (`--lc-text-mono-caption`) in the UI face.
        // `.lc-faces__clearlink:hover` raises Clear from muted to text-name.
        row().key("sidebar-faces-clear").ml(CLEAR_SIDE).mr(CLEAR_SIDE + 1.0).mb(CLEAR_BOTTOM).px(CLEAR_PAD_X).py(CLEAR_PAD_Y).gap(CLEAR_GAP)
            .center_y().radius(CLEAR_RADIUS)
            .fill(l.c("hover-surface"))
            .child(text(line).font(type_::SIDEBAR_CAPTION).color(l.c("text-secondary")).grow(1.0).shrink()
                .min_w(0.0).truncate().key("sidebar-faces-clearsaid"))
            .child(row().hover_group().role("button").label("Clear").key("sidebar-faces-clearlink")
                .child(text("Clear").font(type_::SIDEBAR_CAPTION).color(l.c("text-muted"))
                    .group_color(l.c("text-name")))
                .on_press(|s: &mut State| {
                    s.sidebar_face_filter = None;
                    s.sidebar_query.clear();
                }))
    });

    // Records that are not whole say so, in Screens.tsx's words: a conversation kept up to a bad record, a file that
    // could not be read at all, a folder that could not be listed.
    if let Some(words) = s.recent_damage.words() {
        recent = recent.child(
            text(words)
                .font(type_::LABEL)
                .color(p.amber)
                .w_full()
                .px(12.0)
                .wrap()
                .key("sidebar-records-damage"),
        );
    }

    // A history longer than the list says how much of it is listed (Screens.tsx).
    if let Some(words) = locust_core::native::listed_words(s.recent.len(), s.recent_total) {
        recent = recent.child(
            text(words)
                .font(type_::LABEL)
                .color(p.muted)
                .w_full()
                .px(12.0)
                .wrap()
                .key("sidebar-listed-of"),
        );
    }

    let unreadable: Vec<_> = [
        (s.org.groups_unreadable, "groups"),
        (s.org.teammates_org_unreadable, "teammates"),
        (s.org.routines_unreadable, "routines"),
    ]
    .into_iter()
    .filter_map(|(bad, name)| bad.then_some(name))
    .collect();
    if let Some((happened, safe)) = crate::conversation_list::unreadable_sentence(&unreadable) {
        recent = recent
            .child(
                // shell.css:20700–20721: a two-line notice, not a conversation row.
                col().key("sidebar-unreadable").role("status").w_full().min_w(0.0)
                    .gap(3.0).mx(l.t.px("space-2")).mt(2.0).mb(l.t.px("space-3"))
                    .py(2.0).pl(9.0)
                    .border_sides([0.0, 0.0, 0.0, 2.0], l.c("amber-border")).border_layout()
                    .child(text(happened).font(type_::LABEL.lh(type_::LABEL.size * 1.4))
                        .color(l.c("text-secondary")).w_full().pretty_lines())
                    .child(text(safe).font(type_::SIDEBAR_CAPTION.mono().lh(type_::SIDEBAR_CAPTION.size * 1.4))
                        .color(l.c("text-muted")).w_full().pretty_lines()),
            );
    }

    if let Some(words) = &s.recent_error {
        recent = recent.child(
            text(words.clone())
                .font(type_::LABEL)
                .color(p.muted)
                .w_full()
                .px(12.0)
                .wrap_anywhere()
                .key("sidebar-list-unread"),
        );
    }
    if s.recent_error.is_some() && missions.is_empty() {
        // The words above are all there is to say.
    } else if missions.is_empty() && !groups_shown {
        // Sidebar.tsx:1928–1963. "Below" means the composer, never a page without it.
        let words = if s.recents.is_pending() && s.recent.is_empty() {
            "Loading…".to_owned()
        } else if !s.sidebar_query.text.trim().is_empty() {
            NO_MATCH.to_owned()
        } else if !s.recent.is_empty() {
            // A face/source filter can hide every held row; its narrowing already says why.
            "Nothing in here yet.".to_owned()
        } else if !crate::pages::is(s, crate::pages::Page::Conversation) && !crate::pages::is(s, crate::pages::Page::Home) {
            "No conversations yet. They are kept here as they happen.".to_owned()
        } else if s.teammates.is_empty() {
            "No conversations yet. Write below and it is kept on this machine as it happens.".to_owned()
        } else if let Some(mate) = s.teammates.get(s.selected) {
            format!("No conversations yet. Write below and {} picks it up.", mate.name)
        } else {
            "No conversations yet. Pick a teammate, or write below and give it to one later.".to_owned()
        };
        recent = recent.child(sidebar_meta_note(words, "sidebar-empty-list".into(), false, p, &l));
    } else {
        let is_picked = |item: &SidebarMission| {
            let keys = conversation_keys(item);
            selected_conversation(s)
                .and_then(|(t, c)| {
                    c.conversation_id.as_deref().map(str::to_owned).or_else(|| {
                        s.flight
                            .as_ref()
                            .filter(|f| f.teammate_id == t.id && f.conversation_id.is_none())
                            .map(|f| format!("pending:{}", f.teammate_id))
                    })
                })
                .is_some_and(|id| keys.iter().any(|k| k == &id))
                || s.ledger.as_ref().is_some_and(|p| {
                    !p.snapshot.tip.is_empty() && keys.iter().any(|k| k == &p.snapshot.tip)
                })
        };
        let append_rows = |mut container: El, list: &[SidebarMission]| -> El {
            for (item, nested) in rows_with_children(list, &missions) {
                if nested {
                    container = container.child(col().key(format!("nested-{}", item.mission_id)).w_full().ml(14.0).pl(6.0)
                        .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
                        .child(mission_row(s, p, item, is_picked(item))));
                    continue;
                }
                container = container.child(mission_row(s, p, item, is_picked(item)));
            }
            container
        };
        // `.lc-convlist` and `.lc-convgroup` (shell.css:19900,20383) set no gap: headings, groups and rows touch.
        let notes = std::mem::replace(&mut recent, col().w_full());
        // NEEDS YOU, above the pins (Sidebar.tsx `lc-project__name lc-tone-amber`), whenever anything waits.
        if !waiting.is_empty() {
            recent = recent.child(section_name("Needs you", l.c("amber-text")).key("sidebar-needs-you"));
            recent = append_rows(recent, &waiting);
        }
        if show_sections && !pinned.is_empty() {
            recent = recent.child(section_name("Pinned", l.c("text-muted")).key("sidebar-head-pinned"));
            recent = append_rows(recent, &pinned);
        }
        // Project groups
        if groups_shown {
            for group in &s.org.groups {
                let gid = group.group_id.clone();
                let gname = group.name.clone();
                let rename_key = format!("@rename-group:{gid}");
                let renaming_here = s.rename_id.as_deref() == Some(rename_key.as_str());
                let folded = s.folded_groups.contains(&gid);
                if renaming_here {
                    // Sidebar.tsx:703–728; shell.css:20751–20757.
                    recent = recent.child(row().key(format!("group-header-{gid}")).w_full().center_y()
                        .py(l.t.px("space-2")).px(l.t.px("space-3"))
                        .child(inline_name(s, &l, &rename_key, format!("group-rename-input-{gid}"), "Project name")
                            .h(26.0)));
                } else {
                    let fold_gid = gid.clone();
                    let menu_gid = gid.clone();
                    // `.lc-convgroup__head` around the `lc-project__head` button: a name, no icon, no count
                    // (Sidebar.tsx:730-748), muted, text-secondary under the pointer (`.lc-project__head:hover`).
                    recent = recent.child(
                        row()
                            .key(format!("group-header-{gid}"))
                            .w_full()
                            .center_y()
                            .hover_group_focus_within()
                            .child(
                                row()
                                    .key(format!("group-head-{gid}"))
                                    .grow(1.0)
                                    .min_w(0.0)
                                    // Keep the total header padding, sharing it
                                    // symmetrically beside the 24pt actions box.
                                    .pt((HEAD_TOP+HEAD_BOTTOM)/2.0)
                                    .px(HEAD_SIDE)
                                    .pb((HEAD_TOP+HEAD_BOTTOM)/2.0)
                                    .center_y()
                                    .hover_group()
                                    .role("button")
                                    .label(gname.clone())
                                    .help(format!("{gname}: a project. Click to fold or unfold it."))
                                    .expanded(!folded)
                                    .on_press(move |s: &mut State| {
                                        if !s.folded_groups.remove(&fold_gid) {
                                            s.folded_groups.insert(fold_gid.clone());
                                        }
                                    })
                                    .child(text(gname.clone()).font(HEAD_WORDS)
                                        .color(l.c("text-muted")).group_color(l.c("text-secondary"))
                                        .min_w(0.0).shrink().truncate().key(format!("group-name-{gid}"))),
                            )
                            .child(
                                row().size(24.0, 24.0).center()
                                    .key(format!("group-menu-{gid}"))
                                    .help("Rename or remove this project")
                                    .label(format!("Actions for {gname}"))
                                    .radius(l.t.px("radius-control"))
                                    .hover(l.c("hover-surface"))
                                    .group_opacity(0.0, 1.0)
                                    .role("button").focusable(true)
                                    .focus_ring(2.0, 2.0, l.c("focus-ring"))
                                    .child(crate::look::controls::glyph(&l, &crate::look::icons::DOTS, 13.0, Some(l.c("text-muted"))).a11y_hidden())
                                    .on_press(move |s: &mut State| {
                                        s.group_remove_confirm = false;
                                        s.group_menu_id =
                                            if s.group_menu_id.as_deref() == Some(menu_gid.as_str())
                                            {
                                                None
                                            } else {
                                                Some(menu_gid.clone())
                                            };
                                    }),
                            ),
                    );
                }
                if s.group_menu_id.as_deref() == Some(gid.as_str()) {
                    let settings_gid = gid.clone();
                    let ren_gid = gid.clone();
                    let ren_name = gname.clone();
                    let rem_gid = gid.clone();
                    let remove_label = if s.group_remove_confirm {
                        "Remove for good?"
                    } else {
                        "Remove project"
                    };
                    recent = recent.child(
                        col()
                            .key(format!("group-menu-panel-{gid}"))
                            .w_full()
                            .mx(10.0)
                            .padding(8.0)
                            .gap(6.0)
                            .radius(crate::look::shape::SIDEBAR_GROUP_MENU_PANEL)
                            .fill(p.raised)
                            .border(1.0, p.hairline)
                            .child(
                                text("Project settings…")
                                    .key(format!("group-settings-{gid}"))
                                    .font(type_::LABEL)
                                    .color(p.secondary)
                                    .on_press(move |s: &mut State| {
                                        s.group_menu_id = None;
                                        s.group_remove_confirm = false;
                                        crate::group_settings_dialog::open(s, &settings_gid);
                                    }),
                            )
                            .child(
                                text("Rename")
                                    .key(format!("group-rename-{gid}"))
                                    .font(type_::LABEL)
                                    .color(p.secondary)
                                    .on_press(move |s: &mut State| {
                                        s.group_menu_id = None;
                                        s.group_remove_confirm = false;
                                        s.rename_id = Some(format!("@rename-group:{ren_gid}"));
                                        s.rename_draft.replace_text(&ren_name);
                                        s.rename_draft.focused = true;
                                    }),
                            )
                            .child(
                                text(remove_label)
                                    .key(format!("group-remove-{gid}"))
                                    .font(type_::LABEL)
                                    .color(p.red)
                                    .on_press(move |s: &mut State| {
                                        if !s.group_remove_confirm {
                                            s.group_remove_confirm = true;
                                            return;
                                        }
                                        if let Some(store) = s.data.clone()
                                            && let Err(words) =
                                                org::remove_group(&store, &mut s.org, &rem_gid)
                                        {
                                            s.status = words;
                                            s.status_tone = StatusTone::Amber;
                                        }
                                        s.group_menu_id = None;
                                        s.group_remove_confirm = false;
                                    }),
                            ),
                    );
                }
                let in_group: Vec<SidebarMission> = recent_rows
                    .iter()
                    .filter(|m| {
                        held_for(m, &s.org.members).is_some_and(|mem| mem.group_id == group.group_id)
                    })
                    .cloned()
                    .collect();
                if !folded {
                    if in_group.is_empty() {
                        recent = recent.child(
                            sidebar_meta_note(
                                if s.sidebar_query.text.trim().is_empty() { "Nothing in here yet." } else { NO_MATCH }.into(),
                                format!("group-empty-{gid}"), true, p, &l),
                        );
                    } else {
                        recent = append_rows(recent, &in_group);
                    }
                }
            }
        }
        let rest = if groups_shown {
            recent_rows
                .iter()
                .filter(|m| held_for(m, &s.org.members).is_none())
                .cloned()
                .collect::<Vec<_>>()
        } else {
            recent_rows.clone()
        };
        // Each room is one row among them, where its newest answer was (conversationList.ts `withRoomsFolded`).
        let entries = with_rooms_folded(&rest, &s.rooms.rooms);
        if !entries.is_empty() && (show_sections || groups_shown) {
            recent = recent.child(section_name(
                if groups_shown { "Ungrouped" } else { "Recents" },
                l.c("text-muted"),
            ).key("sidebar-head-rest"));
        }
        let open_at = entries.iter().position(|entry| match entry {
            ListEntry::Conversation(item) => is_picked(item),
            ListEntry::Room { answers, .. } => answers.iter().any(|item| is_picked(item)),
        });
        let budget = s.sidebar_list_budget.max(LIST_PAGE);
        let drawn = list_window_count(entries.len(), budget, open_at);
        let not_drawn = entries.len().saturating_sub(drawn);
        let mut rows = col().w_full();
        for entry in &entries[..drawn] {
            rows = match entry {
                ListEntry::Conversation(item) => append_rows(rows, std::slice::from_ref(*item)),
                ListEntry::Room { room, answers } => rows.child(room_row(s, p, room, answers)),
            };
        }
        if drawn > 0 {
            recent = recent.child(rows);
        }
        if not_drawn > 0 {
            recent = recent.child(list_more_button(&l, not_drawn, budget));
        }
        if missions.is_empty() && !s.sidebar_query.text.trim().is_empty() {
            recent = recent.child(sidebar_meta_note(NO_MATCH.into(), "sidebar-empty-list".into(), false, p, &l));
        }
        recent = notes.child(recent);
    }

    // `.lc-search` (shell.css:276 at 3f8b2e0b2): 14 in from each side, 32 high, radius 8, the raised fill and a hairline,
    // a 13 magnifier (Sidebar.tsx:1098) before the words. Under the pointer the edge is `--lc-border-hover` (:301);
    // while it holds focus, `--lc-focus-edge` with a 3 glow of `--lc-focus-glow` (:305), whatever the pointer does.
    let focused = s.sidebar_query.focused;
    let mut search_box = row()
        .key("sidebar-search-box")
        .w_full()
        .h(32.0)
        .gap(9.0)
        // `padding: 0 10px` inside its 1 edge, which Rune draws inside the box.
        .px(10.0 + 1.0)
        .center_y()
        .radius(crate::look::shape::SIDEBAR_CORNER)
        .fill(l.c("bg-raised-2"))
        .border(1.0, if focused { l.c("focus-edge") } else { l.c("border-hairline") })
        .focus_within_glow(SEARCH_GLOW, l.c("focus-glow"));
    if !focused {
        search_box = search_box.hover_border(l.c("border-hover"));
    }
    let search = row().w_full().pl(SEARCH_SIDE).pr(SEARCH_SIDE + 1.0).child(
        search_box
            .child(crate::look::controls::glyph(&l, &crate::look::icons::SEARCH, SEARCH_ICON, Some(l.c("text-muted"))))
            .child(
                text_input(&s.sidebar_query, rune::TextStyle::new(crate::look::type_::SIDEBAR_SEARCH_PX, 400.0))
                    .key("sidebar-search")
                    .label("Search conversations")
                    .single_line()
                    .grow(1.0)
                    .color(l.c("text-primary"))
                    .placeholder("Search conversations", l.c("text-muted"))
                    .on_edit_field(|s: &mut State| &mut s.sidebar_query)
                    // Sidebar.tsx:1120–1126: the focused field has first
                    // refusal; when empty it lets Escape reach the window.
                    .on_input_key(|s: &mut State, event, tx| {
                        if event.key != Key::Escape { return false; }
                        if s.sidebar_query.text.is_empty() {
                            // Rune's default text editor consumes Escape as
                            // blur before the window key handler. Give the
                            // next Escape to the window explicitly, just as
                            // Sidebar.tsx lets the empty input's key bubble.
                            return crate::on_key(s, event, tx);
                        }
                        s.sidebar_query.clear();
                        true
                    }),
            ),
    );

    col()
        .key("sidebar")
        .w(crate::window_glass::sidebar_width(s))
        .h_full()
        // Inside the panel, not against its edge (shell.css:25484-25486): nothing in any other look.
        .pl(crate::window_glass::sidebar_inset(s))
        .pb(crate::window_glass::sidebar_inset(s))
        .fill(crate::window_glass::sidebar_ground(s, p))
        .border_sides([0.0, 1.0, 0.0, 0.0], crate::window_glass::edge(s, p.hairline))
        .child(sidebar_head(s, &l))
        .child(search)
        .children(source_menu(s, &l).map(|row| row.pt(SOURCE_TOP)))
        .child(places)
        .children(faces_strip(s, p, &l, &owned))
        .children(clear)
        .child(
            col()
                .key("team-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(col().w_full().child(recent))
                .scroll_bar_styled(list_scroll_bar(&l)),
        )
        .child(footer(&l, s.settings_panel.agents.as_deref().unwrap_or_default()))
}

/// Sidebar.tsx:1062–1094 and shell.css:204–241,248–269,17683–17699.
fn sidebar_head(s: &State, l: &crate::look::controls::Look) -> El {
    let open = crate::context_menu::is_anchored_to(s, "sidebar-add-button");
    let add = |s: &mut State, _: &mut Tx| {
        crate::context_menu::toggle_add_menu(s, "sidebar-add-button", s.add_menu_at);
    };
    row().key("sidebar-head").w_full().center_y().justify_between().gap(12.0)
        // The CSS padding sits inside the nav's right hairline (shell.css:198–209).
        .pt(18.0).pl(16.0).pr(16.0 + 1.0).pb(12.0)
        .child(
            crate::look::controls::brand_row(l)
                .key("sidebar-home-button")
                .tab_index(-1)
                .role("button")
                .label("Home")
                .help("Home")
                .focusable(true)
                .radius(crate::look::shape::SIDEBAR_SIDEBAR_HEAD_SIDEBAR_HOME_BUTTON)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .on_press(crate::rail::go_home),
        )
        .child(
            crate::look::press::css_icon_button(row().key("sidebar-add-button").size(28.0, 28.0).center()
                .on_layout(|s: &mut State, r| {
                    if s.add_menu_at != r {
                        s.add_menu_at = r;
                    }
                })
                .radius(l.t.px("radius-button"))
                .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 14.0, Some(l.c("text-muted")))
                    .group_color(l.c("text-primary")).key("sidebar-add-mark"))
                .hover(l.c("hover-surface-strong"))
                .hover_group())
                .role("button")
                .label("Add")
                .help("Add")
                .focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .expanded(open)
                .on_key(enter_on_conversation_button(add))
                .on_press_tx(add),
        )
}

/// The list's scroller (shell.css:18185-18211 at 3f8b2e0b2, "The scroller, everywhere"): no trough
/// (`scrollbar-color: var(--lc-scroll-thumb) transparent`), a thumb painted 4 wide (`::-webkit-scrollbar { width: 10px }`
/// less the thumb's `border: 3px solid transparent` each side) in `--lc-scroll-thumb`, `--lc-scroll-thumb-hover` under
/// the pointer, the same width either way. Shown as the system says scroll bars show, as Chromium's thin bar is.
pub(super) fn list_scroll_bar(l: &crate::look::controls::Look) -> rune_kit::ScrollBarStyle {
    rune_kit::ScrollBarStyle::from_kit(l.k)
        .thumb(l.c("scroll-thumb"))
        .thumb_hover(l.c("scroll-thumb-hover"))
        .width(LIST_THUMB)
        .hover_width(LIST_THUMB)
}

/// `::-webkit-scrollbar { width: 10px }` less `::-webkit-scrollbar-thumb { border: 3px solid transparent }` on each side.
pub(super) const LIST_THUMB: f32 = 4.0;

/// The roster, one row tall (`.lc-faces`), in the wide sidebar only: the faces being worked with, at most five, else
/// four and a count of the rest, then Team at the row's end. Never scrolled sideways.
fn faces_strip(s: &State, p: &Palette, l: &crate::look::controls::Look, owned: &[(Option<String>, Option<String>)]) -> Option<El> {
    if s.teammates.is_empty() {
        return None;
    }
    let order = faces_by_recency(&s.teammates, owned);
    let shown = shown_face_count(order.len());
    let rest = order.len() - shown;
    let views = crate::teammate_faces::views(s);
    // The strip is a row: a handoff between two shown faces turns them toward each other along it (Sidebar.tsx
    // `stripGlances = glancesAmong(shownFaces, handoffs, 'row')`).
    let line: Vec<String> = order.iter().take(shown).map(|mate| mate.id.clone()).collect();
    let handoffs: Vec<locust_core::bot_rig::Handoff<'_>> = s.handoff_glances.held.iter()
        .map(|h| locust_core::bot_rig::Handoff { key: &h.key, from: &h.from, to: &h.to })
        .collect();
    let glances = locust_core::bot_rig::glances_among(&line, &handoffs, locust_core::bot_rig::GlanceAxis::Row);
    // App.tsx:4233,9477–9480,9544–9550 clears the addressed teammate on Home.
    // A retained conversation can still be running when Home is shown.
    let on_id = if !crate::pages::is(s, crate::pages::Page::Home) && (s.ledger_restored || s.selected != usize::MAX) {
        selected_conversation(s).map(|(mate, _)| mate.id.as_str())
    } else {
        None
    };
    // `.lc-faces` (shell.css:20093 at 3f8b2e0b2): `padding: var(--lc-space-2) var(--lc-space-3) var(--lc-space-3)` (4 6
    // 6), `gap: var(--lc-space-2)` (4).
    let mut strip = row().key("sidebar-faces").w_full().px(FACES_SIDE).pt(FACES_TOP).pb(FACES_BOTTOM).gap(FACES_GAP).center_y();
    for teammate in order.into_iter().take(shown) {
        let on = on_id == Some(teammate.id.as_str());
        let filtering = s.sidebar_face_filter.as_deref() == Some(teammate.id.as_str());
        let view = views.get(&teammate.id);
        let (id, hover_id) = (teammate.id.clone(), teammate.id.clone());
        let selected = crate::window_glass::sidebar_open_row(s, p, l);
        let pointed = s.rail_over_face.as_deref() == Some(teammate.id.as_str());
        let mut face = el()
            .key(format!("teammate-{}", teammate.id))
            .padding(FACE_PAD + FACE_EDGE)
            .radius(crate::look::shape::SIDEBAR_FACES_STRIP_TEAMMATE)
            .border(if filtering { 1.5 } else { FACE_EDGE }, if on || filtering { l.c("focus-edge") } else { Color::TRANSPARENT })
            .fill(if on { selected } else { crate::window_glass::sidebar_row_ground(s, p) })
            // In Electron the selected rule comes after :hover. Pointing at the active face keeps its square.
            // `:hover` alone paints the wash (shell.css:20119); the keyboard's focus shows the maker's mark too (26215-26226).
            .hover(if on || !pointed { Color::TRANSPARENT } else { l.c("hover-surface") })
            .hover_group_focus()
            .child(roster_face(s, "roster", teammate, view, glances.get(&teammate.id).copied(), STRIP_FACE, l));
        if view.is_some() {
            // Sidebar.tsx:1294–1296 and shell.css:20134–20141: the 6px pip
            // has no normal background. lc-tone-* changes color only
            // (:19011–19032); the actual working dot rides the bot above.
            let pip = STRIP_FACE + 2.0 * FACE_PAD + FACE_EDGE - 6.0;
            face = face.child(el().key(format!("roster-pip-{}", teammate.id))
                .absolute(pip, pip).size(6.0, 6.0).radius(crate::look::shape::SIDEBAR_FACES_STRIP_MARK)
                .fill(Color::TRANSPARENT).a11y_hidden());
        }
        let mut face = face.role("button").focusable(true).checked(on).label(format!("{} — open their conversation", teammate.name));
        if let Some(view) = view {
            face = face.description(locust_core::face_status::state_in_words(view));
        }
        // Pointing at a face opens its card, where the list filter is (RailFlyout.tsx `onFilter`); pressing it opens
        // the teammate's conversation.
        let menu_id = teammate.id.clone();
        strip = strip.child(face
            .on_secondary_press(move |s: &mut State, at, _| {
                context_menu::open_teammate_menu(s, &menu_id, (at.x, at.y));
            })
            .on_hover_change(move |s: &mut State, over, tx| rail::hover_face(s, &hover_id, over, tx))
            .on_press_tx(move |s: &mut State, tx| select_teammate(s, &id, tx)));
    }
    if rest > 0 {
        strip = strip.child(
            // `.lc-faces__more` (shell.css:20769): 26 high, padding 0 4, a hairline, radius 7, mono 11.5, muted;
            // text-secondary on the hover surface under the pointer.
            row().key("sidebar-faces-more").h(26.0).px(TEAM_PAD).center().radius(TEAM_RADIUS).border(1.0, l.c("border-hairline"))
                .hover(l.c("hover-surface")).hover_group()
                .child(text(format!("+{rest}")).font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted"))
                    .group_color(l.c("text-secondary")))
                .role("button")
                .label(format!("{rest} more on the team — open the roster"))
                .help(format!("{rest} more on the team — open the roster"))
                .on_press(crate::people_panel::open),
        );
    }
    // `.lc-faces__team` (shell.css:20145 at 3f8b2e0b2): pushed to the end, so however many faces there are the way to
    // the roster does not move; padding 4 4, gap 4, radius 7, 11.5 in the UI face, muted. Under the pointer the hover
    // surface and text-secondary (:20162); on the Team page (`aria-current='page'`, :20168) the selected surface and
    // text-primary, which win over the hover as Electron's later rule does.
    let on_team = crate::page_shown(s) == crate::pages::Page::Team;
    let team_ink = if on_team { l.c("text-primary") } else { l.c("text-muted") };
    let mut team = row().key("sidebar-faces-team").py(TEAM_PAD).px(TEAM_PAD).gap(TEAM_GAP).center_y().radius(TEAM_RADIUS);
    team = if on_team {
        team.fill(crate::window_glass::sidebar_open_row(s, p, l))
    } else {
        team.hover(l.c("hover-surface")).hover_group()
    };
    let lit = if on_team { l.c("text-primary") } else { l.c("text-secondary") };
    let team_title = format!("Team ({})", window_keys("Ctrl 2"));
    // `margin-left: auto`: the pill takes the strip's end, one gap after the last face.
    strip = strip.child(row().grow(1.0).justify_end().child(
        team.child(crate::look::controls::glyph(l, &crate::look::icons::USERS, 13.0, Some(team_ink)).group_color(lit))
            .child(text("Team").font(type_::SIDEBAR_CAPTION).color(team_ink).group_color(lit)
                .key("sidebar-faces-team-words"))
            .role("button")
            .label("Team")
            .current_page(on_team)
            .help(team_title)
            .on_press(crate::people_panel::open),
    ));
    Some(strip)
}

/// A face in the strip: `BOT_SIZE.sidebarFaces` (botSizes.ts:27), 32, in the 268 column both apps now have.
pub(super) const STRIP_FACE: f32 = 32.0;
/// `.lc-faces__one`: `padding: 1px`, `border: 1px solid transparent`.
pub(super) const FACE_PAD: f32 = 1.0;
pub(super) const FACE_EDGE: f32 = 1.0;
pub(super) const FACES_GAP: f32 = 4.0;
pub(super) const FACES_TOP: f32 = 4.0;
pub(super) const FACES_SIDE: f32 = 6.0;
pub(super) const FACES_BOTTOM: f32 = 6.0;
/// `.lc-faces__team`: `padding: 4px var(--lc-space-2)`, `gap: var(--lc-space-2)`, `--lc-radius-control`,
/// `--lc-text-mono-caption`.
pub(super) const TEAM_PAD: f32 = 4.0;
pub(super) const TEAM_GAP: f32 = 4.0;
pub(super) const TEAM_RADIUS: f32 = crate::look::shape::SIDEBAR_TEAM_FACE_TILE;
/// `.lc-faces__clear`: `margin: 0 var(--lc-space-3) var(--lc-space-2)`, `padding: 4px var(--lc-space-3)`,
/// `gap: var(--lc-space-3)`, `--lc-radius-control`, `--lc-text-mono-caption`.
pub(super) const CLEAR_SIDE: f32 = 6.0;
pub(super) const CLEAR_BOTTOM: f32 = 4.0;
pub(super) const CLEAR_PAD_X: f32 = 6.0;
pub(super) const CLEAR_PAD_Y: f32 = 4.0;
pub(super) const CLEAR_GAP: f32 = 6.0;
pub(super) const CLEAR_RADIUS: f32 = crate::look::shape::SIDEBAR_CLEAR_BUTTON;
/// `.lc-search`: `margin: 0 14px`, the magnifier `size={13}`, the focus glow `0 0 0 3px`.
pub(super) const SEARCH_SIDE: f32 = 14.0;
pub(super) const SEARCH_ICON: f32 = 13.0;
pub(super) const SEARCH_GLOW: f32 = 3.0;
/// `.lc-sidebar__source { margin: var(--lc-space-2) 14px 0 8px }`: 4 under the search.
pub(super) const SOURCE_TOP: f32 = 4.0;
/// The inline select trigger's own side padding in this app (rune-kit's Select).
const SOURCE_TRIGGER_PAD: f32 = 8.0;
/// `.lc-sidebar__footer` (shell.css:16975 at 3f8b2e0b2): `padding: var(--lc-space-3) var(--lc-space-4) var(--lc-space-4)`
/// (6 8 8); its buttons (:16994) `gap: 5px`, `padding: 7px var(--lc-space-2)` (7 4), `font-size: var(--lc-text-description)`
/// (13), radius 7; the row (`.lc-sidebar__nav`, :16982) `gap: var(--lc-space-1)` (2).
pub(super) const FOOTER_TOP: f32 = 6.0;
pub(super) const FOOTER_SIDE: f32 = 8.0;
pub(super) const FOOTER_BOTTOM: f32 = 8.0;
pub(super) const FOOTER_GAP: f32 = 5.0;
pub(super) const FOOTER_PAD_X: f32 = 4.0;
pub(super) const FOOTER_PAD_Y: f32 = 7.0;
pub(super) const FOOTER_RADIUS: f32 = crate::look::shape::SIDEBAR_FOOTER_ROW;
pub(super) const FOOTER_ROW_GAP: f32 = 2.0;
/// `border-top: 1px solid var(--lc-border-hairline)`, drawn by Rune inside the box, so its room is added to the top.
pub(super) const FOOTER_EDGE: f32 = 1.0;

/// Settings and Board take the width of their words. The remaining space says what discovery found.
fn footer(l: &crate::look::controls::Look, found: &[locust_core::agents::Found]) -> El {
    let ready = locust_core::agents::connected_count(found);
    let noun = if ready == 1 { "agent" } else { "agents" };
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let cell = |icon: &'static rune::Icon, words: &'static str, help: String, press: fn(&mut State)| {
        row()
            .px(FOOTER_PAD_X)
            .py(FOOTER_PAD_Y)
            .gap(FOOTER_GAP)
            .center()
            .radius(FOOTER_RADIUS)
            .hover(l.c("hover-surface")).hover_motion(hover, hover)
            .child(crate::look::controls::glyph(l, icon, 14.0, Some(l.c("text-secondary"))))
            // Inherits body's 1.55 unitless line-height (shell.css:29, tokens.css:570).
            .child(text(words).font(type_::SIDEBAR_FOOTER.lh(type_::SIDEBAR_FOOTER.size * type_::LEADING)).color(l.c("text-secondary")))
            .role("button")
            .label(words)
            .help(help)
            .key(format!("sidebar-footer-{}", words.to_lowercase()))
            .on_press(press)
    };
    // `.lc-sidebar__footer` (shell.css:16975–16980, 20232–20286 at 3f8b2e0b2): inside the nav's 1px right border;
    // Settings and Board take auto width, and `.lc-sidebar__nav .lc-connected` centres the ready count in the
    // remaining `minmax(0, 1fr)` track (specificity 0,2,0 over `.lc-connected--beside`).
    row()
        .key("sidebar-footer")
        .w_full()
        .center_y()
        .gap(FOOTER_ROW_GAP)
        .pt(FOOTER_EDGE + FOOTER_TOP)
        .pl(FOOTER_SIDE)
        .pr(FOOTER_SIDE + 1.0)
        .pb(FOOTER_BOTTOM)
        .border_sides([FOOTER_EDGE, 0.0, 0.0, 0.0], l.c("border-hairline"))
        .child(cell(&crate::look::icons::SETTINGS, "Settings", format!("Settings ({})", window_keys("Ctrl 3")), settings_panel::open))
        .child(cell(&crate::look::icons::COLUMNS, "Board", "Board — every conversation by what it needs from you".to_owned(), home_panel::open_board))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_center()
                .center_y()
                .child(
                    row().key("sidebar-ready").gap(7.0).center_y()
                        .label(format!("{ready} AI {noun} ready"))
                        .help(format!("{ready} AI {noun} ready"))
                        .child(el().key("sidebar-ready-dot").size(6.0, 6.0).radius(crate::look::shape::SIDEBAR_FOOTER_SIDEBAR_READY_DOT)
                            .fill(l.c(if ready == 0 { "neutral" } else { "green" })).a11y_hidden())
                        .child(text(format!("{ready} {noun} ready")).key("sidebar-ready-words")
                            .font(type_::SIDEBAR_SMALL).color(l.c("text-muted"))),
                ),
        )
}

// Direct fixture helpers keep checking the same deletion body and receipt;
// production presses use begin_delete and poll_deleting above.
#[cfg(test)]
pub(super) fn delete_conversation(s: &mut State, store: &crate::store::Store, keys: &[String]) -> Result<(), String> {
    let running = locust_core::engine_api::api().running_now()?;
    let (deleted, result) = delete_files(store, keys, &running);
    apply_deleted(s, store, &deleted)?;
    result
}

#[cfg(test)]
#[path = "long_history_line_tests.rs"]
mod long_history_line_tests;

#[cfg(test)]
#[path = "sidebar_search_words_tests.rs"]
mod sidebar_search_words_tests;

#[cfg(test)]
#[path = "torn_ledger_line_tests.rs"]
mod torn_ledger_line_tests;

#[cfg(test)]
#[path = "teammate_bot_in_window_tests.rs"]
mod teammate_bot_in_window_tests;

#[cfg(test)]
mod review_tests {
    use super::*;
    // a-long-conversation-is-still-one-conversation.test.ts, exact chain values.
    fn long_chain(length: usize) -> State {
        let mut s = State::default();
        for index in 0..length {
            let id = format!("mission_{index:03}");
            let prompt = if index == 0 { "look into locust for me".into() } else { format!("turn {index}") };
            let at = format!("2026-09-21T00:{index:02}:00.000Z");
            s.recent.push(ConversationRow { id: id.clone(), title: prompt.clone(), teammate: String::new(), started_by: "native".into(), state: "completed".into(), updated: at.clone() });
            s.ledger_summaries.insert(id.clone(), ledger::Summary {
                mission_id: id, title: prompt.clone(), words: prompt, runtime: "antigravity".into(),
                parent: (index > 0).then(|| format!("mission_{:03}", index - 1)),
                created_at: at.clone(), updated: at, ..Default::default()
            });
        }
        s
    }
    #[test]
    fn finds_the_real_root_36_turns_back() {
        // Each prefix puts that turn at the tip, just as rootMission does for every turn.
        for length in 1..=36 {
            let rows = recent_as_missions(&long_chain(length));
            assert!(!rows.is_empty(), "length {length}");
            assert!(rows.iter().all(|r| r.root_id.as_deref() == Some("mission_000")), "length {length}: {rows:?}");
        }
    }
    #[test]
    fn collapses_every_turn_of_it_into_one_sidebar_row() {
        let rows = recent_as_missions(&long_chain(36));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].member_ids.len(), 36);
        assert_eq!(rows[0].title, "look into locust for me");
    }
    #[test]
    fn does_not_care_how_long_the_conversation_gets() {
        for length in [33, 65, 200] {
            let rows = recent_as_missions(&long_chain(length));
            assert_eq!(rows.len(), 1, "length {length}");
            assert_eq!(rows[0].root_id.as_deref(), Some("mission_000"));
        }
    }
    #[test]
    fn still_stops_on_a_cycle_rather_than_spinning() {
        let mut s = long_chain(2);
        s.ledger_summaries.get_mut("mission_000").unwrap().parent = Some("mission_001".into());
        let rows = recent_as_missions(&s);
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| matches!(r.root_id.as_deref(), Some("mission_000" | "mission_001"))));
        let by = s.ledger_summaries.iter().map(|(id, m)| (id.clone(), ledger::Metadata { mission_id: id.clone(), prompt: m.words.clone(), parent: m.parent.clone(), continues_reason: Some("follow-up".into()), ..Default::default() })).collect::<HashMap<_,_>>();
        assert_eq!(locust_core::conversation_turns::typed_prompt(&by["mission_001"], &by), "turn 1");
    }
    #[test]
    fn stops_at_a_turn_that_is_missing_rather_than_guessing_past_it() {
        let mut s = long_chain(10);
        s.recent.drain(..4);
        s.ledger_summaries.retain(|id, _| id.as_str() >= "mission_004");
        let rows = recent_as_missions(&s);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].root_id.as_deref(), Some("mission_004"));
    }

    fn chain() -> State {
        let mut s = State::default();
        s.demo = true;
        for (id, parent, words, time) in [
            ("ship", Some("signup"), "Good ship it", "03"),
            ("signup", Some("root"), "Check signup", "02"),
            ("root", None, "Login redirect", "01"),
            ("other", None, "Other", "00"),
        ] {
            let at = format!("2026-10-01T10:00:{time}Z");
            s.recent.push(ConversationRow {
                id: id.into(),
                title: words.into(),
                teammate: "Atlas".into(),
                started_by: "native".into(),
                state: "completed".into(),
                updated: at.clone(),
            });
            s.ledger_summaries.insert(
                id.into(),
                ledger::Summary {
                    mission_id: id.into(),
                    title: words.into(),
                    parent: parent.map(str::to_owned),
                    words: words.into(),
                    runtime: "codex".into(),
                    model: String::new(),
                    created_at: at.clone(),
                    updated: at,
                    running: false,
                    failed: false,
                    ..Default::default()
                },
            );
        }
        s
    }
    #[test]
    fn real_sidebar_rows_collapse_turns_keep_names_groups_and_search_every_prompt() {
        let mut s = chain();
        s.org.titles.insert("signup".into(), "Chosen name".into());
        s.org.members.insert(
            "root".into(),
            org::GroupMembership {
                group_id: "project".into(),
                at: None,
            },
        );
        let rows = recent_as_missions(&s);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].mission_id, "ship");
        assert_eq!(rows[0].root_id.as_deref(), Some("root"));
        assert_eq!(rows[0].member_ids, ["root", "signup", "ship"]);
        assert_eq!(rows[0].title, "Chosen name");
        assert_eq!(
            held_for(&rows[0], &s.org.members).map(|m| m.group_id.as_str()),
            Some("project")
        );
        s.sidebar_query.replace_text("signup");
        assert_eq!(sidebar_missions_now(&s).len(), 1);
        s.sidebar_query.replace_text("atlas");
        assert_eq!(sidebar_missions_now(&s).len(), 2);
        s.ledger_summaries.get_mut("root").unwrap().parent = Some("ship".into());
        assert!(!recent_as_missions(&s).is_empty(), "cycles terminate");
    }

    #[test]
    fn palette_and_find_keys_step_wrap_close_and_execute() {
        let mut s = chain();
        let mut tx = Tx::default();
        let event = |key, shift| KeyEvent {
            key,
            mods: rune::Mods {
                shift,
                ..Default::default()
            },
        };
        assert!(on_key(&mut s, &event(Key::Command('k'), false), &mut tx));
        assert!(s.palette_open);
        assert!(on_key(&mut s, &event(Key::Up, false), &mut tx));
        assert_eq!(s.palette_index, s.palette_actions.len() - 1);
        assert!(on_key(&mut s, &event(Key::Down, false), &mut tx));
        assert_eq!(s.palette_index, 0);
        assert!(on_key(&mut s, &event(Key::Enter, false), &mut tx));
        assert!(!s.palette_open);
        s.find_open = true;
        s.find_query.replace_text("word");
        s.find_query.focused = true;
        s.find_hits = vec![rune::FindSpan { from: (0, 0), to: (0, 4) }, rune::FindSpan { from: (0, 5), to: (0, 9) }];
        on_key(&mut s, &event(Key::Enter, false), &mut tx);
        assert_eq!(s.find_index, 1);
        on_key(&mut s, &event(Key::Enter, true), &mut tx);
        assert_eq!(s.find_index, 0);
        on_key(&mut s, &event(Key::Escape, false), &mut tx);
        assert!(!s.find_open);
        // ThreadFind.tsx:109-115: closing hides the bar and its marks; the query stays for the next time it opens.
        assert_eq!(s.find_query.text, "word");
        assert!(s.find_hits.is_empty() && !s.find_query.focused);
    }

    #[test]
    fn relayed_conversations_nest_one_level_deep_under_their_origin() {
        let mut s = State::default();
        s.demo = true;
        s.workroom_messages.insert(
            "wm_relayed".into(),
            locust_core::workroom::Message {
                message_id: "wm_relayed".into(),
                from: locust_core::workroom::Party {
                    teammate_id: "tm_codec".into(),
                    name: "Codec".into(),
                },
                from_mission: "origin".into(),
                to: locust_core::workroom::Party {
                    teammate_id: "tm_pip".into(),
                    name: "Pip".into(),
                },
                text: "question".into(),
                posted_at: "2026-10-01T10:00:01Z".into(),
                sequence: 1,
                observed: None,
            },
        );
        for (id, words, time, relay, started_by_kind, peer_links) in [
            ("origin", "Start exchange", "01", None, Some("native".to_owned()), vec![]),
            (
                "relayed",
                "Pip's reply",
                "02",
                Some(locust_core::relay::RelayOrigin {
                    hop: 1,
                    root_mission_id: Some("origin".into()),
                    last_mission_of: vec![("tm_codec".into(), "origin".into())],
                    relayed_to: vec!["tm_pip".into()],
                    answering: vec!["wm_relayed".into()],
                }),
                Some("relay".to_owned()),
                vec![ledger::PeerLink {
                    direction: "received".into(),
                    message_id: "wm_relayed".into(),
                    peer_teammate_id: "tm_codec".into(),
                    occurred_at: "2026-10-01T10:00:01Z".into(),
                }],
            ),
            ("standalone", "Standalone", "03", None, Some("native".to_owned()), vec![]),
        ] {
            let at = format!("2026-10-01T10:00:{time}Z");
            s.recent.push(ConversationRow {
                id: id.into(),
                title: words.into(),
                teammate: "Codec".into(),
                started_by: started_by_kind.clone().unwrap_or_else(|| "native".into()),
                state: "completed".into(),
                updated: at.clone(),
            });
            s.ledger_summaries.insert(
                id.into(),
                ledger::Summary {
                    mission_id: id.into(),
                    title: words.into(),
                    parent: None,
                    words: words.into(),
                    runtime: "codex".into(),
                    model: String::new(),
                    created_at: at.clone(),
                    updated: at,
                    started_by_kind,
                    relay,
                    peer_links,
                    ..Default::default()
                },
            );
        }
        let rows = recent_as_missions(&s);
        let orig = rows.iter().find(|r| r.mission_id == "origin").unwrap();
        let rel = rows.iter().find(|r| r.mission_id == "relayed").unwrap();
        let lone = rows.iter().find(|r| r.mission_id == "standalone").unwrap();
        assert_eq!(orig.nested_under, None);
        assert_eq!(rel.nested_under.as_deref(), Some("origin"));
        assert_eq!(lone.nested_under, None);
    }

    // Ported from renderer/src/groups-unreadable-is-a-line.test.tsx (4 it cases)
    fn sidebar_text(s: &mut State) -> String {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(
            taken,
            |s, _| sidebar(s, &Palette::new(true)),
            (280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let out = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        *s = rt.state;
        out
    }

    #[test]
    fn groups_unreadable_shows_warning_hides_groups_and_recovers_on_reload() {
        let temp = std::env::temp_dir().join(format!("locust-sb-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let electron = temp.join("electron");
        let native = temp.join("native");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::create_dir_all(&native).unwrap();
        let store = crate::store::Store::new(native, electron).unwrap();
        let gpath = store.groups_json_path().unwrap();
        std::fs::write(&gpath, "{broken").unwrap();

        let mut s = State::default();
        s.org = org::load_org(&store);
        s.data = Some(store.clone());
        s.recent.push(ConversationRow {
            id: "m_1".into(),
            title: "First chat".into(),
            teammate: "Codec".into(),
            started_by: "native".into(),
            state: "completed".into(),
            updated: "2026-10-01T10:00:00Z".into(),
        });
        assert!(s.org.groups_unreadable);

        let text = sidebar_text(&mut s);
        assert!(text.contains("Groups could not be read — everything is listed ungrouped."));
        assert!(text.contains("Nothing is saved over the file until it reads again."));
        assert!(text.contains("First chat"));

        // Writes are refused and broken file stays untouched
        assert!(org::create_group(&store, &mut s.org, "Recovered").is_err());
        assert_eq!(std::fs::read_to_string(&gpath).unwrap(), "{broken");

        // Recovering once file is valid clears the line
        std::fs::write(
            &gpath,
            serde_json::json!({
                "schemaVersion": 1,
                "groups": [{"groupId": "grp_ok", "name": "Recovered", "createdAt": "2026-10-01T10:00:00Z"}],
                "members": {"m_1": {"groupId": "grp_ok", "at": "2026-10-01T10:00:00Z"}}
            })
            .to_string(),
        )
        .unwrap();
        s.org = org::load_org(&store);
        assert!(!s.org.groups_unreadable);
        let recovered_text = sidebar_text(&mut s);
        assert!(!recovered_text.contains("Groups could not be read"));
        assert!(recovered_text.to_lowercase().contains("recovered"));
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn sidebar_folds_project_groups_and_seeds_composer_route_on_assign() {
        let temp = std::env::temp_dir().join(format!("locust-sb-fold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let electron = temp.join("electron");
        let native = temp.join("native");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::create_dir_all(&native).unwrap();
        let store = crate::store::Store::new(native, electron).unwrap();

        let mut s = State::default();
        s.data = Some(store.clone());
        s.teammates.push(Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Custom".into(),
            model: Some("gpt-5".into()),
            runtime: Some("codex".into()),
            folder: None,
            runs_in: "ask".into(),
            account: None,
            busy: false,
        });
        s.conversations.insert(
            "tm_codec".into(),
            Conversation {
                conversation_id: Some("m_active".into()),
                turns: Vec::new(),
            },
        );
        s.recent.push(ConversationRow {
            id: "m_active".into(),
            title: "Build groups".into(),
            teammate: "Codec".into(),
            started_by: "native".into(),
            state: "completed".into(),
            updated: "2026-10-01T10:00:00Z".into(),
        });

        let gid = org::create_group(&store, &mut s.org, "Locust").unwrap();
        org::set_group_route(
            &store,
            &mut s.org,
            &gid,
            Some(org::GroupRoute {
                runtime: "claude".into(),
                model: "claude-sonnet".into(),
                mode: "plan".into(),
                account: None,
                effort: None,
            }),
        )
        .unwrap();

        apply_org_action(&mut s, "m_active", &format!("group:{gid}"));
        assert_eq!(s.picks.get("tm_codec").unwrap().model, "claude-sonnet");
        assert_eq!(s.composer_mode.as_deref(), Some("plan"));

        let open_text = sidebar_text(&mut s);
        assert!(open_text.contains("Build groups"));
        assert_eq!(drawn_missions(&s).iter().map(|m| m.mission_id.as_str()).collect::<Vec<_>>(), ["m_active"]);

        s.folded_groups.insert(gid.clone());
        let folded_text = sidebar_text(&mut s);
        assert!(!folded_text.contains("Build groups"));
        assert!(drawn_missions(&s).is_empty(), "keyboard navigation skips folded rows too");
        let _ = std::fs::remove_dir_all(&temp);
    }
}


#[cfg(test)]
mod renderer_model_mark_tests {
    use super::*;

    fn draw(id: &str, route: Option<(&str, &str)>) -> rune::Runtime<State> {
        let mut s = State::default();
        let at = "2026-10-02T05:00:00.000Z";
        s.recent.push(ConversationRow { id: id.into(), title: "yo".into(),
            teammate: String::new(), started_by: String::new(), state: "completed".into(), updated: at.into() });
        if let Some((runtime, model)) = route {
            s.ledger_summaries.insert(id.into(), ledger::Summary { mission_id: id.into(), title: "yo".into(),
                runtime: runtime.into(), model: model.into(), updated: at.into(), created_at: at.into(), ..Default::default() });
        }
        let mut rt = rune::Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)),
            (280.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn wears_its_models_mark_where_the_face_goes_named() {
        let rt = draw("mission_claude", Some(("claude", "claude-opus-5-5")));
        assert!(rt.find("conversation-runtime-mission_claude").is_some());
        assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Claude Code")));
        assert!(rt.find("conversation-nobody-mission_claude").is_none());
    }

    #[test]
    fn keeps_the_empty_place_for_a_model_of_your_own_or_a_runtime_not_yet_known() {
        let rt = draw("mission_own", Some(("opencode", "own-0a1b2c3d/llama-local")));
        assert!(rt.find("conversation-nobody-mission_own").is_some());
        let nobody = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conversation-nobody-mission_own")).unwrap();
        assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_DASHED &&
            i.rect.iter().zip(nobody.rect).all(|(a,b)| (*a-b).abs()<0.6)));
        assert!(rt.find("conversation-runtime-mission_own").is_none());
        let rt = draw("mission_starting", None);
        assert!(rt.find("conversation-nobody-mission_starting").is_some());
        assert!(rt.find("conversation-runtime-mission_starting").is_none());
    }

    // case: wears its model's mark where the face goes, named
    #[test]
    fn unowned_recent_row_named_by_runtime_wears_its_runtime_mark() {
        let mut s = State::default();
        native_scene_live(&mut s);
        let mut rt = rune::Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)),
            (280.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("conversation-runtime-sample-1").is_some(), "Continue the native preview should wear Codex's mark");
        assert!(rt.find("conversation-nobody-sample-1").is_none(), "should not draw the empty box");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("conversation-runtime-sample-1") && e.label.as_deref() == Some("Codex")));
    }
}

#[cfg(test)]
mod renderer_step_wiring_tests {
    use super::*;
    #[test]
    fn are_wired_each_sidebar_row_carries_its_id_and_the_window_opens_the_step_it_finds() {
        let mut s = State::default();
        s.demo = true;
        s.teammates.push(Teammate { id:"tm_wren".into(),name:"Wren".into(),role:"Custom".into(),runtime:None,model:None,account:None,busy:false,runs_in:"ask".into(),folder:None });
        for (id, second) in [("a",4),("b",3),("c",2),("d",1)] {
            s.recent.push(ConversationRow { id:id.into(),title:id.into(),teammate:"Wren".into(),started_by:"native".into(),state:"completed".into(),updated:format!("2026-10-19T10:00:0{second}Z") });
        }
        let mut rt = rune::Runtime::new(s, |s,_| sidebar(s,&Palette::new(true)), (280.0,800.0),rune::Env::new(true,1.0));
        rt.frame(0.0);
        for id in ["a","b","c","d"] { assert!(rt.find(&format!("recent-{id}")).is_some(), "{id}"); }
        let s = &mut rt.state;
        let mut tx = Tx::default();
        let key = |shift| KeyEvent { key:Key::Down,mods:rune::Mods {alt:true,shift,..Default::default()} };
        assert!(on_key(s,&key(false),&mut tx));
        assert_eq!(s.conversations["tm_wren"].conversation_id.as_deref(),Some("a"));
        assert!(on_key(s,&key(false),&mut tx));
        assert_eq!(s.conversations["tm_wren"].conversation_id.as_deref(),Some("b"));
        s.home.waiting_for.insert("d".into(),"A decision".into());
        assert!(on_key(s,&key(true),&mut tx));
        assert_eq!(s.conversations["tm_wren"].conversation_id.as_deref(),Some("d"));
        assert!(!on_key(s,&KeyEvent { key:Key::Down,mods:rune::Mods {alt:true,cmd:cfg!(target_os="macos"),ctrl:!cfg!(target_os="macos"),..Default::default()} },&mut tx));
    }
}

#[cfg(test)]
#[path = "sidebar_needs_you_tests.rs"]
mod sidebar_needs_you_tests;

#[cfg(test)]
#[path = "sidebar_unread_list_tests.rs"]
mod sidebar_unread_list_tests;

#[cfg(test)]
#[path = "sidebar_app_started_tests.rs"]
mod sidebar_app_started_tests;

#[cfg(test)]
#[path = "sidebar_list_window_tests.rs"]
mod sidebar_list_window_tests;

#[cfg(test)]
#[path = "sidebar_flat_tests.rs"]
mod sidebar_flat_tests;

#[path = "sidebar_rooms.rs"]
mod sidebar_rooms;
use sidebar_rooms::{ListEntry, room_row, with_rooms_folded};

#[cfg(test)]
#[path = "groups_unreadable_line_tests.rs"]
mod groups_unreadable_line_tests;

#[cfg(test)]
#[path = "sidebar_order_tests.rs"]
mod sidebar_order_tests;
#[cfg(test)]
#[path = "sidebar_unseen_tests.rs"]
mod sidebar_unseen_tests;

#[cfg(test)]
#[path = "sidebar_pinned_tests.rs"]
mod sidebar_pinned_tests;

#[cfg(test)]
#[path = "sidebar_put_away_tests.rs"]
mod sidebar_put_away_tests;

#[cfg(test)]
#[path = "sidebar_routine_run_tests.rs"]
mod sidebar_routine_run_tests;

#[cfg(test)]
#[path = "name_and_group_kept_tests.rs"]
mod name_and_group_kept_tests;

#[cfg(test)]
#[path = "groups_hold_tests.rs"]
mod groups_hold_tests;

#[cfg(test)]
#[path = "scout_runs_kept_out_tests.rs"]
mod scout_runs_kept_out_tests;

#[cfg(test)]
#[path = "sidebar_shimmer_rest_tests.rs"]
mod sidebar_shimmer_rest_tests;

#[cfg(test)]
thread_local! {
    /// How many times this thread built the drawn list (`drawn_missions`), for the tests that pin what a poll costs.
    pub(crate) static DRAWN_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts a build of the drawn list in tests; nothing otherwise. Kept below the code: room_screen's source checks read
/// this file only up to its first test attribute.
#[cfg(test)]
fn drawn_list_built() {
    DRAWN_BUILDS.with(|n| n.set(n.get() + 1));
}

#[cfg(not(test))]
fn drawn_list_built() {}

thread_local! {
    /// How many times this thread built the sidebar's conversation list (`build_recent_missions`), for view_memo's tests.
    pub(crate) static RECENT_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn recent_list_built() {
    RECENT_BUILDS.with(|n| n.set(n.get() + 1));
}

#[cfg(not(test))]
fn recent_list_built() {}

#[cfg(test)]
thread_local! {
    /// How many parents this thread looked up while grouping the list into conversations.
    static PARENTS_FOLLOWED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn parent_followed() {
    PARENTS_FOLLOWED.with(|n| n.set(n.get() + 1));
}

#[cfg(not(test))]
fn parent_followed() {}

#[cfg(test)]
#[path = "sidebar_long_chain_tests.rs"]
mod sidebar_long_chain_tests;

#[cfg(test)]
#[path = "sidebar_deleted_org_tests.rs"]
mod sidebar_deleted_org_tests;


#[cfg(test)]
#[path = "sidebar_chrome_tests.rs"]
mod sidebar_chrome_tests;

#[cfg(test)]
#[path = "sidebar_title_room_tests.rs"]
mod sidebar_title_room_tests;

#[cfg(test)]
#[path = "sidebar_dot_slot_tests.rs"]
mod sidebar_dot_slot_tests;

#[cfg(test)]
#[path = "sidebar_port_tests.rs"]
mod sidebar_port_tests;

#[cfg(test)]
#[path = "sidebar_open_conversation_tests.rs"]
mod sidebar_open_conversation_tests;

#[cfg(test)]
#[path = "sidebar_head_agent_tests.rs"]
mod sidebar_head_agent_tests;

#[cfg(test)]
#[path = "sidebar_row_actions_tests.rs"]
mod sidebar_row_actions_tests;

#[cfg(test)]
#[path = "pressed_and_faded_window_tests.rs"]
mod pressed_and_faded_window_tests;

#[cfg(test)]
#[path = "sidebar_first_send_refresh_tests.rs"]
mod sidebar_first_send_refresh_tests;

#[cfg(test)]
#[path = "job165_roster_tests.rs"]
mod job165_roster_tests;

#[cfg(test)]
pub(crate) fn wait_for_delete_test(rt: &mut rune::Runtime<State>) {
    rt.frame(0.0); // deliver the queued real press before waiting for its receipt
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.conversation_delete_waiting {
        rt.update_if(|s, _| poll_deleting(s));
        assert!(std::time::Instant::now() < deadline, "delete did not answer");
        std::thread::yield_now();
    }
}

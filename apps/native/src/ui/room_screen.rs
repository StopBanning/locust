//! Rooms UI (`RoomScreen.tsx` & `roomMentions.ts`): create/rename/remove a room,
//! post to everyone or `@` targeted teammates, view whole answers stacked or side
//! by side with waiting/absent lines, Reply/Build on/Merge/Open actions, and the
//! shared task board.

use super::*;
use crate::look::controls::{Look, Tone, button, chip, label};
use crate::look::faces::face;
use chrono::{DateTime, Utc};
use locust_core::ledger::{self, Item};
use locust_core::relay::{ExchangeMission, ExchangePeerMessage, exchange_across};
use locust_core::room_exchange::{
    self, ExchangeMissionInfo, LiveTurn, PostForExchange, RoomExchange, RoomExchangeItem,
    SequenceInput, StartingReply,
};
use locust_core::room_store::{
    self, MAX_ROOM_TEAMMATES, PublicRoom, RoomPost, RoomTask, RoomTaskRequest,
};
use locust_core::room_task::strip_task_blocks;
use locust_core::rooms::{self, RoomPostOutcome};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

/// Past this many rendered answers under one post, switch from grid/cards to a compact list.
pub const ANSWERS_BEFORE_A_LIST: usize = 6;
/// Wait this long without visible output before adding "· no word back yet" on a live ask.
const NO_WORD_BACK_SECS: i64 = 20;
/// Width floor per answer column when side-by-side mode is enabled.
pub const SIDE_BY_SIDE_COL_MIN_W: f32 = 320.0;
const MERGE_DRAFT: &str = "Merge the answers to my last post into one: keep what they agree on, say plainly where they differ, and name whose each part was.";

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) enum RoomView {
    #[default]
    None,
    List,
    New,
    Room(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RoomTranscriptView {
    pub phase: String,
    pub answer_text: String,
    pub note_error: Option<String>,
    pub started_at: String,
    pub runtime: String,
    pub model: String,
    pub live: Option<LiveTurn>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct RoomsSnapshot {
    pub rooms: Vec<PublicRoom>,
    pub readable: bool,
    pub transcripts: HashMap<String, RoomTranscriptView>,
}

#[derive(Clone, Debug)]
pub(super) enum RoomActionOutcome {
    Created {
        room: PublicRoom,
        snapshot: RoomsSnapshot,
    },
    Renamed {
        snapshot: RoomsSnapshot,
    },
    Removed {
        snapshot: RoomsSnapshot,
    },
    Posted {
        outcome: RoomPostOutcome,
        snapshot: RoomsSnapshot,
    },
    TaskUpdated {
        snapshot: RoomsSnapshot,
    },
}

#[derive(Default)]
pub(super) struct RoomsState {
    pub active: RoomView,
    pub rooms: Vec<PublicRoom>,
    pub readable: bool,
    pub transcripts: HashMap<String, RoomTranscriptView>,
    pub load_job: Latest<Result<RoomsSnapshot, String>>,
    pub action_job: Latest<Result<RoomActionOutcome, String>>,
    pub last_refresh: Option<Instant>,
    answer_clock_ms: Option<i64>,
    /// The second the running answer clocks have a wake for (`working_shimmer::next_grid_wake`).
    answer_clock_wake: Option<i64>,
    pub create_name: TextEdit,
    pub create_picks: Vec<String>,
    pub create_error: Option<String>,
    pub draft: TextEdit,
    pub ask_to: Vec<String>,
    pub at_dismissed: Option<String>,
    pub side_by_side: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub menu_open: bool,
    pub confirming_remove: bool,
    pub renaming: bool,
    pub rename_draft: TextEdit,
    /// The rename field has held the caret since it opened, so losing it is a person leaving it (`onBlur`).
    pub rename_had_focus: bool,
    /// The pointer is on the room's name (`.lc-room__name:hover`, its underline).
    pub name_hovered: bool,
    /// A post is on its way (RoomScreen.tsx `busy` around `post`): the composer's note says "Posting…".
    pub posting: bool,
    /// The face in a post's head under the pointer (`.lc-posthead__face:hover`).
    pub hovered_face: Option<String>,
    pub open_task_menu: Option<String>,
    pub assigning_task: Option<String>,
    pub adding_task: bool,
    pub new_task_draft: TextEdit,
}

impl RoomsState {
    pub fn new() -> Self {
        Self {
            readable: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionMember {
    pub teammate_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionMatch {
    pub start: usize,
    pub query: String,
}

/// Find an active `@name` mention right before `caret` (byte index clamped cleanly to UTF-8).
pub fn mention_at(text: &str, caret: usize) -> Option<MentionMatch> {
    let mut end = caret.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let at = before.rfind('@')?;
    if at > 0 && !before[..at].chars().next_back().is_some_and(char::is_whitespace) {
        return None;
    }
    let query = &before[at + 1..];
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    Some(MentionMatch {
        start: at,
        query: query.to_owned(),
    })
}

/// Room members not yet targeted whose names start with `query`, in room order.
pub fn mention_choices<'a>(
    members: &'a [MentionMember],
    ask_to: &[String],
    query: &str,
) -> Vec<&'a MentionMember> {
    let q = query.trim().to_lowercase();
    members
        .iter()
        .filter(|m| !ask_to.iter().any(|id| id == &m.teammate_id))
        .filter(|m| m.name.to_lowercase().starts_with(&q))
        .collect()
}

/// Strip the matched `@query` word, keeping clean spacing around it.
pub fn without_mention(text: &str, m: &MentionMatch) -> (String, usize) {
    let after_idx = (m.start + 1 + m.query.len()).min(text.len());
    let before = &text[..m.start];
    let after = &text[after_idx..];
    let next = if (before.ends_with(' ') && after.starts_with(' '))
        || (before.is_empty() && after.starts_with(' '))
    {
        format!("{before}{}", &after[1..])
    } else {
        format!("{before}{after}")
    };
    (next, before.len())
}

/// Complete an exact `@Name ` when a space follows a full member name.
pub fn mention_completed<'a>(
    members: &'a [MentionMember],
    ask_to: &[String],
    text: &str,
    caret: usize,
) -> Option<(&'a MentionMember, MentionMatch)> {
    let mut end = caret.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 || !text[..end].ends_with(' ') {
        return None;
    }
    let mention = mention_at(text, end - 1)?;
    if mention.query.is_empty() {
        return None;
    }
    let q = mention.query.to_lowercase();
    let member = members
        .iter()
        .find(|m| !ask_to.iter().any(|id| id == &m.teammate_id) && m.name.to_lowercase() == q)?;
    Some((member, mention))
}

/// Format names as prose (`"A"`, `"A and B"`, `"A, B and C"`).
pub fn names_said(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        _ => format!(
            "{} and {}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
    }
}

/// Amber warning when the user ticks more teammates than a room can hold.
pub fn room_full_note(picked: usize) -> Option<String> {
    if picked <= MAX_ROOM_TEAMMATES {
        return None;
    }
    Some(format!(
        "A room holds {MAX_ROOM_TEAMMATES} teammates. Untick {} to make this one.",
        picked - MAX_ROOM_TEAMMATES
    ))
}

/// Reason a room cannot be created yet, if any.
pub fn room_blocked_reason(name: &str, picked: usize) -> Option<String> {
    if let Some(full) = room_full_note(picked) {
        return Some(full);
    }
    if name.trim().is_empty() {
        return Some("Name the room to create it.".to_owned());
    }
    if picked == 0 {
        return Some("Pick at least one teammate.".to_owned());
    }
    None
}

/// Sidebar / list meta line (`"Atlas · Quill · 1 post · 2m"`, `"Atlas · Quill +2 · nothing posted yet · 1h"`).
pub fn room_card_meta(room: &PublicRoom, roster: &[Teammate], now_ms: i64) -> String {
    let mut member_names: Vec<String> = room
        .teammate_ids
        .iter()
        .take(2)
        .map(|id| {
            roster
                .iter()
                .find(|t| &t.id == id)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "Former teammate".to_owned())
        })
        .collect();
    if room.teammate_ids.len() > 2 && let Some(second) = member_names.last_mut() {
        *second = format!("{second} +{}", room.teammate_ids.len() - 2);
    }
    let who = if member_names.is_empty() {
        "No teammates".to_owned()
    } else {
        member_names.join(" · ")
    };
    let count = match room.posts.len() {
        0 => "nothing posted yet".to_owned(),
        1 => "1 post".to_owned(),
        n => format!("{n} posts"),
    };
    let latest_iso = room.posts.last().map(|p| p.at.as_str()).unwrap_or(&room.created_at);
    let age = crate::rail::short_ago(Some(latest_iso), now_ms).unwrap_or_default();
    if age.is_empty() {
        format!("{who} · {count}")
    } else {
        format!("{who} · {count} · {age}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbsentMember {
    pub name: String,
    pub reason: Option<String>,
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    format!("{}{}", first.to_lowercase(), chars.as_str())
}

/// Combine missed/unstarted members into one shared line grouped by recorded refusal reason.
pub fn absent_line(absent: &[AbsentMember]) -> Option<String> {
    if absent.is_empty() {
        return None;
    }
    let mut order: Vec<String> = Vec::new();
    let mut by_reason: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in absent {
        let key = entry.reason.clone().unwrap_or_default();
        if !by_reason.contains_key(&key) {
            order.push(key.clone());
        }
        by_reason.entry(key).or_default().push(entry.name.clone());
    }
    let sentences: Vec<String> = order
        .into_iter()
        .map(|key| {
            let names = &by_reason[&key];
            let verb = if names.len() == 1 { "was" } else { "were" };
            let joined = names_said(names);
            if key.is_empty() {
                format!("{joined} {verb} not asked.")
            } else {
                format!("{joined} {verb} not asked — {}", lowercase_first(&key))
            }
        })
        .collect();
    Some(sentences.join(" "))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedMember {
    pub name: String,
    pub message: String,
}

/// Group start refusals by message so repeated cap reasons are said once.
pub fn refusal_notice(refused: &[RefusedMember]) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let mut order: Vec<String> = Vec::new();
    let mut by_msg: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in refused {
        if !by_msg.contains_key(&entry.message) {
            order.push(entry.message.clone());
        }
        by_msg
            .entry(entry.message.clone())
            .or_default()
            .push(entry.name.clone());
    }
    let parts: Vec<String> = order
        .into_iter()
        .map(|msg| format!("{}: {msg}", by_msg[&msg].join(", ")))
        .collect();
    Some(parts.join(" · "))
}

pub fn waiting_line(names: &[String]) -> String {
    names.join(", ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberPostState {
    Completed,
    Running { replied: bool },
    Failed,
    Queued,
    Absent,
    NotAsked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostMemberStatus {
    pub teammate_id: String,
    pub name: String,
    pub state: MemberPostState,
}

/// Summarize one post's statuses (`"3 asked · all answered"`, `"2 asked · Wren running"`).
pub fn post_headline(members: &[PostMemberStatus]) -> String {
    let active: Vec<&PostMemberStatus> = members
        .iter()
        .filter(|m| m.state != MemberPostState::NotAsked)
        .collect();
    // Absent is someone the post never reached, and Queued someone it has not reached yet: neither was asked, so
    // neither is counted as asked (RoomScreen.tsx postHeadline); both are said elsewhere.
    let asked = active.iter().filter(|m| !matches!(m.state, MemberPostState::Queued | MemberPostState::Absent)).count();
    let mut parts = vec![format!("{asked} asked")];
    let done = active
        .iter()
        .filter(|m| m.state == MemberPostState::Completed)
        .count();
    let replied: Vec<String> = active
        .iter()
        .filter(|m| m.state == MemberPostState::Running { replied: true })
        .map(|m| m.name.clone())
        .collect();
    let running: Vec<String> = active
        .iter()
        .filter(|m| m.state == MemberPostState::Running { replied: false })
        .map(|m| m.name.clone())
        .collect();
    let failed: Vec<String> = active
        .iter()
        .filter(|m| m.state == MemberPostState::Failed)
        .map(|m| m.name.clone())
        .collect();
    let queued = active
        .iter()
        .filter(|m| m.state == MemberPostState::Queued)
        .count();

    if done > 0 && done == asked {
        parts.push("all answered".to_owned());
    } else if done > 0 {
        parts.push(format!("{done} answered"));
    }
    if !replied.is_empty() {
        let who = if replied.len() <= 2 {
            names_said(&replied)
        } else {
            replied.len().to_string()
        };
        parts.push(format!("{who} replied, still working"));
    }
    if !running.is_empty() {
        let who = if running.len() <= 2 {
            names_said(&running)
        } else {
            running.len().to_string()
        };
        parts.push(format!("{who} running"));
    }
    if !failed.is_empty() {
        let who = if failed.len() <= 2 {
            names_said(&failed)
        } else {
            failed.len().to_string()
        };
        parts.push(format!("{who} failed"));
    }
    if queued > 0 {
        parts.push(format!("{queued} waiting for a slot"));
    }
    parts.join(" · ")
}

/// Next composer `(ask_to, draft)` when clicking Build on (clears recipients, writes prompt, never sends).
pub fn build_on_draft(name: &str) -> (Vec<String>, String) {
    (Vec::new(), format!("Build on {name}\u{2019}s answer above: "))
}

/// Next composer `(ask_to, draft)` when clicking Merge (targets one member, writes merge prompt, never sends).
pub fn merge_by_draft(teammate_id: &str) -> (Vec<String>, String) {
    (vec![teammate_id.to_owned()], MERGE_DRAFT.to_owned())
}

/// Close Rooms when another primary view takes the main canvas.
pub(super) fn close(s: &mut State) {
    s.rooms.active = RoomView::None;
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
    s.rooms.open_task_menu = None;
    s.rooms.assigning_task = None;
}

/// Open the Rooms list view cleanly.
pub(super) fn open_list(s: &mut State) {
    clear_other_panels(s);
    s.rooms.active = RoomView::List;
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
    refresh(s);
}

/// Open the Create room screen cleanly.
pub(super) fn open_new(s: &mut State) {
    clear_other_panels(s);
    s.rooms.active = RoomView::New;
    s.rooms.create_name.replace_text("");
    s.rooms.create_picks.clear();
    s.rooms.create_error = None;
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
}

/// Open a specific room by ID cleanly.
pub(super) fn open_room(s: &mut State, room_id: String) {
    clear_other_panels(s);
    s.rooms.active = RoomView::Room(room_id);
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
    s.rooms.open_task_menu = None;
    s.rooms.assigning_task = None;
    s.rooms.error = None;
    refresh(s);
}

fn clear_other_panels(s: &mut State) {
    s.benchmarks_open = false;
    s.compare.active_id = None;
    s.home.home_open = false;
    s.home.board_open = false;
    s.home.boot_open = false;
    s.people_panel.open = false;
    s.settings_panel.open = false;
    s.routines.open = false;
    s.changes.open = false;
}

/// Handle Escape while a Room screen is active. Returns true if it closed a menu or edit state.
pub(super) fn handle_escape(s: &mut State) -> bool {
    if s.rooms.active == RoomView::None {
        return false;
    }
    if s.rooms.open_task_menu.is_some() || s.rooms.assigning_task.is_some() {
        s.rooms.open_task_menu = None;
        s.rooms.assigning_task = None;
        return true;
    }
    if s.rooms.menu_open {
        s.rooms.menu_open = false;
        s.rooms.confirming_remove = false;
        return true;
    }
    if s.rooms.renaming {
        s.rooms.renaming = false;
        return true;
    }
    if s.rooms.adding_task {
        s.rooms.adding_task = false;
        return true;
    }
    if let Some(m) = mention_at(&s.rooms.draft.text, s.rooms.draft.text.len()) {
        s.rooms.at_dismissed = Some(format!("{}@{}", m.start, m.query));
        return true;
    }
    false
}

fn live_turn_from_line(live: locust_core::thread_view::LiveLine) -> LiveTurn {
    let thinking = live.waiting || live.register == "thinking";
    let label = (!live.label.trim().is_empty()).then_some(live.label);
    LiveTurn {
        register: live.register,
        label,
        action: live.action,
        detail: live.detail,
        started_at: live.started_at,
        thinking,
    }
}

fn peer_links_from_state(s: &State) -> Vec<(String, Vec<String>)> {
    s.ledger_summaries
        .values()
        .filter(|sum| !sum.peer_links.is_empty())
        .map(|sum| {
            (
                sum.mission_id.clone(),
                sum.peer_links.iter().map(|l| l.message_id.clone()).collect(),
            )
        })
        .collect()
}

/// Load `rooms.json` and read transcripts for every run (and any relayed reply reachable from it) off the UI thread.
pub(super) fn load_snapshot_for(
    store: &locust_core::store::Store,
    live_ids: &[String],
    peer_links: &[(String, Vec<String>)],
) -> Result<RoomsSnapshot, String> {
    let (rooms, readable) = match room_store::list(store) {
        Ok(list) => (list, true),
        Err(e) if e == room_store::UNREADABLE => (Vec::new(), false),
        Err(e) => return Err(e),
    };
    let live_set: HashSet<&str> = live_ids.iter().map(String::as_str).collect();
    let mut mission_ids: HashSet<String> = HashSet::new();
    for room in &rooms {
        for post in &room.posts {
            for mid in post.missions.values() {
                mission_ids.insert(mid.clone());
            }
        }
    }
    if !peer_links.is_empty() && !mission_ids.is_empty() {
        let mut by_message: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut by_mission: HashMap<&str, &[String]> = HashMap::new();
        for (mid, msgs) in peer_links {
            by_mission.insert(mid.as_str(), msgs.as_slice());
            for msg in msgs {
                by_message.entry(msg.as_str()).or_default().push(mid.as_str());
            }
        }
        let mut queue: Vec<String> = mission_ids.iter().cloned().collect();
        while let Some(mid) = queue.pop() {
            let Some(msgs) = by_mission.get(mid.as_str()) else {
                continue;
            };
            for msg in *msgs {
                if let Some(holders) = by_message.get(msg.as_str()) {
                    for &other in holders {
                        if mission_ids.insert(other.to_owned()) {
                            queue.push(other.to_owned());
                        }
                    }
                }
            }
        }
    }
    let mut transcripts = HashMap::new();
    let ledger_dir = store.ledger_dir().ok();
    for mid in mission_ids {
        let Some(ref dir) = ledger_dir else {
            continue;
        };
        let path = dir.join(format!("{mid}.jsonl"));
        if !path.is_file() {
            continue;
        }
        let tr = ledger::read_transcript(&path);
        let is_live = live_set.contains(mid.as_str()) || tr.running;
        let phase = if is_live {
            "running"
        } else if tr.failed {
            "failed"
        } else {
            "completed"
        }
        .to_owned();
        let answer_text = tr
            .items
            .iter()
            .rev()
            .find_map(|item| {
                let Item::Assistant { text, .. } = item else {
                    return None;
                };
                let stripped = strip_task_blocks(text);
                (!stripped.trim().is_empty()).then_some(stripped)
            })
            .unwrap_or_default();
        let note_error = if phase == "failed" && answer_text.is_empty() {
            tr.items.iter().rev().find_map(|item| {
                let Item::Note { level, text } = item else {
                    return None;
                };
                (level == "error" || level == "warning").then(|| text.clone())
            })
        } else {
            None
        };
        let (started_at, runtime, model) = match tr.metadata {
            Some(m) => (m.created_at, m.runtime, m.model),
            None => (String::new(), String::new(), String::new()),
        };
        let live = is_live.then(|| tr.live.map(live_turn_from_line)).flatten();
        transcripts.insert(
            mid,
            RoomTranscriptView {
                phase,
                answer_text,
                note_error,
                started_at,
                runtime,
                model,
                live,
            },
        );
    }
    Ok(RoomsSnapshot {
        rooms,
        readable,
        transcripts,
    })
}

/// Trigger a background reload of `rooms.json` and active mission transcripts.
pub(super) fn refresh(s: &mut State) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.load_job.is_pending() {
        return;
    }
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.last_refresh = Some(Instant::now());
    s.rooms
        .load_job
        .request((), move |()| load_snapshot_for(&store, &live_ids, &peer_links));
}

fn apply_snapshot(s: &mut State, snap: RoomsSnapshot) {
    s.rooms.readable = snap.readable;
    s.rooms.rooms = snap.rooms;
    s.rooms.transcripts = snap.transcripts;
    if let RoomView::Room(id) = &s.rooms.active
        && !s.rooms.rooms.iter().any(|r| &r.room_id == id)
    {
        s.rooms.active = RoomView::None;
    }
}

/// Room notices from the engine: said on the room screen at once, and gathered per room for the desk (index.ts's
/// notify). A notice with no words only asks the screen to read the rooms again.
pub(super) fn heard_room_notices(s: &mut State, notices: Vec<locust_core::room_tasks::RoomNotice>, now: std::time::Instant) {
    let mut msgs = Vec::new();
    for n in notices.into_iter().filter(|n| !n.message.trim().is_empty()) {
        s.room_toasts.changed(&n.room_id, &n.room_name, &n.message, now);
        msgs.push(n.message);
    }
    if !msgs.is_empty() {
        s.rooms.notice = Some(msgs.join(" · "));
    }
}

/// The room toasts whose two minutes ended by `now`, kept only if the window is elsewhere then: a person looking at the
/// window already has the room screen saying it. Either way, a toast said or not is let go.
pub(super) fn room_toasts_due(s: &mut State, now: std::time::Instant, supported: bool) -> Vec<(String, String)> {
    let due = s.room_toasts.due(now);
    if locust_core::attention::should_notify(s.window_focused, supported) { due } else { Vec::new() }
}

/// How long after a second begins the running answer clocks' wake comes.
const ANSWER_CLOCK_LATE: Duration = Duration::from_millis(20);

/// Sync background loads, actions, engine room notices, and elapsed timers for active runs.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    poll_at(s, tx, Utc::now().timestamp_millis())
}

fn poll_at(s: &mut State, tx: &mut Tx, now_ms: i64) -> bool {
    let mut changed = false;
    let mut need_refresh = false;
    if rename_left(s) {
        changed = true;
    }

    let notices = locust_core::engine_api::api().room_notices();
    if !notices.is_empty() {
        heard_room_notices(s, notices, std::time::Instant::now());
        need_refresh = true;
        changed = true;
    }
    for (title, body) in room_toasts_due(s, std::time::Instant::now(), crate::notify::supported()) {
        // A room's toast brings the window forward and opens nothing in particular (attention.ts flush).
        crate::notify::show(&title, &body, None);
    }

    if let Some(res) = s.rooms.load_job.take() {
        changed = true;
        match res {
            Ok(snap) => {
                apply_snapshot(s, snap);
                s.rooms.error = None;
            }
            Err(e) => s.rooms.error = Some(e),
        }
    }

    if let Some(res) = s.rooms.action_job.take() {
        changed = true;
        s.rooms.posting = false;
        match res {
            Ok(RoomActionOutcome::Created { room, snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.create_error = None;
                s.rooms.create_name.replace_text("");
                s.rooms.create_picks.clear();
                s.rooms.active = RoomView::Room(room.room_id);
            }
            Ok(RoomActionOutcome::Renamed { snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.renaming = false;
                s.rooms.error = None;
            }
            Ok(RoomActionOutcome::Removed { snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.menu_open = false;
                s.rooms.confirming_remove = false;
                s.rooms.active = RoomView::None;
            }
            Ok(RoomActionOutcome::Posted { outcome, snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.draft.replace_text("");
                s.rooms.ask_to.clear();
                s.rooms.at_dismissed = None;
                s.rooms.error = None;
                s.rooms.notice = outcome.refusal_message;
            }
            Ok(RoomActionOutcome::TaskUpdated { snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.open_task_menu = None;
                s.rooms.assigning_task = None;
                s.rooms.adding_task = false;
                s.rooms.new_task_draft.replace_text("");
                s.rooms.error = None;
            }
            Err(e) => {
                if matches!(s.rooms.active, RoomView::New | RoomView::List) {
                    s.rooms.create_error = Some(e);
                } else {
                    s.rooms.error = Some(e);
                }
            }
        }
    }

    let viewing_live = if let RoomView::Room(id) = &s.rooms.active {
        s.rooms.rooms.iter().find(|r| &r.room_id == id).is_some_and(|room| {
            s.relay_live.starting.is_some()
                || room.posts.iter().any(|post| {
                    !post.queued.is_empty()
                        || post.missions.values().any(|mid| {
                            s.seen_live.contains(mid)
                                || s.rooms
                                    .transcripts
                                    .get(mid)
                                    .is_none_or(|t| t.phase == "running")
                        })
                        || room_exchange_for(s, room, post).is_some_and(|(ex, _)| {
                            ex.items.iter().any(|item| match item {
                                RoomExchangeItem::Replying { .. } => true,
                                RoomExchangeItem::Said { mission_id, .. }
                                | RoomExchangeItem::Silent { mission_id, .. } => {
                                    !s.rooms.transcripts.contains_key(mission_id)
                                }
                                RoomExchangeItem::Waiting { .. } => true,
                            })
                        })
                })
        })
    } else {
        false
    };

    // Repaint running answer clocks even when no ledger reply arrives.
    if viewing_live {
        if s.rooms.answer_clock_ms.is_none_or(|before| before.div_euclid(1_000) != now_ms.div_euclid(1_000)) {
            s.rooms.answer_clock_ms = Some(now_ms);
            changed = true;
        }
        let stale = s
            .rooms
            .last_refresh
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if stale {
            need_refresh = true;
        }
        // One wake a second, just after the next second begins, however many polls ask (speed-3 row 3): a wake
        // 500 ms on from every poll started a chain of its own at every frame something else drew. A little after the
        // second, as the clocks read the wall's and the window's clock may drift from it a little.
        if let Some(wake) = crate::working_shimmer::next_grid_wake(now_ms as f64 / 1000.0, 1.0, &mut s.rooms.answer_clock_wake) {
            tx.wake_after(wake + ANSWER_CLOCK_LATE);
        }
    } else {
        s.rooms.answer_clock_ms = None;
    }

    if need_refresh {
        refresh(s);
    }

    changed
}

pub(super) fn submit_create(s: &mut State) {
    let Some(store) = s.data.clone() else {
        return;
    };
    let name = s.rooms.create_name.text.trim().to_owned();
    let picks = s.rooms.create_picks.clone();
    if let Some(reason) = room_blocked_reason(&name, picks.len()) {
        s.rooms.create_error = Some(reason);
        return;
    }
    if s.rooms.action_job.is_pending() {
        return;
    }
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.action_job.request((), move |()| {
        let room = room_store::create(&store, &name, &picks)?;
        let snapshot = load_snapshot_for(&store, &live_ids, &peer_links)?;
        Ok(RoomActionOutcome::Created { room, snapshot })
    });
}

pub(super) fn submit_rename(s: &mut State, room_id: String) {
    let Some(store) = s.data.clone() else {
        return;
    };
    let name = s.rooms.rename_draft.text.trim().to_owned();
    if !room_store::valid_room_name(&name) {
        s.rooms.error = Some("Give the room a name.".to_owned());
        return;
    }
    if s.rooms.action_job.is_pending() {
        return;
    }
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.action_job.request((), move |()| {
        room_store::rename(&store, &room_id, &name)?;
        let snapshot = load_snapshot_for(&store, &live_ids, &peer_links)?;
        Ok(RoomActionOutcome::Renamed { snapshot })
    });
}

pub(super) fn submit_remove(s: &mut State, room_id: String) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.action_job.is_pending() {
        return;
    }
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.action_job.request((), move |()| {
        room_store::remove(&store, &room_id)?;
        let snapshot = load_snapshot_for(&store, &live_ids, &peer_links)?;
        Ok(RoomActionOutcome::Removed { snapshot })
    });
}

pub(super) fn submit_post(s: &mut State) {
    let Some(store) = s.data.clone() else {
        return;
    };
    let RoomView::Room(room_id) = s.rooms.active.clone() else {
        return;
    };
    let text = s.rooms.draft.text.clone();
    if text.trim().is_empty() || s.rooms.action_job.is_pending() {
        return;
    }
    let to = (!s.rooms.ask_to.is_empty()).then(|| s.rooms.ask_to.clone());
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.notice = None;
    s.rooms.error = None;
    s.rooms.posting = true;
    s.rooms.action_job.request((), move |()| {
        let outcome = rooms::post_to_room(&store, &room_id, &text, to.as_deref())?;
        let snapshot = load_snapshot_for(&store, &live_ids, &peer_links)?;
        Ok(RoomActionOutcome::Posted { outcome, snapshot })
    });
}

pub(super) fn submit_task(s: &mut State, request: RoomTaskRequest) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.action_job.is_pending() {
        return;
    }
    let live_ids = s.seen_live.clone();
    let peer_links = peer_links_from_state(s);
    s.rooms.action_job.request((), move |()| {
        room_store::update_task(&store, request)?;
        let snapshot = load_snapshot_for(&store, &live_ids, &peer_links)?;
        Ok(RoomActionOutcome::TaskUpdated { snapshot })
    });
}

fn elapsed_seconds(started_at: &str, post_at: &str, now_ms: i64) -> Option<i64> {
    let iso = if started_at.is_empty() {
        post_at
    } else {
        started_at
    };
    let dt = DateTime::parse_from_rfc3339(iso).ok()?;
    Some(((now_ms - dt.timestamp_millis()) / 1000).max(0))
}

fn roster_member_name(roster: &[Teammate], id: &str) -> String {
    roster
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.name.clone())
        .unwrap_or_else(|| "Former teammate".to_owned())
}

fn roster_model_line(tm: Option<&Teammate>, tr: Option<&RoomTranscriptView>) -> String {
    let runtime = tr
        .filter(|t| !t.runtime.is_empty())
        .map(|t| t.runtime.as_str())
        .or_else(|| tm.and_then(|m| m.runtime.as_deref()))
        .unwrap_or("");
    let model = tr
        .filter(|t| !t.model.is_empty())
        .map(|t| t.model.as_str())
        .or_else(|| tm.and_then(|m| m.model.as_deref()))
        .unwrap_or("default");
    if runtime.is_empty() {
        model.to_owned()
    } else {
        format!("{runtime}/{model}")
    }
}

fn on_room_draft_edit(s: &mut State, room_members: &[MentionMember]) {
    s.rooms.at_dismissed = None;
    let caret = s.rooms.draft.text.len();
    if let Some((member, m)) =
        mention_completed(room_members, &s.rooms.ask_to, &s.rooms.draft.text, caret)
    {
        let (next, _) = without_mention(&s.rooms.draft.text, &m);
        if !s.rooms.ask_to.contains(&member.teammate_id) {
            s.rooms.ask_to.push(member.teammate_id.clone());
        }
        s.rooms.draft.replace_text(&next);
    }
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    match &s.rooms.active {
        RoomView::Room(id) => {
            if let Some(room) = s.rooms.rooms.iter().find(|r| &r.room_id == id) {
                view_room(s, room, p, &l)
            } else {
                view_list(s, p, &l)
            }
        }
        RoomView::List | RoomView::New | RoomView::None => view_list(s, p, &l),
    }
}

/// The Rooms screen's line beside its title (RoomScreen.tsx:689-691): how many rooms, then what a room is.
pub fn rooms_meta(count: usize) -> String {
    let how_many = if count == 0 { "none yet".to_owned() } else { format!("{count} room{}", if count == 1 { "" } else { "s" }) };
    format!("{how_many} · one post, every teammate answers")
}

/// The Rooms screen's reading column (shell.css:26105-26113 `max-width: 620px; margin: auto`).
pub const ROOMS_COLUMN: f32 = 620.0;

/// The words over the New room card (RoomScreen.tsx:740-743).
pub const ROOM_ABOUT: &str = "Name it and pick who is in it. A post goes to everyone in the room at once, each on their own AI agent and model; their answers land here, and each one opens the conversation it came from.";
/// Under the card while there are no rooms yet (RoomScreen.tsx:844-846).
pub const NO_ROOMS_YET: &str = "No rooms yet. The first one you make appears in the sidebar under its own name.";
/// In place of the card with nobody to put in a room (RoomScreen.tsx:715).
pub const MAKE_A_TEAMMATE_FIRST: &str = "Make a teammate first; a room is a set of them.";

/// `.lc-screen__header` (shell.css:11538, the title at 20/650 from 26240, the meta at 13 from 26062): 60 high, the
/// title, then its meta beside it, on the chrome ground over a hairline.
fn screen_header(l: &Look, title: &str, meta: String) -> El {
    row()
        .key("rooms-header")
        .w_full()
        .h(60.0)
        .px(24.0)
        .gap(12.0)
        .center_y()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(text(title.to_owned()).key("rooms-title").font(crate::conversation_board::SCREEN_TITLE).color(l.c("text-primary")))
        .child(text(meta).key("rooms-meta").font(crate::conversation_board::SCREEN_META).color(l.c("text-muted")))
}

/// RoomScreen.tsx:684-851: the Rooms screen with no room open. The rooms there are, as cards, under "Your rooms";
/// then "New room", the form itself as one card in three bands (what a room is, what this one will be, the one thing
/// to press). New room in the `+` menu opens this same screen (App.tsx:1014 `openRoomsScreen`).
fn view_list(s: &State, p: &Palette, l: &Look) -> El {
    let now_ms = Utc::now().timestamp_millis();
    let mut root = col().key("rooms-screen").grow(1.0).h_full().fill(p.bg);
    root = root.child(screen_header(l, "Rooms", rooms_meta(s.rooms.rooms.len())));
    // Rooms, centred (shell.css:26105-26118): every section in one 620 column in the middle of the page, 40 above the
    // first, as Apple sets a sheet's form; the scroller keeps its 24 either side (`.lc-screen__scroll`).
    let mut body = col().key("rooms-column").w_full().max_w(ROOMS_COLUMN).self_center().gap(24.0).mt(40.0);
    if !s.rooms.readable {
        body = body.child(text(room_store::UNREADABLE).font(l.ty.body).color(p.amber).wrap());
    }
    if !s.rooms.rooms.is_empty() {
        // `.lc-roomlist`: a grid of cards, each at least 220 wide (shell.css:4063).
        let mut cards = row().key("rooms-list").w_full().gap(6.0).flex_wrap();
        for room in &s.rooms.rooms {
            let rid = room.room_id.clone();
            let meta = room_card_meta(room, &s.teammates, now_ms);
            cards = cards.child(
                col()
                    .key(format!("room-list-card-{}", room.room_id))
                    .min_w(220.0)
                    .grow(1.0)
                    .padding(8.0)
                    .gap(2.0)
                    .radius(l.t.px("radius-card"))
                    .fill(l.c("bg-raised"))
                    .border(1.0, l.c("border-card"))
                    .hover(l.c("hover-surface"))
                    .role("button")
                    .label(room.name.clone())
                    .child(text(room.name.clone()).font(rune::TextStyle { weight: 500.0, ..l.ty.control }).color(l.c("text-name")))
                    .child(text(meta).font(l.ty.mono).color(l.c("text-muted")).truncate())
                    .on_press(move |s: &mut State| open_room(s, rid.clone())),
            );
        }
        body = body.child(col().key("rooms-yours").w_full().gap(4.0).child(label(l, "Your rooms")).child(cards));
    }
    let mut new_room = col().key("rooms-new").w_full().gap(4.0).child(label(l, "New room"));
    if s.teammates.is_empty() {
        new_room = new_room.child(text(MAKE_A_TEAMMATE_FIRST).key("rooms-make-a-teammate").font(l.ty.body).color(l.c("text-secondary")).wrap());
    } else {
        new_room = new_room.child(new_room_card(s, l));
    }
    if s.rooms.rooms.is_empty() && !s.teammates.is_empty() {
        new_room = new_room.child(text(NO_ROOMS_YET).key("rooms-none-yet").font(l.ty.body).color(l.c("text-secondary")).wrap().mt(6.0));
    }
    body = body.child(new_room);
    let page = col().key("rooms-body").w_full().px(24.0).pt(14.0).pb(22.0).child(body);
    root.child(col().grow(1.0).w_full().scroll(ScrollSpec { stick_bottom: false }).child(page))
}

/// `.lc-roomcardform` (shell.css:4139-4227): one raised card, 620 at most, in three bands.
fn new_room_card(s: &State, l: &Look) -> El {
    let picked = s.rooms.create_picks.len();
    let total = s.teammates.len();
    let plural = if total == 1 { "" } else { "s" };
    let blocked = room_blocked_reason(&s.rooms.create_name.text, picked);
    // Band one: what a room is.
    let about = col()
        .key("room-create-about")
        .w_full()
        .px(12.0)
        .py(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-card"))
        .child(text(ROOM_ABOUT).font(l.ty.body).color(l.c("text-muted")).wrap());
    // Band two: the name, and who is in it, as chips that wrap (`.lc-roomform__members`).
    let mut chips = row().key("room-create-members").w_full().gap(4.0).flex_wrap().role("group").label("Teammates in the room");
    for tm in &s.teammates {
        let tid = tm.id.clone();
        let on = s.rooms.create_picks.contains(&tid);
        // `.lc-button` (`.is-active` when picked) holding the face, the name and, when picked, a tick
        // (RoomScreen.tsx:774-797): the face first, at `BOT_SIZE.pickerMark` (20).
        let (border, fill, ink) = if on { ("lime-border", "lime-tint", "lime-text") } else { ("border-control", "bg-control", "text-secondary") };
        let mut chip = row()
            .key(format!("room-create-pick-{}", tm.id))
            .h(30.0)
            .px(12.0)
            .gap(4.0)
            .center_y()
            .radius(l.t.px("radius-control"))
            .fill(l.c(fill))
            .border(1.0, l.c(border))
            .hover(l.c("hover-surface"))
            .focusable(true)
            .role("checkbox")
            .label(tm.name.clone())
            .child(face(
                s.image_cache.as_deref(),
                &tm.id,
                &tm.name,
                s.looks.get(&tm.id),
                20.0,
                s.settings_panel.settings.terminal_faces,
                l,
            ))
            .child(text(tm.name.clone()).font(l.ty.body).color(l.c(ink)));
        if on {
            // A tick as well as the lime: a pick said by colour alone is a guess for a colour-blind reader.
            chip = chip.child(crate::look::controls::glyph(l, &crate::look::icons::CHECK, 13.0, Some(l.c("lime-text"))).key(format!("room-create-tick-{}", tm.id)));
        }
        chips = chips.child(chip.on_press(move |s: &mut State| {
            if let Some(pos) = s.rooms.create_picks.iter().position(|id| id == &tid) {
                s.rooms.create_picks.remove(pos);
            } else {
                s.rooms.create_picks.push(tid.clone());
            }
            s.rooms.create_error = None;
        }));
    }
    let mut fields = col()
        .key("room-create-fields")
        .w_full()
        .padding(12.0)
        .gap(6.0)
        .child(label(l, "Room name"))
        .child(
            text_input(&s.rooms.create_name, type_::BODY)
                .key("room-create-name")
                .single_line()
                .w_full()
                .px(6.0)
                .py(4.0)
                .radius(l.t.px("radius-control"))
                .fill(l.c("bg-field"))
                .border(1.0, l.c("border-control"))
                .color(l.c("text-primary"))
                .placeholder("Release, standup, research…", l.c("text-muted"))
                .on_edit(|s: &mut State| &mut s.rooms.create_name)
                .on_submit(|s: &mut State, _| submit_create(s)),
        )
        .child(label(l, "Who is in it"))
        .child(chips);
    // Said here, while the room is being built: amber when it is the cap, quiet otherwise (RoomScreen.tsx:806-814).
    if let Some(reason) = &blocked {
        let tone = if room_full_note(picked).is_some() { l.c("amber-text") } else { l.c("text-secondary") };
        fields = fields.child(text(reason.clone()).key("room-full-note").font(l.ty.body).color(tone).wrap());
    }
    // Band three: what is about to happen, beside the button that does it, on the lighter ground.
    let mut action = row()
        .key("room-create-action")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(6.0)
        .center_y()
        .fill(l.c("bg-raised-2"))
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card"))
        .child(
            text(format!("{picked} of {total} teammate{plural} · each answers on its own model"))
                .key("room-create-summary")
                .font(l.ty.body)
                .color(l.c("text-muted"))
                .grow(1.0)
                .shrink(),
        )
        .child(
            button(l, "Create room", Tone::Active, blocked.is_some() || s.rooms.action_job.is_pending())
                .key("room-create-submit")
                .on_press(|s: &mut State| submit_create(s)),
        );
    if let Some(err) = &s.rooms.create_error {
        action = action.child(text(err.clone()).font(l.ty.body).color(l.c("red-text")).wrap());
    }
    col()
        .key("room-create-card")
        .w_full()
        .max_w(620.0)
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        .clip_rounded(l.t.px("radius-card"))
        .child(about)
        .child(fields)
        .child(action)
}

/// Pressing the room's name (RoomScreen.tsx:901-909 `setRenaming(true)`): a field in its place, holding the name.
pub(super) fn start_rename(s: &mut State, name: &str) {
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = true;
    s.rooms.rename_had_focus = false;
    s.rooms.rename_draft.replace_text(name);
    s.rooms.rename_draft.focused = true;
}

/// Enter in the field, or leaving it (RoomScreen.tsx:886-897): it closes, and a new name that is not empty and not the
/// same is kept.
pub(super) fn keep_rename(s: &mut State, room_id: &str) {
    if !s.rooms.renaming {
        return;
    }
    let next = s.rooms.rename_draft.text.trim().to_owned();
    s.rooms.renaming = false;
    s.rooms.rename_had_focus = false;
    let current = s.rooms.rooms.iter().find(|r| r.room_id == room_id).map(|r| r.name.clone());
    if !next.is_empty() && current.as_deref() != Some(next.as_str()) {
        submit_rename(s, room_id.to_owned());
    }
}

/// The rename field losing the caret is `onBlur`: the same as Enter. Returns whether it closed.
pub(super) fn rename_left(s: &mut State) -> bool {
    if !s.rooms.renaming {
        return false;
    }
    if s.rooms.rename_draft.focused {
        s.rooms.rename_had_focus = true;
        return false;
    }
    if !s.rooms.rename_had_focus {
        return false;
    }
    let RoomView::Room(id) = s.rooms.active.clone() else { return false };
    keep_rename(s, &id);
    true
}

/// `.lc-button` (shell.css:686-719) holding a 13-point icon and no words: 30 high, 12 across, the control's edge and
/// ground, the hover surface under the pointer; `.is-active` takes the lime edge, tint and ink.
fn icon_button(l: &Look, icon: &'static rune::Icon, on: bool, label: &str, help: &str) -> El {
    let (border, fill, ink) =
        if on { ("lime-border", "lime-tint", "lime-text") } else { ("border-control", "bg-control", "text-secondary") };
    row()
        .h(30.0)
        .px(l.t.px("space-5"))
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c(fill))
        .border(1.0, l.c(border))
        .hover(l.c("hover-surface"))
        .hover_border(l.c("hover-border"))
        .press_scale(0.98)
        .child(crate::look::controls::glyph(l, icon, 13.0, Some(l.c(ink))))
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
        .label(label.to_owned())
        .help(help.to_owned())
}

fn view_room(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    let now_ms = s.rooms.answer_clock_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let rid = room.room_id.clone();

    // `.lc-screen__header` (shell.css:11529-11538): 60 high, 24 across, on the chrome ground over a hairline; in a
    // room its gap is `.lc-room .lc-screen__header` (shell.css:4244), which outranks `.lc-room__header` (:3213).
    let mut header = row()
        .key("room-header")
        .w_full()
        .h(60.0)
        .px(l.t.px("space-7"))
        .gap(l.t.px("space-3"))
        .center_y()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"));

    let member_names: Vec<String> = room
        .teammate_ids
        .iter()
        .map(|id| roster_member_name(&s.teammates, id))
        .collect();
    // RoomScreen.tsx:879-913: the name, which is also where it is changed, and its members on the line under it.
    let name_el = if s.rooms.renaming {
        // `.lc-input.lc-room__rename` (shell.css:10821-10830, :3328-3331): 34 high, 11 across, the card edge on the
        // raised ground, the screen title's size, at most 22ch; Enter or leaving keeps it, Escape drops it.
        let rid_keep = rid.clone();
        let size = l.t.px("text-screen-title");
        text_input(&s.rooms.rename_draft, rune::TextStyle { size, ..l.ty.control })
            .key("room-rename-input")
            .single_line()
            .label("Room name")
            .h(34.0)
            .px(11.0)
            .max_w(22.0 * rune::text::advance("0", rune::TextStyle { size, ..l.ty.control }))
            .radius(l.t.px("radius-button"))
            .fill(l.c("bg-raised"))
            .border(1.0, l.c("border-card"))
            .color(l.c("text-primary"))
            .on_edit(|s: &mut State| &mut s.rooms.rename_draft)
            .on_submit(move |s: &mut State, _| keep_rename(s, &rid_keep))
    } else {
        // `.lc-room__name` (shell.css:3305-3326) takes `font: inherit; color: inherit` after `.lc-workroom__name`, so
        // the name is the body's own face (shell.css:24-28, 13.5 in text-primary); underlined while pointed at.
        let name = room.name.clone();
        let font = type_::BODY_INHERITED;
        let words = if s.rooms.name_hovered {
            rune::rich(name.clone(), vec![rune::Span::new(0, name.len()).underline(l.c("text-primary"))])
        } else {
            text(name.clone())
        };
        let start_name = name.clone();
        words
            .key("room-name")
            .font(font)
            .color(l.c("text-primary"))
            .self_start()
            .truncate()
            .role("button")
            .label(name)
            .help("Rename this room")
            .focusable(true)
            .on_hover_change(|s: &mut State, over, _| s.rooms.name_hovered = over)
            .on_press(move |s: &mut State| start_rename(s, &start_name))
    };
    header = header.child(
        col()
            .key("room-identity")
            .grow(1.0)
            .min_w(0.0)
            .child(name_el)
            .child(
                // `.lc-workroom__role.lc-room__members` (shell.css:3297-3303 after :644): the caption size in the
                // muted ink, one line, in the face around it (no `lc-mono` on it, RoomScreen.tsx:910).
                text(member_names.join(" · "))
                    .key("room-members")
                    .self_start()
                    .font(rune::TextStyle { size: l.t.px("text-mono-caption"), ..type_::BODY_INHERITED })
                    .color(l.c("text-muted"))
                    .truncate(),
            ),
    );
    header = header
        .child(
            // RoomScreen.tsx:919-929: an icon `.lc-button`, lime while on (`.is-active`, shell.css:715-719).
            icon_button(
                l,
                &crate::look::icons::DIFF,
                s.rooms.side_by_side,
                "Answers side by side",
                if s.rooms.side_by_side { "Answers one under another" } else { "Answers side by side, to compare them" },
            )
            .key("room-side-by-side")
            .checked(s.rooms.side_by_side)
            .on_press(|s: &mut State| s.rooms.side_by_side = !s.rooms.side_by_side),
        )
        .child(
            button(l, "Room", Tone::Neutral, false)
                .key("room-menu-btn")
                .on_press(|s: &mut State| {
                    s.rooms.menu_open = !s.rooms.menu_open;
                    s.rooms.confirming_remove = false;
                }),
        );

    let mut root = col()
        .key(format!("room-view-{}", room.room_id))
        .grow(1.0)
        .h_full()
        .fill(p.bg)
        .child(header);

    if s.rooms.menu_open {
        let room_name = room.name.clone();
        let rid_rm = room.room_id.clone();
        let mut menu = row()
            .key("room-menu")
            .w_full()
            .px(20.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .fill(p.raised)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.hairline)
            .child(
                button(l, "Rename room", Tone::Neutral, false)
                    .key("room-rename-open")
                    .on_press(move |s: &mut State| start_rename(s, &room_name)),
            );
        if s.rooms.confirming_remove {
            menu = menu
                .child(
                    button(l, "Remove room permanently", Tone::Danger, false)
                        .key("room-remove-confirm")
                        .on_press(move |s: &mut State| submit_remove(s, rid_rm.clone())),
                )
                .child(
                    button(l, "Keep room", Tone::Neutral, false)
                        .on_press(|s: &mut State| s.rooms.confirming_remove = false),
                );
        } else {
            menu = menu.child(
                button(l, "Remove room", Tone::Neutral, false)
                    .key("room-remove-btn")
                    .on_press(|s: &mut State| s.rooms.confirming_remove = true),
            );
        }
        root = root.child(menu);
    }

    if !s.rooms.readable {
        root = root.child(
            row()
                .w_full()
                .px(20.0)
                .py(8.0)
                .fill(p.amber.alpha(0.16))
                .child(text(room_store::UNREADABLE).font(l.ty.label).color(p.amber).wrap()),
        );
    }

    // `.lc-screen__scroll.lc-room__thread` (shell.css:11666-11671, :4252-4256): 14 above, 24 across, 22 below, the
    // posts 16 apart.
    let mut feed = col()
        .key("room-feed")
        .w_full()
        .gap(l.t.px("space-6"))
        .pt(14.0)
        .px(l.t.px("space-7"))
        .pb(22.0);

    if room.posts.is_empty() {
        // RoomScreen.tsx:975-977, `.lc-settings__note` (shell.css:12872-12876): a plain line, 13 in text-secondary.
        feed = feed.child(
            text("Nothing posted yet. Whatever you write below goes to everyone in the room, or type @ to ask one teammate.")
                .key("room-empty-posts")
                .font(l.ty.body)
                .color(l.c("text-secondary"))
                .wrap(),
        );
    } else {
        for post in &room.posts {
            feed = feed.child(view_post(s, room, post, now_ms, p, l));
        }
    }
    // The board comes after the posts (RoomScreen.tsx:1346, `<section className="lc-board">` under the posts' map).
    feed = feed.child(view_task_board(s, room, p, l));

    root = root.child(
        col()
            .key("room-thread-scroll")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(ScrollSpec { stick_bottom: true })
            .child(feed),
    );

    if let Some(notice) = &s.rooms.notice {
        root = root.child(
            row()
                .key("room-notice")
                .w_full()
                .px(20.0)
                .py(8.0)
                .fill(p.amber.alpha(0.14))
                .child(text(notice.clone()).font(l.ty.label).color(p.amber).wrap()),
        );
    }
    if let Some(err) = &s.rooms.error {
        root = root.child(
            row()
                .key("room-error")
                .w_full()
                .px(20.0)
                .py(8.0)
                .fill(p.red.alpha(0.14))
                .child(text(err.clone()).font(l.ty.label).color(p.red).wrap()),
        );
    }

    root.child(view_composer(s, room, p, l))
}

fn view_task_board(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    let done_count = room.tasks.iter().filter(|t| t.state == "done").count();
    let count_label = format!("{done_count} of {} done", room.tasks.len());
    let mut board = col()
        .key("room-tasks")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.raised)
        .border(1.0, p.hairline)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(label(l, "TASKS"))
                .child(text(count_label).font(l.ty.label).color(p.muted).grow(1.0))
                .child(
                    button(l, "Add a task", Tone::Neutral, false)
                        .key("room-task-add-open")
                        .on_press(|s: &mut State| {
                            s.rooms.adding_task = !s.rooms.adding_task;
                            s.rooms.new_task_draft.replace_text("");
                        }),
                ),
        );

    if s.rooms.adding_task {
        let rid = room.room_id.clone();
        let rid_submit = room.room_id.clone();
        board = board.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text_input(&s.rooms.new_task_draft, type_::BODY)
                        .key("room-task-add-input")
                        .single_line()
                        .grow(1.0)
                        .padding(6.0)
                        .radius(6.0)
                        .fill(p.field)
                        .border(1.0, p.hairline)
                        .color(p.text)
                        .placeholder("What needs doing?", p.muted)
                        .on_edit(|s: &mut State| &mut s.rooms.new_task_draft)
                        .on_submit(move |s: &mut State, _| {
                            let text = s.rooms.new_task_draft.text.trim().to_owned();
                            if !text.is_empty() {
                                submit_task(
                                    s,
                                    RoomTaskRequest::Add {
                                        room_id: rid.clone(),
                                        text,
                                        owner_id: None,
                                    },
                                );
                            }
                        }),
                )
                .child(
                    button(l, "Add", Tone::Active, false)
                        .key("room-task-add-submit")
                        .on_press(move |s: &mut State| {
                            let text = s.rooms.new_task_draft.text.trim().to_owned();
                            if !text.is_empty() {
                                submit_task(
                                    s,
                                    RoomTaskRequest::Add {
                                        room_id: rid_submit.clone(),
                                        text,
                                        owner_id: None,
                                    },
                                );
                            }
                        }),
                ),
        );
    }

    for task in &room.tasks {
        board = board.child(view_task_row(s, room, task, p, l));
    }
    board
}

fn view_task_row(
    s: &State,
    room: &PublicRoom,
    task: &RoomTask,
    p: &Palette,
    l: &Look,
) -> El {
    let tid = task.task_id.clone();
    let tid_menu = task.task_id.clone();
    let menu_open = s.rooms.open_task_menu.as_deref() == Some(tid.as_str());
    let assigning = s.rooms.assigning_task.as_deref() == Some(tid.as_str());
    let (marker_glyph, marker_color, state_label) = match task.state.as_str() {
        "done" => ("✓", p.green, "done"),
        "in-hand" => ("●", p.amber, "in hand"),
        _ => ("○", p.muted, "open"),
    };
    let owner_text = task
        .owner_id
        .as_deref()
        .map(|id| roster_member_name(&s.teammates, id))
        .unwrap_or_else(|| "unassigned".to_owned());

    let mut step = col().key(format!("room-task-{}", task.task_id)).w_full().gap(4.0);
    step = step.child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .py(4.0)
            .child(
                text(marker_glyph)
                    .key(format!("room-task-marker-{}", task.task_id))
                    .font(l.ty.label)
                    .color(marker_color)
                    .label(state_label),
            )
            .child(
                text(task.text.clone())
                    .font(l.ty.body)
                    .color(if task.state == "done" { p.muted } else { p.text })
                    .grow(1.0)
                    .wrap(),
            )
            .child(text(owner_text).font(l.ty.label).color(p.muted))
            .child(
                row()
                    .key(format!("room-task-actions-{}", task.task_id))
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .border(1.0, p.hairline)
                    .hover(l.c("hover-surface"))
                    .role("button")
                    .label(format!("Actions for {}", task.text))
                    .child(text("Actions").font(l.ty.label).color(p.secondary))
                    .on_press(move |s: &mut State| {
                        s.rooms.assigning_task = None;
                        s.rooms.open_task_menu = if menu_open {
                            None
                        } else {
                            Some(tid_menu.clone())
                        };
                    }),
            ),
    );

    if menu_open {
        let rid = room.room_id.clone();
        let tid_toggle = task.task_id.clone();
        let tid_assign = task.task_id.clone();
        let tid_rm = task.task_id.clone();
        let is_done = task.state == "done";
        let toggle_label = if is_done { "Reopen" } else { "Mark done" };
        let actions = row()
            .w_full()
            .gap(6.0)
            .pl(20.0)
            .child(
                button(l, "Assign", Tone::Neutral, false)
                    .key(format!("room-task-assign-{}", task.task_id))
                    .on_press(move |s: &mut State| {
                        s.rooms.assigning_task = Some(tid_assign.clone());
                    }),
            )
            .child({
                let rid2 = rid.clone();
                button(l, toggle_label, Tone::Neutral, false)
                    .key(format!("room-task-toggle-{}", task.task_id))
                    .on_press(move |s: &mut State| {
                        let req = if is_done {
                            RoomTaskRequest::Reopen {
                                room_id: rid2.clone(),
                                task_id: tid_toggle.clone(),
                            }
                        } else {
                            RoomTaskRequest::Done {
                                room_id: rid2.clone(),
                                task_id: tid_toggle.clone(),
                            }
                        };
                        submit_task(s, req);
                    })
            })
            .child({
                let rid3 = rid.clone();
                button(l, "Remove", Tone::Danger, false)
                    .key(format!("room-task-remove-{}", task.task_id))
                    .on_press(move |s: &mut State| {
                        submit_task(
                            s,
                            RoomTaskRequest::Remove {
                                room_id: rid3.clone(),
                                task_id: tid_rm.clone(),
                            },
                        );
                    })
            });
        if assigning {
            let mut who_row = row().w_full().gap(6.0).pl(20.0).wrap();
            let rid_un = room.room_id.clone();
            let tid_un = task.task_id.clone();
            who_row = who_row.child(button(l, "Unassigned", Tone::Neutral, false).on_press(
                move |s: &mut State| {
                    submit_task(
                        s,
                        RoomTaskRequest::Assign {
                            room_id: rid_un.clone(),
                            task_id: tid_un.clone(),
                            owner_id: None,
                        },
                    );
                },
            ));
            for member_id in &room.teammate_ids {
                let mid = member_id.clone();
                let rid_m = room.room_id.clone();
                let tid_m = task.task_id.clone();
                let name = roster_member_name(&s.teammates, member_id);
                who_row = who_row.child(button(l, &name, Tone::Neutral, false).on_press(
                    move |s: &mut State| {
                        submit_task(
                            s,
                            RoomTaskRequest::Assign {
                                room_id: rid_m.clone(),
                                task_id: tid_m.clone(),
                                owner_id: Some(mid.clone()),
                            },
                        );
                    },
                ));
            }
            step = step.child(actions).child(who_row);
        } else {
            step = step.child(actions);
        }
    }
    step
}

struct BuiltAnswer<'a> {
    teammate_id: &'a str,
    name: String,
    mission_id: String,
    phase: String,
    text: String,
    note_error: Option<String>,
    model_line: String,
    elapsed_s: Option<i64>,
}

/// `.lc-roompost__you { max-width: 70% }` (shell.css:4278): your post takes at most this share of the thread.
const POST_BUBBLE_MAX: f32 = 0.70;
/// `.lc-posthead { min-height: 38px }` (shell.css:4525): also how far a jump keeps an answer below it
/// (RoomScreen.tsx:520-524, the head's `offsetHeight` as clearance).
const POSTHEAD_MIN_H: f32 = 38.0;
/// `BOT_SIZE.postFace` (botSizes.ts:33): a face in a post's head.
const POST_FACE: f32 = 26.0;
/// `.lc-posthead__pip` (shell.css:4571-4580): 7 across, 1 out past the face's right and bottom edges.
const POST_PIP: f32 = 7.0;

/// One member in a post's head (RoomScreen.tsx:1053-1090): their face as a button that jumps to their answer, dimmed by
/// how far they got, with a pip at its corner saying it (`.lc-posthead__face`, shell.css:4550-4608).
fn posthead_face(s: &State, post: &RoomPost, st: &PostMemberStatus, answered_here: bool, l: &Look) -> El {
    // RoomScreen.tsx:1057-1074: waiting, not asked (no mission, absent or put to someone else), failed, answered
    // (finished), or running.
    let (phase, said) = match st.state {
        MemberPostState::Queued => ("waiting", "waiting"),
        MemberPostState::NotAsked | MemberPostState::Absent => ("not-asked", "not asked"),
        MemberPostState::Failed => ("failed", "failed"),
        MemberPostState::Completed => ("answered", "answered"),
        MemberPostState::Running { .. } => ("running", "running"),
    };
    let key = format!("room-posthead-face-{}-{}", post.post_id, st.teammate_id);
    let hovered = s.rooms.hovered_face.as_deref() == Some(key.as_str());
    // `.lc-posthead__face` .85, 1 under the pointer; `.is-waiting` .45; `.is-not-asked` .3 (shell.css:4558-4604).
    let opacity = match phase {
        "waiting" => 0.45,
        "not-asked" => 0.3,
        _ if hovered => 1.0,
        _ => 0.85,
    };
    let terminal = l.c("bg-terminal");
    let pip = match phase {
        "answered" => Some((l.c("green"), terminal)),
        "running" => Some((l.c("amber"), terminal)),
        "failed" => Some((l.c("red"), terminal)),
        "waiting" => Some((rune::Color::TRANSPARENT, l.c("border-strong"))),
        _ => None,
    };
    let mut button = el()
        .key(key.clone())
        .w(POST_FACE)
        .h(POST_FACE)
        .opacity(opacity)
        .role("button")
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .label(format!("{}, {said}", st.name))
        .help(format!("{} · {said}", st.name))
        .child(face(
            s.image_cache.as_deref(),
            &st.teammate_id,
            &st.name,
            s.looks.get(&st.teammate_id),
            POST_FACE,
            s.settings_panel.settings.terminal_faces,
            l,
        ));
    if let Some((fill, edge)) = pip {
        button = button.child(
            el()
                .key(format!("room-posthead-pip-{}-{}", post.post_id, st.teammate_id))
                .w(POST_PIP)
                .h(POST_PIP)
                .absolute(POST_FACE - POST_PIP + 1.0, POST_FACE - POST_PIP + 1.0)
                .radius(POST_PIP / 2.0)
                .fill(fill)
                .border(1.0, edge)
                .a11y_hidden(),
        );
    }
    let hover_key = key.clone();
    let answer = format!("room-answer-{}-{}", post.post_id, st.teammate_id);
    button
        .on_hover_change(move |s: &mut State, over, _| {
            if over {
                s.rooms.hovered_face = Some(hover_key.clone());
            } else if s.rooms.hovered_face.as_deref() == Some(hover_key.as_str()) {
                s.rooms.hovered_face = None;
            }
        })
        .on_press_tx(move |_s: &mut State, tx| {
            // RoomScreen.tsx:516-525: only an answer drawn as a card has somewhere to land.
            if answered_here {
                tx.scroll_key_to(answer.clone(), POSTHEAD_MIN_H);
            }
        })
}

fn view_post(
    s: &State,
    room: &PublicRoom,
    post: &RoomPost,
    now_ms: i64,
    p: &Palette,
    l: &Look,
) -> El {
    let targeted: Option<HashSet<&str>> = (!post.to.is_empty())
        .then(|| post.to.iter().map(String::as_str).collect());

    let mut statuses: Vec<PostMemberStatus> = Vec::with_capacity(room.teammate_ids.len());
    let mut answers: Vec<BuiltAnswer<'_>> = Vec::new();
    let mut queued_names: Vec<String> = Vec::new();
    let mut absent: Vec<AbsentMember> = Vec::new();
    let mut refused_members: Vec<RefusedMember> = Vec::new();

    for member_id in &room.teammate_ids {
        let name = roster_member_name(&s.teammates, member_id);
        if let Some(reason) = post.refused.get(member_id) {
            refused_members.push(RefusedMember {
                name: name.clone(),
                message: reason.clone(),
            });
        }
        let is_asked = targeted
            .as_ref()
            .is_none_or(|set| set.contains(member_id.as_str()));
        if !is_asked {
            statuses.push(PostMemberStatus {
                teammate_id: member_id.clone(),
                name,
                state: MemberPostState::NotAsked,
            });
            continue;
        }
        if let Some(mission_id) = post.missions.get(member_id) {
            let tr = s.rooms.transcripts.get(mission_id);
            let live = s.seen_live.contains(mission_id)
                || tr.is_none_or(|t| t.phase == "running");
            let phase = if live {
                "running".to_owned()
            } else {
                tr.map(|t| t.phase.clone())
                    .unwrap_or_else(|| "completed".to_owned())
            };
            let text = tr.map(|t| t.answer_text.clone()).unwrap_or_default();
            let tm = s.teammates.iter().find(|t| &t.id == member_id);
            let started_at = tr.map(|t| t.started_at.as_str()).unwrap_or("");
            let elapsed_s = elapsed_seconds(started_at, &post.at, now_ms);
            statuses.push(PostMemberStatus {
                teammate_id: member_id.clone(),
                name: name.clone(),
                state: if phase == "running" {
                    MemberPostState::Running {
                        replied: !text.is_empty(),
                    }
                } else if phase == "failed" {
                    MemberPostState::Failed
                } else {
                    MemberPostState::Completed
                },
            });
            answers.push(BuiltAnswer {
                teammate_id: member_id,
                name,
                mission_id: mission_id.clone(),
                phase,
                text,
                note_error: tr.and_then(|t| t.note_error.clone()),
                model_line: roster_model_line(tm, tr),
                elapsed_s,
            });
        } else if post.queued.contains(member_id) {
            queued_names.push(name.clone());
            statuses.push(PostMemberStatus {
                teammate_id: member_id.clone(),
                name,
                state: MemberPostState::Queued,
            });
        } else {
            let reason = post.refused.get(member_id).cloned();
            absent.push(AbsentMember {
                name: name.clone(),
                reason,
            });
            statuses.push(PostMemberStatus {
                teammate_id: member_id.clone(),
                name,
                state: MemberPostState::Absent,
            });
        }
    }

    // RoomScreen.tsx:1004-1014: "To <names> · " when the person named someone, then the clock.
    let mut meta = String::new();
    if !post.to.is_empty() {
        let to_names: Vec<String> = post
            .to
            .iter()
            .map(|id| roster_member_name(&s.teammates, id))
            .collect();
        meta.push_str(&format!("To {} · ", names_said(&to_names)));
    }
    if let Some(clock) = format_exchange_time(&post.at) {
        meta.push_str(&clock);
    }

    // `.lc-roompost__you` (shell.css:4276-4287): your post, a bubble at the right at most 70% wide, 6 by 8 inside,
    // the card's corners on the person's bubble ground; its line under the words (`.lc-roompost__at`, :4289-4293)
    // at the mono caption size, muted, at the bubble's right.
    let bubble = col()
        .key(format!("room-post-you-{}", post.post_id))
        .gap(l.t.px("space-1"))
        .py(l.t.px("space-3"))
        .px(l.t.px("space-4"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-bubble-user"))
        .child(
            text(post.text.clone())
                .key(format!("room-post-text-{}", post.post_id))
                .font(type_::BODY_INHERITED)
                .color(l.c("text-primary"))
                .wrap(),
        )
        .child(
            text(meta)
                .key(format!("room-post-time-{}", post.post_id))
                .font(l.ty.mono)
                .color(l.c("text-muted"))
                .self_end(),
        );
    let you = row()
        .w_full()
        .justify_end()
        .child(row().w_frac(POST_BUBBLE_MAX).justify_end().child(bubble));

    // `.lc-posthead` (shell.css:4518-4531): one sticky strip per post, at least 38 high, 6 across, the card's corners on
    // the terminal ground, its headline at the left and the members' faces at the right; flush with the top of the
    // room once stuck (`.lc-room__thread .lc-posthead { top: -14px }`, :4266, against the scroller's 14 above).
    let mut index = row().key(format!("room-posthead-index-{}", post.post_id)).gap(l.t.px("space-1")).center_y();
    for st in &statuses {
        index = index.child(posthead_face(s, post, st, answers.iter().any(|a| a.teammate_id == st.teammate_id), l));
    }
    let head = row()
        .key(format!("room-posthead-{}", post.post_id))
        .w_full()
        .min_h(POSTHEAD_MIN_H)
        .mt(l.t.px("space-2"))
        .px(l.t.px("space-3"))
        .gap(l.t.px("space-4"))
        .center_y()
        .justify_between()
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-terminal"))
        .sticky_top(0.0)
        .child(
            // `.lc-posthead__counts` (shell.css:4533-4540): the headline, mono caption in text-secondary, one line.
            text(post_headline(&statuses))
                .key(format!("room-posthead-counts-{}", post.post_id))
                .font(l.ty.mono)
                .color(l.c("text-secondary"))
                .truncate()
                .shrink(),
        )
        .child(index);

    // `.lc-roompost` (shell.css:4270-4274): your post, its head, and what came back, 6 apart.
    let mut post_el = col()
        .key(format!("room-post-{}", post.post_id))
        .w_full()
        .gap(l.t.px("space-3"))
        .child(you)
        .child(head);

    if let Some((exchange, cost_text)) = room_exchange_for(s, room, post) {
        post_el = post_el.child(view_exchange(s, post, &exchange, cost_text.as_deref(), p, l));
    } else if !answers.is_empty() {
        let completed_count = answers.iter().filter(|a| a.phase == "completed").count();
        let is_list = answers.len() > ANSWERS_BEFORE_A_LIST;
        let is_columns = !is_list && s.rooms.side_by_side && answers.len() > 1;

        let mut cards_container = if is_columns {
            // `.lc-roompost__answers.is-columns` (shell.css:4335-4340) keeps the answers' 8 apart (:4309-4313).
            row()
                .key(format!("room-post-answers-columns-{}", post.post_id))
                .w_full()
                .gap(l.t.px("space-4"))
                .scroll(ScrollSpec { stick_bottom: false })
        } else {
            col()
                .key(format!("room-post-answers-{}", post.post_id))
                .w_full()
                .gap(8.0)
        };

        for ans in &answers {
            let mut card = view_answer_card(s, post, ans, completed_count, is_columns, p, l);
            if is_columns {
                card = card.min_w(SIDE_BY_SIDE_COL_MIN_W).grow(1.0);
            }
            cards_container = cards_container.child(card);
        }
        post_el = post_el.child(cards_container);
    }

    if !queued_names.is_empty() {
        post_el = post_el.child(
            row()
                .key(format!("room-post-waiting-{}", post.post_id))
                .w_full()
                .gap(8.0)
                .px(10.0)
                .py(6.0)
                .radius(6.0)
                .fill(p.bg)
                .child(
                    text(format!(
                        "Waiting for a slot ({}) · {}",
                        queued_names.len(),
                        waiting_line(&queued_names)
                    ))
                    .font(l.ty.label)
                    .color(p.muted)
                    .wrap(),
                ),
        );
    }

    if let Some(line) = absent_line(&absent) {
        post_el = post_el.child(
            text(line)
                .key(format!("room-post-absent-{}", post.post_id))
                .font(l.ty.label)
                .color(p.muted)
                .wrap(),
        );
    }

    if let Some(notice) = refusal_notice(&refused_members) {
        post_el = post_el.child(
            text(notice)
                .key(format!("room-post-refused-{}", post.post_id))
                .font(l.ty.label)
                .color(p.amber)
                .wrap(),
        );
    }

    post_el
}

fn exchange_missions_from_state(s: &State, post: &RoomPost) -> Vec<ExchangeMission> {
    let live_set: HashSet<&str> = s.seen_live.iter().map(String::as_str).collect();
    let owner_name = |tid: Option<&str>| -> Option<String> {
        let tid = tid?;
        s.teammates.iter().find(|t| t.id == tid).map(|t| t.name.clone())
    };
    let mut missions: Vec<ExchangeMission> = s
        .ledger_summaries
        .values()
        .map(|sum| {
            let links = sum
                .peer_links
                .iter()
                .map(|l| ExchangePeerMessage {
                    message_id: l.message_id.clone(),
                })
                .collect();
            let live = live_set.contains(sum.mission_id.as_str()) || sum.running;
            let owner_id = s.mission_owners.get(&sum.mission_id).cloned();
            ExchangeMission {
                mission_id: sum.mission_id.clone(),
                runtime: sum.runtime.clone(),
                model: sum.model.clone(),
                cost: sum.cost.clone(),
                peer_messages: links,
                started_by_hop: sum.started_by_hop,
                teammate_name: owner_name(owner_id.as_deref()),
                teammate_id: owner_id,
                live,
                run_id: live.then(|| sum.mission_id.clone()),
            }
        })
        .collect();
    for (tid, mid) in &post.missions {
        if s.ledger_summaries.contains_key(mid) {
            continue;
        }
        let tr = s.rooms.transcripts.get(mid);
        let live = live_set.contains(mid.as_str()) || tr.is_some_and(|t| t.phase == "running");
        missions.push(ExchangeMission {
            mission_id: mid.clone(),
            runtime: tr.map(|t| t.runtime.clone()).unwrap_or_default(),
            model: tr.map(|t| t.model.clone()).unwrap_or_default(),
            cost: None,
            peer_messages: Vec::new(),
            started_by_hop: None,
            teammate_name: owner_name(Some(tid.as_str())),
            teammate_id: Some(tid.clone()),
            live,
            run_id: live.then(|| mid.clone()),
        });
    }
    missions
}

/// Compute a post's ordered exchange and formatted cost line, or `None` when the post keeps its card grid
/// (`App.tsx` `roomExchangeFor` + `roomExchangeCostText`).
fn room_exchange_for(
    s: &State,
    room: &PublicRoom,
    post: &RoomPost,
) -> Option<(RoomExchange, Option<String>)> {
    let roots: Vec<&str> = post.missions.values().map(String::as_str).collect();
    let exchange_missions = exchange_missions_from_state(s, post);
    let starting: Vec<StartingReply> = s
        .relay_live
        .starting
        .iter()
        .map(|st| StartingReply {
            teammate_id: st.teammate_id.clone(),
            answering: st.answering.clone(),
        })
        .collect();
    let (reached, hops, cost_text) = if let Some(whole) = exchange_across(&roots, &exchange_missions) {
        let cost = locust_core::benchmark::cost_line(whole.cost.as_ref());
        (whole.mission_ids, whole.hops, cost)
    } else if starting
        .iter()
        .any(|st| post.missions.values().any(|mid| mid == &st.answering))
    {
        (post.missions.values().cloned().collect(), 0, None)
    } else {
        return None;
    };

    let later_post_at = room
        .posts
        .iter()
        .filter(|entry| entry.at.as_str() > post.at.as_str())
        .map(|entry| entry.at.as_str())
        .min();

    let post_for = PostForExchange {
        post_id: post.post_id.clone(),
        at: post.at.clone(),
        missions: post.missions.clone(),
        waiting: post.queued.clone(),
    };
    let missions_info: HashMap<String, ExchangeMissionInfo> = reached
        .iter()
        .filter_map(|mid| {
            let teammate_id = s.mission_owners.get(mid)?.clone();
            Some((
                mid.clone(),
                ExchangeMissionInfo {
                    mission_id: mid.clone(),
                    teammate_id,
                },
            ))
        })
        .collect();

    let input = SequenceInput {
        post: &post_for,
        missions: &missions_info,
        reached: &reached,
        text_of: Box::new(|mid| {
            s.rooms
                .transcripts
                .get(mid)
                .map(|t| t.answer_text.trim())
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        }),
        started_at_of: Box::new(|mid| {
            s.rooms
                .transcripts
                .get(mid)
                .map(|t| t.started_at.as_str())
                .filter(|at| !at.is_empty())
                .or_else(|| {
                    s.ledger_summaries
                        .get(mid)
                        .map(|m| m.created_at.as_str())
                        .filter(|at| !at.is_empty())
                })
                .map(str::to_owned)
        }),
        finished_of: Box::new(|mid| {
            let is_live = s.seen_live.iter().any(|id| id == mid)
                || s.rooms
                    .transcripts
                    .get(mid)
                    .is_some_and(|t| t.phase == "running")
                || s.ledger_summaries.get(mid).is_some_and(|m| m.running);
            !is_live
        }),
        name_of: Box::new(|tid| {
            s.teammates
                .iter()
                .find(|t| t.id == tid)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| tid.to_owned())
        }),
        later_post_at,
        hops,
        cap: s.relay_hop_cap as usize,
        starting: &starting,
        live_of: Box::new(|mid| s.rooms.transcripts.get(mid).and_then(|t| t.live.clone())),
    };

    let exchange = room_exchange::sequence_of_post(&input)?;
    Some((exchange, cost_text))
}

fn format_exchange_time(iso: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|dt| locust_core::time_marker::clock(&dt.with_timezone(&chrono::Local), false))
}

fn live_turn_words(live: Option<&LiveTurn>) -> String {
    let Some(live) = live else {
        return locust_core::thread_view::sweep_text("starting");
    };
    let base = match (live.action.as_deref().filter(|a| !a.is_empty()), live.register.as_str()) {
        (Some(action), _) => action.to_owned(),
        (None, "connector") => match live.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(label) => format!("Using a connector \u{b7} {label}"),
            None => locust_core::thread_view::sweep_text("using a connector"),
        },
        (None, "tool") => match live.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(label) => format!("Using a tool \u{b7} {label}"),
            None => locust_core::thread_view::sweep_text("using a tool"),
        },
        (None, register) => {
            let word = live
                .label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(register);
            locust_core::thread_view::sweep_text(word)
        }
    };
    match live.detail.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(detail) => format!("{base} \u{b7} {detail}"),
        None => base,
    }
}

/// Render a room post's ordered exchange sequence and its foot (`RoomScreen.tsx` `.lc-roomsaid`).
fn view_exchange(
    s: &State,
    post: &RoomPost,
    exchange: &RoomExchange,
    cost_text: Option<&str>,
    p: &Palette,
    l: &Look,
) -> El {
    let mut list = col()
        .key(format!("room-exchange-{}", post.post_id))
        .w_full()
        .gap(10.0);

    let gutter_w = 28.0;

    for item in &exchange.items {
        let face_el = |teammate_id: &str, name: &str, key: &str| {
            row()
                .key(format!("room-exchange-face-{}-{key}", post.post_id))
                .w(gutter_w)
                .label(name.to_owned())
                .help(name.to_owned())
                .child(face(
                    s.image_cache.as_deref(),
                    teammate_id,
                    name,
                    s.looks.get(teammate_id),
                    gutter_w,
                    s.settings_panel.settings.terminal_faces,
                    l,
                ))
        };

        match item {
            RoomExchangeItem::Said {
                key,
                teammate_id,
                name,
                text: said_text,
                at,
                mission_id,
                show_time,
                starts_speaker,
            } => {
                let gutter = if *starts_speaker {
                    face_el(teammate_id, name, key)
                } else {
                    el().w(gutter_w)
                };
                let mut body = col().grow(1.0).min_w(0.0).gap(4.0);
                if *starts_speaker
                    && *show_time
                    && let Some(formatted) = at.as_deref().and_then(format_exchange_time)
                {
                    body = body.child(
                        text(formatted)
                            .key(format!("room-exchange-time-{}-{mission_id}", post.post_id))
                            .font(l.ty.mono)
                            .color(l.c("text-muted")),
                    );
                }
                body = body.child(
                    Markdown::new(said_text)
                        .selectable(true)
                        .render(&markdown_style(p))
                        .w_full(),
                );
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(10.0)
                        .child(gutter)
                        .child(body),
                );
            }
            RoomExchangeItem::Replying {
                key,
                teammate_id,
                name,
                live,
                ..
            } => {
                let words = live_turn_words(live.as_ref());
                let live_el = crate::working_shimmer::live_word(
                    &words,
                    s.frame_clock,
                    p.muted,
                    l.c("text-name"),
                    s.reduced_motion.get(),
                )
                .key(format!("room-exchange-live-{}-{key}", post.post_id))
                .shrink()
                .truncate();
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .child(face_el(teammate_id, name, key))
                        .child(col().grow(1.0).min_w(0.0).child(live_el)),
                );
            }
            RoomExchangeItem::Silent {
                key,
                teammate_id,
                name,
                ..
            } => {
                let msg = format!(
                    "{name}\u{2019}s turn ended without a reply \u{2014} the runtime finished and wrote nothing back. Nothing was changed."
                );
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(10.0)
                        .child(face_el(teammate_id, name, key))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .pl(8.0)
                                .border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-card"))
                                .child(text(msg).font(l.ty.body).color(l.c("text-muted")).wrap()),
                        ),
                );
            }
            RoomExchangeItem::Waiting {
                key,
                teammate_id,
                name,
            } => {
                let msg = format!("{name} is finishing another mission. Their reply is queued.");
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(10.0)
                        .child(face_el(teammate_id, name, key))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .pl(8.0)
                                .border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-card"))
                                .child(text(msg).font(l.ty.body).color(l.c("text-muted")).wrap()),
                        ),
                );
            }
        }
    }

    list = list.child(
        col()
            .w_full()
            .pt(8.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            .child(
                text(room_exchange::foot_line(&exchange.foot, cost_text))
                    .key(format!("room-exchange-foot-{}", post.post_id))
                    .font(l.ty.mono)
                    .color(l.c("text-muted"))
                    .wrap(),
            ),
    );

    list
}

/// `BOT_SIZE.roomAnswer` (botSizes.ts:31): the face an answer leads with.
const ROOM_ANSWER_FACE: f32 = 30.0;

/// `.lc-ghostbutton` (shell.css:11272-11288): 32 high, 15 across, the strong edge, secondary words at 14; under the
/// pointer the strong hover surface and the hover edge.
fn answer_button(l: &Look, word: &str) -> El {
    crate::look::controls::ghost_button(l, word).hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border"))
}

fn view_answer_card(
    s: &State,
    post: &RoomPost,
    ans: &BuiltAnswer<'_>,
    completed_count: usize,
    columns: bool,
    p: &Palette,
    l: &Look,
) -> El {
    let tid_reply = ans.teammate_id.to_owned();
    let name_build = ans.name.clone();
    let tid_merge = ans.teammate_id.to_owned();
    let mid_open = ans.mission_id.clone();

    let (phase_label, phase_color) = if ans.phase == "running" {
        let word = if ans.text.is_empty() { "asked" } else { "running" };
        let quiet = ans.text.is_empty() && ans.elapsed_s.is_some_and(|secs| secs >= NO_WORD_BACK_SECS);
        let mut label = ans.elapsed_s.map_or_else(|| word.to_owned(), |secs| format!("{word} · {secs}s"));
        if quiet {
            label.push_str(" · no word back yet");
        }
        (label, if quiet { p.amber } else { p.muted })
    } else if ans.phase == "failed" {
        ("failed".to_owned(), p.red)
    } else {
        ("completed".to_owned(), p.muted)
    };

    // `.lc-roomanswer__acts` (shell.css:4676-4689): one group taking the line's free space, 4 apart, the buttons at its
    // end; in columns it takes a line of its own (`.is-columns .lc-roomanswer__acts`, :4691-4694).
    let mut acts = row()
        .key(format!("room-answer-acts-{}-{}", post.post_id, ans.teammate_id))
        .gap(l.t.px("space-2"))
        .flex_wrap()
        .justify_end()
        .center_y();
    acts = if columns { acts.w_full() } else { acts.grow(1.0) };
    acts = acts.child(
        answer_button(l, "Reply")
            .key(format!("room-answer-reply-{}-{}", post.post_id, ans.teammate_id))
            .label(format!("Reply to {}", ans.name))
            .help(format!("Put your next post to {} only", ans.name))
            .on_press(move |s: &mut State| {
                // RoomScreen.tsx:579-582 `replyTo`: the next post to them only, the caret in the box.
                s.rooms.ask_to = vec![tid_reply.clone()];
                s.rooms.draft.focused = true;
            }),
    );
    if ans.phase == "completed" {
        acts = acts.child(
            answer_button(l, "Build on")
                .key(format!(
                    "room-answer-build-{}-{}",
                    post.post_id, ans.teammate_id
                ))
                .help(format!("Your next post, to everyone, building on {}\u{2019}s answer", ans.name))
                .on_press(move |s: &mut State| {
                    let (to, next) = build_on_draft(&name_build);
                    s.rooms.ask_to = to;
                    s.rooms.draft.replace_text(&next);
                    // RoomScreen.tsx:592-596 `buildOn`: the caret in the box.
                    s.rooms.draft.focused = true;
                }),
        );
        if completed_count >= 2 {
            acts = acts.child(
                answer_button(l, "Merge")
                    .key(format!(
                        "room-answer-merge-{}-{}",
                        post.post_id, ans.teammate_id
                    ))
                    .help(format!("Your next post, to {} only: merge the answers into one", ans.name))
                    .on_press(move |s: &mut State| {
                        let (to, next) = merge_by_draft(&tid_merge);
                        s.rooms.ask_to = to;
                        s.rooms.draft.replace_text(&next);
                        // RoomScreen.tsx:597-601 `mergeBy`: the caret in the box.
                        s.rooms.draft.focused = true;
                    }),
            );
        }
    }
    acts = acts.child(
        answer_button(l, "Open")
            .key(format!("room-answer-open-{}-{}", post.post_id, ans.teammate_id))
            .on_press_tx(move |s: &mut State, tx| {
                close(s);
                crate::peer_thread::open_mission_by_id(s, mid_open.clone(), tx);
            }),
    );

    // `.lc-roomanswer` (shell.css:4465-4471): a column with only a hairline down its left, 6 in from it, 4 between its
    // parts; no box. `.lc-roomanswer__who` (:4655-4660): the face (its title the name, so no name beside it,
    // RoomScreen.tsx:1236-1247), the route, a dot and the state, at the mono caption size in the muted ink (:4668).
    let mut card = col()
        .key(format!("room-answer-{}-{}", post.post_id, ans.teammate_id))
        .w_full()
        .gap(l.t.px("space-2"))
        .pl(l.t.px("space-3"))
        .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline"))
        .child(
            row()
                .key(format!("room-answer-who-{}-{}", post.post_id, ans.teammate_id))
                .w_full()
                .gap(l.t.px("space-2"))
                .flex_wrap()
                .center_y()
                // A ticking state ("asked · 12s") moves what follows it in place, as the page's flex line does,
                // with no motion of its own.
                .instant_changes()
                .child(
                    el().key(format!("room-answer-face-{}-{}", post.post_id, ans.teammate_id)).help(ans.name.clone()).child(face(
                        s.image_cache.as_deref(),
                        ans.teammate_id,
                        &ans.name,
                        s.looks.get(ans.teammate_id),
                        ROOM_ANSWER_FACE,
                        s.settings_panel.settings.terminal_faces,
                        l,
                    )),
                )
                .child(
                    text(ans.model_line.clone())
                        .key(format!("room-answer-route-{}-{}", post.post_id, ans.teammate_id))
                        .font(l.ty.mono)
                        .color(l.c("text-muted")),
                )
                .child(text("·").font(l.ty.mono).color(l.c("text-muted")).a11y_hidden())
                .child(
                    text(phase_label)
                        .key(format!("room-answer-phase-{}-{}", post.post_id, ans.teammate_id))
                        .font(l.ty.mono)
                        .color(phase_color),
                )
                .child(acts),
        );

    if !ans.text.is_empty() {
        // Whole answer, never clamped or folded.
        card = card.child(
            Markdown::new(&ans.text)
                .selectable(true)
                .render(&markdown_style(p))
                .w_full(),
        );
    } else if let Some(err) = &ans.note_error {
        card = card.child(text(err.clone()).font(l.ty.label).color(p.red).wrap());
    }
    card
}

fn view_composer(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    let room_members: Vec<MentionMember> = room
        .teammate_ids
        .iter()
        .filter_map(|id| {
            s.teammates.iter().find(|t| &t.id == id).map(|t| MentionMember {
                teammate_id: t.id.clone(),
                name: t.name.clone(),
            })
        })
        .collect();

    let ask_names: Vec<String> = s
        .rooms
        .ask_to
        .iter()
        .map(|id| roster_member_name(&s.teammates, id))
        .collect();

    // RoomScreen.tsx:1642: `Post to <room>…`, or `Ask <names>…` (the room is in its name for a screen reader, :1643).
    let placeholder = if s.rooms.ask_to.is_empty() {
        format!("Post to {}…", room.name)
    } else {
        format!("Ask {}…", names_said(&ask_names))
    };

    let mention = mention_at(&s.rooms.draft.text, s.rooms.draft.text.len()).filter(|m| {
        s.rooms.at_dismissed.as_deref() != Some(&format!("{}@{}", m.start, m.query))
    });
    let choices = mention
        .as_ref()
        .map(|m| mention_choices(&room_members, &s.rooms.ask_to, &m.query))
        .unwrap_or_default();

    let mut box_col = col()
        .key("room-composer-box")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(8.0)
        .fill(p.bg)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.hairline);

    if let Some(m) = &mention
        && !choices.is_empty()
    {
        let mut popup = col()
            .key("room-mention-popup")
            .w_full()
            .padding(6.0)
            .gap(4.0)
            .radius(8.0)
            .fill(p.raised)
            .border(1.0, p.hairline);
        for choice in choices {
            let cid = choice.teammate_id.clone();
            let cname = choice.name.clone();
            let m_clone = m.clone();
            popup = popup.child(
                row()
                    .key(format!("room-mention-choice-{cid}"))
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(6.0)
                    .hover(l.c("hover-surface"))
                    .role("button")
                    .child(face(
                        s.image_cache.as_deref(),
                        &cid,
                        &cname,
                        s.looks.get(&cid),
                        20.0,
                        s.settings_panel.settings.terminal_faces,
                        l,
                    ))
                    .child(text(cname).font(l.ty.body).color(p.text))
                    .on_press(move |s: &mut State| {
                        let (next, _) = without_mention(&s.rooms.draft.text, &m_clone);
                        if !s.rooms.ask_to.contains(&cid) {
                            s.rooms.ask_to.push(cid.clone());
                        }
                        s.rooms.draft.replace_text(&next);
                        s.rooms.at_dismissed = None;
                    }),
            );
        }
        box_col = box_col.child(popup);
    }

    if !s.rooms.ask_to.is_empty() {
        // RoomScreen.tsx:1608-1632: "Asking <names> only", a tile per teammate that stops asking them.
        let mut strip = row()
            .key("room-ask-to")
            .w_full()
            .gap(6.0)
            .center_y()
            .label(format!("Asking {} only", names_said(&ask_names)))
            .child(text("To").font(l.ty.label).color(p.muted));
        let only_one = s.rooms.ask_to.len() == 1;
        for tid in &s.rooms.ask_to {
            let rm_id = tid.clone();
            let tname = roster_member_name(&s.teammates, tid);
            let help = if only_one {
                format!("Only {tname} is asked. Remove to ask everyone in {}.", room.name)
            } else {
                format!("Remove {tname}")
            };
            strip = strip.child(
                chip(l, &format!("{tname} ×"), true)
                    .key(format!("room-ask-chip-{tid}"))
                    .label(format!("Stop asking {tname}"))
                    .help(help)
                    .on_press(move |s: &mut State| {
                        s.rooms.ask_to.retain(|id| id != &rm_id);
                    }),
            );
        }
        box_col = box_col.child(strip);
    }

    // RoomScreen.tsx:1652-1655: the send's name, and its hover with the key for a new line.
    let send_said = if s.rooms.ask_to.is_empty() { format!("Post to {}", room.name) } else { format!("Ask {}", names_said(&ask_names)) };
    let members_for_edit = room_members.clone();
    let can_post = !s.rooms.draft.text.trim().is_empty() && !s.rooms.action_job.is_pending();
    let input_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .padding(8.0)
        .radius(10.0)
        .fill(p.field)
        .border(1.0, p.hairline)
        .child(
            text_input(&s.rooms.draft, type_::BODY)
                .key("room-composer")
                .label(if s.rooms.ask_to.is_empty() { format!("Post to {}", room.name) } else { format!("Ask {} in {}", names_said(&ask_names), room.name) })
                .placeholder(placeholder, p.muted)
                .color(p.text)
                .grow(1.0)
                .on_edit(move |s: &mut State| {
                    on_room_draft_edit(s, &members_for_edit);
                    &mut s.rooms.draft
                })
                .on_submit(|s: &mut State, _| submit_post(s)),
        )
        .child(
            button(l, "Post", Tone::Active, !can_post)
                .key("room-send")
                .label(send_said.clone())
                .help(format!("{send_said} \u{2014} Shift+Enter for a new line"))
                .on_press(|s: &mut State| submit_post(s)),
        );

    box_col = box_col.child(input_row);
    if s.rooms.posting {
        // RoomScreen.tsx:1670-1674: while a post is in flight, the composer's note says so (`.lc-settings__note`).
        box_col = box_col.child(text("Posting\u{2026}").key("room-posting").font(l.ty.body).color(l.c("text-secondary")));
    }
    box_col
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::collections::BTreeMap;

    /// answer-state.test.ts: two seconds of silence is normal and forty-five alarming (measured), so twenty is past
    /// normal and short of the bad case.
    // case: comes from measured numbers, not a round one that felt right
    #[test]
    fn the_quiet_threshold_comes_from_measured_numbers() {
        assert!(NO_WORD_BACK_SECS > 2 && NO_WORD_BACK_SECS < 45);
        assert_eq!(NO_WORD_BACK_SECS, 20);
    }

    const SOURCE: &str = include_str!("room_screen.rs");
    const SIDEBAR_SOURCE: &str = include_str!("sidebar.rs");
    const CONTEXT_MENU_SOURCE: &str = include_str!("context_menu.rs");

    fn tm(id: &str, name: &str) -> Teammate {
        Teammate {
            id: id.into(),
            name: name.into(),
            role: "Code & Migrations".into(),
            runtime: Some("opencode".into()),
            model: Some("free".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        }
    }

    fn tr(text: &str, phase: &str) -> RoomTranscriptView {
        RoomTranscriptView {
            phase: phase.into(),
            answer_text: text.into(),
            note_error: None,
            started_at: "2026-09-26T05:00:00.000Z".into(),
            runtime: "opencode".into(),
            model: "free".into(),
            live: None,
        }
    }

    fn render_room_texts(
        room: PublicRoom,
        roster: Vec<Teammate>,
        transcripts: HashMap<String, RoomTranscriptView>,
        side_by_side: bool,
    ) -> Runtime<State> {
        let mut s = State::default();
        s.teammates = roster;
        s.rooms.active = RoomView::Room(room.room_id.clone());
        s.rooms.rooms = vec![room];
        s.rooms.transcripts = transcripts;
        s.rooms.side_by_side = side_by_side;
        let mut rt = Runtime::new(
            s,
            |s, _| view(s, &Palette::new(true)),
            (1100.0, 820.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt
    }

    fn code_without_comments(src: &str) -> String {
        let end = src.find("#[cfg(test)]").unwrap_or(src.len());
        src[..end]
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // --- room-answer-is-whole.test.ts (3) ---
    #[test]
    fn answer_has_no_fold_clamp_or_newline_splitting() {
        let code = code_without_comments(SOURCE);
        assert!(!code.contains("line_clamp"));
        assert!(!code.contains("max_h"));
        assert!(!code.contains("Show the rest"));
        assert!(!code.contains("is_folded"));
        assert!(!code.contains(".split('\\n')"));
        assert!(!code.contains(".lines()"));
    }

    // --- room-answers-side-by-side.test.ts (4) ---
    #[test]
    fn answers_side_by_side_lay_out_in_a_horizontal_scrolling_row_with_wide_columns() {
        let r = PublicRoom {
            room_id: "room_pair".into(),
            name: "pair".into(),
            teammate_ids: vec!["tm_wren".into(), "tm_pip".into()],
            created_at: "2026-09-27T05:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "post_1".into(),
                text: "A fruit each.".into(),
                at: "2026-09-27T05:01:00.000Z".into(),
                missions: BTreeMap::from([
                    ("tm_wren".into(), "m1".into()),
                    ("tm_pip".into(), "m2".into()),
                ]),
                queued: Vec::new(),
                refused: BTreeMap::new(),
                to: Vec::new(),
            }],
            tasks: Vec::new(),
        };
        let transcripts = HashMap::from([
            ("m1".into(), tr("apple", "completed")),
            ("m2".into(), tr("pear", "completed")),
        ]);
        let rt_stacked = render_room_texts(
            r.clone(),
            vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
            transcripts.clone(),
            false,
        );
        let stacked_wren = rt_stacked.presented("room-answer-post_1-tm_wren").unwrap().0;
        let stacked_pip = rt_stacked.presented("room-answer-post_1-tm_pip").unwrap().0;
        assert!(stacked_pip[1] > stacked_wren[1]);

        let rt_cols = render_room_texts(
            r,
            vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
            transcripts,
            true,
        );
        assert!(rt_cols.presented("room-post-answers-columns-post_1").is_some());
        let cols_wren = rt_cols.presented("room-answer-post_1-tm_wren").unwrap().0;
        let cols_pip = rt_cols.presented("room-answer-post_1-tm_pip").unwrap().0;
        assert_eq!(cols_wren[1], cols_pip[1]);
        assert!(cols_wren[2] >= SIDE_BY_SIDE_COL_MIN_W);
        assert!(cols_pip[2] >= SIDE_BY_SIDE_COL_MIN_W);
    }

    // --- rooms-are-reachable.test.ts (2) ---
    #[test]
    fn sidebar_rooms_section_is_present_and_never_gated_behind_nonempty_rooms() {
        // The wide sidebar is flat (a room is a row among the conversations), so New room is in its `+` menu, as
        // Electron's is: the sidebar opens that menu, and the menu offers New room among the items it always has,
        // not behind any condition (and nothing gates it on already having a room).
        let code = code_without_comments(SIDEBAR_SOURCE);
        assert!(code.contains("crate::context_menu::toggle_add_menu(s, \"sidebar-add-button\""));
        assert!(!code.contains("!s.rooms.rooms.is_empty() &&"));
        let menu = code_without_comments(CONTEXT_MENU_SOURCE);
        let add = &menu[menu.find("fn toggle_add_menu").expect("the + menu")..];
        let always = &add[add.find("let mut items = vec![").expect("the items it always has")..];
        let always = &always[..always.find("];").expect("the end of those items")];
        assert!(always.contains("Item::new(\"New room\""), "{always}");
        assert!(!add[..add.find("s.row_menu = Some(").unwrap_or(add.len())].contains("rooms.is_empty()"));
    }

    // --- a-room-post-can-ask-one-teammate.test.ts (5) ---
    #[test]
    fn at_mentions_find_offer_strip_autocomplete_and_format_names() {
        let members = vec![
            MentionMember { teammate_id: "tm_wren".into(), name: "Wren".into() },
            MentionMember { teammate_id: "tm_pip".into(), name: "Pip".into() },
            MentionMember { teammate_id: "tm_pippa".into(), name: "Pippa".into() },
        ];
        assert_eq!(mention_at("@", 1), Some(MentionMatch { start: 0, query: "".into() }));
        assert_eq!(mention_at("@Wr", 3), Some(MentionMatch { start: 0, query: "Wr".into() }));
        assert_eq!(mention_at("hi @P", 5), Some(MentionMatch { start: 3, query: "P".into() }));
        assert_eq!(mention_at("mail pip@example.com", 20), None);
        assert_eq!(mention_at("@Wren ", 6), None);
        assert_eq!(mention_at("@Wren and more", 14), None);

        let all_names: Vec<&str> = mention_choices(&members, &[], "").iter().map(|m| m.name.as_str()).collect();
        assert_eq!(all_names, vec!["Wren", "Pip", "Pippa"]);
        let pi: Vec<&str> = mention_choices(&members, &["tm_pip".into()], "pi").iter().map(|m| m.name.as_str()).collect();
        assert_eq!(pi, vec!["Pippa"]);

        assert_eq!(without_mention("@Wr", &MentionMatch { start: 0, query: "Wr".into() }), ("".into(), 0));
        assert_eq!(without_mention("@Wren tell me", &MentionMatch { start: 0, query: "Wren".into() }), ("tell me".into(), 0));
        assert_eq!(without_mention("so @Pi what now", &MentionMatch { start: 3, query: "Pi".into() }), ("so what now".into(), 3));
        assert_eq!(without_mention("ask @Pip", &MentionMatch { start: 4, query: "Pip".into() }), ("ask ".into(), 4));

        assert!(mention_completed(&members, &[], "@pip ", 5).is_some_and(|(m, _)| m.teammate_id == "tm_pip"));
        assert!(mention_completed(&members, &[], "@Pi ", 4).is_none());
        assert!(mention_completed(&members, &["tm_pip".into()], "@Pip ", 5).is_none());

        assert_eq!(names_said(&["Wren".into()]), "Wren");
        assert_eq!(names_said(&["Wren".into(), "Pip".into()]), "Wren and Pip");
        assert_eq!(names_said(&["Wren".into(), "Pip".into(), "Pippa".into()]), "Wren, Pip and Pippa");
    }

    // --- a-room-names-who-it-asked.test.tsx (5) ---
    #[test]
    fn targeted_post_draws_answers_reply_to_time_not_asked_faces_and_no_absent_report_for_untargeted() {
        let roster = vec![
            tm("tm_wren", "Wren"),
            tm("tm_pip", "Pip"),
            tm("tm_booty", "Booty"),
        ];
        let room = PublicRoom {
            room_id: "room_pair".into(),
            name: "pair".into(),
            teammate_ids: vec!["tm_wren".into(), "tm_pip".into(), "tm_booty".into()],
            created_at: "2026-09-26T05:00:00.000Z".into(),
            posts: vec![
                RoomPost {
                    post_id: "post_all".into(),
                    text: "Everyone, a word.".into(),
                    at: "2026-09-26T05:01:00.000Z".into(),
                    missions: BTreeMap::from([("tm_wren".into(), "m1".into()), ("tm_pip".into(), "m2".into())]),
                    queued: Vec::new(),
                    refused: BTreeMap::new(),
                    to: Vec::new(),
                },
                RoomPost {
                    post_id: "post_wren".into(),
                    text: "Wren, say more.".into(),
                    at: "2026-09-26T05:02:00.000Z".into(),
                    missions: BTreeMap::from([("tm_wren".into(), "m3".into())]),
                    queued: Vec::new(),
                    refused: BTreeMap::new(),
                    to: vec!["tm_wren".into()],
                },
            ],
            tasks: Vec::new(),
        };
        let transcripts = HashMap::from([
            ("m1".into(), tr("DONE", "completed")),
            ("m2".into(), tr("DONE", "completed")),
            ("m3".into(), tr("DONE", "completed")),
        ]);
        let rt = render_room_texts(room, roster, transcripts, false);
        let els = rt.elements();
        let reply_wren = els.iter().filter(|e| e.label.as_deref() == Some("Reply to Wren")).count();
        let reply_pip = els.iter().filter(|e| e.label.as_deref() == Some("Reply to Pip")).count();
        assert_eq!(reply_wren, 2);
        assert_eq!(reply_pip, 1);

        let all_texts: Vec<&str> = els.iter().filter_map(|e| e.text.as_deref()).collect();
        assert!(all_texts.iter().any(|t| t.contains("To Wren · ")));
        assert_eq!(all_texts.iter().filter(|t| t.contains("Booty was not asked")).count(), 1);
        assert!(!all_texts.iter().any(|t| t.contains("Pip and Booty were not asked")));
        assert!(els.iter().any(|e| e.label.as_deref() == Some("Pip, not asked")));
        assert!(rt.presented("room-ask-to").is_none());
    }

    // --- room-absent-is-a-line.test.tsx (20 checks grouped cleanly) ---
    #[test]
    fn absent_line_refusals_grid_switch_whole_answers_and_task_board() {
        let cap = "Up to 8 missions can run at once. Wait for one to finish or stop it first.";
        assert_eq!(
            absent_line(&[AbsentMember { name: "Otto".into(), reason: Some(cap.into()) }]).as_deref(),
            Some("Otto was not asked — up to 8 missions can run at once. Wait for one to finish or stop it first.")
        );
        assert_eq!(
            absent_line(&[
                AbsentMember { name: "Pike".into(), reason: Some("Up to 8 missions can run at once.".into()) },
                AbsentMember { name: "Dell".into(), reason: Some("Up to 8 missions can run at once.".into()) },
                AbsentMember { name: "Ember".into(), reason: Some("Up to 8 missions can run at once.".into()) },
            ]).as_deref(),
            Some("Pike, Dell and Ember were not asked — up to 8 missions can run at once.")
        );
        assert_eq!(
            absent_line(&[
                AbsentMember { name: "Otto".into(), reason: Some("Up to 8 missions can run at once.".into()) },
                AbsentMember { name: "Pike".into(), reason: None },
            ]).as_deref(),
            Some("Otto was not asked — up to 8 missions can run at once. Pike was not asked.")
        );
        assert_eq!(absent_line(&[]), None);

        assert_eq!(
            refusal_notice(&[
                RefusedMember { name: "Otto".into(), message: cap.into() },
                RefusedMember { name: "Pike".into(), message: cap.into() },
            ]).as_deref(),
            Some(format!("Otto, Pike: {cap}").as_str())
        );
        assert_eq!(
            refusal_notice(&[
                RefusedMember { name: "Otto".into(), message: "Up to 8 missions can run at once.".into() },
                RefusedMember { name: "Pike".into(), message: "No longer on the roster.".into() },
            ]).as_deref(),
            Some("Otto: Up to 8 missions can run at once. · Pike: No longer on the roster.")
        );
        assert_eq!(refusal_notice(&[]), None);

        let names = ["Wren", "Booty", "Gem", "Fen", "Otto", "Pike", "Dell", "Ember"];
        let roster: Vec<Teammate> = names
            .iter()
            .enumerate()
            .map(|(i, n)| tm(&format!("tm_{i}"), n))
            .collect();
        let missions: BTreeMap<String, String> = (0..4)
            .map(|i| (format!("tm_{i}"), format!("m_{i}")))
            .collect();
        let transcripts: HashMap<String, RoomTranscriptView> = (0..4)
            .map(|i| (format!("m_{i}"), tr("ALMANAC", "completed")))
            .collect();
        let partial_room = PublicRoom {
            room_id: "room_standup".into(),
            name: "Standup".into(),
            teammate_ids: roster.iter().map(|t| t.id.clone()).collect(),
            created_at: "2026-09-05T05:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "post_1".into(),
                text: "Say your word".into(),
                at: "2026-09-05T05:00:00.000Z".into(),
                missions,
                queued: Vec::new(),
                refused: BTreeMap::new(),
                to: Vec::new(),
            }],
            tasks: vec![
                RoomTask {
                    task_id: "t1".into(),
                    text: "Map v2 to v3 payloads".into(),
                    owner_id: None,
                    state: "done".into(),
                    mission_id: None,
                    handed_by: None,
                    handed_without_note: false,
                    at: "2026-09-05T05:00:00.000Z".into(),
                },
                RoomTask {
                    task_id: "t2".into(),
                    text: "Check migration".into(),
                    owner_id: None,
                    state: "in-hand".into(),
                    mission_id: None,
                    handed_by: None,
                    handed_without_note: false,
                    at: "2026-09-05T05:00:00.000Z".into(),
                },
            ],
        };
        let rt = render_room_texts(partial_room, roster, transcripts, false);
        let els = rt.elements();
        assert_eq!((4..8).filter(|i| rt.presented(&format!("room-answer-post_1-tm_{i}")).is_some()).count(), 0);
        assert_eq!((0..4).filter(|i| rt.presented(&format!("room-answer-post_1-tm_{i}")).is_some()).count(), 4);
        assert!(els.iter().filter_map(|e| e.text.as_deref()).any(|t| t.contains("Otto, Pike, Dell and Ember were not asked.")));
        assert!(els.iter().filter_map(|e| e.text.as_deref()).any(|t| t == "1 of 2 done"));
        assert!(els.iter().any(|e| e.label.as_deref() == Some("in hand")));
        assert!(els.iter().any(|e| e.label.as_deref() == Some("Actions for Map v2 to v3 payloads")));
        assert!(!els.iter().filter_map(|e| e.text.as_deref()).any(|t| matches!(t, "Assign" | "Remove" | "Reopen")));
    }

    // --- room-card-names-who.test.tsx (3) ---
    #[test]
    fn room_card_meta_names_members_counts_posts_and_dates() {
        let roster = vec![
            tm("a", "Atlas"),
            tm("q", "Quill"),
            tm("w", "Wren"),
            tm("m", "Marlow"),
        ];
        let now = DateTime::parse_from_rfc3339("2026-09-27T12:00:00.000Z")
            .unwrap()
            .timestamp_millis();
        let one_post = PublicRoom {
            room_id: "r1".into(),
            name: "r1".into(),
            teammate_ids: vec!["a".into(), "q".into()],
            created_at: "2026-09-26T12:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "p1".into(),
                text: "hi".into(),
                at: "2026-09-27T11:58:00.000Z".into(),
                missions: BTreeMap::new(),
                queued: Vec::new(),
                refused: BTreeMap::new(),
                to: Vec::new(),
            }],
            tasks: Vec::new(),
        };
        assert_eq!(room_card_meta(&one_post, &roster, now), "Atlas · Quill · 1 post · 2m");

        let empty_room = PublicRoom {
            room_id: "r2".into(),
            name: "r2".into(),
            teammate_ids: vec!["a".into()],
            created_at: "2026-09-27T09:00:00.000Z".into(),
            posts: Vec::new(),
            tasks: Vec::new(),
        };
        assert_eq!(room_card_meta(&empty_room, &roster, now), "Atlas · nothing posted yet · 3h");

        let four_room = PublicRoom {
            room_id: "r3".into(),
            name: "r3".into(),
            teammate_ids: vec!["a".into(), "q".into(), "w".into(), "m".into()],
            created_at: "2026-09-27T11:00:00.000Z".into(),
            posts: Vec::new(),
            tasks: Vec::new(),
        };
        assert_eq!(room_card_meta(&four_room, &roster, now), "Atlas · Quill +2 · nothing posted yet · 1h");
    }

    // --- room-round-two.test.tsx (7) ---
    #[test]
    fn round_two_offers_build_on_and_merge_without_auto_sending() {
        let room = PublicRoom {
            room_id: "room_pair".into(),
            name: "pair".into(),
            teammate_ids: vec!["tm_wren".into(), "tm_pip".into()],
            created_at: "2026-09-27T05:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "post_1".into(),
                text: "A fruit each.".into(),
                at: "2026-09-27T05:01:00.000Z".into(),
                missions: BTreeMap::from([("tm_wren".into(), "m1".into()), ("tm_pip".into(), "m2".into())]),
                queued: Vec::new(),
                refused: BTreeMap::new(),
                to: Vec::new(),
            }],
            tasks: Vec::new(),
        };
        let rt_done = render_room_texts(
            room.clone(),
            vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
            HashMap::from([("m1".into(), tr("apple", "completed")), ("m2".into(), tr("pear", "completed"))]),
            false,
        );
        let texts_done: Vec<String> = rt_done.elements().into_iter().filter_map(|e| e.text).collect();
        assert_eq!(texts_done.iter().filter(|t| t.as_str() == "Build on").count(), 2);
        assert_eq!(texts_done.iter().filter(|t| t.as_str() == "Merge").count(), 2);
        assert!(rt_done.elements().iter().any(|e| e.label.as_deref() == Some("Answers side by side")));

        let rt_running = render_room_texts(
            room,
            vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
            HashMap::from([("m1".into(), tr("apple", "completed")), ("m2".into(), tr("", "running"))]),
            false,
        );
        let els_run = rt_running.elements();
        assert_eq!(els_run.iter().filter(|e| e.text.as_deref() == Some("Build on")).count(), 1);
        assert_eq!(els_run.iter().filter(|e| e.text.as_deref() == Some("Merge")).count(), 0);

        let (to_b, draft_b) = build_on_draft("Wren");
        assert!(to_b.is_empty());
        assert_eq!(draft_b, "Build on Wren\u{2019}s answer above: ");
        let (to_m, draft_m) = merge_by_draft("tm_wren");
        assert_eq!(to_m, vec!["tm_wren".to_owned()]);
        assert!(draft_m.contains("keep what they agree on, say plainly where they differ, and name whose each part was."));
    }

    // --- room-too-big-to-make.test.tsx (4) ---
    #[test]
    fn room_full_note_warns_above_max_and_stays_quiet_at_or_under() {
        assert_eq!(
            room_full_note(MAX_ROOM_TEAMMATES + 1).as_deref(),
            Some("A room holds 8 teammates. Untick 1 to make this one.")
        );
        assert!(room_full_note(MAX_ROOM_TEAMMATES + 3).unwrap().contains("Untick 3"));
        assert_eq!(room_full_note(MAX_ROOM_TEAMMATES), None);
        assert_eq!(room_full_note(1), None);
        assert_eq!(room_full_note(0), None);
    }
}

#[cfg(test)]
#[path = "room_blocked_tests.rs"]
mod room_blocked_tests;

#[cfg(test)]
#[path = "post_headline_tests.rs"]
mod post_headline_tests;

#[cfg(test)]
#[path = "room_toast_tests.rs"]
mod room_toast_tests;

#[cfg(test)]
#[path = "rooms_index_tests.rs"]
mod rooms_index_tests;

#[cfg(test)]
#[path = "room_quiet_tests.rs"]
mod room_quiet_tests;

#[cfg(test)]
#[path = "room_answer_clock_wake_tests.rs"]
mod room_answer_clock_wake_tests;

#[cfg(test)]
#[path = "room_exchange_tests.rs"]
mod room_exchange_tests;

#[cfg(test)]
#[path = "room_starting_exchange_tests.rs"]
mod room_starting_exchange_tests;

#[cfg(test)]
#[path = "room_relayed_transcript_tests.rs"]
mod room_relayed_transcript_tests;

#[cfg(test)]
#[path = "room_screen_ported_tests.rs"]
mod room_screen_ported_tests;

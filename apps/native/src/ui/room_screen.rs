//! Rooms UI (`RoomScreen.tsx` & `roomMentions.ts`): create/rename/remove a room,
//! post to everyone or `@` targeted teammates, view whole answers stacked or side
//! by side with waiting/absent lines, Reply/Build on/Merge/Open actions, and the
//! shared task board.

use super::*;
use crate::look::controls::{Look, Tone, button, chip, label};
use crate::look::faces::worn_face;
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
use locust_core::rooms::{self, RoomPostOutcome};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Past this many rendered answers under one post, switch from grid/cards to a compact list.
pub const ANSWERS_BEFORE_A_LIST: usize = 6;
/// Wait this long without visible output before adding "· no word back yet" on a live ask.
const NO_WORD_BACK_SECS: i64 = 20;
/// Width floor per answer column when side-by-side mode is enabled.
pub const SIDE_BY_SIDE_COL_MIN_W: f32 = 320.0;
const NOBODY_NAMED_LEFT: &str = "The teammate this was for is no longer in this room, so nothing was posted. Press again to ask everyone.";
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

/// The room's already-read, single mission record. Its ordering is prepared
/// on the existing room reader, not rebuilt on every window look.
#[derive(Clone,Debug)]
pub(super) struct RoomAnswerRecord {
    pub(super) meta:Option<ledger::Metadata>,
    pub(super) items:std::sync::Arc<[Item]>,
    pub(super) pieces:Vec<locust_core::steps_fold::Piece>,
    pub(super) running:bool,
}
impl RoomAnswerRecord {
    fn new(meta:Option<ledger::Metadata>,items:Vec<Item>,running:bool)->Self {
        let pieces=locust_core::steps_fold::thread_pieces(&items,running);
        Self{meta,items:items.into(),pieces,running}
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct RoomsSnapshot {
    pub rooms: Vec<PublicRoom>,
    pub readable: bool,
    pub transcripts: HashMap<String, RoomTranscriptView>,
    pub(super) records:HashMap<String,RoomAnswerRecord>,
    // A lost live-list receipt cannot replace an already shown answer.
    pub(super) checked_live: bool,
    pub(super) read_order:Option<u64>,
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
        /// The room and the words of a task this added: only that field is emptied when it lands.
        added: Option<(String, String)>,
        snapshot: RoomsSnapshot,
    },
}

/// What was left in a room's box when another room was opened.
#[derive(Default)]
struct RoomDraft {
    words: String,
    ask_to: Vec<String>,
    /// A task half written, while its field was open.
    task: Option<String>,
}

#[derive(Default)]
pub(super) struct RoomsState {
    pub active: RoomView,
    pub rooms: Vec<PublicRoom>,
    pub readable: bool,
    pub transcripts: HashMap<String, RoomTranscriptView>,
    pub(super) records:HashMap<String,RoomAnswerRecord>,
    pub load_job: Latest<Result<RoomsSnapshot, String>>,
    /// A post on its way: seconds, while every member is asked.
    pub action_job: Latest<Result<RoomActionOutcome, String>>,
    /// Everything else done to a room. Its own job, so a rename or a task ticked while a post goes out is not dropped
    /// (Electron holds only the post box meanwhile, RoomScreen.tsx:1648).
    pub change_job: Latest<Result<RoomActionOutcome, String>>,
    pub last_refresh: Option<Instant>,
    // One window's room readers (load, post and change) read rooms.json one
    // at a time, after any action's own write, and are numbered as they read:
    // the one with the higher number never read an older file.
    read_order:std::sync::Arc<std::sync::Mutex<u64>>,
    last_room_read:Option<u64>,
    /// The engine did not say what runs: an answer that is "unknown" for that alone is asked about again.
    owner_unread: bool,
    /// How many times in a row it did not say: each asks later than the last.
    owner_refusals: u32,
    answer_clock_ms: Option<i64>,
    /// The second the running answer clocks have a wake for (`working_shimmer::next_grid_wake`).
    answer_clock_wake: Option<i64>,
    pub create_name: TextEdit,
    pub create_picks: Vec<String>,
    pub create_error: Option<String>,
    pub draft: TextEdit,
    /// The words a post took from the box, until its answer: a post that never landed puts them back.
    sending: Option<String>,
    /// The room that post left from, and who it named.
    sent_from: Option<(String, Vec<String>)>,
    /// The room the box now belongs to, and what was left in the others' boxes.
    draft_room: Option<String>,
    left: HashMap<String, RoomDraft>,
    /// Task changes pressed while another change was being saved, in the order they were pressed.
    next_tasks: VecDeque<RoomTaskRequest>,
    /// The room whose new name is being saved, so a refusal opens the editor on it again.
    rename_sent: Option<String>,
    pub ask_to: Vec<String>,
    pub at_dismissed: Option<usize>,
    mention_index: usize,
    pub side_by_side: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    /// Why the rooms could not be read, kept apart from `error` so a good read does not wipe what an action said.
    load_error: Option<String>,
    pub menu_open: bool,
    pub confirming_remove: bool,
    pub renaming: bool,
    pub rename_draft: TextEdit,
    pub open_task_menu: Option<String>,
    pub confirming_task_remove: Option<String>,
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
    // RoomScreen.tsx:77–83: count names still on the roster, not former members.
    let names: Vec<&str> = room
        .teammate_ids
        .iter()
        .filter_map(|id| roster.iter().find(|t| &t.id == id).map(|t| t.name.as_str()))
        .collect();
    let who = if names.len() > 3 {
        format!("{} +{}", names[..2].join(" · "), names.len() - 2)
    } else {
        names.join(" · ")
    };
    let count = match room.posts.len() {
        0 => "nothing posted yet".to_owned(),
        1 => "1 post".to_owned(),
        n => format!("{n} posts"),
    };
    let latest_iso = room.posts.last().map(|p| p.at.as_str()).unwrap_or(&room.created_at);
    let age = crate::rail::short_ago(Some(latest_iso), now_ms);
    [Some(who), Some(count), age]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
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
    Unknown,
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
    let unknown: Vec<String> = active.iter().filter(|m|m.state==MemberPostState::Unknown)
        .map(|m|m.name.clone()).collect();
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
    if !unknown.is_empty() {
        let who=if unknown.len()<=2 {names_said(&unknown)} else {unknown.len().to_string()};
        parts.push(format!("{who} unknown"));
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
    s.rooms.confirming_task_remove = None;
}

/// Open the Rooms list view cleanly.
pub(super) fn open_list(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Rooms);
    if s.rooms.active == RoomView::None {
        s.rooms.active = RoomView::List;
    }
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
    refresh(s);
}

/// Open the Create room screen cleanly.
pub(super) fn open_new(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::New;
    s.rooms.create_name.replace_text("");
    s.rooms.create_picks.clear();
    s.rooms.create_error = None;
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
}

/// Each room keeps its own box: the words, who they are for and a half-written task stay in the room they were written
/// in, so none of them can be sent to another one.
fn box_for(s: &mut State, room_id: &str) {
    let r = &mut s.rooms;
    let was = r.draft_room.replace(room_id.to_owned()).or_else(|| match &r.active {
        RoomView::Room(id) => Some(id.clone()),
        _ => None,
    });
    let Some(was) = was.filter(|was| was != room_id) else { return };
    let left = RoomDraft {
        words: r.draft.text.clone(),
        ask_to: std::mem::take(&mut r.ask_to),
        task: r.adding_task.then(|| r.new_task_draft.text.clone()),
    };
    r.left.insert(was, left);
    let next = r.left.remove(room_id).unwrap_or_default();
    r.draft.replace_text(&next.words);
    r.ask_to = next.ask_to;
    r.at_dismissed = None;
    r.mention_index = 0;
    r.adding_task = next.task.is_some();
    r.new_task_draft.replace_text(next.task.as_deref().unwrap_or(""));
}

/// The words of a post that never landed go back to the room it left from, above anything written there since.
fn give_back(r: &mut RoomsState, sent: Option<&(String, Vec<String>)>, words: &str) {
    let elsewhere = sent.filter(|sent| r.draft_room.as_ref().is_some_and(|open| *open != sent.0));
    if let Some((room_id, asked)) = elsewhere {
        let left = r.left.entry(room_id.clone()).or_default();
        left.words = crate::composer::drafts::Drafts::restored_text(words, &left.words);
        ask_these_too(&mut left.ask_to, asked);
        return;
    }
    let both = crate::composer::drafts::Drafts::restored_text(words, &r.draft.text);
    r.draft.replace_text(&both);
    if let Some((_, asked)) = sent { ask_these_too(&mut r.ask_to, asked); }
}

/// The words of two posts are in one box now: whoever either of them asked is asked.
fn ask_these_too(picked: &mut Vec<String>, asked: &[String]) {
    for id in asked {
        if !picked.contains(id) { picked.push(id.clone()); }
    }
}

/// What a post came to, naming its room when that is not the one on screen.
fn in_room(s: &State, room_id: Option<&str>, words: String) -> String {
    let Some(id) = room_id else { return words };
    if matches!(&s.rooms.active, RoomView::Room(open) if open == id) {
        return words;
    }
    match s.rooms.rooms.iter().find(|r| r.room_id == id) {
        Some(room) => format!("In {}: {words}", room.name),
        None => words,
    }
}

/// Open a specific room by ID cleanly.
pub(super) fn open_room(s: &mut State, room_id: String) {
    // Before the page is shown: showing it leaves the room that was open.
    box_for(s, &room_id);
    crate::pages::show(s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room_id);
    s.rooms.menu_open = false;
    s.rooms.confirming_remove = false;
    s.rooms.renaming = false;
    s.rooms.open_task_menu = None;
    s.rooms.confirming_task_remove = None;
    s.rooms.error = None;
    // What one room said is not said in another (App.tsx:9748).
    s.rooms.notice = None;
    refresh(s);
}

/// Handle Escape while a Room screen is active. Returns true if it closed a menu or edit state.
pub(super) fn handle_escape(s: &mut State) -> bool {
    if !crate::pages::is(s, crate::pages::Page::Rooms) {
        return false;
    }
    if s.rooms.open_task_menu.is_some() || s.rooms.confirming_task_remove.is_some() {
        s.rooms.open_task_menu = None;
        s.rooms.confirming_task_remove = None;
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
        s.rooms.new_task_draft.replace_text("");
        s.rooms.adding_task = false;
        return true;
    }
    if let Some(m) = active_room_mention(&s.rooms) {
        s.rooms.at_dismissed = Some(m.start);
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

// Existing fixtures name exact live missions explicitly; the real window uses
// snapshot_reader and the current checked engine, never stop aliases.
#[cfg(test)]
pub(super) fn load_snapshot_for(
    store: &locust_core::store::Store,
    live_ids: &[String],
    peer_links: &[(String, Vec<String>)],
) -> Result<RoomsSnapshot, String> {
    load_snapshot_checked_for(store,peer_links,None,||Ok(live_ids.to_vec()))
}

/// Load rooms and their reachable records on the existing room worker.
fn load_snapshot_checked_for(
    store: &locust_core::store::Store,
    peer_links: &[(String, Vec<String>)],
    order:Option<&std::sync::Mutex<u64>>,
    checked: impl FnOnce()->Result<Vec<String>,String>,
) -> Result<RoomsSnapshot, String> {
    let (listed,read_order)={
        let mut last=order.map(|order|order.lock().unwrap_or_else(|e|e.into_inner()));
        let listed=room_store::list(store);
        (listed,last.as_mut().map(|last|{**last+=1;**last}))
    };
    let (rooms, readable) = match listed {
        Ok(list) => (list, true),
        Err(e) if e == room_store::UNREADABLE => (Vec::new(), false),
        Err(e) => return Err(e),
    };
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
    let mut records=HashMap::new();
    let ledger_dir = store.ledger_dir().ok();
    // rooms.json already names exactly which records to reread. Ask the
    // owner before reading those ledgers, including previously held open
    // headers. That closes the end-during-owner-read race without parsing
    // the whole history twice on each existing clock tick.
    let live=if mission_ids.is_empty(){Ok(Vec::new())}else{checked()};
    let checked_live=live.is_ok();
    let live_set:HashSet<&str>=live.as_ref().ok().into_iter().flatten().map(String::as_str).collect();
    for mid in mission_ids {
        let path=ledger_dir.as_ref().map(|dir|dir.join(format!("{mid}.jsonl")));
        let tr=path.as_ref().map(ledger::read_transcript).unwrap_or_default();
        let (view,record)=room_answer_from_record(&mid,tr,live_set.contains(mid.as_str()),checked_live);
        transcripts.insert(mid.clone(),view);
        records.insert(mid,record);
    }
    Ok(RoomsSnapshot {
        rooms,
        readable,
        transcripts,
        records,
        checked_live,
        read_order,
    })
}

/// `asked`: the engine said what runs, so a sound record with no end is of a turn that was cut off, as its own
/// conversation says; without that answer nobody knows.
fn room_answer_from_record(mid:&str,tr:ledger::Transcript,live:bool,asked:bool)->(RoomTranscriptView,RoomAnswerRecord){
    // The file name is not proof that the record belongs to this answer.
    // Even a complete foreign ledger supplies neither its words nor its end.
    if tr.metadata.as_ref().is_none_or(|m|m.mission_id!=mid){
        return (RoomTranscriptView{phase:if live{"running"}else{"unknown"}.into(),..Default::default()},
            RoomAnswerRecord::new(None,Vec::new(),live));
    }
    let valid=tr.error.is_none()&&tr.issues.is_empty();
    let phase=match valid.then(||tr.recorded_end()).flatten(){
        Some(ledger::RunEnd::Completed)=>"completed",
        Some(ledger::RunEnd::Cancelled)=>"cancelled",
        Some(ledger::RunEnd::Failed{..})=>"failed",
        None if live=>"running",
        None if valid&&asked=>"interrupted",
        None=>"unknown",
    }.to_owned();
    let is_live=phase=="running";
    let answer_text=locust_core::thread_view::said_in_a_room(&tr.items);
    let note_error=if phase=="failed"&&answer_text.is_empty(){
        tr.items.iter().rev().find_map(|item|{
            let Item::Note{level,text}=item else{return None;};
            (level=="error"||level=="warning").then(||text.clone())
        })
    }else{None};
    let (started_at,runtime,model)=tr.metadata.as_ref().map(|m|(m.created_at.clone(),m.runtime.clone(),m.model.clone())).unwrap_or_default();
    let live=is_live.then(||tr.live.map(live_turn_from_line)).flatten();
    // A malformed or foreign header never grants the room a file root.
    let record=RoomAnswerRecord::new(tr.metadata.filter(|_|valid),tr.items,is_live);
    (RoomTranscriptView{phase,answer_text,note_error,started_at,runtime,model,live},record)
}

/// The word for a turn whose record holds no end and that is not running.
fn without_an_end(s:&State,mission_id:&str)->Option<&'static str>{
    match s.rooms.transcripts.get(mission_id).map_or("unknown",|t|t.phase.as_str()){
        "unknown"=>Some("unknown"),
        "interrupted"=>Some("interrupted"),
        _=>None,
    }
}

/// Capture the current window's existing read context, then do all IO and
/// the checked owner call on the same room worker as before.
fn snapshot_reader(s:&State)->impl FnOnce(&locust_core::store::Store)->Result<RoomsSnapshot,String>+Send+'static {
    let peer_links=peer_links_from_state(s);
    let order=s.rooms.read_order.clone();
    #[cfg(test)] let stand_in=s.phone_anywhere_link.room_test_engine();
    move |store|{
        #[cfg(test)] let engine:&dyn locust_core::engine_api::EngineApi=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
        #[cfg(not(test))] let engine=locust_core::engine_api::api();
        load_snapshot_checked_for(store,&peer_links,Some(&order),||engine.running_missions_now())
    }
}

/// Once a second while something runs; an engine that does not say is asked 2, 4, 8 and 16 seconds on, then every 32.
fn ask_again_after(refusals: u32) -> Duration {
    Duration::from_secs(1 << refusals.min(5))
}

/// Trigger a background reload of `rooms.json` and active mission transcripts.
pub(super) fn refresh(s: &mut State) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.load_job.is_pending() {
        return;
    }
    let snapshot=snapshot_reader(s);
    s.rooms.last_refresh = Some(Instant::now());
    s.rooms
        .load_job
        .request((), move |()| snapshot(&store));
}

fn apply_snapshot(s: &mut State, mut snap: RoomsSnapshot) -> bool {
    // A newer room-file receipt can land while the older one is held at
    // the engine. It must never be replaced by that older room list.
    if let Some(order)=snap.read_order {
        if s.rooms.last_room_read.is_some_and(|newer|newer>order){return false;}
        s.rooms.last_room_read=Some(order);
    }
    s.rooms.readable = snap.readable;
    // A refused read says nothing about whether a known room still exists.
    if !snap.readable { return true; }
    s.rooms.owner_unread = !snap.checked_live;
    s.rooms.owner_refusals = if snap.checked_live { 0 } else { s.rooms.owner_refusals.saturating_add(1) };
    // A refused exact owner read cannot turn a held positive answer into
    // absence, nor replace its already shown words. Merge only records the
    // current room snapshot actually names; never resurrect a removed post.
    if !snap.checked_live {
        for (mid,view) in &mut snap.transcripts {
            if let Some(held)=s.rooms.transcripts.remove(mid){
                *view=held;
                if let Some(mut record)=s.rooms.records.remove(mid){
                    // A newly unreadable/foreign header must not keep a file grant.
                    if snap.records.get(mid).and_then(|r|r.meta.as_ref())!=record.meta.as_ref(){record.meta=None;}
                    snap.records.insert(mid.clone(),record);
                }else{snap.records.remove(mid);}
            }
        }
    }else{
        // The fresh owner can settle liveness, not recreate the words of a
        // ledger that has since become unreadable. Keep only previously
        // verified words and items, with the checked phase and no file root.
        for (mid,view) in &mut snap.transcripts {
            if snap.records.get(mid).is_none_or(|r|r.meta.is_none())
                && let Some(held)=s.rooms.transcripts.get(mid).filter(|v|!v.answer_text.is_empty()) {
                view.answer_text=held.answer_text.clone();
                view.started_at=held.started_at.clone();view.runtime=held.runtime.clone();view.model=held.model.clone();
                if let Some(mut record)=s.rooms.records.remove(mid){
                    record.meta=None;record.running=view.phase=="running";
                    record.pieces=locust_core::steps_fold::thread_pieces(&record.items,record.running);
                    snap.records.insert(mid.clone(),record);
                }else{snap.records.remove(mid);}
            }
        }
    }
    s.rooms.rooms = snap.rooms;
    s.rooms.transcripts = snap.transcripts;
    s.rooms.records = snap.records;
    if let RoomView::Room(id) = &s.rooms.active
        && !s.rooms.rooms.iter().any(|r| &r.room_id == id)
    {
        if crate::pages::is(s, crate::pages::Page::Rooms) {
            crate::pages::show(s, crate::pages::Page::Conversation);
        } else {
            s.rooms.active = RoomView::None;
        }
    }
    true
}

/// Room notices from the engine: said on the room screen at once, and gathered per room for the desk (index.ts's
/// notify). A notice with no words only asks the screen to read the rooms again.
pub(super) fn heard_room_notices(s: &mut State, notices: Vec<locust_core::room_tasks::RoomNotice>, now: std::time::Instant) {
    let mut msgs = Vec::new();
    for n in notices.into_iter().filter(|n| !n.message.trim().is_empty()) {
        s.room_toasts.changed(&n.room_id, &n.room_name, &n.message, now);
        // What one room said is not said in another; the desk's toast names its room.
        if matches!(&s.rooms.active, RoomView::Room(id) if *id == n.room_id) {
            msgs.push(n.message);
        }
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

#[cfg(test)]
pub(super) fn poll_room_clock_for_test(s:&mut State,tx:&mut Tx,now_ms:i64){let _=poll_at(s,tx,now_ms);}

fn poll_at(s: &mut State, tx: &mut Tx, now_ms: i64) -> bool {
    let mut changed = false;
    let mut need_refresh = false;

    let notices = locust_core::engine_api::api().presentation_room_notices();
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
                if apply_snapshot(s,snap){s.rooms.load_error=None;}
            }
            Err(e) => s.rooms.load_error = Some(e),
        }
    }

    // Asked before its answer is taken: free here means nothing can land behind the next change's back.
    let change_free = !s.rooms.change_job.is_pending();
    let posted = s.rooms.action_job.take().map(|res| (true, res));
    let done = s.rooms.change_job.take().map(|res| (false, res));
    // Each read the rooms as it ended: with both in at once, or one still out, the screen reads them again.
    need_refresh |= (posted.is_some() && done.is_some()) || (done.is_some() && s.rooms.action_job.is_pending());
    for (is_post, res) in posted.into_iter().chain(done) {
        changed = true;
        match res {
            Ok(RoomActionOutcome::Created { room, snapshot }) => {
                // The result selects the room without taking the current page away from the user, nor a room they have
                // opened since.
                if !matches!(s.rooms.active, RoomView::Room(_)) {
                    box_for(s, &room.room_id);
                    s.rooms.active = RoomView::Room(room.room_id);
                    s.rooms.error = None;
                }
                apply_snapshot(s, snapshot);
                s.rooms.create_error = None;
                s.rooms.create_name.replace_text("");
                s.rooms.create_picks.clear();
            }
            Ok(RoomActionOutcome::Renamed { snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.rename_sent = None;
                s.rooms.renaming = false;
                s.rooms.error = None;
            }
            Ok(RoomActionOutcome::Removed { snapshot }) => {
                // This leaves the room only when it is the one that has gone.
                apply_snapshot(s, snapshot);
                s.rooms.menu_open = false;
                s.rooms.confirming_remove = false;
            }
            Ok(RoomActionOutcome::Posted { outcome, snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.sending = None;
                s.rooms.error = None;
                // The names went with the post when it was sent: any here now are for the next one.
                let from = s.rooms.sent_from.take().map(|(id, _)| id);
                s.rooms.notice = outcome.refusal_message.map(|said| in_room(s, from.as_deref(), said));
            }
            Ok(RoomActionOutcome::TaskUpdated { added, snapshot }) => {
                apply_snapshot(s, snapshot);
                s.rooms.open_task_menu = None;
                s.rooms.confirming_task_remove = None;
                s.rooms.error = None;
                // Only the task that was added leaves its field: another change must not take a half-written one along.
                if let Some((room_id, words)) = added {
                    if s.rooms.draft_room.as_ref().is_none_or(|open| *open == room_id) {
                        if s.rooms.new_task_draft.text.trim() == words {
                            s.rooms.adding_task = false;
                            s.rooms.new_task_draft.replace_text("");
                        }
                    } else if let Some(left) = s.rooms.left.get_mut(&room_id)
                        && left.task.as_deref().map(str::trim) == Some(words.as_str())
                    {
                        left.task = None;
                    }
                }
            }
            Err(mut e) => {
                // The post may already be in the record. Keep the words
                // and the explicit uncertainty, never auto-send them.
                if is_post && e==rooms::POST_UNCONFIRMED {need_refresh=true;}
                if is_post {
                    // Theirs to try again with, in the room they were written in and with what was written there since.
                    let sent = s.rooms.sent_from.take();
                    if let Some(words) = s.rooms.sending.take() {
                        give_back(&mut s.rooms, sent.as_ref(), &words);
                    }
                    e = in_room(s, sent.as_ref().map(|(id, _)| id.as_str()), e);
                } else if let Some(id) = s.rooms.rename_sent.take()
                    && matches!(&s.rooms.active, RoomView::Room(open) if *open == id)
                {
                    // A refused name is still in its editor to be put right.
                    s.rooms.renaming = true;
                }
                if matches!(s.rooms.active, RoomView::New | RoomView::List) {
                    s.rooms.create_error = Some(e);
                } else {
                    s.rooms.error = Some(e);
                }
            }
        }
    }
    if change_free && let Some(next) = s.rooms.next_tasks.pop_front() {
        submit_task(s, next);
    }

    let viewing_live = if crate::pages::is(s, crate::pages::Page::Rooms)
        && let RoomView::Room(id) = &s.rooms.active
    {
        // Not known to be over: running, or not said by an engine that did not answer.
        let open = |mid: &String| s.rooms.transcripts.get(mid)
            .is_none_or(|t| t.phase == "running" || s.rooms.owner_unread && t.phase == "unknown");
        s.rooms.rooms.iter().find(|r| &r.room_id == id).is_some_and(|room| {
            s.relay_live.starting.is_some()
                || room.posts.iter().any(|post| {
                    !post.queued.is_empty()
                        || post.missions.values().any(open)
                        || room_exchange_for(s, room, post).is_some_and(|(ex, _)| {
                            ex.items.iter().any(|item| match item {
                                RoomExchangeItem::Replying { .. } => true,
                                RoomExchangeItem::Said { mission_id, .. }
                                | RoomExchangeItem::Silent { mission_id, .. } => open(mission_id),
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
            .is_none_or(|t| t.elapsed() >= ask_again_after(s.rooms.owner_refusals));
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
    if s.rooms.change_job.is_pending() {
        return;
    }
    let snapshot=snapshot_reader(s);
    s.rooms.change_job.request((), move |()| {
        let room = room_store::create(&store, &name, &picks)?;
        let snapshot = snapshot(&store)?;
        Ok(RoomActionOutcome::Created { room, snapshot })
    });
}

// RoomScreen.tsx:878–909,955–959: the name button and More
// actions both open this same editor for the room still on screen.
fn begin_room_rename(s: &mut State, tx: &mut Tx, room_id: &str) {
    if !matches!(&s.rooms.active, RoomView::Room(id) if id == room_id)
        || s.rooms.change_job.is_pending() { return; }
    let Some(name) = s.rooms.rooms.iter().find(|r| r.room_id == room_id).map(|r| r.name.clone()) else { return };
    s.rooms.menu_open = false;
    s.rooms.renaming = true;
    s.rooms.rename_draft = TextEdit::default().max_utf16(room_store::MAX_ROOM_NAME_LENGTH);
    s.rooms.rename_draft.replace_text(&name);
    s.hover.set("room-name-underline", false);
    tx.focus_key("room-rename-input");
}

// RoomScreen.tsx:886–898: Enter and blur finish the same edit.
// Retire the editor before asking the worker, so blur after Return
// (or a later input from the departing field) cannot submit it again.
// Escape retires it without ever taking this road.
fn finish_room_rename(s: &mut State, room_id: &str) {
    if !s.rooms.renaming || !matches!(&s.rooms.active, RoomView::Room(id) if id == room_id) { return; }
    let Some(room) = s.rooms.rooms.iter().find(|r| r.room_id == room_id) else { return };
    let words = s.rooms.rename_draft.text.trim();
    let changed = !words.is_empty() && words != room.name;
    if changed && s.rooms.change_job.is_pending() { return; }
    s.rooms.renaming = false;
    if changed { submit_rename(s, room_id.to_owned()); }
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
    if s.rooms.change_job.is_pending() {
        return;
    }
    s.rooms.rename_sent = Some(room_id.clone());
    let snapshot=snapshot_reader(s);
    s.rooms.change_job.request((), move |()| {
        room_store::rename(&store, &room_id, &name)?;
        let snapshot = snapshot(&store)?;
        Ok(RoomActionOutcome::Renamed { snapshot })
    });
}

pub(super) fn submit_remove(s: &mut State, room_id: String) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.change_job.is_pending() {
        return;
    }
    let snapshot=snapshot_reader(s);
    s.rooms.change_job.request((), move |()| {
        room_store::remove(&store, &room_id)?;
        let snapshot = snapshot(&store)?;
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
    // Only members still in this room are asked (RoomScreen.tsx:565-568). With nobody named left in it the box still says
    // "Ask ..." and an empty list would ask everyone, so that is said and left to the next press.
    let naming: Vec<String> = match s.rooms.rooms.iter().find(|room| room.room_id == room_id) {
        Some(room) => s.rooms.ask_to.iter().filter(|id| room.teammate_ids.contains(id)).cloned().collect(),
        None => s.rooms.ask_to.clone(),
    };
    if naming.is_empty() && !s.rooms.ask_to.is_empty() {
        s.rooms.ask_to.clear();
        s.rooms.error = Some(NOBODY_NAMED_LEFT.to_owned());
        return;
    }
    let to = (!naming.is_empty()).then_some(naming);
    let snapshot=snapshot_reader(s);
    s.rooms.notice = None;
    s.rooms.error = None;
    // The box empties now, not when every member has been asked: that can be seconds away, and until then the words read
    // as a message that had not gone (RoomScreen.tsx:555-564).
    s.rooms.draft.replace_text("");
    s.rooms.sending = Some(text.clone());
    // Who it names goes with it, so a name picked while it is on its way is for the next post.
    s.rooms.sent_from = Some((room_id.clone(), std::mem::take(&mut s.rooms.ask_to)));
    s.rooms.at_dismissed = None;
    #[cfg(test)]
    let stand_in=s.phone_anywhere_link.room_test_engine();
    s.rooms.action_job.request((), move |()| {
        #[cfg(test)]
        let engine:&dyn locust_core::engine_api::EngineApi=match &stand_in{Some(engine)=>engine.as_ref(),None=>locust_core::engine_api::api()};
        #[cfg(not(test))]
        let engine=locust_core::engine_api::api();
        let outcome = engine.room_post(&store,&room_id,&text,to.as_deref(),None)?;
        let snapshot = snapshot(&store).map_err(|_|rooms::POST_UNCONFIRMED.to_owned())?;
        Ok(RoomActionOutcome::Posted { outcome, snapshot })
    });
}

pub(super) fn submit_task(s: &mut State, request: RoomTaskRequest) {
    let Some(store) = s.data.clone() else {
        return;
    };
    if s.rooms.change_job.is_pending() {
        // Done as soon as that one is saved. An added task keeps its words in its field, to be pressed again.
        // The newest press is the last word: the same one asked before another is not left in its earlier place.
        if !matches!(request, RoomTaskRequest::Add { .. }) {
            s.rooms.next_tasks.retain(|waiting| *waiting != request);
            s.rooms.next_tasks.push_back(request);
        }
        return;
    }
    let added = match &request {
        RoomTaskRequest::Add { room_id, text, .. } => Some((room_id.clone(), text.trim().to_owned())),
        _ => None,
    };
    let snapshot=snapshot_reader(s);
    s.rooms.change_job.request((), move |()| {
        room_store::update_task(&store, request)?;
        let snapshot = snapshot(&store)?;
        Ok(RoomActionOutcome::TaskUpdated { added, snapshot })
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
    let model_name=locust_core::teammate_tooltip::model_display_name(runtime,model);
    locust_core::teammate_tooltip::route_chrome(runtime,model,&model_name," / ")
}

/// The menu belongs to one @ at one caret, and Escape suppresses only that @ (RoomScreen.tsx:607).
fn active_room_mention(rooms: &RoomsState) -> Option<MentionMatch> {
    mention_at(&rooms.draft.text, rooms.draft.focus).filter(|m| rooms.at_dismissed != Some(m.start))
}

fn pick_room_mention(rooms: &mut RoomsState, m: &MentionMatch, id: &str) {
    let (next, caret) = without_mention(&rooms.draft.text, m);
    if !rooms.ask_to.iter().any(|held| held == id) {
        rooms.ask_to.push(id.to_owned());
    }
    rooms.draft.replace_text(&next);
    rooms.draft.anchor = caret;
    rooms.draft.focus = caret;
    rooms.mention_index = 0;
    rooms.at_dismissed = None;
}

fn on_room_draft_edit(s: &mut State, room_members: &[MentionMember]) {
    let caret = s.rooms.draft.focus;
    if mention_at(&s.rooms.draft.text, caret).is_none() {
        s.rooms.at_dismissed = None;
    }
    s.rooms.mention_index = 0;
    if let Some((member, m)) =
        mention_completed(room_members, &s.rooms.ask_to, &s.rooms.draft.text, caret)
    {
        pick_room_mention(&mut s.rooms, &m, &member.teammate_id);
    }
}

/// RoomScreen.tsx:646–677: scoped to the composer, before Rune's own field editing.
fn room_mention_key(s: &mut State, members: &[MentionMember], event: &KeyEvent) -> bool {
    if s.rooms.draft.preedit.is_some() {
        return false;
    }
    if let Some(m) = active_room_mention(&s.rooms) {
        let choices = mention_choices(members, &s.rooms.ask_to, &m.query);
        if !choices.is_empty() {
            let current = s.rooms.mention_index.min(choices.len() - 1);
            match event.key {
                Key::Down | Key::Up => {
                    let delta = if event.key == Key::Down { 1 } else { choices.len() - 1 };
                    s.rooms.mention_index = (current + delta) % choices.len();
                    return true;
                }
                Key::Tab | Key::Enter if event.key == Key::Tab || !event.mods.shift => {
                    pick_room_mention(&mut s.rooms, &m, &choices[current].teammate_id);
                    return true;
                }
                Key::Escape => {
                    s.rooms.at_dismissed = Some(m.start);
                    return true;
                }
                _ => {}
            }
        }
    }
    if event.key == Key::Backspace && s.rooms.draft.anchor == 0 && s.rooms.draft.focus == 0 && !s.rooms.ask_to.is_empty() {
        s.rooms.ask_to.pop();
        return true;
    }
    false
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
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
    crate::conversation_board::screen_header(l, "rooms", title, &meta)
}

/// RoomScreen.tsx:684-851: the Rooms screen with no room open. The rooms there are, as cards, under "Your rooms";
/// then "New room", the form itself as one card in three bands (what a room is, what this one will be, the one thing
/// to press). New room in the `+` menu opens this same screen (App.tsx:1014 `openRoomsScreen`).
fn view_list(s: &State, p: &Palette, l: &Look) -> El {
    view_list_at(s, p, l, Utc::now().timestamp_millis())
}

fn view_list_at(s: &State, p: &Palette, l: &Look, now_ms: i64) -> El {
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
            let open = move |s: &mut State, _: &mut Tx| open_room(s, rid.clone());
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
                    .role("button").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
                    .label(room.name.clone())
                    .child(text(room.name.clone()).font(rune::TextStyle { weight: 500.0, ..l.ty.control }).color(l.c("text-name")))
                    .child(text(meta).font(l.ty.mono).color(l.c("text-muted")).truncate())
                    .on_press_tx(open.clone())
                    .on_key(crate::sidebar::enter_on_conversation_button(open)),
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
            .checked(on)
            .label(tm.name.clone())
            .child(worn_face(
                s,
                &format!("room-create-{}", tm.id),
                &tm.id,
                &tm.name,
                s.looks.get(&tm.id),
                20.0,
                l,
            ))
            .child(text(tm.name.clone()).font(l.ty.body).color(l.c(ink)));
        if on {
            // A tick as well as the lime: a pick said by colour alone is a guess for a colour-blind reader.
            chip = chip.child(crate::look::controls::glyph(l, &crate::look::icons::CHECK, 13.0, Some(l.c("lime-text"))).key(format!("room-create-tick-{}", tm.id)).ml(2.0).opacity(0.85));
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
        .child(text("Room name").key("room-create-name-label").font(type_::FACT_LABEL).color(l.c("text-secondary")))
        .child(
            text_input(&s.rooms.create_name, type_::BODY)
                .key("room-create-name").mt(-2.0)
                .label("Room name")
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
        .child(text("Who is in it").key("room-create-members-label").font(type_::FACT_LABEL).color(l.c("text-secondary")))
        .child(chips.mt(-2.0));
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
        // The card's rounded layout-border clip keeps this band off its edge (shell.css:4154–4156).
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card")).border_layout()
        .child(
            text(format!("{picked} of {total} teammate{plural} · each answers on its own model"))
                .key("room-create-summary")
                .font(l.ty.body)
                .color(l.c("text-muted"))
                .grow(1.0)
                .shrink(),
        )
        .child(
            button(l, "Create room", Tone::Active, blocked.is_some() || s.rooms.change_job.is_pending())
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
        .border(1.0, l.c("border-card")).border_layout()
        .clip_rounded(l.t.px("radius-card"))
        .child(about)
        .child(fields)
        .child(action)
}

#[inline(never)]
fn view_room_title(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    let rid = room.room_id.clone();
    // RoomScreen.tsx:878–913: only the name becomes an editor; the
    // room's members and header actions stay mounted. There is no
    // second Save button beside it.
    if s.rooms.renaming {
        let on_enter = rid.clone();
        let on_blur = rid.clone();
        let on_escape = rid.clone();
        let style = rune::TextStyle::new(crate::look::type_::BOARD_SCREEN_TITLE_PX, 400.0);
        text_input(&s.rooms.rename_draft, style)
            .key("room-rename-input")
            .label("Room name")
            .single_line().w_full().min_w(0.0)
            // shell.css:3328–3331, the screen-title size and 22ch maximum.
            .max_w(rune::text::advance("0000000000000000000000", style))
            .padding(6.0)
            .radius(crate::look::shape::ROOM_SCREEN_VIEW_ROOM_ROOM_RENAME_INPUT)
            .fill(p.field)
            .border(1.0, p.hairline)
            .color(p.text)
            .on_edit(|s: &mut State| &mut s.rooms.rename_draft)
            .on_submit(move |s: &mut State, tx| {
                finish_room_rename(s, &on_enter);
                if !s.rooms.renaming { tx.blur(); }
            })
            .on_focus_change_before_next_input(move |s: &mut State, focused, _| {
                if !focused { finish_room_rename(s, &on_blur); }
            })
            .on_input_key(move |s: &mut State, event, tx| {
                if event.key != Key::Escape || !matches!(&s.rooms.active, RoomView::Room(id) if id == &on_escape) {
                    return false;
                }
                s.rooms.renaming = false;
                tx.blur();
                true
            })
    } else {
        let title_id = rid.clone();
        let rename = move |s: &mut State, tx: &mut Tx| begin_room_rename(s, tx, &title_id);
        // .lc-room__name, shell.css:3305–3322: the plain name is
        // a button, underlined on hover without changing its resting ink.
        let underline = s.hover.is_open("room-name-underline").then(||
            rune::Span::new(0, room.name.len()).underline(p.text));
        text(room.name.clone())
            .key("room-name").font(rune::TextStyle::new(crate::look::type_::ROOM_TITLE_PX, 600.0)).color(p.text)
            .spans(underline.into_iter().collect::<Vec<_>>()).truncate().min_w(0.0)
            .role("button").label(room.name.clone()).help("Rename this room").focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer)
            .on_hover_change(|s: &mut State, over, _| s.hover.set("room-name-underline", over))
            .on_press_tx(rename.clone()).on_key(crate::sidebar::enter_on_conversation_button(rename))
    }
}

fn view_room(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    let now_ms = s.rooms.answer_clock_ms.unwrap_or_else(|| Utc::now().timestamp_millis());

    let mut header = row()
        .key("room-header")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.hairline);

    let member_names: Vec<String> = room.teammate_ids.iter()
        .map(|id| roster_member_name(&s.teammates, id)).collect();
    let title = view_room_title(s, room, p, l);
    header = header
            .child(
                // shell.css:582–590: the names give way, never the buttons beside them.
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(title)
                    .child(
                        text(member_names.join(" · "))
                            .key("room-members")
                            .font(l.ty.label)
                            .color(p.muted)
                            .truncate()
                            .min_w(0.0),
                    ),
            )
            .child(
                row()
                    .key("room-side-by-side")
                    .px(10.0)
                    .py(6.0)
                    .radius(crate::look::shape::ROOM_SCREEN_VIEW_ROOM_ROOM_SIDE_BY_SIDE)
                    .border(1.0, p.hairline)
                    .fill(if s.rooms.side_by_side { p.selected } else { p.raised })
                    .hover(l.c("hover-surface"))
                    .role("button")
                    .focusable(true)
                    .checked(s.rooms.side_by_side)
                    .label("Answers side by side")
                    .help(if s.rooms.side_by_side { "Answers one under another" } else { "Answers side by side, to compare them" })
                    .child(crate::look::controls::glyph(l, &crate::look::icons::DIFF, 13.0, Some(p.secondary))
                        .key("room-side-by-side-diff").a11y_hidden())
                    .on_press(|s: &mut State| s.rooms.side_by_side = !s.rooms.side_by_side),
            )
            .child(
                row().key("room-menu-btn").px(10.0).py(6.0)
                    .role("button").label("More actions").help("More actions").focusable(true)
                    .expanded(s.rooms.menu_open)
                    .child(crate::look::controls::glyph(l, &crate::look::icons::DOTS, 13.0, Some(p.secondary))
                        .a11y_hidden())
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

    // Added last, below: what is drawn later is drawn on top, and a menu floats over the whole screen (`onMenu`).
    let mut room_menu = None;
    if s.rooms.menu_open {
        let rid_rename = room.room_id.clone();
        let rid_rm = room.room_id.clone();
        // RoomScreen.tsx:942–971 uses an anchored menu, not a new line in the thread.
        let mut menu = crate::window_glass::frosted_surface(s, l.dark, crate::thread_view::menu_card(l, "room-menu", 220.0, "room-menu-btn"))
            .anchored("room-menu-btn", rune::Side::Bottom, rune::Align::End, l.t.px("space-2"))
            .label("This room").focus_group()
            .modal(true, |s: &mut State| {
                s.rooms.menu_open = false;
                s.rooms.confirming_remove = false;
            })
            .child(crate::thread_view::menu_item(l, "room-menu-all", "All rooms", None, false, true).role("menuitem").focusable(true)
                .on_press(|s: &mut State| {
                    s.rooms.active = RoomView::List;
                    open_list(s);
                }))
            .child(crate::thread_view::menu_item(l, "room-rename-open", "Rename this room", None, false, true).role("menuitem").focusable(true)
                .help("Rename this room")
                .on_press_tx(move |s: &mut State, tx| begin_room_rename(s, tx, &rid_rename)));
        if s.rooms.confirming_remove {
            menu = menu.child(
                crate::thread_view::menu_item(l, "room-remove-confirm", "Remove for good?", None, false, true).role("menuitem").focusable(true)
                    .on_press(move |s: &mut State| submit_remove(s, rid_rm.clone())),
            );
        } else {
            menu = menu.child(
                crate::thread_view::menu_item(l, "room-remove-btn", "Remove this room", None, false, true).role("menuitem").focusable(true)
                    .on_press(|s: &mut State| s.rooms.confirming_remove = true),
            );
        }
        room_menu = Some(menu);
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

    let mut feed = col().key("room-feed").w_full().gap(16.0).padding(20.0);

    if room.posts.is_empty() {
        feed = feed.child(
            col()
                .key("room-empty-posts")
                .w_full()
                .padding(16.0)
                .radius(crate::look::shape::ROOM_SCREEN_VIEW_ROOM_ROOM_EMPTY_POSTS)
                .fill(p.raised)
                .border(1.0, p.hairline)
                .child(
                    text("Nothing posted yet. Whatever you write below goes to everyone in the room, or type @ to ask one teammate.")
                        .font(l.ty.body)
                        .color(p.muted)
                        .wrap(),
                ),
        );
    } else {
        for post in &room.posts {
            feed = feed.child(view_post(s, room, post, now_ms, p, l));
        }
    }
    // RoomScreen.tsx:1332–1346: the task list belongs with the newest
    // message, inside the very same bottom-following thread.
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
    if let Some(err) = s.rooms.error.as_ref().or(s.rooms.load_error.as_ref()) {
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

    root = root.child(view_composer(s, room, p, l));
    if let Some(task) = room.tasks.iter().find(|task| s.rooms.open_task_menu.as_deref() == Some(task.task_id.as_str())) {
        root = root.child(view_task_menu(s, room, task, l));
    }
    if let Some(menu) = room_menu {
        root = root.child(menu);
    }
    root
}

fn view_task_board(s: &State, room: &PublicRoom, p: &Palette, l: &Look) -> El {
    // .lc-board (shell.css:4758–4765): the plan's quiet column,
    // without the old raised card, padding or border.
    let mut board = col().key("room-tasks").w_full().gap(l.t.px("space-3"));
    if !room.tasks.is_empty() {
        // RoomScreen.tsx:1361–1365; .lc-rail__meta (shell.css:9461–9466)
        // and .lc-board__head (:4767–4772). No heading for an empty list.
        let done = room.tasks.iter().filter(|task| task.state == "done").count();
        let size = l.t.px("text-mono-caption");
        board = board.child(text(format!("TASKS · {done} of {} done", room.tasks.len()))
            .font(type_::SIDEBAR_MONO_CAPTION.tracking(0.04 * size))
            .color(l.c("text-muted")));
    }
    for task in &room.tasks {
        board = board.child(view_task_row(s, task, p, l));
    }

    if s.rooms.adding_task {
        let rid = room.room_id.clone();
        let rid_submit = room.room_id.clone();
        board = board.child(
            row()
                .w_full()
                .gap(l.t.px("space-2"))
                .center_y()
                .child(
                    text_input(&s.rooms.new_task_draft, type_::BODY)
                        .key("room-task-add-input")
                        .label("Add a task")
                        .single_line()
                        .grow(1.0)
                        .padding(6.0)
                        .radius(crate::look::shape::ROOM_SCREEN_VIEW_TASK_BOARD_ROOM_TASK_ADD_INPUT)
                        .fill(p.field)
                        .border(1.0, p.hairline)
                        .color(p.text)
                        .placeholder("What needs doing?", p.muted)
                        .on_edit(|s: &mut State| &mut s.rooms.new_task_draft)
                        // RoomScreen.tsx:1533–1539 discards the draft on Escape.
                        .on_input_key(|s: &mut State, event, _| {
                            if event.key != Key::Escape { return false; }
                            s.rooms.new_task_draft.replace_text("");
                            s.rooms.adding_task = false;
                            true
                        })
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
                    button(l, "Add", Tone::Active, s.rooms.new_task_draft.text.trim().is_empty())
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
    } else {
        // RoomScreen.tsx:1514–1553 and shell.css:19269–19281: the quiet
        // Add line takes the editor's place, left-aligned, until asked for.
        board = board.child(row().key("room-task-add-open").self_start().role("button")
            .label("Add a task").focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).hover_group()
            .child(text("+ Add a task")
                .font(rune::TextStyle { size: l.t.px("text-description"), ..l.ty.body })
                .color(l.c("text-muted")).group_color(l.c("text-primary")))
            .on_press_tx(|s: &mut State, tx| {
                s.rooms.adding_task = !s.rooms.adding_task;
                s.rooms.new_task_draft.replace_text("");
                if s.rooms.adding_task {
                    // RoomScreen.tsx:1543, autoFocus.
                    tx.focus_key("room-task-add-input");
                }
            }));
    }
    board
}

fn view_task_row(s: &State, task: &RoomTask, p: &Palette, l: &Look) -> El {
    let tid_menu = task.task_id.clone();
    let menu_open = s.rooms.open_task_menu.as_deref() == Some(task.task_id.as_str());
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

    row()
        .key(format!("room-task-{}", task.task_id))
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
                .color(if task.state == "done" { p.secondary } else { p.text })
                .grow(1.0)
                .wrap(),
        )
        .child(text(owner_text).font(l.ty.label).color(p.muted))
        .child(
            row()
                .key(format!("room-task-actions-{}", task.task_id))
                .px(8.0)
                .py(4.0)
                .radius(crate::look::shape::ROOM_SCREEN_VIEW_TASK_ROW_ROOM_TASK_ACTIONS)
                .hover(l.c("hover-surface"))
                .role("button")
                .label(format!("Actions for {}", task.text))
                .help("Actions")
                .focusable(true)
                .menu_popup()
                .expanded(menu_open)
                .child(crate::look::controls::glyph(l, &crate::look::icons::DOTS, 13.0, Some(p.secondary))
                    .a11y_hidden())
                .on_press(move |s: &mut State| {
                    s.rooms.confirming_task_remove = None;
                    s.rooms.open_task_menu = if menu_open { None } else { Some(tid_menu.clone()) };
                }),
        )
}

fn dismiss_task_menu(s: &mut State) {
    s.rooms.open_task_menu = None;
    s.rooms.confirming_task_remove = None;
}

fn view_task_menu(s: &State, room: &PublicRoom, task: &RoomTask, l: &Look) -> El {
    let anchor = format!("room-task-actions-{}", task.task_id);
    let mut menu = crate::window_glass::frosted_surface(s, l.dark, crate::thread_view::menu_card(l, &format!("room-task-menu-{}", task.task_id), 220.0, &anchor))
        .anchored(anchor.as_str(), rune::Side::Bottom, rune::Align::End, l.t.px("space-2"))
        .label(task.text.clone())
        .focus_group()
        .modal(true, dismiss_task_menu);
    let item = |key, label: &str| crate::thread_view::menu_item(l, key, label, None, false, true)
        .role("menuitem")
        .focusable(true);
    if let Some(id) = task.mission_id.clone() {
        menu = menu.child(item("room-task-open", "Open the conversation")
            .on_press_tx(move |s: &mut State, tx| {
                close(s);
                crate::peer_thread::open_mission_by_id(s, id.clone(), tx);
            }));
    }
    let is_done = task.state == "done";
    let rid = room.room_id.clone();
    let tid = task.task_id.clone();
    menu = menu.child(item("room-task-toggle", if is_done { "Reopen" } else { "Mark done" })
        .on_press(move |s: &mut State| {
            dismiss_task_menu(s);
            let room_id = rid.clone();
            let task_id = tid.clone();
            submit_task(s, if is_done { RoomTaskRequest::Reopen { room_id, task_id } }
                else { RoomTaskRequest::Done { room_id, task_id } });
        }));
    for member in room.teammate_ids.iter().filter_map(|id| s.teammates.iter().find(|t| &t.id == id)) {
        if task.owner_id.as_ref() == Some(&member.id) {
            continue;
        }
        let rid = room.room_id.clone();
        let tid = task.task_id.clone();
        let mid = member.id.clone();
        let label = format!("Assign to {}", member.name);
        menu = menu.child(crate::thread_view::menu_item(l, &format!("room-task-assign-{}", member.id), &label, None, false, true)
            .role("menuitem").focusable(true).on_press(move |s: &mut State| {
                dismiss_task_menu(s);
                submit_task(s, RoomTaskRequest::Assign {
                    room_id: rid.clone(), task_id: tid.clone(), owner_id: Some(mid.clone()),
                });
            }));
    }
    if task.owner_id.is_some() {
        let rid = room.room_id.clone();
        let tid = task.task_id.clone();
        menu = menu.child(item("room-task-unassign", "Leave it unassigned").on_press(move |s: &mut State| {
            dismiss_task_menu(s);
            submit_task(s, RoomTaskRequest::Assign { room_id: rid.clone(), task_id: tid.clone(), owner_id: None });
        }));
    }
    let rid = room.room_id.clone();
    let tid = task.task_id.clone();
    let confirming = s.rooms.confirming_task_remove.as_deref() == Some(tid.as_str());
    menu.child(item("room-task-remove", if confirming { "Remove for good?" } else { "Take it off the board" })
        .on_press(move |s: &mut State| {
            if s.rooms.confirming_task_remove.as_deref() == Some(tid.as_str()) && confirming {
                dismiss_task_menu(s);
                submit_task(s, RoomTaskRequest::Remove { room_id: rid.clone(), task_id: tid.clone() });
            } else {
                s.rooms.confirming_task_remove = Some(tid.clone());
            }
        }))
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
    started_at: String,
}

const ROOM_POSTHEAD_HEIGHT: f32 = 38.0; // shell.css:4518–4531
const ROOM_POSTHEAD_PIP_DIAMETER: f32 = 7.0; // shell.css:4571–4580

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
    let mut starting_names: Vec<String> = Vec::new();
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
            let phase=tr.map(|t|t.phase.clone()).unwrap_or_else(||"unknown".to_owned());
            let text = tr.map(|t| t.answer_text.clone()).unwrap_or_default();
            let tm = s.teammates.iter().find(|t| &t.id == member_id);
            let started_at = tr.map(|t| t.started_at.as_str()).unwrap_or("");
            let elapsed_s = (phase=="running").then(||elapsed_seconds(started_at, &post.at, now_ms)).flatten();
            statuses.push(PostMemberStatus {
                teammate_id: member_id.clone(),
                name: name.clone(),
                state: if phase == "failed" || phase == "cancelled" || phase == "interrupted" {
                    // The member's index/headline count a stop as failed,
                    // while the answer itself says cancelled (RoomScreen.tsx:1038,1067) or interrupted.
                    MemberPostState::Failed
                } else if phase == "completed" {
                    MemberPostState::Completed
                } else if phase=="running" {
                    MemberPostState::Running { replied:!text.is_empty() }
                }else{
                    MemberPostState::Unknown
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
                started_at: started_at.to_owned(),
            });
        } else if post.starting.contains(member_id) {
            starting_names.push(name.clone());
            statuses.push(PostMemberStatus { teammate_id:member_id.clone(), name, state:MemberPostState::Absent });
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

    // RoomScreen.tsx:1222–1227: first arrival, not roster order.
    answers.sort_by(|a,b| {
        let left=if a.started_at.is_empty() {"~"}else{a.started_at.as_str()};
        let right=if b.started_at.is_empty() {"~"}else{b.started_at.as_str()};
        left.cmp(right)
    });
    let mut meta_parts = Vec::new();
    if !post.to.is_empty() {
        let to_names: Vec<String> = post
            .to
            .iter()
            .map(|id| roster_member_name(&s.teammates, id))
            .collect();
        meta_parts.push(format!("To {}", names_said(&to_names)));
    }
    if let Some(clock) = format_exchange_time(&post.at) {
        meta_parts.push(clock);
    }
    let caption=meta_parts.join(" · ");
    // RoomScreen.tsx:1008–1013; shell.css:14074–14076. Only the
    // addressee (including its separator) has secondary ink.
    let recipient_end=if post.to.is_empty(){0}else{
        meta_parts.first().map_or(0,|part|part.len()+if meta_parts.len()>1{" · ".len()}else{0})
    };
    let caption_spans=if recipient_end>0 {
        vec![rune::Span::new(0,recipient_end).color(l.c("text-secondary"))]
    }else{Vec::new()};

    // `.lc-posthead__index` is flex:none (shell.css:4542–4548): reserve
    // the faces' actual seats, not the whole row. Otherwise a truncating
    // counts label receives zero width even on the ordinary two-face post.
    let mut face_strip = row().shrink_weight(0.0).gap(l.t.px("space-1")).center_y();
    for st in &statuses {
        let a11y = match st.state {
            MemberPostState::NotAsked => format!("{}, not asked", st.name),
            MemberPostState::Completed => format!("{}, answered", st.name),
            MemberPostState::Running { .. } => format!("{}, running", st.name),
            MemberPostState::Unknown => format!("{}, unknown", st.name),
            MemberPostState::Failed => format!("{}, failed", st.name),
            MemberPostState::Queued => format!("{}, waiting for a slot", st.name),
            MemberPostState::Absent => format!("{}, not asked", st.name),
        };
        let target = format!("room-answer-{}-{}", post.post_id, st.teammate_id);
        // RoomScreen.tsx:504–525, 1077–1089: the button reveals its own answer.
        // The sticky post index occupies ROOM_POSTHEAD_HEIGHT above the reveal (RoomScreen.tsx:520–524).
        // When there is no answer (not asked, queued, or an exchange), the keyed request is a no-op.
        let mut pip = row()
            .key(format!("room-posthead-face-{}-{}", post.post_id, st.teammate_id))
            .role("button").focusable(true).cursor(rune::Cursor::Pointer)
            .help(a11y.clone()).label(a11y)
            .on_press_tx(move |_: &mut State, tx| tx.scroll_key_to_smooth(target.clone(), ROOM_POSTHEAD_HEIGHT))
            .child(worn_face(
                s,
                &format!("room-posthead-{}-{}", post.post_id, st.teammate_id),
                &st.teammate_id,
                &st.name,
                s.looks.get(&st.teammate_id),
                26.0, // botSizes.ts:33 postFace
                l,
            ));
        // shell.css:4550–4608. The named member is still a face when they
        // have no run, rather than a red failure mark.
        let (rest, hovered, mark) = match st.state {
            MemberPostState::NotAsked | MemberPostState::Absent => (0.3, 0.3, None),
            MemberPostState::Queued => (0.45, 0.45, Some((rune::Color::TRANSPARENT, l.c("border-strong")))),
            MemberPostState::Completed => (0.85, 1.0, Some((l.c("green"), l.c("bg-terminal")))),
            MemberPostState::Running { .. } => (0.85, 1.0, Some((l.c("amber"), l.c("bg-terminal")))),
            MemberPostState::Unknown => (0.85,1.0,Some((rune::Color::TRANSPARENT,l.c("border-strong")))),
            MemberPostState::Failed => (0.85, 1.0, Some((l.c("red"), l.c("bg-terminal")))),
        };
        pip = pip.hover_group().group_opacity(rest, hovered);
        if let Some((fill, edge)) = mark {
            pip = pip.child(el().key(format!("room-posthead-pip-{}-{}", post.post_id, st.teammate_id))
                .size(ROOM_POSTHEAD_PIP_DIAMETER, ROOM_POSTHEAD_PIP_DIAMETER).radius(crate::look::shape::disc_radius(ROOM_POSTHEAD_PIP_DIAMETER)).fill(fill).border(1.0,edge)
                .absolute(20.0,20.0).a11y_hidden());
        }
        face_strip = face_strip.child(pip);
    }

    let mut post_el = col()
        .key(format!("room-post-{}", post.post_id))
        .w_full()
        .gap(l.t.px("space-3"))
        // RoomScreen.tsx:1003–1015; shell.css:4270–4293. One
        // right-aligned bubble, not a raised dashboard around the exchange.
        .child(row().w_full().justify_end().child(
            col().key(format!("room-post-you-{}",post.post_id)).max_w_frac(0.70).min_w(0.0).shrink()
                .gap(l.t.px("space-1")).py(l.t.px("space-3")).px(l.t.px("space-4"))
                .radius(l.t.px("radius-card")).fill(p.your_bubble)
                .child(text(post.text.clone()).key(format!("room-post-words-{}",post.post_id)).font(type_::BODY.prose()).color(p.text).wrap().wrap_anywhere().min_w(0.0))
                .child(text(caption).key(format!("room-post-caption-{}",post.post_id)).font(type_::SIDEBAR_MONO_CAPTION)
                    .color(l.c("text-muted")).align(rune::Align::End).w_full().wrap().min_w(0.0).spans(caption_spans))
        ))
        .child(
            // The post's own chrome holds while its answers scroll, not the question.
            row()
                .key(format!("room-posthead-{}", post.post_id))
                .w_full().h(ROOM_POSTHEAD_HEIGHT).mt(l.t.px("space-2"))
                .gap(l.t.px("space-4")).px(l.t.px("space-3"))
                .center_y().sticky_top(0.0)
                .radius(l.t.px("radius-card")).fill(l.c("bg-terminal"))
                .child(
                    text(post_headline(&statuses))
                        .key(format!("room-post-time-{}", post.post_id))
                        .font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-secondary"))
                        .grow(1.0).min_w(0.0).truncate(),
                )
                .child(face_strip),
        );

    if let Some((exchange, cost_text)) = room_exchange_for(s, room, post) {
        post_el = post_el.child(view_exchange(s, post, &exchange, cost_text.as_deref(), p, l));
    } else if !answers.is_empty() {
        let completed_count = answers.iter().filter(|a| a.phase == "completed").count();
        let is_list = answers.len() > ANSWERS_BEFORE_A_LIST;
        let is_columns = s.rooms.side_by_side && answers.len() > 1;

        let mut cards_container = if is_columns {
            row()
                .key(format!("room-post-answers-columns-{}", post.post_id))
                .w_full()
                .gap(l.t.px("space-4")).pb(l.t.px("space-2")) // shell.css:4309–4314
                .items_start().scroll_x()
        } else {
            // Electron retains its is-list variant past six drawn replies. Both
            // are stacked by default now (shell.css:4309–4327).
            let kind = if is_list { "room-post-answers-list" } else { "room-post-answers" };
            col()
                .key(format!("{kind}-{}", post.post_id))
                .w_full()
                .gap(l.t.px("space-4"))
        };

        for ans in &answers {
            let mut card = view_answer_card(s, room, post, ans, completed_count, is_columns, p, l);
            if is_columns {
                card = card.min_w(SIDE_BY_SIDE_COL_MIN_W).grow(1.0).flex_basis(SIDE_BY_SIDE_COL_MIN_W).shrink_weight(0.0);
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
                .radius(crate::look::shape::ROOM_SCREEN_VIEW_POST_ROOM_POST_WAITING)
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

    if !starting_names.is_empty(){
        post_el=post_el.child(text(format!("{}: {}",starting_names.join(", "),locust_core::room_store::START_UNCONFIRMED))
            .key(format!("room-post-unconfirmed-{}",post.post_id)).font(l.ty.label).color(p.amber).wrap());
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
    let owner_name = |tid: Option<&str>| -> Option<String> {
        let tid = tid?;
        s.teammates.iter().find(|t| t.id == tid).map(|t| t.name.clone())
    };
    // Only a turn that wrote to another, or one this post started, can be part of its exchange. This is asked for every
    // post at every look.
    let mut missions: Vec<ExchangeMission> = s
        .ledger_summaries
        .values()
        .filter(|sum| !sum.peer_links.is_empty() || post.missions.values().any(|id| id == &sum.mission_id))
        .map(|sum| {
            let links = sum
                .peer_links
                .iter()
                .map(|l| ExchangePeerMessage {
                    message_id: l.message_id.clone(),
                })
                .collect();
            let live = s.rooms.transcripts.get(&sum.mission_id).is_some_and(|t|t.phase=="running");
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
        let live = tr.is_some_and(|t| t.phase == "running");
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
            // This binary input distinguishes an animated line from prose.
            // Unknown is not a durable end; the renderer below says unknown.
            !s.rooms.transcripts.get(mid).is_some_and(|t|t.phase=="running")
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

// shell.css:4356–4387 and botSizes.ts:35: the face hangs 3px either side of
// its fixed seat; a continued utterance is 4px closer to the one before.
const ROOM_EXCHANGE_GUTTER: f32 = 22.0;
const ROOM_EXCHANGE_FACE: f32 = 28.0;
const ROOM_EXCHANGE_ACROSS: f32 = 8.0;
const ROOM_EXCHANGE_DOWN: f32 = 12.0;
const ROOM_EXCHANGE_CONTINUED: f32 = 4.0;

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
        .gap(ROOM_EXCHANGE_DOWN);

    for item in &exchange.items {
        let face_el = |teammate_id: &str, name: &str, key: &str| {
            row()
                .key(format!("room-exchange-face-{}-{key}", post.post_id))
                .w(ROOM_EXCHANGE_GUTTER).h(ROOM_EXCHANGE_FACE).shrink_weight(0.0)
                .label(name.to_owned())
                .help(name.to_owned())
                .child(worn_face(
                    s,
                    &format!("room-exchange-{}-{key}", post.post_id),
                    teammate_id,
                    name,
                    s.looks.get(teammate_id),
                    ROOM_EXCHANGE_FACE,
                    l,
                ).absolute((ROOM_EXCHANGE_GUTTER - ROOM_EXCHANGE_FACE) / 2.0, 0.0))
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
                    el().w(ROOM_EXCHANGE_GUTTER).shrink_weight(0.0)
                };
                let mut body = col().key(format!("room-exchange-body-{}-{key}", post.post_id)).grow(1.0).min_w(0.0).gap(4.0);
                if *starts_speaker
                    && *show_time
                    && let Some(formatted) = at.as_deref().and_then(format_exchange_time)
                {
                    body = body.child(
                        text(formatted)
                            .key(format!("room-exchange-time-{}-{mission_id}", post.post_id))
                            .font(type_::SIDEBAR_MONO_CAPTION)
                            .color(l.c("text-muted")),
                    );
                }
                if let Some(word)=without_an_end(s,mission_id) {
                    body=body.child(text(word).font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")));
                }
                body = body.child(
                    Markdown::new(said_text)
                        .selectable(true)
                        .render(&markdown_style(p).prose_family().text(l.c("text-secondary")))
                        .w_full(),
                );
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .mt(if *starts_speaker { 0.0 } else { -ROOM_EXCHANGE_CONTINUED })
                        .gap(ROOM_EXCHANGE_ACROSS).items_start()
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
                    &s.peaks,
                )
                .key(format!("room-exchange-live-{}-{key}", post.post_id))
                .shrink()
                .truncate();
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(ROOM_EXCHANGE_ACROSS)
                        .items_start()
                        .child(face_el(teammate_id, name, key))
                        .child(col().key(format!("room-exchange-body-{}-{key}", post.post_id)).grow(1.0).min_w(0.0).gap(4.0).child(live_el)),
                );
            }
            RoomExchangeItem::Silent {
                key,
                teammate_id,
                name,
                mission_id,
            } => {
                let msg = if let Some(word)=without_an_end(s,mission_id){
                    format!("{name} · {word}")
                }else{format!(
                    "{name}\u{2019}s turn ended without a reply \u{2014} the runtime finished and wrote nothing back. Nothing was changed."
                )};
                list = list.child(
                    row()
                        .key(format!("room-exchange-turn-{}-{key}", post.post_id))
                        .w_full()
                        .gap(ROOM_EXCHANGE_ACROSS)
                        .child(face_el(teammate_id, name, key))
                        .child(
                            col()
                                .key(format!("room-exchange-body-{}-{key}", post.post_id))
                                .grow(1.0)
                                .min_w(0.0)
                                .pl(l.t.px("space-3"))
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
                        .gap(ROOM_EXCHANGE_ACROSS)
                        .child(face_el(teammate_id, name, key))
                        .child(
                            col()
                                .key(format!("room-exchange-body-{}-{key}", post.post_id))
                                .grow(1.0)
                                .min_w(0.0)
                                .pl(l.t.px("space-3"))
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
            .pt(l.t.px("space-3"))
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            .child(
                text(room_exchange::foot_line(&exchange.foot, cost_text))
                    .key(format!("room-exchange-foot-{}", post.post_id))
                    .font(type_::SIDEBAR_MONO_CAPTION)
                    .color(l.c("text-muted"))
                    .wrap(),
            ),
    );

    list
}

fn view_answer_card(
    s: &State,
    room: &PublicRoom,
    post: &RoomPost,
    ans: &BuiltAnswer<'_>,
    completed_count: usize,
    is_columns: bool,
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
        (ans.phase.clone(), p.muted)
    };

    let mut acts = row().gap(l.t.px("space-2")).center_y();
    acts = acts.child(
        crate::look::controls::ghost_button(l, "Reply")
            .key(format!("room-answer-reply-{}-{}", post.post_id, ans.teammate_id))
            .label(format!("Reply to {}", ans.name))
            .help(format!("Put your next post to {} only", ans.name))
            .on_press_tx(move |s: &mut State, tx| {
                s.rooms.ask_to = vec![tid_reply.clone()];
                // RoomScreen.tsx:579–582 — Reply returns the keyboard to the post.
                tx.focus_key("room-composer");
            }),
    );
    if ans.phase == "completed" {
        acts = acts.child(
            crate::look::controls::ghost_button(l, "Build on")
                .key(format!(
                    "room-answer-build-{}-{}",
                    post.post_id, ans.teammate_id
                ))
                .help(format!("Your next post, to everyone, building on {}’s answer", ans.name))
                .on_press_tx(move |s: &mut State, tx| {
                    let (to, next) = build_on_draft(&name_build);
                    s.rooms.ask_to = to;
                    s.rooms.draft.replace_text(&next);
                    // RoomScreen.tsx:592–595.
                    tx.focus_key("room-composer");
                }),
        );
        if completed_count >= 2 {
            acts = acts.child(
                crate::look::controls::ghost_button(l, "Merge")
                    .key(format!(
                        "room-answer-merge-{}-{}",
                        post.post_id, ans.teammate_id
                    ))
                    .help(format!("Your next post, to {} only: merge the answers into one", ans.name))
                    .on_press_tx(move |s: &mut State, tx| {
                        let (to, next) = merge_by_draft(&tid_merge);
                        s.rooms.ask_to = to;
                        s.rooms.draft.replace_text(&next);
                        // RoomScreen.tsx:597–600.
                        tx.focus_key("room-composer");
                    }),
            );
        }
    }
    acts = acts.child(
        crate::look::controls::ghost_button(l, "Open")
            .key(format!("room-answer-open-{}-{}", post.post_id, ans.teammate_id))
            .on_press_tx(move |s: &mut State, tx| {
                close(s);
                crate::peer_thread::open_mission_by_id(s, mid_open.clone(), tx);
            }),
    );

    // RoomScreen.tsx:1235–1292 and shell.css:4655–4694:
    // one who/route/phase line; the actions are one group, below that line in columns.
    let mut header = row()
        .key(format!("room-answer-head-{}-{}", post.post_id, ans.teammate_id))
        .w_full().min_w(0.0).gap(l.t.px("space-2")).center_y().flex_wrap()
        // The seconds beside the buttons grow a digit wider at ten: the buttons step aside, they do not glide.
        .instant_changes();
    if s.teammates.iter().any(|t|t.id==ans.teammate_id) {
        let seat=format!("room-answer-face-{}-{}",post.post_id,ans.teammate_id);
        let face=if ans.phase=="running" {
            crate::look::faces::bot_face(s,&seat,ans.teammate_id,30.0,crate::look::faces::BotFaceOpts {
                activity:locust_core::bot_rig::FaceActivity::Thinking,
                presence:Some(crate::look::bot_stage::PresenceDot::Working),
                a11y_label:Some(ans.name.as_str()), ..Default::default()
            },l)
        }else{
            worn_face(s,&seat,ans.teammate_id,&ans.name,s.looks.get(ans.teammate_id),30.0,l)
        };
        header=header.child(face.key(seat).shrink_weight(0.0));
    } else {
        header=header.child(text(ans.name.clone()).font(type_::BODY_INHERITED).color(p.text).wrap().min_w(0.0));
    }
    header=header
        .child(text(ans.model_line.clone()).key(format!("room-answer-route-{}-{}",post.post_id,ans.teammate_id))
            .font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")).shrink().min_w(0.0).wrap())
        .child(text("·").font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")).a11y_hidden())
        .child(text(phase_label)
            .key(format!("room-answer-phase-{}-{}",post.post_id,ans.teammate_id))
            .font(type_::SIDEBAR_MONO_CAPTION).color(phase_color).shrink().min_w(0.0).wrap());
    let acts=acts.key(format!("room-answer-actions-{}-{}",post.post_id,ans.teammate_id))
        .min_w(0.0).flex_wrap().justify_end();
    // shell.css:4465–4470: Said has only a left rule, no fill or box.
    let mut card=col().key(format!("room-answer-{}-{}",post.post_id,ans.teammate_id))
        .w_full().min_w(0.0).pl(l.t.px("space-3")).gap(l.t.px("space-2"))
        .border_sides([0.0,0.0,0.0,1.0],l.c("border-hairline")).border_layout();
    if is_columns {
        card=card.child(header).child(acts.w_full());
    }else{
        card=card.child(header.child(acts.grow(1.0)));
    }
    if let Some(record)=s.rooms.records.get(&ans.mission_id) {
        card=card.child(room_answer_items(s,room,post,ans,record,p));
        // A failed empty record still owns its old red receipt. If the
        // record has that note, the shared item renderer says it once.
        if ans.text.is_empty() && let Some(err)=&ans.note_error &&
            !record.items.iter().any(|item|matches!(item,Item::Note{text,..} if text==err)){
            card=card.child(text(err.clone()).font(l.ty.label).color(p.red).wrap());
        }
    }else if !ans.text.is_empty() {
        // Held records of earlier format still have their whole prose.
        card = card.child(
            Markdown::new(&ans.text)
                .selectable(true)
                .render(&markdown_style(p).prose_family().text(l.c("text-secondary")))
                .w_full(),
        );
    } else if let Some(err) = &ans.note_error {
        card = card.child(text(err.clone()).font(l.ty.label).color(p.red).wrap());
    }
    card
}

// RoomScreen.tsx:1308–1315 passes faces=false, owner and decision=undefined.
// Use the conversation's already factored activity/prose/file renderers,
// not its middle-only message_column (which owns the composer and rail).
#[inline(never)]
fn room_answer_items(s:&State,room:&PublicRoom,post:&RoomPost,ans:&BuiltAnswer<'_>,record:&RoomAnswerRecord,p:&Palette)->El {
    use locust_core::{steps_fold::Piece,protocol_tags};
    let side=crate::beside::BesideFiles::drawn_room(s,&room.room_id,&post.post_id,ans.teammate_id,&ans.mission_id,record);
    let scope=side.key_prefix();
    let mut column=col().key(format!("room-answer-items-{}-{}",post.post_id,ans.teammate_id)).w_full().min_w(0.0).gap(crate::messages::COLUMN_GAP);
    for piece in &record.pieces {
        match piece {
            Piece::Steps{group,..}=>{
                let held:Vec<_>=group.items.iter().filter_map(|&at|record.items.get(at).cloned()).collect();
                if !held.is_empty(){
                    column=column.child(crate::activity_drawers::activity_group_beside(&held,p,s,&scope,group.position,&side));
                }
            },
            Piece::Item(at)=>{
                let Some(item)=record.items.get(*at)else{continue;};
                let key=format!("{scope}/{at}");
                match item {
                    Item::Assistant{item_id,text,r#final}=>{
                        // A room draws no card for a question, so its words stay in the answer.
                        let shown:std::rc::Rc<str>=if text.contains("<locust-ask"){protocol_tags::shown_text_question_kept(text).into()}else{protocol_tags::shown_text_shared(text)};
                        // A cut-off answer hands over nothing: a step after a half-written message makes it look finished here.
                        let finished=ans.phase!="interrupted"&&(*r#final||(!record.running&&ans.phase!="unknown"));
                        let live=locust_core::thread_view::streaming(*r#final,record.running);
                        if !shown.is_empty(){
                            let wrote=&p.for_client(record.meta.as_ref().map_or("",|meta|meta.runtime.as_str()));
                            column=column.child(crate::reply_actions::reply_beside(s,&shown,live,wrote,&side).key(key.clone()));
                        }
                        if finished {
                            let files=protocol_tags::parse_file_blocks(text);
                            let refused=protocol_tags::refused_file_lines(text);
                            let file_scope=format!("{scope}-{at}-{item_id}");
                            column=column.children(crate::handed_files::view_beside(s,&files,&refused,&file_scope,p,&side));
                        }
                    },
                    Item::Plan{steps,proposed,..}=>{
                        if *proposed || locust_core::steps_fold::touched_nothing(&record.items) {
                            column=column.children(crate::activity_drawers::plan_answer(steps,&key,p));
                        }else{
                            column=column.child(crate::activity_drawers::activity_item_beside(item,p,s,&scope,&side));
                        }
                    },
                    Item::Note{text:words,..} if ans.note_error.as_ref()==Some(words)=>{
                        column=column.child(crate::messages::thread_note_of(text(words.clone()).font(type_::LABEL).color(p.red).wrap(),p).key(key));
                    },
                    Item::Note{text:words,..}|Item::Limit{text:words,..}=>{
                        column=column.child(crate::messages::thread_note(words,p).key(key));
                    },
                    Item::Trace(_)=>{
                        // Scope and exact source slice rechecked by the existing foot on press.
                        let start=record.items[..*at].iter().rposition(|item|matches!(item,Item::User(_)|Item::CheckFix{..})).unwrap_or(0);
                        column=column.children(crate::activity_drawers::turn_foot_card_beside(&record.items[start..*at],p,s,&format!("{scope}/{at}"),&side));
                    },
                    Item::Tool{..}|Item::Thought{..}=>{
                        column=column.child(crate::activity_drawers::activity_item_beside(item,p,s,&scope,&side));
                    },
                    // The person's posted words already stand in the parent
                    // post's bubble. A room member has no independent composer.
                    _=>{}
                }
            }
        }
    }
    // An admitted live answer may have a pending human card. This is a
    // read-only projection; it cannot decide for the room member.
    for card in s.engine_presentation.as_ref().into_iter().flat_map(|p|p.waiting.iter())
        .filter(|card|record.running && card.mission_id==ans.mission_id){
        column=column.child(crate::messages::thread_note(&card.summary,p));
        if !card.detail.is_empty()&&card.detail!=card.summary{
            column=column.child(crate::messages::thread_note(&card.detail,p));
        }
        if !card.questions.is_empty(){
            column=column.child(crate::question_card::read_only_questions(card,p));
        }
    }
    if record.running {
        let live=s.rooms.transcripts.get(&ans.mission_id).and_then(|t|t.live.as_ref());
        column=column.child(crate::working_shimmer::live_word(&live_turn_words(live),s.frame_clock,p.muted,
            crate::look::controls::Look::of(p).c("text-name"),s.reduced_motion.get(),&s.peaks)
            .key(format!("{scope}/live")).shrink().truncate());
    }
    column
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

    // RoomScreen.tsx:1636–1652 distinguishes the textarea's name and the submit label.
    let send_name = if ask_names.is_empty() { format!("Post to {}", room.name) } else { format!("Ask {}", names_said(&ask_names)) };
    let placeholder = format!("{send_name}…");
    let composer_name = if ask_names.is_empty() { send_name.clone() } else { format!("{send_name} in {}", room.name) };
    let send_help = format!("{send_name} — Shift+Enter for a new line");

    let mention = active_room_mention(&s.rooms);
    let choices = mention
        .as_ref()
        .map(|m| mention_choices(&room_members, &s.rooms.ask_to, &m.query))
        .unwrap_or_default();

    // RoomScreen.tsx:1578–1652 inserts the @ menu and recipient strip
    // into the form's layout without a position transition. While they
    // are shown, the mounted input must not cover the new options as it
    // moves. Leave ordinary draft growth and hover colour springs alone.
    let mut box_col = col()
        .key("room-composer-box")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(8.0)
        .fill(p.bg)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.hairline);
    if !choices.is_empty() || !s.rooms.ask_to.is_empty() {
        box_col = box_col.instant_changes();
    }

    if let Some(m) = &mention
        && !choices.is_empty()
    {
        let mut popup = col()
            .key("room-mention-popup")
            .role("listbox").label(format!("Ask someone in {}", room.name)).focus_group()
            .w_full()
            .padding(6.0)
            .gap(4.0)
            .radius(crate::look::shape::ROOM_SCREEN_VIEW_COMPOSER_ROOM_MENTION_POPUP)
            .fill(p.raised)
            .border(1.0, p.hairline);
        let active = s.rooms.mention_index.min(choices.len() - 1);
        for (index, choice) in choices.into_iter().enumerate() {
            let cid = choice.teammate_id.clone();
            let cname = choice.name.clone();
            let role = s.teammates.iter().find(|t| t.id == cid).map_or("", |t| t.role.as_str()).to_owned();
            let m_clone = m.clone();
            popup = popup.child(
                row()
                    .key(format!("room-mention-choice-{cid}"))
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(crate::look::shape::ROOM_SCREEN_VIEW_COMPOSER_CORNER)
                    // shell.css:13995–14000: only the active option is painted, whether
                    // the pointer or the composer's arrow keys moved it there.
                    .fill(if index == active { l.c("hover-surface-strong") } else { rune::Color::TRANSPARENT })
                    .role("option")
                    .focus_selected(index == active)
                    .preserve_focus_on_press(true)
                    .on_hover_change(move |s: &mut State, over, _| {
                        if over { s.rooms.mention_index = index; }
                    })
                    .child(worn_face(
                        s,
                        &format!("room-mention-{cid}"),
                        &cid,
                        &cname,
                        s.looks.get(&cid),
                        20.0,
                        l,
                    ))
                    .child(text(cname).font(l.ty.body).color(p.text))
                    .child(text(role).font(l.ty.label).color(p.muted))
                    .on_press(move |s: &mut State| {
                        if active_room_mention(&s.rooms).as_ref() == Some(&m_clone) {
                            pick_room_mention(&mut s.rooms, &m_clone, &cid);
                        }
                    }),
            );
        }
        // Composer's own `.lc-slash` (RoomScreen.tsx), listed at shell.css:25494.
        box_col = box_col.child(crate::window_glass::frosted_surface(s, l.dark, popup));
    }

    if !s.rooms.ask_to.is_empty() {
        let mut strip = row()
            .key("room-ask-to")
            .role("group").label(format!("Asking {} only", names_said(&ask_names)))
            .w_full()
            .gap(6.0)
            .center_y()
            .child(text("To").font(l.ty.label).color(p.muted));
        for tid in &s.rooms.ask_to {
            let rm_id = tid.clone();
            let tname = roster_member_name(&s.teammates, tid);
            strip = strip.child(
                chip(l, &format!("{tname} ×"), true)
                    .key(format!("room-ask-chip-{tid}"))
                    .label(format!("Stop asking {tname}"))
                    .help(if ask_names.len() == 1 {
                        format!("Only {tname} is asked. Remove to ask everyone in {}.", room.name)
                    } else { format!("Remove {tname}") })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.rooms.ask_to.retain(|id| id != &rm_id);
                        // RoomScreen.tsx:1620–1622.
                        tx.focus_key("room-composer");
                    }),
            );
        }
        box_col = box_col.child(strip);
    }

    let members_for_edit = room_members.clone();
    let members_for_keys = room_members;
    let can_post = !s.rooms.draft.text.trim().is_empty() && !s.rooms.action_job.is_pending();
    // The mention popup and recipient strip can arrive above this row. The
    // input's keyed identity includes its parent's path; keep the row too.
    let input_row = row().key("room-composer-input-row")
        .w_full()
        .gap(8.0)
        .center_y()
        .padding(8.0)
        .radius(crate::look::shape::ROOM_SCREEN_VIEW_COMPOSER_INPUT_ROW)
        .fill(p.field)
        .border(1.0, p.hairline)
        .child(
            text_input(&s.rooms.draft, type_::BODY)
                .key("room-composer")
                .label(composer_name)
                .placeholder(placeholder, p.muted)
                .fits_placeholder() // the same box as a conversation's: shell.css:8765
                .color(p.text)
                .grow(1.0)
                .on_edit(|s: &mut State| &mut s.rooms.draft)
                .on_input_change(move |s: &mut State, _| on_room_draft_edit(s, &members_for_edit))
                .on_input_key(move |s: &mut State, event, _| room_mention_key(s, &members_for_keys, event))
                .on_submit(|s: &mut State, _| submit_post(s)),
        )
        .child(
            row().key("room-send").px(10.0).py(6.0)
                .role("button").label(send_name).help(send_help).focusable(can_post).disabled(!can_post)
                .child(crate::look::controls::glyph(l, &crate::look::icons::ARROW_UP, 15.0, Some(p.secondary))
                    .key("room-send-arrow").a11y_hidden())
                .on_press(|s: &mut State| submit_post(s)),
        );

    box_col = box_col.child(input_row);
    // RoomScreen.tsx:1673-1677: the box is empty by now, so a line under it says the post is on its way.
    if s.rooms.sending.is_some() {
        box_col = box_col.child(text("Posting…").key("room-posting").font(l.ty.label).color(p.secondary));
    }
    box_col
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::collections::BTreeMap;

    fn finish_creating_a_room(rt: &mut Runtime<State>) {
        let room = PublicRoom {
            room_id: "room_created".into(),
            name: "Newly created room".into(),
            teammate_ids: vec![],
            created_at: "2026-12-04T09:00:00.000Z".into(),
            posts: vec![],
            tasks: vec![],
        };
        let (ready, result_ready) = std::sync::mpsc::channel();
        rt.state.rooms.action_job.set_waker(std::sync::Arc::new(move || {
            let _ = ready.send(());
        }));
        rt.state.rooms.action_job.request(room, |room| {
            let snapshot = RoomsSnapshot {
                rooms: vec![room.clone()],
                readable: true,
                ..RoomsSnapshot::default()
            };
            Ok(RoomActionOutcome::Created { room, snapshot })
        });
        result_ready.recv_timeout(Duration::from_secs(5)).expect("room job completed");
        rt.update(|s, tx| {
            assert!(poll_at(s, tx, 0));
        });
    }

    fn room_creation_window() -> Runtime<State> {
        let mut s = State::default();
        open_new(&mut s);
        Runtime::new(s, |_, _| col(), (800.0, 600.0), Env::new(true, 1.0))
    }

    // case: App.tsx makeRoom selects the created room while the Rooms screen stays open
    #[test]
    fn a_created_room_replaces_the_creation_form_on_rooms() {
        let mut rt = room_creation_window();
        finish_creating_a_room(&mut rt);
        assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Rooms);
        assert_eq!(rt.state.rooms.active, RoomView::Room("room_created".into()));
    }

    // RoomScreen.tsx create (:527-537) clears the form's error as it tries again: a room made after a refused one
    // leaves no refusal under Create room for the next time the list is open
    #[test]
    fn a_room_made_after_a_refused_one_leaves_no_refusal_under_create_room() {
        let mut rt = room_creation_window();
        let (ready, result_ready) = std::sync::mpsc::channel();
        rt.state.rooms.action_job.set_waker(std::sync::Arc::new(move || {
            let _ = ready.send(());
        }));
        rt.state.rooms.action_job.request((), |()| Err("Rooms could not be saved.".to_owned()));
        result_ready.recv_timeout(Duration::from_secs(5)).expect("room job completed");
        rt.update(|s, tx| {
            assert!(poll_at(s, tx, 0));
        });
        assert_eq!(rt.state.rooms.create_error.as_deref(), Some("Rooms could not be saved."), "the refusal is under the form");
        finish_creating_a_room(&mut rt);
        // "All rooms" in the room's menu.
        rt.update(|s, _| {
            s.rooms.active = RoomView::List;
            open_list(s);
        });
        assert_eq!(rt.state.rooms.create_error, None, "the room was made: no refusal is left for the list's form");
    }

    // case: App.tsx makeRoom remembers the created room without taking the current screen
    #[test]
    fn a_room_created_after_navigation_is_selected_the_next_time_rooms_opens() {
        let mut rt = room_creation_window();
        rt.update(|s, _| crate::home_panel::open_board(s));
        finish_creating_a_room(&mut rt);
        assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Board);
        rt.update(|s, _| open_list(s));
        assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Rooms);
        assert_eq!(rt.state.rooms.active, RoomView::Room("room_created".into()));
    }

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

    fn job107_room_fixture() -> PublicRoom {
        PublicRoom { room_id: "room_fixture".into(), name: "The Library".into(),
            teammate_ids: vec!["tm_wren".into(), "tm_pip".into()], created_at: String::new(),
            posts: Vec::new(), tasks: Vec::new() }
    }

    fn job107_room(s: &State, _: &mut Cx<State>) -> El {
        view_room(s, &job107_room_fixture(), &Palette::new(true), &Look::new(true))
    }

    fn job107_room_window() -> Runtime<State> {
        let mut s = State::default();
        s.teammates = vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")];
        s.rooms.answer_clock_ms = Some(0);
        let mut rt = Runtime::new(s, job107_room, (960., 760.), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn job107_item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
    }

    fn job107_press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    // case: RoomScreen.tsx:932–956,971 — glyphs, spoken toggle state and the context-dependent tooltip.
    #[test]
    fn room_header_speaks_exact_compare_and_more_actions_names_and_toggle_state() {
        let mut rt = job107_room_window();
        let compare = job107_item(&rt, "room-side-by-side");
        assert_eq!((compare.label.as_deref(), compare.help.as_deref()), (Some("Answers side by side"), Some("Answers side by side, to compare them")));
        assert!(rt.find("room-side-by-side-diff").is_some());
        let checked = |rt: &Runtime<State>| {
            let tree = rt.accessibility_tree();
            let (_, node) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("room-side-by-side")).unwrap();
            node.toggled().expect("compare is a toggle button")
        };
        let before = checked(&rt);
        job107_press(&mut rt, "room-side-by-side");
        assert!(rt.state.rooms.side_by_side);
        assert_ne!(checked(&rt), before);
        assert_eq!(job107_item(&rt, "room-side-by-side").help.as_deref(), Some("Answers one under another"));
        let menu = job107_item(&rt, "room-menu-btn");
        assert_eq!((menu.role, menu.label.as_deref(), menu.help.as_deref()), ("button", Some("More actions"), Some("More actions")));
        assert_eq!(menu.expanded, Some(false));
        job107_press(&mut rt, "room-menu-btn");
        assert!(rt.state.rooms.menu_open && rt.find("room-menu").is_some());
        assert_eq!(job107_item(&rt, "room-menu-btn").expanded, Some(true));
        let pop = job107_item(&rt, "room-menu");
        assert_eq!((pop.role, pop.label.as_deref()), ("menu", Some("This room")));
        let choices: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitem" && e.path.starts_with(&pop.path))
            .map(|e| e.label.unwrap_or_default()).collect();
        assert_eq!(choices, ["All rooms", "Rename this room", "Remove this room"]);
        // RoomScreen.tsx:905: the action has the same title on this menu-based route.
        assert_eq!(job107_item(&rt, "room-rename-open").help.as_deref(), Some("Rename this room"));
    }

    // RoomScreen.tsx:949–971 hands its menu to the window (`onMenu`), which draws it over everything. Seen in a real
    // window on 22 Dec: "Add a task" and the first post were drawn over the menu's rows.
    #[test]
    fn the_room_actions_menu_is_drawn_over_the_whole_screen() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-menu-btn");
        let menu = job107_item(&rt, "room-menu").path;
        let all = rt.elements();
        let last_beneath = all.iter().rposition(|e| !e.exiting && !e.path.starts_with(&menu)).unwrap();
        let first_of_menu = all.iter().position(|e| e.path == menu).unwrap();
        assert!(first_of_menu > last_beneath, "{:?} is drawn over the menu", all[last_beneath].key);
        assert!(all[..first_of_menu].iter().any(|e| e.label.as_deref() == Some("Add a task") || e.text.as_deref() == Some("Add a task")));
    }

    // case: RoomScreen.tsx:942–971 — the anchored More actions menu asks before removing, and Escape disarms it.
    #[test]
    fn the_room_actions_menu_asks_before_remove_and_escape_drops_that_confirmation() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-menu-btn");
        assert_eq!(job107_item(&rt, "room-menu").label.as_deref(), Some("This room"));
        let remove = job107_item(&rt, "room-remove-btn");
        assert_eq!((remove.role, remove.label.as_deref(), remove.focusable), ("menuitem", Some("Remove this room"), true));
        job107_press(&mut rt, "room-remove-btn");
        assert_eq!(job107_item(&rt, "room-remove-confirm").label.as_deref(), Some("Remove for good?"));
        assert!(rt.state.rooms.confirming_remove && !rt.state.rooms.change_job.is_pending());
        rt.key(Key::Escape.into());
        rt.frame(0.016);
        assert!(rt.find("room-menu").is_none());
        assert!(!rt.state.rooms.confirming_remove);
        assert!(!rt.state.rooms.change_job.is_pending());
    }

    // RoomScreen.tsx:878–895: opening the rename input puts the keys in it.
    #[test]
    fn job207_room_rename_opens_with_its_actual_input_focused() {
        let mut rt = job107_room_window();
        // The tiny header fixture normally bypasses selection; a real
        // rename must address the loaded active room from that same view.
        rt.update(|s, _| {
            let room = job107_room_fixture();
            s.rooms.active = RoomView::Room(room.room_id.clone());
            s.rooms.rooms = vec![room];
        });
        rt.frame(0.016);
        job107_press(&mut rt, "room-menu-btn");
        job107_press(&mut rt, "room-rename-open");
        assert!(job107_item(&rt, "room-rename-input").focused,
            "Rename puts the keyboard into the newly mounted name");
        rt.key(Key::End.into());
        rt.key(Key::Text("!".into()).into());
        rt.frame(0.016);
        assert_eq!(rt.state.rooms.rename_draft.text, "The Library!");
        assert!(job107_item(&rt, "room-rename-input").focused);
    }

    // case: RoomScreen.tsx:1578–1597,1636–1638 — options at the actual caret, with a role beside the selected teammate.
    #[test]
    fn room_mention_uses_the_mid_draft_caret_and_a_named_listbox_with_role() {
        let mut rt = job107_room_window();
        rt.update(|s, _| {
            s.rooms.draft.replace_text("hi @Wr and another word");
            s.rooms.draft.anchor = 6;
            s.rooms.draft.focus = 6;
        });
        rt.frame(0.016);
        let group = job107_item(&rt, "room-mention-popup");
        assert_eq!((group.role, group.label.as_deref()), ("listbox", Some("Ask someone in The Library")));
        let wren = job107_item(&rt, "room-mention-choice-tm_wren");
        assert_eq!(wren.role, "option");
        assert!(wren.item_selected);
        assert!(rt.find("room-mention-choice-tm_pip").is_none());
        assert!(rt.elements().iter().any(|el| el.path.starts_with(&wren.path) && el.text.as_deref() == Some("Code & Migrations")));
        job107_press(&mut rt, "room-mention-choice-tm_wren");
        assert_eq!(rt.state.rooms.ask_to, ["tm_wren"]);
        assert_eq!((rt.state.rooms.draft.text.as_str(), rt.state.rooms.draft.focus), ("hi and another word", 3));
    }

    // case: RoomScreen.tsx:1606–1652 — removing the last recipient restores the exact post-to-everyone names and tip.
    #[test]
    fn room_recipient_button_says_whom_it_removes_and_restores_the_everyone_submit() {
        let mut rt = job107_room_window();
        rt.update(|s, _| {
            s.rooms.draft.replace_text("Check this.");
            s.rooms.ask_to = vec!["tm_wren".into()];
        });
        rt.frame(0.016);
        assert_eq!(job107_item(&rt, "room-ask-to").label.as_deref(), Some("Asking Wren only"));
        let chip = job107_item(&rt, "room-ask-chip-tm_wren");
        assert_eq!((chip.label.as_deref(), chip.help.as_deref()), (Some("Stop asking Wren"), Some("Only Wren is asked. Remove to ask everyone in The Library.")));
        assert_eq!(job107_item(&rt, "room-composer").label.as_deref(), Some("Ask Wren in The Library"));
        let send = job107_item(&rt, "room-send");
        assert_eq!((send.label.as_deref(), send.help.as_deref()), (Some("Ask Wren"), Some("Ask Wren — Shift+Enter for a new line")));
        assert!(rt.find("room-send-arrow").is_some());
        job107_press(&mut rt, "room-ask-chip-tm_wren");
        assert!(rt.state.rooms.ask_to.is_empty());
        assert_eq!(rt.state.rooms.draft.text, "Check this.");
        assert_eq!(job107_item(&rt, "room-composer").label.as_deref(), Some("Post to The Library"));
        assert_eq!(job107_item(&rt, "room-send").help.as_deref(), Some("Post to The Library — Shift+Enter for a new line"));
    }

    // case: RoomScreen.tsx:1568–1572,1645–1652 — the named arrow submits the room post, not a draft reset.
    #[test]
    fn the_named_room_submit_arrow_dispatches_a_post_and_a_refused_one_gives_its_words_back() {
        let (_temp, store) = crate::org::tests::temp_store();
        let mut rt = job107_room_window();
        let (send, received) = std::sync::mpsc::channel();
        rt.update(|s, _| {
            s.data = Some(store);
            s.rooms.active = RoomView::Room("room_fixture".into());
            s.rooms.draft.replace_text("Check this.");
            s.rooms.action_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
        });
        rt.frame(0.016);
        assert_eq!(job107_item(&rt, "room-send").label.as_deref(), Some("Post to The Library"));
        job107_press(&mut rt, "room-send");
        received.recv_timeout(Duration::from_secs(3)).expect("the arrow dispatched the room post to the local fixture");
        // The box empties at the press (RoomScreen.tsx:564 `setDraftText('')`); a refused post gives the words back (:573).
        assert_eq!(rt.state.rooms.draft.text, "");
        rt.update(|s, tx| { assert!(poll_at(s, tx, 0)); });
        assert!(rt.state.rooms.error.is_some(), "the fixture's missing room refused");
        assert_eq!(rt.state.rooms.draft.text, "Check this.");
    }

    // case: RoomScreen.tsx:1568–1572,1645–1652, main/room-store.ts:350–366 (c29efbfd1).
    #[test]
    fn posting_from_the_room_window_keeps_the_capped_store_readable() {
        let (_temp, store) = crate::org::tests::temp_store();
        let roster = ["tm_job132_missing".into()];
        let first = room_store::create(&store, "First room", &roster).unwrap();
        let last = room_store::create(&store, "Last room", &roster).unwrap();
        let path = store.rooms_json_path().unwrap();
        let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let words = "界".repeat(room_store::MAX_POST_LENGTH);
        let push = |doc: &mut serde_json::Value, n: usize| {
            let room = n % 2;
            doc["rooms"][room]["posts"].as_array_mut().unwrap().push(serde_json::json!({
                "postId": format!("post_job132_{n:03}"),
                "text": words,
                "at": if n == 1 { "2000-01-01T00:00:00.000Z" } else { "2001-01-01T00:00:00.000Z" },
                "missions": {},
            }));
        };
        for i in 0..170 { push(&mut raw, i); }
        let mut n = 170;
        let bytes = loop {
            let bytes = serde_json::to_vec_pretty(&raw).unwrap();
            assert!(bytes.len() < room_store::MAX_FILE_BYTES, "seed fits the reader");
            let mut next = raw.clone();
            push(&mut next, n);
            if serde_json::to_vec_pretty(&next).unwrap().len() >= room_store::MAX_FILE_BYTES {
                break bytes;
            }
            raw = next;
            n += 1;
        };
        std::fs::write(path, bytes).unwrap();

        let mut rt = job107_room_window();
        let (done, receipt) = std::sync::mpsc::channel();
        rt.update(|s, _| {
            s.data = Some(store.clone());
            s.rooms.active = RoomView::Room(first.room_id.clone());
            s.rooms.draft.replace_text(words.clone());
            s.rooms.action_job.set_waker(Arc::new(move || { let _ = done.send(()); }));
        });
        rt.frame(0.016);
        job107_press(&mut rt, "room-send");
        receipt.recv_timeout(Duration::from_secs(8)).expect("the room post answered");
        assert!(rt.state.rooms.action_job.take().unwrap().is_ok(), "the mounted post must be readable");
        let read = room_store::list(&store).expect("the store must read its own write");
        assert_eq!(read.iter().map(|room| &room.room_id).collect::<Vec<_>>(), vec![&first.room_id, &last.room_id]);
        assert_eq!(read[0].posts.len() + read[1].posts.len(), n, "one oldest post was replaced by the newest");
        assert!(!read[1].posts.iter().any(|post| post.post_id == "post_job132_001"));
        assert_eq!(read[0].posts.last().map(|post| post.text.as_str()), Some(words.as_str()));
    }

    // case: RoomScreen.tsx:646–677 — arrows wrap without moving the caret, Enter/Tab pick before posting or leaving the field.
    #[test]
    fn keyboard_room_mentions_wrap_pick_and_keep_focus_in_the_composer() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-composer");
        fn type_mention(rt: &mut Runtime<State>) {
            rt.paste("@");
            rt.frame(0.016);
            assert_eq!((rt.state.rooms.draft.text.as_str(), rt.state.rooms.draft.focus), ("@", 1));
        }
        fn key(rt: &mut Runtime<State>, k: Key) {
            rt.key(k.into());
            rt.frame(0.016);
        }
        #[track_caller]
        fn selected(rt: &Runtime<State>, id: &str) -> Option<bool> {
            let tree = rt.accessibility_tree();
            tree.nodes.iter().find(|(_, node)| node.author_id() == Some(id))
                .unwrap_or_else(|| {
                    let nodes: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("room-mention")))
                        .map(|e| (e.key, e.path, e.rect, e.exiting)).collect();
                    panic!("expected {id} in accessibility tree; options={nodes:?}; ask_to={:?}; draft={:?}; caret={}; option_index={}",
                        rt.state.rooms.ask_to, rt.state.rooms.draft.text, rt.state.rooms.draft.focus, rt.state.rooms.mention_index)
                }).1.is_selected()
        }
        let wren = "room-mention-choice-tm_wren";
        let pip = "room-mention-choice-tm_pip";
        let wash = Look::new(true).c("hover-surface-strong");
        let none = rune::Color::TRANSPARENT;
        type_mention(&mut rt);
        rt.settle_all();
        rt.frame(0.016);
        assert_eq!(selected(&rt, wren), Some(true));
        assert_eq!(selected(&rt, pip), Some(false));
        assert_eq!((job107_item(&rt, wren).fill, job107_item(&rt, pip).fill), (wash, none));
        key(&mut rt, Key::Up);
        assert_eq!(selected(&rt, pip), Some(true));
        assert_eq!(selected(&rt, wren), Some(false));
        rt.settle_all();
        rt.frame(0.016);
        assert_eq!((job107_item(&rt, wren).fill, job107_item(&rt, pip).fill), (none, wash));
        assert_eq!(rt.state.rooms.draft.focus, 1);
        key(&mut rt, Key::Down);
        assert!(job107_item(&rt, "room-mention-choice-tm_wren").item_selected);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.rooms.ask_to, ["tm_wren"]);
        assert_eq!(rt.state.rooms.draft.text, "");
        assert!(!rt.state.rooms.action_job.is_pending(), "a mention is not a post");
        assert!(job107_item(&rt, "room-composer").focused);
        type_mention(&mut rt);
        key(&mut rt, Key::Tab);
        assert_eq!(rt.state.rooms.ask_to, ["tm_wren", "tm_pip"]);
        assert_eq!(rt.state.rooms.draft.focus, 0);
        assert!(job107_item(&rt, "room-composer").focused, "Tab picked a member rather than moving focus");
        key(&mut rt, Key::Backspace);
        assert_eq!(rt.state.rooms.ask_to, ["tm_wren"]);
        type_mention(&mut rt);
        key(&mut rt, Key::Escape);
        assert!(rt.find("room-mention-popup").is_none());
        assert_eq!(rt.state.rooms.draft.text, "@");
        assert_eq!(rt.state.rooms.ask_to, ["tm_wren"]);
        assert!(job107_item(&rt, "room-composer").focused);
    }

    // RoomScreen.tsx:1578–1597,1651: the menu is a sibling of the existing input.
    #[test]
    fn room_mention_popup_keeps_the_mounted_mid_draft_input_identity() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-composer");
        rt.paste("tail");
        rt.frame(0.016);
        for _ in 0..4 { rt.key(Key::Left.into()); rt.frame(0.016); }
        assert_eq!(rt.state.rooms.draft.focus, 0);
        let before = job107_item(&rt, "room-composer").path;
        rt.paste("@Wr");
        rt.frame(0.016);
        // The look-ahead menu must not remount the actual input while typing.
        assert!(rt.find("room-mention-popup").is_some());
        let after = job107_item(&rt, "room-composer");
        assert_eq!(after.path, before, "opening a menu must not replace the input's identity");
        assert!(after.focused);
        assert_eq!((rt.state.rooms.draft.text.as_str(), rt.state.rooms.draft.focus), ("@Wrtail", 3));
        rt.key(Key::Escape.into());
        rt.frame(0.016);
        assert!(rt.find("room-mention-popup").is_none());
        assert_eq!(job107_item(&rt, "room-composer").path, before);
        rt.paste("!");
        rt.frame(0.016);
        assert_eq!((rt.state.rooms.draft.text.as_str(), rt.state.rooms.draft.focus), ("@Wr!tail", 4));
    }

    // case: RoomScreen.tsx:678–680,1651 — plain Enter still posts outside a mention; Shift+Enter adds a line instead.
    #[test]
    fn room_normal_enter_posts_without_a_mention_while_shift_enter_keeps_a_new_line() {
        let (_temp, store) = crate::org::tests::temp_store();
        let mut rt = job107_room_window();
        let (send, received) = std::sync::mpsc::channel();
        rt.update(|s, _| {
            s.data = Some(store);
            s.rooms.active = RoomView::Room("room_fixture".into());
            s.rooms.action_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
        });
        rt.frame(0.016);
        job107_press(&mut rt, "room-composer");
        rt.paste("Check this.");
        rt.frame(0.016);
        rt.key(KeyEvent { key: Key::Enter, mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(0.016);
        assert_eq!(rt.state.rooms.draft.text, "Check this.\n");
        assert!(received.try_recv().is_err() && !rt.state.rooms.action_job.is_pending());
        rt.key(Key::Enter.into());
        rt.frame(0.016);
        received.recv_timeout(Duration::from_secs(3)).expect("Enter, with no mention, dispatched the post");
        assert!(rt.state.rooms.action_job.take().unwrap().is_err(), "the synthetic room is absent in the store");
        assert!(rt.state.rooms.ask_to.is_empty());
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
        crate::pages::show(&mut s, crate::pages::Page::Rooms);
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

    #[inline(never)]
    fn job234_room_geometry_fixture(dark:bool,size:(f32,f32),columns:bool)->Box<Runtime<State>> {
        let mut s=State::default();
        s.teammates=vec![tm("tm_wren","Wren"),tm("tm_pip","Pip")];
        crate::pages::show(&mut s,crate::pages::Page::Rooms);
        s.rooms.active=RoomView::Room("r".into());
        s.rooms.rooms=vec![PublicRoom{
            room_id:"r".into(),name:"Room".into(),teammate_ids:vec!["tm_wren".into(),"tm_pip".into()],
            created_at:"2026-09-27T05:00:00.000Z".into(),tasks:vec![],
            posts:vec![RoomPost{post_id:"post".into(),
                text:"A sufficiently long question about the comparison, with a second sentence to show the wrapping width. ".repeat(3),
                at:"2026-09-27T05:01:00.000Z".into(),missions:BTreeMap::from([("tm_wren".into(),"m1".into()),("tm_pip".into(),"m2".into())]),
                queued:vec![],starting:vec![],refused:BTreeMap::new(),to:vec!["tm_wren".into(),"tm_pip".into()]}],
        }];
        let mut earlier=tr("Pip answered first.","completed");
        earlier.started_at="2026-09-27T05:01:01.000Z".into();
        let mut later=tr("Wren answered second.","completed");
        later.started_at="2026-09-27T05:01:02.000Z".into();
        s.rooms.transcripts=HashMap::from([("m1".into(),later),("m2".into(),earlier)]);
        s.rooms.side_by_side=columns;
        let mut rt=Box::new(Runtime::with_text(s,|s,cx|view(s,&Palette::new(cx.system_dark())),
            size,Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
        rt.frame(0.0);rt.frame(0.016);
        rt
    }

    // RoomScreen.tsx:1003–1015,1235–1292; shell.css:4270–4293,
    // 4465–4470 and 4651–4694. Both themes and both window widths;
    // actual seats, text ink, grouping and a real Reply press.
    #[test]
    fn job234_room_post_bubble_and_answers_are_conversation_geometry() {
        let near=|a:f32,b:f32,what:&str|assert!((a-b).abs()<1.0,"{what}: {a} versus {b}");
        for dark in [true,false] {
            for size in [(1120.0,720.0),(1440.0,900.0)] {
                for columns in [false,true] {
                    let mut rt=job234_room_geometry_fixture(dark,size,columns);
                    let l=Look::new(dark);
                    let post=job107_item(&rt,"room-post-post");
                    let bubble=job107_item(&rt,"room-post-you-post");
                    let words=job107_item(&rt,"room-post-words-post");
                    let caption=job107_item(&rt,"room-post-caption-post");
                    let counts=job107_item(&rt,"room-post-time-post");
                    assert_eq!(post.fill,rune::Color::TRANSPARENT);
                    assert_eq!(post.border_width,0.0);
                    near(bubble.rect[2],post.rect[2]*0.70,"70% cap");
                    near(bubble.rect[0]+bubble.rect[2],post.rect[0]+post.rect[2],"at right");
                    near(words.rect[0]-bubble.rect[0],8.0,"horizontal bubble pad");
                    near(words.rect[1]-bubble.rect[1],6.0,"top bubble pad");
                    near(bubble.rect[1]+bubble.rect[3]-caption.rect[1]-caption.rect[3],6.0,"bottom bubble pad");
                    near(caption.rect[1]-words.rect[1]-words.rect[3],2.0,"caption gap");
                    near(bubble.radius,10.0,"radius card");
                    assert_eq!(bubble.fill,Palette::new(dark).your_bubble);
                    assert_eq!(caption.text_style.unwrap().size,11.5);
                    assert_eq!(caption.text_color,Some(l.c("text-muted")));
                    assert!(caption.text.as_deref().unwrap().starts_with("To Wren and Pip · "));
                    near(caption.rect[0]+caption.rect[2],bubble.rect[0]+bubble.rect[2]-8.0,"caption at trailing edge");
                    // Not merely the box: the actual final ink sits at the
                    // trailing edge. The short caption leaves a wide empty
                    // preceding space in this deliberately long question.
                    let glyphs=rt.instances.iter().filter(|g|{
                        let x=g.rect[0]+g.rect[2]*0.5;
                        let y=g.rect[1]+g.rect[3]*0.5;
                        g.params[1]==rune::render::KIND_GLYPH &&
                            x>=caption.rect[0] && x<=caption.rect[0]+caption.rect[2] &&
                            y>=caption.rect[1] && y<=caption.rect[1]+caption.rect[3]
                    }).collect::<Vec<_>>();
                    assert!(!glyphs.is_empty(),"the caption's real glyphs are drawn");
                    // Actual paint on each end of the caption: names and
                    // separator secondary, the trailing wall clock muted.
                    let has_ink=|g:&rune::render::Instance,ink:rune::Color|
                        [ink.premul(1.0),ink.premul_srgb(1.0)].iter().any(|want|
                            g.fill.iter().zip(want).all(|(a,b)|(a-b).abs()<0.002));
                    let left=glyphs.iter().min_by(|a,b|a.rect[0].total_cmp(&b.rect[0])).unwrap();
                    let right=glyphs.iter().max_by(|a,b|a.rect[0].total_cmp(&b.rect[0])).unwrap();
                    assert!(has_ink(left,l.c("text-secondary")),"the actual To glyphs are secondary");
                    assert!(has_ink(right,l.c("text-muted")),"the actual clock glyphs are muted");
                    let first=glyphs.iter().map(|g|g.rect[0]).fold(f32::INFINITY,f32::min);
                    let last=glyphs.iter().map(|g|g.rect[0]+g.rect[2]).fold(f32::NEG_INFINITY,f32::max);
                    assert!(first>caption.rect[0]+12.0,"the short caption must not start at the left: {first}, {:?}",caption.rect);
                    assert!((last-(caption.rect[0]+caption.rect[2])).abs()<4.0,
                        "the actual last glyph reaches the trailing inset: {last}, {:?}",caption.rect);
                    assert_eq!(counts.text.as_deref(),Some("2 asked · all answered"));
                    let pip=job107_item(&rt,"room-answer-post-tm_pip");
                    let wren=job107_item(&rt,"room-answer-post-tm_wren");
                    assert_eq!(pip.fill,rune::Color::TRANSPARENT);
                    assert_eq!(pip.border,l.c("border-hairline"));
                    let face=job107_item(&rt,"room-answer-face-post-tm_pip");
                    let route=job107_item(&rt,"room-answer-route-post-tm_pip");
                    let acts=job107_item(&rt,"room-answer-actions-post-tm_pip");
                    near(face.rect[2],30.0,"answer face");
                    near(face.rect[3],30.0,"answer face height");
                    near(face.rect[0]-pip.rect[0],7.0,"one rule and 6px inset");
                    assert_eq!(route.text_style.unwrap().size,11.5);
                    assert_eq!(route.text_color,Some(l.c("text-muted")));
                    assert!(route.rect[0]>=face.rect[0]+face.rect[2]);
                    assert!(acts.rect[0]+acts.rect[2]<=pip.rect[0]+pip.rect[2]+1.0,"actions stay in answer");
                    if columns {
                        near(wren.rect[0]-pip.rect[0]-pip.rect[2],8.0,"column gap");
                        near(wren.rect[1],pip.rect[1],"parallel answers");
                        assert!(pip.rect[2]>=320.0);
                        assert!(acts.rect[1]>=face.rect[1]+face.rect[3]);
                    }else {
                        near(wren.rect[1]-pip.rect[1]-pip.rect[3],8.0,"stack gap");
                    }
                    // Real press must retain the same addressed composer road.
                    job107_press(&mut rt,"room-answer-reply-post-tm_pip");
                    assert_eq!(rt.state.rooms.ask_to,vec!["tm_pip".to_owned()]);
                }
            }
        }
    }

    #[test]
    fn job222_room_draws_uncertain_member_as_held_not_waiting(){
        let room=PublicRoom{
            room_id:"room_held".into(),name:"Room".into(),teammate_ids:vec!["tm_pip".into()],
            created_at:"2026-01-01T00:00:00.000Z".into(),tasks:vec![],
            posts:vec![RoomPost{post_id:"held".into(),text:"Question".into(),at:"2026-01-01T00:00:00.000Z".into(),
                missions:BTreeMap::new(),queued:vec![],starting:vec!["tm_pip".into()],refused:BTreeMap::new(),to:vec![]}],
        };
        let rt=Box::new(render_room_texts(room,vec![tm("tm_pip","Pip")],HashMap::new(),false));
        let drawn=job107_item(&rt,"room-post-unconfirmed-held");
        assert_eq!(drawn.text.as_deref(),Some("Pip: Locust could not confirm whether this teammate started. Nothing was started again."));
        assert!(drawn.visible[3]>0.0);
        assert!(!rt.elements().iter().any(|el|el.text.as_deref().is_some_and(|text|text.contains("Waiting for a slot"))));
    }

    fn code_without_comments(src: &str) -> String {
        let end = src.find("#[cfg(test)]").unwrap_or(src.len());
        src[..end]
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // RoomScreen.tsx:579–600: all three answer actions return the keyboard to
    // the room's draft, so the next key becomes part of that post, not a button.
    #[test]
    fn job206_room_answer_actions_put_the_keyboard_in_the_actual_draft() {
        const BUILD: &str = "Build on Wren’s answer above: ";
        const MERGE: &str = "Merge the answers to my last post into one: keep what they agree on, say plainly where they differ, and name whose each part was.";
        for (verb, expected, recipient) in [
            ("reply", "A further thought", Some("tm_wren")),
            ("build", BUILD, None),
            ("merge", MERGE, Some("tm_wren")),
        ] {
            let room = PublicRoom {
                room_id: "room_answer_keys".into(), name: "Room".into(),
                teammate_ids: vec!["tm_wren".into(), "tm_pip".into()],
                created_at: "2026-09-27T05:00:00.000Z".into(),
                posts: vec![RoomPost {
                    post_id: "post".into(), text: "Two approaches".into(),
                    at: "2026-09-27T05:01:00.000Z".into(),
                    missions: BTreeMap::from([("tm_wren".into(), "first".into()), ("tm_pip".into(), "second".into())]),
                    queued: vec![], starting: Vec::new(), refused: BTreeMap::new(), to: vec![],
                }], tasks: vec![],
            };
            let mut rt = render_room_texts(room, vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
                HashMap::from([("first".into(), tr("First answer", "completed")),
                               ("second".into(), tr("Second answer", "completed"))]), false);
            rt.set_viewport((1100.0, 1200.0), 1.0);
            rt.frame(0.016);
            rt.update(|s, _| s.rooms.draft.replace_text("A further thought"));
            rt.frame(0.016);
            let button = format!("room-answer-{verb}-post-tm_wren");
            job107_press(&mut rt, &button);
            assert!(job107_item(&rt, "room-composer").focused, "{verb} puts the keys in the mounted room draft");
            assert_eq!(rt.state.rooms.draft.text, expected, "{verb} prepares the words, not a send");
            assert_eq!(rt.state.rooms.ask_to.first().map(String::as_str), recipient);
            rt.key(Key::End.into());
            rt.key(Key::Text("!".into()).into());
            rt.frame(0.016);
            assert_eq!(rt.state.rooms.draft.text, format!("{expected}!"));
            assert!(!rt.state.rooms.action_job.is_pending());
        }
    }

    // RoomScreen.tsx:1620–1622: removing the recipient returns focus to the
    // same draft, retaining the current selection instead of taking the keys.
    #[test]
    fn job206_room_remove_recipient_returns_the_keys_to_the_draft() {
        let mut rt = job107_room_window();
        rt.update(|s, _| {
            s.rooms.draft.replace_text("word");
            s.rooms.ask_to = vec!["tm_wren".into()];
        });
        rt.frame(0.016);
        job107_press(&mut rt, "room-ask-chip-tm_wren");
        assert!(job107_item(&rt, "room-composer").focused, "removing the tile restores the keyboard");
        assert!(rt.find("room-ask-chip-tm_wren").is_none());
        rt.key(Key::End.into());
        rt.key(Key::Text("!".into()).into());
        rt.frame(0.016);
        assert_eq!(rt.state.rooms.draft.text, "word!");
    }

    // RoomScreen.tsx:1527–1550: the new task's input autofocuses; typing
    // and then Escape cancels the in-progress text rather than saving it.
    #[test]
    fn job206_room_add_task_focuses_and_escape_discards_the_typed_task() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-task-add-open");
        assert!(job107_item(&rt, "room-task-add-input").focused, "Add a task hands focus to its input");
        rt.key(Key::Text("temporary".into()).into());
        rt.frame(0.016);
        assert_eq!(rt.state.rooms.new_task_draft.text, "temporary");
        rt.key(Key::Escape.into());
        rt.frame(0.016);
        assert!(rt.find("room-task-add-input").is_none(), "Escape dismisses the mounted task form");
        assert!(rt.state.rooms.new_task_draft.text.is_empty(), "Escape discards the typed words");
        assert!(!rt.state.rooms.action_job.is_pending(), "nothing was posted");
    }

    // RoomScreen.tsx:1545: whitespace alone cannot enable the mounted submit button.
    #[test]
    fn job208_room_task_add_is_disabled_until_there_are_words() {
        let mut rt = job107_room_window();
        job107_press(&mut rt, "room-task-add-open");
        let disabled = |rt: &Runtime<State>| {
            rt.accessibility_tree().nodes.iter()
                .find(|(_, node)| node.author_id() == Some("room-task-add-submit"))
                .expect("the visible Add control").1.is_disabled()
        };
        assert!(disabled(&rt), "the empty task cannot be submitted");
        job107_press(&mut rt, "room-task-add-submit");
        assert!(rt.find("room-task-add-input").is_some(), "the refused press leaves the editor open");
        assert!(!rt.state.rooms.change_job.is_pending(), "the refused press starts no write");
        job107_press(&mut rt, "room-task-add-input");
        rt.key(Key::Text("  ".into()).into());
        rt.frame(0.016);
        assert!(disabled(&rt), "whitespace is still empty");
        job107_press(&mut rt, "room-task-add-submit");
        assert_eq!(rt.state.rooms.new_task_draft.text, "  ");
        assert!(!rt.state.rooms.change_job.is_pending());
        job107_press(&mut rt, "room-task-add-input");
        rt.key(Key::Text("Check the result".into()).into());
        rt.frame(0.016);
        assert!(!disabled(&rt), "a task with words can be submitted");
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

    // RoomScreen.tsx:269–270 passes every answer to the shared Markdown reader.
    // shell.css:4696–4716 styles its paragraphs with --lc-text-secondary and
    // --lc-space-3, not a clamp, max-height, a fold, or a newline-count cutoff.
    fn whole_room_answer(answer: &str) -> Runtime<State> {
        let room = PublicRoom {
            room_id: "room_whole".into(),
            name: "Whole answers".into(),
            teammate_ids: vec!["tm_pip".into()],
            created_at: "2026-09-27T09:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "whole".into(),
                text: "Explain your approach.".into(),
                at: "2026-09-27T11:58:00.000Z".into(),
                missions: BTreeMap::from([("tm_pip".into(), "m_whole".into())]),
                queued: Vec::new(),
                starting: Vec::new(),
                refused: BTreeMap::new(),
                to: Vec::new(),
            }],
            tasks: Vec::new(),
        };
        let mut rt = render_room_texts(
            room,
            vec![tm("tm_pip", "Pip")],
            HashMap::from([("m_whole".into(), tr(answer, "completed"))]),
            false,
        );
        rt.set_viewport((900.0, 1800.0), 1.0);
        rt.frame(0.016);
        rt
    }

    fn shown_room_answer(rt: &Runtime<State>) -> (rune::ElementInfo, Vec<rune::ElementInfo>) {
        let card = job107_item(rt, "room-answer-whole-tm_pip");
        let elements = rt.elements().into_iter()
            .filter(|el| !el.exiting && el.path.starts_with(&card.path) && el.path != card.path)
            .collect();
        (card, elements)
    }

    // case: has no clamp on it
    // Electron: apps/desktop/src/main/room-answer-is-whole.test.ts:38–41.
    #[test]
    fn a_prose_answer_takes_its_natural_height_without_a_clamp() {
        let first = "Opening sentence. ".to_owned() + &"The details of this technically demanding comparison belong to the reader. ".repeat(18);
        let last = "Final sentence is part of the answer.";
        let rt = whole_room_answer(&format!("{first}\n\n{last}"));
        let (card, elements) = shown_room_answer(&rt);
        let bottom = card.rect[1] + card.rect[3];
        let opening = elements.iter().find(|el| el.text.as_deref().is_some_and(|t| t.starts_with("Opening sentence."))).unwrap();
        let closing = elements.iter().find(|el| el.text.as_deref() == Some(last)).unwrap();
        assert!(opening.rect[3] > closing.rect[3] * 4.0, "the fixture is genuinely long and wraps");
        assert!(
            opening.visible[3] == opening.rect[3] && closing.visible[3] == closing.rect[3]
                && closing.rect[1] + closing.rect[3] <= bottom,
            "the whole answer, including the last paragraph, fits inside its unclamped card"
        );
    }

    // case: offers nothing to open, because nothing is hidden
    // Electron: apps/desktop/src/main/room-answer-is-whole.test.ts:43–49.
    #[test]
    fn a_complete_room_answer_has_no_fold_control() {
        let last = "Here is the complete final paragraph.";
        let answer = format!("{}\n\n{last}", (0..18).map(|i| format!("A full paragraph of the argument, point {i}."))
            .collect::<Vec<_>>().join("\n\n"));
        let rt = whole_room_answer(&answer);
        let (_card, elements) = shown_room_answer(&rt);
        assert!(elements.iter().any(|el| el.text.as_deref() == Some(last) && el.visible[3] > 0.0));
        let controls: Vec<&str> = elements.iter()
            .filter(|el| el.focusable && el.role == "button")
            .filter_map(|el| el.label.as_deref())
            .collect();
        assert_eq!(controls, ["Reply to Pip", "Build on", "Open"], "a whole answer offers no expand or collapse action");
    }

    // case: never counts newlines to decide what to show
    // Electron: apps/desktop/src/main/room-answer-is-whole.test.ts:51–58.
    #[test]
    fn every_markdown_paragraph_is_present_no_matter_its_newline_count() {
        let paragraphs = (0..20).map(|i| format!("Complete paragraph number {i}.")).collect::<Vec<_>>();
        let rt = whole_room_answer(&paragraphs.join("\n\n"));
        let (_, elements) = shown_room_answer(&rt);
        let shown = elements.iter().filter_map(|el| el.text.as_deref())
            .filter(|t| t.starts_with("Complete paragraph number ")).collect::<Vec<_>>();
        let expected = paragraphs.iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(shown, expected, "every Markdown paragraph appears in order without a line-count cutoff");
    }

    // RoomScreen.tsx:504–525, 1077–1089: pressing the face reaches its own answer,
    // clear of the fixed room header, rather than opening another conversation.
    #[test]
    fn job205_room_face_press_lands_its_answer_below_the_header() {
        let room = PublicRoom {
            room_id: "room_jump".into(), name: "Room".into(),
            teammate_ids: vec!["tm_wren".into(), "tm_pip".into()],
            created_at: "2026-09-27T05:00:00.000Z".into(),
            posts: vec![RoomPost {
                post_id: "jump".into(), text: "Two arguments".into(),
                at: "2026-09-27T05:01:00.000Z".into(),
                missions: BTreeMap::from([("tm_wren".into(), "m1".into()), ("tm_pip".into(), "m2".into())]),
                queued: vec![], starting: Vec::new(), refused: BTreeMap::new(), to: vec![],
            }], tasks: vec![],
        };
        let long = (0..40).map(|i| format!("A paragraph of the answer, point {i}.")).collect::<Vec<_>>().join("\n\n");
        let mut rt = render_room_texts(room, vec![tm("tm_wren", "Wren"), tm("tm_pip", "Pip")],
            HashMap::from([("m1".into(), tr(&long, "completed")), ("m2".into(), tr(&long, "completed"))]), false);
        rt.update(|_, tx| tx.scroll_to_instant("room-thread-scroll", 0.0, 0.0));
        rt.frame(0.0);
        let elem = |rt: &Runtime<State>, key: &str| rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap();
        let face = "room-posthead-face-jump-tm_pip";
        let answer = "room-answer-jump-tm_pip";
        let header = elem(&rt, "room-header");
        let pane = elem(&rt, "room-thread-scroll");
        let before = elem(&rt, answer).rect[1];
        assert!(before > pane.rect[1] + pane.rect[3], "answer begins below the viewport");
        let (x, y) = rt.find(face).unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let moving = elem(&rt, answer).rect[1];
        assert!(moving < before && moving > pane.rect[1] + 2.0, "smooth travel, not a jump: {moving}");
        for _ in 0..60 { rt.frame(0.05); }
        let landed = elem(&rt, answer);
        assert!(landed.rect[1] >= header.rect[1] + header.rect[3] - 1.0, "header cannot cover the answer");
        let sticky = elem(&rt, "room-posthead-jump");
        assert!((sticky.rect[1] - pane.rect[1]).abs() < 2.0 && sticky.stuck > 0.0, "post index itself is held at viewport top");
        assert!(landed.rect[1] >= sticky.rect[1] + sticky.rect[3] - 1.0, "sticky index cannot cover the answer");
        assert!((landed.rect[1] - pane.rect[1] - ROOM_POSTHEAD_HEIGHT).abs() < 2.0, "own answer reaches the start of the room's viewport");
        assert!(landed.visible[3] > 0.0);
        let face_node = elem(&rt, face);
        assert!((face_node.rect[2]-26.0).abs()<1.0, "referee postFace26");
        let mark=elem(&rt, "room-posthead-pip-jump-tm_pip");
        assert_eq!((mark.rect[2], mark.rect[3]), (7.0,7.0));
        assert_eq!(mark.fill, crate::look::controls::Look::of(&Palette::new(true)).c("green"));
        assert_eq!(sticky.rect[3], 38.0);
        assert_eq!(sticky.fill, crate::look::controls::Look::of(&Palette::new(true)).c("bg-terminal"));
        assert!(face_node.focusable && face_node.focused, "face keeps its real button focus");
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
                starting: Vec::new(),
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
                    starting: Vec::new(),
                    refused: BTreeMap::new(),
                    to: Vec::new(),
                },
                RoomPost {
                    post_id: "post_wren".into(),
                    text: "Wren, say more.".into(),
                    at: "2026-09-26T05:02:00.000Z".into(),
                    missions: BTreeMap::from([("tm_wren".into(), "m3".into())]),
                    queued: Vec::new(),
                    starting: Vec::new(),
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

    mod room_absent_electron_cases { include!("room_absent_electron_cases.rs"); }
    mod room_followup_electron_cases { include!("room_followup_electron_cases.rs"); }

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
                starting: Vec::new(),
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
        assert!(els.iter().filter_map(|e| e.text.as_deref()).any(|t| t == "TASKS · 1 of 2 done"));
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
                starting: Vec::new(),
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

    fn assert_room_card_text(ids: &[&str], created_at: &str, posted_at: &[&str], expected: &str) {
        let mut s = State::default();
        s.teammates = vec![tm("a", "Atlas"), tm("q", "Quill"), tm("w", "Wren"), tm("m", "Marlow")];
        let posts = posted_at.iter().enumerate().map(|(i, at)| RoomPost {
            post_id: format!("p{i}"),
            text: "Hello".into(),
            at: (*at).into(),
            missions: BTreeMap::new(),
            queued: Vec::new(),
            starting: Vec::new(),
            refused: BTreeMap::new(),
            to: Vec::new(),
        }).collect();
        s.rooms.rooms = vec![PublicRoom {
            room_id: "names".into(),
            name: "Known teammates".into(),
            teammate_ids: ids.iter().map(|id| (*id).into()).collect(),
            created_at: created_at.into(),
            posts,
            tasks: Vec::new(),
        }];
        let mut rt = Runtime::new(s, |s, _| {
            let now = DateTime::parse_from_rfc3339("2026-09-27T12:00:00.000Z").unwrap().timestamp_millis();
            view_list_at(s, &Palette::new(true), &Look::new(true), now)
        }, (1100.0, 960.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let card = job107_item(&rt, "room-list-card-names");
        let labels = rt.elements().into_iter().filter(|e| e.path.starts_with(&card.path))
            .filter_map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(labels, ["Known teammates", expected], "the real room card paints the original roster and relative date line");
    }

    // case: names the members, counts the posts, and says how long since the last
    // Electron: apps/desktop/src/renderer/src/room-card-names-who.test.tsx:20–23.
    #[test]
    fn the_room_card_names_people_and_dates_the_last_post() {
        assert_room_card_text(&["a", "q"], "2026-09-26T12:00:00.000Z",
            &["2026-09-27T11:58:00.000Z"], "Atlas · Quill · 1 post · 2m");
        assert_room_card_text(&["a", "q"], "2026-09-26T12:00:00.000Z",
            &["2026-09-27T11:50:00.000Z", "2026-09-27T11:58:00.000Z"], "Atlas · Quill · 2 posts · 2m");
    }

    // case: says nothing has been posted, and dates a new room by its making
    // Electron: apps/desktop/src/renderer/src/room-card-names-who.test.tsx:25–28.
    #[test]
    fn the_empty_room_card_shows_its_creation_age() {
        assert_room_card_text(&["a"], "2026-09-27T09:00:00.000Z", &[],
            "Atlas · nothing posted yet · 3h");
    }

    // case: names two and counts the rest past three
    // Electron: apps/desktop/src/renderer/src/room-card-names-who.test.tsx:30–33;
    // RoomScreen.tsx:77–83 skips names no longer on the roster before deciding.
    #[test]
    fn the_room_card_abbreviates_only_more_than_three_known_members() {
        let created = "2026-09-27T11:00:00.000Z";
        assert_room_card_text(&["a", "q", "w", "m"], created, &[],
            "Atlas · Quill +2 · nothing posted yet · 1h");
        assert_room_card_text(&["former", "a", "q", "w"], created, &[],
            "Atlas · Quill · Wren · nothing posted yet · 1h");
        assert_room_card_text(&["former"], created, &[], "nothing posted yet · 1h");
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
                starting: Vec::new(),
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
        // RoomScreen.tsx:1272,1279,1284: all three actions explain the next post.
        for (action, expected) in [
            ("reply", "Put your next post to Wren only"),
            ("build", "Your next post, to everyone, building on Wren’s answer"),
            ("merge", "Your next post, to Wren only: merge the answers into one"),
        ] {
            assert_eq!(job107_item(&rt_done, &format!("room-answer-{action}-post_1-tm_wren")).help.as_deref(), Some(expected));
        }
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
#[path = "narrow_headers_tests.rs"]
mod narrow_headers_tests;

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
#[path = "room_composer_tests.rs"]
mod room_composer_tests;

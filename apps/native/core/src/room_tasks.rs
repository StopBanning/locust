//! Room run-end orchestration (`main/room-tasks.ts`):
//! drain queued room members as run slots free up, emit completion notices,
//! and apply `<locust-task>` blocks from finished replies to the room board.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::briefing::PeerEntry;
use crate::peer_exchange::{Recipient, recipient_of};
use crate::peer_share::parse_share_blocks;
use crate::room_store::{
    ApplyTaskOpsResult, PublicRoom, RoomPost, RoomTaskRequest, RosterEntry, TaskActor,
};
use crate::room_task::{
    ClaimCandidateTask, RosterNameRef, TaskOp, parse_task_blocks, row_to_claim_at_start,
};

/// Never start more than this many waiting room members on one run ending (`MAX_DRAIN_PER_RUN`).
pub const MAX_DRAIN_PER_RUN: usize = 8;

/// The waiting members being started, by (scope, post, member). An end that
/// visits a held claim leaves a wake for its owner instead of starting twice.
type ClaimKey = (String, String, String);
struct Openings {
    claims: BTreeMap<ClaimKey, bool>,
    early_ends: BTreeMap<String, Vec<String>>,
}

impl Openings {
    fn has_claims(&self, scope: &str) -> bool {
        self.claims.keys().any(|(owner, _, _)| owner == scope)
    }
}

static STARTING: Mutex<Openings> = Mutex::new(Openings {
    claims: BTreeMap::new(),
    early_ends: BTreeMap::new(),
});

/// One waiting member, claimed until its start is recorded or it is left queued.
struct QueuedClaim(Option<ClaimKey>);

impl QueuedClaim {
    /// Retry a Busy/NoSlot only if an end overlapped this attempt. Deciding
    /// to stop and releasing the claim are atomic with a drain leaving a wake.
    fn retry_or_release(&mut self) -> bool {
        let mut starting = crate::invariants::lock(&STARTING);
        let key = self.0.as_ref().expect("active room claim");
        if std::mem::take(starting.claims.get_mut(key).expect("held room claim")) {
            return true;
        }
        starting.claims.remove(key);
        self.0 = None;
        false
    }
}

impl Drop for QueuedClaim {
    fn drop(&mut self) {
        if let Some(key) = &self.0 {
            crate::invariants::lock(&STARTING).claims.remove(key);
        }
    }
}

#[cfg(test)]
fn claim_queued(scope: &str, post_id: &str, teammate_id: &str) -> Option<QueuedClaim> {
    claim_member(scope, post_id, teammate_id, false)
}

fn claim_member(scope: &str, post_id: &str, teammate_id: &str, from_end: bool) -> Option<QueuedClaim> {
    use std::collections::btree_map::Entry;
    let key = (scope.to_owned(), post_id.to_owned(), teammate_id.to_owned());
    match crate::invariants::lock(&STARTING).claims.entry(key.clone()) {
        Entry::Occupied(mut claim) => {
            if from_end {
                *claim.get_mut() = true;
            }
            None
        }
        Entry::Vacant(claim) => {
            claim.insert(false);
            Some(QueuedClaim(Some(key)))
        }
    }
}

/// Keep the claim across the host start and its receipt write, never the mutex.
/// The caller re-reads the queue on every attempt. Ordinary room posts never
/// generate synthetic wakes, and an idle Busy/NoSlot does not spin.
pub(crate) fn start_claimed<E>(
    scope: &str,
    post_id: &str,
    teammate_id: &str,
    from_end: bool,
    mut start_and_record: impl FnMut() -> Result<Option<StartMemberOutcome>, E>,
    mut finish_end: impl FnMut(&str),
) -> Result<Option<StartMemberOutcome>, E> {
    let Some(mut claim) = claim_member(scope, post_id, teammate_id, from_end) else {
        return Ok(None);
    };
    let result = loop {
        let result = start_and_record();
        if !matches!(result, Ok(Some(StartMemberOutcome::Busy | StartMemberOutcome::NoSlot)))
            || !claim.retry_or_release()
        {
            break result;
        }
    };
    drop(claim);
    let early = {
        let mut starts = crate::invariants::lock(&STARTING);
        if starts.has_claims(scope) {
            Vec::new()
        } else {
            starts.early_ends.remove(scope).unwrap_or_default()
        }
    };
    for id in early {
        finish_end(&id);
    }
    result
}

/// A run may end before its start receipt names its room. No durable read
/// under the claim lock: either hold now, or read afresh after all writers
/// that could have opened this run have released their claims.
fn hold_early_end(scope: &str, mission_id: &str) -> bool {
    let mut starts = crate::invariants::lock(&STARTING);
    if !starts.has_claims(scope) {
        return false;
    }
    let ends = starts.early_ends.entry(scope.to_owned()).or_default();
    if !ends.iter().any(|id| id == mission_id) {
        ends.push(mission_id.to_owned());
    }
    true
}

/// Read again under the claim: a member another path already started (or refused) is not started twice.
pub fn still_queued(rooms: &[PublicRoom], room_id: &str, post_id: &str, teammate_id: &str) -> bool {
    rooms
        .iter()
        .find(|room| room.room_id == room_id)
        .and_then(|room| room.posts.iter().find(|post| post.post_id == post_id))
        .is_some_and(|post| post.queued.iter().any(|id| id == teammate_id)
            && !post.starting.iter().any(|id|id==teammate_id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMissionLocation {
    pub room: PublicRoom,
    pub teammate_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomNotice {
    pub room_id: String,
    pub room_name: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMemberInfo {
    pub teammate_id: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionOutcomeRecord {
    pub phase: String,
    pub final_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartMemberOutcome {
    Started { mission_id: String },
    NoSlot,
    Busy,
    /// The call might have started a member. Its durable reservation stays.
    Unknown,
    Refused { message: String },
}

pub trait RoomTasksHost {
    /// Whose rooms these are, for `claim_queued`: the data folder.
    fn claim_scope(&self) -> String;
    fn list_rooms(&self) -> Result<Vec<PublicRoom>, String>;
    fn list_teammates(&self) -> Result<Vec<RoomMemberInfo>, String>;
    fn start_queued_member(
        &self,
        room: &PublicRoom,
        teammate_id: &str,
        post: &RoomPost,
    ) -> StartMemberOutcome;
    fn mark_start_queued(
        &self,
        room_id: &str,
        post_id: &str,
        teammate_id: &str,
        mission_id: &str,
    ) -> Result<(), String>;
    fn mark_refuse_queued(
        &self,
        room_id: &str,
        post_id: &str,
        teammate_id: &str,
        message: &str,
    ) -> Result<(), String>;
    fn assign_task_at_start(
        &self,
        request: RoomTaskRequest,
    ) -> Result<(), String>;
    fn get_mission(&self, mission_id: &str) -> Result<Option<MissionOutcomeRecord>, String>;
    fn apply_task_ops(
        &self,
        room_id: &str,
        ops: &[TaskOp],
        actor: &TaskActor<'_>,
        roster: &[RosterEntry<'_>],
    ) -> Result<ApplyTaskOpsResult, String>;
    fn notify(&self, notice: RoomNotice);
}

/// Which room and teammate started `mission_id`, if any (`roomMissionOf`).
pub fn room_mission_of(rooms: &[PublicRoom], mission_id: &str) -> Option<RoomMissionLocation> {
    for room in rooms {
        for post in &room.posts {
            for (teammate_id, id) in &post.missions {
                if id == mission_id {
                    return Some(RoomMissionLocation {
                        room: room.clone(),
                        teammate_id: teammate_id.clone(),
                    });
                }
            }
        }
    }
    None
}

fn phase_is_ended(phase: &str) -> bool {
    matches!(phase, "completed" | "failed" | "cancelled")
}

/// Claim an unambiguous named row at start without letting an assignment failure undo a started run.
pub fn try_claim_row_at_start<F>(
    post_text: &str,
    room: &PublicRoom,
    roster: &[RoomMemberInfo],
    started_teammate_id: &str,
    assign_fn: F,
) where
    F: FnOnce(RoomTaskRequest) -> Result<(), String>,
{
    let task_refs: Vec<ClaimCandidateTask<'_>> = room
        .tasks
        .iter()
        .map(|t| ClaimCandidateTask {
            task_id: &t.task_id,
            text: &t.text,
            state: &t.state,
            owner_id: t.owner_id.as_deref(),
        })
        .collect();
    let member_refs: Vec<RosterNameRef<'_>> = roster
        .iter()
        .filter(|m| room.teammate_ids.contains(&m.teammate_id))
        .map(|m| RosterNameRef {
            teammate_id: &m.teammate_id,
            name: &m.name,
        })
        .collect();
    if let Some(task_id) = row_to_claim_at_start(post_text, &task_refs, &member_refs, started_teammate_id)
    {
        let _ = assign_fn(RoomTaskRequest::Assign {
            room_id: room.room_id.clone(),
            task_id: task_id.to_owned(),
            owner_id: Some(started_teammate_id.to_owned()),
        });
    }
}

/// A slot is free, regardless of whose run released it. Side questions
/// do not supply a mission to finish: never read their reply or task blocks.
pub fn on_slot_released<H: RoomTasksHost>(host: &H) {
    if let Ok(rooms) = host.list_rooms() {
        drain_queued(host, &rooms);
    }
}

fn drain_queued<H: RoomTasksHost>(host: &H, rooms: &[PublicRoom]) {
    // 1. Drain queued room members in room/post/member order.
    let has_queued = rooms
        .iter()
        .any(|room| room.posts.iter().any(|post| !post.queued.is_empty()));
    if has_queued {
        let mut started = 0usize;
        let roster = host.list_teammates().unwrap_or_default();
        'drain: for room in rooms {
            for post in &room.posts {
                for teammate_id in &post.queued {
                    if started >= MAX_DRAIN_PER_RUN {
                        break 'drain;
                    }
                    // Re-read under the claim; the list above can be stale.
                    let result = start_claimed(&host.claim_scope(), &post.post_id, teammate_id, true, || {
                        // They start with the room as it is now, its board included.
                        let now = host.list_rooms().unwrap_or_default();
                        if !still_queued(&now, &room.room_id, &post.post_id, teammate_id) {
                            return Ok::<_, ()>(None);
                        }
                        let Some(room) = now.iter().find(|entry| entry.room_id == room.room_id) else {
                            return Ok(None);
                        };
                        let outcome = host.start_queued_member(room, teammate_id, post);
                        match &outcome {
                            StartMemberOutcome::NoSlot | StartMemberOutcome::Busy => {}
                            StartMemberOutcome::Unknown => {
                                host.notify(RoomNotice { room_id: room.room_id.clone(), room_name: room.name.clone(), message: String::new() });
                            }
                            StartMemberOutcome::Refused { message } => {
                                let _ = host.mark_refuse_queued(
                                    &room.room_id,
                                    &post.post_id,
                                    teammate_id,
                                    message,
                                );
                                host.notify(RoomNotice {
                                    room_id: room.room_id.clone(),
                                    room_name: room.name.clone(),
                                    message: String::new(),
                                });
                            }
                            StartMemberOutcome::Started { mission_id } => {
                                if host
                                    .mark_start_queued(
                                        &room.room_id,
                                        &post.post_id,
                                        teammate_id,
                                        mission_id,
                                    )
                                    .is_ok()
                                {
                                    try_claim_row_at_start(
                                        &post.text,
                                        room,
                                        &roster,
                                        teammate_id,
                                        |req| host.assign_task_at_start(req),
                                    );
                                    host.notify(RoomNotice {
                                        room_id: room.room_id.clone(),
                                        room_name: room.name.clone(),
                                        message: String::new(),
                                    });
                                }
                            }
                        }
                        Ok(Some(outcome))
                    }, |ended| finish_room_end(host, ended));
                    match result {
                        Ok(Some(StartMemberOutcome::NoSlot)) => break 'drain,
                        Ok(Some(StartMemberOutcome::Started { .. })) => started += 1,
                        _ => {}
                    }
                }
            }
        }
    }
}

pub fn on_run_ended<H: RoomTasksHost>(host: &H, ended_mission_id: &str) {
    // The board moves before anybody waiting starts, or they would do again what this reply says is done (Electron
    // starts them first). A run whose start is still being written down has no room to find yet: its end is held for
    // that start to finish, and only the work that needs the receipt waits.
    let held = hold_early_end(&host.claim_scope(), ended_mission_id);
    if !held {
        apply_board(host, ended_mission_id);
    }
    if let Ok(rooms) = host.list_rooms() {
        drain_queued(host, &rooms);
    }
    // Said after the drain, or it would call someone waiting who has just started.
    if !held {
        say_who_answered(host, ended_mission_id);
    }
}

pub(crate) fn finish_room_end<H: RoomTasksHost>(host: &H, ended_mission_id: &str) {
    apply_board(host, ended_mission_id);
    say_who_answered(host, ended_mission_id);
}

fn say_who_answered<H: RoomTasksHost>(host: &H, ended_mission_id: &str) {
    let Ok(rooms) = host.list_rooms() else { return };
    let Some(found) = room_mission_of(&rooms, ended_mission_id) else {
        return;
    };
    let post = found
        .room
        .posts
        .iter()
        .find(|entry| entry.missions.values().any(|id| id == ended_mission_id));

    if !matches!(host.get_mission(ended_mission_id), Ok(Some(_))) {
        return;
    }

    if let Some(post) = post {
        let mut all_done = true;
        for id in post.missions.values() {
            if id == ended_mission_id {
                continue;
            }
            match host.get_mission(id) {
                Ok(Some(other)) if phase_is_ended(&other.phase) => {}
                _ => {
                    all_done = false;
                    break;
                }
            }
        }
        let waiting = post.queued.len();
        // A post to part of the room asked only them.
        let (asked, everyone) = if post.to.is_empty() {
            (&found.room.teammate_ids, "Everyone")
        } else {
            (&post.to, "Everyone asked")
        };
        let missing = asked
            .iter()
            .filter(|id| !post.missions.contains_key(*id) && !post.queued.contains(*id))
            .count();
        // Someone whose start is not settled yet is neither waiting nor missing: their own end says it.
        if all_done && post.starting.is_empty() && post.missions.len() > 1 {
            let answered = post.missions.len();
            let total = asked.len();
            let message = if waiting > 0 {
                format!(
                    "{answered} of {total} in {} answered; {waiting} still waiting for a slot.",
                    found.room.name
                )
            } else if missing == 0 {
                format!("{everyone} in {} has answered.", found.room.name)
            } else {
                format!(
                    "{answered} of {total} in {} answered; {missing} never started.",
                    found.room.name
                )
            };
            host.notify(RoomNotice {
                room_id: found.room.room_id.clone(),
                room_name: found.room.name.clone(),
                message,
            });
        }
    }

}

/// Apply any `<locust-task>` blocks from the finished final reply.
fn apply_board<H: RoomTasksHost>(host: &H, ended_mission_id: &str) {
    let Ok(rooms) = host.list_rooms() else { return };
    let Some(found) = room_mission_of(&rooms, ended_mission_id) else {
        return;
    };
    let Ok(Some(MissionOutcomeRecord { final_text: Some(text), .. })) = host.get_mission(ended_mission_id) else {
        return;
    };
    let ops = parse_task_blocks(&text);
    if ops.is_empty() {
        return;
    }
    let roster = host.list_teammates().unwrap_or_default();
    let actor_name = roster
        .iter()
        .find(|entry| entry.teammate_id == found.teammate_id)
        .map(|entry| entry.name.as_str())
        .unwrap_or(&found.teammate_id);
    // A message reaches somebody by name or by role, and it is a note to them either way.
    let entry = |member: &RoomMemberInfo| PeerEntry {
        teammate_id: member.teammate_id.clone(),
        name: member.name.clone(),
        role: member.role.clone(),
    };
    let noted_to: Vec<String> = match roster.iter().find(|member| member.teammate_id == found.teammate_id) {
        Some(me) => {
            let others: Vec<PeerEntry> = roster.iter().filter(|member| member.teammate_id != me.teammate_id).map(entry).collect();
            parse_share_blocks(&text)
                .into_iter()
                .filter_map(|block| match recipient_of(&block.to, &entry(me), &others) {
                    Recipient::Teammate(to) => Some(to.teammate_id.clone()),
                    _ => None,
                })
                .collect()
        }
        None => Vec::new(),
    };
    let actor = TaskActor {
        teammate_id: &found.teammate_id,
        name: actor_name,
        mission_id: ended_mission_id,
        noted_to: Some(&noted_to),
    };
    let roster_refs: Vec<RosterEntry<'_>> = roster
        .iter()
        .map(|m| RosterEntry {
            teammate_id: &m.teammate_id,
            name: &m.name,
        })
        .collect();
    if let Ok(res) = host.apply_task_ops(&found.room.room_id, &ops, &actor, &roster_refs)
        && (!res.changed.is_empty() || !res.refused.is_empty())
    {
        let mut parts = res.changed;
        parts.extend(res.refused);
        host.notify(RoomNotice {
            room_id: found.room.room_id.clone(),
            room_name: found.room.name.clone(),
            message: parts.join(" "),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    struct FakeHost {
        scope: String,
        /// A member whose start ends another run at once (its end drains the queue before this start is marked).
        reenter_on: RefCell<Option<String>>,
        busy_as_end_arrives: RefCell<Option<StartMemberOutcome>>,
        end_before_receipt: RefCell<Option<String>>,
        rooms: RefCell<Vec<PublicRoom>>,
        teammates: Vec<RoomMemberInfo>,
        missions: RefCell<BTreeMap<String, Option<MissionOutcomeRecord>>>,
        started: RefCell<Vec<String>>,
        /// The rows each started member was given that were not done yet.
        open_rows: RefCell<Vec<Vec<String>>>,
        fail_start_queued: RefCell<bool>,
        start_writes: RefCell<Vec<(String, String)>>,
        start_outcomes: RefCell<BTreeMap<String, StartMemberOutcome>>,
        notices: RefCell<Vec<RoomNotice>>,
        ops_calls: RefCell<Vec<(String, Vec<TaskOp>, String)>>,
    }

    impl FakeHost {
        fn new(rooms: Vec<PublicRoom>) -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            Self {
                scope: format!("fake-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
                reenter_on: RefCell::new(None),
                busy_as_end_arrives: RefCell::new(None),
                end_before_receipt: RefCell::new(None),
                rooms: RefCell::new(rooms),
                teammates: vec![
                    RoomMemberInfo {
                        teammate_id: "tm_wren".into(),
                        name: "Wren".into(),
                        role: String::new(),
                    },
                    RoomMemberInfo {
                        teammate_id: "tm_booty".into(),
                        name: "Booty".into(),
                        role: String::new(),
                    },
                    RoomMemberInfo {
                        teammate_id: "tm_ash".into(),
                        name: "Ash".into(),
                        role: String::new(),
                    },
                    RoomMemberInfo {
                        teammate_id: "tm_quill".into(),
                        name: "Quill".into(),
                        role: String::new(),
                    },
                ],
                missions: RefCell::new(BTreeMap::new()),
                started: RefCell::new(Vec::new()),
                open_rows: RefCell::new(Vec::new()),
                fail_start_queued: RefCell::new(false),
                start_writes: RefCell::new(Vec::new()),
                start_outcomes: RefCell::new(BTreeMap::new()),
                notices: RefCell::new(Vec::new()),
                ops_calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl RoomTasksHost for FakeHost {
        fn claim_scope(&self) -> String {
            self.scope.clone()
        }
        fn list_rooms(&self) -> Result<Vec<PublicRoom>, String> {
            Ok(self.rooms.borrow().clone())
        }
        fn list_teammates(&self) -> Result<Vec<RoomMemberInfo>, String> {
            Ok(self.teammates.clone())
        }
        fn start_queued_member(
            &self,
            room: &PublicRoom,
            teammate_id: &str,
            _post: &RoomPost,
        ) -> StartMemberOutcome {
            self.started.borrow_mut().push(teammate_id.to_owned());
            self.open_rows
                .borrow_mut()
                .push(room.tasks.iter().filter(|task| task.state != "done").map(|task| task.text.clone()).collect());
            let busy = self.busy_as_end_arrives.borrow_mut().take();
            if let Some(busy) = busy {
                on_run_ended(self, "m_released_slot");
                return busy;
            }
            let ended = self.end_before_receipt.borrow_mut().take();
            if let Some(ended) = ended {
                on_run_ended(self, &ended);
            }
            let reenter = self.reenter_on.borrow().as_deref() == Some(teammate_id);
            if reenter {
                self.reenter_on.borrow_mut().take();
                on_run_ended(self, "m_finished_at_once");
            }
            self.start_outcomes
                .borrow()
                .get(teammate_id)
                .cloned()
                .unwrap_or_else(|| StartMemberOutcome::Started {
                    mission_id: format!("m_{teammate_id}"),
                })
        }
        fn mark_start_queued(
            &self,
            room_id: &str,
            post_id: &str,
            teammate_id: &str,
            mission_id: &str,
        ) -> Result<(), String> {
            self.start_writes.borrow_mut().push((teammate_id.to_owned(), mission_id.to_owned()));
            if *self.fail_start_queued.borrow() {
                return Err("write failed".into());
            }
            for room in self.rooms.borrow_mut().iter_mut() {
                if room.room_id == room_id {
                    for post in room.posts.iter_mut() {
                        if post.post_id == post_id {
                            post.queued.retain(|id| id != teammate_id);
                            post.missions
                                .insert(teammate_id.to_owned(), mission_id.to_owned());
                        }
                    }
                }
            }
            Ok(())
        }
        fn mark_refuse_queued(
            &self,
            room_id: &str,
            post_id: &str,
            teammate_id: &str,
            message: &str,
        ) -> Result<(), String> {
            for room in self.rooms.borrow_mut().iter_mut() {
                if room.room_id == room_id {
                    for post in room.posts.iter_mut() {
                        if post.post_id == post_id {
                            post.queued.retain(|id| id != teammate_id);
                            post.refused.insert(teammate_id.to_owned(), message.to_owned());
                        }
                    }
                }
            }
            Ok(())
        }
        fn assign_task_at_start(&self, _request: RoomTaskRequest) -> Result<(), String> {
            Ok(())
        }
        fn get_mission(&self, mission_id: &str) -> Result<Option<MissionOutcomeRecord>, String> {
            Ok(self
                .missions
                .borrow()
                .get(mission_id)
                .cloned()
                .flatten())
        }
        fn apply_task_ops(
            &self,
            room_id: &str,
            ops: &[TaskOp],
            actor: &TaskActor<'_>,
            _roster: &[RosterEntry<'_>],
        ) -> Result<ApplyTaskOpsResult, String> {
            self.ops_calls.borrow_mut().push((
                room_id.to_owned(),
                ops.to_vec(),
                actor.teammate_id.to_owned(),
            ));
            for room in self.rooms.borrow_mut().iter_mut().filter(|room| room.room_id == room_id) {
                for task in room.tasks.iter_mut() {
                    if ops.iter().any(|op| matches!(op, TaskOp::Done { text } if *text == task.text)) {
                        task.state = "done".into();
                    }
                }
            }
            Ok(ApplyTaskOpsResult {
                changed: ops
                    .iter()
                    .map(|o| format!("{} did {}", actor.name, o.kind_str()))
                    .collect(),
                refused: Vec::new(),
            })
        }
        fn notify(&self, notice: RoomNotice) {
            self.notices.borrow_mut().push(notice);
        }
    }

    fn make_room(members: &[&str], posts: Vec<RoomPost>) -> PublicRoom {
        PublicRoom {
            room_id: "room_release".into(),
            name: "Release".into(),
            teammate_ids: members.iter().map(|s| (*s).to_owned()).collect(),
            created_at: "2026-09-24T12:00:00.000Z".into(),
            posts,
            tasks: Vec::new(),
        }
    }

    fn make_post(id: &str, missions: &[(&str, &str)], queued: &[&str]) -> RoomPost {
        RoomPost {
            post_id: id.into(),
            text: "Ship it".into(),
            at: "2026-09-24T12:00:00.000Z".into(),
            missions: missions
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect(),
            queued: queued.iter().map(|s| (*s).to_owned()).collect(),
            starting: Vec::new(),
            refused: BTreeMap::new(),
            to: Vec::new(),
        }
    }

    #[test]
    fn side_slot_wake_starts_waiters_without_finishing_any_room_mission() {
        // Electron room-tasks.ts:75–100: every end drains the shared queue
        // before reading an ended room mission. A side has no room mission.
        let room = make_room(
            &["tm_wren", "tm_booty"],
            vec![make_post("post_old", &[("tm_wren", "m_private")], &[]),
                 make_post("post_waiting", &[], &["tm_booty"])],
        );
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert("m_private".into(), Some(MissionOutcomeRecord {
            phase: "completed".into(),
            final_text: Some("<locust-task>
new :: Hidden task
</locust-task>".into()),
        }));
        on_slot_released(&host);
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty"]);
        assert_eq!(host.start_writes.borrow().len(), 1);
        assert!(host.ops_calls.borrow().is_empty(), "the wake is not a named room ending");
        assert!(host.notices.borrow().iter().all(|notice| notice.message.is_empty()));
    }

    #[test]
    fn a_side_frees_the_slot_during_an_in_flight_room_admission() {
        let room = make_room(&["tm_wren"], vec![make_post("post_waiting", &[], &["tm_wren"])]);
        let host = FakeHost::new(vec![room]);
        let mut attempts = 0;
        let scope = host.claim_scope();
        let answer = start_claimed(&scope, "post_waiting", "tm_wren", false, || {
            attempts += 1;
            if attempts == 1 {
                // The side's end overlaps the admission's NoSlot answer.
                // The claimed waiter gets one wake, not another concurrent start.
                on_slot_released(&host);
                Ok::<_, ()>(Some(StartMemberOutcome::NoSlot))
            } else {
                host.mark_start_queued("room_release", "post_waiting", "tm_wren", "m_wren").unwrap();
                Ok(Some(StartMemberOutcome::Started { mission_id: "m_wren".into() }))
            }
        }, |_| panic!("a side wake must not supply an ended mission")).unwrap();
        assert_eq!(answer, Some(StartMemberOutcome::Started { mission_id: "m_wren".into() }));
        assert_eq!(attempts, 2);
        assert!(host.started.borrow().is_empty(), "the side's drain sees the claimed waiter, not a free one");
        assert_eq!(host.start_writes.borrow().len(), 1);
    }

    // ---- main/room-tasks.test.ts (6 cases) ----

    #[test]
    fn finds_room_and_teammate_by_mission_id_recorded_on_post() {
        let room = make_room(
            &["tm_wren", "tm_booty"],
            vec![make_post("post_1", &[("tm_wren", "m_w")], &[])],
        );
        let found = room_mission_of(&[room.clone()], "m_w").unwrap();
        assert_eq!(found.room.room_id, room.room_id);
        assert_eq!(found.teammate_id, "tm_wren");
        assert!(room_mission_of(&[room], "m_unknown").is_none());
    }

    #[test]
    fn reads_reply_task_block_and_moves_board_as_teammate() {
        let room = make_room(
            &["tm_wren"],
            vec![make_post("post_1", &[("tm_wren", "m_w")], &[])],
        );
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert(
            "m_w".into(),
            Some(MissionOutcomeRecord {
                phase: "completed".into(),
                final_text: Some("All set.\n<locust-task>\nclaim :: Release notes\n</locust-task>".into()),
            }),
        );
        on_run_ended(&host, "m_w");
        let calls = host.ops_calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].2, "tm_wren");
        let notices = host.notices.borrow();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].message.contains("Wren did claim"));
    }

    // apps/desktop/src/main/room-tasks.test.ts:85
    // case: does nothing for a reply with no block, a mission of no room’s, or a mission the ledger cannot find
    #[test]
    fn does_nothing_for_no_block_non_room_mission_or_missing_ledger() {
        let room = make_room(
            &["tm_wren", "tm_pip"],
            vec![make_post("post_1", &[("tm_wren", "m_w"), ("tm_pip", "m_missing")], &[])],
        );
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert(
            "m_w".into(),
            Some(MissionOutcomeRecord {
                phase: "completed".into(),
                final_text: Some("Plain answer.".into()),
            }),
        );
        on_run_ended(&host, "m_w");
        host.missions.borrow_mut().insert(
            "m_outside".into(),
            Some(MissionOutcomeRecord {
                phase: "completed".into(),
                final_text: Some("<locust-task>\nclaim :: x\n</locust-task>".into()),
            }),
        );
        on_run_ended(&host, "m_outside");
        host.missions.borrow_mut().insert("m_missing".into(), None);
        on_run_ended(&host, "m_missing");
        assert!(host.ops_calls.borrow().is_empty());
        assert!(host.notices.borrow().is_empty());
    }

    #[test]
    fn says_everyone_answered_once_others_ended_on_record() {
        let room = make_room(
            &["tm_wren", "tm_booty"],
            vec![make_post(
                "post_1",
                &[("tm_wren", "m_w"), ("tm_booty", "m_b")],
                &[],
            )],
        );
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert(
            "m_w".into(),
            Some(MissionOutcomeRecord {
                phase: "completed".into(),
                final_text: Some("Done.".into()),
            }),
        );
        host.missions.borrow_mut().insert(
            "m_b".into(),
            Some(MissionOutcomeRecord {
                phase: "failed".into(),
                final_text: None,
            }),
        );
        on_run_ended(&host, "m_w");
        let notices = host.notices.borrow();
        assert_eq!(
            notices.as_slice(),
            &[RoomNotice {
                room_id: "room_release".into(),
                room_name: "Release".into(),
                message: "Everyone in Release has answered.".into()
            }]
        );
    }

    #[test]
    fn does_not_say_everyone_while_another_running_interrupted_or_missing() {
        for other_phase in [Some("running"), Some("interrupted"), None] {
            let room = make_room(
                &["tm_wren", "tm_booty"],
                vec![make_post(
                    "post_1",
                    &[("tm_wren", "m_w"), ("tm_booty", "m_b")],
                    &[],
                )],
            );
            let host = FakeHost::new(vec![room]);
            host.missions.borrow_mut().insert(
                "m_w".into(),
                Some(MissionOutcomeRecord {
                    phase: "completed".into(),
                    final_text: Some("Done.".into()),
                }),
            );
            host.missions.borrow_mut().insert(
                "m_b".into(),
                other_phase.map(|p| MissionOutcomeRecord {
                    phase: p.into(),
                    final_text: None,
                }),
            );
            on_run_ended(&host, "m_w");
            assert!(host.notices.borrow().is_empty());
        }
    }

    #[test]
    fn does_not_call_four_of_six_everyone() {
        let room = make_room(
            &["tm_1", "tm_2", "tm_3", "tm_4", "tm_5", "tm_6"],
            vec![make_post(
                "post_1",
                &[
                    ("tm_1", "m_1"),
                    ("tm_2", "m_2"),
                    ("tm_3", "m_3"),
                    ("tm_4", "m_4"),
                ],
                &[],
            )],
        );
        let host = FakeHost::new(vec![room]);
        for i in 1..=4 {
            host.missions.borrow_mut().insert(
                format!("m_{i}"),
                Some(MissionOutcomeRecord {
                    phase: "completed".into(),
                    final_text: Some("ok".into()),
                }),
            );
        }
        on_run_ended(&host, "m_1");
        let notices = host.notices.borrow();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].message, "4 of 6 in Release answered; 2 never started.");
    }

    #[test]
    fn a_post_to_two_of_four_is_answered_when_those_two_have() {
        let mut post = make_post("post_1", &[("tm_wren", "m_w"), ("tm_booty", "m_b")], &[]);
        post.to = vec!["tm_wren".into(), "tm_booty".into()];
        let mut starting = make_post("post_2", &[("tm_wren", "m_w2"), ("tm_booty", "m_b2")], &[]);
        starting.starting = vec!["tm_ash".into()];
        let host = FakeHost::new(vec![make_room(&["tm_wren", "tm_booty", "tm_ash", "tm_quill"], vec![post, starting])]);
        for id in ["m_w", "m_b", "m_w2", "m_b2"] {
            host.missions.borrow_mut().insert(id.into(), Some(MissionOutcomeRecord { phase: "completed".into(), final_text: Some("ok".into()) }));
        }
        on_run_ended(&host, "m_w");
        assert_eq!(host.notices.borrow().len(), 1);
        assert_eq!(host.notices.borrow()[0].message, "Everyone asked in Release has answered.");
        on_run_ended(&host, "m_w2");
        assert_eq!(host.notices.borrow().len(), 1, "nobody is said to have never started while a start is not settled");
    }

    #[test]
    fn someone_waiting_starts_with_the_board_as_the_ended_reply_left_it() {
        let mut room = make_room(&["tm_wren", "tm_booty"], vec![make_post("post_1", &[("tm_wren", "m_w")], &["tm_booty"])]);
        room.tasks = ["Build installer", "Release notes"]
            .into_iter()
            .map(|text| crate::room_store::RoomTask {
                task_id: format!("task_{}", text.len()),
                text: text.into(),
                owner_id: None,
                state: "open".into(),
                mission_id: None,
                handed_by: None,
                handed_without_note: false,
                at: "2026-09-24T12:00:00.000Z".into(),
            })
            .collect();
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert("m_w".into(), Some(MissionOutcomeRecord {
            phase: "completed".into(),
            final_text: Some("<locust-task>\ndone :: Build installer\n</locust-task>".into()),
        }));
        on_run_ended(&host, "m_w");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty"]);
        assert_eq!(*host.open_rows.borrow(), [vec!["Release notes".to_owned()]]);
    }

    // ---- main/room-queue-drains.test.ts (8 cases) ----

    // case: starts the people who were waiting, in room order
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:83–94.
    #[test]
    fn queue_starts_waiting_members_in_room_order() {
        let room = make_room(
            &["tm_wren", "tm_booty", "tm_ash"],
            vec![make_post(
                "post_1",
                &[("tm_wren", "m_finished")],
                &["tm_booty", "tm_ash"],
            )],
        );
        let host = FakeHost::new(vec![room]);
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty", "tm_ash"]);
        assert_eq!(*host.start_writes.borrow(), [("tm_booty".into(), "m_tm_booty".into()), ("tm_ash".into(), "m_tm_ash".into())], "the post records starts in room order");
        let rooms = host.rooms.borrow();
        assert!(rooms[0].posts[0].queued.is_empty());
        assert_eq!(
            rooms[0].posts[0].missions.get("tm_booty").map(String::as_str),
            Some("m_tm_booty")
        );
    }

    // case: stops asking the moment the pool is full again
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:96–106.
    #[test]
    fn queue_stops_asking_once_pool_is_full_again() {
        let room = make_room(
            &["tm_wren", "tm_booty", "tm_ash"],
            vec![make_post("post_1", &[], &["tm_wren", "tm_booty", "tm_ash"])],
        );
        let host = FakeHost::new(vec![room]);
        host.start_outcomes
            .borrow_mut()
            .insert("tm_booty".into(), StartMemberOutcome::NoSlot);
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_wren", "tm_booty"]);
        assert_eq!(
            host.rooms.borrow()[0].posts[0].queued,
            vec!["tm_booty", "tm_ash"]
        );
    }

    // case: passes over someone waiting cannot help, records why on the post, and keeps going
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:108–120.
    #[test]
    fn queue_passes_refused_records_why_and_keeps_going() {
        let room = make_room(
            &["tm_wren", "tm_booty", "tm_ash"],
            vec![make_post("post_1", &[], &["tm_booty", "tm_ash"])],
        );
        let host = FakeHost::new(vec![room]);
        host.start_outcomes.borrow_mut().insert(
            "tm_booty".into(),
            StartMemberOutcome::Refused {
                message: "Antigravity missing.".into(),
            },
        );
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty", "tm_ash"], "a refusal never starves the following member");
        let rooms = host.rooms.borrow();
        assert!(rooms[0].posts[0].queued.is_empty());
        assert_eq!(
            rooms[0].posts[0].refused.get("tm_booty").map(String::as_str),
            Some("Antigravity missing.")
        );
        assert_eq!(
            rooms[0].posts[0].missions.get("tm_ash").map(String::as_str),
            Some("m_tm_ash")
        );
    }

    // case: skips a member who is mid-run, still asks the ones behind them, and records nothing for them
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:122–131.
    #[test]
    fn queue_skips_busy_member_asks_next_and_records_nothing_for_busy() {
        let room = make_room(
            &["tm_booty", "tm_ash"],
            vec![make_post("post_1", &[], &["tm_booty", "tm_ash"])],
        );
        let host = FakeHost::new(vec![room]);
        host.start_outcomes
            .borrow_mut()
            .insert("tm_booty".into(), StartMemberOutcome::Busy);
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty", "tm_ash"], "a busy member never stops offering to the following member");
        let rooms = host.rooms.borrow();
        assert_eq!(rooms[0].posts[0].queued, vec!["tm_booty"]);
        assert!(rooms[0].posts[0].refused.is_empty());
        assert_eq!(
            rooms[0].posts[0].missions.get("tm_ash").map(String::as_str),
            Some("m_tm_ash")
        );
    }

    // case: does nothing at all when nobody is waiting
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:133–137.
    #[test]
    fn queue_does_nothing_when_nobody_is_waiting() {
        let room = make_room(
            &["tm_wren"],
            vec![make_post("post_1", &[("tm_wren", "m_w")], &[])],
        );
        let host = FakeHost::new(vec![room]);
        on_run_ended(&host, "m_outside");
        assert!(host.started.borrow().is_empty());
    }

    // case: leaves the run alive when the post cannot be updated
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:139–168.
    #[test]
    fn queue_leaves_run_alive_when_post_update_fails() {
        let room = make_room(
            &["tm_wren", "tm_booty"],
            vec![make_post("post_1", &[], &["tm_booty"])],
        );
        let host = FakeHost::new(vec![room]);
        *host.fail_start_queued.borrow_mut() = true;
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty"]);
        // Because start_queued failed, queued still has tm_booty visible rather than losing track.
        assert_eq!(host.rooms.borrow()[0].posts[0].queued, vec!["tm_booty"]);
        let both = make_room(&["tm_booty", "tm_ash"], vec![make_post("post_1", &[], &["tm_booty", "tm_ash"])]);
        let host = FakeHost::new(vec![both]);
        *host.fail_start_queued.borrow_mut() = true;
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty", "tm_ash"], "a post write failure never stops further starts");
        assert_eq!(host.start_writes.borrow().len(), 2, "both running members get a post write attempt");
        assert_eq!(host.rooms.borrow()[0].posts[0].queued, vec!["tm_booty", "tm_ash"]);
    }

    #[test]
    fn queue_survives_host_error_without_throwing() {
        let host = FakeHost::new(vec![make_room(
            &["tm_wren"],
            vec![make_post("post_1", &[("tm_wren", "m_w")], &["tm_booty"])],
        )]);
        host.missions.borrow_mut().insert("m_w".into(), None);
        on_run_ended(&host, "m_w");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty"]);
    }

    // case: still reads the finished member’s own task block
    // case: still reads the finished memberu2019s own task block
    // The second title follows case-map.py’s normalization of the TS Unicode escape.
    // Electron apps/desktop/src/main/room-queue-drains.test.ts:186–217.
    #[test]
    fn queue_still_reads_finished_members_own_task_block() {
        let room = make_room(
            &["tm_wren", "tm_booty"],
            vec![make_post("post_1", &[("tm_wren", "m_w")], &["tm_booty"])],
        );
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert(
            "m_w".into(),
            Some(MissionOutcomeRecord {
                phase: "completed".into(),
                final_text: Some(
                    "Done.\n<locust-task>\ndone :: Build installer\n</locust-task>".into(),
                ),
            }),
        );
        on_run_ended(&host, "m_w");
        assert_eq!(host.started.borrow().as_slice(), &["tm_booty"]);
        assert_eq!(host.ops_calls.borrow().len(), 1);
    }

    /// Review (13 Nov): one run ending starts at most MAX_DRAIN_PER_RUN waiting members; the rest stay queued.
    #[test]
    fn queue_starts_no_more_than_eight_on_one_run_ending() {
        let ids: Vec<String> = (0..10).map(|i| format!("tm_{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let room = make_room(&refs, vec![make_post("post_1", &[], &refs)]);
        let host = FakeHost::new(vec![room]);
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().len(), MAX_DRAIN_PER_RUN);
        assert_eq!(host.rooms.borrow()[0].posts[0].queued, vec!["tm_8", "tm_9"]);
    }

    /// 21 Nov (found by a release run): a waiting member is started once, even when a run that ends while the queue is
    /// being drained drains it too. Here Wren's start ends another run at once, before Wren is marked started; that
    /// run's drain must leave Wren (being started) alone, and the first drain must not start Booty again.
    #[test]
    fn a_waiting_member_is_started_once_when_two_drains_overlap() {
        let room = make_room(&["tm_wren", "tm_booty"], vec![make_post("post_1", &[], &["tm_wren", "tm_booty"])]);
        let host = FakeHost::new(vec![room]);
        *host.reenter_on.borrow_mut() = Some("tm_wren".into());
        on_run_ended(&host, "m_outside");
        assert_eq!(host.started.borrow().as_slice(), &["tm_wren", "tm_booty"], "each member once");
        let post = &host.rooms.borrow()[0].posts[0];
        assert!(post.queued.is_empty());
        assert_eq!(post.missions.get("tm_wren").map(String::as_str), Some("m_tm_wren"));
        assert_eq!(post.missions.get("tm_booty").map(String::as_str), Some("m_tm_booty"));
    }

    #[test]
    fn room_drain_retries_the_busy_or_full_start_when_an_end_could_not_take_its_claim() {
        for busy in [StartMemberOutcome::Busy, StartMemberOutcome::NoSlot] {
            let room = make_room(&["tm_wren"], vec![make_post("post_1", &[], &["tm_wren"])]);
            let host = FakeHost::new(vec![room]);
            *host.busy_as_end_arrives.borrow_mut() = Some(busy);
            on_run_ended(&host, "m_before");
            assert_eq!(host.started.borrow().as_slice(), &["tm_wren", "tm_wren"]);
            assert_eq!(*host.start_writes.borrow(), [("tm_wren".into(), "m_tm_wren".into())]);
            assert!(host.rooms.borrow()[0].posts[0].queued.is_empty());
        }
    }

    #[test]
    fn a_room_claim_uses_a_raced_end_once_then_waits_again_if_still_busy() {
        let room = make_room(&["tm_wren"], vec![make_post("post_1", &[], &["tm_wren"])]);
        let host = FakeHost::new(vec![room]);
        *host.busy_as_end_arrives.borrow_mut() = Some(StartMemberOutcome::Busy);
        host.start_outcomes.borrow_mut().insert("tm_wren".into(), StartMemberOutcome::Busy);
        on_run_ended(&host, "m_before");
        assert_eq!(host.started.borrow().as_slice(), &["tm_wren", "tm_wren"]);
        assert_eq!(host.rooms.borrow()[0].posts[0].queued, vec!["tm_wren"]);
        assert!(host.start_writes.borrow().is_empty());
        host.start_outcomes.borrow_mut().clear();
        on_run_ended(&host, "m_next");
        assert_eq!(*host.start_writes.borrow(), [("tm_wren".into(), "m_tm_wren".into())]);
    }

    #[test]
    fn an_initial_room_post_accepts_a_wake_but_another_post_worker_does_not_create_one() {
        let room = make_room(&["tm_wren"], vec![make_post("post_1", &[], &["tm_wren"])]);
        let host = FakeHost::new(vec![room]);
        for waking_end in [false, true] {
            let mut tries = 0;
            let result = start_claimed(&host.claim_scope(), "post_1", "tm_wren", false, || {
                tries += 1;
                if tries == 1 && waking_end {
                    on_run_ended(&host, "m_released_slot");
                } else if tries == 1 {
                    assert!(claim_queued(&host.claim_scope(), "post_1", "tm_wren").is_none());
                }
                Ok::<_, ()>(Some(StartMemberOutcome::Busy))
            }, |ended| finish_room_end(&host, ended));
            assert_eq!(result, Ok(Some(StartMemberOutcome::Busy)));
            assert_eq!(tries, if waking_end { 2 } else { 1 });
            assert!(host.started.borrow().is_empty(), "the end only hands the wake to the owner");
        }
    }

    #[test]
    fn a_room_run_ending_inside_start_applies_its_task_after_the_receipt_once() {
        let room = make_room(&["tm_wren"], vec![make_post("post_1", &[], &["tm_wren"])]);
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert("m_tm_wren".into(), Some(MissionOutcomeRecord {
            phase: "completed".into(),
            final_text: Some("<locust-task>\nclaim :: Release notes\n</locust-task>".into()),
        }));
        *host.end_before_receipt.borrow_mut() = Some("m_tm_wren".into());
        on_run_ended(&host, "m_outside");
        assert_eq!(*host.start_writes.borrow(), [("tm_wren".into(), "m_tm_wren".into())]);
        assert_eq!(host.ops_calls.borrow().len(), 1, "the already ended reply gets its task block read once");
        assert_eq!(host.ops_calls.borrow()[0].2, "tm_wren");
        assert_eq!(host.notices.borrow().iter().filter(|n| n.message.contains("Wren did claim")).count(), 1);
    }

    #[test]
    fn an_initial_room_receipt_replays_its_held_end_without_draining_it_again() {
        let room = make_room(&["tm_wren"], vec![make_post("post_1", &[], &["tm_wren"])]);
        let host = FakeHost::new(vec![room]);
        host.missions.borrow_mut().insert("m_tm_wren".into(), Some(MissionOutcomeRecord {
            phase: "completed".into(),
            final_text: Some("<locust-task>\nclaim :: Release notes\n</locust-task>".into()),
        }));
        let mut replayed = Vec::new();
        start_claimed(&host.claim_scope(), "post_1", "tm_wren", false, || {
            on_run_ended(&host, "m_tm_wren");
            on_run_ended(&host, "m_tm_wren");
            assert!(host.ops_calls.borrow().is_empty(), "the room has no start receipt yet");
            host.mark_start_queued("room_release", "post_1", "tm_wren", "m_tm_wren")?;
            Ok::<_, String>(Some(StartMemberOutcome::Started { mission_id: "m_tm_wren".into() }))
        }, |ended| {
            replayed.push(ended.to_owned());
            finish_room_end(&host, ended);
        }).unwrap();
        assert_eq!(replayed, ["m_tm_wren"]);
        assert_eq!(host.ops_calls.borrow().len(), 1);
        assert!(host.started.borrow().is_empty(), "neither the held end nor its replay starts another copy");
    }

    /// Two members are being started at once. The first one's turn ends early; the second start finishing first must not
    /// use that end up before the first start has said whose turn it was.
    #[test]
    fn a_held_end_waits_for_every_start_under_way_in_its_folder() {
        let room = make_room(&["tm_wren", "tm_booty"], vec![make_post("post_1", &[], &["tm_wren", "tm_booty"])]);
        let host = FakeHost::new(vec![room]);
        let scope = host.claim_scope();
        let replayed = RefCell::new(Vec::new());
        start_claimed(&scope, "post_1", "tm_wren", false, || {
            start_claimed(&scope, "post_1", "tm_booty", false, || {
                assert!(hold_early_end(&scope, "m_tm_wren"));
                Ok::<_, ()>(Some(StartMemberOutcome::Refused { message: "No.".into() }))
            }, |ended| replayed.borrow_mut().push(ended.to_owned()))?;
            assert!(replayed.borrow().is_empty(), "Wren's start has not been written down yet");
            Ok::<_, ()>(Some(StartMemberOutcome::Started { mission_id: "m_tm_wren".into() }))
        }, |ended| replayed.borrow_mut().push(ended.to_owned())).unwrap();
        assert_eq!(*replayed.borrow(), ["m_tm_wren"]);
    }

    /// A claim is held while a start is made and let go after, whatever the start came to; another folder never waits.
    #[test]
    fn a_claim_is_one_at_a_time_per_member_and_folder() {
        let first = claim_queued("scope_a", "post_claim", "tm_wren").expect("free");
        assert!(claim_queued("scope_a", "post_claim", "tm_wren").is_none(), "taken while held");
        assert!(claim_queued("scope_b", "post_claim", "tm_wren").is_some(), "another folder is apart");
        assert!(claim_queued("scope_a", "post_claim", "tm_booty").is_some(), "another member is apart");
        drop(first);
        assert!(claim_queued("scope_a", "post_claim", "tm_wren").is_some(), "free again once let go");
    }
}

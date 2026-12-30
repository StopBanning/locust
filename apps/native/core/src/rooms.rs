//! Native room host operations (`main/index.ts` room handlers & `rooms.rs`):
//! builds room history, briefs and launches room member turns through `EngineApi::send`,
//! posts to a room (`post_to_room`) queuing past the live cap, and hooks run completion.

use crate::approval::Mode;
use crate::engine::Teammate;
use crate::engine_api::{EngineApi, InProcess};
use crate::native::{self, Origin, Send as SendJob};
use crate::room_history::{
    RoomHistory, RoomHistoryAnswer, RoomHistoryPost, RoomHistoryRecipient,
};
use crate::room_store::{
    self, NewPostInput, PublicRoom, RecipientsResult, RoomPost, RoomTaskRequest, RosterEntry,
    TaskActor,
};
use crate::room_task::{BoardTaskRef, TaskBoardState, board_lines, fitted_task_section, utf16_len};
use crate::room_tasks::{
    self, MissionOutcomeRecord, RoomMemberInfo, RoomNotice, RoomTasksHost, StartMemberOutcome,
    try_claim_row_at_start,
};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::native::MAX_PROMPT_LENGTH;
const GONE_ANSWER_NAME: &str = "A teammate no longer on the team";
const GONE_TO_NAME: &str = "a teammate no longer on the team";

#[derive(Debug, Clone)]
pub struct RoomPostOutcome {
    pub post: RoomPost,
    pub refusal_message: Option<String>,
    /// Exact members refused during this post, not a later roster guess.
    pub refusals: Vec<(String,String,String)>,
}

pub const POST_UNCONFIRMED:&str="Locust could not confirm whether the room post was made. Check the room before trying again.";
pub const POST_UNSUPPORTED:&str="This engine does not know the room-post operation.";
impl RoomPostOutcome {
    /// Electron main/index.ts:8975–8977: the post as it now stands, and
    /// each definite refusal with its member's own name.
    pub fn public_json(&self)->Value{
        json!({"post":room_store::post_to_json(&self.post),"refused":self.refusals.iter().map(|(id,name,message)|
            json!({"teammateId":id,"name":name,"message":message})).collect::<Vec<_>>()})
    }
    pub(crate) fn owner_json(&self)->Value{
        let mut data=self.public_json();
        if !self.post.starting.is_empty(){data["post"]["starting"]=json!(self.post.starting);}
        if let Some(words)=&self.refusal_message{data["refusalMessage"]=json!(words);}
        data
    }
    pub(crate) fn from_owner_json(value:&Value)->Option<Self>{
        let post=room_store::parsed_post(&value["post"])?;
        let refusals=value["refused"].as_array()?.iter().map(|row|{
            let id=row["teammateId"].as_str().filter(|id|crate::ledger::safe_id(id))?;
            Some((id.to_owned(),row["name"].as_str()?.to_owned(),row["message"].as_str()?.to_owned()))
        }).collect::<Option<Vec<_>>>()?;
        let refusal_message=value.get("refusalMessage").and_then(Value::as_str).map(str::to_owned);
        Some(Self{post,refusal_message,refusals})
    }
}

fn task_state_from_str(s: &str) -> TaskBoardState {
    match s {
        "done" => TaskBoardState::Done,
        "in-hand" => TaskBoardState::InHand,
        _ => TaskBoardState::Open,
    }
}

/// The team, or why it cannot be read: an unreadable team is not an empty one.
fn roster_entries(store: &Store) -> Result<Vec<(Teammate, Option<String>, Option<String>)>, String> {
    let team_file = crate::people::team(store)?;
    Ok(team_file["teammates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let id = row["teammateId"].as_str()?.to_owned();
            let name = row["name"].as_str()?.to_owned();
            let route = &row["route"];
            let runtime = route["runtime"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| Some("codex".to_owned()));
            let model = route["model"]
                .as_str()
                .filter(|m| *m != "account-default")
                .map(str::to_owned);
            let mode = route["mode"].as_str().unwrap_or("ask").to_owned();
            let account = route["account"].as_str().map(str::to_owned);
            let effort = route["effort"].as_str().map(str::to_owned);
            let folder = row["folder"].as_str().map(str::to_owned);
            let tm = Teammate {
                id,
                name,
                role: row["role"].as_str().unwrap_or("").to_owned(),
                runtime,
                model,
                runs_in: mode,
                account,
                busy: false,
                folder,
            };
            Some((tm, effort, row["role"].as_str().map(str::to_owned)))
        })
        .collect())
}

/// Earlier posts and finished answers in `room` strictly before `before_post_id` (`roomHistoryOf`).
pub fn room_history_of(
    store: &Store,
    room: &PublicRoom,
    before_post_id: &str,
    roster: &[RoomMemberInfo],
) -> RoomHistory {
    let end = room
        .posts
        .iter()
        .position(|p| p.post_id == before_post_id)
        .unwrap_or(room.posts.len());
    // The brief can tell at most these posts. Cut before opening the
    // ledgers, rather than reading all earlier answers only to drop them.
    // Electron index.ts:7798–7835 makes this same selection first.
    let start = end.saturating_sub(crate::room_history::ROOM_HISTORY_POSTS);
    let posts = room.posts[start..end]
        .iter()
        .map(|entry| {
            let mut answers = Vec::new();
            for (teammate_id, mission_id) in &entry.missions {
                let Some(rec) = mission_record(store, mission_id) else {
                    continue;
                };
                // Only a turn that completed is told: a stopped or failed one did not answer (`finishedAnswerOf`).
                if rec.phase != "completed" {
                    continue;
                }
                let Some(text) = rec.final_text else {
                    continue;
                };
                let name = roster
                    .iter()
                    .find(|m| m.teammate_id == *teammate_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| GONE_ANSWER_NAME.to_owned());
                answers.push(RoomHistoryAnswer {
                    teammate_id: teammate_id.clone(),
                    name,
                    text,
                });
            }
            let to = entry
                .to
                .iter()
                .map(|teammate_id| RoomHistoryRecipient {
                    teammate_id: teammate_id.clone(),
                    name: roster
                        .iter()
                        .find(|m| m.teammate_id == *teammate_id)
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| GONE_TO_NAME.to_owned()),
                })
                .collect();
            RoomHistoryPost {
                text: entry.text.clone(),
                to,
                answers,
            }
        })
        .collect();
    RoomHistory {
        room_name: room.name.clone(),
        posts,
    }
}

#[cfg(test)]
thread_local! {
    static HISTORY_RECORD_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn mission_record(store: &Store, mission_id: &str) -> Option<MissionOutcomeRecord> {
    #[cfg(test)]
    HISTORY_RECORD_READS.with(|reads| reads.set(reads.get() + 1));
    let path = store.ledger_dir().ok()?.join(format!("{mission_id}.jsonl"));
    let text = std::fs::read_to_string(path).ok()?;
    let mut events = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(mut v) = serde_json::from_str::<Value>(line) {
            // Electron index.ts:7766–7774 tracks the recovered mission's
            // events, not the envelopes from its JSONL reader. The native
            // writer likewise wraps each event in a mission.event record.
            // The old bare-event form remains readable (the earlier room
            // fixtures also exercise it); other ledger records are not events.
            if v["recordType"] == "mission.event" {
                if let Some(event) = v.as_object_mut().and_then(|record| record.remove("event")).filter(Value::is_object) {
                    events.push(event);
                }
            } else if v.get("recordType").is_none() && v["type"].is_string() {
                events.push(v);
            }
        }
    }
    let phase = crate::carry_on::phase_of(&events)
        .unwrap_or("running")
        .to_owned();
    let final_text = crate::carry_on::latest_final(&events);
    Some(MissionOutcomeRecord { phase, final_text })
}

fn classify_send_error(error: &str) -> StartMemberOutcome {
    if crate::desk_actions::unknown(error) {
        return StartMemberOutcome::Unknown;
    }
    if error == native::too_many_live() {
        return StartMemberOutcome::NoSlot;
    }
    if native::is_room_teammate_busy_error(error)
        || error == "A turn is already running in this conversation."
    {
        return StartMemberOutcome::Busy;
    }
    StartMemberOutcome::Refused {
        message: error.to_owned(),
    }
}

/// Start one room member's mission (`startRoomMember`).
pub fn start_room_member(
    store: &Store,
    room: &PublicRoom,
    teammate_id: &str,
    post: &RoomPost,
) -> (StartMemberOutcome, String) {
    // All callers here are the turn owner. The window's initial post
    // now reaches this owner over its changing engine request.
    start_room_member_with(&InProcess,store,room,teammate_id,post)
}

fn start_room_member_with(engine:&dyn EngineApi,store:&Store,room:&PublicRoom,
    teammate_id:&str,post:&RoomPost)->(StartMemberOutcome,String){
    // A team that cannot be read cannot say who this member is this time: asked again later, not refused for good.
    let Ok(roster_full) = roster_entries(store) else {
        return (StartMemberOutcome::Busy, teammate_id.to_owned());
    };
    let roster_info: Vec<RoomMemberInfo> = roster_full
        .iter()
        .map(|(t, _, _)| RoomMemberInfo {
            teammate_id: t.id.clone(),
            name: t.name.clone(),
            role: t.role.clone(),
        })
        .collect();
    let Some((teammate, effort, _)) = roster_full
        .iter()
        .find(|(t, _, _)| t.id == teammate_id)
        .cloned()
    else {
        return (
            StartMemberOutcome::Refused {
                message: "No longer on the roster.".to_owned(),
            },
            teammate_id.to_owned(),
        );
    };
    let name = teammate.name.clone();
    let runtime = teammate.runtime.as_deref().unwrap_or("codex");
    if runtime == "antigravity" && crate::runtime::find_executable("agy").is_err() {
        return (
            StartMemberOutcome::Refused {
                message: "Antigravity can be posted to from a room once Antigravity CLI is installed."
                    .to_owned(),
            },
            name,
        );
    }

    let member_names: Vec<String> = room
        .teammate_ids
        .iter()
        .map(|id| {
            roster_info
                .iter()
                .find(|m| m.teammate_id == *id)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    let member_name_refs: Vec<&str> = member_names.iter().map(String::as_str).collect();
    let board_refs: Vec<BoardTaskRef<'_>> = room
        .tasks
        .iter()
        .map(|t| BoardTaskRef {
            text: &t.text,
            state: task_state_from_str(&t.state),
            owner_id: t.owner_id.as_deref(),
            handed_by: t.handed_by.as_deref(),
            handed_without_note: t.handed_without_note,
        })
        .collect();
    let line_refs: Vec<crate::room_task::RosterNameRef<'_>> = roster_info
        .iter()
        .map(|m| crate::room_task::RosterNameRef {
            teammate_id: &m.teammate_id,
            name: &m.name,
        })
        .collect();
    let lines = board_lines(&board_refs, &line_refs);
    let budget = MAX_PROMPT_LENGTH.saturating_sub(utf16_len(&post.text) + 2);
    let board = fitted_task_section(
        &crate::room_task::TaskSectionInput {
            room_name: &room.name,
            self_name: &name,
            member_names: &member_name_refs,
            tasks: &lines,
        },
        budget,
    );
    let briefed = if board.is_empty() {
        post.text.clone()
    } else {
        format!("{}\n\n{board}", post.text)
    };
    let history = room_history_of(store, room, &post.post_id, &roster_info);
    let room_history = (!history.posts.is_empty()).then_some(history);

    let mode = Mode::parse(&teammate.runs_in);
    let account = teammate.account.clone();
    let job = SendJob {
        teammate,
        conversation: None,
        prompt: briefed,
        model: None,
        effort,
    };
    let origin = Origin {
        mode,
        folder: None,
        named_project_from: None,
        started_by: Some(json!({
            "kind": "room",
            "roomId": room.room_id,
            "postId": post.post_id,
        })),
        runtime: None,
        window_send_id: None,
        issue: None,
        account: account.map(Some),
        reference_ids: None,
        slot: None,
        include_messages: Vec::new(),
        relay: None,
        left_out_by_you: Vec::new(),
        room_history,
        rewind: None,
        allow_cut_off: false,
        cloud_queue: false,
        codex_cloud: false,
        cloud_after: None,
        picked_files: Vec::new(),
        as_runtime_command: false,
    };
    match engine.send(job, origin) {
        Ok(started) => (
            StartMemberOutcome::Started {
                mission_id: started.conversation_id,
            },
            name,
        ),
        Err(err) => (classify_send_error(&err), name),
    }
}

/// The one durable transition around BOTH initial posts and drained
/// members. The in-process claim handles early ends; rooms.json also
/// protects a second process or a restarted engine. Only a known Busy or
/// NoSlot returns the member to the runnable queue.
fn attempt_member(
    store:&Store,room:&PublicRoom,member:&str,post:&RoomPost,
    start:impl FnOnce(&Store,&PublicRoom,&str,&RoomPost)->(StartMemberOutcome,String),
)->(StartMemberOutcome,String){
    match room_store::reserve_starting(store,&room.room_id,&post.post_id,member) {
        Ok(true)=>{},
        Ok(false)=>return (StartMemberOutcome::Unknown,member.to_owned()),
        // Nothing was asked if the reservation could not be written.
        Err(_)=>return (StartMemberOutcome::Busy,member.to_owned()),
    }
    let (outcome,name)=start(store,room,member,post);
    if matches!(&outcome,StartMemberOutcome::Started{mission_id} if !crate::ledger::safe_id(mission_id)){
        return (StartMemberOutcome::Unknown,name);
    }
    if matches!(outcome,StartMemberOutcome::Busy|StartMemberOutcome::NoSlot) {
        if room_store::retry_starting(store,&room.room_id,&post.post_id,member).is_err() {
            return (StartMemberOutcome::Unknown,name);
        }
    }
    (outcome,name)
}

/// Post to a room: write the post immediately with asked members queued, then start as many as fit.
pub fn post_to_room(
    store: &Store,
    room_id: &str,
    text: &str,
    to: Option<&[String]>,
) -> Result<RoomPostOutcome, String> {
    post_to_room_with(&InProcess,store,room_id,text,to,None)
}

pub(crate) fn post_to_room_with(engine:&dyn EngineApi,store:&Store,room_id:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)
    ->Result<RoomPostOutcome,String>{
    if let Some(chosen)=workspace{
        check_browser_workspace(store,chosen)?;
    }
    post_and_start(store,room_id,text,to,|store,room,who,post|start_room_member_with(engine,store,room,who,post))
}

/// `post_to_room` over any way of starting a member, so a test can end a run while its start is still being recorded.
fn post_and_start(
    store: &Store,
    room_id: &str,
    text: &str,
    to: Option<&[String]>,
    start: impl Fn(&Store, &PublicRoom, &str, &RoomPost) -> (StartMemberOutcome, String),
) -> Result<RoomPostOutcome, String> {
    if !room_store::valid_post_text(text) {
        return Err("Write something to post.".to_owned());
    }
    let Some(room) = room_store::get(store, room_id)? else {
        return Err("That room no longer exists.".to_owned());
    };
    let (asked, normalized_to) = match room_store::recipients_of(&room.teammate_ids, to) {
        RecipientsResult::Ok { asked, to } => (asked, to.unwrap_or_default()),
        RecipientsResult::Refused { message } => return Err(message),
    };
    if roster_entries(store).is_err() {
        return Err("The teammate roster could not be read, so nothing was posted.".to_owned());
    }
    let added = room_store::add_post(
        store,
        room_id,
        NewPostInput {
            text: text.to_owned(),
            missions: BTreeMap::new(),
            queued: asked.clone(),
            refused: BTreeMap::new(),
            to: normalized_to,
        },
    )?;

    let mut refused_parts: Vec<(String, String)> = Vec::new();
    let mut refusals=Vec::new();
    for teammate_id in asked {
        // A run can end inside the host send. Its drain leaves a wake
        // on this claim if the current member is still being tried.
        crate::room_tasks::start_claimed(
            &store.root().display().to_string(), &added.post_id, &teammate_id, false,
            || {
                let fresh_room = room_store::get(store, room_id)?.unwrap_or_else(|| room.clone());
                if !crate::room_tasks::still_queued(std::slice::from_ref(&fresh_room), room_id, &added.post_id, &teammate_id) {
                    return Ok::<_, String>(None);
                }
                let (outcome, name) = attempt_member(store,&fresh_room,&teammate_id,&added,|store,room,member,post|start(store,room,member,post));
                match &outcome {
                    StartMemberOutcome::NoSlot | StartMemberOutcome::Busy | StartMemberOutcome::Unknown => {}
                    StartMemberOutcome::Refused { message } => {
                        if room_store::refuse_queued(store, room_id, &added.post_id, &teammate_id, message).is_ok(){
                            refusals.push((teammate_id.clone(),name.clone(),message.clone()));
                            refused_parts.push((name, message.clone()));
                        }
                    }
                    StartMemberOutcome::Started { mission_id } => {
                        if room_store::start_queued(
                            store,
                            room_id,
                            &added.post_id,
                            &teammate_id,
                            mission_id,
                        ).is_err() {
                            remember_exact(store, room_id, &added.post_id, &teammate_id, mission_id, false);
                        }
                        let roster_info: Vec<RoomMemberInfo> = roster_entries(store)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(t, _, _)| RoomMemberInfo {
                                teammate_id: t.id,
                                name: t.name,
                                role: t.role,
                            })
                            .collect();
                        if let Ok(Some(latest_room)) = room_store::get(store, room_id) {
                            try_claim_row_at_start(
                                &added.text,
                                &latest_room,
                                &roster_info,
                                &teammate_id,
                                |req| room_store::update_task(store, req).map(|_| ()),
                            );
                        }
                    }
                }
                Ok(Some(outcome))
            },
            |ended| crate::room_tasks::finish_room_end(&NativeRoomHost { store, engine:&InProcess }, ended),
        ).map_err(|_|POST_UNCONFIRMED.to_owned())?;
    }
    // The person's words were already saved. A final read error is not a
    // refusal to post and cannot justify sending the same words again.
    let final_post = room_store::get(store, room_id).map_err(|_|POST_UNCONFIRMED.to_owned())?
        .and_then(|r| r.posts.into_iter().find(|p| p.post_id == added.post_id))
        .ok_or(POST_UNCONFIRMED)?;
    let refusal_message = format_refusal_notice(&refused_parts);
    Ok(RoomPostOutcome {
        post: final_post,
        refusal_message,
        refusals,
    })
}

/// Only the host supplies this workspace, never the browser request body.
const PROJECT_CHANGED:&str="The folder choice changed or could not be read. Nothing was posted.";
fn check_browser_workspace(store:&Store,chosen:&std::path::Path)->Result<(),String>{
    if let Some(error)=crate::org_policy::current().error{return Err(error);}
    // Same profile reader as the browser's other checked reads: a damaged
    // native record never falls back to Electron or to Documents/Locust.
    let record=crate::desk_reads::profile_json(store,"workspace.json").map_err(|_|PROJECT_CHANGED)?;
    let actual=record.as_ref().and_then(|row|row["path"].as_str()).map(std::path::Path::new)
        .filter(|p|p.is_absolute()).and_then(|p|p.canonicalize().ok())
        .filter(|p|p.is_dir()&&!crate::desk_actions::installation(p));
    let requested=chosen.canonicalize().ok();
    if actual.is_none()||actual!=requested{return Err(PROJECT_CHANGED.into());}
    Ok(())
}

/// Browser's Electron-shaped local post handler. The caller supplies only
/// the checked desktop scope, never a folder from browser arguments.
pub fn desk_post(store:&Store,workspace:Option<&std::path::Path>,engine:&dyn EngineApi,
    args:&[crate::desk_host::DeskValue])->(Result<crate::desk_host::DeskValue,String>,bool){
    use crate::desk_host::DeskValue;
    let refused=|words:&str|(Ok(DeskValue::Json(json!({"ok":false,"error":{"code":"ROOM_REJECTED","message":words}}))),false);
    if !workspace.filter(|p|p.is_absolute()).and_then(|p|p.canonicalize().ok())
        .is_some_and(|p|p.is_dir()&&!crate::desk_actions::installation(&p)){
        return refused("Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.");
    }
    let [DeskValue::Json(request)]=args else{return refused("Write something to post.")};
    let Some(room)=request["roomId"].as_str().filter(|id|crate::ledger::safe_id(id)) else{return refused("Write something to post.")};
    let Some(text)=request["text"].as_str().filter(|text|room_store::valid_post_text(text)) else{return refused("Write something to post.")};
    let to=match request.get("to"){
        None|Some(Value::Null)=>None,
        Some(Value::Array(rows))=>match rows.iter().map(|id|id.as_str().filter(|id|crate::ledger::safe_id(id)).map(str::to_owned)).collect::<Option<Vec<_>>>(){
            Some(ids)=>Some(ids),None=>return refused("Nobody you named is in this room any more, so nothing was posted."),
        },
        _=>return refused("Nobody you named is in this room any more, so nothing was posted."),
    };
    match engine.room_post(store,room,text,to.as_deref(),workspace){
        Ok(outcome)=>(Ok(DeskValue::Json(json!({"ok":true,"data":outcome.public_json()}))),true),
        Err(why) if why==POST_UNCONFIRMED=>(Err(why),true),
        Err(why)=>refused(&crate::secrets::redact_secrets(&why)),
    }
}

/// Test seam: the fake EngineApi supplies the actual send receipts, not a
/// substitute posting implementation. The same production owner path runs.
#[cfg(any(test,feature="test-hooks"))]
pub fn post_to_room_for_test(engine:&dyn EngineApi,store:&Store,room:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)
    ->Result<RoomPostOutcome,String>{
    post_to_room_with(engine,store,room,text,to,workspace)
}

pub fn format_refusal_notice(refused: &[(String, String)]) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let mut order: Vec<String> = Vec::new();
    let mut by_reason: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, message) in refused {
        if !by_reason.contains_key(message) {
            order.push(message.clone());
        }
        by_reason
            .entry(message.clone())
            .or_default()
            .push(name.clone());
    }
    let sentences: Vec<String> = order
        .into_iter()
        .map(|reason| {
            let names = &by_reason[&reason];
            let lower = reason
                .chars()
                .next()
                .map(|c| c.to_lowercase().to_string() + &reason[c.len_utf8()..])
                .unwrap_or(reason);
            let joined = match names.len() {
                0 => String::new(),
                1 => names[0].clone(),
                _ => format!(
                    "{} and {}",
                    names[..names.len() - 1].join(", "),
                    names[names.len() - 1]
                ),
            };
            format!("{joined} could not start: {lower}")
        })
        .collect();
    Some(sentences.join(" "))
}

struct NativeRoomHost<'a> {
    store: &'a Store,
    engine: &'a dyn EngineApi,
}

impl RoomTasksHost for NativeRoomHost<'_> {
    fn claim_scope(&self) -> String {
        self.store.root().display().to_string()
    }
    fn list_rooms(&self) -> Result<Vec<PublicRoom>, String> {
        room_store::list(self.store)
    }
    fn list_teammates(&self) -> Result<Vec<RoomMemberInfo>, String> {
        Ok(roster_entries(self.store)?
            .into_iter()
            .map(|(t, _, _)| RoomMemberInfo {
                teammate_id: t.id,
                name: t.name,
                role: t.role,
            })
            .collect())
    }
    fn start_queued_member(
        &self,
        room: &PublicRoom,
        teammate_id: &str,
        post: &RoomPost,
    ) -> StartMemberOutcome {
        // The startup scan is not repeated on an ordinary slot wake. Only
        // its already-found outcomes are retained if a room write failed.
        if let Some(recovered) = startup_receipt(self.store, room, post, teammate_id) {
            return recovered;
        }
        attempt_member(self.store,room,teammate_id,post,|store,room,member,post|
            start_room_member_with(self.engine,store,room,member,post)).0
    }
    fn mark_start_queued(
        &self,
        room_id: &str,
        post_id: &str,
        teammate_id: &str,
        mission_id: &str,
    ) -> Result<(), String> {
        let result = room_store::start_queued(self.store, room_id, post_id, teammate_id, mission_id);
        if result.is_err() { remember_exact(self.store, room_id, post_id, teammate_id, mission_id, false); }
        result
    }
    fn mark_refuse_queued(
        &self,
        room_id: &str,
        post_id: &str,
        teammate_id: &str,
        message: &str,
    ) -> Result<(), String> {
        room_store::refuse_queued(self.store, room_id, post_id, teammate_id, message)
    }
    fn assign_task_at_start(&self, request: RoomTaskRequest) -> Result<(), String> {
        room_store::update_task(self.store, request).map(|_| ())
    }
    fn get_mission(&self, mission_id: &str) -> Result<Option<MissionOutcomeRecord>, String> {
        Ok(mission_record(self.store, mission_id))
    }
    fn apply_task_ops(
        &self,
        room_id: &str,
        ops: &[crate::room_task::TaskOp],
        actor: &TaskActor<'_>,
        roster: &[RosterEntry<'_>],
    ) -> Result<room_store::ApplyTaskOpsResult, String> {
        room_store::apply_task_ops(self.store, room_id, ops, actor, roster)
    }
    fn notify(&self, notice: RoomNotice) {
        native::push_room_notice(notice);
    }
}

/// Recover only from the ledger's first record: once an admitted room
/// mission has a header, it must not be started again merely because its
/// post receipt did not land before the owner died. Older headers name the
/// post but not the member; the saved owner may identify it. Never guess.
// Third field: whether the owner is the header's exact roomMemberId,
 // rather than a legacy roster fallback. Marked reservations need the first.
type RoomReceipts = BTreeMap<(String, String), Vec<(String, Option<String>, bool)>>;
const UNKNOWN_START: &str = "Locust could not confirm which room member started before it closed. Nothing was started again.";

fn room_receipts(store: &Store, rooms: &[PublicRoom]) -> Result<RoomReceipts, String> {
    use std::io::{BufRead, Read};
    let wanted: std::collections::HashSet<_> = rooms.iter()
        .flat_map(|room| room.posts.iter().filter(|post| !post.queued.is_empty() || !post.starting.is_empty())
            .map(|post| (room.room_id.clone(), post.post_id.clone())))
        .collect();
    let mut receipts = RoomReceipts::new();
    if wanted.is_empty() { return Ok(receipts); }
    // Every conversation that can be read is read: a file's time follows the clock and a restored backup, so an old one
    // is no proof that a waiting post did not start it (the dot, job 203). Age only excuses a DAMAGED file, so one from
    // long before the oldest waiting post does not refuse every member. A second's room for coarse file times.
    let oldest = rooms.iter().flat_map(|room| &room.posts).filter(|post| !post.queued.is_empty() || !post.starting.is_empty())
        .map(|post| chrono::DateTime::parse_from_rfc3339(&post.at).ok())
        .try_fold(None::<std::time::SystemTime>, |oldest, at| {
            let at = std::time::SystemTime::from(at?);
            Some(Some(oldest.map_or(at, |was| was.min(at))))
        }).flatten()
        .and_then(|at| at.checked_sub(std::time::Duration::from_secs(1)));
    let owners = crate::people::mission_owners(store).unwrap_or_default();
    for folder in [store.ledger_dir().map_err(|e| e.to_string())?, store.electron().join("mission-ledger")] {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.path().extension().and_then(|ext| ext.to_str()) != Some("jsonl") { continue; }
            let long_ago = oldest.is_some_and(|oldest| entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|at| at < oldest));
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                return Err(UNKNOWN_START.into());
            }
            // The only evidence we need is the bounded mission.created header,
            // never the whole reply, tools, or other ledger contents.
            let file = std::fs::File::open(entry.path()).map_err(|e| e.to_string())?;
            let mut first = Vec::new();
            std::io::BufReader::new(file).take(crate::ledger::MAX_RECORD_BYTES as u64 + 2)
                .read_until(b'\n', &mut first).map_err(|e| e.to_string())?;
            let whole = first.last() == Some(&b'\n') && first.len() <= crate::ledger::MAX_RECORD_BYTES + 1;
            let header = whole.then(|| serde_json::from_slice::<Value>(&first).ok()).flatten()
                .filter(|header| header["recordType"] == "mission.created" && header["metadata"].is_object());
            let Some(header) = header else {
                if long_ago { continue; }
                return Err(UNKNOWN_START.into());
            };
            let metadata = &header["metadata"];
            let origin = &metadata["startedBy"];
            if origin["kind"] != "room" { continue; }
            let (Some(room), Some(post)) = (origin["roomId"].as_str(), origin["postId"].as_str()) else {
                return Err(UNKNOWN_START.into());
            };
            let key = (room.to_owned(), post.to_owned());
            if !wanted.contains(&key) { continue; }
            let mission = metadata["missionId"].as_str().filter(|id| crate::ledger::safe_id(id))
                .ok_or(UNKNOWN_START)?.to_owned();
            let exact = metadata["roomMemberId"].as_str().filter(|id| crate::ledger::safe_id(id));
            let owner = exact.map(str::to_owned).or_else(|| owners.get(&mission).cloned());
            let list = receipts.entry(key).or_default();
            let receipt = (mission, owner, exact.is_some());
            if !list.contains(&receipt) { list.push(receipt); }
        }
    }
    Ok(receipts)
}

fn recovered_receipt(receipts: &RoomReceipts, room: &PublicRoom, post: &RoomPost, member: &str) -> Option<StartMemberOutcome> {
    let known = receipts.get(&(room.room_id.clone(), post.post_id.clone()))?;
    let mut matching = known.iter().filter(|(mission, owner, _)| {
        !post.missions.values().any(|id| id == mission) && owner.as_deref() == Some(member)
    });
    if let Some((mission, _, _)) = matching.next() {
        if matching.next().is_none() {
            return Some(StartMemberOutcome::Started { mission_id: mission.clone() });
        }
        return Some(StartMemberOutcome::Refused { message: UNKNOWN_START.into() });
    }
    known.iter().any(|(mission, owner, _)| owner.is_none() && !post.missions.values().any(|id| id == mission))
        .then(|| StartMemberOutcome::Refused { message: UNKNOWN_START.into() })
}

/// A durable reservation is evidence an attempt COULD have happened.
/// No missing or ambiguous receipt proves otherwise. Only this member ID,
/// on this room and post, with one unambiguous mission, clears it.
fn exact_marked_receipt(receipts:&RoomReceipts,room:&PublicRoom,post:&RoomPost,member:&str)->Option<String>{
    let known=receipts.get(&(room.room_id.clone(),post.post_id.clone()))?;
    let mut exact=known.iter().filter(|(_,owner,marked)|*marked&&owner.as_deref()==Some(member))
        .map(|(mission,_,_)|mission);
    let mission=exact.next()?.clone();
    if exact.any(|other|other!=&mission)||post.missions.values().any(|id|id==&mission){return None;}
    Some(mission)
}

fn reconcile_starting_from(store:&Store,rooms:&[PublicRoom],receipts:&RoomReceipts){
    for room in rooms{
        for post in &room.posts{
            for member in &post.starting{
                if let Some(mission)=exact_marked_receipt(receipts,room,post,member){
                    if room_store::settle_starting(store,&room.room_id,&post.post_id,member,&mission).is_err() {
                        remember_exact(store,&room.room_id,&post.post_id,member,&mission,false);
                    }
                } else if let Some(found) = receipts.get(&(room.room_id.clone(),post.post_id.clone())) {
                    // Preserve an ambiguous startup observation. An end for just
                    // one of those ledgers is not permission to choose it later.
                    for (mission,owner,marked) in found {
                        if *marked && owner.as_deref()==Some(member) {
                            remember_exact(store,&room.room_id,&post.post_id,member,mission,false);
                        }
                    }
                }
            }
        }
    }
}

type StartupReceiptKey = (std::path::PathBuf, String, String, String);
/// Only exact mission IDs heard through a start answer, startup or an end.
/// An unresolved mark with no ID takes no entry and costs no ledger scan.
#[derive(Default,Clone,PartialEq,Eq)]
struct ExactReceipts { missions: BTreeMap<String,bool> }
type ExactReceiptMap = BTreeMap<StartupReceiptKey,ExactReceipts>;
type ExactReceiptLane = std::sync::Arc<std::sync::Mutex<ExactReceiptMap>>;
static EXACT_RECEIPTS: std::sync::LazyLock<std::sync::Mutex<BTreeMap<std::path::PathBuf,ExactReceiptLane>>> =
    std::sync::LazyLock::new(Default::default);

fn exact_receipt_lane(store:&Store)->ExactReceiptLane {
    crate::invariants::lock(&EXACT_RECEIPTS).entry(store.root().to_path_buf()).or_default().clone()
}
fn retire_empty_lane(store:&Store,lane:&ExactReceiptLane) {
    let mut lanes=crate::invariants::lock(&EXACT_RECEIPTS);
    // Only the registry and this caller hold it, so no in-flight caller
    // can be about to publish into an empty lane that we retire.
    if std::sync::Arc::strong_count(lane)==2 && crate::invariants::lock(lane).is_empty() {
        if lanes.get(store.root()).is_some_and(|current|std::sync::Arc::ptr_eq(current,lane)){lanes.remove(store.root());}
    }
}

fn remember_exact(store:&Store,room:&str,post:&str,member:&str,mission:&str,ended:bool) {
    if ![room,post,member,mission].iter().all(|id|crate::ledger::safe_id(id)) {return;}
    let key=(store.root().to_path_buf(),room.to_owned(),post.to_owned(),member.to_owned());
    let lane=exact_receipt_lane(store);
    let mut receipts=crate::invariants::lock(&lane);
    let held=&mut receipts.entry(key).or_default().missions;
    // Two different exact IDs already prove ambiguity; later ones cannot
    // make either safe to choose. Keep the evidence without growing it.
    if held.len()>=2&&!held.contains_key(mission){return;}
    let saved=held.entry(mission.to_owned()).or_default();
    *saved|=ended;
}

/// Run-end is this engine's own native ledger, not a search through older
/// imported records. Validate the name, file and exact member in its first
/// bounded record; a wrong/unreadable record is not a receipt.
fn exact_end_header(store:&Store,mission:&str)->Option<(String,String,String)> {
    use std::io::{BufRead,Read};
    if !crate::ledger::safe_id(mission) { return None; }
    let path=store.ledger_dir().ok()?.join(format!("{mission}.jsonl"));
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {return None;}
    let file=std::fs::File::open(store.write_path(mission).ok()?).ok()?;
    store.check_open_file(&file).ok()?;
    let mut first=Vec::new();
    std::io::BufReader::new(file).take(crate::ledger::MAX_RECORD_BYTES as u64 + 2)
        .read_until(b'\n',&mut first).ok()?;
    if first.last()!=Some(&b'\n')||first.len()>crate::ledger::MAX_RECORD_BYTES+1{return None;}
    let header:Value=serde_json::from_slice(&first).ok()?;
    let metadata=&header["metadata"];
    let origin=&metadata["startedBy"];
    if header["recordType"]!="mission.created"||metadata["missionId"]!=mission||origin["kind"]!="room"{return None;}
    let exact=|v:&Value|v.as_str().filter(|id|crate::ledger::safe_id(id)).map(str::to_owned);
    Some((exact(&origin["roomId"])?,exact(&origin["postId"])?,exact(&metadata["roomMemberId"])?))
}

#[cfg(test)]
thread_local! {
    static F1005_AFTER_ROOM_READ: std::cell::RefCell<Option<Box<dyn FnOnce(&Store)>>> = Default::default();
}

/// Retry only held exact starts. The existing room store owns reservation
/// mutation; a successful retry is one decision and retires its candidate.
fn retry_exact_receipts(store:&Store,current_end:Option<&str>)->Vec<String> {
    // Only entries known before the room read may be retired from that
    // snapshot. Another start can reserve and return while it is read.
    let lane=exact_receipt_lane(store);
    let before=crate::invariants::lock(&lane).iter()
        .filter(|((root,_,_,_),_)|root==store.root()).map(|(key,value)|(key.clone(),value.clone()))
        .collect::<BTreeMap<_,_>>();
    let rooms=match room_store::list(store) {
        Ok(rooms)=>rooms,
        Err(_)=>{
            // A room save may be temporarily unreadable at a real end.
            // Retain its exact header receipt, not a scan of other ledgers.
            if let Some(mission)=current_end
                && let Some((room,post,member))=exact_end_header(store,mission)
            {remember_exact(store,&room,&post,&member,mission,true);}
            retire_empty_lane(store,&lane);
            return Vec::new();
        }
    };
    #[cfg(test)]
    F1005_AFTER_ROOM_READ.with(|hook| { if let Some(hook)=hook.borrow_mut().take(){hook(store);} });
    let marked=|room:&str,post:&str,member:&str|rooms.iter().find(|r|r.room_id==room)
        .and_then(|r|r.posts.iter().find(|p|p.post_id==post))
        .is_some_and(|p|p.starting.iter().any(|id|id==member));
    if rooms.iter().any(|room|room.posts.iter().any(|post|!post.starting.is_empty()))
        && let Some(mission)=current_end
        && let Some((room,post,member))=exact_end_header(store,mission)
        && marked(&room,&post,&member)
    {
        remember_exact(store,&room,&post,&member,mission,true);
    }
    let pending={
        let mut receipts=crate::invariants::lock(&lane);
        receipts.retain(|key,value| {
            let (root,room,post,member)=key;
            root!=store.root()||marked(room,post,member)||before.get(key)!=Some(value)
        });
        receipts.iter().filter(|((root,room,post,member),_)|root==store.root()&&marked(room,post,member))
            .map(|(key,value)|(key.clone(),value.clone())).collect::<Vec<_>>()
    };
    let mut late=Vec::new();
    for (key,receipt) in pending {
        let (_,room,post,member)=&key;
        if receipt.missions.len()!=1 { continue; }
        let (mission,ended)=receipt.missions.iter().next().unwrap();
        if exact_end_header(store,mission).as_ref()!=Some(&(room.clone(),post.clone(),member.clone())) {continue;}
        // The held map serializes competing candidate observations through
        // settlement; the durable room writer still checks exact ownership.
        let mut receipts=crate::invariants::lock(&lane);
        if receipts.get(&key).is_none_or(|now|now.missions.len()!=1||!now.missions.contains_key(mission)){continue;}
        let ended=receipts[&key].missions[mission]||*ended;
        if room_store::settle_starting(store,room,post,member,mission).is_ok(){
            receipts.remove(&key);
            if ended&&current_end!=Some(mission.as_str()){late.push(mission.clone());}
        }
    }
    retire_empty_lane(store,&lane);
    late
}

static STARTUP_RECEIPTS: std::sync::LazyLock<std::sync::Mutex<BTreeMap<StartupReceiptKey, StartMemberOutcome>>> =
    std::sync::LazyLock::new(Default::default);
static RECOVERING_ROOMS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

fn startup_receipt(store: &Store, room: &PublicRoom, post: &RoomPost, member: &str) -> Option<StartMemberOutcome> {
    if crate::invariants::lock(&RECOVERING_ROOMS).contains(store.root()) {
        return Some(StartMemberOutcome::Busy);
    }
    crate::invariants::lock(&STARTUP_RECEIPTS)
        .get(&(store.root().to_path_buf(), room.room_id.clone(), post.post_id.clone(), member.to_owned())).cloned()
}

pub(crate) struct RecoveringRooms(std::path::PathBuf);
impl Drop for RecoveringRooms {
    fn drop(&mut self) {
        crate::invariants::lock(&RECOVERING_ROOMS).remove(&self.0);
    }
}

/// Reserve the gate before the socket accepts requests, even if the owner
/// worker has not been scheduled yet. Dropping the unstarted worker releases
/// it; recovery itself releases it before its peerless wake.
pub(crate) fn reserve_owner_startup(root: &std::path::Path) -> RecoveringRooms {
    let recovering = RecoveringRooms(root.to_path_buf());
    crate::invariants::lock(&RECOVERING_ROOMS).insert(recovering.0.clone());
    recovering
}

/// The sole turn owner wakes the durable room queue at startup, without a
/// synthetic mission/end or a timer. First repair any missing room receipt;
/// a surviving but unidentifiable start is explicitly refused, never replayed.
pub(crate) fn resume_after_restart(store: &Store) {
    static OWNERS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>> =
        std::sync::LazyLock::new(Default::default);
    if !crate::invariants::lock(&OWNERS).insert(store.root().to_path_buf()) { return; }
    let recovering = reserve_owner_startup(store.root());
    let Ok(rooms) = room_store::list(store) else { return; };
    let receipts = room_receipts(store, &rooms);
    if let Ok(known)=&receipts {reconcile_starting_from(store,&rooms,known);}
    let mut repairs = Vec::new();
    for room in &rooms {
        for post in &room.posts {
            for member in &post.queued {
                let recovered = match &receipts {
                    Ok(receipts) => recovered_receipt(receipts, room, post, member),
                    Err(_) => Some(StartMemberOutcome::Refused { message: UNKNOWN_START.into() }),
                };
                if let Some(recovered) = recovered {
                    repairs.push(((store.root().to_path_buf(), room.room_id.clone(), post.post_id.clone(), member.clone()), recovered));
                }
            }
        }
    }
    // Keep the startup discoveries before writing any receipts. If one
    // write fails, a later slot release already knows what not to replay.
    crate::invariants::lock(&STARTUP_RECEIPTS).extend(repairs.iter().cloned());
    for ((_, room, post, member), recovered) in repairs {
        let result = match recovered {
            StartMemberOutcome::Started { mission_id } =>
                room_store::start_queued(store, &room, &post, &member, &mission_id),
            StartMemberOutcome::Refused { message } =>
                room_store::refuse_queued(store, &room, &post, &member, &message),
            _ => Ok(()),
        };
        if let Err(why) = result {
            eprintln!("A waiting room member's admission could not be recovered: {why}");
            return;
        }
    }
    drop(recovering);
    // We already scanned this startup's reservations above. The ordinary
    // slot wake has nothing to re-read from history on this same recovery.
    room_tasks::on_slot_released(&NativeRoomHost {store,engine:&InProcess});
}

/// A side's slot is shared by rooms; its reply is not.
pub fn on_slot_released(store: &Store) {
    let host = NativeRoomHost { store, engine:&InProcess };
    for ended in retry_exact_receipts(store,None) { room_tasks::finish_room_end(&host,&ended); }
    room_tasks::on_slot_released(&host);
}

/// Called from `native.rs` when any non-side run finishes (`roomTasks.onRunEnded`).
pub fn on_run_ended(store: &Store, mission_id: &str) {
    let host = NativeRoomHost { store, engine:&InProcess };
    for ended in retry_exact_receipts(store,Some(mission_id)) { room_tasks::finish_room_end(&host,&ended); }
    room_tasks::on_run_ended(&host, mission_id);
}

#[cfg(test)]
#[path = "rooms_run_end_tests.rs"]
pub(crate) mod rooms_run_end_tests;

#[cfg(test)]
mod review_tests {
    use super::*;

    /// Review (13 Nov): a member already busy in another run is Busy (asked again later), not a refusal said in the room.
    #[test]
    fn a_member_busy_in_another_run_is_busy_not_refused() {
        assert!(matches!(classify_send_error("Wren is already active in another run."), StartMemberOutcome::Busy));
        assert!(matches!(classify_send_error("A turn is already running in this conversation."), StartMemberOutcome::Busy));
        assert!(matches!(classify_send_error("Something else went wrong."), StartMemberOutcome::Refused { .. }));
    }
}

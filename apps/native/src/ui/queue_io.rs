//! Disk acknowledgments for a live window's queued drafts (Electron conversationQueue.ts:7–63).

use super::*;

type Rows = Vec<composer::QueuedRow>;
type SendLease = std::sync::Arc<locust_core::store::QueueDispatchLease>;
#[cfg(test)]
type ReadHook = std::sync::Arc<dyn Fn(&store::Store) -> Result<Rows, String> + Send + Sync>;
#[cfg(test)]
type WriteHook = std::sync::Arc<dyn Fn(&store::Store, &[composer::QueuedRow]) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
type DispatchHook = std::sync::Arc<dyn Fn(&str, &str) -> String + Send + Sync>;

enum Answer {
    Read(Result<Rows, String>),
    Written(Rows, Result<(), String>, Option<SendLease>),
    Finished(Vec<String>, Result<(), String>),
}

#[derive(Default)]
pub(crate) struct QueueIo {
    answer: Latest<Answer>,
    managed: bool,
    readable: Option<bool>,
    observed: Rows,
    pending_owned: Vec<String>,
    dispatch_leases: Vec<(Vec<String>, SendLease)>,
    writing: Option<Intent>,
    closing: bool,
    flush_result: Option<Result<(), String>>,
    returning: Vec<TrackedStart>,
    settled_ids: Vec<String>,
    deferred: std::collections::VecDeque<Intent>,
    #[cfg(test)]
    read_hook: Option<ReadHook>,
    #[cfg(test)]
    write_hook: Option<WriteHook>,
    #[cfg(test)]
    dispatch_hook: Option<DispatchHook>,
    #[cfg(test)]
    pub(super) desk_gate: Option<std::sync::Arc<dyn Fn()+Send+Sync>>,
}

impl QueueIo {
    pub(crate) fn set_waker(&self, wake: Waker) { self.answer.set_waker(wake); }
    pub(crate) fn managed(&self) -> bool { self.managed }
    pub(crate) fn writing(&self) -> bool { self.writing.is_some() }
    pub(crate) fn reading(&self) -> bool { self.managed && self.readable.is_none() }
    pub(crate) fn blocked(&self) -> bool {
        self.managed && (self.readable != Some(true) || self.writing())
    }

    /// An actual successful host reply owns both its attempt and its original
    /// queue IDs. Navigation and the sidebar's provisional rows prove nothing.
    pub(crate) fn admitted(&mut self, attempt: u64, originals: &[composer::QueuedRow]) {
        if !self.managed || originals.is_empty() { return; }
        let Some(at) = self.returning.iter().position(|entry|
            entry.attempt == attempt && entry.ids.iter().map(String::as_str).eq(originals.iter().map(|row| row.id.as_str()))
        ) else { return; };
        self.settled_ids.extend(self.returning.remove(at).ids);
    }
}

const CLOUD_WAITS_FOR_THE_TEAMMATE: &str = "Not sent: this teammate is still working. Send this to the cloud computer when that turn has finished.";

#[derive(PartialEq)]
struct DraftAtPress {
    key: Option<String>,
    page_visit: u64,
    text: String,
    attachments: Vec<String>,
    route: Option<RouteAtPress>,
    workspace: Option<String>,
    cloud_route: Option<Option<locust_core::cloud_turns::CloudAgent>>,
}

#[derive(PartialEq)]
struct RouteAtPress {
    teammate: String,
    runtime: Option<String>,
    model: Option<String>,
    account: Option<String>,
    mode: String,
    folder: Option<String>,
    pick: Option<TurnPick>,
}

impl DraftAtPress {
    fn capture(s: &State) -> Self {
        let route = composer_target(s).map(|target| {
            let teammate = target.teammate;
            let pick = target.pick(s).cloned();
            let runtime = pick.as_ref().and_then(|p| p.runtime.clone()).or_else(|| teammate.runtime.clone());
            let mode = target.mode(s, runtime.as_deref().unwrap_or_else(|| default_composer_runtime(s)));
            RouteAtPress {
                teammate: teammate.id.clone(), runtime, mode, pick, model: teammate.model.clone(),
                account: teammate.account.clone(), folder: teammate.folder.clone(),
            }
        });
        Self { key: conversation_draft_key(s), page_visit: s.page_visit, text: s.draft.text.clone(),
            attachments: s.attached.clone(), route, workspace: s.home.folder_path.clone(),
            cloud_route: crate::cloud_window::selected_agent(s) }
    }
    fn matches(&self, s: &State) -> bool { *self == Self::capture(s) }
    /// The same box, page and route, whatever has been typed or attached there since.
    fn same_place(&self, s: &State) -> bool {
        let now = Self::capture(s);
        self.key == now.key && self.page_visit == now.page_visit && self.route == now.route
            && self.workspace == now.workspace && self.cloud_route == now.cloud_route
    }
    /// The words and files pressed are all still there, with or without more after them.
    fn still_holds_it(&self, s: &State) -> bool {
        self.same_place(s) && s.draft.text.starts_with(&self.text) && self.attachments.iter().all(|file| s.attached.contains(file))
    }
}

/// The notes on the changes a queued message took into its words, and the conversation they were left in.
type NotesAtPress = (Option<String>, Vec<locust_core::diff_notes::DiffNote>);

struct TrackedStart {
    attempt: u64,
    ids: Vec<String>,
}

enum Intent {
    DeskAppend { store: store::Store, workspace: std::path::PathBuf, before: Rows,
        answer: std::sync::mpsc::Sender<Result<serde_json::Value,String>> },
    Rekey { from: String, to: String, hold: bool, cloud_mission: Option<String> },
    Add {
        row: composer::QueuedRow,
        draft: Option<(DraftAtPress, String, bool, bool, NotesAtPress)>,
        /// The page parts and their notes that went into its words.
        points: Vec<crate::page_points_ui::Part>,
    },
    Remove {
        row: composer::QueuedRow,
        edit: bool,
        draft: DraftAtPress,
        originals: Rows,
    },
    ClosingRestore,
    FinishReceipt,
    Steer { mission: String, text: String, originals: Rows },
    RestoreSteer { originals: Rows, refused: bool },
    Send {
        row: composer::QueuedRow,
        originals: Rows,
        draft: DraftAtPress,
    },
}

pub(super) fn begin(s: &mut State, store: store::Store) {
    s.queue_io.managed = true;
    s.queue_io.readable = None;
    s.queue_io.observed.clear();
    s.queue_io.pending_owned.clear();
    s.queue_io.dispatch_leases.clear();
    #[cfg(test)]
    let hook = s.queue_io.read_hook.clone();
    s.queue_io.answer.request(store, move |store| {
        #[cfg(test)]
        if let Some(read) = hook { return Answer::Read(read(&store)); }
        Answer::Read(composer::queue_store::recover_queue(&store))
    });
}

fn row(s: &State, text: String, attachments: Vec<String>) -> Option<composer::QueuedRow> {
    let (key, wait_for) = queue_route(s);
    let (cloud_runtime, cloud_after) = crate::cloud_window::queue_route_for_cloud(s);
    // Without a cloud turn before it, or one starting now, a saved row could never be sent: keep it in the box.
    let nowhere = cloud_after.is_none() && crate::send_away::cloud_queue_waiting(s).is_none();
    if cloud_runtime.is_some() && (nowhere || key != queue_key_now(s)) || cloud_runtime.is_none() && cloud_after.is_some() { return None; }
    Some(composer::QueuedRow {
        id: composer::new_queue_id(), key: key?, wait_for, text, origin: composer::Origin::Person,
        attachments, issue: None, restored: false, held: None, retry_at: None, tries: None, cloud_runtime, cloud_after,
    })
}

fn defer(s: &mut State, intent: Intent) -> bool {
    if s.queue_io.closing || s.queue_io.readable == Some(false) { return false; }
    s.queue_io.deferred.push_back(intent);
    start_edit(s);
    true
}

/// A start receipt may beat the disk answer for a queued message. Put its address
/// change behind those edits so their old write cannot put the message back on pending.
pub(super) fn rekey(s: &mut State, from: &str, to: &str, hold: bool, cloud_mission: Option<&str>) {
    let prior_edit = s.queue_io.writing.is_some() || !s.queue_io.deferred.is_empty();
    if prior_edit || s.queue_io.reading() || s.queue_rows.iter().any(|row| row.key == from) {
        defer(s, Intent::Rekey { from: from.to_owned(), to: to.to_owned(), hold, cloud_mission: cloud_mission.map(str::to_owned) });
    }
}

/// Toolbar-originated additions (such as Compact) leave the draft alone.
pub(super) fn add(s: &mut State, text: String, attachments: Vec<String>) -> bool {
    if !crate::send_away::claim_queue(s) { return false; }
    let Some(row) = row(s, text, attachments) else { return false; };
    defer(s, Intent::Add { row, draft: None, points: Vec::new() })
}

pub(super) fn enqueue(s: &mut State, text: String, attachments: Vec<String>, typed: String, running: bool, send_now: bool, notes: NotesAtPress) {
    // The saved queue takes no more than this (`queue_store`), so a retry could never have worked.
    if text.encode_utf16().count() > 8_000 {
        s.composer_note = Some("Too long to wait in the queue: 8,000 characters at most. Send it when this turn has finished.".into());
        return;
    }
    if !crate::send_away::claim_queue(s) { return; }
    let Some(mut row) = row(s, text, attachments) else {
        if crate::cloud_window::selected_agent(s).is_some() {
            s.composer_note = Some(CLOUD_WAITS_FOR_THE_TEAMMATE.into());
        }
        return;
    };
    row.issue = crate::issue_list::staged_for(s, &typed).map(|issue| issue.to_json());
    let draft = DraftAtPress::capture(s);
    let repeats = s.queue_io.deferred.iter().chain(s.queue_io.writing.iter()).any(|intent|
        matches!(intent, Intent::Add { draft: Some((old, ..)), .. } if old == &draft));
    if !repeats {
        let points = crate::page_points_ui::waiting(s);
        defer(s, Intent::Add { row, draft: Some((draft, typed, running, send_now, notes)), points });
    }
}

pub(super) fn remove(s: &mut State, row: composer::QueuedRow, edit: bool) -> bool {
    let draft = DraftAtPress::capture(s);
    defer(s, Intent::Remove { row, edit, draft, originals: Vec::new() })
}

/// An edit waiting for an earlier I/O operation is evaluated against the last
/// durably acknowledged list rather than the earlier display.
fn start_edit(s: &mut State) {
    if s.queue_io.blocked() || (!s.queue_io.closing && s.queue_in_flight.is_some()) { return; }
    while let Some(mut intent) = s.queue_io.deferred.pop_front() {
        let rows = match &mut intent {
            Intent::Rekey { from, to, hold, cloud_mission } => {
                if !s.queue_rows.iter().any(|row| row.key == *from) { continue; }
                let mut rows = s.queue_rows.clone();
                composer::queue::rekey_start_rows(&mut rows, from, to, *hold, cloud_mission.as_deref());
                rows
            }
            Intent::Add { row, .. } => {
                let mut rows = s.queue_rows.clone();
                rows.push(row.clone());
                rows
            }
            Intent::Remove { row, originals, .. } => {
                let own = composer::queued_in(&s.queue_rows, Some(&row.key));
                if !own.first().is_some_and(|front| front.id == row.id) { continue; }
                let own = composer::queue::displayed_queue(&own);
                row.text = own.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n\n");
                row.attachments = own.iter().flat_map(|r| r.attachments.iter().cloned()).collect();
                *originals = own.iter().map(|r| (**r).clone()).collect();
                let ids: std::collections::HashSet<_> = own.iter().map(|r| &r.id).collect();
                s.queue_rows.iter().filter(|r| r.key != row.key || !ids.contains(&r.id)).cloned().collect()
            }
            Intent::DeskAppend { .. } => unreachable!("A desk write never queues behind a pending acknowledgement"),
            Intent::RestoreSteer { originals, .. } => {
                let mut rows=originals.clone();
                rows.extend(s.queue_rows.iter().filter(|r| !originals.iter().any(|old|old.id==r.id)).cloned());
                rows
            }
            Intent::Steer { .. } => unreachable!("Steer never queues behind a pending acknowledgment"),
            Intent::FinishReceipt => unreachable!("Receipt cleanup writes immediately"),
            Intent::ClosingRestore => unreachable!("Closing restore writes immediately"),
            Intent::Send { .. } => unreachable!("Send never queues behind a pending acknowledgment"),
        };
        write(s, rows, intent);
        return;
    }
}

/// The phone's request worker asks the queue's existing window owner,
/// never a second writer with its own mutable row list. The Electron
/// replace shape does not distinguish an Edit/Delete from a send removal.
pub(crate) fn desk_append(s:&mut State, workspace:std::path::PathBuf, value:serde_json::Value,
    answer:std::sync::mpsc::Sender<Result<serde_json::Value,String>>) -> bool {
    let unavailable=|answer:std::sync::mpsc::Sender<_>,why:&str|{
        let _=answer.send(Ok(serde_json::json!({"ok":false,"message":why})));false
    };
    let Some(store)=s.data.clone() else{return unavailable(answer,"Saved messages are unavailable.");};
    if !s.queue_io.managed || s.queue_io.blocked() || s.queue_io.closing
        || !s.queue_io.returning.is_empty() || !s.queue_io.settled_ids.is_empty()
        || !s.queue_io.deferred.is_empty() || s.queue_in_flight.is_some()
        || s.steering.is_pending() || s.queue_send_now.is_some()
        || s.queue_rows.iter().any(|r|!r.restored||r.held.is_some()||r.cloud_runtime.is_some()||r.wait_for.is_some()){
        return unavailable(answer,"Saved messages are being used in Locust on your computer. Review them there.");
    }
    let Ok(rows)=composer::queue_store::saved_queued_messages(&value) else{
        return unavailable(answer,"This queue change was not saved. Your queued messages are still here; try again.");
    };
    let before=s.queue_rows.clone();
    write(s,rows,Intent::DeskAppend{store,workspace,before,answer});
    true
}

fn write(s: &mut State, rows: Rows, intent: Intent) {
    let Some(store) = s.data.clone() else { return; };
    let originals = match &intent {
        Intent::Send { originals, .. } | Intent::Steer { originals, .. } | Intent::Remove { edit:true,originals,.. } => Some(originals.clone()),
        _ => None,
    };
    let desk=match &intent {
        Intent::DeskAppend{workspace,before,..}=>Some((workspace.clone(),before.clone())),
        _=>None,
    };
    let editing=matches!(&intent,Intent::Remove{edit:true,..});
    let before = s.queue_io.observed.clone();
    let returning = s.queue_io.pending_owned.clone();
    let refused: Vec<String> = match &intent {
        Intent::RestoreSteer { originals, refused: true } => originals.iter().map(|r|r.id.clone()).collect(),
        _ => Vec::new(),
    };
    s.queue_io.writing = Some(intent);
    #[cfg(test)]
    let desk_gate=s.queue_io.desk_gate.clone();
    #[cfg(test)]
    let hook = s.queue_io.write_hook.clone();
    s.queue_io.answer.request((store, rows, originals,desk,before,returning,refused,editing), move |(store, rows, originals,desk,before,returning,refused,editing)| {
        if let Some((workspace,before))=desk{
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                #[cfg(test)]
                if let Some(gate)=desk_gate{gate();}
                composer::queue_store::append_for_desk(&store,&workspace,&before,&rows)
            })).unwrap_or_else(|_|Err("The queue change could not be confirmed. Review saved messages before trying again.".into()));
            return match result{Ok(saved)=>Answer::Written(saved,Ok(()),None),Err(why)=>Answer::Written(rows,Err(why),None)};
        }
        // The lease is taken on this worker before reserving any words. It
        // travels with the acknowledgement, so even a resting/unread window
        // keeps the journal live until its own answer clears the last ID.
        let lease = if let Some(first) = originals.as_ref().and_then(|rows|rows.first()) {
            match store.hold_queue_dispatch(&first.key) {
                Ok(lease) => Some(std::sync::Arc::new(lease)),
                Err(why) => return Answer::Written(rows,Err(why),None),
            }
        } else { None };
        #[cfg(test)]
        if let Some(write) = hook {
            // The seam holds the removal itself, not the original-word receipt.
            let reply = if let Some(originals) = &originals {
                composer::read_queue(&store).and_then(|before| composer::queue_store::write_dispatch(&store, &before, originals))
            } else { Ok(()) };
            let reply = reply.and_then(|()| write(&store, &rows));
            return Answer::Written(rows, reply, lease);
        }
        match composer::queue_store::write_observed_kind(&store, &before, &rows, originals.as_deref(), &returning, &refused, true,editing) {
            Ok(saved) => Answer::Written(saved, Ok(()), lease),
            Err(why) => Answer::Written(rows, Err(why), None),
        }
    });
}

pub(super) fn steer_row(s: &mut State, mission: String, text: String, originals: Rows) -> bool {
    if s.queue_io.blocked() || s.queue_io.closing || s.steering.is_pending() { return false; }
    let rest = s.queue_rows.iter().filter(|r|!originals.iter().any(|old|old.id==r.id)).cloned().collect();
    write(s,rest,Intent::Steer{mission,text,originals});
    true
}

pub(super) fn steer_returned(s:&mut State, mut originals: Rows, given: locust_core::mid_turn::Given) {
    use locust_core::mid_turn::Given;
    match given {
        Given::Steered | Given::Already => {
            finish_known_refusal(s, originals.into_iter().map(|r|r.id).collect());
        }
        Given::Refused | Given::Unknown => {
            let refused = given == Given::Refused;
            if !refused {
                for row in &mut originals {
                    row.held = Some(composer::queue::QUEUE_UNCERTAIN_NOTE.into());
                }
            }
            // Both returns go through the queue worker and the lease remains
            // live until the restored rows and journal removal land together.
            defer(s,Intent::RestoreSteer { originals, refused });
        }
    }
}

pub(super) fn send_row(s: &mut State, key: String, mut row: composer::QueuedRow, rest: Rows, forced: bool) {
    let original = s.draft.text.clone();
    s.draft.replace_text(&composer::with_attachments(&row.text, &row.attachments));
    let can = can_send(s) && s.compare.composer_mode == compare_view::CompareComposerMode::Direct
        && !crate::folder_confirmation::hold_send(s);
    if !can { disarm_blocked_send(s, &key, forced); }
    s.draft.replace_text(&original);
    if !can { return; }
    let mut remaining = s.queue_rows.len() - rest.len();
    let originals = s.queue_rows.iter().filter(|r| {
        if r.key == key && remaining > 0 { remaining -= 1; true } else { false }
    }).cloned().collect();
    if s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
    if forced { row.held = Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into()); }
    let draft = DraftAtPress::capture(s);
    write(s, rest, Intent::Send { row, originals, draft });
}

pub(crate) fn poll_queue_io(s: &mut State, tx: &mut Tx) -> bool {
    let changed = match s.queue_io.answer.take() {
        Some(Answer::Read(result)) => {
            s.queue_io.readable = Some(result.is_ok());
            match result {
                Ok(mut rows) => {
                    s.queue_io.observed = rows.clone();
                    composer::queue_store::recover_starting_keys(&mut rows);
                    s.queue_rows = rows;
                    s.queue_error = None;
                }
                Err(message) => {
                    s.queue_io.deferred.clear();
                    s.queue_error = Some(format!("Saved messages could not be read. Reopen Locust to try again; the saved file has been kept. ({message})"));
                }
            }
            true
        }
        Some(Answer::Written(rows, result, lease)) => {
            if let Some(intent) = s.queue_io.writing.take() {
                if let Intent::DeskAppend { store, answer, .. } = intent {
                    let same=s.data.as_ref().is_some_and(|current|current.root()==store.root()&&current.electron()==store.electron());
                    let reply=match result{
                        Ok(())=>{
                            let public=composer::queue_store::serialize_queued(&rows).and_then(|text|
                                serde_json::from_str::<serde_json::Value>(&text).map_err(|_|"Saved messages could not be read.".into()));
                            if same{s.queue_io.observed=rows.clone();s.queue_rows=rows;s.queue_error=None;}
                            public.map(|public|serde_json::json!({"ok":true,"rows":public["rows"]}))
                        }
                        Err(message)=>Ok(serde_json::json!({"ok":false,"message":message})),
                    };
                    let _=answer.send(reply);
                    finish_proven_receipts(s);
                    start_edit(s);
                    return true;
                }
                match result {
                    Ok(()) => {
                        if let Intent::Send { originals, .. } | Intent::Steer { originals, .. } | Intent::Remove {edit:true,originals,..} = &intent {
                            let ids: Vec<_> = originals.iter().map(|r|r.id.clone()).collect();
                            s.queue_io.pending_owned.extend(ids.iter().cloned());
                            if let Some(lease) = lease { s.queue_io.dispatch_leases.push((ids,lease)); }
                        } else {
                            s.queue_io.pending_owned.retain(|id| !rows.iter().any(|r| &r.id == id));
                            let owned = &s.queue_io.pending_owned;
                            s.queue_io.dispatch_leases.retain(|(ids,_)|ids.iter().any(|id|owned.contains(id)));
                        }
                        s.queue_io.observed = rows.clone();
                        s.queue_rows = rows;
                        s.queue_error = None;
                        acknowledged(s, tx, intent);
                    }
                    Err(message) => {
                        s.queue_error = Some(if message == composer::queue_store::QUEUE_CHANGED {
                            // The checked writer has confirmed a stale view, not the
                            // old list's continued existence. Say its refusal directly.
                            message
                        } else {
                            format!("This queue change was not saved. Your queued messages are still here; try again. ({message})")
                        });
                        if let Intent::Rekey { from, to, .. } = &intent {
                            composer::queue::rekey_start_rows(&mut s.queue_rows, from, to, true, None);
                            if s.queue_send_now.as_ref().is_some_and(|(key,_)|key==to) { s.queue_send_now = None; }
                        }
                        if let Intent::Steer { originals, .. } = &intent {
                            for row in &mut s.queue_rows {
                                if originals.iter().any(|r|r.id==row.id) { row.held=Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into()); }
                            }
                        }
                        // Its words are in neither the box nor the list: shown here held, they are in the next write too.
                        if let Intent::RestoreSteer { originals, .. } = &intent {
                            let mut back = originals.clone();
                            for row in &mut back { row.held.get_or_insert_with(|| QUEUED_SEND_NOT_ACKNOWLEDGED.into()); }
                            back.extend(s.queue_rows.iter().filter(|r| !originals.iter().any(|old| old.id == r.id)).cloned());
                            s.queue_rows = back;
                        }
                        if let Intent::Send { row, .. } = intent
                            && let Some(front) = s.queue_rows.iter_mut().find(|front| front.key == row.key && front.id == row.id)
                        {
                            front.held = Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into());
                        }
                    }
                }
            }
            true
        }
        Some(Answer::Finished(ids, result)) => {
            s.queue_io.writing = None;
            match result {
                Err(message) => s.queue_error = Some(format!("The sent queue receipt could not be saved. Its words may be offered back held. ({message})")),
                Ok(()) => {
                    s.queue_io.pending_owned.retain(|id| !ids.contains(id));
                    let owned = &s.queue_io.pending_owned;
                    s.queue_io.dispatch_leases.retain(|(ids,_)|ids.iter().any(|id|owned.contains(id)));
                }
            }
            true
        }
        None => false,
    };
    finish_proven_receipts(s);
    start_edit(s);
    changed
}

/// Reply handlers have proved these exact IDs were admitted or definitely
/// refused. Serialize their cleanup behind the current queue write, never
/// infer proof from a missing flight, a page visit, or a list refresh.
fn finish_proven_receipts(s: &mut State) {
    if s.queue_io.blocked() || s.queue_io.settled_ids.is_empty() { return; }
    let Some(store) = s.data.clone() else { return; };
    let ids = std::mem::take(&mut s.queue_io.settled_ids);
    s.queue_io.writing = Some(Intent::FinishReceipt);
    s.queue_io.answer.request((store, ids), move |(store, ids)| {
        let result = composer::queue_store::finish_dispatch(&store, &ids);
        Answer::Finished(ids, result)
    });
}

/// The few synchronous queue changes (restoring a refused send, steering,
/// a live handoff) must use the same observed baseline as the disk worker.
pub(super) fn persist_observed(s: &mut State, store: &store::Store) -> Result<(), String> {
    let saved = composer::queue_store::write_observed(store, &s.queue_io.observed,
        &s.queue_rows, None, &s.queue_io.pending_owned, false)?;
    s.queue_io.pending_owned.retain(|id| !saved.iter().any(|r| &r.id == id));
    let owned = &s.queue_io.pending_owned;
    s.queue_io.dispatch_leases.retain(|(ids,_)|ids.iter().any(|id|owned.contains(id)));
    s.queue_io.observed = saved.clone();
    s.queue_rows = saved;
    Ok(())
}

/// Carry the one new durable hold into visible rows without dropping host
/// rows or changing other ephemeral queue state.
pub(super) fn carry_uncertainty(rows: &mut Rows, saved: &[composer::QueuedRow]) {
    for row in rows {
        if saved.iter().any(|item| item.id == row.id && item.held.as_deref() == Some(composer::queue::QUEUE_UNCERTAIN_NOTE)) {
            row.held = Some(composer::queue::QUEUE_UNCERTAIN_NOTE.into());
        }
    }
}

pub(super) fn forget_receipt_tracking(s: &mut State, ids: &[String]) {
    s.queue_io.returning.retain(|entry| !entry.ids.iter().any(|id| ids.contains(id)));
}

pub(super) fn finish_known_refusal(s: &mut State, ids: Vec<String>) {
    forget_receipt_tracking(s, &ids);
    s.queue_io.settled_ids.extend(ids);
    finish_proven_receipts(s);
}

/// Put words that left the saved queue but reached no box or turn back at the front, held. They are in the window's
/// list before the write, so a write that fails leaves them, and every other row, for the next one.
fn put_back(s: &mut State, mut originals: Rows) {
    for original in &mut originals { original.held.get_or_insert_with(|| QUEUED_SEND_NOT_ACKNOWLEDGED.into()); }
    originals.append(&mut s.queue_rows);
    s.queue_rows = originals.clone();
    write(s, originals, Intent::ClosingRestore);
}

fn acknowledged(s: &mut State, tx: &mut Tx, intent: Intent) {
    if s.queue_io.closing {
        // A Send whose removal has just landed must not start a turn during shutdown.
        // Put the original rows back through the same bounded background write.
        // Words taken out for Edit would go to a box that is about to close.
        if let Intent::Send { originals, .. } | Intent::Steer { originals, .. } | Intent::Remove { edit: true, originals, .. } = intent {
            put_back(s, originals);
        }
        return;
    }
    // The words are saved with these notes in them, whatever the box did meanwhile.
    if let Intent::Add { draft: Some((.., (owner, notes))), .. } = &intent { s.diff_notes.went(owner.as_ref(), notes); }
    match intent {
        Intent::Add { row, draft: Some((draft, typed, running, send_now, _)), points } if draft.still_holds_it(s) => {
            crate::tag_send::send_tags(s, &composer::with_attachments(&typed, &draft.attachments));
            crate::page_points_ui::went(s, &points);
            // Left in the box, the words now queued would go twice. What was typed while they were saved stays.
            let since = s.draft.text[draft.text.len()..].trim_start().to_owned();
            s.draft.clear();
            if !since.is_empty() { s.draft.replace_text(since); }
            s.attached.retain(|file| !draft.attachments.contains(file));
            s.tagged.clear();
            s.off_the_queue = false;
            // A checkbox or button held across persistence must not stop a different live turn.
            let same_front=queue_front(s).is_some_and(|front|front.key==row.key&&front.id==row.id);
            if same_front&&running && queue_on_screen_running(s) && send_now {
                s.queue_send_now = Some((row.key,row.id));
                stop(s);
            } else if same_front&&running && queue_on_screen_running(s) {
                steer_queued_now(s);
            }
        }
        Intent::Remove { row, edit, draft, originals } if draft.matches(s) => {
            if s.queue_send_now.as_ref().is_some_and(|(key,id)|originals.iter().any(|r|&r.key==key&&&r.id==id)){s.queue_send_now=None;}
            if edit {
                super::give_back_queued(s, &row.text, row.attachments);
                finish_known_refusal(s,originals.into_iter().map(|original|original.id).collect());
            }
            s.off_the_queue = edit;
        }
        // The box moved, was typed in or changed routes while the removal was being saved. Electron's Edit always
        // hands the words back (App.tsx); here they go back where they were queued.
        Intent::Remove { edit, originals, .. } => {
            if s.queue_send_now.as_ref().is_some_and(|(key,id)|originals.iter().any(|r|&r.key==key&&&r.id==id)){s.queue_send_now=None;}
            if edit{put_back(s,originals);}
        },
        Intent::Steer { mission, text, originals } => {
            super::start_steering(s,mission,text,originals);
        }
        Intent::Send { row, originals, draft } => {
            let ids = originals.iter().map(|original| original.id.clone()).collect();
            s.queue_originals = originals;
            // What is typed in the box meanwhile does not matter to a row that goes by itself.
            if !draft.same_place(s) || queue_key_now(s).as_deref() != Some(row.key.as_str()) || turn_running(s) {
                keep_unacknowledged_queue_row(s, row);
                return;
            }
            let draft = s.draft.text.clone();
            s.draft.replace_text(&composer::with_attachments(&row.text, &row.attachments));
            s.queue_in_flight = Some(row);
            let before = s.send_starts;
            dispatch(s, tx);
            let attempt = crate::send_away::attempt_on_screen(s);
            if s.send_starts != before && attempt != u64::MAX {
                s.queue_io.returning.push(TrackedStart { attempt, ids });
            }
            if s.flight.is_none() && let Some(row) = s.queue_in_flight.take() {
                keep_unacknowledged_queue_row(s, row);
            }
            s.draft.replace_text(&draft);
        }
        _ => {}
    }
}

/// index.ts:11535,11519: flush the serial queue before disposing the mission service.
/// Only close/quit waits. An idle window has no new wake. On timeout the old durable
/// file is left alone, and no acknowledged removal can dispatch while closing.
pub(crate) fn flush_queue_for_quit(s: &mut State, tx: &mut Tx) -> Result<(), String> {
    flush_until(s, tx, std::time::Instant::now() + std::time::Duration::from_secs(6))
}

fn flush_until(s: &mut State, tx: &mut Tx, deadline: std::time::Instant) -> Result<(), String> {
    if !s.queue_io.managed { return Ok(()); }
    if let Some(answer) = &s.queue_io.flush_result { return answer.clone(); }
    s.queue_io.closing = true;
    let mut failure = None;
    let answer = loop {
        let changed = poll_queue_io(s, tx);
        if changed && let Some(error) = s.queue_error.clone() { failure = Some(error); }
        if !s.queue_io.writing() && s.queue_io.deferred.is_empty() {
            break failure.map_or(Ok(()), Err);
        }
        if std::time::Instant::now() >= deadline {
            break Err("Shutdown did not finish saving queued messages within 6000ms; leaving anyway.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    s.queue_io.flush_result = Some(answer.clone());
    answer
}

fn dispatch(s: &mut State, tx: &mut Tx) {
    #[cfg(test)]
    if let Some(fake) = s.queue_io.dispatch_hook.clone() {
        let Some(target) = composer_target(s) else { return; };
        let teammate_id = target.teammate.id.clone();
        let conversation_id = target.conversation_id().map(str::to_owned);
        let message = s.draft.text.clone();
        s.flight = Some(Flight { teammate_id, conversation_id: conversation_id.clone(), header: None,
            after_tip: None, message: Some(message.clone()) });
        s.sending.request((conversation_id, message), move |(id, prompt)| {
            Err(fake(id.as_deref().unwrap_or_default(), &prompt))
        });
        return;
    }
    send(s, tx);
}

#[cfg(test)]
#[path = "queue_io_tests.rs"]
mod tests;

#[cfg(test)]
mod job201_recovery_tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    struct Disk(std::path::PathBuf, store::Store);
    impl Disk {
        fn new(rows: serde_json::Value) -> Self {
            let root = std::env::temp_dir().join(format!("locust-job201-{}", native::uuid_v4().unwrap()));
            std::fs::create_dir_all(root.join("electron")).unwrap();
            let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
            let path = composer::queue_store::queue_path(&store).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, serde_json::json!({"schemaVersion":1,"rows":rows}).to_string()).unwrap();
            Self(root,store)
        }
        fn state(&self) -> State {
            let mut s = State::default();
            s.data = Some(self.1.clone());
            s.engine = Some(Kind::Native);
            s.teammates.push(Teammate {
                id:"tm_wren".into(), name:"Wren".into(), role:"Code".into(), runtime:Some("codex".into()),
                model:Some("gpt-5.6-luna".into()), account:None, busy:false, runs_in:"ask".into(),
                folder:Some(self.0.to_string_lossy().into_owned()),
            });
            s.conversations.insert("tm_wren".into(), Conversation {conversation_id:Some("run_one".into()), ..Default::default()});
            crate::pages::show(&mut s, crate::pages::Page::Conversation);
            s
        }
        fn rows(&self) -> Rows { composer::read_queue(&self.1).unwrap() }
    }
    impl Drop for Disk { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn boot(disk: &Disk) -> (State, mpsc::Receiver<()>) {
        let mut s = disk.state();
        let (wake, ready) = mpsc::channel();
        s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        begin(&mut s, disk.1.clone());
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(poll_queue_io(&mut s, &mut Tx::default()));
        (s,ready)
    }

    #[test]
    fn job201_kill_between_queue_removal_and_start_answer_recovers_every_word_held() {
        // Electron conversationQueue.ts:44–63 has the same remove/dispatch gap.
        // The app's real Send now starts a durable removal. Reopen without taking
        // its answer (as if the process had died after the write).
        let disk = Disk::new(serde_json::json!([
            {"id":"one","key":"run_one","text":"First words.","attachments":["note.txt"]},
            {"id":"two","key":"run_one","text":"Second words."},
            {"id":"other","key":"run_other","text":"Other words."}
        ]));
        let (mut s, ready) = boot(&disk);
        let (sent, heard) = mpsc::channel();
        s.queue_io.dispatch_hook = Some(Arc::new(move |_, _| { let _ = sent.send(()); "Fixture refusal".into() }));
        press_queue_send(&mut s, &mut Tx::default(), "run_one", "one", false);
        ready.recv_timeout(Duration::from_secs(30)).expect("the removal landed");
        assert_eq!(disk.rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["other"]);
        drop(s);
        assert!(heard.try_recv().is_err(),"the old window didn't take the removal answer");
        let (mut reopened, _ready) = boot(&disk);
        assert_eq!(reopened.queue_rows.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["one","two","other"]);
        assert_eq!(reopened.queue_rows[0].attachments,["note.txt"]);
        for row in &reopened.queue_rows[..2] {
            assert!(row.held.as_deref().is_some_and(|note|note.contains("may already have been sent")));
        }
        drain_queue_after_turn(&mut reopened,&mut Tx::default());
        assert!(reopened.queue_in_flight.is_none() && !reopened.queue_io.writing(),"unknown receipt must never replay");
        let (again, _) = boot(&disk);
        assert_eq!(again.queue_rows, reopened.queue_rows, "held words survive another restart");
    }

    #[test]
    fn job201_quit_deadline_reports_the_unfinished_write_without_dispatching() {
        let disk = Disk::new(serde_json::json!([{"id":"one","key":"run_one","text":"First words."}]));
        let (mut s, ready) = boot(&disk);
        let (entered, writing) = mpsc::channel();
        let (release, waiting) = mpsc::channel();
        let waiting = std::sync::Mutex::new(waiting);
        s.queue_io.write_hook = Some(Arc::new(move |store, rows| {
            entered.send(()).unwrap();
            waiting.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            composer::write_queue(store,rows).map(|_| ())
        }));
        press_queue_send(&mut s,&mut Tx::default(),"run_one","one",false);
        writing.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(flush_until(&mut s,&mut Tx::default(),std::time::Instant::now()).unwrap_err().contains("Shutdown did not finish"));
        assert!(s.flight.is_none());
        assert_eq!(disk.rows()[0].text, "First words.");
        // The worker is allowed to finish, but its result is never sent after
        // the quit deadline; the durable receipt is reopened held.
        release.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        drop(s);
        let (reopened, _) = boot(&disk);
        assert_eq!(reopened.queue_rows[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
    }

    #[test]
    fn job201_quit_does_not_dispatch_a_removal_that_lands_during_shutdown() {
        let disk = Disk::new(serde_json::json!([{"id":"one","key":"run_one","text":"First words."}]));
        let (mut s, ready) = boot(&disk);
        let (sent, dispatched) = mpsc::channel();
        s.queue_io.dispatch_hook = Some(Arc::new(move |_, _| { sent.send(()).unwrap(); "Fixture refusal".into() }));
        press_queue_send(&mut s,&mut Tx::default(),"run_one","one",false);
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(disk.rows().is_empty(), "the removal has landed, its UI answer has not");
        assert!(flush_queue_for_quit(&mut s,&mut Tx::default()).is_ok());
        assert!(dispatched.try_recv().is_err(), "quitting does not admit a fresh turn");
        assert!(s.flight.is_none());
        assert_eq!(disk.rows()[0].text,"First words.");
    }

    #[test]
    fn job201_a_dropped_window_after_dispatch_but_before_answer_reopens_held() {
        let disk = Disk::new(serde_json::json!([{"id":"one","key":"run_one","text":"First words."}]));
        let (mut s, ready) = boot(&disk);
        let (sent, dispatched) = mpsc::channel();
        let (answer, waiting) = mpsc::channel();
        let waiting = std::sync::Mutex::new(waiting);
        s.queue_io.dispatch_hook = Some(Arc::new(move |_, _| {
            sent.send(()).unwrap();
            let _ = waiting.lock().unwrap().recv_timeout(Duration::from_secs(30));
            "Fixture refusal".into()
        }));
        press_queue_send(&mut s,&mut Tx::default(),"run_one","one",false);
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        poll_queue_io(&mut s,&mut Tx::default());
        dispatched.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(disk.rows().is_empty());
        drop(s);
        answer.send(()).unwrap();
        let (mut reopened, _) = boot(&disk);
        assert_eq!(reopened.queue_rows[0].text, "First words.");
        assert_eq!(reopened.queue_rows[0].held.as_deref(), Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
        drain_queue_after_turn(&mut reopened,&mut Tx::default());
        assert!(reopened.flight.is_none() && !reopened.queue_io.writing());
    }

    #[test]
    fn job201_live_unanswered_transport_puts_uncertain_words_back_held() {
        let disk = Disk::new(serde_json::json!([{"id":"one","key":"run_one","text":"First words."}]));
        let (mut s, ready) = boot(&disk);
        s.browser.initialized = true;
        let _host = native::hooks::install(disk.1.clone(),None);
        s.test_send = Some(Arc::new(|_, _| Err("Locust's engine did not answer: fixture lost receipt".into())));
        let (wake, sent) = mpsc::channel();
        s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        press_queue_send(&mut s,&mut Tx::default(),"run_one","one",false);
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        poll_queue_io(&mut s,&mut Tx::default());
        sent.recv_timeout(Duration::from_secs(30)).unwrap();
        crate::poll_data(&mut s,0.0,&mut Tx::default());
        assert_eq!(s.queue_rows[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
        assert_eq!(disk.rows()[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
        drain_queue_after_turn(&mut s,&mut Tx::default());
        assert!(s.flight.is_none() && !s.queue_io.writing());
    }

    #[test]
    fn job201_matching_start_answer_removes_its_receipt_but_not_an_unrelated_one() {
        let disk = Disk::new(serde_json::json!([
            {"id":"one","key":"run_one","text":"First words."},
            {"id":"other","key":"run_other","text":"Unknown words."}
        ]));
        let (mut s, ready) = boot(&disk);
        s.browser.initialized = true;
        let _host = native::hooks::install(disk.1.clone(),None);
        // The real send path, with only the host boundary replaced.
        s.test_send = Some(Arc::new(|target, prompt| {
            assert_eq!(target.as_deref(),Some("run_one"));
            assert_eq!(prompt,"First words.");
            Ok(Started {conversation_id:"run_one".into(),mode:"ask".into(),turn:Some("turn_one".into())})
        }));
        let (wake, sent) = mpsc::channel();
        s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        // A second, unrelated receipt is left on the shelf (no live host).
        let other = s.queue_rows.pop().unwrap();
        composer::queue_store::write_dispatch(&disk.1, &s.queue_rows, &[other]).unwrap();
        // This window sent it, so the list it last saw on disk no longer has it either.
        s.queue_io.observed = s.queue_rows.clone();
        s.queue_io.returning.push(TrackedStart {attempt:17,ids:vec!["other".into()]});
        press_queue_send(&mut s,&mut Tx::default(),"run_one","one",false);
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        poll_queue_io(&mut s,&mut Tx::default());
        sent.recv_timeout(Duration::from_secs(30)).expect("the real host answer landed");
        assert_eq!(s.queue_io.returning.len(),2);
        crate::poll_data(&mut s,0.0,&mut Tx::default());
        ready.recv_timeout(Duration::from_secs(30)).expect("the exact admission's receipt was saved");
        poll_queue_io(&mut s,&mut Tx::default());
        let (reopened, _) = boot(&disk);
        assert_eq!(reopened.queue_rows.len(),1);
        assert_eq!(reopened.queue_rows[0].id,"other");
        assert_eq!(reopened.queue_rows[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
    }

    #[test]
    fn job202_admission_must_name_the_original_attempt_and_whole_fold() {
        let disk = Disk::new(serde_json::json!([
            {"id":"one","key":"run_one","text":"First words."},
            {"id":"two","key":"run_one","text":"Second words."},
            {"id":"other","key":"run_one","text":"Unconfirmed else."}
        ]));
        let (mut s, _) = boot(&disk);
        let rows = s.queue_rows.clone();
        composer::queue_store::write_dispatch(&disk.1, &[], &rows).unwrap();
        s.queue_rows.clear();
        s.queue_io.returning.push(TrackedStart {attempt:7,ids:vec!["one".into(),"two".into()]});
        s.queue_io.admitted(6,&rows[..2]); // another attempt
        s.queue_io.admitted(7,&rows[..1]); // not the fold we sent
        s.queue_io.admitted(7,&rows[2..]); // another send in the same conversation
        finish_proven_receipts(&mut s);
        assert!(!s.queue_io.writing());
        let (reopened, _) = boot(&disk);
        assert_eq!(reopened.queue_rows.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["one","two","other"]);
        assert!(reopened.queue_rows.iter().all(|r| r.held.as_deref() == Some(composer::queue::QUEUE_UNCERTAIN_NOTE)));
    }

    // conversationQueue.ts:44–63: success consumes exactly the rows removed
    // for that send, irrespective of whether the conversation is still shown.
    #[test]
    fn job202_an_admitted_detached_queue_send_does_not_return_held_but_an_unknown_one_does() {
        use rune::{Env, Runtime};
        for (first, confirmed) in [(false, true), (true, true), (false, false)] {
            let key = if first { "pending:tm_wren" } else { "run_one" };
            let admitted = if first { "run_admitted" } else { "run_one" };
            let disk = Disk::new(serde_json::json!([
                {"id":"one","key":key,"text":"First words."},
                {"id":"two","key":key,"text":"Second words."},
                {"id":"other","key":"run_other","text":"Unconfirmed elsewhere."}
            ]));
            let (mut s, ready) = boot(&disk);
            s.browser.initialized = true;
            let _host = native::hooks::install(disk.1.clone(), None);
            if first { s.conversations.get_mut("tm_wren").unwrap().conversation_id = None; }

            // Another genuinely uncertain original must never be cleared by
            // this success. It has no relationship to this send's attempt.
            let other = s.queue_rows.pop().unwrap();
            composer::queue_store::write_dispatch(&disk.1, &s.queue_rows, &[other]).unwrap();
            // This window sent it, so the list it last saw on disk no longer has it either.
            s.queue_io.observed = s.queue_rows.clone();
            let (entered, started) = mpsc::channel();
            let (release, waiting) = mpsc::channel();
            let waiting = std::sync::Mutex::new(waiting);
            s.test_send = Some(Arc::new(move |target, prompt| {
                assert_eq!(target.as_deref(), if first { None } else { Some("run_one") });
                assert_eq!(prompt, "First words.\n\nSecond words.");
                entered.send(()).unwrap();
                waiting.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
                if confirmed {
                    Ok(Started { conversation_id: admitted.into(), mode: "ask".into(), turn: Some("turn_accepted".into()) })
                } else {
                    Err("Locust's engine did not answer: fixture lost receipt".into())
                }
            }));
            let (wake, answered) = mpsc::channel();
            let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
            s.sending.set_waker(waker.clone());
            s.send_waker = Some(waker);
            let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let [x,y,w,h] = rt.elements().into_iter().find(|e| !e.exiting
                && e.text.as_deref() == Some("Send now") && e.path.contains("/queued"))
                .expect("the actual queued Send now is mounted").rect;
            rt.pointer_down(x+w/2., y+h/2.);
            rt.pointer_up(x+w/2., y+h/2.);
            rt.frame(0.016);
            ready.recv_timeout(Duration::from_secs(30)).expect("queue removal written");
            rt.update(|s,tx| { poll_queue_io(s,tx); });
            started.recv_timeout(Duration::from_secs(30)).expect("the actual send reached the held host");
            assert!(disk.rows().is_empty());

            // Leave this conversation via the real sidebar button. Wait for
            // its host answer while the other screen has no such flight.
            rt.frame(0.016);
            let (x,y) = rt.find("sidebar-home-button").expect("Home button");
            rt.pointer_down(x,y);
            rt.pointer_up(x,y);
            rt.frame(0.016);
            assert!(pages::is(&rt.state,pages::Page::Home));
            if first {
                rt.state.recents.cancel();
                // A late list can already have the first conversation. This
                // receipt has no provisional admitted sidebar row to observe.
                rt.state.recent.push(ConversationRow {
                    id: admitted.into(), teammate: "Wren".into(), title: "First words.".into(),
                    started_by: "the person".into(), state: "running".into(), updated: String::new(),
                });
            }
            release.send(()).unwrap();
            answered.recv_timeout(Duration::from_secs(30)).expect("the detached host answer landed");
            rt.update(|s,tx| { crate::poll_data(s,0.0,tx); });
            assert!(rt.state.detached_sends.is_empty(), "the detached receipt was taken");
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            while rt.state.queue_io.writing() {
                assert!(std::time::Instant::now() < deadline, "the queue receipt did not settle");
                ready.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap();
                rt.update(|s,tx| { poll_queue_io(s,tx); });
            }
            drop(rt);
            let (mut reopened, _) = boot(&disk);
            let ids = reopened.queue_rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>();
            let (elsewhere, here): (Vec<&str>, Vec<&str>) = ids.into_iter().partition(|id| *id == "other");
            // Each conversation shows its own rows, in its own order.
            assert_eq!((here, elsewhere), (if confirmed { vec![] } else { vec!["one","two"] }, vec!["other"]),
                "first={first}, confirmed={confirmed}: only confirmed originals are consumed");
            assert!(reopened.queue_rows.iter().all(|row|
                row.held.as_deref() == Some(composer::queue::QUEUE_UNCERTAIN_NOTE)));
            drain_queue_after_turn(&mut reopened,&mut Tx::default());
            assert!(reopened.flight.is_none() && !reopened.queue_io.writing(), "no uncertain row is retried");
        }
    }

    #[test]
    fn job201_quit_flushes_the_last_deferred_queue_write_before_returning() {
        // Electron index.ts:11535 flushes before missionService.dispose().
        // Isolate on_quit's process-wide teardown from unrelated tests.
        if std::env::var_os("LOCUST_JOB201_QUEUE_QUIT_CHILD").is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","composer_wiring::queue_io::job201_recovery_tests::job201_quit_flushes_the_last_deferred_queue_write_before_returning","--nocapture"])
                .env("LOCUST_JOB201_QUEUE_QUIT_CHILD","1").output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}",String::from_utf8_lossy(&output.stderr));
            return;
        }
        let disk = Disk::new(serde_json::json!([]));
        let (mut s, ready) = boot(&disk);
        assert!(add(&mut s,"First words.".into(),vec![]));
        assert!(add(&mut s,"Second words.".into(),vec![]));
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        // Only the first has been committed; not a UI poll to issue the second.
        assert_eq!(disk.rows().len(),1);
        assert_eq!(s.queue_io.deferred.len(),1);
        crate::on_quit(&mut s, &mut Tx::default());
        assert_eq!(disk.rows().iter().map(|r|r.text.as_str()).collect::<Vec<_>>(),["First words.","Second words."]);
    }
}

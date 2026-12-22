//! Disk acknowledgments for a live window's queued drafts (Electron conversationQueue.ts:7–63).

use super::*;

type Rows = Vec<composer::QueuedRow>;
#[cfg(test)]
type ReadHook = std::sync::Arc<dyn Fn(&store::Store) -> Result<Rows, String> + Send + Sync>;
#[cfg(test)]
type WriteHook = std::sync::Arc<dyn Fn(&store::Store, &[composer::QueuedRow]) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
type DispatchHook = std::sync::Arc<dyn Fn(&str, &str) -> String + Send + Sync>;

enum Answer {
    Read(Result<Rows, String>),
    Written(Rows, Result<(), String>),
}

#[derive(Default)]
pub(crate) struct QueueIo {
    answer: Latest<Answer>,
    managed: bool,
    readable: Option<bool>,
    writing: Option<Intent>,
    deferred: std::collections::VecDeque<Intent>,
    #[cfg(test)]
    read_hook: Option<ReadHook>,
    #[cfg(test)]
    write_hook: Option<WriteHook>,
    #[cfg(test)]
    dispatch_hook: Option<DispatchHook>,
}

impl QueueIo {
    pub(crate) fn set_waker(&self, wake: Waker) { self.answer.set_waker(wake); }
    pub(crate) fn managed(&self) -> bool { self.managed }
    pub(crate) fn writing(&self) -> bool { self.writing.is_some() }
    pub(crate) fn reading(&self) -> bool { self.managed && self.readable.is_none() }
    pub(crate) fn blocked(&self) -> bool {
        self.managed && (self.readable != Some(true) || self.writing())
    }
}

#[derive(PartialEq)]
struct DraftAtPress {
    key: Option<String>,
    page_visit: u64,
    text: String,
    attachments: Vec<String>,
    route: Option<RouteAtPress>,
    workspace: Option<String>,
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
            attachments: s.attached.clone(), route, workspace: s.home.folder_path.clone() }
    }
    fn matches(&self, s: &State) -> bool { *self == Self::capture(s) }
}

enum Intent {
    Rekey { from: String, to: String },
    Add {
        row: composer::QueuedRow,
        draft: Option<(DraftAtPress, String, bool, bool)>,
    },
    Remove {
        row: composer::QueuedRow,
        edit: bool,
        draft: DraftAtPress,
    },
    Send {
        row: composer::QueuedRow,
        originals: Rows,
        draft: DraftAtPress,
    },
}

pub(super) fn begin(s: &mut State, store: store::Store) {
    s.queue_io.managed = true;
    s.queue_io.readable = None;
    #[cfg(test)]
    let hook = s.queue_io.read_hook.clone();
    s.queue_io.answer.request(store, move |store| {
        #[cfg(test)]
        if let Some(read) = hook { return Answer::Read(read(&store)); }
        Answer::Read(composer::read_queue(&store))
    });
}

fn row(s: &State, text: String, attachments: Vec<String>) -> Option<composer::QueuedRow> {
    let (key, wait_for) = queue_route(s);
    Some(composer::QueuedRow {
        id: composer::new_queue_id(), key: key?, wait_for, text, origin: composer::Origin::Person,
        attachments, issue: None, restored: false, held: None, retry_at: None, tries: None,
    })
}

fn defer(s: &mut State, intent: Intent) -> bool {
    if s.queue_io.readable == Some(false) { return false; }
    s.queue_io.deferred.push_back(intent);
    start_edit(s);
    true
}

/// A start receipt may beat the disk answer for a queued message. Put its address
/// change behind those edits so their old write cannot put the message back on pending.
pub(super) fn rekey(s: &mut State, from: &str, to: &str) {
    let prior_edit = s.queue_io.writing.is_some() || !s.queue_io.deferred.is_empty();
    if prior_edit || s.queue_io.reading() || s.queue_rows.iter().any(|row| row.key == from) {
        defer(s, Intent::Rekey { from: from.to_owned(), to: to.to_owned() });
    }
}

/// Toolbar-originated additions (such as Compact) leave the draft alone.
pub(super) fn add(s: &mut State, text: String, attachments: Vec<String>) -> bool {
    if !crate::send_away::claim_queue(s) { return false; }
    let Some(row) = row(s, text, attachments) else { return false; };
    defer(s, Intent::Add { row, draft: None })
}

pub(super) fn enqueue(s: &mut State, text: String, attachments: Vec<String>, typed: String, running: bool, send_now: bool) {
    if !crate::send_away::claim_queue(s) { return; }
    let Some(mut row) = row(s, text, attachments) else { return; };
    row.issue = crate::issue_list::staged_for(s, &typed).map(|issue| issue.to_json());
    let draft = DraftAtPress::capture(s);
    let repeats = s.queue_io.deferred.iter().chain(s.queue_io.writing.iter()).any(|intent|
        matches!(intent, Intent::Add { draft: Some((old, ..)), .. } if old == &draft));
    if !repeats {
        defer(s, Intent::Add { row, draft: Some((draft, typed, running, send_now)) });
    }
}

pub(super) fn remove(s: &mut State, row: composer::QueuedRow, edit: bool) -> bool {
    let draft = DraftAtPress::capture(s);
    defer(s, Intent::Remove { row, edit, draft })
}

/// An edit waiting for an earlier I/O operation is evaluated against the last
/// durably acknowledged list rather than the earlier display.
fn start_edit(s: &mut State) {
    if s.queue_io.blocked() || s.queue_in_flight.is_some() { return; }
    while let Some(mut intent) = s.queue_io.deferred.pop_front() {
        let rows = match &mut intent {
            Intent::Rekey { from, to } => {
                if !s.queue_rows.iter().any(|row| row.key == *from) { continue; }
                composer::queue::requeued_rows(&s.queue_rows, from, to)
            }
            Intent::Add { row, .. } => {
                let mut rows = s.queue_rows.clone();
                rows.push(row.clone());
                rows
            }
            Intent::Remove { row, .. } => {
                let own = composer::queued_in(&s.queue_rows, Some(&row.key));
                if !own.first().is_some_and(|front| front.id == row.id) { continue; }
                row.text = own.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n\n");
                row.attachments = own.iter().flat_map(|r| r.attachments.iter().cloned()).collect();
                composer::without_queue_of(&s.queue_rows, Some(&row.key))
            }
            Intent::Send { .. } => unreachable!("Send never queues behind a pending acknowledgment"),
        };
        write(s, rows, intent);
        return;
    }
}

fn write(s: &mut State, rows: Rows, intent: Intent) {
    let Some(store) = s.data.clone() else { return; };
    s.queue_io.writing = Some(intent);
    #[cfg(test)]
    let hook = s.queue_io.write_hook.clone();
    s.queue_io.answer.request((store, rows), move |(store, rows)| {
        #[cfg(test)]
        if let Some(write) = hook { let reply = write(&store, &rows); return Answer::Written(rows, reply); }
        let reply = composer::write_queue(&store, &rows).map(|_| ());
        Answer::Written(rows, reply)
    });
}

pub(super) fn send_row(s: &mut State, key: String, mut row: composer::QueuedRow, rest: Rows, forced: bool) {
    let original = s.draft.text.clone();
    s.draft.replace_text(&composer::with_attachments(&row.text, &row.attachments));
    let can = can_send(s) && s.compare.composer_mode == compare_view::CompareComposerMode::Direct
        && !crate::folder_confirmation::hold_send(s);
    s.draft.replace_text(&original);
    if !can { return; }
    let mut remaining = s.queue_rows.len() - rest.len();
    let originals = s.queue_rows.iter().filter(|r| {
        if r.key == key && remaining > 0 { remaining -= 1; true } else { false }
    }).cloned().collect();
    s.queue_send_now = None;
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
        Some(Answer::Written(rows, result)) => {
            if let Some(intent) = s.queue_io.writing.take() {
                match result {
                    Ok(()) => {
                        s.queue_rows = rows;
                        s.queue_error = None;
                        acknowledged(s, tx, intent);
                    }
                    Err(message) => {
                        s.queue_error = Some(format!("This queue change was not saved. Your queued messages are still here; try again. ({message})"));
                        if let Intent::Rekey { from, to } = &intent {
                            for row in s.queue_rows.iter_mut().filter(|row| row.key == *from) {
                                row.key.clone_from(to);
                                row.restored = true;
                            }
                            if s.queue_send_now.as_ref() == Some(to) { s.queue_send_now = None; }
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
        None => false,
    };
    start_edit(s);
    changed
}

fn acknowledged(s: &mut State, tx: &mut Tx, intent: Intent) {
    match intent {
        Intent::Add { draft: Some((draft, typed, running, send_now)), .. } if draft.matches(s) => {
            crate::tag_send::send_tags(s, &composer::with_attachments(&typed, &s.attached));
            crate::page_points_ui::sent(s);
            s.draft.clear();
            s.attached.clear();
            s.tagged.clear();
            s.off_the_queue = false;
            // A checkbox or button held across persistence must not stop a different live turn.
            if running && queue_on_screen_running(s) && send_now {
                s.queue_send_now = queue_key_now(s);
                stop(s);
            } else if running && queue_on_screen_running(s) {
                steer_queued_now(s);
            }
        }
        Intent::Remove { row, edit, draft } if draft.matches(s) => {
            if edit {
                s.draft.replace_text(row.text);
                s.attached = row.attachments;
            }
            s.off_the_queue = edit;
        }
        Intent::Send { row, originals, draft } => {
            s.queue_originals = originals;
            if !draft.matches(s) || queue_key_now(s).as_deref() != Some(row.key.as_str()) || turn_running(s) {
                keep_unacknowledged_queue_row(s, row);
                return;
            }
            let draft = s.draft.text.clone();
            s.draft.replace_text(&composer::with_attachments(&row.text, &row.attachments));
            s.queue_in_flight = Some(row);
            dispatch(s, tx);
            if s.flight.is_none() && let Some(row) = s.queue_in_flight.take() {
                keep_unacknowledged_queue_row(s, row);
            }
            s.draft.replace_text(&draft);
        }
        _ => {}
    }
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

//! A host send receipt belongs to the draft that dispatched it, not the pane that happens to be visible.

use super::*;

#[derive(Clone)]
pub(super) struct Origin {
    pub(super) draft_key: String,
    pub(super) queue_key: Option<String>,
    pub(super) words: String,
    // A queue or a card may send a different message without owning the box's chips.
    pub(super) files: Option<Vec<String>>,
    pub(super) carried: Carried,
}

/// What a press took from beside the words, so that a refusal gives it all back. Electron clears these only once the
/// start is accepted.
#[derive(Clone, Default)]
pub(super) struct Carried {
    pub(super) notes: Vec<locust_core::diff_notes::DiffNote>,
    /// Whose notes they are, which is not always the box they were sent from.
    pub(super) notes_of: Option<String>,
    pub(super) points: Vec<page_points_ui::Part>,
    /// The page the model was picked on (None: the conversation), the teammate it was picked for, and the pick.
    pub(super) pick: Option<(Option<pages::Page>, String, TurnPick)>,
    pub(super) left_out: Vec<String>,
    /// The reference ids this start was given.
    pub(super) references: Vec<String>,
    /// Cloud was on for Codex, which a send turns off.
    pub(super) codex_cloud: bool,
}

/// One press of Send. Electron gives each its own key (App.tsx:5771 `pending:N`) and its run remembers its own mode.
#[derive(Default)]
pub(super) struct Start {
    attempt: u64,
    phase_id: Option<String>,
    // App.tsx:5831 keeps the press's time with this starting run.
    started_at: Option<String>,
    shown_phase: Option<String>,
    mode: Option<String>,
    cloud: Option<crate::cloud_window::Admission>,
    named_project: Option<crate::named_project_send::Move>,
    /// The conversation and the turn the host named for it, once it is accepted on screen.
    named: Option<(String, String)>,
    /// The row it was pressed on keeps its words.
    words_stay: bool,
}

/// Whether a send that left the screen was for this teammate and is still starting.
pub(super) fn starting_for(s: &State, teammate: &str) -> bool {
    s.detached_sends.iter().any(|send| send.flight.as_ref().is_some_and(|flight| flight.teammate_id == teammate))
}

pub(super) struct Detached {
    origin: Origin,
    start: Start,
    /// What was on screen for it, so its row can put it back.
    flight: Option<Flight>,
    window_send_id: Option<String>,
    stop_when_named: Option<String>,
    pub(super) request: Latest<Result<Started, String>>,
    queued: Option<composer::QueuedRow>,
    originals: Vec<composer::QueuedRow>,
    scout: Option<(String, String, Option<String>)>,
    from_card: bool,
}

impl Detached {
    /// Its sidebar row while it has no id: the key and what was sent. The start on screen keeps the teammate's plain
    /// `pending:<teammate>`, so one left behind adds its attempt.
    pub(super) fn row(&self) -> Option<(String, &Flight)> {
        let flight = self.flight.as_ref().filter(|flight| flight.conversation_id.is_none())?;
        Some((format!("pending:{}:{}", flight.teammate_id, self.start.attempt), flight))
    }

    pub(super) fn attempt(&self) -> u64 { self.start.attempt }

    #[cfg(test)]
    pub(super) fn phase_id_for_test(&self) -> Option<&str> { self.start.phase_id.as_deref() }

    /// The mark its record carries, while the record and the starting row would be the same conversation twice.
    pub(super) fn awaiting_send_id(&self) -> Option<&str> {
        self.row()?;
        self.window_send_id.as_deref()
    }
}

/// The admitted first turn stands in until the asynchronous list reads its real row
/// (App.tsx:6106–6111,8263–8283). It never lends its owner or title to an unrelated row.
pub(super) struct AdmittedRow {
    pub(super) conversation: String,
    pub(super) turn: String,
    pub(super) flight: Flight,
    pub(super) attempt: u64,
}

impl AdmittedRow {
    pub(super) fn listed_in(&self, rows: &[ConversationRow]) -> bool {
        rows.iter().any(|row| row.id == self.conversation || row.id == self.turn)
    }
}

/// Where the start on screen sits among the ones left behind. A running turn that is no start of ours goes first.
pub(super) fn attempt_on_screen(s: &State) -> u64 {
    if s.send_origin.is_some() { s.send_start.attempt } else { u64::MAX }
}

pub(super) fn pending_here(s: &State) -> bool {
    let key = conversation_draft_key(s);
    s.detached_sends.iter().any(|send| key.as_deref() == Some(send.origin.draft_key.as_str()))
}

/// App.tsx:5759: an independent first send never waits behind the unnamed start it left.
pub(super) fn blocks_send(s: &State) -> bool {
    pending_here(s) && composer_target(s).is_none_or(|target| target.conversation_id().is_some())
}

/// The origin still identifies the draft to restore after a refusal. NEXT belongs to a
/// different address: the one specific send (App.tsx:5759,6136–6140,7378–7390).
pub(super) fn begin(s: &mut State, mut origin: Origin) {
    s.first_send_refusals.remove(&origin.draft_key);
    if origin.draft_key.starts_with("pending:") {
        let pending = composer::queue_store::starting_key(&origin.draft_key);
        if let Some(from) = &origin.queue_key {
            queue_accepted(s, from, &pending);
        }
        origin.queue_key = Some(pending);
    }
    s.send_origin = Some(origin);
    s.send_starts += 1;
    s.send_start = Start {
        attempt: s.send_starts,
        phase_id: Some(format!("window_{}_{}", std::process::id(), locust_core::invariants::unique_nanos())),
        started_at: Some(s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis)
            .unwrap_or_else(chrono::Utc::now).to_rfc3339()),
        shown_phase: None,
        mode: s.composer_mode.clone(),
        cloud: None,
        named_project: None,
        named: None,
        words_stay: false,
    };
}

/// The send that just began came from a row that still shows its words (Send again, Run it again, Accept edits). Refused,
/// they stay there: the box holds the person's next message, not this one.
pub(super) fn words_stay_where_pressed(s: &mut State) { s.send_start.words_stay = true; }

pub(super) fn starts(s: &State) -> u64 { s.send_starts }

pub(super) fn words_stayed(s: &State) -> bool { s.send_start.words_stay }

pub(super) fn ordinary_start(s: &State) -> bool {
    s.send_start.cloud.is_none() && s.send_start.named_project.is_none()
}

pub(super) fn set_named_project(s:&mut State, moved:Option<crate::named_project_send::Move>){
    s.send_start.named_project=moved;
}
pub(super) fn named_project_admitted(s:&mut State){
    if let Some(moved)=s.send_start.named_project.take(){crate::named_project_send::land_move(s,&moved,None);}
}
pub(super) fn named_project_refused(s:&mut State, origin:&Origin,error:&str){
    if let Some(moved)=s.send_start.named_project.take(){
        crate::named_project_send::land_move(s,&moved,Some(error));
        if unconfirmed(error){crate::named_project_send::hold_unknown(s,moved,origin);}
    }
}
/// Cloud admission uses the same exact start that moves between windows.
pub(super) fn set_cloud(s: &mut State, mut cloud: Option<crate::cloud_window::Admission>) {
    if cloud.is_some() && let Some(origin) = &mut s.send_origin
        && !origin.draft_key.starts_with("pending:") {
        // The existing conversation may already have rows waiting on a
        // different turn. Do not relabel them as this new cloud start.
        origin.queue_key = Some(composer::queue_store::starting_key(&origin.draft_key));
    }
    if let Some(cloud) = &mut cloud { cloud.set_marker(s.send_start.phase_id.clone()); }
    s.send_start.cloud = cloud;
}

pub(super) fn tracks_cloud_receipts(s: &State) -> bool {
    s.send_start.cloud.is_some() || s.detached_sends.iter().any(|send| send.start.cloud.is_some())
}

pub(super) fn observe_cloud_markers(s: &mut State, markers: &[String]) {
    if let Some(cloud) = &mut s.send_start.cloud { cloud.observe_markers(markers); }
    for send in &mut s.detached_sends {
        if let Some(cloud) = &mut send.start.cloud { cloud.observe_markers(markers); }
    }
}

fn cloud_refused(s: &mut State, cloud: &crate::cloud_window::Admission, origin: &Origin, error: &str) {
    crate::cloud_window::refused(s, cloud, &origin.draft_key, composer::BoxDraft {
        words: origin.words.clone(), files: origin.files.clone().unwrap_or_default(), why: None,
    }, error);
}

pub(super) fn cloud_refused_on_screen(s: &mut State, origin: &Origin, error: &str) {
    if let Some(cloud) = s.send_start.cloud.take() {
        cloud_refused(s, &cloud, origin, error);
    }
}

pub(super) fn cloud_admitted_on_screen(s: &mut State, origin: &Origin, started: &Started) {
    if let Some(cloud) = s.send_start.cloud.take() {
        crate::cloud_window::admitted(s, &origin.draft_key, &cloud, &started.conversation_id, started.turn.as_deref());
    }
}

/// The identity moves with the exact start when its row leaves the screen.
pub(super) fn phase_id(s: &State) -> Option<&str> {
    if s.send_origin.is_some() {
        return s.send_start.phase_id.as_deref();
    }
    // The acknowledged turn owns the same phase until the runtime speaks.
    // A pane reopened from Recent uses the mission name directly instead.
    let (conversation, mission) = s.send_start.named.as_ref()?;
    let flight = s.flight.as_ref()?;
    (flight.conversation_id.as_ref() == Some(conversation)).then_some(mission.as_str())
}

/// The press's time follows its start while unnamed and after admission. A different flight
/// has no right to a previous send's time.
pub(super) fn started_at(s: &State) -> Option<&str> {
    phase_id(s)?;
    s.send_start.started_at.as_deref()
}

/// A cache-only read for the open starting thread (including a named turn
/// reopened from Recent). A data wake that changes just this word must still
/// invalidate the mounted view, not merely animate its previous glyphs.
pub(super) fn visible_phase(s: &State) -> Option<String> {
    if let Some(id) = phase_id(s) { return shown_start_label(s, id); }
    let pane = s.ledger.as_ref()?;
    if pane.snapshot.live.as_ref()?.register != "starting" { return None; }
    shown_start_label(s, &pane.snapshot.tip)
}

pub(super) fn shown_start_label(s: &State, id: &str) -> Option<String> {
    crate::drawn_engine_presentation(s)?.start_label(id).map(str::to_owned)
}

/// While this exact cloud admission has no receipt, queue only behind its
/// private start address, not the conversation's previous (possibly local) tip.
pub(super) fn cloud_queue_waiting(s: &State) -> Option<(&str, Option<locust_core::cloud_turns::CloudAgent>)> {
    if !s.cloud_computer.switch { return None; }
    let key = conversation_draft_key(s)?;
    if let Some(origin) = &s.send_origin
        && origin.draft_key == key
        && let Some(cloud) = &s.send_start.cloud {
        return Some((origin.queue_key.as_deref()?, cloud.agent()));
    }
    // A fresh draft can share its old origin's name, but an existing
    // conversation has a stable distinct address across page changes.
    if key.starts_with("pending:") { return None; }
    s.detached_sends.iter().find_map(|send| {
        if send.origin.draft_key != key { return None; }
        Some((send.origin.queue_key.as_deref()?, send.start.cloud.as_ref()?.agent()))
    })
}

pub(super) fn starting_queue_key(s: &State) -> Option<&str> {
    if let Some((key, _)) = cloud_queue_waiting(s) { return Some(key); }
    if !on_starting_row(s) { return None; }
    s.send_origin.as_ref()?.queue_key.as_deref()
}

/// A refused first send has no row left to edit its queued words. Preserve Native's
/// existing held/editable queue at the origin rather than orphaning its new address.
pub(super) fn queue_refused(s: &mut State, origin: &Origin, unconfirmed: bool) {
    if let Some(from) = &origin.queue_key && *from != origin.draft_key {
        if s.queue_send_now.as_ref().is_some_and(|(key,_)|key==from) { s.queue_send_now = None; }
        move_queue(s, from, &origin.draft_key, unconfirmed, None);
    }
}

/// Whether the start on screen owns a queue address (as distinct from its draft's key).
pub(super) fn owns_queue(s: &State) -> bool {
    s.send_origin.as_ref().is_none_or(|origin| origin.queue_key.is_some())
}

/// A start the person left, still with the host, owns what waits under `key`.
pub(super) fn holds_queue(s: &State, key: &str) -> bool {
    s.detached_sends.iter().any(|send| send.origin.queue_key.as_deref() == Some(key))
}

/// A legacy flight without a queue address must not take a different send's queue.
pub(super) fn claim_queue(s: &mut State) -> bool {
    if owns_queue(s) { return true; }
    let Some(key) = s.send_origin.as_ref().map(|origin| origin.draft_key.clone()) else { return true };
    if s.queue_io.blocked() || s.queue_rows.iter().any(|row| row.key == key) {
        s.composer_note = Some("Not queued: a message is still waiting for another new conversation here. Your words are in the box.".into());
        return false;
    }
    for other in &mut s.detached_sends {
        if other.origin.draft_key == key { other.origin.queue_key = None; }
    }
    if let Some(origin) = &mut s.send_origin { origin.queue_key = Some(key); }
    true
}

/// The box is on the row of a send still starting from `key`. Electron gives that row its own key (`pending:N`);
/// here it shares the new conversation's, so the attached send says which of the two is on screen.
fn on_a_starting_row(s: &State, key: &str) -> bool {
    s.send_origin.as_ref().is_some_and(|origin| origin.draft_key == key)
}

/// A new conversation that has no id yet is on screen.
pub(super) fn on_starting_row(s: &State) -> bool {
    pages::is(s, pages::Page::Conversation)
        && s.flight.as_ref().is_some_and(|flight| flight.conversation_id.is_none())
        && conversation_draft_key(s).is_some_and(|key| on_a_starting_row(s, &key))
}

/// boxDrafts.ts:109–140: back on the new conversation, an earlier refused start goes before what the box holds,
/// with its files and its reason, once.
pub(super) fn deliver_held(s: &mut State) -> bool {
    if !s.drafts.holds_any() { return false; }
    let Some(key) = conversation_draft_key(s) else { return false };
    if on_a_starting_row(s, &key) { return false; }
    let Some(held) = s.drafts.take_held(&key) else { return false };
    let text = composer::Drafts::restored_text(&held.words, &s.draft.text);
    s.draft.replace_text(text);
    composer::drafts::add_unique_files(&mut s.attached, held.files);
    if held.why.is_some() { s.draft_return_note = held.why; }
    true
}

pub(super) fn detach(s: &mut State) -> bool {
    let Some(origin) = s.send_origin.take() else { return false };
    // Latest may already have an answer (not pending) that has not yet been polled.
    // Move that slot intact instead of cancelling or superseding its request.
    let fresh = s.send_waker.clone().map(Latest::new).unwrap_or_default().own_workers();
    let words_stay = words_stayed(s);
    s.detached_sends.push(Detached {
        origin,
        start: std::mem::take(&mut s.send_start),
        flight: s.flight.take(),
        window_send_id: s.window_send_id.take(),
        stop_when_named: s.stop_when_named.take(),
        request: std::mem::replace(&mut s.sending, fresh),
        queued: s.queue_in_flight.take(),
        originals: std::mem::take(&mut s.queue_originals),
        scout: s.scout.in_flight_comment_card.take(),
        from_card: s.decision_press.take().is_some() || words_stay,
    });
    true
}

/// App.tsx:7614–7647 `openMission` for a run still starting ("listed under its pending key"): its sidebar row puts it
/// back on screen as it was left. False when `row` is no start's. The box stays the new conversation's however often
/// this happens (boxDrafts.ts:128 "a row opened again from the list replaces nothing"): the start keeps its origin.
pub(super) fn open_row(s: &mut State, row: &str, tx: &mut Tx) -> bool {
    if let Some(admitted) = s.send_admitted_rows.iter().find(|admitted| {
        admitted.conversation == row && !admitted.listed_in(&s.recent)
    }) {
        let Some(header) = admitted.flight.header.clone() else { return false; };
        let words = admitted.flight.message.clone().unwrap_or_default();
        let previous = conversation_draft_key(s);
        if s.ledger_available || s.engine == Some(Kind::Native) {
            pages::show_without_draft(s, pages::Page::Conversation);
            crate::detach_keeping_reader(s);
            s.own_turn = None;
            s.picks.remove(LEDGER_TARGET);
            s.model_menu = None;
            s.composer_mode = None;
            s.mode_menu = false;
            s.selected = s.teammates.iter().position(|mate| mate.id == header.id).unwrap_or(usize::MAX);
            begin_ledger(s, row.to_owned(), words, header, None, tx);
            switch_recent_draft(s, previous);
        } else {
            open_recent(s, ConversationRow {
                id: row.to_owned(), teammate: header.name, title: words,
                started_by: "the person".into(), state: "running".into(), updated: String::new(),
            }, tx);
        }
        return true;
    }
    let on_screen = s.flight.as_ref().filter(|flight| s.send_origin.is_some() && flight.conversation_id.is_none())
        .map(|flight| format!("pending:{}", flight.teammate_id));
    if on_screen.as_deref() == Some(row) {
        // Settings and the other covering pages leave it attached.
        if !pages::is(s, pages::Page::Conversation) { pages::show(s, pages::Page::Conversation); }
        return true;
    }
    let found = s.detached_sends.iter().enumerate()
        .find_map(|(at, send)| send.row().filter(|(id, _)| id == row).map(|(_, flight)| (at, flight.teammate_id.clone())));
    let Some((at, teammate)) = found else { return false };
    // One started on Home is nobody's: it picks nobody.
    let index = s.teammates.iter().position(|mate| mate.id == teammate).or((teammate == LEDGER_TARGET).then_some(usize::MAX));
    let Some(index) = index else {
        s.status = "That teammate is no longer in the team.".into();
        s.status_tone = StatusTone::Muted;
        return true;
    };
    // Off the list before what is on screen joins it.
    let send = s.detached_sends.remove(at);
    let previous = conversation_draft_key(s);
    tx.settle();
    leave_ledger(s);
    pages::show_without_draft(s, pages::Page::Conversation);
    // A queue press still being saved belongs to the start it was made on, not the origin draft.
    s.page_visit = s.page_visit.wrapping_add(1);
    // A start on screen is left like any other conversation, and gets a row of its own.
    crate::detach(s);
    s.own_turn = None;
    s.picks.remove(&teammate);
    s.model_menu = None;
    s.mode_menu = false;
    s.at_dismissed = None;
    s.selected = index;
    s.conversations.insert(teammate.clone(), Conversation::default());

    s.composer_mode = send.start.mode.clone();
    s.send_origin = Some(send.origin);
    s.send_start = send.start;
    s.flight = send.flight;
    // The same slot, answered or not: the next poll reads it as the start on screen.
    s.sending = send.request;
    s.window_send_id = send.window_send_id;
    if send.queued.is_some() {
        s.queue_in_flight = send.queued;
        s.queue_originals = send.originals;
    }
    s.scout.in_flight_comment_card = send.scout;
    s.stop_when_named = send.stop_when_named;
    set_status(s, &teammate, "Sending…", StatusTone::Muted);
    if s.stop_when_named.is_some() { s.status = "Stopping…".into(); }
    switch_recent_draft(s, previous);
    tx.scroll_to_bottom("messages");
    true
}

/// A transport failure is not the host saying that nothing started. The record can still arrive.
pub(super) fn unconfirmed(error: &str) -> bool {
    error.starts_with("Locust's engine did not answer:")
        || error.starts_with("The request could not reach Locust's engine:")
        || error == "Locust's engine gave an answer that could not be read."
        || error == "The engine's message has no conversationId."
        || error == "Locust answered with something that isn't JSON."
        || error == engine::DOWN
}

pub(super) fn unconfirmed_note(error: &str) -> String {
    format!("Send not confirmed. Check the conversation before sending again. {error}")
}

pub(super) fn poll(s: &mut State) -> bool {
    // The full data pass already captured its generation. A standalone
    // mounted poll (including the local owner) must read its new answer too.
    let _ = crate::read_engine_presentation(s);
    let before_admitted = s.send_admitted_rows.len();
    s.send_admitted_rows.retain(|row| !row.listed_in(&s.recent));
    let phase = visible_phase(s);
    let phase_changed = s.send_start.shown_phase != phase;
    s.send_start.shown_phase = phase;
    let mut changed = before_admitted != s.send_admitted_rows.len() || phase_changed;
    let mut old = std::mem::take(&mut s.detached_sends);
    let before = old.len();
    old.retain_mut(|send| {
        // Check pending first. The answer could land between two queries; reading in reverse would drop it.
        if send.request.is_pending() { return true; }
        let Some(result) = send.request.take() else { return false };
        changed = true;
        match result {
            Ok(started) => {
                if let Some(moved)=send.start.named_project.take(){crate::named_project_send::land_move(s,&moved,None);}
                let cloud_mission = send.start.cloud.is_some().then(|| started.turn.as_deref()).flatten();
                if let Some(cloud) = send.start.cloud.take() {
                    crate::cloud_window::admitted(s, &send.origin.draft_key, &cloud, &started.conversation_id, started.turn.as_deref());
                }
                if send.queued.is_some() {
                    s.queue_io.admitted(send.start.attempt, &send.originals);
                }
                issue_list::reload_on_receipt(s);
                let first_turn = send.flight.as_ref().is_some_and(|flight| flight.conversation_id.is_none());
                if first_turn { reference_chips::sent(s, &send.origin.draft_key, &send.origin.carried.references); }
                if let Some(flight) = send.flight.take().filter(|flight| flight.conversation_id.is_none()) {
                    let admitted = AdmittedRow { conversation: started.conversation_id.clone(),
                        turn: turn_of(&started), flight, attempt: send.start.attempt };
                    if !admitted.listed_in(&s.recent) { s.send_admitted_rows.push(admitted); }
                }
                if let Some((card, teammate, _)) = send.scout.take() {
                    scout_cards::sent_comment(s, card, turn_of(&started), teammate);
                }
                if let Some(key) = &send.origin.queue_key {
                    move_queue(s, key, &started.conversation_id, false, cloud_mission);
                }
                if send.stop_when_named.take().is_some() {
                    stop_away(s, &started, first_turn);
                }
                // Only the list receives a late success. The attached branch in main owns the visible pane.
                refresh_recent(s);
            }
            Err(error) => {
                thread_view::forget_run_folders();
                let unconfirmed = unconfirmed(&error);
                let named_project=send.start.named_project.take();
                // A cloud send and one into a named project keep their own.
                let kept_elsewhere = named_project.is_some() || send.start.cloud.is_some() || send.from_card;
                if let Some(moved)=named_project {
                    crate::named_project_send::land_move(s,&moved,Some(&error));
                    if unconfirmed {crate::named_project_send::hold_unknown(s,moved,&send.origin);}
                }
                let held = send.queued.take().is_some_and(|row| {
                    let originals = std::mem::take(&mut send.originals);
                    if unconfirmed {
                        composer_wiring::keep_unacknowledged(s, row, originals);
                        true
                    } else {
                        composer_wiring::requeue_detached(s, row, originals, &error)
                    }
                });
                queue_refused(s, &send.origin, unconfirmed);
                let key = &send.origin.draft_key;
                if unconfirmed {
                    // A follow-up has no mark for the sidebar; its record still carries the press's own id.
                    let mark = send.window_send_id.take().or_else(|| send.start.phase_id.clone());
                    remember_unconfirmed_stop(s, mark, send.stop_when_named.take().is_some());
                    refresh_recent(s);
                    s.send_refusals.insert(key.clone(), unconfirmed_note(&error));
                    if !held && !kept_elsewhere { hold_unanswered(s, &send.origin); }
                } else if !held && !send.from_card {
                    return_draft(s, &send.origin, &error);
                    if send.flight.as_ref().is_some_and(|flight| flight.conversation_id.is_none())
                        && !kept_elsewhere
                    {
                        remember_first_refusal(s, &send.origin, send.start.attempt);
                    }
                } else {
                    s.send_refusals.insert(key.clone(), error.clone());
                }
                if let Some(cloud) = send.start.cloud.take() {
                    cloud_refused(s, &cloud, &send.origin, &error);
                }
            }
        }
        false
    });
    changed |= before != old.len();
    s.detached_sends = old;
    changed |= poll_stops(s);
    changed
}

/// App.tsx:6335–6341 and 6112–6127: the intent is held until that exact
/// start can be named. Native can recover a lost first-start reply using the
/// same locally generated mark it uses to coalesce the provisional sidebar row.
pub(super) fn remember_unconfirmed_stop(s: &mut State, mark: Option<String>, pressed: bool) {
    if pressed && let Some(mark) = mark {
        s.unconfirmed_stops.insert(mark);
    }
}

pub(super) fn reconcile_unconfirmed_stops(s: &mut State) -> bool {
    if s.unconfirmed_stops.is_empty() || s.engine != Some(Kind::Native) { return false; }
    let mut matched = Vec::new();
    for mark in &s.unconfirmed_stops {
        let mut runs = s.ledger_summaries.values().filter(|run| run.window_send_id.as_ref() == Some(mark));
        if let Some(run) = runs.next() && runs.next().is_none() && !run.mission_id.is_empty()
            && (run.running || run.run_end.is_some())
        {
            matched.push((mark.clone(), run.mission_id.clone(), run.running));
        }
    }
    let changed = !matched.is_empty();
    for (mark, mission, running) in matched {
        s.unconfirmed_stops.remove(&mark);
        if running {
            stop_away(s, &Started { conversation_id: mission.clone(), turn: Some(mission), mode: String::new() }, false);
        }
    }
    changed
}

/// A Stop sent for a turn whose start the person had left, kept with that turn until it is over: Electron keeps the
/// phase and the error on the run (App.tsx:6140-6151). `State::stopping` is the Stop of the conversation on screen,
/// which draws it, and a second request there would drop the first. One that failed is kept here too (`stop_failed`).
pub(super) struct AwayStop {
    /// The turn's own id, not its conversation's: a reply has the conversation's other turns before it.
    turn: String,
    // Exact attribution, if the receipt named a mission. Legacy stop
    // addresses may be conversation aliases and confer no attribution.
    marked: Option<String>,
    answer: Latest<Result<String, String>>,
    on_screen_answer: Latest<(String, Result<String, String>)>,
    /// Why it could not be stopped.
    failed: Option<String>,
}

impl AwayStop {
    pub(super) fn unanswered(&self) -> bool { self.answer.is_pending() || self.on_screen_answer.is_pending() }
}

/// The turn a start made. A host that does not say names only the conversation, which is its first turn.
pub(super) fn turn_of(started: &Started) -> String {
    started.turn.clone().unwrap_or_else(|| started.conversation_id.clone())
}

/// The start on screen was accepted: `stop_press_ui::named` may have a Stop for the turn it made.
fn exact_started_turn(started: &Started, first_turn: bool) -> Option<String> {
    // Old hosts name only the conversation. That is the turn's id ONLY
    // when this was the first send, not when it was a follow-up.
    started.turn.clone().or_else(|| first_turn.then(|| started.conversation_id.clone()))
}

pub(super) fn accepted_on_screen(s: &mut State, started: &Started) {
    let first_turn = s.flight.as_ref().is_some_and(|flight| flight.conversation_id.is_none());
    s.send_start.named = exact_started_turn(started, first_turn)
        .map(|turn| (started.conversation_id.clone(), turn));
}

/// The turn the start on screen made in `conversation`.
pub(super) fn turn_on_screen(s: &State, conversation: &str) -> Option<String> {
    s.send_start.named.as_ref().filter(|(at, _)| at == conversation).map(|(_, turn)| turn.clone())
}

/// App.tsx:6139-6162: stopped while it was still starting, so its turn is cancelled as soon as it has a name, whatever
/// is on screen. A start opened again took its press with it (`open_row`), and `stop_press_ui::named` sends that one.
fn stop_away(s: &mut State, started: &Started, first_turn: bool) {
    let native = s.engine == Some(Kind::Native);
    let marked = exact_started_turn(started, first_turn);
    if let Some(turn) = &marked { s.stopped_by_you.insert(turn.clone()); }
    let turn = turn_of(started);
    // Locust's door stops a conversation by its id; this window's engine knows the turn itself.
    let asked = if native { turn.clone() } else { started.conversation_id.clone() };
    let answer = s.send_waker.clone().map(Latest::new).unwrap_or_default().own_workers();
    answer.request(asked, move |id| stop_press_ui::stop_by_id(native, &id));
    s.away_stops.push(AwayStop { turn, marked, answer, on_screen_answer: Latest::default(), failed: None });
}

/// Electron App.tsx:6344–6361 owns cancellation by run, not by the pane that
/// happened to be showing when Stop was pressed. Keep the worker across a
/// conversation switch and leave a fresh slot for the next conversation.
pub(super) fn park_stop(s: &mut State) {
    let Some(turn) = s.stopping_turn.take() else { return };
    let marked = s.stopping_person_turn.take();
    s.stopping_receipt_pending = false;
    let fresh = s.send_waker.clone().map(Latest::new).unwrap_or_default().own_workers();
    let on_screen_answer = std::mem::replace(&mut s.stopping, fresh);
    let acknowledged = s.stop_acknowledged.as_deref().is_some_and(|id| {
        if s.engine == Some(Kind::Native) { id == turn }
        else { s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.as_deref()) == Some(id) }
    });
    let mut failed = None;
    if !on_screen_answer.is_pending() {
        match on_screen_answer.take() {
            Some((_, Err(why))) if why == stop_press_ui::ALREADY_ENDED => {
                if let Some(marked) = &marked { s.stopped_by_you.remove(marked); }
                return;
            },
            Some((_, Err(why))) => failed = Some(why),
            None if !acknowledged => return,
            _ => {}
        }
    }
    if acknowledged { s.stop_acknowledged = None; }
    s.away_stops.retain(|stop| stop.turn != turn);
    s.away_stops.push(AwayStop { turn, marked, answer: Latest::default(), on_screen_answer, failed });
}

/// Reads the answers, and lets go of a turn that is over. Nothing is said here: what is on screen may be another
/// conversation's.
fn poll_stops(s: &mut State) -> bool {
    let mut changed = false;
    let pane = s.ledger.as_ref();
    let person_stops = &mut s.stopped_by_you;
    s.away_stops.retain_mut(|stop| {
        match stop.answer.take().or_else(|| stop.on_screen_answer.take().map(|(_, result)| result)) {
            // App.tsx:6148: a run that ended by itself first gets no words.
            Some(Err(why)) if why == stop_press_ui::ALREADY_ENDED => {
                if let Some(marked) = &stop.marked { person_stops.remove(marked); }
                changed = true;
                return false;
            }
            Some(answer) => {
                changed = true;
                stop.failed = answer.err();
            }
            None => {}
        }
        stop.unanswered() || !pane.is_some_and(|pane| is_over(&stop.turn, pane))
    });
    changed
}

/// Whether `pane` has read that `turn` ended, or that a newer one followed it. A conversation still being read, or
/// last read before the turn began, does not say.
fn is_over(turn: &str, pane: &LedgerPane) -> bool {
    let read = &pane.snapshot;
    if pane.loading { return false; }
    if read.tip == turn { return !read.running && !read.interrupted; }
    read.turn_metas.iter().any(|meta| meta.mission_id == turn)
}

/// Whether the running turn in `pane` has already been asked to stop, or will be as soon as its start is accepted.
/// Composer.tsx:2315-2333: Stop is not offered on it again.
pub(super) fn asked_to_stop(s: &State, pane: &LedgerPane) -> bool {
    s.away_stops.iter().any(|stop| stop.failed.is_none() && stop.turn == pane.snapshot.tip)
        || s.detached_sends.iter().any(|send| {
            send.stop_when_named.is_some()
                && send.flight.as_ref().is_some_and(|flight| {
                    flight.conversation_id.is_some() && flight.conversation_id == pane.conversation.conversation_id
                })
        })
}

/// App.tsx:6144-6151: why the turn on screen could not be stopped, for as long as it is the one running there.
pub(super) fn failed_stop(s: &State) -> Option<&str> {
    let pane = s.ledger.as_ref().filter(|pane| pages::is(s, pages::Page::Conversation) && pane.snapshot.running)?;
    s.away_stops.iter().find(|stop| stop.turn == pane.snapshot.tip)?.failed.as_deref()
}

/// The turn on screen, by its own id, for the Stop about to be sent. None when no record of it is open.
pub(super) fn turn_to_stop(s: &State) -> Option<String> {
    let pane = s.ledger.as_ref()?;
    // Until a reply's own record is read, the tip is still the turn before it.
    if pane.after_tip.is_none() && !pane.snapshot.tip.is_empty() {
        return Some(pane.snapshot.tip.clone());
    }
    let conversation = pane.conversation.conversation_id.as_ref()?;
    turn_on_screen(s, conversation).or_else(|| s.own_turn.as_ref()
        .filter(|own| &own.conversation == conversation).and_then(|own| own.tip.clone()))
}

/// App.tsx:6372-6388: the Stop in `State::stopping` failed, and why is kept with the turn it was pressed on. The
/// window's one status line is written again by the next read of a running turn, and is over whatever is on screen.
pub(super) fn stop_failed(s: &mut State, asked: &str, why: String) {
    let turn = s.stopping_turn.take();
    let marked = s.stopping_person_turn.take();
    // App.tsx:6376: a run that ended by itself first gets no words.
    if why == stop_press_ui::ALREADY_ENDED {
        if let Some(marked) = &marked { s.stopped_by_you.remove(marked); }
        return;
    }
    if let Some(turn) = turn {
        s.away_stops.retain(|stop| stop.turn != turn);
        s.away_stops.push(AwayStop { turn, marked, answer: Latest::default(), on_screen_answer: Latest::default(), failed: Some(why) });
        return;
    }
    // With no record there is no turn to keep it with, and no read to write over it either.
    let here = pages::is(s, pages::Page::Conversation)
        && selected_conversation(s).is_some_and(|(_, shown)| shown.conversation_id.as_deref() == Some(asked));
    if here {
        s.status = why;
        s.status_tone = StatusTone::Red;
    }
}

/// Stop is pressed again on the turn on screen: that press has its own answer.
pub(super) fn stop_pressed_again(s: &mut State) {
    let Some(pane) = &s.ledger else { return };
    s.away_stops.retain(|stop| stop.turn != pane.snapshot.tip);
}

/// A message from the box whose send was never answered. It may be running, so it is never sent again or put back by
/// itself; the box it was written in offers it.
pub(super) struct Unanswered {
    id: u128,
    pub(super) origin: Origin,
}

fn hold_unanswered(s: &mut State, origin: &Origin) {
    // A queued row and a card still have their own words.
    if origin.files.is_none() { return; }
    s.unanswered.push(Unanswered { id: locust_core::invariants::unique_nanos(), origin: origin.clone() });
}

/// The start on screen was never answered.
pub(super) fn hold_unanswered_on_screen(s: &mut State, origin: &Origin) {
    if s.send_start.cloud.is_none() && s.send_start.named_project.is_none() && s.decision_press.is_none() && !words_stayed(s) {
        hold_unanswered(s, origin);
    }
}

pub(super) fn unanswered_here(s: &State) -> Option<(&Origin, u128)> {
    let key = conversation_draft_key(s)?;
    s.unanswered.iter().find(|one| one.origin.draft_key == key).map(|one| (&one.origin, one.id))
}

/// Discard, or the first half of putting it back.
pub(super) fn forget_unanswered(s: &mut State, id: u128) -> Option<Origin> {
    let at = s.unanswered.iter().position(|one| one.id == id)?;
    let origin = s.unanswered.remove(at).origin;
    s.send_refusals.remove(&origin.draft_key);
    Some(origin)
}

pub(super) fn put_back_unanswered(s: &mut State, tx: &mut Tx, id: u128) {
    if unanswered_here(s).is_none_or(|(_, here)| here != id) { return; }
    let Some(origin) = forget_unanswered(s, id) else { return };
    give_back_carried(s, &origin, true);
    let together = composer::Drafts::restored_text(&origin.words, &s.draft.text);
    s.draft.replace_text(together);
    let mut files = origin.files.unwrap_or_default();
    composer::drafts::add_unique_files(&mut files, std::mem::take(&mut s.attached));
    s.attached = files;
    s.draft.focused = true;
    tx.focus_key("composer");
}

pub(super) const RETURNED_ELSEWHERE: &str =
    "Your last message was not sent. It is back in the box of the conversation you wrote it in.";

/// The one-time pick a refused send took: the next press runs on what the person chose, not the teammate's usual.
pub(super) fn give_back_pick(s: &mut State, origin: &Origin, here: bool) {
    let Some((page, teammate, pick)) = origin.carried.pick.clone() else { return };
    let from_home = page.is_some() && teammate == LEDGER_TARGET;
    if let Some(page) = page {
        s.page_picks.entry((page, teammate.clone())).or_insert_with(|| pick.clone());
    }
    // Nobody's box goes back to Home, where the page's own pick is the one read.
    if here && !from_home { s.picks.entry(teammate).or_insert(pick); }
}

fn give_back_carried(s: &mut State, origin: &Origin, here: bool) {
    let carried = origin.carried.clone();
    s.diff_notes.give_back(carried.notes_of, carried.notes);
    page_points_ui::give_back(s, &origin.draft_key, carried.points);
    if here && s.left_out_by_you.is_empty() { s.left_out_by_you = carried.left_out; }
    if here && carried.codex_cloud {
        s.cloud.codex.on = true;
        s.cloud.codex.on_for = crate::composer_wiring::conversation_draft_key(s);
    }
    give_back_pick(s, origin, here);
}

/// Composer.tsx:1323–1340 receives the send's original words and files, not the assembled host prompt.
pub(super) fn return_draft(s: &mut State, origin: &Origin, why: &str) {
    s.refused_notes.insert(why.to_owned());
    // boxDrafts.ts:142–148: a later start's row is not this send's box, even from the same place.
    let later_start = on_a_starting_row(s, &origin.draft_key);
    let here = !later_start && conversation_draft_key(s).as_ref() == Some(&origin.draft_key);
    give_back_carried(s, origin, here);
    if here {
        let text = composer::Drafts::restored_text(&origin.words, &s.draft.text);
        s.draft.replace_text(text);
        // The files cleared on Send, before the ones attached since. Electron drops those (Composer.tsx:1324).
        if let Some(files) = &origin.files {
            let mut original = files.clone();
            composer::drafts::add_unique_files(&mut original, std::mem::take(&mut s.attached));
            s.attached = original;
        }
        s.draft_return_note = Some(why.to_owned());
    } else {
        let files = origin.files.as_deref().unwrap_or_default();
        if later_start {
            s.drafts.hold(&origin.draft_key, &origin.words, files, why);
        } else {
            s.drafts.return_to(&origin.draft_key, &origin.words, files, Some(why));
        }
        if matches!(s.page, pages::Page::Home | pages::Page::Conversation) {
            s.draft_return_note = Some(RETURNED_ELSEWHERE.to_owned());
        }
    }
}

/// Called before the successful on-screen reply clears its own queue rows.
/// A rekey is not a receipt: for a continued conversation it may be a no-op.
pub(super) fn settle_queue_on_screen(s: &mut State) {
    if s.queue_in_flight.is_some() {
        s.queue_io.admitted(s.send_start.attempt, &s.queue_originals);
    }
}

pub(super) fn queue_accepted(s: &mut State, from: &str, to: &str) {
    move_queue(s, from, to, false, None);
}

pub(super) fn queue_receipt(s: &mut State, from: &str, started: &Started) {
    let cloud_mission = s.send_start.cloud.is_some().then(|| started.turn.as_deref()).flatten();
    move_queue(s, from, &started.conversation_id, false, cloud_mission);
}

fn move_queue(s: &mut State, from: &str, to: &str, hold: bool, cloud_mission: Option<&str>) {
    if from == to { return; }
    if let Some((key,_))=&mut s.queue_send_now && key==from{*key=to.to_owned();}
    if s.queue_io.managed() {
        composer_wiring::rekey_queue(s, from, to, hold, cloud_mission);
    } else if s.queue_rows.iter().any(|row| row.key == from) {
        composer::queue::rekey_start_rows(&mut s.queue_rows, from, to, hold, cloud_mission);
        persist_queue(s);
    }
}

pub(super) fn refusal(s: &State) -> Option<&String> {
    let key = conversation_draft_key(s)?;
    // The note is about an earlier send, not the one now starting in this box.
    if on_a_starting_row(s, &key) { return None; }
    s.send_refusals.get(&key)
}

pub(super) struct FirstRefusal {
    attempt: u64,
    words: String,
    files: Vec<String>,
}

/// Only an acknowledged refusal of an unnamed start can offer to send its restored draft again.
pub(super) fn remember_first_refusal(s: &mut State, origin: &Origin, attempt: u64) {
    if let Some(current) = s.first_send_refusals.get(&origin.draft_key) && current.attempt > attempt { return; }
    s.first_send_refusals.insert(origin.draft_key.clone(), FirstRefusal {
        attempt, words: origin.words.clone(), files: origin.files.clone().unwrap_or_default(),
    });
}

pub(super) fn first_retry(s: &State) -> Option<(String, u64)> {
    let key = conversation_draft_key(s)?;
    let refused = s.first_send_refusals.get(&key)?;
    (s.draft_return_note.is_some() && refusal(s).is_none() && unanswered_here(s).is_none()
        && !s.sending.is_pending() && s.flight.is_none() && !on_a_starting_row(s, &key)
        && !crate::composer_wiring::composer_queue_waiting(s)
        && s.draft.text == refused.words && s.attached == refused.files
        && crate::composer_wiring::goes_to_the_conversation(s))
        .then_some((key, refused.attempt))
}

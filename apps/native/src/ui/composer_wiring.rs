use super::*;

const EDITED_FROM_THE_CLOUD_QUEUE: &str = "This was waiting for your cloud computer. Check where it goes before you press Send.";
const QUEUED_SEND_NOT_ACKNOWLEDGED: &str = "not sent — press Send to try again";

#[path = "queue_io.rs"]
mod queue_io;
pub(super) use queue_io::{QueueIo, poll_queue_io, flush_queue_for_quit, desk_append};
#[cfg(test)]
pub(crate) fn hold_desk_queue_write_for_test(s:&mut State,gate:Option<std::sync::Arc<dyn Fn()+Send+Sync>>) {
    s.queue_io.desk_gate=gate;
}
#[cfg(test)]
pub(crate) fn begin_queue_for_test(s: &mut State) {
    let store = s.data.clone().expect("fixture store");
    queue_io::begin(s, store);
}


fn keep_unacknowledged_queue_row(s: &mut State, row: composer::QueuedRow) {
    let originals = std::mem::take(&mut s.queue_originals);
    restore_held_queue_rows(s, row, originals, QUEUED_SEND_NOT_ACKNOWLEDGED);
}

/// The transport did not confirm the outcome. The managed queue has a
/// durable send receipt, and these are uncertain words, not a known refusal.
pub(super) fn keep_unacknowledged(s: &mut State, row: composer::QueuedRow, originals: Vec<composer::QueuedRow>) {
    let note = if s.queue_io.managed() { composer::queue::QUEUE_UNCERTAIN_NOTE } else { QUEUED_SEND_NOT_ACKNOWLEDGED };
    restore_held_queue_rows(s, row, originals, note);
}

fn restore_held_queue_rows(s: &mut State, row: composer::QueuedRow, mut originals: Vec<composer::QueuedRow>, note: &str) {
    if originals.is_empty() { originals.push(row); }
    for original in &mut originals { original.held = Some(note.into()); }
    let ids = originals.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
    originals.append(&mut s.queue_rows);
    s.queue_rows = originals;
    if persist_queue(s) { queue_io::forget_receipt_tracking(s, &ids); }
}

pub(super) fn restore_failed_draft(s: &mut State, message: String) {
    // Detaching can drop the acknowledgement. Offer the original queued words back, but never dispatch them again
    // without another press. Keep text typed after dispatch in the composer.
    if let Some(row) = s.queue_in_flight.take()
        && row.held.as_deref() == Some(QUEUED_SEND_NOT_ACKNOWLEDGED)
    {
        keep_unacknowledged_queue_row(s, row);
        return;
    }
    s.queue_originals.clear();
    // The interview's opening is Locust's own words, not something the person wrote.
    if locust_core::interview::is_interview(Some(&message)) {
        return;
    }
    // Fix: restore only failed sends; never overwrite text typed after dispatch.
    let text = if s.draft.text.is_empty() {
        message
    } else {
        format!("{message}\n\n{}", s.draft.text)
    };
    s.draft.replace_text(text);
}

/// A message the queue sent that the host refused as busy goes back in front of the line, pointed at the conversation
/// it was typed in and not tried again before its retry time (App.tsx `startMission`'s `requeue`, `retriedAfterBusy`).
/// An explicit Send instead goes back held on any refusal. True means its words should not also enter the draft.
pub(super) fn requeued_after_busy(s: &mut State, error: &str) -> bool {
    let pressed = s.decision_press.take();
    if send_away::words_stayed(s) { return true; }
    // The other Locust app is running this conversation (App.tsx:6010-6019, SESSION_HELD): nothing started and nothing
    // is queued. Said where it was pressed: a decision card's choice, whose words were never in the box, on that card;
    // anything else back in the box with the line.
    if locust_core::session_lock::is_held_refusal(error) {
        let sent = crate::decision_card::flight_identity(s);
        if let Some(press) = pressed.filter(|press| s.queue_in_flight.is_none() && sent.as_ref() == Some(&press.sent_as)) {
            crate::decision_card::refused_on(s, press, error);
            return true;
        }
        // A queued row whose acknowledgement was lost stays held in the queue (below), so only words that do go back
        // in the box are told so.
        if !s.queue_in_flight.as_ref().is_some_and(|row| row.held.as_deref() == Some(QUEUED_SEND_NOT_ACKNOWLEDGED)) {
            s.composer_note = Some(format!("Not sent: {error} Your message is back in the box."));
        }
    }
    let Some(row) = s.queue_in_flight.take() else {
        return false;
    };
    let originals = std::mem::take(&mut s.queue_originals);
    requeue_detached(s, row, originals, error)
}

/// Apply a refused send to its own queue rows, never the rows of a newer flight.
pub(super) fn requeue_detached(s: &mut State, row: composer::QueuedRow, mut originals: Vec<composer::QueuedRow>, error: &str) -> bool {
    if row.held.as_deref() == Some(QUEUED_SEND_NOT_ACKNOWLEDGED) {
        restore_held_queue_rows(s, row, originals, QUEUED_SEND_NOT_ACKNOWLEDGED);
        return true;
    }
    if !error.contains("already running") {
        if s.queue_io.managed() {
            // A definite refusal returns the words to the draft; only its own
            // queue receipt is no longer uncertain.
            let ids = if originals.is_empty() { vec![row.id.clone()] }
                else { originals.iter().map(|original| original.id.clone()).collect() };
            queue_io::finish_known_refusal(s, ids);
        }
        return false;
    }
    let back = composer::queue::retried_after_busy(&row, &row.key, epoch_ms());
    let ids = if originals.is_empty() { vec![row.id.clone()] }
        else { originals.iter().map(|original| original.id.clone()).collect::<Vec<_>>() };
    if originals.is_empty() {
        s.queue_rows.insert(0, back);
    } else {
        for original in &mut originals { original.retry_at = back.retry_at; original.tries = back.tries; }
        originals.append(&mut s.queue_rows);
        s.queue_rows = originals;
    }
    if persist_queue(s) { queue_io::forget_receipt_tracking(s, &ids); }
    true
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub(super) fn conversation_draft_key(s: &State) -> Option<String> {
    // The Changes view can pin a note for the conversation behind it.
    // It has no new composer of its own: its address is that exact record,
    // not the ephemeral new-message route of a non-conversation page.
    if crate::pages::is(s, crate::pages::Page::Changes)
        && let Some((teammate, conversation)) = selected_conversation(s)
    {
        return Some(composer::draft_key(conversation.conversation_id.as_deref(), &teammate.id));
    }
    let target = composer_target(s)?;
    // Under a comparison the box is the conversation's behind it (App.tsx:8399-8400), not a new one's.
    let compared = crate::compare_view::asked(s).and_then(crate::compare_view::asked_conversation);
    Some(composer::draft_key(compared.or(target.conversation_id()), &target.teammate.id))
}

pub(super) fn sync_draft_key(s: &mut State) {
    let previous = s.drafts.current();
    let next = conversation_draft_key(s);
    switch_draft_box(s, previous, next);
}

pub(super) fn switch_draft_box(s: &mut State, previous: Option<String>, next: Option<String>) {
    if previous != next {
        // App.tsx:8699–8720: the saved diff notes belong to the
        // same conversation/draft key as the ordinary composer packet.
        if let Some(key) = previous.as_deref() { s.diff_notes.put(key); }
        s.diff_notes.switch(next.clone());
        crate::page_points_ui::leave_draft(s);
    }
    if let Some(arrival) = s.drafts.switch_box(previous, next, &s.draft.text, &s.attached) {
        // Walking back through sent messages belongs to the box it began in: carried here, Down emptied this one.
        s.recall_at = -1;
        s.draft.replace_text(arrival.words);
        s.attached = arrival.files;
        s.draft_return_note = arrival.why;
    }
    let notes = crate::diff_notes_ui::notes_key(s);
    s.diff_notes.follow(notes);
    crate::send_away::deliver_held(s);
}

pub(super) fn promote_draft(s: &mut State, previous: &str, next: &str) {
    s.drafts.promote(previous, next);
    if s.diff_notes.owner.as_deref() == Some(previous) { s.diff_notes.owner = Some(next.to_owned()); }
    crate::issue_list::promote_staged(s, previous, next);
    crate::cloud_window::promote_choice(s, previous, next);
}

fn fill_destination(s: &State) -> String {
    conversation_draft_key(s).unwrap_or_else(|| format!("@unaddressed:{:?}", page_shown(s)))
}

pub(super) fn capture_draft_key(s: &mut State) -> Option<composer::DraftTarget> {
    let key = fill_destination(s);
    Some(s.drafts.destination(key))
}

pub(super) fn resolve_draft_key(s: &State, target: &composer::DraftTarget) -> String {
    s.drafts.resolved(target)
}

/// `text` for the box it was asked for from, with whatever the person typed there since the press kept below it.
pub(super) fn with_words_typed_since(s: &State, target: &composer::DraftTarget, at_press: &str, text: String) -> String {
    if fill_destination(s) != resolve_draft_key(s, target) || s.draft.text == at_press { return text; }
    let since = s.draft.text.strip_prefix(at_press).unwrap_or(&s.draft.text).trim();
    if since.is_empty() { text } else { format!("{}\n\n{since}", text.trim_end()) }
}

pub(super) fn fill_draft(s: &mut State, target: &composer::DraftTarget, text: String, files: Vec<String>) -> bool {
    let key = resolve_draft_key(s, target);
    if fill_destination(s) == key {
        s.recall_at = -1;
        s.draft.replace_text(text);
        s.attached = files;
        // Composer.tsx:1359–1363: a handBack received for the box
        // on screen returns the actual keyboard to that field. An
        // answer for a draft elsewhere must not take focus here.
        s.draft.focused = true;
        true
    } else {
        s.drafts.fill_at(&key, text, files);
        // Composer.tsx:1386–1395 says the fill stayed with its source.
        s.draft_return_note = Some("The issue or command you chose is in the box of the conversation you chose it in.".into());
        false
    }
}

pub(super) fn queue_key_now(s: &State) -> Option<String> {
    if let Some(key) = crate::send_away::starting_queue_key(s) { return Some(key.to_owned()); }
    composer_target(s)?
        .conversation_id()
        .map(str::to_owned)
        .or_else(|| conversation_draft_key(s))
}

/// Electron App.tsx:7355-7395: a message waits behind the live run ON SCREEN and no other. A teammate may have several
/// conversations going at once, and each takes its own turns.
fn queue_route(s: &State) -> (Option<String>, Option<String>) {
    let Some(target) = composer_target(s) else { return (None, None); };
    // A starting row is itself the live run on screen (App.tsx:7443 `liveOnScreen`), before it has an id.
    if crate::send_away::on_starting_row(s) || crate::send_away::cloud_queue_waiting(s).is_some() { return (queue_key_now(s), None); }
    let shown = target.conversation_id();
    let shown_live = shown.filter(|_| target.ledger.is_some_and(|p| p.snapshot.running || p.after_tip.is_some())
        || s.flight.as_ref().is_some_and(|f| f.conversation_id.as_deref() == shown)
        || shown.is_some_and(|id| s.seen_live.iter().any(|live| live == id)));
    let shown_is_theirs = shown.is_some() && target.ledger.is_none_or(|p| p.header.id == target.teammate.id);
    let (key, wait_for) = composer::queue::queue_home(shown_live, shown_live, shown, shown_is_theirs);
    (key.map(str::to_owned).or_else(|| queue_key_now(s)), wait_for.map(str::to_owned))
}

pub(super) fn queue_on_screen_running(s: &State) -> bool {
    let Some(target) = composer_target(s) else { return false; };
    target.ledger.is_some_and(|pane| pane.snapshot.running || pane.after_tip.is_some() || pane.loading)
        || s.flight.as_ref().is_some_and(|f| f.teammate_id == target.teammate.id
            && f.conversation_id.as_deref() == target.conversation_id())
        || s.opening_teammate.as_ref().is_some_and(|id| id == &target.teammate.id)
        || target.conversation_id().is_some_and(|id| s.seen_live.iter().any(|live| live == id))
}

/// Home, or a new conversation nothing has been sent in: a message queued here outlived the start it waited for.
fn on_an_empty_box(s: &State) -> bool {
    composer_target(s).is_some_and(|target| target.conversation
        .is_none_or(|shown| shown.conversation_id.is_none() && shown.turns.is_empty()))
}

fn queued_run(s: &State, row: &composer::QueuedRow) -> (bool, Option<&'static str>) {
    let key = row.wait_for.as_deref().unwrap_or(&row.key);
    // A detached starting row still owns its queue, even while a different box is on screen.
    if crate::send_away::holds_queue(s, key) { return (true, Some("running")); }
    if row.wait_for.is_none() && queue_key_now(s).as_deref() == Some(key) {
        let running = queue_on_screen_running(s);
        // App.tsx:7344 `shownKey === undefined`: with no conversation on screen, nothing goes without a press.
        let phase = Some(queue_phase(s)).filter(|phase| running || *phase != "completed" || !on_an_empty_box(s));
        return (running, phase);
    }
    if s.seen_live.iter().any(|id| id == key)
        || s.flight.as_ref().is_some_and(|f| f.conversation_id.as_deref() == Some(key))
    {
        return (true, Some("running"));
    }
    (false, s.ledger_summaries.get(key).and_then(|run| match run.run_end {
        Some(ledger::RunEnd::Completed) => Some("completed"),
        Some(ledger::RunEnd::Failed { .. }) => Some("failed"),
        Some(ledger::RunEnd::Cancelled) => Some("cancelled"),
        None if run.failed => Some("failed"),
        None if run.cancelled => Some("cancelled"),
        _ => None,
    }))
}

pub(super) fn queue_verdict_for(s: &State, row: &composer::QueuedRow) -> (bool, composer::QueuedVerdict) {
    let (running, phase) = queued_run(s, row);
    (running, composer::queued_verdict(composer::VerdictInput {
        running, phase, on_screen: queue_key_now(s).as_deref() == Some(row.key.as_str()),
        restored: row.restored, held: row.held.as_deref().or_else(|| crate::cloud_window::queue_hold_reason(s, row, running)),
    }))
}

pub(super) fn composer_queue_waiting(s: &State) -> bool {
    if crate::send_away::cloud_queue_waiting(s).is_some() { return true; }
    let (destination, waits_for) = queue_route(s);
    queue_on_screen_running(s) || waits_for.is_some() || (destination != queue_key_now(s)
        && destination.as_ref().is_some_and(|key| s.seen_live.contains(key)
            || s.flight.as_ref().is_some_and(|f| f.conversation_id.as_ref() == Some(key))))
}

pub(super) fn turn_running(s: &State) -> bool {
    crate::live_handoff::holds_open_turn(s)
        || s.flight.is_some()
        || s.opening_teammate.is_some()
        || s.ledger
            .as_ref()
            .is_some_and(|p| p.snapshot.running || p.after_tip.is_some())
}

pub(super) fn composer_running(s: &State) -> bool {
    page_shown(s) == pages::Page::Conversation && turn_running(s)
}

pub(super) fn working_name(s: &State) -> String {
    composer_target(s)
        .map(|target| target.teammate.name.clone())
        .unwrap_or_else(|| "this mission".into())
}

pub(super) fn load_composer_store(s: &mut State) {
    if s.data.is_some() || s.demo {
        return;
    }
    if let Ok(store) = store::Store::local() {
        queue_io::begin(s, store.clone());
        s.org = org::load_org(&store);
        load_startup_appearance(s, &store, std::env::consts::OS);
        s.settings_panel.keep_running = locust_core::keep_awake::read_keep_running(
            &store.root().join(locust_core::keep_awake::BACKGROUND_FILE),
        );
        s.settings_panel.stay_awake = locust_core::keep_awake::read_stay_awake(
            &store.root().join(locust_core::keep_awake::AWAKE_FILE),
        );
        if let Ok(settings) = crate::workspace_settings::load(&store) {
            s.layout_pref = settings.layout;
        }
        s.limits_job.request(store.clone(), |store| locust_core::limits::limited_runtimes(&store));
        s.data = Some(store);
    }
}

// The app and its first-frame tests enter through the same persisted preference path.
pub(super) fn load_startup_appearance(s: &mut State, store: &store::Store, platform: &str) {
    let prefs = crate::workspace_settings::load_appearance_for_platform(store, platform);
    s.settings_panel.view_zoom.set(crate::workspace_settings::load_view_zoom(store));
    crate::settings_panel::apply_theme(s, prefs.theme);
    s.settings_panel.look = prefs.look;
    s.settings_panel.glass_ground = prefs.glass_ground;
    // Put behind the page before the window is first shown (main/index.ts:1606).
    crate::window_glass::attach_glass(s);
}

pub(super) fn rekey_queue(s: &mut State, from: &str, to: &str, hold: bool, cloud_mission: Option<&str>) {
    queue_io::rekey(s, from, to, hold, cloud_mission);
}

pub(super) fn persist_queue(s: &mut State) -> bool {
    // A regular send can acknowledge before startup I/O. Writing an empty,
    // unread queue back in that window would silently erase the saved queue.
    if s.queue_io.reading() { return s.queue_rows.is_empty(); }

    let Some(store) = s.data.clone() else {
        return s.demo;
    };
    let written = if s.queue_io.managed() {
        queue_io::persist_observed(s, &store)
    } else {
        composer::write_queue(&store, &s.queue_rows).map(|saved|
            queue_io::carry_uncertainty(&mut s.queue_rows, &saved))
    };
    match written {
        Ok(()) => {
            s.queue_error = None;
            return true;
        }
        Err(message) => {
            s.queue_error = Some(format!(
                "This queue change was not saved. Your queued messages are still here; try again. ({message})"
            ));
        }
    }
    false
}

pub(super) fn enqueue_follow_up(s: &mut State, text: String, attachments: Vec<String>) -> bool {
    enqueue_follow_up_with_issue(s, text, attachments, None)
}

fn enqueue_follow_up_with_issue(s: &mut State, text: String, attachments: Vec<String>, issue: Option<serde_json::Value>) -> bool {
    if s.queue_io.managed() { return queue_io::add(s, text, attachments); }
    if !crate::send_away::claim_queue(s) { return false; }
    let (key, wait_for) = queue_route(s);
    let Some(key) = key else { return false; };
    s.queue_rows.push(composer::QueuedRow {
        id: composer::new_queue_id(),
        key,
        text,
        origin: composer::Origin::Person,
        attachments,
        issue,
        restored: false,
        held: None,
        retry_at: None,
        wait_for,
        tries: None, cloud_runtime: None, cloud_after: None,
    });
    if !persist_queue(s) {
        s.queue_rows.pop();
        return false;
    }
    s.off_the_queue = false;
    true
}

/// Electron `runtimeIsUsable`: it answered, and answered ready.
pub(super) fn usable(f: &locust_core::agents::Found) -> bool {
    f.ready && f.status == locust_core::agents::Probe::Ready
}

/// What discovery says of the box's own agent (Composer.tsx `selectedReady`), or nothing when it cannot say: no
/// answer yet, an account route or an added agent (the host finds those when the message goes), or an agent whose
/// check is still out. Nothing keeps the window's own answer, so a launch is never blocked on a sweep in flight.
pub(super) fn discovered_ready(s: &State) -> Option<bool> {
    let agents = s.settings_panel.agents.as_ref()?;
    let route = crate::group_settings_dialog::current_composer_route(s)?;
    if route.account.is_some() || route.runtime == "acp" {
        return None;
    }
    let own = agents.iter().find(|f| f.id == route.runtime)?;
    if own.checking {
        return None;
    }
    Some(usable(own))
}

/// Whether the box's agent can take this message: discovery's word when it has one, else the window's.
pub(super) fn selected_ready_now(s: &State) -> bool {
    if s.settings_panel.agents.is_none()
        && (s.settings_panel.agents_discovery_error || s.settings_panel.agents_job.is_pending())
    {
        return false;
    }
    discovered_ready(s).unwrap_or(s.selected_ready)
}

#[cfg(test)]
pub(super) fn composer_placeholder(s: &State) -> String {
    placeholder_for_target(s, composer_target(s).as_ref())
}

pub(super) fn placeholder_for_target(s: &State, target: Option<&ComposerTarget<'_>>) -> String {
    // Electron 3f8b2e0b2 Composer.tsx:1153 gives the selected send destination precedence over the local status, and a
    // comparison on screen comes before every one of them (`asking === undefined` in each).
    if let Some(cmp) = crate::compare_view::asked(s) {
        return composer::asking_placeholder(crate::compare_view::asked_columns(cmp));
    }
    if crate::cloud_window::selected_agent(s).is_some() {
        return crate::cloud_window::COMPUTER_PLACEHOLDER.into();
    }
    if crate::background_runs::chosen(s) {
        return crate::background_runs::PLACEHOLDER.into();
    }
    if s.cloud.on && crate::claude_cloud_panel::claude_picked(s) {
        return "Describe a task for Claude’s cloud…".into();
    }
    if s.cloud.codex.on {
        return "Describe a task for Codex Cloud…".into();
    }
    // Electron main c29efbfd1 App.tsx:4224–4235,9550–9557,11159: Home does not address the fallback
    // roster entry. Keep the actual route and queue destination below; only
    // the invitation (Composer.tsx:1184) omits the unchosen name.
    let home = crate::pages::is(s, crate::pages::Page::Home);
    let target_name = target.map(|target| target.teammate).filter(|t| t.id != LEDGER_TARGET).map(|t| t.name.as_str());
    let teammate_name = if home { None } else { target_name };
    let agents = s.settings_panel.agents.as_deref().unwrap_or(&[]);
    let routed = target.map(|t| crate::thread_view::route_on_the_chip(s, t).0);
    let selected_display = routed.and_then(|runtime| agents.iter().find(|f| f.id == runtime))
        .map(|found| found.display_name.as_str());
    let shown_running = composer_running(s);
    // On Home an addressed teammate may already be busy in ANOTHER conversation.
    // In a mounted conversation, a ledger that is merely loading is not a running turn.
    let working_now = shown_running || (home && target_name.is_some() && composer_queue_waiting(s));
    let working_name = target_name.unwrap_or_else(|| {
        if !shown_running {
            return "this mission";
        }
        // App.tsx:7363,11081–11087 gives a run nobody owns the runtime of
        // that run, not the agent chosen in the box for the next message.
        let running_runtime = target.and_then(|target| {
            target.ledger.filter(|pane| pane.snapshot.running)
                .and_then(|pane| pane.snapshot.turn_metas.last()).map(|meta| meta.runtime.as_str())
                .filter(|runtime| !runtime.is_empty())
                .or_else(|| s.flight.as_ref()
                    .filter(|flight| flight.conversation_id.as_deref() == target.conversation_id())
                    .and_then(|flight| flight.header.as_ref()?.runtime.as_deref()))
                .or(target.teammate.runtime.as_deref())
        });
        running_runtime.map(|runtime| agents.iter().find(|f| f.id == runtime)
            .map_or(runtime, |f| f.display_name.as_str()))
            .unwrap_or("this teammate")
    });
    // Something else here can run, though the box does not point at it (`readyElsewhere`).
    let ready_elsewhere = agents
        .iter()
        .find(|f| usable(f) && locust_core::route_at_start::is_mission_runtime(&f.id))
        .map(|f| f.display_name.as_str());
    // "and sign in" only when an agent has SAID it wants a sign-in.
    let auth_required = agents.iter().any(|f| {
        f.status == locust_core::agents::Probe::AuthRequired || f.auth == locust_core::agents::Auth::Unauthenticated
    });
    let installed = agents.iter().any(|f| f.installed);
    // Counted only once the window has stopped asking (`runtimesGaveUp`); until then, installed is "Checking".
    let gave_up = installed && s.settings_panel.agents_gave_up;
    let installed_silent = if gave_up { agents.iter().filter(|f| f.installed && !usable(f)).count() } else { 0 };
    composer::placeholder(composer::PlaceholderInput {
        working_now,
        working_name,
        queued: queue_front(s).is_some(),
        route_can_run: s.route_can_run && !native_blocked(s),
        selected_ready: selected_ready_now(s) && !s.nothing_installed,
        selected_display,
        teammate_name,
        discovery_loading: s.settings_panel.agents.is_none() && s.settings_panel.agents_job.is_pending(),
        discovery_error: s.settings_panel.agents.is_none() && s.settings_panel.agents_discovery_error,
        ready_elsewhere,
        auth_required,
        installed_silent,
        checking: installed && !gave_up,
        nothing_installed: s.nothing_installed,
    })
}

pub(super) fn queue_front(s: &State) -> Option<composer::QueuedRow> {
    // Another start's message under the shared key is not this row's to show, edit, discard or send.
    if !crate::send_away::owns_queue(s) { return None; }
    let (key, _) = queue_route(s);
    let own = composer::queued_in(&s.queue_rows, key.as_deref());
    let own: Vec<_> = composer::queue::displayed_queue(&own).into_iter()
        .cloned()
        .collect();
    let mut front = own.first()?.clone();
    front.text = own
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    front.attachments = own.iter().flat_map(|r| r.attachments.clone()).collect();
    Some(front)
}

pub(super) fn unqueue(s: &mut State, edit: bool) -> bool {
    let Some(front) = queue_front(s) else {
        return false;
    };
    if edit && front.cloud_runtime.is_some() {
        // The box has no pinned previous mission. The words always come back, as Electron's Edit gives them back, and
        // when the box would no longer send them to the same cloud copy it says so before the person presses Send.
        let (runtime, mission) = crate::cloud_window::queue_route_for_cloud(s);
        if !s.cloud_computer.switch || mission.is_none() || mission != front.cloud_after
            || runtime != front.cloud_runtime || crate::cloud_window::selected_agent(s).is_none() {
            s.composer_note = Some(EDITED_FROM_THE_CLOUD_QUEUE.into());
        }
    }
    if s.queue_io.managed() { return queue_io::remove(s, front, edit); }
    let before = s.queue_rows.clone();
    let own = composer::queued_in(&s.queue_rows, Some(&front.key));
    let ids: std::collections::HashSet<_> = composer::queue::displayed_queue(&own).into_iter().map(|r| r.id.clone()).collect();
    s.queue_rows.retain(|row| row.key != front.key || !ids.contains(&row.id));
    if !persist_queue(s) {
        s.queue_rows = before;
        return false;
    }
    if s.queue_send_now.as_ref().is_some_and(|(key,id)|key==&front.key&&ids.contains(id)){s.queue_send_now=None;}
    if edit { give_back_queued(s, &front.text, front.attachments); }
    s.off_the_queue = edit;
    true
}

/// Edit puts a queued message in the box, before the words and files already there.
pub(super) fn give_back_queued(s: &mut State, words: &str, mut files: Vec<String>) {
    let together = composer::Drafts::restored_text(words, &s.draft.text);
    s.recall_at = -1;
    s.draft.replace_text(together);
    composer::drafts::add_unique_files(&mut files, std::mem::take(&mut s.attached));
    s.attached = files;
}

/// The notes on the changes go with an ordinary message to this conversation. A comparison, a background turn and the
/// cloud are given the words alone, and leave the notes waiting.
fn notes_go_along(s: &State) -> bool {
    !s.diff_notes.waiting.is_empty() && goes_to_the_conversation(s)
}

/// Send is an ordinary message to the conversation on screen: no comparison, background turn or cloud takes it.
fn goes_to_the_conversation(s: &State) -> bool {
    s.compare.composer_mode == compare_view::CompareComposerMode::Direct
        && crate::compare_view::asked(s).is_none()
        && crate::cloud_window::selected_agent(s).is_none()
        && !crate::background_runs::chosen(s)
        && !(s.cloud.on && crate::claude_cloud_panel::claude_picked(s))
        && !s.cloud.codex.on
}

/// Something beside words and files that is a message by itself: parts of a page, or notes on the changes.
pub(super) fn carries_more(s: &State) -> bool {
    !s.page_points.chips.is_empty() || notes_go_along(s)
}

pub(super) fn send_blocked_now(s: &State) -> Option<&'static str> {
    if crate::startup_engine_waiting(s) { return Some(locust_core::engine_api::OWNER_UNKNOWN); }
    composer::send_blocked_reason(composer::SendBlocked {
        nothing_installed: s.nothing_installed,
        install_list_above: page_shown(s) == pages::Page::Home,
        runtime_ready: selected_ready_now(s) && !native_blocked(s),
        route_can_run: s.route_can_run,
        busy: s.team.is_pending() || (page_shown(s) == pages::Page::Conversation && s.opening_teammate.is_some()),
        empty: s.draft.text.trim().is_empty() && s.attached.is_empty() && !carries_more(s),
    })
}

pub(super) fn slash_row_key(index: usize) -> String {
    format!("slash-item-{index}")
}

pub(super) fn slash_choices_now(s: &State) -> Vec<composer::SlashCommand> {
    // The allow card is the decision: no menu while it waits (Composer.tsx's `commandAsk`).
    if s.own_commands.ask.is_some() {
        return Vec::new();
    }
    let yours = crate::own_commands_ui::menu_rows(s);
    if s.scene_popup == ComposerScenePopup::Slash {
        return composer::matching_commands(
            "",
            &composer::available_commands(composer::AvailableInput {
                modes: &["ask", "plan", "accept-edits", "approve-each", "auto"],
                running: turn_running(s),
                issues: false,
                tune: !s.teammates.is_empty(),
                setup: true,
                own_commands: &yours,
                runtime_commands: &[],
            }),
        );
    }
    // `/name the rest` is still that command (Composer.tsx `typedOwn`): Enter fills the box with the rest as its
    // arguments.
    let names: Vec<&str> = yours.iter().map(|c| c.name.as_str()).collect();
    if let Some((name, _)) = locust_core::own_commands::arguments_of_own_command(&s.draft.text, &names) {
        let with_args: Vec<_> = yours.iter().filter(|c| c.name.to_lowercase() == name.to_lowercase()).cloned().collect();
        if !with_args.is_empty() {
            return with_args;
        }
    }
    let Some(query) = composer::slash_query(&s.draft.text) else {
        return Vec::new();
    };
    // Writing a runtime command's arguments: the menu stays shut, so Enter sends it.
    if crate::runtime_commands_ui::writing_arguments(s) {
        return Vec::new();
    }
    let theirs = crate::runtime_commands_ui::menu_rows(s);
    // Composer.tsx:897 offers mode commands only up to the organization's ceiling.
    let policy = locust_core::org_policy::current();
    let modes: Vec<_> = ["ask", "plan", "accept-edits", "approve-each", "auto"].into_iter()
        .filter(|mode| locust_core::org_policy::mode_allowed(Some(&policy), mode))
        .collect();
    let available = composer::available_commands(composer::AvailableInput {
        modes: &modes,
        running: turn_running(s),
        issues: crate::issue_list::offered(s),
        tune: !s.teammates.is_empty(),
        setup: true,
        own_commands: &yours,
        runtime_commands: &theirs,
    });
    composer::matching_commands(&query, &available)
}

#[derive(Clone)]
pub(super) enum AtChoice {
    Teammate {
        id: String,
        name: String,
        role: String,
    },
    File {
        path: String,
    },
}

pub(super) fn at_choices_now(s: &State) -> Vec<AtChoice> {
    let Some(typed) = composer::at_query(&s.draft.text) else {
        return Vec::new();
    };
    if composer::slash_query(&s.draft.text).is_some() {
        return Vec::new();
    }
    if s.at_dismissed.as_deref() == Some(s.draft.text.as_str()) {
        return Vec::new();
    }
    let current_id = selected_conversation(s).map(|(t, _)| t.id.clone());
    let mut out = Vec::new();
    for mate in s.teammates.iter().filter(|m| {
        Some(m.id.as_str()) != current_id.as_deref()
            && !s.tagged.contains(&m.id)
            && m.name.to_lowercase().starts_with(&typed.to_lowercase())
    }) {
        if out.len() >= 6 {
            break;
        }
        out.push(AtChoice::Teammate {
            id: mate.id.clone(),
            name: mate.name.clone(),
            role: mate.role.clone(),
        });
    }
    let files = composer::file_matches(
        &s.project_files
            .iter()
            .filter(|p| !s.attached.contains(p))
            .cloned()
            .collect::<Vec<_>>(),
        &typed,
        8,
    );
    for path in files {
        out.push(AtChoice::File { path });
    }
    out
}

pub(super) fn pick_at_choice(s: &mut State, choice: AtChoice) {
    s.at_at = 0;
    s.draft
        .replace_text(composer::without_at_query(&s.draft.text));
    match choice {
        AtChoice::Teammate { id, .. } => {
            if !s.tagged.contains(&id) && s.tagged.len() < locust_core::tagging::MAX_TAGGED {
                s.tagged.push(id);
            }
        }
        AtChoice::File { path } => attach_files(s, &[path]),
    }
}

pub(super) fn run_slash_command(s: &mut State, command: &composer::SlashCommand) {
    s.slash_at = 0;
    match &command.action {
        composer::SlashAction::Mode(mode) => {
            if !locust_core::org_policy::mode_allowed(Some(&locust_core::org_policy::current()), mode) {
                return;
            }
            pick_composer_mode(s, (*mode).to_owned());
            s.draft.clear();
        }
        composer::SlashAction::Stop => {
            s.draft.clear();
            // stop() needs Tx; callers that can stop invoke it separately.
        }
        composer::SlashAction::Setup => {
            s.draft.clear();
            crate::setup_card::open_from_composer(s);
        }
        // The issue list. Choosing one fills the box. Nothing is sent.
        composer::SlashAction::Issues => {
            s.draft.clear();
            crate::issue_list::open_list(s);
        }
        composer::SlashAction::Tune => {
            s.draft.clear();
            crate::tune_teammate::open_from_composer(s);
        }
        // The person's own command fills the box with its prompt (Composer.tsx `ownCommandChoice`). Nothing is sent.
        composer::SlashAction::Own(source) => {
            let args = locust_core::own_commands::arguments_of_own_command(&s.draft.text, &[command.name.as_str()])
                .map(|(_, args)| args)
                .unwrap_or_default();
            crate::own_commands_ui::choose(s, &command.name, *source, &args);
        }
        // The runtime's own command: `/name ` in the box, where its arguments go; sending it sends the command.
        composer::SlashAction::Runtime => {
            s.draft.replace_text(format!("/{} ", command.name));
        }
        composer::SlashAction::Route => {
            s.draft.clear();
            s.composer_note = Some(format!(
                "/{name} — {detail}",
                name = command.name,
                detail = command.detail
            ));
        }
    }
}

pub(super) fn attach_dropped_paths(s: &mut State, paths: &[std::path::PathBuf]) {
    attach_selected_paths(s, paths, false);
}

pub(super) fn attach_pasted_paths(s: &mut State, paths: &[std::path::PathBuf]) {
    attach_selected_paths(s, paths, true);
}

pub(super) struct AttachmentOrigin {
    target: composer::DraftTarget,
    workspace: Option<std::path::PathBuf>,
    /// The project open then, which every conversation's relative paths are read from.
    project: Option<String>,
    /// The route of the picked draft, not the conversation on screen when
    /// a slow native picker returns.
    cloud_copy: bool,
}

pub(super) fn attachment_workspace(s: &State) -> Option<std::path::PathBuf> {
    s.home.folder_path.as_ref().map(std::path::PathBuf::from).or_else(|| {
        let teammate = selected_conversation(s).map(|(teammate, _)| teammate);
        let (current, new) = crate::thread_view::conversation_folders(s, teammate);
        match if crate::pages::is(s, crate::pages::Page::Home) { new } else { current } {
            native::RunFolder::Here(path) if path.is_absolute() => Some(path),
            _ => None,
        }
    })
}

pub(super) fn attachment_origin(s: &mut State) -> Option<AttachmentOrigin> {
    let workspace = attachment_workspace(s);
    let cloud_copy = crate::cloud_window::selected_agent(s).is_some();
    Some(AttachmentOrigin { target: capture_draft_key(s)?, workspace, project: s.home.folder_path.clone(), cloud_copy })
}

fn attach_selected_paths(s: &mut State, paths: &[std::path::PathBuf], pasted: bool) {
    let Some(origin) = attachment_origin(s) else { return };
    attach_paths_at(s, paths, pasted, origin);
}

pub(super) fn attach_paths_at(s: &mut State, paths: &[std::path::PathBuf], pasted: bool, origin: AttachmentOrigin) {
    let text_or_picture = |path: &std::path::Path| {
        path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
            || locust_core::image_files::is_image_path(&path.to_string_lossy())
    };
    // Electron index.ts:7238–7259 places an outside pick, of any kind, in
    // the project's attachments folder. A cloud message cannot name an
    // absolute file on this computer. The existing copy worker is already
    // scoped to the actual picked paths; never infer file authority from prose.
    let cloud_copy = origin.cloud_copy;
    let display_path = |path: &std::path::Path| path.to_string_lossy().replace('\\', "/");
    if !cloud_copy && !paths.iter().any(|path| text_or_picture(path)) {
        // Leave other existing attachment intake alone.
        let placed = paths.iter().map(|path| display_path(path)).collect::<Vec<_>>();
        land_attachment(s, &origin, &placed, &[], None);
        return;
    }
    let workspace = origin.workspace.clone();
    s.attaching = true;
    let job = s.waiting.sibling();
    #[cfg(test)]
    let stand_in = TEST_TEXT_ATTACHMENT.with(|slot| slot.borrow().clone());
    job.request((paths.to_vec(), workspace, pasted), move |(paths, workspace, pasted)| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut placed = Vec::new();
            let mut copied = Vec::new();
            let mut note = None;
            for source in paths.iter().take(locust_core::attachments::MAX_ATTACHMENTS) {
                if cloud_copy || text_or_picture(source) {
                    let result = workspace.as_ref().ok_or("Choose the folder your teammates work in first.").and_then(|folder| {
                        #[cfg(test)]
                        if let Some(attach) = stand_in.as_ref() { return attach(folder, source, pasted).map(|path|(path,false)); }
                        locust_core::attachments_for_run::take_text_attachment_receipt(folder, source, pasted)
                    });
                    match result {
                        Ok((path,was_copied)) => { if was_copied {copied.push(path.clone());} placed.push(path); },
                        Err(why) => note = Some(why.to_owned()),
                    }
                } else { placed.push(display_path(source)); }
            }
            (placed, copied, note)
        }));
        result.unwrap_or_else(|_| (Vec::new(), Vec::new(), Some("Those files could not be attached. Your message is untouched.".into())))
    });
    s.text_attachment_jobs.push(TextAttachmentJob { origin, pasted, job });
}

pub(super) struct TextAttachmentJob {
    origin: AttachmentOrigin,
    pasted: bool,
    job: rune::Latest<(Vec<String>, Vec<String>, Option<String>)>,
}

pub(super) fn poll_text_attachments(s: &mut State) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.text_attachment_jobs.len() {
        let Some((placed, copied, mut note)) = s.text_attachment_jobs[at].job.take() else { at += 1; continue };
        let job = s.text_attachment_jobs.remove(at);
        if !placed.is_empty() && !job.pasted { note = None; }
        land_attachment(s, &job.origin, &placed, &copied, note);
        changed = true;
    }
    if changed && s.text_attachment_jobs.is_empty() { s.attaching = false; }
    changed
}

fn land_attachment(s: &mut State, origin: &AttachmentOrigin, placed: &[String], copied: &[String], mut note: Option<String>) {
    let key = resolve_draft_key(s, &origin.target);
    let here = fill_destination(s) == key;
    // A relative path must never name a file in a replacement project, so it is left out, and said. Another
    // conversation on screen has a folder of its own, which says nothing about the one the files were picked for.
    let same_place = if here { attachment_workspace(s) == origin.workspace } else { s.home.folder_path == origin.project };
    let kept: Vec<String> = placed.iter().filter(|path| same_place || std::path::Path::new(path).is_absolute()).cloned().collect();
    if kept.len() < placed.len() { note = Some("Those files could not be attached. Your message is untouched.".into()); }
    if here {
        if !kept.is_empty() { attach_files(s, &kept); }
        if let Some(note) = note { s.composer_note = Some(note); }
    } else if !kept.is_empty() || note.is_some() {
        s.drafts.return_to(&key, "", &kept, note.as_deref());
    }
    if let Some(folder)=&origin.workspace {
        for path in copied.iter().filter(|path|kept.contains(path)&&(!here||s.attached.contains(path))) {
            s.drafts.mark_copy(&key,folder.clone(),path.clone());
        }
    }
}

#[cfg(test)]
pub(super) type TestTextAttachment = std::sync::Arc<dyn Fn(&std::path::Path, &std::path::Path, bool) -> Result<String, &'static str> + Send + Sync>;
#[cfg(test)]
thread_local! { pub(super) static TEST_TEXT_ATTACHMENT: std::cell::RefCell<Option<TestTextAttachment>> = const { std::cell::RefCell::new(None) }; }

/// Files going with the next message, kept to a message's limit. A PDF among the new ones starts being opened for the
/// agent at once (Electron's `readAttachedPdfs`), in the folder the turn will run in (`native::folder_for`: the
/// teammate's own, else the one Locust has open), so Send usually finds it read, and otherwise waits for this reading.
pub(super) fn attach_files(s: &mut State, added: &[String]) {
    let (next, note) = composer::attach_paths(&s.attached, added);
    let new: Vec<String> = next.iter().filter(|path| !s.attached.contains(path)).cloned().collect();
    s.attached = next;
    if let Some(note) = note {
        s.composer_note = Some(note);
    }
    let teammate = s.ledger.as_ref().map(|pane| &pane.header).or_else(|| s.teammates.get(s.selected));
    if let Some(folder) = teammate.and_then(|t| t.folder.clone()).or_else(|| s.home.folder_path.clone()) {
        let folder = std::path::PathBuf::from(folder);
        let sources: std::collections::HashMap<_, _> = new.iter()
            .filter(|path| locust_core::pdf::is_pdf_path(path))
            .filter_map(|path| attachment_source(&folder, path).map(|stamp| (path.clone(), stamp)))
            .collect();
        let jobs = locust_core::pdf::read_attached_pdfs(&folder, &new);
        let images = s.image_cache.clone();
        for job in jobs {
            let folder = folder.clone();
            let sources = sources.clone();
            let images = images.clone();
            std::thread::spawn(move || {
                let Some(reading) = job.join().ok().flatten() else { return };
                let path = reading.pdf.clone();
                if sources.get(&path).is_none_or(|before| attachment_source(&folder, &path).as_ref() != Some(before)) {
                    return;
                }
                let first = reading.pictures.first().cloned();
                crate::pdf_pages_ui::keep(&folder, &path, reading);
                // The image cache wakes the window once the first page decodes.
                if let (Some(images), Some(first)) = (images, first)
                    && let Ok(picture) = crate::workspace_image::workspace_image(&first, &folder, std::slice::from_ref(&folder))
                {
                    let _ = images.file(picture, crate::step_pictures::PICTURE_MAX_HEIGHT, 2.0);
                }
            });
        }
    }
}

fn attachment_source(folder: &std::path::Path, path: &str) -> Option<(std::path::PathBuf, u64, std::time::SystemTime)> {
    let source = std::fs::canonicalize(folder.join(path)).ok()?;
    let meta = std::fs::metadata(&source).ok()?;
    meta.is_file().then_some((source, meta.len(), meta.modified().ok()?))
}

pub(super) fn save_pasted_image(s: &mut State, png: &[u8]) -> Option<String> {
    if png.len() > composer::MAX_PASTED_BYTES {
        s.composer_note = Some("That is too large to paste. Attach it with the + button instead.".into());
        return None;
    }
    let saved = s.data.as_ref().and_then(|store| {
        let dir = store.attachments_dir().ok()?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("paste-{}.png", composer::new_queue_id()));
        std::fs::write(&path, png).ok()?;
        Some(path.to_string_lossy().replace('\\', "/"))
    });
    if saved.is_none() {
        s.composer_note = Some("That picture could not be saved, so it was not attached.".into());
    }
    saved
}

pub(super) fn composer_input_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // The face you are typing to listens (Composer.tsx `type`: faceLife.ts's `noteTyping`).
    if matches!(event.key, Key::Text(_) | Key::Backspace | Key::Delete) {
        s.bot_stage.note_typing();
    }
    // The allow card is the decision (Composer.tsx): Enter must not send the command's name, and Escape is Not now.
    if s.own_commands.ask.is_some() {
        match event.key {
            Key::Escape => {
                crate::own_commands_ui::not_now(s);
                return true;
            }
            Key::Enter if !event.mods.shift => return true,
            _ => return false,
        }
    }
    if s.draft.text.starts_with('!') && event.key == Key::Escape {
        s.draft.replace_text(own_command::leave_command_mode(&s.draft.text));
        return true;
    }
    let slash = slash_choices_now(s);
    let at = at_choices_now(s);
    let key = match event.key {
        Key::Up => composer::ComposerKey::ArrowUp,
        Key::Down => composer::ComposerKey::ArrowDown,
        Key::Enter => composer::ComposerKey::Enter,
        Key::Escape => composer::ComposerKey::Escape,
        Key::Tab => composer::ComposerKey::Tab,
        _ => composer::ComposerKey::Other,
    };
    let mods = composer::KeyMods {
        shift: event.mods.shift,
        ctrl: event.mods.ctrl,
        meta: event.mods.cmd,
        alt: event.mods.alt,
    };
    let action = composer::handle_key(
        key,
        mods,
        &composer::keys::KeyContext {
            composing: false,
            slash_open: !slash.is_empty(),
            slash_len: slash.len(),
            at_open: !at.is_empty(),
            at_len: at.len(),
            running: turn_running(s),
            // Composer.tsx:1565 `!modeOpen && !pickerOpen`: the mode menu, the comparison's included (Composer.tsx:2507),
            // and the picker, the comparison's checklist included (Composer.tsx:2884).
            menu_open: s.model_menu.is_some() || s.mode_menu || crate::compare_view::checklist_open(s),
            value_empty: s.draft.text.is_empty(),
            recalling: s.recall_at >= 0,
            history_len: s.sent_history.len(),
            can_queue: composer_queue_waiting(s) || turn_running(s),
            modes: &["ask", "plan", "accept-edits", "approve-each", "auto"],
        },
    );
    match action {
        composer::KeyAction::Pass => false,
        composer::KeyAction::SlashMove { delta } => {
            let len = slash.len().max(1);
            if delta > 0 {
                s.slash_at = (s.slash_at + 1) % len;
            } else {
                s.slash_at = (s.slash_at + len - 1) % len;
            }
            // Composer.tsx:771–775 scrollIntoView({ block: 'nearest' }).
            // Reveal the actual selected menu row, not its surrounding thread.
            tx.scroll_into_view_in("slash-menu", slash_row_key(s.slash_at));
            true
        }
        composer::KeyAction::SlashChoose => {
            if let Some(cmd) = slash.get(s.slash_at.min(slash.len().saturating_sub(1))) {
                let should_stop = matches!(cmd.action, composer::SlashAction::Stop);
                run_slash_command(s, cmd);
                if should_stop {
                    stop(s);
                }
            }
            true
        }
        composer::KeyAction::SlashDismiss => {
            s.draft.clear();
            true
        }
        composer::KeyAction::AtMove { delta } => {
            let len = at.len().max(1);
            if delta > 0 {
                s.at_at = (s.at_at + 1) % len;
            } else {
                s.at_at = (s.at_at + len - 1) % len;
            }
            true
        }
        composer::KeyAction::AtChoose => {
            if let Some(choice) = at.get(s.at_at.min(at.len().saturating_sub(1))) {
                pick_at_choice(s, choice.clone());
            }
            true
        }
        composer::KeyAction::AtDismiss => {
            s.at_dismissed = Some(s.draft.text.clone());
            true
        }
        composer::KeyAction::HistoryUp => {
            let next = if s.recall_at < 0 {
                s.sent_history.len() as isize - 1
            } else {
                (s.recall_at - 1).max(0)
            };
            s.recall_at = next;
            if let Some(text) = s.sent_history.get(next as usize) {
                s.draft.replace_text(text.clone());
            }
            true
        }
        composer::KeyAction::HistoryDown => {
            let next = s.recall_at + 1;
            if next >= s.sent_history.len() as isize {
                s.recall_at = -1;
                s.draft.clear();
            } else {
                s.recall_at = next;
                if let Some(text) = s.sent_history.get(next as usize) {
                    s.draft.replace_text(text.clone());
                }
            }
            true
        }
        composer::KeyAction::Submit { send_now } => {
            submit_composer(s, tx, send_now);
            true
        }
        composer::KeyAction::StopRun => {
            stop(s);
            true
        }
        composer::KeyAction::CycleMode => {
            cycle_mode(s);
            true
        }
    }
}

/// Shift+Tab on the message box: the mode chip moves to the next mode this teammate's route can run (in the menu's
/// order), Auto only while Settings' Auto switch is on. The mode a turn runs in is the chip's (`composer_mode`).
pub(super) fn cycle_mode(s: &mut State) {
    let target = composer_target(s);
    let Some(teammate) = target.as_ref().map(|target| target.teammate).or_else(|| s.teammates.get(s.selected))
        else { return };
    let runtime = match target.as_ref() {
        // The agent the chip names, whose modes the menu lists.
        Some(target) => crate::thread_view::route_on_the_chip(s, target).0,
        None => composer_pick_for(s, &teammate.id).and_then(|pick| pick.runtime.clone())
            .or_else(|| teammate.runtime.clone())
            .unwrap_or_else(|| default_composer_runtime(s).to_owned()),
    };
    let runtime = runtime.as_str();
    let current = target.as_ref().map(|target| target.mode(s, runtime))
        .unwrap_or_else(|| composer_mode_for(s, page_shown(s)).unwrap_or(&teammate.runs_in).to_owned());
    // Composer.tsx:1558–1559 uses the same policy ceiling for keyboard cycling.
    let policy = locust_core::org_policy::current();
    let usable: Vec<&str> = locust_core::mode_facts::MODE_FACTS
        .iter()
        .map(|f| f.mode)
        .filter(|mode| locust_core::mode_facts::runs_on(mode, runtime))
        .filter(|mode| locust_core::org_policy::mode_allowed(Some(&policy), mode))
        .collect();
    let auto_allowed = s.settings_panel.settings.auto_mode;
    if let Some(next) = composer::shift_tab_mode(&current, &usable, auto_allowed) {
        pick_composer_mode(s, next);
    }
}

/// App.tsx:5127-5136 `askCompare`: the words leave the box once a column has them, and come back with the reason when
/// none would take them.
fn ask_comparison(s: &mut State, typed: &str) {
    if crate::compare_view::file_work_busy(s) { return }
    let (words, files) = crate::page_points_ui::with_points(s, typed, &s.attached);
    let prompt = composer::with_attachments(&words, &files);
    if let Err(why) = crate::compare_view::ask_compare(s, &prompt, typed) {
        s.composer_note = Some(why);
        return;
    }
    // The worker owns this press, its words and attached files until the host answers.
    s.composer_note = None;
    s.draft.clear();
    s.attached.clear();
    s.tagged.clear();
}

/// The same words again from the row that still shows them (Send again, Run it again, Accept edits).
pub(super) fn send_from_its_row(s: &mut State, tx: &mut Tx, words: String) {
    let before = send_away::starts(s);
    send_beside_the_box(s, tx, words);
    if send_away::starts(s) != before { send_away::words_stay_where_pressed(s); }
}

/// Words a button sends for the person (a decision's option, Send again, Run it again), by the message box's own road.
/// What is in the box, and all that waits beside it, is for the person's own next message and stays there. Answers the
/// words when they did not go.
pub(super) fn send_beside_the_box(s: &mut State, tx: &mut Tx, words: String) -> Option<String> {
    // Compare is how the person's own next message goes, never a button's.
    let comparing = std::mem::replace(&mut s.compare.composer_mode, compare_view::CompareComposerMode::Direct);
    if goes_to_the_conversation(s) && composer_queue_waiting(s) && !s.demo && s.own_commands.ask.is_none()
        && !crate::startup_engine_waiting(s)
    {
        // Queued on its own: the box's road would wait for the disk and then empty the box as it stands.
        s.decision_press = None;
        let queued = enqueue_follow_up(s, words.clone(), Vec::new());
        s.compare.composer_mode = comparing;
        return (!queued).then_some(words);
    }
    let draft = std::mem::take(&mut s.draft);
    let files = std::mem::take(&mut s.attached);
    let chips = std::mem::take(&mut s.page_points.chips);
    let chip_notes = std::mem::take(&mut s.page_points.notes);
    let tagged = std::mem::take(&mut s.tagged);
    let (notes_of, notes) = (s.diff_notes.owner.clone(), std::mem::take(&mut s.diff_notes.waiting));
    let commands = terminal_panel::hold_carried(s);
    let editing = s.edit.editing.take();
    // A Scout card waits on the words in the box, never on a button's.
    let card = s.scout.pending_send_card_id.take();
    let off_the_queue = s.off_the_queue;
    s.draft.replace_text(words.clone());
    submit_composer(s, tx, false);
    let went = s.flight.is_some() || s.draft.text.is_empty() || crate::cloud_tasks::starting(s);
    s.draft = draft;
    s.attached = files;
    s.page_points.chips = chips;
    s.page_points.notes = chip_notes;
    s.tagged = tagged;
    s.diff_notes.give_back(notes_of, notes);
    terminal_panel::release_carried(s, commands);
    // `edit_message::sent` lets it go once the other message has landed.
    s.edit.editing = editing;
    s.off_the_queue = off_the_queue;
    s.compare.composer_mode = comparing;
    s.scout.pending_send_card_id = card.filter(|_| !s.draft.text.is_empty());
    if went { return None; }
    if !s.draft.text.is_empty() || !s.attached.is_empty() {
        // The folder question's own Send would take the box as it stands now, which is another message.
        if s.folder_question.take().is_some() {
            s.composer_note = Some("That was not sent. Send one message of your own in this folder first, then press it again.".into());
        }
        s.composer_note.get_or_insert_with(|| "That was not sent. Your own message is still in the box.".into());
    }
    Some(words)
}

/// A card's send has its own prompt, not the visible box's belongings.
/// The existing send receipt owns the card's refusal. Only an existing
/// conversation's direct admission has this synchronous packet handoff.
pub(super) fn submit_card_packet(s: &mut State, tx: &mut Tx, prompt: String, files: Vec<String>, offer_refused_in_empty_box: bool) {
    let had_packet = !s.draft.text.is_empty() || !s.attached.is_empty() || !s.tagged.is_empty()
        || !s.page_points.chips.is_empty() || !s.diff_notes.waiting.is_empty()
        || s.diff_notes.writing.is_some() || s.edit.editing.is_some()
        || !s.terminal.commands.is_empty() || !s.left_out_by_you.is_empty()
        || s.scout.pending_send_card_id.is_some() || s.scout.composer_card.is_some();
    if !composer_preflight(s) {
        if offer_refused_in_empty_box && !had_packet { s.draft.replace_text(prompt); }
        return;
    }
    if s.flight.is_some() || s.sending.is_pending() || turn_running(s) {
        return;
    }
    // The background, maker-cloud and new-folder roads may hold a
    // composer packet beyond this press. Never lend a temporary one to
    // them, or silently turn their chosen route into a local send.
    if !crate::pages::is(s, crate::pages::Page::Conversation)
        || composer_target(s).is_none_or(|t| t.conversation_id().is_none())
        || s.compare.composer_mode != crate::compare_view::CompareComposerMode::Direct
        || crate::compare_view::asked(s).is_some()
        || crate::background_runs::chosen(s) || crate::background_runs::pending(s)
        || (s.cloud.on && crate::claude_cloud_panel::claude_picked(s))
        || (s.cloud.codex.on && crate::cloud_tasks::codex_picked(s))
        || (crate::cloud_window::selected_agent(s).is_some() && crate::cloud_window::use_old_stand_in(s))
        || (s.queue_io.managed() && (s.queue_in_flight.is_some() || s.queue_io.writing()))
    {
        s.composer_note = Some("This action needs the conversation's normal send route.".into());
        return;
    }
    let kept = s.draft.clone();
    let attachments = std::mem::replace(&mut s.attached, files.clone());
    let tagged = std::mem::take(&mut s.tagged);
    let points = std::mem::take(&mut s.page_points);
    let notes = std::mem::take(&mut s.diff_notes.waiting);
    let writing_note = s.diff_notes.writing.take();
    let editing = s.edit.editing.take();
    let commands = std::mem::take(&mut s.terminal.commands);
    let left_out = std::mem::take(&mut s.left_out_by_you);
    let scout_pending = s.scout.pending_send_card_id.take();
    let scout_box = s.scout.composer_card.take();
    let pick = selected_conversation(s).map(|(mate,_)|mate.id.clone())
        .and_then(|id|s.picks.get(&id).cloned().map(|pick|(id,pick)));
    s.draft.replace_text(&prompt);
    if let Some(why) = send_blocked_now(s) {
        s.composer_note = Some(why.into());
    } else {
        let prepared = composer::with_attachments(&prompt, &files);
        s.draft.replace_text(prepared);
        crate::send_with_draft(s, tx, Some(composer::BoxDraft { words: prompt, files, why: None }));
    }
    let admitted = s.flight.is_some();
    if admitted { crate::send_away::keep_box_on_refusal(s); }
    if admitted || had_packet || !offer_refused_in_empty_box { s.draft = kept; }
    s.attached = attachments;
    s.tagged = tagged;
    s.page_points = points;
    s.diff_notes.waiting = notes;
    s.diff_notes.writing = writing_note;
    s.edit.editing = editing;
    s.terminal.commands = commands;
    s.left_out_by_you = left_out;
    s.scout.pending_send_card_id = scout_pending;
    s.scout.composer_card = scout_box;
    if let Some((id,pick)) = pick { s.picks.insert(id,pick); }
}

pub(super) fn submit_composer(s: &mut State, tx: &mut Tx, send_now: bool) {
    // A send from the box is the box's: the card's press, if any, is set again by the card after this returns.
    s.decision_press = None;
    if crate::cloud_window::pending_here(s) || crate::named_project_send::unknown_here(s).is_some() { return; }
    // Nothing goes while the allow card waits (Composer.tsx `submit`'s `commandAsk !== undefined`).
    if s.demo || s.own_commands.ask.is_some() {
        return;
    }
    if crate::reference_chips::pending_here(s) {
        s.composer_note = Some(crate::reference_chips::WAIT_FOR_REFERENCES.into());
        return;
    }
    if s.terminal.catchup.is_pending() {
        s.composer_note = Some("Reading terminal turns…".into());
        return;
    }
    let typed = s.draft.text.trim().to_owned();
    if typed.eq_ignore_ascii_case("/setup") {
        s.draft.clear();
        crate::setup_card::open_from_composer(s);
        return;
    }
    let lower = typed.to_ascii_lowercase();
    if lower == "/tune" || lower.starts_with("/tune ") {
        let seed = typed.get(5..).map(str::trim).unwrap_or("").to_owned();
        s.draft.clear();
        crate::tune_teammate::open_from_composer(s);
        if !seed.is_empty()
            && let Some(card) = s.tune_card.as_mut()
        {
            card.ask.replace_text(seed);
        }
        return;
    }
    if typed.is_empty() && s.attached.is_empty() && !carries_more(s) {
        if let Some(why) = send_blocked_now(s) {
            s.composer_note = Some(why.to_owned());
        }
        return;
    }
    if own_command::bang(&s.draft.text).is_some() {
        terminal_panel::run_command(s);
        return;
    }
    // No message, comparison, cloud or queued send gets a guessed owner.
    // The draft and its files remain in the box until the choice has landed.
    if crate::startup_engine_waiting(s) {
        s.composer_note = Some(locust_core::engine_api::OWNER_UNKNOWN.into());
        return;
    }
    // App.tsx:5127-5136: every column of the comparison on screen gets it, before any other way to send.
    if crate::compare_view::asked(s).is_some() {
        ask_comparison(s, &typed);
        return;
    }
    crate::compare_view::leave_kept(s);
    if crate::cloud_window::choice_unknown(s) {
        s.composer_note = Some(crate::cloud_window::CHOICE_UNKNOWN.into());
        return;
    }
    // Cloud's exact box belongs to its preparation request until it answers.
    if crate::cloud_window::pending_here(s) || (crate::cloud_window::use_old_stand_in(s) && crate::cloud_window::submit(s, &typed)) {
        return;
    }
    if crate::background_runs::pending(s) {
        s.composer_note = Some("Your background turn is still starting. Send this in a moment.".into());
        return;
    }
    if crate::background_runs::send(s, tx, &typed) {
        return;
    }
    if crate::claude_cloud_panel::send(s, &typed) {
        return;
    }
    if crate::cloud_tasks::send(s, &typed) {
        return;
    }
    let here_is_running = queue_on_screen_running(s);
    if composer_queue_waiting(s) {
        // Queued, it would go as a plain follow-up and start nothing again.
        if crate::edit_message::for_send(s).is_some() {
            s.composer_note = Some("Not sent: another turn is running here. Send your edit when it ends.".into());
            return;
        }
        if crate::cloud_window::selected_agent(s).is_some() && !s.queue_io.managed() {
            s.composer_note = Some("Wait until this cloud turn has finished before sending again.".into());
            return;
        }
        // A queued message carries the parts pointed at too; they leave the box only once it is queued.
        let (queued, attached) = crate::page_points_ui::with_points(s, &typed, &s.attached);
        if queue_front(s).is_some() { return; }
        let (notes_of, notes) = (s.diff_notes.owner.clone(), if notes_go_along(s) { s.diff_notes.waiting.clone() } else { Vec::new() });
        let queued = locust_core::diff_notes::with_diff_notes(&queued, &notes);
        if s.queue_io.managed() {
            queue_io::enqueue(s, queued, attached, typed, here_is_running, send_now, (notes_of, notes));
            return;
        }
        let issue = crate::issue_list::staged_for(s, &typed).map(|issue| issue.to_json());
        if !enqueue_follow_up_with_issue(s, queued, attached, issue) { return; }
        s.diff_notes.went(notes_of.as_ref(), &notes);
        crate::tag_send::send_tags(s, &composer::with_attachments(&typed, &s.attached));
        crate::page_points_ui::sent(s);
        s.draft.clear();
        s.attached.clear();
        s.tagged.clear();
        if send_now && here_is_running {
            s.queue_send_now = queue_front(s).map(|row|(row.key,row.id));
            stop(s);
            // Queued send after stop is drained in poll when the turn ends.
        } else if here_is_running {
            // SENT WHILE IT WORKS (App.tsx@3dd0bca:11169-11174): Enter gives words to the running turn on screen where
            // it takes them at its next step; a file, a command, or a run that cannot take one stays queued.
            steer_queued_now(s);
        }
        return;
    }
    if send_blocked_now(s).is_some() || !can_send(s) {
        if let Some(why) = send_blocked_now(s) {
            s.composer_note = Some(why.to_owned());
        } else if !s.route_can_run {
            s.composer_note = Some(
                "Locust cannot run that AI agent fully yet, so it cannot start here. Pick another model."
                    .into(),
            );
        } else if s.nothing_installed || !selected_ready_now(s) {
            s.composer_note = Some(
                "No AI agent on this machine can start yet. Settings lists what to install.".into(),
            );
        }
        return;
    }
    // Paste and Return can reach this frame after the window's folder-line poll.
    // Resolve the person's named project before checking the folder caution or
    // preparing the prompt, as the Electron start handler does (index.ts:10262–10279).
    if s.compare.composer_mode == compare_view::CompareComposerMode::Direct {
        crate::folder_line_pick::poll(s, tx);
    }
    if crate::named_project_send::hold(s, &typed, send_now) { return; }
    if crate::folder_confirmation::hold_send(s) {
        return;
    }
    if s.queue_io.managed() && (s.queue_in_flight.is_some() || s.queue_io.writing()) { return; }
    if s.sent_history.last().map(String::as_str) != Some(typed.as_str()) && !typed.is_empty() {
        s.sent_history.push(typed.clone());
        if s.sent_history.len() > 50 {
            s.sent_history.remove(0);
        }
    }
    s.recall_at = -1;
    // App.tsx / Composer.tsx hand back the original words and files, never the
    // prepared prompt with its attachment and page-point blocks.
    let words = if s.compare.composer_mode == compare_view::CompareComposerMode::Direct {
        typed.clone() // Composer.tsx:1255,1332 hands back the trimmed typed words.
    } else {
        s.draft.text.clone() // Keep Compare's separate launch-refusal contract.
    };
    let original = composer::BoxDraft { words, files: s.attached.clone(), why: None };
    // The parts pointed at in the browser go with this message, after the person's words (PagePointChips).
    let typed = crate::page_points_ui::take_into(s, &typed);
    s.draft
        .replace_text(composer::with_attachments(&typed, &s.attached));
    crate::tag_send::send_tags(s, &s.draft.text.clone());
    s.tagged.clear();
    s.off_the_queue = false;
    // A managed queue keeps its acknowledgement until the host answers. The
    // synchronous compatibility path still discards an orphaned queue marker
    // before the person's own send (as it did before queue I/O was managed).
    if !s.queue_io.managed() { s.queue_in_flight = None; }
    s.queue_originals.clear();
    crate::send_with_draft(s, tx, Some(original));
    // Still here: nothing was started, so the parts are in the box again.
    let going = std::mem::take(&mut s.page_points.going);
    if s.compare.composer_mode == compare_view::CompareComposerMode::Direct { crate::page_points_ui::put_back(s, going); }
}

pub(super) fn queue_phase(s: &State) -> &'static str {
    if let Some(pane) = &s.ledger {
        // The worker is moved out of the pane during a poll. The selected thread's
        // last accepted snapshot, not the worker's presence, says how its tip ended.
        if pane.snapshot.running || pane.after_tip.is_some() || pane.loading {
            return "running";
        }
        if pane.snapshot.interrupted {
            return "interrupted";
        }
        if pane.snapshot.failed {
            return "failed";
        }
        match &pane.snapshot.run_end {
            Some(ledger::RunEnd::Completed) => return "completed",
            Some(ledger::RunEnd::Failed { .. }) => return "failed",
            Some(ledger::RunEnd::Cancelled) => return "cancelled",
            None => {}
        }
        return pane.worker.as_ref().map_or("unknown", |w| w.tip_phase());
    }
    if matches!(s.status_tone, StatusTone::Red) {
        "failed"
    } else {
        "completed"
    }
}

pub(super) fn press_queue_send(s: &mut State, tx: &mut Tx, key: &str, id: &str, stop_now: bool) {
    if crate::startup_engine_waiting(s) {
        s.composer_note = Some(locust_core::engine_api::OWNER_UNKNOWN.into());
        return;
    }
    if s.queue_io.blocked() || s.queue_in_flight.is_some()
        || !crate::send_away::owns_queue(s)
        || queue_key_now(s).as_deref() != Some(key)
        || !queue_front(s).is_some_and(|row| row.key == key && row.id == id)
        || (stop_now && !queue_on_screen_running(s))
    {
        return;
    }
    if crate::send_away::holds_queue(s, key) {
        // Armed now, it would go by itself if the send it waits for were refused.
        s.composer_note = Some("The message before this one has not been answered yet. This one waits for it.".into());
        return;
    }
    if let Some(front) = queue_front(s) && let Err(why) = crate::cloud_window::queue_admission(s, &front) { s.composer_note = Some(why); return; }
    s.queue_send_now = Some((key.to_owned(),id.to_owned()));
    if stop_now { stop(s); } else { drain_queue_after_turn(s, tx); }
}

/// Send now on a queued message that cannot go until the person changes something says why and lets go of the press:
/// left armed, the message would go by itself whenever that changed. A passing wait keeps it, as its words promise.
/// Called with the queued words in the box.
fn disarm_blocked_send(s: &mut State, key: &str, forced: bool) {
    let looking = s.settings_panel.agents.is_none() && s.settings_panel.agents_job.is_pending();
    let lasting = s.nothing_installed || native_blocked(s) || !s.route_can_run || (!looking && !selected_ready_now(s));
    if forced && lasting && s.queue_send_now.as_ref().is_some_and(|(armed, _)| armed == key) {
        s.queue_send_now = None;
        s.composer_note = send_blocked_now(s).map(str::to_owned);
    }
}

pub(super) fn drain_queue_after_turn(s: &mut State, tx: &mut Tx) {
    read_app_queue(s);
    if s.queue_io.blocked() || s.queue_in_flight.is_some() { return; }
    // A Send now still out: its rows are off the queue until the run answers, and nothing behind them goes first.
    settle_steer(s);
    if crate::startup_engine_waiting(s) { return; }
    if s.steering.is_pending() || s.queue_io.blocked() {
        return;
    }
    let Some(key) = queue_key_now(s) else {
        return;
    };
    let front = composer::queued_in(&s.queue_rows, Some(&key))
        .first()
        .map(|r| (*r).clone());
    let Some(front) = front else {
        if s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
        return;
    };
    let forced = s.queue_send_now.as_ref().is_some_and(|(armed,id)|armed==&key&&id==&front.id);
    if !forced&&s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
    let (waiting_run, verdict) = queue_verdict_for(s, &front);
    if waiting_run || turn_running(s) || (!forced && !matches!(verdict, composer::QueuedVerdict::Send)) {
        return;
    }
    // Refused as busy a moment ago: not before its retry time, and the window looks again then.
    if let Some(wait) = front.retry_at.and_then(|at| at.checked_sub(epoch_ms())).filter(|wait| *wait > 0) {
        tx.wake_after(std::time::Duration::from_millis(wait));
        return;
    }
    if crate::cloud_window::queue_admission(s, &front).is_err() { return; }
    if front.cloud_runtime.is_some() && !s.queue_io.managed() { return; }
    let (going, rest) = composer::take_next(&s.queue_rows, &key);
    let Some(mut going) = going else {
        return;
    };
    if s.queue_io.managed() {
        queue_io::send_row(s, key, going, rest, forced);
        return;
    }
    // A folded row can exceed the size of one saved row. Do not remove the originals when the flight slot could
    // not put that fold back safely. Recovering every original row across the acknowledgement needs a wider change.
    if composer::queue_store::serialize_queued(std::slice::from_ref(&going)).is_err() {
        if s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
        if let Some(front) = s.queue_rows.iter_mut().find(|row| row.key == key) {
            front.held = Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into());
        }
        s.queue_error = Some("These queued messages cannot be sent together. Edit them to send smaller messages. Nothing was sent.".into());
        return;
    }
    let draft = s.draft.text.clone();
    s.draft
        .replace_text(composer::with_attachments(&going.text, &going.attachments));
    if !can_send(s) || s.compare.composer_mode != compare_view::CompareComposerMode::Direct
        || crate::folder_confirmation::hold_send(s)
    {
        disarm_blocked_send(s, &key, forced);
        s.draft.replace_text(draft);
        return;
    }
    let before = std::mem::replace(&mut s.queue_rows, rest);
    if !persist_queue(s) {
        s.queue_rows = before;
        // A failed removal consumed the button press, not the row. Fixing the disk must not send it.
        if s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
        if let Some(front) = s.queue_rows.iter_mut().find(|row| row.key == key) {
            front.held = Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into());
        }
        s.draft.replace_text(draft);
        return;
    }
    // Remove durably BEFORE dispatch. An explicit Send that wasn't acknowledged is offered back held.
    // A fresh automatic send explicitly refused as busy still uses the existing retry backoff.
    if s.queue_send_now.as_ref().is_some_and(|(armed,_)|armed==&key){s.queue_send_now=None;}
    if forced {
        going.held = Some(QUEUED_SEND_NOT_ACKNOWLEDGED.into());
    }
    s.queue_in_flight = Some(going);
    send(s, tx);
    if s.flight.is_none() {
        s.queue_in_flight = None;
    }
    s.draft.replace_text(draft);
}

#[cfg(test)]
#[path = "queued_busy_waits_tests.rs"]
mod queued_busy_waits_tests;

#[cfg(test)]
#[path = "mode_cycle_tests.rs"]
mod mode_cycle_tests;

#[cfg(test)]
#[path = "composer_counts_tests.rs"]
mod composer_counts_tests;

#[cfg(test)]
#[path = "queued_conversation_owner_tests.rs"]
mod queued_conversation_owner_tests;

#[cfg(test)]
#[path = "queue_durability_tests.rs"]
mod queue_durability_tests;

#[cfg(test)]
#[path = "blockers1_pdf_attach_tests.rs"]
mod blockers1_pdf_attach_tests;

#[cfg(test)]
#[path = "restored_queue_window_persistence_tests.rs"]
mod restored_queue_window_persistence_tests;

/// How often the window looks again at what apps queued while a turn works.
const APP_QUEUE_LOOK: std::time::Duration = std::time::Duration::from_secs(1);

/// The turn on screen, when it takes a message at its next step now: the mission to give it to (App.tsx@3dd0bca:
/// 7396-7405 `steerableKey`, and :11199, `queueKey === steerableKey && queueKey === liveOnScreen`).
pub(super) fn steerable_now(s: &State) -> Option<String> {
    if crate::cloud_window::selected_agent(s).is_some()
        || queue_front(s).is_some_and(|r| r.cloud_runtime.is_some()
            || matches!(r.held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE|composer::queue::QUEUE_EDIT_RECOVERY_NOTE))) { return None; }
    let pane = s.ledger.as_ref().filter(|pane| pane.snapshot.running)?;
    if pane.conversation.conversation_id.is_none() || pane.conversation.conversation_id != queue_key_now(s) {
        return None;
    }
    let tip = pane.snapshot.tip.as_str();
    crate::drawn_engine_presentation(s).is_some_and(|known| known.takes_mid_turn(tip)).then(|| tip.to_owned())
}

/// Send now on the queued card (App.tsx@3dd0bca:11202-11216): off the queue FIRST, so the run ending meanwhile cannot
/// also send it as the next turn, then given to the running turn. Only words go (`steerInto`, :7383-7394): a file or
/// a slash command stays queued. True when it went to the run.
pub(super) fn steer_queued_now(s: &mut State) -> bool {
    if crate::startup_engine_waiting(s) { return false; }
    if s.steering.is_pending() || s.queue_io.blocked() {
        return false;
    }
    let (Some(mission), Some(key)) = (steerable_now(s), queue_key_now(s)) else {
        return false;
    };
    let own: Vec<composer::QueuedRow> = composer::queued_in(&s.queue_rows, Some(&key)).into_iter().cloned().collect();
    let folded = composer::queue::combine_queued(&own);
    let Some(going) = folded.first().cloned() else {
        return false;
    };
    if !going.attachments.is_empty() || going.text.trim().is_empty() || going.text.trim_start().starts_with('/') {
        return false;
    }
    let went: Vec<composer::QueuedRow> = own[..own.len() - (folded.len() - 1)].to_vec();
    if s.queue_io.managed() { return queue_io::steer_row(s,mission,going.text,went); }
    let before = s.queue_rows.clone();
    s.queue_rows.retain(|row| !went.iter().any(|w| w.id == row.id));
    if !persist_queue(s) {
        s.queue_rows = before;
        return false;
    }
    start_steering(s,mission,going.text,went);
    true
}

fn start_steering(s:&mut State,mission:String,text:String,went:Vec<composer::QueuedRow>) {
    let message_id = format!("steer_{}", composer::new_queue_id());
    s.steering.request((mission, text, message_id, went), |(mission, text, message_id, went): (String, String, String, Vec<composer::QueuedRow>)| {
        // The receiver validates the live mission and current steer capability
        // in the same request (mid_turn::steer_message). The painted snapshot
        // is not admission, and a refusal restores the exact queue rows.
        let given = locust_core::engine_api::api().steer_message(&mission, &text, "person", &message_id);
        (went, given)
    });
}

/// A Send now's answer. Refused, its rows go back at the front, still waiting, as they were (App.tsx@3dd0bca:11214).
/// Native's durable queue additionally keeps an unknown delivery held, never an automatic retry.
pub(super) fn settle_steer(s: &mut State) -> bool {
    let Some((went, given)) = s.steering.take() else {
        return false;
    };
    if s.queue_io.managed() {
        queue_io::steer_returned(s,went,given);
    } else if given == locust_core::mid_turn::Given::Refused {
        let mut rows = went;
        rows.append(&mut s.queue_rows);
        s.queue_rows = rows;
        persist_queue(s);
    }
    true
}

/// What apps queued while a turn works, read again at most once a second while there is a turn or a row to show
/// (the host's app-queue update, App.tsx@3dd0bca:3431 and :7407-7413).
fn read_app_queue(s: &mut State) {
    if let Some(read) = s.app_queue_job.take() {
        if let Ok(rows) = read {
            s.app_queued = rows;
        }
    }
    let Some(store) = s.data.as_ref() else {
        return;
    };
    if !(turn_running(s) || !s.app_queued.is_empty()) || s.app_queue_job.is_pending() {
        return;
    }
    if s.app_queue_read.is_some_and(|at| at.elapsed() < APP_QUEUE_LOOK) {
        return;
    }
    s.app_queue_read = Some(std::time::Instant::now());
    s.app_queue_job.request(store.root().to_path_buf(), |root| locust_core::app_queue::AppQueue::at(&root).list());
}

/// The app rows for the conversation the box shows the queue of: queued under its id or one of its turns'
/// (App.tsx@3dd0bca:7467, `(row.turnId ?? row.conversationId) === queueMissionId`).
pub(super) fn app_queued_here(s: &State) -> Vec<locust_core::app_queue::Row> {
    let Some(key) = queue_key_now(s) else {
        return Vec::new();
    };
    let turns: Vec<&str> = s.ledger.as_ref().filter(|pane| pane.conversation.conversation_id.as_deref() == Some(key.as_str()))
        .map(|pane| pane.snapshot.turn_metas.iter().map(|m| m.mission_id.as_str()).chain([pane.snapshot.tip.as_str()]).collect())
        .unwrap_or_default();
    s.app_queued.iter().filter(|row| row.conversation_id == key || turns.contains(&row.conversation_id.as_str())).cloned().collect()
}

/// Discard on an app's queued row (Composer.tsx@3dd0bca:2009-2013, `removeAppQueued`): out of the file, then the card.
pub(super) fn discard_app_queued(s: &mut State, id: &str) -> bool {
    let Some(store) = s.data.as_ref() else {
        return false;
    };
    // Electron says nothing when it fails (`void ...removeAppQueued`): the row stays, as the file does.
    let Ok(removed) = locust_core::app_queue::AppQueue::at(store.root()).remove(id) else { return false };
    s.app_queued.retain(|row| row.id != id);
    if !removed {
        s.composer_note = Some("That message had already left the queue, so it was not discarded. It may have been sent.".into());
    }
    removed
}

#[cfg(test)]
#[path = "a_message_sent_while_it_works_tests.rs"]
mod a_message_sent_while_it_works_tests;

#[cfg(test)]
mod page_draft_tests {
    use super::*;

    // case: App.tsx composerDraftKey distinguishes a shown conversation from the new box
    #[test]
    fn home_and_the_shown_conversation_keep_their_own_drafts() {
        let mut s = State::default();
        crate::scenes::team_scene(&mut s);
        s.conversations.get_mut("codec").unwrap().conversation_id = Some("old-conversation".into());
        s.draft.replace_text("A follow-up.");
        pages::show(&mut s, pages::Page::Home);
        assert_eq!(conversation_draft_key(&s).as_deref(), Some("pending:@ledger"));
        assert_eq!(s.draft.text, "");
        s.draft.replace_text("A new message.");
        pages::show(&mut s, pages::Page::Conversation);
        assert_eq!(s.draft.text, "A follow-up.");
        pages::show(&mut s, pages::Page::Home);
        assert_eq!(s.draft.text, "A new message.");
    }

    #[test]
    fn a_model_picked_on_one_page_stays_that_pages_and_never_reaches_another() {
        let pick = |model: &str| TurnPick { model: model.into(), effort: None, runtime: None, account: None };
        let mut s = State::default();
        crate::scenes::team_scene(&mut s);
        pages::show(&mut s, pages::Page::Home);
        crate::pick_composer_model(&mut s, "codec", pick("home-model"));
        pages::show(&mut s, pages::Page::Board);
        assert_eq!(crate::composer_pick_for(&s, "codec"), None, "the Board's box starts with no pick of its own");
        crate::pick_composer_model(&mut s, "codec", pick("board-model"));
        assert_eq!(crate::composer_pick_for(&s, "codec").map(|p| p.model.as_str()), Some("board-model"));
        pages::show(&mut s, pages::Page::Home);
        assert_eq!(crate::composer_pick_for(&s, "codec").map(|p| p.model.as_str()), Some("home-model"));
        pages::show(&mut s, pages::Page::Conversation);
        assert_eq!(crate::composer_pick_for(&s, "codec"), None, "a page's pick never becomes the conversation's");
    }
}

#[cfg(test)]
#[path = "home_composer_placeholder_tests.rs"]
mod home_composer_placeholder_tests;

#[cfg(test)]
#[path = "first_theme_tests.rs"]
mod first_theme_tests;

#[cfg(test)]
#[path = "conversation_attachment_tests.rs"]
mod conversation_attachment_tests;

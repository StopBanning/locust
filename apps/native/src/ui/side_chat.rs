//! Ask about a selection (`SelectionAsk.tsx`) and the read-only side chat (`SideChat.tsx`).

use super::*;
use locust_core::{
    approval::{Decision, Mode, Request},
    engine_api::api,
    native::{Origin, Send},
    side_question::can_fork_runtime,
};
use serde_json::json;

/// A quote longer than this is cut, and says so: the box is for a message, not a copy of the reply.
pub const MAX_QUOTE: usize = 1_500;

/// Format selected reply words as a Markdown blockquote, matching Electron `SelectionAsk.tsx:quoteOf`.
pub fn quote_of(text: &str) -> String {
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut flat = String::with_capacity(norm.len());
    let mut newlines = 0usize;
    for ch in norm.chars() {
        if ch == '\n' {
            newlines += 1;
            if newlines <= 2 {
                flat.push(ch);
            }
        } else {
            newlines = 0;
            flat.push(ch);
        }
    }
    let flat = flat.trim();
    let cut = if flat.encode_utf16().count() <= MAX_QUOTE {
        flat.to_owned()
    } else {
        let mut units = 0usize;
        let mut end = 0usize;
        for (idx, ch) in flat.char_indices() {
            let len = ch.len_utf16();
            if units + len > MAX_QUOTE - 1 {
                break;
            }
            units += len;
            end = idx + ch.len_utf8();
        }
        format!("{}\u{2026}", flat[..end].trim_end())
    };
    cut.split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionAskState {
    pub scope: String,
    pub text: String,
}

pub struct SideTurn {
    pub mission_id: String,
    pub prompt: String,
    pub items: Vec<ledger::Item>,
    pub phase: String,
    pub error: Option<String>,
    read_ledger: bool,
    last_at: Option<String>,
}

pub struct SideChatState {
    pub of: String,
    pub runtime: String,
    pub model: String,
    pub raw_model: Option<String>,
    pub teammate: Teammate,
    pub turns: Vec<SideTurn>,
    ledger_reader: crate::compare_view::PanelLedgerReader,
    pub draft: TextEdit,
    pub problem: Option<String>,
    // A Stop refusal belongs to the run (App.tsx:6373), not the draft.
    stop_refusal: Option<(String, String)>,
    pub approvals: Vec<Request>,
    // A delivered card stays gone while the last known engine snapshot still
    // contains it. Only a newer, known absence releases this suppression.
    delivered_replies: std::collections::HashSet<(String, String)>,
    pub asking: bool,
    // A drawn form owns one request even if it fails before the next frame.
    ask_generation: u64,
    edit_revision: u64,
    ask_job: rune::Latest<AskAnswer>,
    mount: Arc<()>,
}

const GOING: &[&str] = &["starting", "running", "cancelling"];
const ENDED: &[&str] = &["completed", "failed", "cancelled"];

pub fn is_going(phase: &str) -> bool {
    GOING.contains(&phase)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunLike {
    pub phase: String,
    pub data_run_id: Option<String>,
}

/// Filter approval cards against known runs so finished, failed, or cancelled runs drop their cards.
///
/// Returns `None` when every card stays so UI state does not churn; returns `Some(kept)` when one or
/// more cards belong to an ended run (`completed`, `failed`, or `cancelled`).
pub fn approvals_of_live_runs(
    approvals: &[Request],
    runs: &HashMap<String, RunLike>,
) -> Option<Vec<Request>> {
    let kept: Vec<Request> = approvals
        .iter()
        .filter(|approval| {
            let run = runs.get(&approval.mission_id).or_else(|| {
                runs.values().find(|entry| {
                    entry.data_run_id.as_deref() == Some(approval.mission_id.as_str())
                })
            });
            run.is_none_or(|r| !ENDED.contains(&r.phase.as_str()))
        })
        .cloned()
        .collect();
    if kept.len() == approvals.len() {
        None
    } else {
        Some(kept)
    }
}

pub fn can_open(runtime: Option<&str>, conversation_id: Option<&str>) -> bool {
    conversation_id.is_some_and(|id| !id.is_empty())
        && runtime.is_some_and(can_fork_runtime)
}

/// The displayed run, not a newer teammate selection (Electron App.tsx:8836–8844).
/// A native ledger can still be loading; preserve the former pick fallback until there is a record.
fn side_route(s: &State) -> Option<(&Teammate, String, Option<String>, Option<String>)> {
    let (teammate, conversation) = selected_conversation(s)?;
    let of = s.ledger.as_ref().map(|pane| pane.snapshot.tip.as_str())
        .filter(|tip| !tip.is_empty()).or(conversation.conversation_id.as_deref())?;
    let recorded = s.ledger.as_ref().and_then(|pane| pane.snapshot.turn_metas.iter()
        .find(|meta| meta.mission_id == of && !meta.runtime.is_empty()));
    if let Some(meta) = recorded {
        let model = if meta.model.is_empty() { "account-default" } else { &meta.model };
        return Some((teammate, of.to_owned(), Some(meta.runtime.clone()), Some(model.to_owned())));
    }
    let pick = s.picks.get(&teammate.id);
    let runtime = pick.and_then(|pick| pick.runtime.clone()).or_else(|| teammate.runtime.clone());
    let model = pick.map(|pick| pick.model.clone()).or_else(|| teammate.model.clone());
    Some((teammate, of.to_owned(), runtime, model))
}

fn can_open_for_state(s: &State) -> bool {
    side_route(s).is_some_and(|(_, of, runtime, _)| can_open(runtime.as_deref(), Some(&of)))
}

pub(super) fn open_from_state(s: &mut State) {
    let Some((teammate, of, runtime, raw_model)) = side_route(s) else { return };
    let Some(runtime) = runtime.filter(|runtime| can_fork_runtime(runtime)) else { return };
    let teammate = teammate.clone();
    let model = raw_model.as_deref().filter(|model| !model.is_empty())
        .map(|model| locust_core::teammate_tooltip::route_model_name(&runtime, model))
        .unwrap_or_else(|| "this model".into());
    if let Some(existing) = s.side_chat.as_mut().filter(|c| c.of == of) {
        existing.draft.focused = true;
        return;
    }
    close(s);
    let mut draft = TextEdit::new("");
    draft.focused = true;
    s.side_chat = Some(SideChatState {
        of,
        runtime,
        model,
        raw_model,
        teammate: teammate.clone(),
        turns: Vec::new(),
        ledger_reader: {
            let reader = crate::compare_view::PanelLedgerReader::default();
            if let Some(waker) = s.send_waker.clone() { reader.set_waker(waker); }
            reader
        },
        draft,
        problem: None,
        stop_refusal: None,
        approvals: Vec::new(),
        delivered_replies: Default::default(),
        asking: false,
        ask_generation: 0,
        edit_revision: 0,
        ask_job: s.sending.sibling(),
        mount: Arc::new(()),
    });
}

/// App.tsx:2109 hides the panel without invoking SideChat's explicit Close and Stop (:11443–11449).
pub(super) fn hide(s: &mut State) {
    s.side_question_answers.clear();
    s.side_chat = None;
}

pub(super) fn close(s: &mut State) {
    s.side_question_answers.clear();
    let Some(side) = s.side_chat.take() else {
        return;
    };
    // App.tsx:11337–11344 starts the Stop requests, then closes without
    // waiting. These slots are owned by the window, not the discarded panel.
    for turn in &side.turns {
        if is_going(&turn.phase) {
            request_stop(s, side.mount.clone(), turn.mission_id.clone());
        }
    }
}

const SIDE_NOT_READY: &str = "Locust is not ready yet. Nothing was asked.";
const SIDE_ASK_FAILED: &str = "The question could not be asked. The conversation is unchanged, and nothing was sent.";

#[derive(Clone)]
struct AskEngine(Option<Arc<dyn locust_core::engine_api::EngineApi>>);

impl AskEngine {
    fn from_state(s: &State) -> Option<Self> {
        #[cfg(test)]
        if let Some(engine) = &s.side_question_engine {
            return Some(Self(Some(engine.clone())));
        }
        s.engine.map(|_| Self(None))
    }

    fn get(&self) -> &dyn locust_core::engine_api::EngineApi {
        match &self.0 {
            Some(engine) => engine.as_ref(),
            None => api(),
        }
    }
}

/// A new side copy belongs to the panel that asked for it. If that panel is closed before the
/// job lands, stop the new copy even though it never became a displayed turn.
struct PendingCopy {
    engine: AskEngine,
    mission: Option<String>,
}

impl Drop for PendingCopy {
    fn drop(&mut self) {
        if let Some(mission) = self.mission.take() {
            let engine = self.engine.clone();
            std::thread::spawn(move || { let _ = engine.get().stop(&mission); });
        }
    }
}

struct AskAnswer {
    question: String,
    edit_revision: u64,
    result: Result<PendingCopy, String>,
}

pub(super) fn send(s: &mut State) {
    let engine = AskEngine::from_state(s);
    let Some(side) = s.side_chat.as_mut() else {
        return;
    };
    let question = side.draft.text.trim().to_owned();
    let answering = side.turns.last().is_some_and(|t| is_going(&t.phase));
    if question.is_empty() || side.asking || answering {
        return;
    }
    side.ask_generation = side.ask_generation.wrapping_add(1);
    side.problem = None;
    let Some(engine) = engine else {
        side.problem = Some(SIDE_NOT_READY.into());
        return;
    };
    side.asking = true;
    let edit_revision = side.edit_revision;
    let of = side
        .turns
        .last()
        .map(|t| t.mission_id.clone())
        .unwrap_or_else(|| side.of.clone());
    let question_num = side.turns.len() + 1;
    let mut teammate = side.teammate.clone();
    teammate.runtime = Some(side.runtime.clone());
    let job = Send {
        teammate,
        conversation: None,
        prompt: question.clone(),
        model: side
            .raw_model
            .clone()
            .filter(|m| !m.is_empty() && m != "account-default"),
        effort: None,
    };
    let origin = Origin {
        mode: Some(Mode::Ask),
        folder: None,
        started_by: Some(json!({
            "kind": "side",
            "of": of,
            "question": question_num,
        })),
        runtime: Some(side.runtime.clone()),
        account: None,
        reference_ids: None,
        slot: None,
        ..Default::default()
    };
    // App.tsx:11315–11325 and SideChat.tsx:75–86: the request can wait without holding the window.
    side.ask_job.request((question, job, origin), move |(question, job, origin)| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.get().send(job, origin)))
            .unwrap_or_else(|_| Err(SIDE_ASK_FAILED.into()))
            .map(|started| PendingCopy { engine, mission: Some(started.conversation_id) });
        AskAnswer { question, edit_revision, result }
    });
}

fn hear_ask(side: &mut SideChatState, store: Option<&locust_core::store::Store>) -> bool {
    let Some(answer) = side.ask_job.take() else { return false };
    side.asking = false;
    match answer.result {
        Ok(mut copy) => {
            let mission_id = copy.mission.take().expect("returned copy has its mission");
            side.turns.push(SideTurn {
                mission_id,
                prompt: answer.question,
                items: Vec::new(),
                phase: "running".into(),
                error: None,
                read_ledger: store.is_some(),
                last_at: None,
            });
            if side.edit_revision == answer.edit_revision { side.draft.clear(); }
        }
        Err(why) => side.problem = Some(why),
    }
    true
}

pub(super) struct StopJob {
    mount: Arc<()>,
    mission: String,
    answer: Latest<Option<Result<String, String>>>,
}

fn request_stop(s: &mut State, mount: Arc<()>, mission: String) {
    let engine = AskEngine::from_state(s).unwrap_or(AskEngine(None));
    // A sibling inherits the send worker's own pool and the window waker.
    // The slot stays alive even when Hide discards its panel before dispatch.
    let answer = s.sending.sibling();
    answer.request(mission.clone(), move |id| {
        // Electron's rejected Promise is silent. A panic never escapes the
        // worker or retries an operation whose outcome is unknown.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.get().stop(&id))).ok()
    });
    s.side_stop_jobs.push(StopJob { mount, mission, answer });
}

pub(super) fn stop_latest(s: &mut State) {
    let Some(side) = s.side_chat.as_mut() else { return };
    let Some(latest) = side.turns.last_mut() else { return };
    if !is_going(&latest.phase) || latest.phase == "cancelling" {
        return;
    }
    // App.tsx:6367–6374 marks cancelling before asking the host.
    latest.phase = "cancelling".into();
    latest.error = None;
    side.stop_refusal = None;
    let mount = side.mount.clone();
    let mission = latest.mission_id.clone();
    request_stop(s, mount, mission);
}

fn poll_stops(s: &mut State) -> bool {
    let mut landed = Vec::new();
    s.side_stop_jobs.retain(|job| {
        if job.answer.is_pending() {
            true
        } else {
            if let Some(answer) = job.answer.take() {
                landed.push((job.mount.clone(), job.mission.clone(), answer));
            }
            false
        }
    });
    let mut changed = false;
    for (mount, mission, answer) in landed {
        let Some(Err(why)) = answer else { continue };
        let Some(side) = s.side_chat.as_mut().filter(|side| Arc::ptr_eq(&side.mount, &mount)) else { continue };
        // A completed run cannot be brought back by a late Stop refusal,
        // and a new mount for the same conversation owns none of this reply.
        if let Some(turn) = side.turns.iter_mut().find(|turn| turn.mission_id == mission && is_going(&turn.phase)) {
            turn.phase = "running".into();
            side.stop_refusal = Some((mission, why));
            changed = true;
        }
    }
    changed
}

fn showing(s: &State, mount: &Arc<()>) -> bool {
    s.side_chat.as_ref().is_some_and(|chat| Arc::ptr_eq(&chat.mount, mount))
}

fn showing_ask(s: &State, mount: &Arc<()>, generation: u64) -> bool {
    showing(s, mount) && s.side_chat.as_ref().is_some_and(|chat| chat.ask_generation == generation)
}

/// App.tsx:4084–4105,4142: only the answered card is busy until its
/// answer is delivered; a refusal (or a rejected call) keeps it clickable.
pub(super) struct ReplyJob {
    mount: Arc<()>,
    mission: String,
    id: String,
    answer: Latest<Option<Result<(), String>>>,
}

pub(super) fn reply_pending(s: &State, mission: &str, id: &str) -> bool {
    s.side_reply_jobs.iter().any(|job| job.mission == mission && job.id == id)
}

fn request_reply(
    s: &mut State, mission: &str, id: &str,
    call: impl FnOnce(&dyn locust_core::engine_api::EngineApi, &str) -> Result<(), String> + std::marker::Send + 'static,
) {
    if reply_pending(s, mission, id) { return; }
    let Some(side) = s.side_chat.as_ref() else { return };
    let mount = side.mount.clone();
    let engine = AskEngine::from_state(s).unwrap_or(AskEngine(None));
    let answer = s.sending.sibling();
    answer.request(id.to_owned(), move |id|
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(engine.get(), &id))).ok());
    s.side_reply_jobs.push(ReplyJob { mount, mission: mission.to_owned(), id: id.to_owned(), answer });
}

fn poll_replies(s: &mut State) -> bool {
    let mut landed = Vec::new();
    s.side_reply_jobs.retain(|job| {
        if job.answer.is_pending() { return true; }
        if let Some(result) = job.answer.take() {
            landed.push((job.mount.clone(), job.mission.clone(), job.id.clone(), result));
        }
        false
    });
    let mut changed = false;
    for (mount, mission, id, result) in landed {
        let Some(side) = s.side_chat.as_mut().filter(|side| Arc::ptr_eq(&side.mount, &mount)
            || side.turns.iter().any(|turn| turn.mission_id == mission)) else { continue };
        // The exact run+approval id stays the same if this side panel was
        // hidden and reopened during delivery. Nothing in a different run
        // or a different card can be retired by the late answer.
        changed = true; // re-enable on failure, even if nothing else changed
        if matches!(result, Some(Ok(()))) {
            side.approvals.retain(|card| card.mission_id != mission || card.approval_id != id);
            side.delivered_replies.insert((mission.clone(), id.clone()));
            s.side_question_answers.remove(&(mission, id));
        }
    }
    changed
}

fn decide_live(s: &mut State, mission: &str, id: &str, decision: Decision) {
    let Some(side) = s.side_chat.as_ref() else { return };
    if !side.turns.iter().any(|turn| turn.mission_id == mission && is_going(&turn.phase) && turn.phase != "cancelling")
        || !side.approvals.iter().any(|card| card.mission_id == mission && card.approval_id == id
            && card.kind != approval::Kind::Question)
    {
        return;
    }
    request_reply(s, mission, id, move |engine, id| engine.decide(id, decision, None));
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_stops(s);
    // Drain a delivered reply even after its mount closes. A waiting list
    // is applied first, but only when the presentation reader knows it.
    if s.side_chat.is_none() { return changed | poll_replies(s); }
    if s.side_chat.as_ref().is_some_and(|side| !side.ledger_reader.belongs_to_profile(s.data.as_ref())) {
        // A side panel belongs to its conversation, not the same id in
        // another data folder. As when the thread changes, hide it; this
        // is not the person's explicit Close/Stop press.
        hide(s);
        return true | poll_replies(s);
    }
    // SideChat.tsx:115–128 maps the waiting requests for this panel's own
    // turns. No separate per-turn engine read, and no withdrawal from None.
    #[cfg(test)]
    let reads = if let Some(engine) = s.side_question_engine.as_deref() {
        engine.presentation_snapshot()
    } else { crate::read_engine_presentation(s) };
    #[cfg(not(test))]
    let reads = crate::read_engine_presentation(s);
    let Some(side) = s.side_chat.as_mut() else { return changed };
    changed |= hear_ask(side, s.data.as_ref());
    let ids = side.turns.iter().filter(|turn| turn.read_ledger).map(|turn| turn.mission_id.clone()).collect();
    side.ledger_reader.poll(s.data.as_ref(), ids);
    for turn in &mut side.turns {
        if let Some(snap) = side.ledger_reader.get(&turn.mission_id).cloned()
        {
            if snap.items != turn.items {
                turn.items = snap.items;
                changed = true;
            }
            let last_at = snap.timings.last().and_then(|time| time.last_at.clone());
            if turn.last_at != last_at {
                turn.last_at = last_at;
                changed = true;
            }
            let error = match &snap.run_end {
                Some(ledger::RunEnd::Failed { message, .. }) if !message.is_empty() => Some(locust_core::secrets::redact_secrets(message)),
                _ => None,
            };
            if turn.error != error {
                turn.error = error;
                changed = true;
            }
            let stopped = matches!(snap.run_end, Some(ledger::RunEnd::Cancelled)) || turn.items.iter().any(|item| {
                matches!(item, ledger::Item::Note { text, .. } if text == "Stopped")
            });
            let next_phase = if reads.is_none() && is_going(&turn.phase) {
                turn.phase.as_str()
            } else if snap.running {
                if turn.phase == "cancelling" {
                    "cancelling"
                } else {
                    "running"
                }
            } else if stopped {
                "cancelled"
            } else if snap.failed {
                "failed"
            } else {
                "completed"
            };
            if turn.phase != next_phase {
                turn.phase = next_phase.into();
                changed = true;
            }
        }
    }
    if side.stop_refusal.as_ref().is_some_and(|(mission, _)| !side.turns.iter().any(|turn| {
        turn.mission_id == *mission && is_going(&turn.phase)
    })) {
        side.stop_refusal = None;
        changed = true;
    }
    if let Some(reads) = &reads {
        let raw_waiting: Vec<Request> = reads.waiting.iter()
            .filter(|card| side.turns.iter().any(|t| t.mission_id == card.mission_id))
            .cloned().collect();
        if apply_waiting_approvals(side, raw_waiting) { changed = true; }
        s.side_question_answers.retain(|(mission, id), _| {
            live_question_on(side, mission, id).is_some_and(|request| request.answer_in.is_none())
        });
    }
    changed | poll_replies(s)
}

fn live_question_on<'a>(side: &'a SideChatState, mission: &str, id: &str) -> Option<&'a Request> {
    if !side.turns.iter().any(|turn| turn.mission_id == mission && is_going(&turn.phase) && turn.phase != "cancelling") {
        return None;
    }
    side.approvals.iter().find(|card| {
        card.mission_id == mission
            && card.approval_id == id
            && card.kind == approval::Kind::Question
            && !card.questions.is_empty()
    })
}

pub(super) fn live_question<'a>(s: &'a State, mission: &str, id: &str) -> Option<&'a Request> {
    live_question_on(s.side_chat.as_ref()?, mission, id)
}

pub(super) fn answer_question(s: &mut State, card: &Request, answers: Vec<(String, Vec<String>)>) {
    if !live_question(s, &card.mission_id, &card.approval_id).is_some_and(|current| current.answer_in.is_none()) {
        return;
    }
    request_reply(s, &card.mission_id, &card.approval_id, move |engine, id| engine.answer(id, answers));
}

fn apply_waiting_approvals(side: &mut SideChatState, mut raw_waiting: Vec<Request>) -> bool {
    // Called only for a known waiting snapshot. No snapshot is not an
    // empty set, and must not clear the answered-card suppression.
    side.delivered_replies.retain(|(mission, id)| raw_waiting.iter()
        .any(|card| &card.mission_id == mission && &card.approval_id == id));
    raw_waiting.retain(|card| !side.delivered_replies.contains(&(card.mission_id.clone(), card.approval_id.clone())));
    let runs: HashMap<String, RunLike> = side
        .turns
        .iter()
        .map(|t| {
            (
                t.mission_id.clone(),
                RunLike {
                    phase: t.phase.clone(),
                    data_run_id: None,
                },
            )
        })
        .collect();
    let waiting = approvals_of_live_runs(&raw_waiting, &runs).unwrap_or(raw_waiting);
    let same_approvals = waiting.len() == side.approvals.len()
        && waiting
            .iter()
            .zip(side.approvals.iter())
            .all(|(a, b)| a.approval_id == b.approval_id && a.mission_id == b.mission_id && a.kind == b.kind
                && a.questions == b.questions && a.skippable == b.skippable && a.answer_in == b.answer_in
                && a.detail == b.detail && a.summary == b.summary);
    if !same_approvals {
        side.approvals = waiting;
        return true;
    }
    false
}

/// Whether the conversation on screen offers Ask on the side, the entry in the header's More (App.tsx `headerActions`,
/// 0.461): where its runtime can copy its session and there is a turn to copy. Electron has no header icon for it.
pub(super) fn can_ask_on_the_side(s: &State) -> bool {
    can_open_for_state(s)
}

pub(super) fn selection_ask_chip(s: &State, p: &Palette) -> Option<El> {
    let ask = s.selection_ask.as_ref()?;
    if ask.text.trim().is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let selected_text = ask.text.clone();
    let selected_scope = ask.scope.clone();
    let mut chip = el().key("selection-ask");
    // In Liquid glass the frosted ground holds under the pointer (shell.css:25494 outweighs `.lc-selectionask:hover`).
    if !crate::window_glass::liquid(s) {
        chip = chip.hover(l.c("hover-surface-strong"));
    }
    // shell.css:22509,22512 and tokens.css:353,905.
    for shadow in l.t.shadows("shadow-pending") {
        chip = chip.box_shadow(shadow);
    }
    Some(crate::window_glass::frosted_surface(s, p.dark,
        chip
            // A button floating over a selection: pressing it must not clear the selection it quotes. Without this the
            // press-down cleared the selection, the next frame dropped the chip (`selection_ask = None` in messages.rs
            // `on_selection_change`) and the release found nothing to press: a person's click did nothing.
            .keeps_text_selection()
            .selection_action()
            .focusable(true)
            .pin(None, None, Some(22.0), Some(14.0))
            .px(12.0)
            .py(6.0)
            .radius(crate::look::shape::SIDE_CHAT_SELECTION_ASK_CHIP_SELECTION_ASK)
            .fill(l.c("bg-raised"))
            .border(1.0, l.c("border-strong"))
            .child(
                text("Ask about this")
                    .font(l.ty.label)
                    .color(l.c("text-primary")),
            )
            .role("button")
            .label("Ask about this")
            // Electron's App: the quote goes into the conversation's own message box (Composer `quoteIn`), above
            // whatever is being written there. The side chat opens from its own button.
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if s.selection_ask.as_ref().is_none_or(|ask| ask.scope != selected_scope || ask.text != selected_text) {
                    return;
                }
                let quote = quote_of(&selected_text);
                let next = if s.draft.text.trim().is_empty() {
                    format!("{quote}\n\n")
                } else {
                    format!("{quote}\n\n{}", s.draft.text)
                };
                s.draft.replace_text(next);
                s.draft.focused = true;
                s.selection_ask = None;
                s.selection_ask_rect = None;
                tx.clear_text_selection();
                tx.focus_key("composer");
            }),
    ))
}

pub(super) fn panel(s: &State, p: &Palette) -> Option<El> {
    let side = s.side_chat.as_ref()?;
    Some(render_panel(s, side, p))
}

fn render_panel(s: &State, side: &SideChatState, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let latest = side.turns.last();
    let answering = latest.is_some_and(|t| is_going(&t.phase));

    let mut thread = col().w_full().gap(10.0).px(12.0).py(16.0);
    if side.turns.is_empty() {
        thread = thread.child(
            // SideChat.tsx:103–106: the intervening JSX comment leaves no space between these sentences.
            text(
                "Ask anything about this conversation: why it chose something, or what it has done so far. It keeps working while you ask.Nothing asked here reaches it. The answer comes from a read-only copy, which changes no file here; your connectors still work in it, as they do everywhere.",
            )
            .key("side-chat-empty")
            .font(type_::BODY.lh(type_::BODY.size * 1.5))
            .color(l.c("text-muted"))
            // CSS max-width includes the two 12px side paddings (shell.css:11–14).
            .max_w((44.0 * rune::text::advance("0", type_::BODY) - 24.0).max(0.0))
            .w_full()
            .wrap(),
        );
    } else {
        for (index, turn) in side.turns.iter().enumerate() {
            let newest = index + 1 == side.turns.len();
            thread = thread.child(
                col()
                    .w_full()
                    .padding(10.0)
                    .radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_CORNER)
                    .fill(p.your_bubble)
                    .child(
                        text(turn.prompt.clone())
                            .font(type_::BODY.prose())
                            .color(p.text)
                            .w_full()
                            .wrap_anywhere(),
                    ),
            );
            for item in &turn.items {
                match item {
                    ledger::Item::Assistant { text: body, r#final, .. } => {
                        let shown = locust_core::protocol_tags::shown_text(body);
                        if !shown.is_empty() {
                            let streaming = newest && locust_core::thread_view::streaming(*r#final, answering);
                            // SideChat.tsx:109–130 calls Thread without an onDraft: read-only reply actions.
                            thread = thread.child(crate::reply_actions::reply_with_copy(s, &shown, streaming, false, &p.for_client(&side.runtime)));
                        }
                    }
                    ledger::Item::Note { level, text: body } if !level.is_empty() => {
                        thread = thread.child(crate::failed_turn_cards::diagnostic(level, body, p));
                    }
                    ledger::Item::Note { text: body, .. } if body != "Stopped" => {
                        thread = thread.child(crate::messages::thread_note(body, p));
                    }
                    _ => {}
                }
            }
            if !newest && locust_core::sent_again::stopped_before_saying(&turn.items) {
                thread = thread.child(crate::messages::thread_note(locust_core::sent_again::STOPPED_BEFORE_IT_REPLIED, p));
            }
        }
    }

    for req in &side.approvals {
        let is_question = req.kind == approval::Kind::Question;
        if is_question && live_question_on(side, &req.mission_id, &req.approval_id).is_none() {
            continue;
        }
        let mut card = col()
            .w_full()
            .gap(6.0)
            .padding(10.0)
            .radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_CARD)
            .fill(p.raised)
            .border(1.0, p.amber)
            .child(
                text(req.summary.clone())
                    .font(type_::BODY)
                    .color(p.text)
                    .w_full()
                    .wrap_anywhere(),
            );
        if !req.detail.trim().is_empty() {
            card = card.child(
                text(req.detail.clone())
                    .font(type_::LABEL)
                    .color(p.muted)
                    .w_full()
                    .wrap_anywhere(),
            );
        }
        if is_question {
            thread = thread.child(
                card.key(format!("side-question-{}", req.approval_id))
                    .child(crate::question_card::side_questions(s, req, p)),
            );
            continue;
        }
        let disabled = reply_pending(s, &req.mission_id, &req.approval_id) || !side.turns.iter().any(|turn| turn.mission_id == req.mission_id
            && is_going(&turn.phase) && turn.phase != "cancelling");
        let action = |label: &str, prefix: &str, decision: Decision, tone| {
            let mount = side.mount.clone();
            let (mission, id) = (req.mission_id.clone(), req.approval_id.clone());
            let decide = move |s: &mut State| {
                if showing(s, &mount) { decide_live(s, &mission, &id, decision.clone()); }
            };
            let by_key = decide.clone();
            crate::look::controls::button(&l, label, tone, disabled).key(format!("{prefix}-{}", req.approval_id))
                .on_press(decide)
                .on_key(move |s: &mut State, event, tx| {
                    if event.key != Key::Enter || event.mods != rune::Mods::default() { return false; }
                    if !tx.key_repeat() { by_key(s); }
                    true
                })
        };
        card = card.child(row().w_full().gap(8.0)
            .child(action("Allow once", "side-approve", Decision::ApproveOnce, crate::look::controls::Tone::Neutral))
            .child(action("Deny", "side-deny", Decision::Deny, crate::look::controls::Tone::Danger)));
        thread = thread.child(card);
    }
    if let Some(latest) = latest {
        if latest.phase == "cancelled" {
            // SideChat supplies cancelled, but no stoppedByPerson override (Thread.tsx:1950).
            let stopped_at = latest.last_at.as_deref().map(locust_core::time_marker::clock_time).filter(|at| at != "--:--");
            let summary = locust_core::cancellation::summary(&latest.items, &side.runtime, side.teammate.folder.as_deref());
            thread = thread.child(crate::cancellation_card::card(&summary, false, stopped_at.as_deref(), p));
        }
        let stop_error = side.stop_refusal.as_ref()
            .filter(|(mission, _)| *mission == latest.mission_id)
            .map(|(_, why)| why.as_str());
        if let Some(error) = latest.error.as_deref().or(stop_error)
            && !locust_core::thread_view::error_already_shown(&latest.items, error)
        {
            let red = l.c("red-text");
            thread = thread.child(col().w_full().key("side-chat-failed").gap(l.t.px("space-3"))
                .child(row().gap(l.t.px("space-2")).center_y()
                    .child(crate::look::controls::glyph(&l, &crate::look::icons::SHIELD, 13.0, Some(red)).a11y_hidden())
                    .child(text("The run could not continue").font(l.ty.control).color(red).shrink().wrap()))
                .child(text(error.to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap_anywhere()));
        }
    }

    // SideChat.tsx:133–170; shell.css:21112–21150,8815–8828,8883–8906.
    let mut form = col()
        .key("side-chat-form")
        .w_full()
        .gap(6.0)
        .px(12.0).pt(8.0).pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
    if let Some(problem) = &side.problem {
        form = form.child(
            text(problem.clone())
                .font(type_::BODY)
                .color(l.c("text-secondary"))
                .role("alert")
                .w_full()
                .wrap_anywhere(),
        );
    }
    let placeholder = if answering { "Answering..." } else { "Ask about this conversation..." };
    let submit_mount = side.mount.clone();
    let ask_generation = side.ask_generation;
    let input = text_input(&side.draft, l.ty.control.lh(l.ty.control.size * 1.4))
        .key("side-chat-input")
        .label("Ask about this conversation")
        .placeholder(placeholder, l.c("text-muted"))
        .color(l.c("text-primary"))
        .px(12.0).py(9.0)
        .min_h(40.0).h(59.2).max_h(160.0)
        .radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_CORNER_BG_RAISED)
        .fill(l.c("bg-raised"))
        .border(1.0, if side.draft.focused { l.c("border-strong") } else { l.c("border-card") })
        .grow(1.0).min_w(0.0)
        .on_edit(|s: &mut State| &mut s.side_chat.as_mut().expect("side_chat").draft)
        .on_input_change(|s: &mut State, _| {
            if let Some(side) = s.side_chat.as_mut() { side.edit_revision = side.edit_revision.wrapping_add(1); }
        })
        .on_submit(move |s: &mut State, _tx: &mut Tx| {
            if showing_ask(s, &submit_mount, ask_generation) {
                send(s);
            }
        });

    let send_or_stop = if let Some(latest) = latest.filter(|_| answering) {
        let cancelling = latest.phase == "cancelling";
        let mission = latest.mission_id.clone();
        let stop_mount = side.mount.clone();
        let ring = |color| rune::Shadow { spread: 1.0, color, inset: true, ..Default::default() };
        let disc = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_BTN).a11y_hidden();
        let mut btn = row()
            .key("side-chat-stop")
            .size(30.0, 30.0).center()
            .radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_SIDE_CHAT_STOP)
            .child(disc().fill(l.c("bg-raised-2")).box_shadow(ring(l.c("border-card")))
                .box_shadow(rune::Shadow { blur: 50.0, color: l.c("stop-glow"), inset: true, ..Default::default() })
                .group_opacity(1.0, 0.0))
            .child(disc().fill(l.c("red-tint")).box_shadow(ring(l.c("red-border"))).group_opacity(0.0, 1.0))
            .child(el().key("side-chat-stop-square").size(10.0, 10.0).radius(crate::look::shape::SIDE_CHAT_RENDER_PANEL_SIDE_CHAT_STOP_SQUARE)
                .fill(l.c("text-secondary")).group_color(l.c("red-text")))
            .role("button").label("Stop this answer").help("Stop this answer")
            .disabled(cancelling);
        if cancelling {
            btn = btn.layer_opacity(0.45);
        } else {
            btn = btn.hover_group().focusable(true).on_press(move |s: &mut State| {
                if showing(s, &stop_mount)
                    && s.side_chat.as_ref().and_then(|chat| chat.turns.last()).is_some_and(|turn| turn.mission_id == mission)
                {
                    stop_latest(s);
                }
            });
        }
        btn
    } else {
        let disabled = side.draft.text.trim().is_empty() || side.asking;
        let send_mount = side.mount.clone();
        let mut btn = row()
            .key("side-chat-send")
            .size(30.0, 30.0).center()
            .radius(l.t.px("radius-button"))
            .border(1.0, l.c("border-button"))
            .child(crate::look::controls::glyph(&l, &crate::look::icons::ARROW_UP, 14.0, Some(l.c("text-control-fg"))))
            .role("button").label("Ask on the side").disabled(disabled);
        if disabled {
            btn = btn.layer_opacity(0.45);
        } else {
            btn = btn.hover_border(Color::TRANSPARENT).focusable(true).on_press(move |s: &mut State| {
                if showing_ask(s, &send_mount, ask_generation) {
                    send(s);
                }
            });
        }
        btn
    };
    // SideChat.tsx:133–170: the problem is a sibling of the same textarea.
    form = form.child(row().key("side-chat-input-row").w_full().gap(6.0).items_end().child(input).child(send_or_stop));

    let close_mount = side.mount.clone();
    // SideChat.tsx:89–98; shell.css:20896–20930,21152–21190.
    let pane = col().key("side-chat-panel");
    let pane = if s.layout_compact.get() {
        // The compact native workroom still splits inline (main.rs:3228–3236), rather than floating
        // the reader (shell.css:9835–9842). Keep the native width and shrink before covering Send.
        pane.w(340.0).min_w(0.0).shrink()
    } else {
        pane.w_frac(0.44).min_w(420.0).max_w(520.0)
    };
    pane.h_full()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
        .role("complementary")
        .label("Ask on the side")
        .child(
            row()
                .key("side-chat-head")
                .w_full().center_y().gap(6.0)
                .px(12.0).py(8.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
                .child(
                    col().grow(1.0).min_w(0.0).gap(1.0)
                        .child(text("On the side").font(type_::BODY_INHERITED.lh(13.5 * type_::LEADING))
                            .color(l.c("text-primary")).truncate())
                        .child(text(format!("{} · a copy of this conversation", side.model))
                            .font(type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * type_::LEADING))
                            .color(l.c("text-muted")).truncate()),
                )
                .child(
                    row().key("side-chat-close").size(24.0, 24.0).center()
                        .radius(l.t.px("radius-control")).hover(l.c("bg-control")).hover_group()
                        // Keep the glyph’s 19pt seat (shell.css:21267–21271) inside the 24pt target.
                        .child(row().key("side-chat-close-seat").size(19.0, 19.0).center()
                            .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOSE, 13.0, Some(l.c("text-muted")))
                                .group_color(l.c("text-primary"))))
                        .role("button").label("Close").help("Close").focusable(true)
                        .on_press(move |s: &mut State| {
                            if showing(s, &close_mount) {
                                close(s);
                            }
                        }),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: true })
                .child(thread),
        )
        .child(form)
}

#[cfg(test)]
#[path = "ask_about_a_part_tests.rs"]
mod ask_about_a_part_tests;

#[cfg(test)]
#[path = "side_question_answer_tests.rs"]
mod side_question_answer_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    pub(super) fn sample_side(phase: &str, approvals: Vec<Request>) -> SideChatState {
        SideChatState {
            of: "mission_convo".into(),
            runtime: "claude".into(),
            model: "Opus 5.5".into(),
            raw_model: None,
            teammate: Teammate {
                id: "tm_1".into(),
                name: "Codec".into(),
                role: "Code".into(),
                runtime: Some("claude".into()),
                model: None,
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: None,
            },
            ledger_reader: Default::default(),
            turns: vec![SideTurn {
                mission_id: "mission_side".into(),
                prompt: "Why did it pick Postgres?".into(),
                items: Vec::new(),
                phase: phase.into(),
                error: None,
                read_ledger: false,
                last_at: None,
            }],
            draft: TextEdit::new(""),
            problem: None,
            stop_refusal: None,
            approvals,
            delivered_replies: Default::default(),
            asking: false,
            ask_generation: 0,
        edit_revision: 0,
            ask_job: rune::Latest::default(),
            mount: Arc::new(()),
        }
    }

    fn render_texts_and_labels(side: SideChatState) -> (Vec<String>, Vec<Option<String>>) {
        let mut s = State::default();
        s.side_chat = Some(side);
        let mut rt = Runtime::new(s, |s, _| panel(s, &Palette::new(true)).unwrap_or_else(el), (400.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let elems = rt.elements();
        let texts = elems.iter().filter_map(|e| e.text.clone()).collect();
        // SideChat.tsx:89,160,168: the aside and the Ask button have the same name.
        // These existing assertions distinguish which button is available, not the aside's name.
        let labels = elems.iter().filter(|e| e.role == "button").map(|e| e.label.clone()).collect();
        (texts, labels)
    }

    /// A Claude Code teammate's conversation is shown: a runtime that can copy its session, and a turn to copy.
    fn forkable() -> State {
        let mut s = State::default();
        let mut teammate = sample_side("completed", Vec::new()).teammate;
        teammate.id = "tm_codec".into();
        s.teammates = vec![teammate];
        s.selected = 0;
        s.conversations.insert("tm_codec".into(), Conversation { conversation_id: Some("m_1".into()), turns: Vec::new() });
        s
    }

    // App.tsx `headerActions`: offered only where the conversation's runtime can copy its session and there is a turn
    // to copy.
    #[test]
    fn ask_on_the_side_is_offered_only_for_a_conversation_it_can_copy() {
        assert!(can_ask_on_the_side(&forkable()));
        assert!(!can_ask_on_the_side(&State::default()));
    }

    // a-part-of-a-reply-can-be-asked-about.test.tsx
    #[test]
    fn a_part_of_a_reply_is_quoted_line_by_line_and_capped() {
        assert_eq!(
            quote_of("The rank is at most 3.\n\n\n\nSo AB is singular."),
            "> The rank is at most 3.\n>\n> So AB is singular."
        );
        let long = "x".repeat(MAX_QUOTE + 50);
        let quote = quote_of(&long);
        assert!(quote.chars().count() <= MAX_QUOTE + 2);
        assert!(quote.ends_with('\u{2026}'));
    }

    // case: shows the approval its run is waiting on, with its buttons
    #[test]
    fn the_side_panel_shows_approval_with_buttons() {
        let approval = Request {
            approval_id: "ap_1".into(),
            mission_id: "mission_side".into(),
            kind: locust_core::approval::Kind::Connector,
            summary: "Use create_issue on github".into(),
            detail: "{\n  \"title\": \"x\"\n}".into(),
            cwd: Some("C:/work".into()),
            requested_at: "2026-09-29T12:00:00.000Z".into(),
            runtime: "claude".into(),
            always_covers: None,
            always_key: None,
            data_sent_says: None,
            reversible_says: None,
            patch: None,
            skippable: false, answer_in: None, claude_input: None,
            questions: Vec::new(),
        };
        let (texts, labels) = render_texts_and_labels(sample_side("running", vec![approval]));
        assert!(texts.iter().any(|t| t == "Use create_issue on github"));
        assert!(texts.iter().any(|t| t == "Allow once"));
        assert!(labels.iter().any(|l| l.as_deref() == Some("Allow once")));
        assert!(!texts.iter().any(|t| t.contains("Approve")));
    }

    // case: offers Stop while it answers, and Ask when it is done
    #[test]
    fn the_side_panel_offers_stop_while_answering_and_ask_when_done() {
        let (_, running_labels) = render_texts_and_labels(sample_side("running", Vec::new()));
        assert!(running_labels.iter().any(|l| l.as_deref() == Some("Stop this answer")));
        assert!(!running_labels.iter().any(|l| l.as_deref() == Some("Ask on the side")));

        let (_, done_labels) = render_texts_and_labels(sample_side("completed", Vec::new()));
        assert!(!done_labels.iter().any(|l| l.as_deref() == Some("Stop this answer")));
        assert!(done_labels.iter().any(|l| l.as_deref() == Some("Ask on the side")));
    }

    pub(super) fn card_for(run_id: &str) -> Request {
        Request {
            approval_id: format!("ap_{run_id}"),
            mission_id: run_id.into(),
            kind: locust_core::approval::Kind::Command,
            summary: format!("Run something on {run_id}"),
            detail: String::new(),
            cwd: None,
            requested_at: "2026-09-29T12:00:00.000Z".into(),
            runtime: "codex".into(),
            always_covers: None,
            always_key: None,
            data_sent_says: None,
            reversible_says: None,
            patch: None,
            skippable: false, answer_in: None, claude_input: None,
            questions: Vec::new(),
        }
    }

    fn run_like(phase: &str, data_run_id: Option<&str>) -> RunLike {
        RunLike {
            phase: phase.into(),
            data_run_id: data_run_id.map(str::to_owned),
        }
    }

    // an-approval-card-goes-with-its-run.test.ts
    #[test]
    fn go_when_their_run_is_stopped_fails_or_finishes() {
        for phase in ["cancelled", "failed", "completed"] {
            let runs = HashMap::from([(String::from("run_1"), run_like(phase, None))]);
            let kept = approvals_of_live_runs(&[card_for("run_1")], &runs)
                .expect("ended run should drop its approval card");
            assert!(kept.is_empty());
        }
        let by_data = HashMap::from([(String::from("pending_2"), run_like("completed", Some("run_2")))]);
        let kept = approvals_of_live_runs(&[card_for("run_2")], &by_data)
            .expect("ended run matched by data_run_id should drop its approval card");
        assert!(kept.is_empty());
    }

    // an-approval-card-goes-with-its-run.test.ts
    #[test]
    fn stay_while_their_run_is_live_found_by_key_or_by_its_run_id() {
        let runs = HashMap::from([
            (String::from("run_1"), run_like("running", None)),
            (String::from("pending_2"), run_like("waiting", Some("run_2"))),
        ]);
        let list = vec![card_for("run_1"), card_for("run_2")];
        assert!(approvals_of_live_runs(&list, &runs).is_none());
    }

    // an-approval-card-goes-with-its-run.test.ts
    #[test]
    fn stay_when_the_window_does_not_know_the_run_yet() {
        let list = vec![card_for("run_new")];
        assert!(approvals_of_live_runs(&list, &HashMap::new()).is_none());
    }

    // an-approval-card-goes-with-its-run.test.ts
    #[test]
    fn keeps_the_same_list_when_nothing_changes_so_the_state_does_not_churn() {
        let runs = HashMap::from([(String::from("run_1"), run_like("running", None))]);
        let list = vec![card_for("run_1")];
        assert!(approvals_of_live_runs(&list, &runs).is_none());
    }

    #[test]
    fn side_chat_drops_waiting_cards_once_the_turn_ends() {
        let mut side = sample_side("running", Vec::new());
        assert!(apply_waiting_approvals(&mut side, vec![card_for("mission_side")]));
        assert_eq!(side.approvals.len(), 1);
        side.turns[0].phase = "completed".into();
        assert!(apply_waiting_approvals(&mut side, vec![card_for("mission_side")]));
        assert!(side.approvals.is_empty());
    }
}

#[cfg(test)]
#[path = "side_chat_port_tests.rs"]
mod side_chat_port_tests;


#[cfg(test)]
pub(crate) fn presentation_side_fixture(mission: &str) -> SideChatState {
    let mut side = tests::sample_side("running", vec![]);
    side.turns[0].mission_id = mission.into();
    side
}

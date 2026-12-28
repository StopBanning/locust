//! `/tune` teammate modal (`TuneTeammate.tsx` + `main/index.ts` `tune:draft`).
//!
//! Drafts two deliberately different edits (`How it works` and `What it knows` or a focused `TuneSkill`),
//! lets the person inspect/edit them beside `Current`, warns on repeats, and starts a 3-column blind
//! comparison (`changes: true, blind: true`) without changing saved teammate instructions.

use super::*;
use locust_core::compare::{CompareRoute, shuffled_columns};
use locust_core::engine_api::{api, EngineApi};
use std::sync::Arc;
use locust_core::interview::MAX_TEAMMATE_INSTRUCTIONS;
use locust_core::native::{self, Origin, SlotOrigin};
use locust_core::skill_runtimes::takes_skills;
use locust_core::tune::{
    TUNE_FALLBACK, TUNE_SKILL_INCOMPLETE, TuneEdit, TuneSkill, current_drafts,
    parse_tune_drafts, repeats_of, tune_draft_prompt, tune_refusal, tune_routes, validate_tune_skill,
};
use locust_core::tune_lesson_store;

#[derive(Clone)]
pub(super) struct TuneCardState {
    opening: u128,
    loading: bool,
    pub(super) teammate_id: String,
    pub(super) teammate_name: String,
    pub(super) runtime: String,
    pub(super) model: String,
    pub(super) account: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) mode: String,
    pub(super) current_instructions: TextEdit,
    pub(super) takes_skills: bool,
    pub(super) ask: TextEdit,
    pub(super) summary: String,
    pub(super) work_inst: TextEdit,
    pub(super) work_why: String,
    pub(super) know_inst: TextEdit,
    pub(super) know_why: String,
    pub(super) know_skill_mode: bool,
    pub(super) skill_name: TextEdit,
    pub(super) skill_desc: TextEdit,
    pub(super) skill_body: TextEdit,
    pub(super) skill_aside: Option<TuneSkill>,
    pub(super) drafting: bool,
    pub(super) starting: bool,
    pub(super) draft_mission_id: Option<String>,
    pub(super) draft_note: Option<String>,
    pub(super) problem: Option<String>,
}

fn text_edit(val: &str) -> TextEdit {
    let mut t = TextEdit::default();
    t.replace_text(val);
    t
}

fn resizable_edit(value: &str, limit: usize) -> TextEdit {
    let mut edit = text_edit(value).max_utf16(limit);
    edit.begin_textarea_resize();
    edit
}

fn instruction_edit(value: &str) -> TextEdit {
    resizable_edit(value, MAX_TEAMMATE_INSTRUCTIONS)
}

pub(super) fn read_teammate_saved(
    store: &locust_core::store::Store,
    teammate_id: &str,
) -> Option<(String, String, String, String, Option<String>, Option<String>, String)> {
    let file = locust_core::people::team(store).ok()?;
    let t = file["teammates"]
        .as_array()?
        .iter()
        .find(|row| row["teammateId"] == teammate_id)?;
    let name = t["name"].as_str().unwrap_or("teammate").to_owned();
    let instructions = t["instructions"].as_str().unwrap_or("").to_owned();
    let runtime = t["route"]["runtime"]
        .as_str()
        .unwrap_or("codex")
        .to_owned();
    let model = t["route"]["model"]
        .as_str()
        .filter(|m| !m.is_empty())
        .unwrap_or("account-default")
        .to_owned();
    let account = t["route"]["account"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let effort = t["route"]["effort"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mode = t["route"]["mode"].as_str().unwrap_or("ask").to_owned();
    Some((name, instructions, runtime, model, account, effort, mode))
}

fn last_user_prompt(s: &State) -> String {
    if let Some(ledger) = &s.ledger
        && let Some(u) = ledger.snapshot.items.iter().rev().find_map(|it| match it {
            locust_core::ledger::Item::User(text) => {
                let t = text.trim();
                (!t.is_empty()).then(|| t.to_owned())
            }
            _ => None,
        })
    {
        return u;
    }
    let idx = s.selected;
    if let Some(m) = s.teammates.get(idx)
        && let Some(convo) = s.conversations.get(&m.id)
        && let Some((u, _)) = convo.turns.last()
    {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    String::new()
}

/// index.ts TUNE_DRAFT_CHANNEL (Electron 3f8b2e0b2 :5597-5607): the two alternatives are asked for only from a turn
/// whose ledger holds a run's end, in a conversation the teammate owns (`missionOwners`), that ran on the teammate's
/// saved runtime, model and account, read from the turn's own `mission.created` metadata as Electron reads
/// `turn.metadata`. `None` is the go-ahead; otherwise the words the card shows in place of the drafts.
fn draft_refusal(
    store: &locust_core::store::Store,
    of: Option<&str>,
    teammate_id: &str,
    runtime: &str,
    model: &str,
    account: Option<&str>,
) -> Option<&'static str> {
    const FINISH_FIRST: &str = "Finish a turn in this conversation first. Nothing was started.";
    let Some(of) = of.filter(|id| locust_core::ledger::safe_id(id)) else {
        return Some(FINISH_FIRST);
    };
    // The turn's ledger where native keeps it, else in Electron's folder (read only), as `native::find_ledger` looks.
    let raw = [store.ledger_dir().ok(), Some(store.electron().join("mission-ledger"))]
        .into_iter()
        .flatten()
        .find_map(|dir| std::fs::read_to_string(dir.join(format!("{of}.jsonl"))).ok())
        .unwrap_or_default();
    let records: Vec<serde_json::Value> = raw.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let finished = records.iter().any(|r| {
        r["recordType"] == "mission.event"
            && matches!(r["event"]["type"].as_str(), Some("run.completed" | "run.failed" | "run.cancelled"))
    });
    let Some(meta) = records.iter().find(|r| r["recordType"] == "mission.created").map(|r| &r["metadata"]).filter(|_| finished)
    else {
        return Some(FINISH_FIRST);
    };
    if locust_core::people::owner_of(store, of).as_deref() != Some(teammate_id) {
        return Some("Open a teammate’s conversation first. Nothing was started.");
    }
    let ran_account = meta["resolvedRouteId"].as_str().and_then(locust_core::agent_accounts::account_from_route);
    if meta["runtime"].as_str() != Some(runtime) || meta["model"].as_str() != Some(model) || ran_account != account {
        return Some(
            "This conversation uses another model or account. Drafts were not requested; you can write the two alternatives yourself.",
        );
    }
    None
}

pub(super) fn tune_skill_ready(skill: &TuneSkill) -> Option<String> {
    if validate_tune_skill(skill).is_some() {
        None
    } else {
        Some(TUNE_SKILL_INCOMPLETE.to_owned())
    }
}

pub(super) fn active_folder_path(s: &State, teammate: &Teammate) -> Option<std::path::PathBuf> {
    s.home
        .folder_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            teammate
                .folder
                .as_deref()
                .filter(|p| !p.is_empty())
                .map(std::path::PathBuf::from)
        })
        .or_else(|| std::env::current_dir().ok())
}

#[derive(Clone)]
struct DraftEngine(Option<Arc<dyn EngineApi>>);
impl DraftEngine {
    fn of(s: &State) -> Self {
        #[cfg(test)]
        if let Some(engine) = &s.tune_test_engine { return Self(Some(engine.clone())); }
        let _ = s;
        Self(None)
    }
    fn get(&self) -> &dyn EngineApi { match &self.0 { Some(engine) => engine.as_ref(), None => api() } }
}

pub(super) struct Prepared {
    card: TuneCardState,
    request: Option<(native::Send, Origin)>,
}
pub(super) struct Admission {
    opening: u128,
    job: Latest<Option<Result<locust_core::engine::Started, String>>>,
}

fn card_of(opening: u128, mate: &Teammate, ask: &str, current: &str,
    runtime: String, model: String, account: Option<String>, effort: Option<String>, mode: String,
) -> TuneCardState {
    let drafts = current_drafts(current);
    TuneCardState {
        opening, loading: false,
        teammate_id: mate.id.clone(), teammate_name: mate.name.clone(),
        takes_skills: takes_skills(Some(&runtime)),
        runtime, model, account, effort, mode,
        current_instructions: instruction_edit(current),
        ask: text_edit(ask).max_utf16(native::MAX_PROMPT_LENGTH),
        summary: drafts.summary, work_inst: instruction_edit(&drafts.work.instructions), work_why: drafts.work.why,
        know_inst: instruction_edit(&drafts.know.instructions), know_why: drafts.know.why,
        know_skill_mode: false, skill_name: text_edit("").max_utf16(locust_core::tune::MAX_SKILL_NAME),
        skill_desc: text_edit("").max_utf16(locust_core::tune::MAX_SKILL_DESCRIPTION),
        skill_body: resizable_edit("", locust_core::tune::MAX_SKILL_BODY), skill_aside: None,
        drafting: true, starting: false, draft_mission_id: None, draft_note: None, problem: None,
    }
}

fn prepare_draft(
    store: locust_core::store::Store, mate: Teammate, ask: String, opening: u128,
    tip: Option<String>, folder: Option<std::path::PathBuf>,
) -> Option<Prepared> {
    let (tm_name, current, rt, model, account, effort, mode) = read_teammate_saved(&store, &mate.id)?;
    let mut card = card_of(opening, &mate, &ask, &current, rt.clone(), model.clone(), account.clone(), effort.clone(), mode);
    card.teammate_name = tm_name.clone();
    if let Some(why) = draft_refusal(&store, tip.as_deref(), &mate.id, &rt, &model, account.as_deref()) {
        card.drafting = false;
        card.draft_note = Some(why.into());
        return Some(Prepared { card, request: None });
    }
    let lessons = tune_lesson_store::list(&store, Some(&mate.id));
    let prompt = tune_draft_prompt(&current, &lessons, card.takes_skills, Some(locust_core::carry_on::display_name(&rt)));
    let req_model = (model != "account-default").then(|| model.clone());
    let side_tm = locust_core::engine::Teammate {
        id: mate.id.clone(), name: tm_name, role: mate.role.clone(), runtime: Some(rt.clone()), model: req_model.clone(),
        account: None, busy: false, runs_in: "ask".into(), folder: folder.as_ref().map(|p| p.to_string_lossy().into_owned()),
    };
    let key_suffix = tip.unwrap_or_else(|| mate.id.clone());
    let request = (native::Send { teammate: side_tm, conversation: None, prompt, model: req_model, effort },
        Origin { mode: Some(locust_core::approval::Mode::Ask), folder, runtime: Some(rt),
            account: Some(account), // the route already verified against this finished turn; machine sign-in is explicit too
            slot: Some(SlotOrigin { key: format!("tune-draft:{key_suffix}:{}", locust_core::invariants::unique_nanos()),
                cwd: None, instructions: None, skill: None, sealed: true }), ..Default::default() });
    Some(Prepared { card, request: Some(request) })
}

pub(super) fn open_from_composer(s: &mut State) {
    if s.tune_card.is_some() {
        s.composer_note = Some("The tune card is already open. Nothing else was started.".into());
        return;
    }
    // App.tsx:4932–4940: Tune is tied to the shown finished turn and its owner.
    let mate = selected_conversation(s)
        .filter(|(mate, _)| s.teammates.iter().any(|saved| saved.id == mate.id))
        .map(|(mate, _)| mate.clone());
    let turn_running = s.status_tone == StatusTone::Amber
        || s.ledger.as_ref().is_some_and(|l| l.snapshot.running);
    let busy = s.flight.is_some();
    let has_compare = s.compare.active_id.is_some();

    if let Some(why) = tune_refusal(mate.is_some(), crate::active_record_mission_id(s).is_some() && !turn_running, busy, has_compare) {
        s.composer_note = Some(why.to_owned());
        return;
    }
    let Some(mate) = mate else { return };
    if mate.runtime.as_deref().is_none_or(str::is_empty) || mate.model.as_deref().is_none_or(str::is_empty) {
        s.composer_note = Some("Choose this teammate’s model in Edit teammate first. Nothing was started.".into());
        return;
    }
    let Some(store) = s.data.clone() else {
        s.composer_note = Some("Native data folder could not be read.".into());
        return;
    };
    let ask = last_user_prompt(s);
    let opening = locust_core::invariants::unique_nanos();
    let tip = crate::active_record_mission_id(s);
    let folder = active_folder_path(s, &mate);
    // App.tsx:4935 mounts Drafting before asking the host. Native's full
    // saved record is read on a worker; the blank Current is held read-only
    // until that record lands, so a late read cannot erase an edit.
    let mut card = card_of(opening, &mate, &ask, "", mate.runtime.clone().unwrap(), mate.model.clone().unwrap(),
        mate.account.clone(), None, mate.runs_in.clone());
    card.loading = true;
    s.composer_note = None;
    s.tune_card = Some(card);
    let job = s.sending.sibling();
    job.request((store, mate, ask, opening, tip, folder), |(store, mate, ask, opening, tip, folder)|
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| prepare_draft(store, mate, ask, opening, tip, folder))).ok().flatten());
    s.tune_preparing = Some((opening, job));
}

fn request_stop(s: &mut State, run: String) {
    let engine = DraftEngine::of(s);
    let job = s.sending.sibling();
    job.request(run, move |id| { let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.get().stop(&id))); });
    s.tune_stops.push(job);
}

fn poll_launch(s: &mut State) -> bool {
    let mut changed = false;
    if let Some((opening, job)) = s.tune_preparing.as_ref()
        && !job.is_pending()
    {
        let opening = *opening;
        let prepared = job.take().flatten();
        s.tune_preparing = None;
        if let Some(card) = s.tune_card.as_mut().filter(|c| c.opening == opening) {
            if let Some(mut prepared) = prepared {
                prepared.card.ask = card.ask.clone();
                *card = prepared.card;
                if let Some(request) = prepared.request {
                    let engine = DraftEngine::of(s);
                    let job = s.sending.sibling();
                    job.request(request, move |(send, origin)|
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.get().send(send, origin))).ok());
                    s.tune_admissions.push(Admission { opening, job });
                }
            } else {
                s.tune_card = None;
                s.composer_note = Some("This teammate’s saved instructions could not be read.".into());
            }
            changed = true;
        }
    }
    let mut landed = Vec::new();
    s.tune_admissions.retain(|pending| {
        if pending.job.is_pending() { return true; }
        landed.push((pending.opening, pending.job.take().flatten()));
        false
    });
    for (opening, answer) in landed {
        let Some(card) = s.tune_card.as_mut().filter(|card| card.opening == opening) else {
            // App.tsx:4937–4939: cancel only this late admitted draft, not a replacement.
            if let Some(Ok(started)) = answer { request_stop(s, started.conversation_id); }
            continue;
        };
        match answer {
            Some(Ok(started)) => card.draft_mission_id = Some(started.conversation_id),
            failure => {
                let current = card.current_instructions.text.clone();
                card.work_inst.replace_text(&current);
                card.know_inst.replace_text(&current);
                card.drafting = false;
                card.draft_note = match failure { Some(Err(why)) => Some(format!("{why} You can write the two alternatives yourself below.")), _ => None };
            }
        }
        changed = true;
    }
    s.tune_stops.retain(|job| job.is_pending());
    changed
}

#[derive(Clone, PartialEq, Eq)]
struct DraftScope {
    opening: u128,
    mission: String,
    root: std::path::PathBuf,
    electron: std::path::PathBuf,
}
struct DraftRead {
    scope: DraftScope,
    raw: String,
    failed: bool,
}
#[derive(Default)]
pub(super) struct DraftLedger {
    scope: Option<DraftScope>,
    job: Latest<DraftRead>,
    reader: Arc<std::sync::Mutex<Option<locust_core::ledger::Session>>>,
    #[cfg(test)]
    gate: Option<Arc<dyn Fn() + Send + Sync>>,
}
impl DraftLedger {
    pub(super) fn set_waker(&self, waker: rune::Waker) { self.job.set_waker(waker); }
    #[cfg(test)]
    pub(super) fn beside_for_test(&self) -> Latest<()> { self.job.sibling() }
}
fn draft_scope(s: &State) -> Option<DraftScope> {
    let card = s.tune_card.as_ref()?;
    let store = s.data.as_ref()?;
    Some(DraftScope { opening: card.opening, mission: card.draft_mission_id.clone()?, root: store.root().to_owned(), electron: store.electron().to_owned() })
}
pub(super) fn poll(s: &mut State) -> bool {
    let changed = poll_launch(s) | poll_run_check(s);
    let scope = draft_scope(s);
    let read = &mut s.tune_ledger;
    if read.scope != scope {
        read.job.cancel();
        read.scope = scope.clone();
        read.reader = Default::default();
    }
    let Some(scope) = scope else { return changed; };
    if let Some(answer) = read.job.take() {
        if answer.scope == scope {
            return land_draft(s, answer) || changed;
        }
        return changed;
    }
    if !read.job.is_pending() {
        let store = s.data.as_ref().unwrap().clone();
        let reader = read.reader.clone();
        #[cfg(test)]
        let gate = read.gate.clone();
        read.job.request_opt(scope, move |scope| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            let mut reader = reader.lock().unwrap_or_else(|e| e.into_inner());
            if reader.is_none() {
                let dir = store.ledger_dir().ok()?;
                *reader = Some(locust_core::ledger::Session::new(dir, scope.mission.clone()).also_read(store.electron().join("mission-ledger")));
            }
            let snap = reader.as_mut()?.poll().ok()?;
            if snap.running || snap.damaged || snap.turn_metas.is_empty() { return None; }
            let raw = snap.items.iter().rev().find_map(|it| match it {
                locust_core::ledger::Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            }).unwrap_or_default();
            Some(DraftRead { scope, raw, failed: snap.failed })
        });
    }
    changed
}

fn land_draft(s: &mut State, answer: DraftRead) -> bool {
    if draft_scope(s).as_ref() != Some(&answer.scope) { return false; }
    let Some(card) = s.tune_card.as_mut() else { return false; };
    if !answer.failed && let Some(parsed) = parse_tune_drafts(&answer.raw, card.takes_skills) {
        card.summary = parsed.summary;
        card.work_inst.replace_text(parsed.work.instructions);
        card.work_why = parsed.work.why;
        card.know_why = parsed.know.why;
        if let Some(sk) = parsed.know.skill {
            card.know_skill_mode = true;
            card.skill_name.replace_text(sk.name);
            card.skill_desc.replace_text(sk.description);
            card.skill_body.replace_text(sk.body);
            card.know_inst.replace_text(&card.current_instructions.text);
        } else {
            card.know_skill_mode = false;
            card.know_inst.replace_text(parsed.know.instructions);
        }
        card.draft_note = None;
    } else {
        // Electron's fallback copies the current value, even if it was edited during drafting.
        card.work_inst.replace_text(&card.current_instructions.text);
        card.know_inst.replace_text(&card.current_instructions.text);
        card.know_skill_mode = false;
        card.work_why = TUNE_FALLBACK.to_owned();
        card.know_why = TUNE_FALLBACK.to_owned();
        card.draft_note = Some(TUNE_FALLBACK.to_owned());
    }
    card.drafting = false;
    card.draft_mission_id = None;
    true
}

pub(super) fn toggle_skill_mode(card: &mut TuneCardState) {
    if !card.takes_skills || card.starting {
        return;
    }
    if card.know_skill_mode {
        card.skill_aside = Some(TuneSkill {
            name: card.skill_name.text.clone(),
            description: card.skill_desc.text.clone(),
            body: card.skill_body.text.clone(),
        });
        card.know_skill_mode = false;
    } else {
        let restored = card.skill_aside.take().unwrap_or_else(|| TuneSkill {
            name: String::new(), description: String::new(), body: String::new(),
        });
        card.skill_name.replace_text(restored.name);
        card.skill_desc.replace_text(restored.description);
        card.skill_body.replace_text(restored.body);
        card.know_skill_mode = true;
    }
    card.problem = None;
}

pub(super) fn build_tune_routes(card: &TuneCardState) -> Result<(String, Vec<CompareRoute>), String> {
    let ask = card.ask.text.trim().to_owned();
    if ask.is_empty() {
        return Err("Write what you want all three setups to answer.".into());
    }
    let work_txt = card.work_inst.text.trim().to_owned();
    if work_txt.contains('\0') || work_txt.encode_utf16().count() > MAX_TEAMMATE_INSTRUCTIONS {
        return Err("How it works instructions must be at most 4,000 characters and contain no NUL.".into());
    }
    let work = TuneEdit {
        instructions: work_txt,
        why: card.work_why.clone(),
        skill: None,
    };
    let know = if card.know_skill_mode && card.takes_skills {
        let sk = TuneSkill {
            name: card.skill_name.text.trim().to_owned(),
            description: card.skill_desc.text.trim().to_owned(),
            body: card.skill_body.text.trim().to_owned(),
        };
        if let Some(why) = tune_skill_ready(&sk) {
            return Err(why);
        }
        TuneEdit {
            instructions: card.current_instructions.text.clone(),
            why: card.know_why.clone(),
            skill: Some(sk),
        }
    } else {
        let know_txt = card.know_inst.text.trim().to_owned();
        if know_txt.contains('\0') || know_txt.encode_utf16().count() > MAX_TEAMMATE_INSTRUCTIONS {
            return Err("What it knows instructions must be at most 4,000 characters and contain no NUL.".into());
        }
        TuneEdit {
            instructions: know_txt,
            why: card.know_why.clone(),
            skill: None,
        }
    };
    let routes = tune_routes(
        &card.runtime,
        &card.model,
        card.account.as_deref(),
        card.effort.as_deref(),
        Some(&card.mode),
        &card.current_instructions.text,
        &work,
        &know,
    );
    Ok((ask, routes))
}

impl TuneCardState {
    fn run_words(&self) -> [Option<&str>; 13] {
        [
            Some(&self.teammate_id), Some(&self.runtime), Some(&self.model),
            self.account.as_deref(), self.effort.as_deref(), Some(&self.mode),
            Some(&self.ask.text), Some(&self.current_instructions.text), Some(&self.work_inst.text),
            Some(&self.know_inst.text), Some(&self.skill_name.text), Some(&self.skill_desc.text),
            Some(&self.skill_body.text),
        ]
    }
}

pub(super) struct RunCheck {
    reviewed: TuneCardState,
    job: Latest<bool>,
}

fn run_all_three(s: &mut State) {
    if crate::compare_view::file_work_busy(s) || s.tune_run_check.is_some() { return }
    let Some(card) = s.tune_card.clone() else { return };
    if card.drafting || card.starting { return }
    // App.tsx:4968–4983: one start is held while the host answers. Do
    // this app's extra fresh saved-profile check on that worker, not on
    // the window's press. A missing/unreadable profile is a refusal.
    let store = s.data.clone();
    let reviewed = card.clone();
    let job = s.sending.sibling().own_workers();
    #[cfg(test)]
    let hold = s.tune_run_hold.take();
    job.request(card, move |card| {
        #[cfg(test)]
        if let Some(hold) = hold { hold(); }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||
            store.as_ref().and_then(|store| read_teammate_saved(store, &card.teammate_id))
                .is_some_and(|(_, _, runtime, model, account, effort, mode)| {
                    (runtime, model, account, effort, mode)
                        == (card.runtime, card.model, card.account, card.effort, card.mode)
                })
        )).unwrap_or(false)
    });
    s.tune_card.as_mut().unwrap().starting = true;
    s.tune_run_check = Some(RunCheck { reviewed, job });
}

fn poll_run_check(s: &mut State) -> bool {
    let Some(pending) = &s.tune_run_check else { return false };
    if pending.job.is_pending() { return false; }
    let pending = s.tune_run_check.take().unwrap();
    let route_matches = pending.job.take().unwrap_or(false);
    let Some(current) = s.tune_card.as_mut().filter(|c| c.opening == pending.reviewed.opening) else { return false };
    current.starting = false;
    let card = pending.reviewed;
    if current.drafting || current.run_words() != card.run_words()
        || (current.know_skill_mode, current.takes_skills) != (card.know_skill_mode, card.takes_skills)
    { return true; }
    if !route_matches {
        current.problem = Some("That teammate’s model changed. Cancel and open /tune again to review it. Nothing was started.".into());
        return true;
    }
    if crate::compare_view::file_work_busy(s) { return true; }
    let (ask, routes) = match build_tune_routes(&card) {
        Ok(ok) => ok,
        Err(why) => {
            if let Some(c) = s.tune_card.as_mut() { c.problem = Some(why); }
            return true;
        }
    };
    let mut seed = locust_core::invariants::unique_nanos() as usize;
    let shuffled = shuffled_columns(&routes, |upper| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        seed % upper
    });
    match crate::compare_view::start_tune_comparison(s, &card.teammate_id, &ask, shuffled) {
        Ok(()) => s.tune_card = None,
        Err(why) => {
            if let Some(c) = s.tune_card.as_mut() { c.problem = Some(why); }
        }
    }
    true
}

#[cfg(test)]
pub(super) fn wait_for_run_check_test(s: &mut State) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.tune_run_check.is_some() {
        poll_run_check(s);
        assert!(std::time::Instant::now() < until, "the tune route check did not answer");
        std::thread::yield_now();
    }
}

// shared/tune.ts:61. The inline hint is distinct from the handler's refusal.
const TUNE_SKILL_HINT: &str =
    "A skill needs a name of lower-case words joined by hyphens, one sentence on when to use it, and what it says.";

// shared/tune.ts TUNE_DRAFT_COST.
const TUNE_DRAFT_COST: &str = "Opening /tune starts one side turn on this model to draft the edits. The three comparison runs start only when you press Run all three.";

fn instruction_count(l: &crate::look::controls::Look, words: &TextEdit, limit: usize) -> El {
    text(format!("{} / {limit}", words.text.encode_utf16().count())).font(l.ty.body.lh(19.5)).color(l.c("text-muted"))
}

fn trial_warning(card: &TuneCardState) -> String {
    let model = locust_core::teammate_tooltip::route_model_name(&card.runtime, &card.model);
    // App.tsx:4935: only OpenCode's free model IDs make the up-front free promise.
    let tail = card.model.rsplit(['-', '/']).next();
    let free = card.runtime == "opencode" && tail.is_some_and(|word| word.eq_ignore_ascii_case("free"));
    let cost = if free { "free." } else { "counts against your plan three times." };
    format!(
        "Three runs of {model} — {cost} Each works in its own copy where Compare supports one; you choose what to keep."
    )
}

fn cancel_tune(s: &mut State, opening: u128) {
    if !s.tune_card.as_ref().is_some_and(|c| c.opening == opening && !c.starting) {
        return;
    }
    if let Some(card) = s.tune_card.take() {
        s.tune_preparing = None;
        // App.tsx:4962–4967. Cancel only the draft belonging to the dismissed card.
        if card.drafting
            && let Some(run) = card.draft_mission_id
        {
            request_stop(s, run);
        }
    }
}

// TuneTeammate.tsx:31–32. Collapse the whole run of JS whitespace or
// underscores before removing other punctuation.
fn skill_name_typed(value: &str) -> String {
    let mut result = String::new();
    let mut in_separator = false;
    for letter in value.to_lowercase().chars() {
        if letter == '_' || letter == '\u{feff}' || letter.is_whitespace() && letter != '\u{0085}' {
            if !in_separator { result.push('-'); }
            in_separator = true;
        } else {
            if letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-' { result.push(letter); }
            in_separator = false;
        }
    }
    result.truncate(locust_core::tune::MAX_SKILL_NAME);
    result
}

fn skill_when_typed(value: &str) -> String {
    let mut result = String::new();
    let mut in_line_break = false;
    for letter in value.chars() {
        if matches!(letter, '\r' | '\n') {
            if !in_line_break { result.push(' '); }
            in_line_break = true;
        } else {
            result.push(letter);
            in_line_break = false;
        }
    }
    result
}

fn normalize_field(field: &mut TextEdit, normalize: fn(&str) -> String) {
    let words = normalize(&field.text);
    if words != field.text {
        let (lo, hi) = field.range();
        let caret = normalize(&field.text[..if field.focus >= field.anchor { hi } else { lo }]).len();
        field.replace_text(words);
        field.set_caret(caret);
    }
}

fn resize_instructions(
    field: El,
    edit: &TextEdit,
    opening: u128,
    handle: &str,
    skill: bool,
    edit_now: impl Fn(&mut TuneCardState) -> Option<&mut TextEdit> + 'static,
) -> El {
    // shell.css:25137,25148 sets different minimum outer heights. Retain the
    // review form's existing regular used height before the first drag.
    let (initial_height, min_height) = if skill { (120.0, 120.0) } else { (184.0, 180.0) };
    rune::resize_textarea_vertical(field, edit, rune::VerticalTextarea {
        initial_height, min_height, handle_key: handle.into(),
    }, move |s: &mut State| {
        edit_now(s.tune_card.as_mut().filter(|c| c.opening == opening)?)
    })
}

fn count_line(l: &crate::look::controls::Look, words: &TextEdit, limit: usize, same: Option<&str>) -> El {
    let mut line = row().w_full().justify_between().gaps(2.0, 6.0).flex_wrap()
        .child(instruction_count(l, words, limit));
    if let Some(first) = same {
        line = line.child(text(format!("Same as {first}")).font(l.ty.body.lh(19.5)).color(l.c("text-primary")));
    }
    line
}

/// Rune regards a text input with an edit accessor as focusable even
/// when disabled() cleared its ordinary focus bit (runtime/input/focus.rs).
/// Keep the actual field and accessible disabled state, but bind the edit
/// accessor only while Electron's textarea is enabled.
fn tune_edit(field: El, disabled: bool, access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static) -> El {
    if disabled { field.disabled(true).read_only(true).hit() } else { field.on_edit(access) }
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let card = s.tune_card.as_ref()?;
    let opening = card.opening;
    let l = crate::window_glass::dialog_look(s, p.dark);

    let know_skill = if card.know_skill_mode && card.takes_skills {
        Some(TuneSkill {
            name: card.skill_name.text.trim().to_owned(),
            description: card.skill_desc.text.trim().to_owned(),
            body: card.skill_body.text.trim().to_owned(),
        })
    } else {
        None
    };
    let setups = vec![
        ("Current".to_owned(), Some(card.current_instructions.text.clone()), None),
        ("How it works".to_owned(), Some(card.work_inst.text.clone()), None),
        (
            "What it knows".to_owned(),
            if know_skill.is_some() {
                Some(card.current_instructions.text.clone())
            } else {
                Some(card.know_inst.text.clone())
            },
            know_skill,
        ),
    ];
    let repeats = if card.drafting { Default::default() } else { repeats_of(&setups) };
    let skill_ready = !card.know_skill_mode || !card.takes_skills || tune_skill_ready(&TuneSkill {
        name: card.skill_name.text.trim().to_owned(),
        description: card.skill_desc.text.trim().to_owned(),
        body: card.skill_body.text.trim().to_owned(),
    }).is_none();

    // .lc-dialog, .lc-tune (shell.css:10705–10735,25036).
    // As wide as `min(1040px, calc(100vw - 48px))` (shell.css:25050), the 48 the backdrop's; never taller than it.
    let mut modal = col().key("tune-modal").w_full().max_w(1040.0).shrink().min_h(0.0)
        .radius(crate::look::shape::TUNE_TEAMMATE_TUNE_MODAL).role("dialog").label(format!("Tune {}", card.teammate_name))
        .fill(l.c("bg-raised-2")).border(1.0, l.c("dialog-edge")).border_layout()
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Default::default() });
    for shadow in l.t.shadows("shadow-palette") { modal = modal.box_shadow(shadow); }
    let head = row().key("tune-head").w_full().h(56.0).pl(20.0).pr(12.0).gap(10.0).center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(crate::look::controls::dialog_title(&l,"Tune this teammate").key("tune-title"))
        .child(text(card.teammate_name.clone()).key("tune-subtitle").font(l.ty.body.lh(20.15)).color(l.c("text-muted")).grow(1.0).shrink().min_w(0.0).truncate())
        // TuneTeammate.tsx:64 uses ×, in the common dialog-close motion seat.
        .child(crate::look::controls::dialog_close_motion(&l,
            row().key("tune-close").size(28.0, 28.0).center().radius(crate::look::shape::TUNE_TEAMMATE_TUNE_CLOSE).role("button").label("Close")
                .focusable(!card.starting).disabled(card.starting)
                .focus_ring(2.0,2.0,l.c("focus-ring"))
                .child(text("×").key("tune-close-mark").font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.55)).color(l.c("text-muted")).group_color(l.c("text-primary")).a11y_hidden()),
        ).on_press(move |s| cancel_tune(s, opening)));
    let mut body = col().key("tune-body").w_full().padding(18.0).gap(12.0).shrink().min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false });

    body = body.child(col().gap(4.0).w_full()
        .child(text("Ask to run again").font(l.ty.control.lh(21.7)).color(p.secondary))
        .child(
            tune_edit(text_input(&card.ask, l.ty.control.lh(18.0))
                .key("tune-ask")
                .label("Ask to run again")
                .w_full()
                .min_h(52.0).px(11.0).py(7.0).radius(crate::look::shape::TUNE_TEAMMATE_TUNE_ASK)
                .border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
                .color(p.text),card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").ask),
        ))
        .child(
            text(format!(
                "{TUNE_DRAFT_COST} {}",
                if card.drafting {
                    "Drafting the two edits…"
                } else {
                    "Review and edit all three before running. Keeping Current is a valid outcome."
                }
            ))
            .font(l.ty.body.lh(19.5))
            .color(p.muted)
            .wrap(),
        );

    let mut cols = row().w_full().gap(12.0).key("tune-columns");

    cols = cols.child(
        col()
            .key("tune-current-box")
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(text("Current").font(l.k.ty.body_medium.lh(l.k.ty.body_medium.size * type_::LEADING)).color(p.text))
            .child(
                text("The teammate’s own standing instructions. Empty is allowed.")
                    .font(l.ty.body.lh(19.5)).min_h(39.0)
                    .color(p.muted)
                    .wrap(),
            )
            .child(resize_instructions(
                tune_edit(text_input(&card.current_instructions, l.ty.control.lh(21.0))
                    .key("tune-current-input")
                    .label("Current instructions")
                    .w_full()
                    .px(11.0).py(7.0).radius(crate::look::shape::TUNE_TEAMMATE_TUNE_CURRENT_INPUT)
                    .border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
                    .color(p.text)
                    .on_submit(|s: &mut State, _| {
                        if let Some(card) = s.tune_card.as_mut().filter(|card| !card.starting) {
                            card.current_instructions.insert("\n");
                        }
                    })
                    .wrap_anywhere(),card.loading || card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").current_instructions),
                &card.current_instructions, opening, "tune-current-resize", false,
                |c| (!c.loading && !c.starting).then_some(&mut c.current_instructions),
            ))
            .child(instruction_count(&l, &card.current_instructions, MAX_TEAMMATE_INSTRUCTIONS)),
    );

    // Column 2: How it works
    let work_hdr = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text("How it works")
                .font(l.k.ty.body_medium.lh(l.k.ty.body_medium.size * type_::LEADING))
                .color(p.text)
                .grow(1.0),
        );
    let mut work_col = col()
        .key("tune-work-box")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(work_hdr);
    work_col = work_col.child(text(card.work_why.clone()).font(l.ty.body.lh(19.5)).min_h(39.0).color(p.muted).wrap());
    work_col = work_col.child(
        resize_instructions(tune_edit(text_input(&card.work_inst, l.ty.control.lh(21.0))
            .key("tune-work-input")
            .label("How it works instructions")
            .w_full()
            .px(11.0).py(7.0).radius(crate::look::shape::TUNE_TEAMMATE_TUNE_WORK_INPUT)
            .border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
            .color(p.text)
            .wrap_anywhere(),card.drafting || card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").work_inst),
            &card.work_inst, opening, "tune-work-resize", false,
            |c| (!c.drafting && !c.starting).then_some(&mut c.work_inst)),
    );
    cols = cols.child(work_col.child(count_line(&l, &card.work_inst, MAX_TEAMMATE_INSTRUCTIONS, repeats.get(&1).copied())));

    // Column 3: What it knows (instructions or skill)
    let know_hdr = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text("What it knows")
                .font(l.k.ty.body_medium.lh(l.k.ty.body_medium.size * type_::LEADING))
                .color(p.text)
                .grow(1.0),
        );
    let mut know_col = col()
        .key("tune-know-box")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(know_hdr);
    know_col = know_col.child(text(card.know_why.clone()).font(l.ty.body.lh(19.5)).min_h(39.0).color(p.muted).wrap());
    if card.know_skill_mode && card.takes_skills {
        // TuneTeammate.tsx:81–100, shell.css:25051–25061. Keep each
        // field's label in its own two-point group; shared input chrome
        // is the same as the instructions beside it.
        let skill_field = |label: &str, key: &str, field: El| {
            col().key(format!("{key}-group")).w_full().min_w(0.0).gap(l.t.px("space-1"))
                .child(text(label.to_owned()).key(format!("{key}-label")).font(l.ty.body.lh(19.5)).color(l.c("text-secondary")))
                .child(field)
        };
        let mut skill = col().key("tune-skill-fields").w_full().min_w(0.0).gap(l.t.px("space-3"))
            .child(text("A skill beside Current’s instructions: Claude Code loads it only when the work matches when to use it.")
                .font(l.ty.body.lh(19.5)).color(p.muted).wrap())
            .child(skill_field("Name", "tune-skill-name",
                tune_edit(text_input(&card.skill_name, l.ty.control.mono())
                    .key("tune-skill-name").single_line().label("What it knows skill name")
                    .w_full().h(34.0).px(11.0).radius(l.t.px("radius-button"))
                    .border(1.0,l.c("border-card")).fill(l.c("bg-raised")).color(p.text),
                    card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").skill_name)
                    .on_input_change(move |s: &mut State, _| {
                        if let Some(card) = s.tune_card.as_mut().filter(|c| c.opening == opening && c.know_skill_mode && !c.starting) {
                            normalize_field(&mut card.skill_name, skill_name_typed);
                        }
                    }),
            ))
            .child(skill_field("When to use it", "tune-skill-desc",
                tune_edit(text_input(&card.skill_desc, l.ty.control.lh(18.0))
                    .key("tune-skill-desc").label("What it knows skill: when to use it")
                    .w_full().min_h(34.0).max_h(4.0*18.0+16.0).px(11.0).py(7.0).radius(l.t.px("radius-button"))
                    .border(1.0,l.c("border-card")).fill(l.c("bg-raised")).color(p.text),
                    card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").skill_desc)
                    .on_input_change(move |s: &mut State, _| {
                        if let Some(card) = s.tune_card.as_mut().filter(|c| c.opening == opening && c.know_skill_mode && !c.starting) {
                            normalize_field(&mut card.skill_desc, skill_when_typed);
                        }
                    }),
            ))
            .child(skill_field("What it says", "tune-skill-body",
                resize_instructions(tune_edit(text_input(&card.skill_body, l.ty.control.lh(21.0))
                    .key("tune-skill-body").label("What it knows skill: what it says")
                    .w_full().px(11.0).py(7.0).radius(l.t.px("radius-button"))
                    .border(1.0,l.c("border-card")).fill(l.c("bg-raised")).color(p.text),
                    card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").skill_body),
                    &card.skill_body, opening, "tune-skill-resize", true,
                    |c| (c.know_skill_mode && !c.starting).then_some(&mut c.skill_body)),
            ));
        if !skill_ready {
            skill = skill.child(text(TUNE_SKILL_HINT).key("tune-skill-incomplete").role("status")
                .font(l.ty.body.lh(19.5)).color(l.c("red-text")).wrap());
        }
        know_col = know_col.role("group").label("What it knows skill").child(skill);
    } else {
        if card.takes_skills && !card.drafting {
            know_col = know_col.role("group").label("What it knows");
        }
        know_col = know_col.child(
            resize_instructions(tune_edit(text_input(&card.know_inst, l.ty.control.lh(21.0))
                .key("tune-know-input")
                .label("What it knows instructions")
                .w_full()
                .px(11.0).py(7.0).radius(crate::look::shape::TUNE_TEAMMATE_TUNE_KNOW_INPUT)
                .border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
                .color(p.text)
                .wrap_anywhere(),card.drafting || card.starting,|s: &mut State| &mut s.tune_card.as_mut().expect("tune_card").know_inst),
                &card.know_inst, opening, "tune-know-resize", false,
                |c| (!c.drafting && !c.starting && !c.know_skill_mode).then_some(&mut c.know_inst)),
        );
    }
    let (counted, limit) = if card.know_skill_mode && card.takes_skills {
        (&card.skill_body, locust_core::tune::MAX_SKILL_BODY)
    } else {
        (&card.know_inst, MAX_TEAMMATE_INSTRUCTIONS)
    };
    let repeat = if card.know_skill_mode && card.takes_skills { None } else { repeats.get(&2).copied() };
    let mut know_foot = count_line(&l, counted, limit, repeat).key("tune-know-foot");
    if card.takes_skills && !card.drafting {
        let words = if card.know_skill_mode { "Use instructions instead" } else { "Write a skill instead" };
        know_foot = know_foot.child(row().key("tune-skill-toggle").role("button").label(words)
            .focusable(!card.starting).disabled(card.starting).child(text(words).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size*1.55)).color(l.c("lime"))
                .spans(vec![rune::Span::new(0,words.len()).underline(l.c("lime"))]))
            .on_press(move |s: &mut State| {
                if let Some(c) = s.tune_card.as_mut().filter(|c| c.opening == opening && !c.drafting && !c.starting && c.takes_skills) {
                    toggle_skill_mode(c);
                }
            }));
    }
    know_col = know_col.child(know_foot);
    cols = cols.child(know_col);
    body = body.child(cols).child(text(trial_warning(card)).font(l.ty.control.lh(21.0)).color(p.secondary).wrap());
    if !card.drafting && repeats.len() > 0 {
        let note = if repeats.len() == 2 {
            "All three setups are the same, so the runs only show how much one run changes by chance. Edit a draft to try something different."
        } else {
            "Two of the three setups are the same, so those two runs also show how much one run changes by chance."
        };
        body = body.child(text(note).font(l.ty.control.lh(21.0)).color(p.secondary).wrap());
    }
    if let Some(prob) = card.problem.as_ref().or(card.draft_note.as_ref()) {
        body = body.child(text(prob.clone()).key("tune-problem").role("alert").font(l.ty.body)
            .color(l.c("red-text")).wrap());
    }
    let ready = !card.drafting && !card.starting && !card.ask.text.trim().is_empty() && skill_ready;
    let mut run = crate::look::controls::primary_button(&l, if card.starting { "Starting…" } else { "Run all three" }, !ready).key("tune-run-all");
    if ready {
        let reviewed = card.run_words().map(|word| word.map(str::to_owned));
        let using_skill = (card.know_skill_mode, card.takes_skills);
        run = run.on_press(move |s: &mut State| {
            // Rune can still deliver a press from the previous frame. Do not run words
            // the person did not see, even if the replacement teammate has a valid route.
            let still_reviewed = s.tune_card.as_ref().is_some_and(|c| {
                c.opening == opening && (c.know_skill_mode, c.takes_skills) == using_skill
                    && c.run_words() == reviewed.each_ref().map(|word| word.as_deref())
            });
            if still_reviewed { run_all_three(s); }
        });
    }
    let foot = row().key("tune-footer").w_full().pl(20.0).pr(16.0).pt(13.0).pb(12.0).gap(10.0).center_y().justify_end()
        .fill(l.c("bg-raised"))
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
        .child(crate::look::controls::ghost_button(&l, "Cancel").key("tune-cancel").disabled(card.starting).on_press(move |s| cancel_tune(s, opening)))
        .child(run);
    let modal = crate::window_glass::frosted_surface(s, p.dark, modal.child(head).child(body).child(foot));

    Some(
        // `.lc-dialog`'s `max-height: calc(100% - var(--lc-space-8))` (shell.css:10708): half above, half below, and
        // the body between the head and the foot scrolls (10785-10794).
        crate::look::motion::dims_in(col().key("tune-backdrop"), s.reduced_motion.get())
            .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
            .px(24.0).py(l.t.px("space-8") / 2.0)
            .center()
            .fill(l.c("overlay-scrim")).backdrop_blur(4.0)
            // `useModal(box, onCancel)`: focus held inside, Escape cancels as Cancel does, focus goes back after.
            .child(crate::look::motion::rises_in(modal, s.reduced_motion.get()).modal(true, move |s| cancel_tune(s, opening))),
    )
}

#[cfg(test)]
pub(super) fn sample_card(runtime: &str) -> TuneCardState {
    TuneCardState {
        opening: locust_core::invariants::unique_nanos(),
        loading: false,
        teammate_id: "tm_1".into(),
        teammate_name: "Codec".into(),
        runtime: runtime.into(),
        model: "sonnet".into(),
        account: None,
        effort: None,
        mode: "ask".into(),
        current_instructions: instruction_edit("Be concise."),
        takes_skills: takes_skills(Some(runtime)),
        ask: text_edit("Check this patch.").max_utf16(native::MAX_PROMPT_LENGTH),
        summary: String::new(),
        work_inst: instruction_edit("Step 1: check tests."),
        work_why: "process".into(),
        know_inst: instruction_edit("Remember edge cases."),
        know_why: "domain".into(),
        know_skill_mode: false,
        skill_name: text_edit("").max_utf16(locust_core::tune::MAX_SKILL_NAME),
        skill_desc: text_edit("").max_utf16(locust_core::tune::MAX_SKILL_DESCRIPTION),
        skill_body: resizable_edit("", locust_core::tune::MAX_SKILL_BODY),
        skill_aside: None,
        drafting: false,
        starting: false,
        draft_mission_id: None,
        draft_note: None,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tune_says_when_a_setup_repeats() {
        let setups = vec![
            ("Current".into(), Some("Be concise.".into()), None),
            ("How it works".into(), Some("Be concise.".into()), None),
            ("What it knows".into(), Some("Check errors.".into()), None),
        ];
        let rep = repeats_of(&setups);
        assert_eq!(rep.get(&1).copied(), Some("Current"));
        assert!(!rep.contains_key(&2));
    }

    #[test]
    fn a_tune_can_give_a_claude_or_codex_teammate_a_skill_and_stashes_across_toggle() {
        let mut card = sample_card("claude");
        assert!(card.takes_skills);
        toggle_skill_mode(&mut card);
        assert!(card.know_skill_mode);
        card.skill_name.replace_text("concise-review");
        card.skill_desc.replace_text("When reviewing PRs");
        card.skill_body.replace_text("Cite exact line numbers.");

        let (_, routes) = build_tune_routes(&card).unwrap();
        assert_eq!(routes.len(), 3);
        assert_eq!(routes[2].skill.as_ref().unwrap().name, "concise-review");

        // Toggling back stashes skill fields in skill_aside and restores them cleanly.
        toggle_skill_mode(&mut card);
        assert!(!card.know_skill_mode);
        assert_eq!(card.skill_aside.as_ref().unwrap().name, "concise-review");
        card.skill_name.replace_text("");
        card.skill_desc.replace_text("");
        card.skill_body.replace_text("");
        toggle_skill_mode(&mut card);
        assert!(card.know_skill_mode);
        assert_eq!(card.skill_name.text, "concise-review");

        // Incomplete skill is refused cleanly.
        card.skill_name.replace_text("Bad Name");
        assert_eq!(build_tune_routes(&card).unwrap_err(), TUNE_SKILL_INCOMPLETE);
    }

    #[test]
    fn tuning_never_applies_instructions_by_itself() {
        let dir = std::env::temp_dir().join(format!(
            "locust-tune-no-apply-{}-{}",
            std::process::id(),
            locust_core::invariants::unique_nanos()
        ));
        std::fs::create_dir_all(dir.join("native")).unwrap();
        std::fs::create_dir_all(dir.join("electron")).unwrap();
        let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
        store
            .save_json(
                "teammates.json",
                &serde_json::json!({
                    "schemaVersion": 1,
                    "teammates": [{
                        "teammateId": "tm_1",
                        "name": "Codec",
                        "role": "Code & Migrations",
                        "instructions": "Original saved instructions.",
                        "route": {"runtime": "codex", "model": "gpt-5", "mode": "ask"}
                    }],
                    "missionOwners": {},
                    "settings": {}
                }),
            )
            .unwrap();

        let card = sample_card("codex");
        let (_, routes) = build_tune_routes(&card).unwrap();
        assert_eq!(routes[0].instructions.as_deref(), Some("Be concise."));
        assert_eq!(routes[1].instructions.as_deref(), Some("Step 1: check tests."));

        // Building routes / drafting leaves teammates.json completely untouched.
        let (_, inst, _, _, _, _, _) = read_teammate_saved(&store, "tm_1").unwrap();
        assert_eq!(inst, "Original saved instructions.");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "tune_current_tests.rs"]
mod current_tests;

#[cfg(test)]
#[path = "tune_dialog_port_tests.rs"]
mod port_tests;

#[cfg(test)]
#[path = "tune_editing_tests.rs"]
mod editing_tests;

#[cfg(test)]
#[path = "tune_draft_admission_tests.rs"]
mod draft_admission_tests;

//! What the native engine tells you while Locust's window is elsewhere (main/attention.ts): a card waiting for your
//! answer, a turn that hit its plan's limit, and a long turn you started that ended, finishes close together said once.
//! The window's own engine is the native one here; with Electron's engine, Electron tells you itself.

use super::*;
use locust_core::attention;

pub(super) type RecordReader = Arc<dyn Fn(&str) -> Option<native::TurnRecords> + Send + Sync>;
#[cfg(test)]
type Notifier = Arc<dyn Fn(&str, &str, Option<&str>) + Send + Sync>;

struct EndTask {
    id: String,
    observed_at: chrono::DateTime<chrono::Utc>,
}

enum Words {
    Notice(attention::Notice),
    Finish((String, String)),
}

struct EndRead {
    id: String,
    words: Option<Words>,
    completed_route: Option<(String, String, bool)>,
}

pub(super) struct EndReads {
    pending: std::collections::VecDeque<EndTask>,
    asked: std::collections::HashSet<String>,
    active: bool,
    ready: Option<EndRead>,
    job: Latest<EndRead>,
    #[cfg(test)]
    test_read: Option<RecordReader>,
    #[cfg(test)]
    test_notify: Option<Notifier>,
}

impl Default for EndReads {
    fn default() -> Self {
        Self {
            pending: Default::default(), asked: Default::default(),
            active: false, ready: None, job: Latest::default().own_workers(),
            #[cfg(test)]
            test_read: None,
            #[cfg(test)]
            test_notify: None,
        }
    }
}

pub(super) fn set_waker(s: &State, wake: Waker) {
    s.attention_reads.job.set_waker(wake);
}

/// Other window-owned attention producers use exactly the same focus and
/// platform check as turn notifications (main/attention.ts).
#[cfg(test)]
pub(super) fn capture_desktop_test(s:&mut State,notify:Notifier){
    s.attention_reads.test_notify=Some(notify);
}

pub(super) fn desktop(s:&State,title:&str,body:&str){
    #[cfg(test)]
    let supported=crate::notify::supported()||s.attention_reads.test_notify.is_some();
    #[cfg(not(test))]
    let supported=crate::notify::supported();
    if !attention::should_notify(s.window_focused,supported){return;}
    #[cfg(test)]
    if let Some(show)=&s.attention_reads.test_notify {show(title,body,None);return;}
    crate::notify::show(title,body,None);
}

/// Checks the native engine once per poll. Returns whether anything changed on screen (nothing does: a notification
/// is the system's).
pub(super) fn poll(s: &mut State) -> bool {
    if s.engine != Some(Kind::Native) {
        return false;
    }
    #[cfg(test)]
    let stand_in = s.attention_reads.test_notify.clone();
    let supported = crate::notify::supported();
    #[cfg(test)]
    let supported = supported || stand_in.is_some();
    let tell = attention::should_notify(s.window_focused, supported);
    let mut show = |title: &str, body: &str, opens: Option<&str>| {
        #[cfg(test)]
        if let Some(stand_in) = &stand_in { stand_in(title, body, opens); return; }
        crate::notify::show(title, body, opens);
    };
    let mut changed = false;
    if let Some(snapshot) = crate::read_engine_presentation(s) {
        for card in &snapshot.waiting {
            if !s.approval_delivered.contains(&card.approval_id) {
                say_card(s, card, tell, &mut show);
            }
        }
        let now = snapshot.running.iter().cloned().collect();
        for id in eligible_ends(s, now, &snapshot) {
            if s.attention_reads.asked.insert(id.clone()) {
                s.attention_reads.pending.push_back(EndTask { id, observed_at: chrono::Utc::now() });
            }
        }
        changed |= poll_end_reads(s, &snapshot, tell, &mut show);
    }
    say_finishes(s, std::time::Instant::now(), tell, &mut show);
    changed
}

/// The turns that were running at the last look and are not now, read from their records: a limit or a question is
/// said at once, and a finish is gathered for `say_finishes`. Only a turn this process ran is ever looked at (it was in
/// `live_turns`), so a run restored from the records is not told as a finish.
#[cfg(test)]
pub(super) fn poll_ended(
    s: &mut State,
    now: std::collections::HashSet<String>,
    tell: bool,
    show: &mut impl FnMut(&str, &str, Option<&str>),
    records: impl Fn(&str) -> Option<native::TurnRecords>,
) {
    if let Some(snapshot) = crate::read_engine_presentation(s) {
        poll_ended_from(s, now, tell, show, records, &snapshot);
    }
}

/// Keep the last known running set, including endings whose carry-on has
/// not answered yet. Unknown presentations never reach this function.
fn eligible_ends(
    s: &mut State,
    now: std::collections::HashSet<String>,
    snapshot: &locust_core::engine_api::PresentationReads,
) -> Vec<String> {
    let mut ended: Vec<String> = s.live_turns.difference(&now).cloned().collect();
    s.live_turns = now;
    // The old running set is unordered; use a stable order within a single
    // observation. Observations themselves are queued in their actual order.
    ended.sort();
    ended.retain(|id| match snapshot.may_tell_of_end(id) {
        None => { s.live_turns.insert(id.clone()); false }
        Some(false) => false,
        Some(true) => true,
    });
    ended
}

/// The old pure/stand-in tests keep using the same eligibility and notice
/// classification, without a worker or notification-centre dependency.
#[cfg(test)]
fn poll_ended_from(
    s: &mut State,
    now: std::collections::HashSet<String>,
    tell: bool,
    show: &mut impl FnMut(&str, &str, Option<&str>),
    records: impl Fn(&str) -> Option<native::TurnRecords>,
    snapshot: &locust_core::engine_api::PresentationReads,
) {
    for id in eligible_ends(s, now, snapshot) {
        let read = classify_end(id, chrono::Utc::now(), s.data.as_ref(), &s.teammates, &records);
        land_words(s, read, tell, show);
    }
}

/// main/attention-reader.ts:40–78 obtains the record, teammate and parent
/// conversation title asynchronously. The full native ledger (and any older
/// metadata needed to name the conversation) is read only on this worker.
/// The run's actual end-observation time, not when the worker finally wakes,
/// determines whether a finish was long enough to tell.
fn classify_end(
    id: String,
    observed_at: chrono::DateTime<chrono::Utc>,
    store: Option<&locust_core::store::Store>,
    roster: &[Teammate],
    read: &dyn Fn(&str) -> Option<native::TurnRecords>,
) -> EndRead {
    let Some(turn) = read(&id).filter(|turn| turn.metadata["missionId"].as_str() == Some(id.as_str())) else {
        return EndRead { id, words: None, completed_route: None };
    };
    let text = |key: &str| turn.metadata[key].as_str().unwrap_or_default().to_owned();
    let completed_route = turn.events.iter().rev().find(|event| {
        matches!(event["type"].as_str(), Some("run.completed" | "run.failed" | "run.cancelled" | "run.started"))
    }).filter(|event| event["type"] == "run.completed")
        .map(|_| (text("runtime"), text("resolvedRouteId"), turn.metadata.get("cloudComputer")
            .is_some_and(|mark| !mark.is_null() && mark != &serde_json::Value::Bool(false))));
    let words = classify_end_words(&id, &turn, observed_at, store, roster, read);
    EndRead { id, words, completed_route }
}

fn classify_end_words(
    id: &str, turn: &native::TurnRecords, observed_at: chrono::DateTime<chrono::Utc>,
    store: Option<&locust_core::store::Store>, roster: &[Teammate], read: &dyn Fn(&str) -> Option<native::TurnRecords>,
) -> Option<Words> {
    let owner = store.and_then(|store| locust_core::people::owner_of(store, id));
    let name = owner.as_deref().and_then(|id| roster.iter().find(|mate| mate.id == id)).map(|mate| mate.name.as_str());
    let notice = attention::ended_notice(id, &turn.events, turn.metadata["runtime"].as_str().unwrap_or(""), name, || {
        let titles = store.and_then(|store| locust_core::people::team(store).ok())
            .map(|file| file["missionTitles"].clone()).unwrap_or_default();
        let named = store.map(locust_core::conversation_names::names).unwrap_or_default();
        attention::conversation_title_or(id, &titles, &named, |mission| {
            if mission == id { Some(turn.metadata.clone()) }
            else { read(mission).filter(|turn| turn.metadata["missionId"].as_str() == Some(mission)).map(|turn| turn.metadata) }
        })
    });
    if let Some(notice) = notice { return Some(Words::Notice(notice)); }
    finish_of_named(turn, name, observed_at).map(Words::Finish)
}

/// One reader at a time, in order. A result that arrives while the engine's
/// answer is unknown is not consumed until the next *known* presentation.
/// If carry-on has since taken it, or it is still live, don't claim a finish.
fn poll_end_reads(
    s: &mut State,
    snapshot: &locust_core::engine_api::PresentationReads,
    tell: bool,
    show: &mut impl FnMut(&str, &str, Option<&str>),
) -> bool {
    let mut changed = false;
    if s.attention_reads.active && !s.attention_reads.job.is_pending() {
        s.attention_reads.ready = s.attention_reads.job.take();
        s.attention_reads.active = false;
    }
    if let Some(ready) = s.attention_reads.ready.as_ref() {
        if snapshot.owns(&ready.id) || snapshot.may_tell_of_end(&ready.id).is_none() {
            return false;
        }
        let ready = s.attention_reads.ready.take().unwrap();
        if snapshot.may_tell_of_end(&ready.id) == Some(true) {
            changed |= land_words(s, ready, tell, show);
        }
    }
    if s.attention_reads.active { return changed; }
    while let Some(task) = s.attention_reads.pending.front() {
        // Recheck authority before a queued read, too. No disk work for an
        // ending that was carried on while its predecessor was being read.
        if snapshot.owns(&task.id) || snapshot.may_tell_of_end(&task.id).is_none() { return changed; }
        let task = s.attention_reads.pending.pop_front().unwrap();
        if snapshot.may_tell_of_end(&task.id) != Some(true) { continue; }
        let store = s.data.clone();
        let roster = s.teammates.clone();
        #[cfg(test)]
        let read = s.attention_reads.test_read.clone().unwrap_or_else(|| Arc::new(native::turn_records));
        #[cfg(not(test))]
        let read: RecordReader = Arc::new(native::turn_records);
        s.attention_reads.active = true;
        s.attention_reads.job.request((task, store, roster), move |(task, store, roster)| {
            classify_end(task.id, task.observed_at, store.as_ref(), &roster, read.as_ref())
        });
        break;
    }
    changed
}

fn land_words(s: &mut State, ended: EndRead, tell: bool, show: &mut impl FnMut(&str, &str, Option<&str>)) -> bool {
    match ended.words {
        Some(Words::Notice(notice)) if tell => show(&notice.title, &notice.body, notice.opens.as_deref()),
        Some(Words::Finish(finish)) => {
            hold_finish(s, finish, Some(ended.id));
        }
        _ => {}
    }
    ended.completed_route.is_some_and(|(runtime, route, cloud)| {
        crate::agents_section::completed_turn(s, &runtime, &route, cloud)
    })
}

/// Pull-request watches enter the same four-second burst as ordinary finishes
/// (main/index.ts:3597–3604; attention.ts:158–171,203–206). They open no mission.
pub(super) fn pull_request_news(s: &mut State, news: &locust_core::pull_requests::PullRequestNews) {
    hold_finish(s, (format!("Pull request #{}", news.number), format!("{}.", news.said)), None);
}

fn hold_finish(s: &mut State, words: (String, String), mission: Option<String>) {
    if s.finishes.is_empty() {
        s.finishes_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(attention::FINISH_WINDOW_MS));
    }
    s.finishes.push(words);
    // Only conversation IDs enter this list; a later PR must not replace one.
    if let Some(mission) = mission { s.finish_ids.push(mission); }
}

pub(super) fn wake_finish(s: &State, tx: &mut Tx) {
    if let Some(due) = s.finishes_due {
        tx.wake_after(due.saturating_duration_since(std::time::Instant::now()));
    }
}

/// finishedToast, read from a turn's record: who, the first line of the last thing said, how long it took, said for a
/// turn that completed or failed and that the person started; nothing for a stop, a room's or a relay's turn, or one
/// with no start time (it reads as 0 ms, under the minute worth telling).
fn finish_of_named(turn: &native::TurnRecords, name: Option<&str>, at: chrono::DateTime<chrono::Utc>) -> Option<(String, String)> {
    let end = turn.events.iter().rev().find(|e| matches!(e["type"].as_str(), Some("run.completed" | "run.failed" | "run.cancelled")));
    let kind = end.and_then(|e| e["type"].as_str()).unwrap_or("");
    let started = turn.metadata["createdAt"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
    let took = started.map(|t| (at - t.with_timezone(&chrono::Utc)).num_milliseconds().max(0) as u64).unwrap_or(0);
    attention::finished_toast(
        kind == "run.completed",
        kind == "run.failed",
        turn.metadata["startedBy"].is_null(),
        took,
        name,
        locust_core::carry_on::latest_final(&turn.events).as_deref(),
        end.and_then(|e| e["payload"]["message"].as_str()),
    )
}

/// approvalArrived: a card raised since the last look is said once, and only while the window is elsewhere; a click
/// brings Locust forward (the system does) and opens the card's conversation.
pub(super) fn say_card(s: &mut State, card: &locust_core::approval::Request, tell: bool, show: &mut impl FnMut(&str, &str, Option<&str>)) {
    if !s.told_cards.insert(card.approval_id.clone()) || !tell {
        return;
    }
    let notice = card_notice(s, card);
    show(&notice.title, &notice.body, notice.opens.as_deref());
}

/// attention-reader.ts: a turn that ended waiting for the person, with a card asking them something or at its account
/// limit, is said at once while the window is elsewhere, and not at all while it is in front. Both replace the
/// regular finish: a person who has to answer should not also hear that the turn is done.
#[cfg(test)]
pub(super) fn say_ended(s: &State, id: &str, turn: &native::TurnRecords, tell: bool, show: &mut impl FnMut(&str, &str, Option<&str>)) -> bool {
    let Some(notice) = ended_turn_notice(s, id, turn) else { return false };
    if tell {
        show(&notice.title, &notice.body, notice.opens.as_deref());
    }
    true
}

/// Finishes gathered for four seconds, said as one, and only if the window is still elsewhere when they are due.
pub(super) fn say_finishes(s: &mut State, now: std::time::Instant, tell: bool, show: &mut impl FnMut(&str, &str, Option<&str>)) {
    if !s.finishes_due.is_some_and(|due| now >= due) {
        return;
    }
    let said = std::mem::take(&mut s.finishes);
    let ids = std::mem::take(&mut s.finish_ids);
    s.finishes_due = None;
    if tell && !said.is_empty() {
        let (title, body) = attention::finished_text(&said);
        // Several finishes said as one open the newest of them.
        show(&title, &body, ids.last().map(String::as_str));
    }
}

/// The teammate a turn is the work of, by its name in the window's roster; None is said as "A teammate".
fn owner_name(s: &State, mission: &str) -> Option<String> {
    let id = locust_core::people::owner_of(s.data.as_ref()?, mission)?;
    s.teammates.iter().find(|t| t.id == id).map(|t| t.name.clone())
}

/// conversationAttentionTitle: the conversation a notification names, from the sidebar's titles and the records.
fn title_of(s: &State, mission: &str) -> String {
    let titles = s.data.as_ref().and_then(|store| locust_core::people::team(store).ok()).map(|file| file["missionTitles"].clone()).unwrap_or_default();
    let named = s.data.as_ref().map(locust_core::conversation_names::names).unwrap_or_default();
    // Only the top of each turn's record: this runs on the window's thread, once for every turn the conversation has.
    attention::conversation_title_or(mission, &titles, &named, native::turn_header)
}

/// approvalArrived: a card waiting for the person, its teammate and conversation named; a click opens its turn.
pub(super) fn card_notice(s: &State, card: &locust_core::approval::Request) -> attention::Notice {
    let question = card.kind == locust_core::approval::Kind::Question;
    attention::approval_notice(&card.mission_id, question, &card.summary, owner_name(s, &card.mission_id).as_deref(), Some(&title_of(s, &card.mission_id)))
}

/// attention-reader.ts onRunEnded: what a turn that ended waiting for the person raises, if anything.
#[cfg(test)]
pub(super) fn ended_turn_notice(s: &State, id: &str, turn: &native::TurnRecords) -> Option<attention::Notice> {
    attention::ended_notice(id, &turn.events, turn.metadata["runtime"].as_str().unwrap_or(""), owner_name(s, id).as_deref(), || title_of(s, id))
}

#[cfg(test)]
#[path = "attention_watch_tests.rs"]
mod attention_watch_tests;

//! Finished-turn totals, derived from the same rows as the activity card.
use crate::ledger::{Item, Status};
use serde_json::Value;
#[derive(Clone, Debug, PartialEq)]
pub struct Segment { pub key: String, pub text: String, pub tone: Option<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct Notice { pub level: String, pub message: String, pub source: String }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace { pub segments: Vec<Segment>, pub notices: Vec<Notice>, pub changed_paths: Vec<String> }
impl Trace { pub fn text(&self) -> String { self.segments.iter().map(|s|s.text.as_str()).collect::<Vec<_>>().join(" · ") } }
/// missionView.ts:1457 `keptForTheRecord` (3f8b2e0b2): a usage window is state the host keeps, and how long a start took
/// is a measurement; both stay in the saved record and neither is drawn, so never a notice at a turn's foot
/// (missionView.ts:1942, :3857). Claude Code restates its window as often as it reads it: one reply in a long thread
/// wore 13 lines of "7-day window 43% used", one a minute (live drive, 3 Dec 2026).
/// `acp.session` is this app's own (Electron writes no such record): the id an ACP agent's conversation resumes by,
/// which stood under every answer as "OpenCode ACP session opened."
pub fn kept_for_the_record(code: &str) -> bool {
    code.ends_with(".usage_window") || code == "host.start-timing" || code == "acp.session"
}
/// Where missionView's `buildThread` puts one of a turn's events, if it is a runtime's diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticePlace {
    /// Not a diagnostic, or one said nowhere in the turn: a setup note, a record kept, a receipt, a repeat.
    Nowhere,
    /// Under the turn's foot line (`foldNotices`, Thread.tsx:692-705 `lc-shellnotice`).
    Foot,
    /// A row of the thread where it stands (`items.push({type: 'diagnostic'})`, missionView.ts:3909).
    Thread,
}
/// missionView.ts `buildThread`'s walk, its `adapter.diagnostic` case (3838-3917) and the `workBegan` it reads: one
/// place for each event, in order. Only a remark made before the work began, or a record the adapter does not know,
/// goes under the foot; anything said once the work is under way, or the run itself in trouble, is a row of the
/// thread, never the foot. A sentence the turn already said, at its foot or in its thread, is said nowhere again.
pub fn notice_places<'a>(events: impl IntoIterator<Item = &'a Value>) -> Vec<NoticePlace> {
    let mut places = Vec::new();
    // missionView.ts:3372: set by work (3406, 3621, 3726, 3795), never unset within a turn.
    let mut work_began = false;
    let mut thinking_since: Option<i64> = None;
    let mut foot: Vec<String> = Vec::new();
    let mut thread: Vec<String> = Vec::new();
    let mut limits: Vec<String> = Vec::new();
    for e in events {
        let p = &e["payload"];
        let mut place = NoticePlace::Nowhere;
        let item_type = p["itemType"].as_str();
        let reasoning = p["stepKind"] == "reasoning" || item_type.is_some_and(|t| t.to_lowercase().contains("reasoning"));
        match e["type"].as_str().unwrap_or("") {
            // missionView.ts:3386-3406: a helper's call is not the teammate's work.
            "tool.started" if p["parentItemId"].as_str().is_none_or(str::is_empty) => work_began = true,
            "step.started" if item_type != Some("background") => {
                if reasoning { thinking_since = stamp(e); }
                // missionView.ts:3618-3621: a turn opening is not work yet.
                if p["stepKind"] != "turn" { work_began = true; }
            }
            // missionView.ts:3700-3726: a thought with words, or of a second or more, is a row of the work.
            "step.completed" | "step.failed" if item_type != Some("background") && reasoning => {
                let said = p["message"].as_str().is_some_and(|m| !m.trim().is_empty());
                let timed = p["durationMs"].as_f64().filter(|d| d.is_finite() && *d >= 0.0)
                    .or_else(|| Some((stamp(e)? - thinking_since?).max(0) as f64));
                if said || timed.is_some_and(|d| d >= 1000.0) { work_began = true; }
                thinking_since = None;
            }
            "plan.updated" => work_began = true,
            // missionView.ts:695, 736, Thread.tsx:1289: buildThread walks one turn's events, so a new run starts the
            // walk over, as the thread's own `work_began` does (ledger.rs, `run.started`).
            "run.started" => {
                work_began = false;
                thinking_since = None;
                foot.clear();
                thread.clear();
                limits.clear();
            }
            "route.limit_detected" => limits.extend(p["message"].as_str().map(str::to_owned)),
            "adapter.diagnostic" => {
                let code = p["code"].as_str().unwrap_or("");
                let message = p["message"].as_str().unwrap_or("");
                let key = crate::ledger::notice_key(message);
                let receipt = matches!(code, "host.turn_checkpoint" | "host.carry_on" | "host.check_fix");
                // missionView.ts:3840, 3856, 3863: a setup note, a record kept, a receipt; 3879: said once a turn.
                if crate::setup_notes::is_setup_note(message) || kept_for_the_record(code) || receipt
                    || foot.contains(&key) || thread.contains(&key) {
                    // Said nowhere.
                } else if code.ends_with(".unknown_event") || code.ends_with(".background_tasks_changed")
                    || (!work_began && !(code.ends_with(".runtime_error") || code.ends_with(".notification") || code.ends_with(".context_compacted"))) {
                    // missionView.ts:3883-3902.
                    place = NoticePlace::Foot;
                    foot.push(key);
                } else if !limits.iter().any(|l| crate::failure_words::same_sentence(l, message)) {
                    // missionView.ts:3908: a limit card that already names it is enough.
                    place = NoticePlace::Thread;
                    thread.push(key);
                }
            }
            _ => {}
        }
        places.push(place);
    }
    places
}
/// The notices drawn under a finished turn's foot line (missionView.ts:4162 `notices: foldNotices`). The host's own
/// notes stay out (Rust says them as cards and rows of their own), and an empty sentence says nothing.
pub fn foot_notices(events: &[Value]) -> Vec<Notice> {
    foot_notices_from(events.iter())
}

fn foot_notices_from<'a>(events: impl Iterator<Item = &'a Value> + Clone) -> Vec<Notice> {
    events.clone().zip(notice_places(events)).filter(|(_, place)| *place == NoticePlace::Foot).filter_map(|(e, _)| {
        let p = &e["payload"];
        let message = p["message"].as_str().filter(|m| !m.is_empty())?;
        (!p["code"].as_str().unwrap_or("").starts_with("host.")).then(|| Notice {
            level: p["level"].as_str().unwrap_or("info").into(),
            message: crate::ledger::scrub(message),
            source: e["sourceAdapter"].as_str().unwrap_or("").into(),
        })
    }).collect()
}
pub fn outcome(events: &[Value], running: bool) -> &'static str {
    outcome_from(events.iter(), running)
}

pub(crate) fn outcome_from<'a>(events: impl Iterator<Item = &'a Value> + Clone, running: bool) -> &'static str {
    if events.clone().any(|e|e["type"]=="run.failed") {"failed"} else if events.clone().any(|e|e["type"]=="run.cancelled") {"cancelled"} else if running {"running"} else {"completed"}
}
fn stamp(e:&Value)->Option<i64> { chrono::DateTime::parse_from_rfc3339(e["occurredAt"].as_str()?).ok().map(|t|t.timestamp_millis()) }
/// A run's duration (missionView's `runSpanMs`): its earliest event to its latest, or None with fewer than two times
/// to read. One clock for a run: the closing line says this, never the time from the record's creation to its last
/// write (Yurt's beta report, 2026-09-23, #14: 37s on the fold and 43s on the row for one mission).
pub fn run_span_ms(events:&[Value])->Option<u64> {
    run_span_from(events.iter())
}
fn run_span_from<'a>(events: impl Iterator<Item = &'a Value>)->Option<u64> {
    let times=events.filter_map(stamp).collect::<Vec<_>>();
    if times.len()<2 {return None;}
    Some((times.iter().max()?-times.iter().min()?).max(0) as u64)
}
/// Whether a stopped turn may say "nothing was changed". Electron says it whenever no file edit was recorded, but a
/// command or a subagent can change files and name none, and a connector reaches past the folder in every mode. So:
/// never after a connector call, and else in Ask and Plan (`read_only`: nothing there can write to the folder) or when
/// every step only looked at something. A call that was refused never ran.
fn nothing_can_have_changed(items:&[Item],read_only:bool)->bool {
    items.iter().all(|item|{
        let Item::Tool{name,detail,..}=item else {return true;};
        if matches!(detail.runtime_status.as_str(),"refused"|"declined") {return true;}
        if crate::mcp_names::mcp_tool_parts(name).is_some() || crate::mcp_names::is_bare_connector_tool(name)
            || detail.recorded_step.as_ref().is_some_and(|step|step.connector) {return false;}
        let looked=||crate::steps_line::kind_of(name,detail)==crate::steps_line::Kind::Tool
            && matches!(crate::steps_line::tool_looks_at(name),Some("read"|"list"|"glob"|"search"|"web"|"plan"));
        (read_only || looked()) && nothing_can_have_changed(&detail.children,read_only)
    })
}
pub fn activity_trace(items:&[Item],events:&[Value],outcome:&str)->Trace {
    activity_trace_in(items, events, outcome, None, None)
}
pub fn activity_trace_in(items:&[Item],events:&[Value],outcome:&str,may_edit:Option<bool>,workspace:Option<&str>)->Trace {
    activity_trace_of(items, events, outcome, may_edit, workspace, false)
}
/// `trimmed`: the turn is longer than its display window (`ledger::EVENT_WINDOW`), so these events are not all of it.
/// Its counts then say "at least", a lone command is counted rather than named, and "no files changed" is never said
/// (missionView's activityTrace, review 2026-10-15 C4: a 600-call turn read "596 tool calls").
pub fn activity_trace_of(items:&[Item],events:&[Value],outcome:&str,may_edit:Option<bool>,workspace:Option<&str>,trimmed:bool)->Trace {
    activity_trace_from(items, events.iter(), outcome, may_edit, workspace, trimmed)
}

pub(crate) fn activity_trace_from<'a>(items:&[Item],events:impl Iterator<Item = &'a Value> + Clone,outcome:&str,may_edit:Option<bool>,workspace:Option<&str>,trimmed:bool)->Trace {
    let mut out=Trace { changed_paths: crate::activity_entries::changed_paths(items), ..Default::default() };
    let mut push=|key:&str,text:String,amber:bool| out.segments.push(Segment{key:key.into(),text,tone:amber.then(||"amber".into())});
    let ms=run_span_from(events.clone()).unwrap_or(0);
    let stopped=matches!(outcome,"failed"|"cancelled");
    push("duration",format!("{}{}",if stopped{"stopped at "}else{""},crate::ledger::duration_text(ms)),false);
    let edits=crate::activity_entries::file_count(&out.changed_paths, workspace);
    if outcome=="cancelled" && edits==0 && !trimmed && nothing_can_have_changed(items,may_edit==Some(false)) {push("nothing","nothing was changed".into(),false);out.segments.last_mut().unwrap().tone=Some("muted".into());}
    let mut thought=0;let mut open=std::collections::HashMap::new();
    for e in events.clone() {let p=&e["payload"];let id=p["itemId"].as_str().unwrap_or("reasoning");
        if p["stepKind"]=="reasoning" {if e["type"]=="step.started" {if let Some(t)=stamp(e){open.insert(id,t);}} else if matches!(e["type"].as_str(),Some("step.completed"|"step.failed")) {if let (Some(a),Some(b))=(open.remove(id),stamp(e)){thought+=(b-a).max(0) as u64;}}}
    }
    // A fresh closure keeps mutations local and leaves the optional muted segment intact.
    let mut push=|key:&str,text:String,amber:bool| out.segments.push(Segment{key:key.into(),text,tone:amber.then(||"amber".into())});
    if thought>=1000 {push("thought",format!("thought {}",crate::ledger::duration_text(thought)),false);}
    if let Some(steps)=items.iter().rev().find_map(|i|if let Item::Plan{steps,..}=i{Some(steps)}else{None}).filter(|s|!s.is_empty()) {push("steps",format!("{} of {} step{}",steps.iter().filter(|s|s.state=="done").count(),steps.len(),if steps.len()==1{""}else{"s"}),false);}
    let helpers=items.iter().filter_map(|i|if let Item::Tool{status,detail,..}=i {detail.helper.then_some((*status,detail))}else{None}).collect::<Vec<_>>();
    if !helpers.is_empty() {let failed=helpers.iter().filter(|(s,_)|*s==Status::Failed).count();let silent=if outcome=="running"{0}else{helpers.iter().filter(|(s,_)|*s==Status::Running).count()};let n=helpers.len();let mut text=format!("asked {n} subagent{}",if n==1{""}else{"s"});if failed>0{text+=&if n==1{" · it failed".into()}else{format!(" · {failed} failed")};}else if silent>0{text+=&if n==1{" · it did not report".into()}else{format!(" · {silent} did not report")};}push("subagents",text,failed+silent>0);}
    let shells=items.iter().filter_map(|i|if let Item::Tool{name,summary,status,detail}=i { (crate::steps_line::kind_of(name,detail)==crate::steps_line::Kind::Shell && !matches!(detail.runtime_status.as_str(),"refused"|"declined")).then_some((summary,status,detail)) }else{None}).collect::<Vec<_>>();
    // missionView.ts:3392,3445 (3f8b2e0b2): a command step is named without the shell that launched it.
    let names=shells.iter().map(|(summary,_,d)|crate::shell_words::without_setup(&crate::shell_words::without_shell_wrapper(if d.arguments.is_empty(){summary}else{&d.arguments})).to_owned()).collect::<Vec<_>>();
    if shells.len()==1 && !trimmed {let command=crate::shell_words::displayed_command(&names[0]);let command=crate::shell_words::without_setup(&command).lines().next().unwrap_or("").trim();if !command.is_empty(){let named=if command.chars().count()>60{format!("{}…",command.chars().take(59).collect::<String>())}else{command.into()};let result=crate::command_outcomes::commands_run_text(crate::command_outcomes::commands_run(items,outcome!="running"),&[]);let amber=result.as_ref().is_some_and(|r|r.amber);let suffix=result.filter(|r|r.amber).and_then(|r|r.text.split_once(" · ").map(|(_,s)|format!(" · {s}"))).unwrap_or_default();push("commands",format!("{} {named}{suffix}",if outcome=="running" && *shells[0].1==Status::Running{"running"}else{"ran"}),amber);}}
    else if let Some(result)=crate::command_outcomes::commands_run_text(crate::command_outcomes::commands_run(items,outcome!="running"),if trimmed{&[]}else{&names}){let text=if trimmed{result.text.replacen("ran ","ran at least ",1)}else{result.text};push("commands",text,result.amber);}
    let calls=items.iter().filter(|i|matches!(i,Item::Tool{name,status,detail,..} if match crate::steps_line::kind_of(name,detail) {crate::steps_line::Kind::Tool=>true,crate::steps_line::Kind::Edit=>*status==Status::Failed,_=>false})).count();
    let at_least=if trimmed{"at least "}else{""};
    if calls>0 {push("calls",format!("{at_least}{calls} {}tool call{}",if shells.is_empty(){""}else{"other "},if calls==1{""}else{"s"}),false);}
    if edits>0 {push("files",format!("{at_least}{edits} file{}",if edits==1{""}else{"s"}),false);}
    else if outcome=="completed" && may_edit==Some(true) && !trimmed && !events.clone().any(|e|e["type"]=="adapter.diagnostic" && e["payload"]["code"]=="host.shared_workspace") {
        push("files","no files changed".into(),false);
    }
    for state in ["refused","declined"] {let count=items.iter().filter(|i|matches!(i,Item::Tool{detail,..} if detail.runtime_status==state)).count();if count>0 {push(state,format!("{count} {state}"),true);}}
    out.notices=foot_notices_from(events);
    out
}
#[cfg(test)] #[path="activity_trace_tests.rs"] mod tests;
#[cfg(test)] #[path="one_clock_tests.rs"] mod one_clock_tests;

#[cfg(test)] #[path="path_claim_tests.rs"] mod path_claim_tests;

#[cfg(test)]
#[path = "a_refused_command_never_ran_tests.rs"]
mod a_refused_command_never_ran_tests;

#[cfg(test)]
#[path = "quota_readings_tests.rs"]
mod quota_readings_tests;

#[cfg(test)]
#[path = "turn_foot_notice_tests.rs"]
mod turn_foot_notice_tests;

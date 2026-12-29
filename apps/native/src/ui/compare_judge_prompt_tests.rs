use super::*;
use locust_core::{approval::{Decision, Request}, approval_rules::RuleEffect, engine_api::EngineApi};
use rune::{Env, Runtime};
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn routes(tune: bool) -> Vec<CompareRoute> {
    ["Current", "How it works", "What it knows"].into_iter().enumerate().map(|(i, label)| {
        let model = if tune { "opencode/example-free".into() } else { format!("opencode/example-free-{i}") };
        let mut route = CompareRoute::new("opencode", &model);
        if tune {
            route.label = Some(label.into());
            route.instructions = Some(["Be concise.", "Check your work.", "Name your assumptions."][i].into());
        }
        route
    }).collect()
}

fn add_compare(store: &locust_core::compare::CompareStore, s: &mut State, tune: bool) -> String {
    add_compare_of_count(store, s, tune, 3)
}

fn add_compare_of_count(store: &locust_core::compare::CompareStore, s: &mut State, tune: bool, count: usize) -> String {
    let cmp = store.create(CreateCompareInput {
        teammate_id: tune.then(|| "tm_wren".into()),
        prompt: "Explain the cause.".into(),
        routes: routes(tune).into_iter().take(count).collect(),
        changes: false,
        changes_in: None,
        blind: true,
        base: None,
        rerun_of: None,
    }).unwrap();
    for (slot, suffix) in [(CompareSlotId::A, "a"), (CompareSlotId::B, "b"), (CompareSlotId::C, "c")].into_iter().take(count) {
        let id = format!("{}_{}", cmp.compare_id, suffix);
        store.add_turn(&cmp.compare_id, slot, &id).unwrap();
        s.compare.snapshots.insert(id.clone(), ledger::Snapshot {
            tip: id,
            items: vec![ledger::Item::Assistant { item_id: "answer".into(), text: "Done.".into(), r#final: true }],
            ..Default::default()
        });
    }
    s.compare.compares.push(store.get(&cmp.compare_id).unwrap().unwrap());
    cmp.compare_id
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..14 { rt.frame(0.05); }
}

// A terminal ledger now starts one durable resolution worker. The
// rendered points/refusal are published only after that worker writes its
// final journal receipt. A completed ledger read alone is not completion.
fn await_draft_result(s:&mut State){
    await_display_ledgers(s);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while s.compare.drafting{
        assert!(std::time::Instant::now()<until,"the draft's final receipt did not arrive");
        poll(s);std::thread::yield_now();
    }
}


#[inline(never)]
fn window_state(tune: bool) -> (Dirs, locust_core::compare::CompareStore, State) {
    let dir = Dirs(std::env::temp_dir().join(format!("locust-compare-rubric-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(dir.0.join("electron/mission-ledger")).unwrap();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let compare_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    let model = |id: &str, name: &str| locust_core::engine::Model { id: id.into(), name: name.into(), efforts: vec![] };
    s.models.insert("opencode".into(), vec![locust_core::engine::Models {
        teammate: None, runtime: "opencode".into(), model: None, effort: None,
        models: vec![model("opencode/judge-free", "Judge Free"), model("opencode/judge-two", "Judge Two"),
            model("opencode/judge-three", "Judge Three")],
    }]);
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(add_compare(&compare_store, &mut s, tune));
    (dir,compare_store,s)
}
/// The window and its state are built in a call of their own, so neither is on the stack while the window is drawn.
#[inline(never)]
fn unsettled(tune:bool)->(Dirs,locust_core::compare::CompareStore,Box<Runtime<State>>){
    let(dir,store,s)=window_state(tune);
    (dir,store,Box::new(Runtime::new(s,crate::view,(1450.,1500.),Env::new(true,1.))))
}
fn window(tune:bool)->(Dirs,locust_core::compare::CompareStore,Box<Runtime<State>>){
    let(dir,store,mut rt)=unsettled(tune);
    settle(&mut rt);(dir,store,rt)
}

fn words(rt: &Runtime<State>) -> String {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n")
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on the comparison"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// case: says it reads the setups without their names, and that one run of each can be luck
#[test]
fn compare_judge_explains_blind_setups_and_why_to_repeat_them() {
    let (_dir, _store, rt) = window(true);
    let text = words(&rt);
    assert!(text.contains("It reads the answers without the setups’ names"), "{text}");
    assert!(text.contains("One run of each setup can be luck. Once the judge has scored them, run the three again, and keep the setup whose scores hold up."));
}

// case: says neither of a comparison of models
#[test]
fn compare_judge_explains_blind_models_without_the_setup_note() {
    let (_dir, _store, rt) = window(false);
    let text = words(&rt);
    assert!(text.contains("It reads the answers without the models’ names"), "{text}");
    assert!(!text.contains("One run of each setup can be luck"));
}

// Records the app's actual judge requests. A fake engine here means no tools, account or network is used.
#[derive(Default)]
struct FakeEngine(Mutex<Vec<(native::Send, Origin)>>, std::sync::atomic::AtomicBool, Mutex<Option<AdmissionGate>>, std::sync::atomic::AtomicBool, Mutex<Option<ReceiptFault>>,
    Mutex<Option<Result<Vec<String>,String>>>,Mutex<Vec<String>>,Mutex<Option<crate::store::Store>>,Mutex<Option<(Option<usize>, String)>>);
struct ReceiptFault {
    store:crate::store::Store,
    fail_at:usize,
    saved:Mutex<Option<Vec<u8>>>,
}
impl ReceiptFault{
    fn answer(&self,count:usize,job:&native::Send,origin:&Origin)->Result<locust_core::engine::Started,String>{
        use serde_json::json;
        let mission=format!("fixture_judge_{count}");
        let marker=origin.window_send_id.as_deref().expect("a marked benchmark admission");
        locust_core::compare::test_marked_admission(&self.store,marker,||{
            let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&self.store,&mission,&job.prompt,
                job.model.as_deref().unwrap_or("account-default"),"fixture",origin.runtime.as_deref().unwrap_or("opencode"),&[],None,
                &json!({"windowSendId":marker})).unwrap();
            if self.fail_at==4&&count==2{
                writer.append("run.failed",json!({"message":"Fixture column failed"}),None).unwrap();
            }else{
                writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
            }
            drop(writer);
            if self.fail_at==count {
                // The row and link have already been read and written.
                // Refuse only the receipt write AFTER this admission.
                let path=self.store.root().join("compares.json");
                *self.saved.lock().unwrap()=Some(std::fs::read(&path).unwrap());
                std::fs::write(path,b"not a compare index").unwrap();
            }
            Ok(locust_core::engine::Started{conversation_id:mission.clone(),mode:"ask".into(),turn:Some(mission)})
        })
    }
}
struct AdmissionGate {
    window: std::thread::ThreadId,
    entered: std::sync::mpsc::Sender<std::thread::ThreadId>,
    release: std::sync::mpsc::Receiver<()>,
}

impl EngineApi for FakeEngine {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, job: native::Send, origin: Origin) -> Result<locust_core::engine::Started, String> {
        let marked = origin.window_send_id.is_some();
        let count = {
            let mut calls = self.0.lock().unwrap();
            calls.push((job, origin));
            calls.len()
        };
        if let Some(gate) = self.2.lock().unwrap().take() {
            let here = std::thread::current().id();
            gate.entered.send(here).unwrap();
            // The synchronous base fails the thread identity assertion without
            // keeping the test window frozen until a timeout.
            if here == gate.window {
                return Err("The fixture reached the host on the window thread.".into());
            }
            gate.release.recv_timeout(std::time::Duration::from_secs(30))
                .expect("The window answers while this host request waits.");
        }
        if let Some((at, reason)) = self.8.lock().unwrap().as_ref() {
            if at.is_none_or(|at| at == count) { return Err(reason.clone()); }
        }
        if self.3.load(std::sync::atomic::Ordering::SeqCst) || self.1.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err("The fixture judge refused the draft.".into());
        }
        if let Some(fault)=self.4.lock().unwrap().as_ref() && marked{
            let calls=self.0.lock().unwrap();let (job,origin)=&calls[count-1];
            return fault.answer(count,job,origin);
        }
        if let Some(store)=self.7.lock().unwrap().as_ref(){
            use serde_json::json;
            let calls=self.0.lock().unwrap();let (job,origin)=&calls[count-1];
            let marker=origin.window_send_id.as_deref().unwrap();
            let mission=format!("fixture_judge_{count}");
            return locust_core::compare::test_marked_admission(store,marker,||{
                locust_core::ledger_write::LedgerWriter::create_runtime_with(store,&mission,&job.prompt,"model","fixture","codex",&[],None,
                    &json!({"windowSendId":marker})).unwrap();
                std::fs::remove_file(store.ledger_dir().unwrap().join(format!("{mission}.jsonl"))).unwrap();
                Ok(locust_core::engine::Started{conversation_id:mission.clone(),mode:"ask".into(),turn:Some(mission)})
            });
        }
        Ok(locust_core::engine::Started { conversation_id: format!("fixture_judge_{count}"), mode: "ask".into(), turn: None })
    }
    fn stop(&self, _: &str) -> Result<String, String> { Err("no live run".into()) }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn stop_mission(&self,id:&str)->Result<String,String>{
        if self.7.lock().unwrap().is_some(){self.6.lock().unwrap().push(id.to_owned());Ok("Stop requested".into())}
        else{Err("This engine does not know the exact mission stop operation.".into())}
    }
    fn running_missions_now(&self)->Result<Vec<String>,String>{
        if let Some(known)=self.5.lock().unwrap().as_ref(){return known.clone();}
        if self.4.lock().unwrap().is_some(){Ok(vec![])}else{Err("Fixture has no exact live list".into())}
    }
    fn waiting(&self) -> Vec<Request> { vec![] }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { Err("no approval".into()) }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { Err("no question".into()) }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { Err("no rule".into()) }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { Err("no carry".into()) }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

// JudgeAsk's textarea and handlers, exercised by the actual window, not by seeding its criteria state.
#[test]
fn compare_judges_use_the_points_typed_in_this_comparison() {
    const CHILD: &str = "LOCUST_COMPARE_RUBRIC_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::compare_judges_use_the_points_typed_in_this_comparison");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(true);
    let id = rt.state.compare.active_id.clone().unwrap();

    let judge = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("compare-ask-judge")).unwrap();
    press(&mut rt, "compare-judge-three-toggle");
    press(&mut rt, "compare-ask-judge");
    assert!(engine.0.lock().unwrap().is_empty(), "blank points sent no turns");
    // CompareView.tsx:737,759: a blank panel is disabled and explains why, before a press.
    assert!(!judge(&rt).focusable);
    assert_eq!(judge(&rt).help.as_deref(), Some("Write the points they vote on first"));
    assert!(rt.state.compare.problem.is_none(), "the disabled press does not enter the refusal path");

    let available = rt.state.models["opencode"].clone();
    rt.update(|s, _| {
        s.models.get_mut("opencode").unwrap()[0].models.truncate(1);
        s.compare.criteria.entry(id.clone()).or_default().replace_text("Enough written points");
    });
    press(&mut rt, "compare-ask-judge");
    assert!(engine.0.lock().unwrap().is_empty(), "three judges cannot silently become one");
    // CompareView.tsx:737,759: too few models still disables even with written points.
    assert!(!judge(&rt).focusable);
    assert!(rt.state.compare.problem.is_none(), "no insufficient-model refusal is shown after pressing");
    rt.update(|s, _| {
        s.models.insert("opencode".into(), available);
        s.compare.criteria.remove(&id);
    });
    settle(&mut rt);

    let points = "Names a price for five seats\nNames the assumptions";
    press(&mut rt, "compare-judge-criteria");
    rt.paste(points);
    settle(&mut rt);
    assert_eq!(rt.state.compare.criteria.get(&id).map(|edit| edit.text.as_str()), Some(points), "the points field accepted actual typing");
    let mut other = None;
    rt.update(|s, _| { other = Some(add_compare(&store, s, false)); s.compare.active_id = other.clone(); });
    settle(&mut rt);
    assert!(!words(&rt).contains("Names a price for five seats"), "another comparison did not inherit the points");
    press(&mut rt, "compare-ask-judge");
    assert!(engine.0.lock().unwrap().is_empty(), "another comparison did not send the points");
    let other = other.unwrap();
    rt.update(|s, _| s.compare.active_id = Some(id.clone()));
    settle(&mut rt);

    press(&mut rt, "compare-ask-judge");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    let captured = engine.0.lock().unwrap();
    assert_eq!(captured.len(), 3, "the real Ask press sends to all three distinct judges");
    let names: HashSet<_> = captured.iter().map(|(job, _)| job.model.as_deref().unwrap()).collect();
    assert_eq!(names, HashSet::from(["opencode/judge-free", "opencode/judge-two", "opencode/judge-three"]));
    for (job, origin) in captured.iter() {
        assert!(job.prompt.contains("1. Names a price for five seats") && job.prompt.contains("2. Names the assumptions"), "each judge got the typed points: {:?}", job.prompt);
        assert!(job.prompt.contains("Answer A:") && !job.prompt.contains("How it works"), "only answer letters go to the judge");
        assert_eq!(origin.mode, Some(locust_core::approval::Mode::Ask));
    }
    drop(captured);
    let saved = store.get(&id).unwrap().unwrap();
    assert!(saved.kept.is_none());
    let judge = saved.judge.expect("the button recorded its judge");
    assert_eq!(judge.criteria.as_deref(), Some(points));
    assert_eq!(judge.panel.len(), 2);

    // A draft requested in the other comparison must not land in this one's textarea.
    rt.update(|s, _| s.compare.active_id = Some(other.clone()));
    settle(&mut rt);
    press(&mut rt, "compare-draft-points");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    let draft = rt.state.compare.draft_mission_id.clone().expect("Draft the points asked the engine");
    let ledger_dir = rt.state.data.as_ref().unwrap().ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();
    use serde_json::json;
    let rows = [
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":draft,"runtime":"opencode","model":"opencode/judge-free","prompt":"Draft","createdAt":"2026-10-21T12:00:00Z"}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta",
            "payload":{"itemId":"draft","text":"POINT 1: Explains the cause.","operation":"replace","final":true}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
    ];
    std::fs::write(ledger_dir.join(format!("{draft}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some(id.clone());
        await_draft_result(s);
    });
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some(points));
    assert_eq!(rt.state.compare.criteria.get(&other).map(|e| e.text.as_str()), Some("Explains the cause."), "drafted points belong to the comparison that asked");
}

// Tab moves on from an open list, and the list and the cover over the page go with it, as every other list here.
#[test]
fn tab_closes_the_judge_list_it_leaves() {
    let (_dir, _store, mut rt) = window(false);
    press(&mut rt, "compare-judge-model");
    assert!(rt.state.compare.judge_menu.is_some(), "the press opened it");
    rt.key(rune::Key::Tab.into());
    settle(&mut rt);
    assert!(rt.state.compare.judge_menu.is_none());
}

// case: CompareView.tsx:704–724 sends the explicitly chosen model to Judge.
#[test]
fn the_compare_judge_picker_writes_the_selected_route_and_uses_it() {
    const CHILD: &str = "LOCUST_COMPARE_JUDGE_PICK_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::the_compare_judge_picker_writes_the_selected_route_and_uses_it");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _, mut rt) = window(false);
    press(&mut rt, "compare-judge-model");
    press(&mut rt, "compare-judge-option-0-opencode:opencode/judge-two");
    assert_eq!(rt.state.compare.judge_picks[0].as_deref(), Some("opencode:opencode/judge-two"));
    assert!(engine.0.lock().unwrap().is_empty(), "picking a model does not ask it");
    press(&mut rt, "compare-ask-judge");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    let captured = engine.0.lock().unwrap();
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].0.model.as_deref(), Some("opencode/judge-two"));
}

// case: CompareView.tsx:528–539,943–962 asks a third model the same question without changing the kept one.
#[test]
fn asking_another_model_after_keeping_preserves_the_kept_slot() {
    const CHILD: &str = "LOCUST_COMPARE_ADD_MODEL_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::asking_another_model_after_keeping_preserves_the_kept_slot");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(false);
    let mut id = String::new();
    rt.update(|s, _| {
        id = add_compare_of_count(&store, s, false, 2);
        store.keep(&id, CompareSlotId::A, None).unwrap();
        s.compare.active_id = Some(id.clone());
        reload_compares(s);
        crate::compare_view::wait_for_compares(s);
    });
    settle(&mut rt);
    assert!(words(&rt).contains("ASK ANOTHER MODEL"));
    press(&mut rt, "compare-add-model-picker");
    press(&mut rt, "compare-judge-option-3-opencode:opencode/judge-two");
    assert!(engine.0.lock().unwrap().is_empty(), "selecting never sends");
    press(&mut rt, "compare-add-model");
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    let saved = store.get(&id).unwrap().unwrap();
    assert_eq!(saved.kept.unwrap().slot, CompareSlotId::A);
    assert_eq!(saved.slots[2].route.model, "opencode/judge-two");
    let calls = engine.0.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0.prompt, "Explain the cause.");
}

#[test]
fn three_judge_choices_preserve_distinct_picks_and_prefer_available_free_models() {
    // apps/desktop/src/renderer/src/three-judges-vote.test.tsx:55
    // case: offers each judge a model the others are not, and holds a pick while it is offered
    let choice = |k: &str, is_free| ModelChoice {
        key: k.into(), runtime: "codex".into(), model: k.into(), account: None, label: k.into(), is_free,
    };
    let choices = ["x", "y", "z", "w"].map(|k| choice(k, false));
    let x = Some("x".into());
    assert_eq!(three_judges(&choices, &[x.clone(), None, None], 3), ["x","y","z"]);
    assert_eq!(three_judges(&choices, &[x.clone(), Some("w".into()), None], 3), ["x","w","y"]);
    assert_eq!(three_judges(&choices, &[x.clone(), x.clone(), None], 3), ["x","y","z"]);
    assert_eq!(three_judges(&choices[..2], &[x, None, None], 3), ["x","y"]);
    let mut priced = [choice("codex:sol", false), choice("codex:astra", false), choice("opencode:a-free", true), choice("opencode:b-free", true)];
    assert_eq!(three_judges(&priced, &[None,None,None], 3), ["codex:sol", "opencode:a-free", "opencode:b-free"]);
    priced[2].is_free = false;
    priced[3].is_free = false;
    assert_eq!(three_judges(&priced, &[None,None,None], 3), ["codex:sol", "codex:astra", "opencode:a-free"]);
    assert_eq!(joined_names(&["Codex".into(), "Ling 3.1".into(), "Muse Spark".into()]), "Codex, Ling 3.1 and Muse Spark");
}

#[test]
fn the_live_compare_only_offers_to_draft_empty_points_with_a_judge() {
    // apps/desktop/src/renderer/src/three-judges-vote.test.tsx:112
    // case: offers to draft the points on the judge picked, while the box is empty (0.766)
    let (_dir, _store, mut rt) = window(false);
    let id = rt.state.compare.active_id.clone().unwrap();
    let choices = judge_choices(&rt.state);
    let selected = &choices[1];
    let model = selected.label.clone();
    let key = selected.key.clone();
    rt.update(|s, _| {
        s.compare.judge_picks_for = Some(id.clone());
        s.compare.judge_picks = [Some(key), None, None];
    });
    settle(&mut rt);
    assert!(rt.find("compare-draft-points").is_some());
    assert!(words(&rt).contains(&format!("from your question with {model}, then edit them.")));
    rt.update(|s, _| {
        s.compare.criteria.insert(id.clone(), rune::TextEdit::new("A person's point"));
    });
    settle(&mut rt);
    assert!(rt.find("compare-draft-points").is_none());
}

// compare-reruns.ts asks the engine first and writes the comparison after. A turn the engine took whose comparison
// could not be written is still running, so the window names it instead of dropping the failure.
#[test]
fn a_benchmark_run_that_started_but_could_not_be_written_down_is_named() {
    const CHILD: &str = "LOCUST_COMPARE_RERUN_RECEIPT_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::a_benchmark_run_that_started_but_could_not_be_written_down_is_named");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    // An unknown receipt ends a batch instead of starting its remaining
    // columns. Exercise both actual runner paths on independently saved rows:
    // first admission whose index write fails, then the once-only retry of B.
    // Electron compare-reruns.ts:62–165; the safer stopped-on-unknown rule
    // preserves the original requirement to name every admitted lost receipt.
    for fail_at in [1,4]{
        let (_kept, kept_store, mut kept) = window(false);
        kept.state.browser.initialized=true;
        assert!(ensure_reruns(&mut kept.state).is_some(),"the mounted profile owns its receipt lane");
        let store=kept.state.data.clone().unwrap();
        let engine=Arc::new(FakeEngine::default());
        *engine.4.lock().unwrap()=Some(ReceiptFault{store:store.clone(),fail_at,saved:Mutex::new(None)});
        let cmp=kept_store.create(CreateCompareInput{
            teammate_id:None,prompt:"Explain the cause.".into(),routes:routes(false),
            changes:false,changes_in:None,blind:false,base:None,rerun_of:None,
        }).unwrap();
        let compare=kept_store.judge(&cmp.compare_id,CompareRoute::new("opencode","opencode/example-free"),"fixture_origin_judge",None,vec![]).unwrap();
        let host=Arc::new(NativeRerunsHost{
            store:store.clone(),cmp_store:kept_store.clone(),folder:Some(store.root().to_path_buf()),
            progress:Arc::clone(&kept.state.compare.rerun_progress),dirty:Arc::clone(&kept.state.compare.rerun_dirty),
            receipt_problems:Arc::clone(&kept.state.compare.rerun_receipt_problems),
            recovery_live:None,engine:Some(engine.clone()),waker:Default::default(),
        });
        let runner=CompareReruns::new(kept_store.clone(),host.clone());
        let operation=locust_core::compare::begin_operation(&store,&compare.compare_id).unwrap();
        runner.start_checked(compare,1,false,host,operation).unwrap();
        let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
        while !runner.progress().is_empty(){
            assert!(std::time::Instant::now()<until,"the benchmark never returned its failed receipt");
            std::thread::yield_now();
        }
        // Restore the precise saved index after the worker has answered.
        // This is a fixture fault only, not a retry of the request.
        let saved=engine.4.lock().unwrap().as_ref().unwrap().saved.lock().unwrap().take().unwrap();
        std::fs::write(store.root().join("compares.json"),saved).unwrap();
        let calls=engine.0.lock().unwrap();
        assert_eq!(calls.len(),fail_at,"each admitted column started once; an unknown receipt stops the batch");
        if fail_at==4{
            let keys:Vec<_>=calls.iter().map(|(_,o)|o.slot.as_ref().unwrap().key.clone()).collect();
            assert_ne!(keys[0],keys[1]);assert_ne!(keys[1],keys[2]);assert_eq!(keys[1],keys[3],"only B was retried");
        }
        drop(calls);
        kept.update(|s,_|{s.compare.problem=None;poll(s);});
        assert_eq!(kept.state.compare.problem.as_deref(),Some(locust_core::compare::admitted_receipt_problem(&format!("fixture_judge_{fail_at}")).as_str()));
        let child=kept_store.list().unwrap().into_iter().find(|row|row.rerun_of.is_some()).unwrap();
        assert!(!child.settled,"unknown receipt stays held, not complete");
    }
}

// App.tsx:9928–9929; CompareView.tsx:721–733,797: the refusal sits in
// the judge's own section, not in the top bar, and a retry clears it.
#[test]
fn a_refused_rubric_draft_says_why_in_the_judges_section() {
    const CHILD: &str = "LOCUST_COMPARE_DRAFT_REFUSAL_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::a_refused_rubric_draft_says_why_in_the_judges_section");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(FakeEngine::default());
    engine.1.store(true, std::sync::atomic::Ordering::SeqCst);
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _store, mut rt) = window(false);
    rt.state.browser.initialized = true;
    press(&mut rt, "compare-draft-points");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 1, "one actual press, one request");
    let elements = rt.elements();
    let note = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-draft-problem"))
        .expect("the judge's refusal must be drawn");
    let draft = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-draft-line")).unwrap();
    assert_eq!(note.text.as_deref(), Some("The fixture judge refused the draft."));
    assert!(note.rect[1] >= draft.rect[1] + draft.rect[3] - 0.5, "the note is below the draft offer");
    assert!(rt.find("compare-problem").is_none(), "not a top-bar notice");
    let id = rt.state.compare.active_id.clone().unwrap();
    // The refusal belongs to the comparison it was asked in: another one's is never drawn here.
    let mine = rt.state.compare.draft_problem.take();
    rt.update(|s, _| s.compare.draft_problem = Some(("another-comparison".into(), "Somebody else's refusal.".into())));
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("compare-draft-problem")));
    rt.update(|s, _| s.compare.draft_problem = mine);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.state.compare.criteria.get(&id).is_none_or(|e| e.text.is_empty()));
    press(&mut rt, "compare-draft-points");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 2, "the real retry can be pressed");
    assert!(rt.find("compare-draft-problem").is_none(), "retry clears the refusal");
}

// Electron main/index.ts:8450: a draft that finished without any readable
// points tells the person to write them or pick another model.
// CompareView.tsx:721–733,797: the notice belongs to the judge's own box.
#[test]
fn a_finished_rubric_draft_without_points_says_so_and_can_be_asked_again() {
    const CHILD: &str = "LOCUST_COMPARE_EMPTY_DRAFT_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::a_finished_rubric_draft_without_points_says_so_and_can_be_asked_again");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _store, mut rt) = window(false);
    rt.state.browser.initialized = true;
    let id = rt.state.compare.active_id.clone().unwrap();
    let complete = |rt: &mut Runtime<State>, words: &str| {
        let draft = rt.state.compare.draft_mission_id.clone().expect("the mounted draft button admitted a run");
        let ledger_dir = rt.state.data.as_ref().unwrap().ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger_dir).unwrap();
        use serde_json::json;
        let rows = [
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":draft,"runtime":"opencode","model":"opencode/judge-free","prompt":"Draft","createdAt":"2026-10-21T12:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta",
                "payload":{"itemId":"draft","text":words,"operation":"replace","final":true}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
        ];
        std::fs::write(ledger_dir.join(format!("{draft}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        rt.update(|s, _| { await_draft_result(s); });
        settle(rt);
    };
    press(&mut rt, "compare-draft-points");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    complete(&mut rt, "I have no rubric to offer.");
    let elements = rt.elements();
    let note = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-draft-problem"))
        .expect("the judge finished, but the missing points must be said in the actual window");
    let draft = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-draft-line")).unwrap();
    assert_eq!(note.text.as_deref(), Some("It wrote no points. Write them yourself, or pick another model."));
    assert_eq!(note.role, "status");
    assert!(note.rect[1] >= draft.rect[1] + draft.rect[3] - 0.5);
    assert!(rt.state.compare.criteria.get(&id).is_none_or(|edit| edit.text.is_empty()));
    press(&mut rt, "compare-draft-points");
    // Wait for the promised admission as Electron does; every assertion
    // below still reads the actual engine request or drawn answer.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 2);
    assert!(rt.find("compare-draft-problem").is_none());
    complete(&mut rt, "POINT 1: Explains the cause.");
    assert!(rt.find("compare-draft-problem").is_none());
    assert!(words(&rt).contains("Explains the cause."), "valid points are actually drawn");
    assert_eq!(rt.state.compare.criteria.get(&id).map(|edit| edit.text.as_str()), Some("Explains the cause."));
}


/// App.tsx:5245-5265 awaits the host with judgingCompare true, and
/// CompareView.tsx:750-761 leaves its criteria field usable while the button
/// says Asking…. The draft path has its own pending state (:720-733,782-795).
fn held_judge_or_draft(test: &str, draft: bool, leave_with_refusal: bool) {
    const CHILD: &str = "LOCUST_JOB210_JUDGE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::{test}", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    let window_thread = std::thread::current().id();
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: window_thread, entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(false);
    rt.state.browser.initialized = true;
    rt.state.compare.loaded = true;
    let id = rt.state.compare.active_id.clone().unwrap();
    let (wake, woken) = mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    let key = if draft { "compare-draft-points" } else { "compare-ask-judge" };
    let (x, y) = rt.find(key).expect("real Compare control");
    press(&mut rt, key);
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("the press reaches its host"), window_thread,
        "the mounted Compare press never waits for an engine admission");
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    assert!(woken.try_recv().is_err(), "no receipt while the engine is held");
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-ask-judge")).unwrap();
    assert!(!button.focusable, "the real Judge is disabled throughout the outstanding request");
    if draft {
        assert!(words(&rt).contains("is drafting the points from your question…"));
        assert!(rt.find("compare-draft-points").is_none(), "only the draft's progress line remains");
    } else {
        assert!(words(&rt).contains("Asking…"));
    }
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 1, "the same control cannot start twice");
    press(&mut rt, "compare-judge-criteria");
    rt.key(rune::Key::Text("I can still type".into()).into());
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-judge-criteria") && e.focused));
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("I can still type"));
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    if leave_with_refusal {
        engine.1.store(true, std::sync::atomic::Ordering::SeqCst);
        press(&mut rt, "sidebar-home-button");
        assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
    }
    release.send(()).unwrap();

    // The actual setup waker receives the answer. Just the poll due to that
    // wake, not another mouse/key event or a repeating timer.
    woken.recv_timeout(Duration::from_secs(30)).expect("the answer wakes the idle comparison");
    rt.update(|s, _| { poll(s); });
    settle(&mut rt);
    let got = store.get(&id).unwrap().unwrap();
    if leave_with_refusal {
        assert!(got.judge.is_none());
        // The original comparison still exists; the global problem is drawn
        // on returning, exactly as Electron's compareProblem prop.
        rt.update(|s, _| {
            crate::pages::show(s, crate::pages::Page::Compare);
            s.compare.active_id = Some(id.clone());
        });
        settle(&mut rt);
        assert!(words(&rt).contains("The fixture judge refused the draft."));
        return;
    }
    if draft {
        assert_eq!(got.point_drafts, vec!["fixture_judge_1"]);
        assert_eq!(rt.state.compare.draft_mission_id.as_deref(), Some("fixture_judge_1"));
    } else {
        assert_eq!(got.judge.unwrap().mission_ids, vec!["fixture_judge_1"]);
        let shown = rt.state.compare.compares.iter().find(|cmp| cmp.compare_id == id).unwrap();
        assert!(shown.judge.is_some(), "the compare's admitted judge is visible without another action");
    }
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("I can still type"), "the answer does not replace typed points");
}

#[test]
fn job210_judge_admission_does_not_hold_the_window() {
    held_judge_or_draft("job210_judge_admission_does_not_hold_the_window", false, false);
}

#[test]
fn job210_draft_points_admission_does_not_hold_the_window() {
    held_judge_or_draft("job210_draft_points_admission_does_not_hold_the_window", true, false);
}

// App.tsx:5258,9892: a judge refusal stays in the global comparison problem.
#[test]
fn job210_late_judge_refusal_is_still_said_when_the_person_returns() {
    held_judge_or_draft("job210_late_judge_refusal_is_still_said_when_the_person_returns", false, true);
}

/// App.tsx:5267–5301; CompareView.tsx:595–605,954–956. The actual
/// retry or add-model button awaits the host, never the window.
fn held_column_admission(test: &str, add: bool) {
    const CHILD: &str = "LOCUST_JOB211_COLUMN_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::{test}", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    let window_thread = std::thread::current().id();
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: window_thread, entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(false);
    rt.state.browser.initialized = true;
    let mut id = String::new();
    rt.update(|s, _| {
        id = add_compare_of_count(&store, s, false, if add { 2 } else { 3 });
        s.compare.active_id = Some(id.clone());
        s.compare.loaded = true;
        if !add {
            let mid=format!("{id}_b");
            s.compare.snapshots.get_mut(&mid).unwrap().failed = true;
            // Retry quotes its last durable ask (Electron index.ts:8128–8135);
            // a synthetic drawing alone is not authority to send it again.
            let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(
                s.data.as_ref().unwrap(),&mid,"Explain the cause.","opencode/example-free-1",
                "fixture","opencode",&[],None,&serde_json::Value::Null).unwrap();
            writer.append("run.failed",serde_json::json!({"message":"Fixture column failed"}),None).unwrap();
        }
    });
    settle(&mut rt);
    let key = if add { "compare-add-model" } else { "compare-retry-b" };
    let (x, y) = rt.find(key).expect("real column control");
    let (wake, woken) = mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, key);
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(), window_thread,
        "the real column admission never waits on the window thread");
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    assert!(woken.try_recv().is_err());
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    assert!(!button.focusable);
    assert!(words(&rt).contains(if add { "Asking…" } else { "Starting…" }));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    press(&mut rt, "compare-judge-criteria");
    rt.key(rune::Key::Text("Still typing".into()).into());
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-judge-criteria") && e.focused));
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("Still typing"));
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the host receipt wakes the idle window");
    // The ordinary comparison poll lands the answer, without another press.
    rt.update(|s, _| { poll(s); });
    settle(&mut rt);
    let slot = if add { CompareSlotId::C } else { CompareSlotId::B };
    let saved = store.get(&id).unwrap().unwrap();
    assert_eq!(saved.slots.iter().find(|c| c.slot == slot).unwrap().mission_ids.last().map(String::as_str), Some("fixture_judge_1"));
    let shown = rt.state.compare.compares.iter().find(|c| c.compare_id == id).unwrap();
    assert_eq!(shown.slots, saved.slots, "the shown columns receive the exact host receipt");
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("Still typing"));
}

#[test]
fn job211_retry_column_does_not_hold_the_window() {
    held_column_admission("job211_retry_column_does_not_hold_the_window", false);
}

#[test]
fn job211_ask_another_model_does_not_hold_the_window() {
    held_column_admission("job211_ask_another_model_does_not_hold_the_window", true);
}

/// App.tsx:4273–4300: opening/changing the settled columns requests counts
/// asynchronously. The real Compare poll must leave the window usable.
#[test]
fn job211_count_changes_does_not_hold_the_window() {
    const CHILD: &str = "LOCUST_JOB211_COUNTS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::job211_count_changes_does_not_hold_the_window");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::mpsc;
    use std::time::Duration;
    locust_core::engine_api::install(Arc::new(FakeEngine::default())).unwrap();
    let (dirs, store, mut rt) = window(false);
    let folder = dirs.0.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "before\n").unwrap();
    let cmp = store.create(CreateCompareInput {
        teammate_id: None, prompt: "Change notes.".into(), routes: routes(false).into_iter().take(2).collect(),
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap();
    let copy_root = compare_root(rt.state.data.as_ref().unwrap());
    let copy = make_compare_copy(&folder, &cmp.compare_id, CompareSlotId::A, &copy_root, None).unwrap();
    std::fs::write(copy.join("notes.txt"), "after\n").unwrap();
    let (f,a,r) = copy_line_changes(&folder, &cmp.compare_id, CompareSlotId::A, &copy_root).unwrap();
    let expected = changes_line(f,a,r);
    let id = cmp.compare_id.clone();
    for (slot, suffix) in [(CompareSlotId::A, "a"), (CompareSlotId::B, "b")] {
        let mid = format!("{id}_{suffix}");
        store.add_turn(&id, slot, &mid).unwrap();
        let ledger = rt.state.data.as_ref().unwrap().ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let rows = [
            serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":mid,"runtime":"opencode","model":"opencode/example-free","prompt":"Change notes.","createdAt":"2026-10-21T12:00:00Z"}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta","payload":{"itemId":"answer","text":"Done.","operation":"replace","final":true}}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
        ];
        std::fs::write(ledger.join(format!("{mid}.jsonl")), rows.iter().map(|row| format!("{row}\n")).collect::<String>()).unwrap();
    }
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (wake, woken) = mpsc::channel();
    let window_thread = std::thread::current().id();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    // This test observes the count wake. The ledger reader has its own
    // mounted wake witness; do not let an unrelated receipt stand for it.
    rt.state.compare.ledger_reader.set_waker(Arc::new(|| {}));
    rt.update(|s, _| {
        s.browser.initialized = true;
        s.home.folder_path = Some(folder.to_string_lossy().into_owned());
        s.compare.active_id = Some(id.clone());
        s.compare.compares.push(store.get(&id).unwrap().unwrap());
        s.compare.loaded = true;
        for suffix in ["a", "b"] {
            let mid = format!("{id}_{suffix}");
            s.compare.snapshots.insert(mid.clone(), ledger::Snapshot {
                tip: mid, items: vec![ledger::Item::Assistant {item_id:"answer".into(),text:"Done.".into(),r#final:true}], ..Default::default()
            });
        }
        s.compare.count_test_gate = Some(Box::new(move || {
            let here = std::thread::current().id();
            enter.send(here).unwrap();
            if here != window_thread { released.recv_timeout(Duration::from_secs(30)).unwrap(); }
        }));
        poll(s);
    });
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(), window_thread);
    settle(&mut rt);
    assert!(!words(&rt).contains(&expected), "a held count has no invented number");
    press(&mut rt, "compare-judge-criteria");
    rt.key(rune::Key::Text("Still typing".into()).into());
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-judge-criteria") && e.focused));
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("Still typing"));
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the finished count wakes the window");
    rt.update(|s, _| { poll(s); });
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.compare.count_job.is_pending() { assert!(std::time::Instant::now()<deadline); std::thread::yield_now(); }
    rt.update(|s,_| { poll(s); });
    settle(&mut rt);
    assert!(words(&rt).contains(&expected), "count actually drawn: {expected}");
}

fn held_ask_every_column(test: &str, refused: bool) {
    const CHILD: &str = "LOCUST_JOB211_ASK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::{test}", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    engine.3.store(refused, std::sync::atomic::Ordering::SeqCst);
    let window_thread = std::thread::current().id();
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: window_thread, entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(false);
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        let tm = synthetic_teammate(s, None, &routes(false)[0]);
        s.teammates = vec![tm];
        s.selected = 0;
        s.compare.loaded = true;
        // window(false) already opened the comparison. Re-showing the
        // page clears active_id (pages::show_without_draft), even when
        // the page itself has not changed. Keep that real comparison and
        // mount its composer now that it has a teammate.
        crate::composer_wiring::sync_draft_key(s);
    });
    let id = rt.state.compare.active_id.clone().unwrap();
    settle(&mut rt);
    press(&mut rt, "composer");
    rt.paste("Follow up");
    settle(&mut rt);
    let (wake, woken) = mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, "send");
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(), window_thread);
    assert_eq!(engine.0.lock().unwrap().len(), 1, "first column alone has reached its held engine");
    assert!(rt.state.draft.text.is_empty(), "the sent words leave the actual box immediately");
    press(&mut rt, "composer");
    rt.paste("Later words");
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("composer") && e.focused));
    press(&mut rt, "send");
    assert_eq!(engine.0.lock().unwrap().len(), 1, "a second press cannot ask again while the first waits");
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the last column's receipt wakes the window");
    rt.update(|s, _| { poll_file_work(s); });
    settle(&mut rt);
    let calls = engine.0.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|(send,_)| send.prompt == "Follow up"));
    let saved = store.get(&id).unwrap().unwrap();
    let shown = rt.state.compare.compares.iter().find(|c| c.compare_id == id).unwrap();
    assert_eq!(shown.slots, saved.slots);
    if refused {
        assert!(rt.state.draft.text.contains("Follow up") && rt.state.draft.text.contains("Later words"));
        assert!(words(&rt).contains("The fixture judge refused the draft."));
    } else {
        assert_eq!(rt.state.draft.text, "Later words");
        assert!(saved.slots.iter().all(|col| col.mission_ids.len() == 2));
    }
}

#[test]
fn job211_ask_every_column_does_not_hold_the_box() {
    held_ask_every_column("job211_ask_every_column_does_not_hold_the_box", false);
}

#[test]
fn job211_all_columns_refuse_and_the_words_return_to_the_box() {
    held_ask_every_column("job211_all_columns_refuse_and_the_words_return_to_the_box", true);
}

fn in_a_child(test: &str, flag: &str) -> bool {
    if std::env::var_os(flag).is_some() { return true }
    let name = format!("{}::{test}", module_path!());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env(flag, "1").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    false
}

fn point_at(s: &mut State, id: &str) {
    let raw = serde_json::json!({
        "selector": format!("button#{id}"), "html": format!("<button id=\"{id}\">Go</button>"), "htmlLength": 28,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600}, "styles": {"width": "180px"}
    });
    let point = locust_core::browser_point::read_browser_point(&raw, "http://127.0.0.1:9786/").unwrap().point;
    crate::page_points_ui::take_answer(s, locust_core::browser_point::PointAnswer::Picked { point, png: None });
}

/// App.tsx:5127–5160: the teammates tagged in the box get the question as well, and only the page parts that went with
/// it leave the box. One picked while the columns were being asked waits for the next message.
#[test]
fn a_question_to_every_column_goes_to_its_tags_and_takes_only_its_own_page_parts() {
    if !in_a_child("a_question_to_every_column_goes_to_its_tags_and_takes_only_its_own_page_parts", "LOCUST_COMPARE_TAGS_CHILD") { return }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: std::thread::current().id(), entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _store, mut rt) = window(false);
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        let mut asked = synthetic_teammate(s, None, &routes(false)[0]);
        asked.id = "tm_asked".into();
        let mut tagged = asked.clone();
        tagged.id = "tm_tagged".into();
        tagged.name = "Booty".into();
        s.teammates = vec![asked, tagged];
        s.selected = 0;
        s.compare.loaded = true;
        crate::composer_wiring::sync_draft_key(s);
        s.tagged = vec!["tm_tagged".into()];
        point_at(s, "sent");
    });
    settle(&mut rt);
    assert_eq!(rt.state.page_points.chips.len(), 1);
    press(&mut rt, "composer");
    rt.paste("Follow up");
    settle(&mut rt);
    let (wake, woken) = mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    let (tag_wake, tag_woken) = mpsc::channel();
    rt.state.tag_job.set_waker(Arc::new(move || { let _ = tag_wake.send(()); }));
    press(&mut rt, "send");
    entered.recv_timeout(Duration::from_secs(30)).expect("the first column reaches the engine");
    rt.update(|s, _| point_at(s, "later"));
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the last column's receipt wakes the window");
    rt.update(|s, _| { assert!(poll_file_work(s)); });
    let left: Vec<_> = rt.state.page_points.chips.iter().map(|chip| chip.point.selector().to_owned()).collect();
    assert_eq!(left, ["button#later"], "only the part that was sent has gone");
    tag_woken.recv_timeout(Duration::from_secs(30)).expect("the tagged teammate is asked too");
    let calls = engine.0.lock().unwrap();
    assert_eq!(calls.len(), 4, "three columns and one tag");
    let (send, origin) = &calls[3];
    assert_eq!(send.teammate.id, "tm_tagged");
    assert!(send.prompt.contains("Follow up"), "{}", send.prompt);
    assert_eq!(origin.started_by, Some(serde_json::json!({ "kind": "tag" })));
}

/// CompareView.tsx:529: a judge is not offered while a column is still writing. One that waited for a check can still
/// be asked while a column answers a later question, and what that column has said so far is not an answer.
#[test]
fn a_judge_does_not_read_an_answer_still_being_written() {
    if !in_a_child("a_judge_does_not_read_an_answer_still_being_written", "LOCUST_COMPARE_HALF_ANSWER_CHILD") { return }
    let engine = Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _store, mut rt) = window(false);
    let id = rt.state.compare.active_id.clone().unwrap();
    rt.update(|s, _| {
        s.browser.initialized = true;
        s.compare.loaded = true;
        for (suffix, text, running) in [("a", "The whole first answer.", false), ("b", "The whole second answer.", false), ("c", "Half of a thi", true)] {
            let snap = s.compare.snapshots.get_mut(&format!("{id}_{suffix}")).unwrap();
            snap.items = vec![ledger::Item::Assistant { item_id: "answer".into(), text: text.into(), r#final: !running }];
            snap.running = running;
        }
    });
    settle(&mut rt);
    assert!(rt.find("compare-ask-judge").is_none(), "no judge is offered while a column is writing");
    rt.update(|s, _| {
        s.compare.judge_waiting = Some(id.clone());
        assert!(ask_waiting_judge(s), "no check is running, so the judge that waited is asked");
        await_admissions(s);
    });
    let calls = engine.0.lock().unwrap();
    assert_eq!(calls.len(), 1, "{:?}", rt.state.compare.problem);
    let brief = &calls[0].0.prompt;
    assert!(brief.contains("The whole first answer.") && brief.contains("The whole second answer."), "{brief}");
    assert!(!brief.contains("Half of a thi"), "{brief}");
}

/// CompareView.tsx: a kept comparison's other copies are gone, so there is nothing left to count in them.
#[test]
fn a_kept_comparisons_changes_are_not_counted_again() {
    let (dir, store, mut rt) = window(false);
    let folder = dir.0.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let cmp = store.create(CreateCompareInput {
        teammate_id: None, prompt: "Change notes.".into(), routes: routes(false).into_iter().take(2).collect(),
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap();
    let id = cmp.compare_id.clone();
    for (slot, suffix) in [(CompareSlotId::A, "a"), (CompareSlotId::B, "b")] {
        store.add_turn(&id, slot, &format!("{id}_{suffix}")).unwrap();
    }
    rt.update(|s, _| {
        s.browser.initialized = true;
        s.home.folder_path = Some(folder.to_string_lossy().into_owned());
        s.compare.active_id = Some(id.clone());
        s.compare.loaded = true;
        s.compare.compares.push(store.get(&id).unwrap().unwrap());
        assert!(count_key(s).is_some(), "an open comparison's copies are counted");
        store.keep(&id, CompareSlotId::B, None).unwrap();
        *s.compare.compares.last_mut().unwrap() = store.get(&id).unwrap().unwrap();
        assert!(count_key(s).is_none(), "a kept one's are not");
    });
}

/// KeptInstructions.tsx:120–143,277–303 and App.tsx:5003–5026:
/// while the side turn is being admitted, both actions stay held.
fn held_tune_side(test: &str, combine: bool) {
    const CHILD: &str = "LOCUST_JOB211_TUNE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::{test}", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    engine.1.store(true, std::sync::atomic::Ordering::SeqCst);
    let window_thread = std::thread::current().id();
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: window_thread, entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = window(true);
    let id = rt.state.compare.active_id.clone().unwrap();
    rt.state.data.as_ref().unwrap().save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1, "teammates": [{"teammateId":"tm_wren","name":"Fixture","role":"Review",
            "instructions":"Be concise.","route":{"runtime":"opencode","model":"opencode/example-free","mode":"accept-edits"}}],
        "missionOwners":{},"settings":{}
    })).unwrap();
    store.keep(&id, CompareSlotId::B, None).unwrap();
    // The note is written from the kept run's own record.
    super::kept_instructions_port_tests::finished_run(rt.state.data.as_ref().unwrap(), &format!("{id}_b"), "Done.", None);
    rt.update(|s, _| {
        s.browser.initialized = true;
        s.compare.compares = vec![store.get(&id).unwrap().unwrap()];
        s.compare.loaded = true;
        poll_kept_sources_test(s);
    });
    settle(&mut rt);
    let key = if combine { "tune-combine-edits" } else { "tune-note-lesson" };
    let (wake, woken) = mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
    press(&mut rt, key);
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(), window_thread);
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    assert!(woken.try_recv().is_err());
    for key in ["tune-combine-edits", "tune-note-lesson"] {
        let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
        assert!(!button.focusable);
        press(&mut rt, key);
    }
    assert!(words(&rt).contains(if combine { "Combining the two edits…" } else { "Noting what this tune showed…" }));
    assert_eq!(engine.0.lock().unwrap().len(), 1);
    press(&mut rt, "compare-judge-criteria");
    rt.key(rune::Key::Text("Still typing".into()).into());
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-judge-criteria") && e.focused));
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the refused host answer wakes the window");
    rt.update(|s, _| { poll(s); });
    settle(&mut rt);
    assert!(words(&rt).contains("The fixture judge refused the draft."));
    assert_eq!(rt.state.compare.criteria.get(&id).map(|e| e.text.as_str()), Some("Still typing"));
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    assert!(button.focusable, "the actual control is usable again after refusal");
}

#[test]
fn job211_combine_both_edits_does_not_hold_the_window() {
    held_tune_side("job211_combine_both_edits_does_not_hold_the_window", true);
}

#[test]
fn job211_note_what_this_tune_showed_does_not_hold_the_window() {
    held_tune_side("job211_note_what_this_tune_showed_does_not_hold_the_window", false);
}

#[test]
fn job224_mounted_draft_deadline_stops_once_holds_on_unknown_and_reopens_after_owner_confirms(){
    const CHILD:&str="LOCUST_JOB224_DRAFT_DEADLINE";
    if std::env::var_os(CHILD).is_none(){
        let test=concat!(module_path!(),"::job224_mounted_draft_deadline_stops_once_holds_on_unknown_and_reopens_after_owner_confirms");
        let out=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",test.split_once("::").unwrap().1,"--nocapture","--test-threads=1"]).env(CHILD,"1").output().unwrap();
        assert!(out.status.success()&&String::from_utf8_lossy(&out.stdout).contains("1 passed"),"{}\n{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));return;
    }
    let engine=Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,_store,mut rt)=window(false);
    rt.state.browser.initialized=true;
    let store=rt.state.data.clone().unwrap();
    *engine.7.lock().unwrap()=Some(store.clone());
    *engine.5.lock().unwrap()=Some(Err("The fixture owner did not answer.".into()));
    let id=rt.state.compare.active_id.clone().unwrap();
    press(&mut rt,"compare-draft-points");
    rt.update(|s,_|await_admissions(s));
    settle(&mut rt);
    assert_eq!(rt.state.compare.draft_mission_id.as_deref(),Some("fixture_judge_1"));
    assert!(rt.state.compare.drafting);
    assert!(matches!(locust_core::compare::begin_operation(&store,&id),Err(why) if why==locust_core::compare::OPERATION_BUSY));
    let journal=store.root().join("compare-operations").join(format!("{id}.lock"));
    assert!(std::fs::read_to_string(journal).unwrap().contains("begin draft compare_send_v2_"),"closing a window must leave a durable draft reservation");
    // A quiet creation record has snapshot.running=false because its mtime
    // is old, but it is not a terminal event. The owner can still run it.
    let marker=engine.0.lock().unwrap()[0].1.window_send_id.clone().unwrap();
    locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"fixture_judge_1","Draft","model","fixture","codex",&[],None,
        &serde_json::json!({"windowSendId":marker})).unwrap();
    let file=store.ledger_dir().unwrap().join("fixture_judge_1.jsonl");
    std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(
        std::time::SystemTime::now()-locust_core::ledger::ACTIVE_WINDOW-std::time::Duration::from_secs(60)).unwrap();
    rt.update(|s,_|{
        let mut known=locust_core::engine_api::PresentationReads::default();
        known.live_mission_ids=Some(vec!["fixture_judge_1".into()]);
        s.engine_presentation=Some(Arc::new(known));s.engine_presentation_known=true;
    });
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    loop{
        rt.update(|s,_|{poll(s);});
        if rt.state.compare.ledger_reader.get("fixture_judge_1").is_some_and(|snap|!snap.running&&snap.run_end.is_none()){break;}
        assert!(std::time::Instant::now()<until,"quiet but unended draft did not land");
        std::thread::yield_now();
    }
    assert!(rt.state.compare.drafting&&rt.state.compare.draft_resolution.is_none(),"a quiet record is not a terminal draft");
    std::fs::remove_file(file).unwrap();
    // Move this draft's own deadline, never sleep for 240 seconds.
    rt.update(|s,tx|{
        let wait=s.compare.draft_wait.as_mut().unwrap();wait.deadline=std::time::Instant::now();wake_draft_deadline(s,tx);poll(s);
    });
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.draft_resolution.is_some(){
        assert!(std::time::Instant::now()<until,"draft stop probe did not return");
        rt.update(|s,_|{poll(s);});std::thread::yield_now();
    }
    assert_eq!(&*engine.6.lock().unwrap(),&["fixture_judge_1"]);
    assert!(rt.state.compare.drafting,"unknown owner is not an ended draft");
    settle(&mut rt);
    assert!(words(&rt).contains(DRAFT_STOP_UNKNOWN),"the actual unresolved draft warning is drawn");
    assert!(matches!(locust_core::compare::begin_operation(&store,&id),Err(why) if why==locust_core::compare::OPERATION_BUSY));
    settle(&mut rt);press(&mut rt,"compare-check-draft");
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.draft_resolution.is_some(){
        assert!(std::time::Instant::now()<until,"explicit draft check did not return");
        rt.update(|s,_|{poll(s);});std::thread::yield_now();
    }
    assert!(rt.state.compare.drafting);
    assert_eq!(&*engine.6.lock().unwrap(),&["fixture_judge_1"],"the check never sends Stop again");
    // The next engine presentation reports a recovered known absence;
    // the exact fresh owner read, not the missing ledger, releases it.
    *engine.5.lock().unwrap()=Some(Ok(vec![]));
    rt.update(|s,_|{
        s.engine_presentation_known=false;poll(s);
        let mut known=locust_core::engine_api::PresentationReads::default();known.live_mission_ids=Some(vec![]);
        s.engine_presentation=Some(Arc::new(known));s.engine_presentation_known=true;poll(s);
    });
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.drafting{
        assert!(std::time::Instant::now()<until,"draft did not reopen on owner-confirmed absence");
        rt.update(|s,_|{poll(s);});std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(locust_core::compare::begin_operation(&store,&id).is_ok());
    assert_eq!(&*engine.6.lock().unwrap(),&["fixture_judge_1"]);
    assert_eq!(engine.0.lock().unwrap().len(),1,"an unknown or timed-out draft is never asked again automatically");
    assert!(rt.find("compare-draft-points").is_some());
    assert!(words(&rt).contains(DRAFT_TOO_LONG)||words(&rt).contains(DRAFT_UNREADABLE));
    assert!(!words(&rt).contains(DRAFT_STOP_UNKNOWN),"the old unknown warning must leave with the confirmed end");
}

#[test]
fn job228_a_known_live_draft_after_a_failed_absence_check_can_be_released_by_a_later_absence() {
    const CHILD:&str="LOCUST_JOB228_DRAFT_REAPPEARS";
    if std::env::var_os(CHILD).is_none(){
        let test=concat!(module_path!(),"::job228_a_known_live_draft_after_a_failed_absence_check_can_be_released_by_a_later_absence");
        let out=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",test.split_once("::").unwrap().1,"--nocapture","--test-threads=1"]).env(CHILD,"1").output().unwrap();
        assert!(out.status.success()&&String::from_utf8_lossy(&out.stdout).contains("1 passed"),"{}\n{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));return;
    }
    let engine=Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,_store,mut rt)=window(false);
    rt.state.browser.initialized=true;
    let store=rt.state.data.clone().unwrap();
    *engine.7.lock().unwrap()=Some(store.clone());
    *engine.5.lock().unwrap()=Some(Err("The fixture owner did not answer.".into()));
    let id=rt.state.compare.active_id.clone().unwrap();
    press(&mut rt,"compare-draft-points");
    rt.update(|s,_|await_admissions(s));
    settle(&mut rt);
    let mission=rt.state.compare.draft_mission_id.clone().unwrap();
    // The owner's last word is always known in this test, even though the
    // fresh exact-run query failed. No separate unknown-presentation
    // transition may accidentally rearm the absence check.
    let known=|s:&mut State,ids:Vec<String>|{
        let mut reads=locust_core::engine_api::PresentationReads::default();
        reads.live_mission_ids=Some(ids);s.engine_presentation=Some(Arc::new(reads));s.engine_presentation_known=true;
        poll(s);
    };
    rt.update(|s,_|known(s,vec![mission.clone()]));
    rt.update(|s,tx|{
        s.compare.draft_wait.as_mut().unwrap().deadline=std::time::Instant::now();
        wake_draft_deadline(s,tx);known(s,vec![]);
    });
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.draft_resolution.is_some(){
        assert!(std::time::Instant::now()<until,"the first owner query did not return");
        rt.update(|s,_|known(s,vec![]));std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(words(&rt).contains(DRAFT_STOP_UNKNOWN));
    assert_eq!(*engine.6.lock().unwrap(),[mission.clone()]);
    *engine.5.lock().unwrap()=Some(Ok(vec![mission.clone()]));
    rt.update(|s,_|known(s,vec![mission.clone()]));
    assert!(rt.state.compare.drafting,"a known running draft does not end");
    *engine.5.lock().unwrap()=Some(Ok(vec![]));
    rt.update(|s,_|known(s,vec![]));
    // This poll must ask the renewed absence once without waiting for a
    // different presentation failure, a second Stop or a person clicking.
    assert!(rt.state.compare.draft_resolution.is_some(),"a newly absent draft needs its own fresh answer");
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.drafting {
        assert!(std::time::Instant::now()<until,"the confirmed end did not release the draft");
        rt.update(|s,_|known(s,vec![]));std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(rt.find("compare-draft-points").is_some());
    assert!(!words(&rt).contains(DRAFT_STOP_UNKNOWN));
    assert!(locust_core::compare::begin_operation(&store,&id).is_ok());
    assert_eq!(*engine.6.lock().unwrap(),[mission]);
    assert_eq!(engine.0.lock().unwrap().len(),1);
}

// Two accepted composer tag packets must not supersede one another while their host waits.
// The test drives the same capture/dispatch entry used by the ordinary and Compare sends;
// the admission of the primary turns is deliberately outside this held tag-worker fixture.
#[test]
fn c404_two_captured_tag_sends_each_land_their_own_receipt() {
    if !in_a_child("c404_two_captured_tag_sends_each_land_their_own_receipt", "LOCUST_C404_TAGS_CHILD") { return }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: std::thread::current().id(), entered: enter, release: released });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, _store, mut rt) = window(false);
    let (wake, woken) = mpsc::channel();
    rt.state.tag_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        let mut asked = synthetic_teammate(s, None, &routes(false)[0]);
        asked.id = "tm_asked".into();
        let mut first = asked.clone();
        first.id = "tm_first_tag".into();
        first.name = "First tag".into();
        let mut second = asked.clone();
        second.id = "tm_second_tag".into();
        second.name = "Second tag".into();
        s.teammates = vec![asked, first, second];
        s.selected = 0;
        s.tagged = vec!["tm_first_tag".into()];
        crate::tag_send::send_tags(s, "First packet");
    });
    entered.recv_timeout(Duration::from_secs(30)).expect("first tagged send reached the engine");
    rt.update(|s, _| {
        s.tagged = vec!["tm_second_tag".into()];
        crate::tag_send::send_tags(s, "Second packet");
    });
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("first receipt lands");
    rt.update(|s, _| {
        assert!(crate::tag_send::poll(s));
        assert_eq!(s.composer_note.as_deref(), Some("Also sent to First tag."));
    });
    woken.recv_timeout(Duration::from_secs(30)).expect("second receipt lands");
    rt.update(|s, _| {
        assert!(crate::tag_send::poll(s));
        assert_eq!(s.composer_note.as_deref(), Some("Also sent to Second tag."));
    });
    let calls = engine.0.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0.teammate.id, "tm_first_tag");
    assert!(calls[0].0.prompt.starts_with("First packet"));
    assert_eq!(calls[1].0.teammate.id, "tm_second_tag");
    assert!(calls[1].0.prompt.starts_with("Second packet"));
}

// The Send button owns its exact tag/point/file packet through the column
// admissions. The fake engine never invokes an installed runtime.
#[test]
fn job258_f4501_launch_refusal_returns_packet_to_its_original_draft() {
    if !in_a_child("job258_f4501_launch_refusal_returns_packet_to_its_original_draft", "LOCUST_F4501_LAUNCH_CHILD") { return }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine = Arc::new(FakeEngine::default());
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *engine.2.lock().unwrap() = Some(AdmissionGate { window: std::thread::current().id(), entered: enter, release: released });
    engine.3.store(true, std::sync::atomic::Ordering::SeqCst);
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dirs, _store, mut rt) = crate::compare_window_tests::boxed_window();
    press(&mut rt, "compare-mode-chip");
    press(&mut rt, "compare-mode-compare");
    rt.update(|s,_| {
        let mut other = s.teammates[0].clone();
        other.id = "tm_tagged".into(); other.name = "Fixture tagged peer".into();
        // apply_team creates a conversation seat for every real teammate.
        s.conversations.entry(other.id.clone()).or_default();
        s.teammates.push(other);
        crate::composer_wiring::sync_draft_key(s);
        s.tagged = vec!["tm_tagged".into()];
        s.attached = vec!["fixture-original.md".into()];
        point_at(s,"original");
    });
    let original = crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
    let original_mate = rt.state.teammates[rt.state.selected].id.clone();
    settle(&mut rt);
    press(&mut rt, "composer");
    rt.paste("Original question");
    settle(&mut rt);
    let (wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    press(&mut rt,"send");
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    // No tag may race ahead of the first column's held admission.
    assert_eq!(engine.0.lock().unwrap().len(),1);
    assert!(!rt.state.tag_active);
    press(&mut rt,"compare-mode-chip");
    press(&mut rt,"compare-mode-direct");
    press(&mut rt,"composer");
    rt.paste("Typing while the first Send waits");
    settle(&mut rt);
    rt.update(|s,_| {
        s.selected_ready=true;s.route_can_run=true;
        let held=s.compare.file_request.take().expect("the original packet remains in flight");
        let otherwise_sendable=crate::can_send(s);
        s.compare.file_request=Some(held);
        assert!(otherwise_sendable,"the fixture isolates the held-packet guard from other Send refusals");
    });
    assert!(!crate::can_send(&rt.state), "Direct cannot start another first send while Compare owns this key");
    press(&mut rt,"send");
    assert_eq!(engine.0.lock().unwrap().len(),1);
    // The old box has newer words; never overwrite them on return.
    // The real face press captures the departing draft key before it changes
    // the selected teammate. Updating selected first lost the test fixture's own newer words.
    press(&mut rt,"teammate-tm_tagged");
    rt.update(|s,_|{
        s.draft.replace_text("Another question");
        s.attached=vec!["newer.md".into()];
        point_at(s,"elsewhere");
    });
    let current=crate::composer_wiring::conversation_draft_key(&rt.state).unwrap();
    assert_ne!(current,original);
    release.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{poll_file_work(s);});
    assert_eq!(rt.state.draft.text,"Another question");
    assert_eq!(rt.state.attached,["newer.md"]);
    assert!(rt.state.tagged.is_empty());
    assert_eq!(rt.state.page_points.chips.len(),1);
    assert_eq!(engine.0.lock().unwrap().len(),2);
    press(&mut rt,&format!("teammate-{original_mate}"));
    assert_eq!(crate::composer_wiring::conversation_draft_key(&rt.state).as_deref(),Some(original.as_str()));
    assert_eq!(rt.state.draft.text,"Original question\n\nTyping while the first Send waits");
    assert_eq!(rt.state.attached,["fixture-original.md"]);
    assert_eq!(rt.state.tagged,["tm_tagged"]);
    assert_eq!(rt.state.page_points.chips[0].point.selector(),"button#original");
}

#[test]
fn job258_f4501_unknown_ask_never_returns_or_dispatches_the_packet() {
    if !in_a_child("job258_f4501_unknown_ask_never_returns_or_dispatches_the_packet", "LOCUST_F4501_UNKNOWN_CHILD") { return }
    use std::sync::mpsc;
    use std::time::Duration;
    let engine=Arc::new(FakeEngine::default());
    *engine.8.lock().unwrap()=Some((None, "Locust's engine did not answer: fixture lost receipt".into()));
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,_store,mut rt)=window(false);
    rt.update(|s,_| {
        s.engine=Some(Kind::Native);s.browser.initialized=true;
        let mut asked=synthetic_teammate(s,None,&routes(false)[0]);asked.id="tm_asked".into();
        let mut tagged=asked.clone();tagged.id="tm_tagged".into();
        s.teammates=vec![asked,tagged];s.selected=0;s.compare.loaded=true;
        crate::composer_wiring::sync_draft_key(s);
        s.tagged=vec!["tm_tagged".into()];
        s.attached=vec!["fixture.md".into()];
        point_at(s,"unknown");
    });
    settle(&mut rt);
    press(&mut rt,"composer");
    rt.paste("Ask with unknown receipt");
    settle(&mut rt);
    let(wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    press(&mut rt,"send");
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{poll_file_work(s);});
    assert!(rt.state.draft.text.is_empty());
    assert!(rt.state.attached.is_empty());
    assert!(rt.state.tagged.is_empty());
    assert!(rt.state.page_points.chips.is_empty());
    assert!(!rt.state.tag_active);
    assert_eq!(engine.0.lock().unwrap().len(),3);
    assert!(rt.state.compare.problem.as_deref().unwrap().contains(locust_core::compare::UNKNOWN_COMPARISON));
    rt.update(|s,_|{poll_file_work(s);});
    assert_eq!(engine.0.lock().unwrap().len(),3);
}

fn f4501_ask_with_packet(rt: &mut Runtime<State>) {
    rt.update(|s,_| {
        s.engine=Some(Kind::Native);s.browser.initialized=true;
        let mut asked=synthetic_teammate(s,None,&routes(false)[0]);asked.id="tm_asked".into();
        let mut tagged=asked.clone();tagged.id="tm_tagged".into();
        s.teammates=vec![asked,tagged];s.selected=0;s.compare.loaded=true;
        crate::composer_wiring::sync_draft_key(s);
        s.tagged=vec!["tm_tagged".into()];
        s.attached=vec!["fixture.md".into()];
        point_at(s,"captured");
    });
    settle(rt);
    press(rt,"composer");rt.paste("Original packet");
    settle(rt);
}

#[test]
fn job258_f4501_mixed_ask_never_returns_or_dispatches_the_packet() {
    if !in_a_child("job258_f4501_mixed_ask_never_returns_or_dispatches_the_packet", "LOCUST_F4501_MIXED_CHILD") { return }
    use std::{sync::mpsc,time::Duration};
    let engine=Arc::new(FakeEngine::default());
    *engine.8.lock().unwrap()=Some((Some(2),"Locust's engine did not answer: fixture lost receipt".into()));
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,store,mut rt)=window(false);
    f4501_ask_with_packet(&mut rt);
    let id=rt.state.compare.active_id.clone().unwrap();
    let(wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    press(&mut rt,"send");woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{poll_file_work(s);});
    let row=store.get(&id).unwrap().unwrap();
    assert_eq!(row.slots.iter().filter(|c|c.mission_ids.len()==2).count(),2,"two other columns accepted");
    assert!(rt.state.draft.text.is_empty()&&rt.state.attached.is_empty()&&rt.state.page_points.chips.is_empty()&&rt.state.tagged.is_empty());
    assert!(!rt.state.tag_active,"even a partly admitted batch with an unknown column cannot dispatch tagged copies");
    assert_eq!(engine.0.lock().unwrap().len(),3);
    assert!(rt.state.compare.problem.as_deref().unwrap().contains(locust_core::compare::UNKNOWN_COMPARISON));
}

#[test]
fn job258_f4501_known_admission_without_saved_column_is_not_a_refusal() {
    if !in_a_child("job258_f4501_known_admission_without_saved_column_is_not_a_refusal", "LOCUST_F4501_ADMITTED_CHILD") { return }
    use std::{sync::mpsc,time::Duration};
    let engine=Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,_store,mut rt)=window(false);
    let store=rt.state.data.clone().unwrap();
    *engine.4.lock().unwrap()=Some(ReceiptFault{store:store.clone(),fail_at:1,saved:Mutex::new(None)});
    f4501_ask_with_packet(&mut rt);
    let(wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    let(tag_wake,tag_woken)=mpsc::channel();
    rt.state.tag_job.set_waker(Arc::new(move||{let _=tag_wake.send(());}));
    press(&mut rt,"send");woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{poll_file_work(s);});
    assert!(rt.state.draft.text.is_empty()&&rt.state.attached.is_empty()&&rt.state.page_points.chips.is_empty()&&rt.state.tagged.is_empty());
    // No new column link could be saved, but the engine's three typed Started receipts are known.
    assert!(rt.state.compare.problem.as_deref().unwrap().contains("fixture_judge_1"));
    tag_woken.recv_timeout(Duration::from_secs(30)).expect("the accepted packet dispatches its tagged copy once");
    assert_eq!(engine.0.lock().unwrap().len(),4);
    assert_eq!(engine.0.lock().unwrap()[3].0.teammate.id,"tm_tagged");
    rt.update(|s,_|{poll_file_work(s);});
    assert_eq!(engine.0.lock().unwrap().len(),4);
    // Repair fixture damage before leaving. The accepted ledger was not deleted.
    let saved=engine.4.lock().unwrap().as_ref().unwrap().saved.lock().unwrap().take().unwrap();
    std::fs::write(store.root().join("compares.json"),saved).unwrap();
    assert!(store.ledger_dir().unwrap().join("fixture_judge_1.jsonl").is_file());
}

#[test]
fn job258_f4501_lost_worker_answer_marks_unknown_without_tag_dispatch() {
    if !in_a_child("job258_f4501_lost_worker_answer_marks_unknown_without_tag_dispatch", "LOCUST_F4501_LOST_CHILD") { return }
    use std::{sync::mpsc,time::Duration};
    let engine=Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir,store,mut rt)=window(false);
    f4501_ask_with_packet(&mut rt);
    let id=rt.state.compare.active_id.clone().unwrap();
    let(wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    press(&mut rt,"send");woken.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(file_work_busy(&rt.state),"the mounted press still owns the packet");
    // Lose the settled mailbox reply. The worker did run, so a refusal is not safe.
    rt.update(|s,_|{s.compare.file_work.cancel();assert!(poll_file_work(s));});
    assert!(store.get(&id).unwrap().unwrap().slots.iter().all(|c|c.mission_ids.len()==2));
    assert!(rt.state.draft.text.is_empty()&&rt.state.attached.is_empty()&&rt.state.page_points.chips.is_empty()&&rt.state.tagged.is_empty());
    assert!(!rt.state.tag_active);
    assert_eq!(engine.0.lock().unwrap().len(),3);
    assert_eq!(rt.state.compare.problem.as_deref(),Some(locust_core::compare::UNKNOWN_COMPARISON));
}

#[test]
fn job258_f4501_launch_worker_panic_delivers_unknown_even_at_rest() {
    if !in_a_child("job258_f4501_launch_worker_panic_delivers_unknown_even_at_rest", "LOCUST_F4501_PANIC_CHILD") { return }
    use std::{sync::mpsc,time::Duration};
    let engine=Arc::new(FakeEngine::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dirs,_store,mut rt)=crate::compare_window_tests::boxed_window();
    press(&mut rt,"compare-mode-chip");press(&mut rt,"compare-mode-compare");
    rt.update(|s,_| {
        s.attached=vec!["fixture.md".into()];point_at(s,"captured");
        s.compare.file_work_test_gate=Some(Box::new(||panic!("fixture comparison worker disappeared")));
    });
    settle(&mut rt);press(&mut rt,"composer");rt.paste("Panic packet");settle(&mut rt);
    let(wake,woken)=mpsc::channel();
    set_file_work_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    press(&mut rt,"send");
    // rune::Latest drops a panicking worker's reply and doesn't wake the window;
    // Compare must convert the panic into an explicit unknown result before it lands.
    woken.recv_timeout(Duration::from_secs(30)).expect("an unknown result must wake even an idle window");
    rt.update(|s,_|{poll_file_work(s);});
    assert!(rt.state.draft.text.is_empty()&&rt.state.attached.is_empty()&&rt.state.page_points.chips.is_empty());
    assert_eq!(rt.state.compare.problem.as_deref(),Some(locust_core::compare::UNKNOWN_COMPARISON));
    assert!(engine.0.lock().unwrap().is_empty());
}

//! index.ts:3382-3387 (`adoptClaudeListed`, then `models-changed`): once Claude Code's handshake has listed its models,
//! the catalog is set aside and the window reads the models again, so the picker is given Claude Code's names. The
//! list the composer shows stays on screen until its new reading lands; the others are read when next shown.
use super::*;
use locust_core::engine::{Model, Models};

thread_local! {
    static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The models read stand-in is the thread's: put back after.
struct PutBack;
impl Drop for PutBack {
    fn drop(&mut self) {
        crate::MODEL_REQUEST.with(|r| r.set(None));
    }
}

fn listing(runtime: &str, id: &str, name: &str) -> Vec<Models> {
    vec![Models {
        runtime: runtime.into(),
        teammate: None,
        model: None,
        effort: None,
        models: vec![Model { id: id.into(), name: name.into(), efforts: vec![] }],
    }]
}

#[test]
fn once_claude_code_lists_its_models_the_window_reads_the_shown_list_again_and_keeps_it_until_then() {
    // What Claude Code lists is the session's: this test keeps it, and the window's read-again count, to its own thread.
    let _own = locust_core::models::own_claude_listed_for_this_thread();
    let _put_back = PutBack;
    crate::MODEL_REQUEST.with(|r| r.set(Some(|_, id| ASKED.with(|a| a.borrow_mut().push(id)))));
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("claude".into()),
        model: Some("haiku".into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation::default());
    s.models.insert("tm_wren".into(), listing("claude", "haiku", "Haiku 5.5"));
    s.models.insert("tm_other".into(), listing("claude", "haiku", "Haiku 5.5"));
    super::poll(&mut s);
    assert!(ASKED.with(|a| a.borrow().is_empty()), "nothing listed yet: nothing read again");
    assert!(locust_core::models::adopt_claude_listed(vec![serde_json::json!(
        {"value": "haiku", "resolvedModel": "claude-haiku-6", "displayName": "Haiku 6"}
    )]));
    super::poll(&mut s);
    assert_eq!(ASKED.with(|a| a.borrow().clone()), ["tm_wren"], "the shown list is read again");
    assert!(s.models.contains_key("tm_wren"), "and stays on screen until its new reading lands");
    assert!(!s.models.contains_key("tm_other"), "the others are read when next shown");
    super::poll(&mut s);
    assert_eq!(ASKED.with(|a| a.borrow().len()), 1, "once for each new list");
}

// main/index.ts:6924–6944 retries the listing when Claude Code becomes ready after the first read.
#[test]
fn window_asks_for_claudes_picker_when_discovery_finishes_after_the_first_read() {
    use locust_core::agents::{Auth, Found, Probe};
    let folder = std::env::temp_dir().join(format!("locust-claude-picker-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos()));
    let mut s = State::default();
    s.data = Some(locust_core::store::Store::new(folder.join("native"), folder.join("desktop")).unwrap());
    let (sent, heard) = std::sync::mpsc::channel();
    let reader = |sent: std::sync::mpsc::Sender<bool>| {
        move |_: &locust_core::store::Store, _: &std::path::Path, ready, _: Option<rune::Waker>| {
            sent.send(ready).unwrap();
            std::collections::BTreeMap::new()
        }
    };
    poll_with_reader(&mut s, reader(sent.clone()));
    assert!(!heard.recv_timeout(Duration::from_secs(5)).unwrap());
    s.settings_panel.agents = Some(vec![Found {
        id: "claude".into(), display_name: "Claude Code".into(), installed: true, version: None,
        auth: Auth::Authenticated, ready: true, status: Probe::Ready, unsupported_note: None,
        through_cli: false, checking: false,
    }]);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while s.runtime_commands_job.is_pending() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    poll_with_reader(&mut s, reader(sent));
    assert!(heard.recv_timeout(Duration::from_secs(5)).unwrap());
    let _ = std::fs::remove_dir_all(folder);
}

// App.tsx:2749–2766: the first catalogue may arrive before the usable
// runtime's names. Clock, worker answer and the drawn picker all matter.
thread_local! {
    static RETRY_READS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static RETRY_COMPLETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static RETRY_REFUSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static RETRY_GATE: std::cell::RefCell<Option<std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>>> = const { std::cell::RefCell::new(None) };
}

struct RetryHost {
    prior: Option<fn(&mut State, String)>,
    heard: std::sync::mpsc::Receiver<()>,
}

impl RetryHost {
    fn fixture(complete: bool, refuse: bool) -> (Self, Box<rune::Runtime<State>>) {
        use locust_core::agents::{Auth, Found, Probe};
        RETRY_READS.with(|calls| calls.borrow_mut().clear());
        RETRY_COMPLETE.with(|flag| flag.set(complete));
        RETRY_REFUSE.with(|flag| flag.set(refuse));
        let prior = crate::MODEL_REQUEST.with(|hook| hook.replace(Some(|s, id| {
            RETRY_READS.with(|calls| calls.borrow_mut().push(id.clone()));
            let complete = RETRY_COMPLETE.with(std::cell::Cell::get);
            let refuse = RETRY_REFUSE.with(std::cell::Cell::get);
            let gate=RETRY_GATE.with_borrow(Clone::clone);
            s.model_job.request(id, move |id| {
                if let Some(gate)=gate{let _=gate.lock().unwrap().recv();}
                let result = if refuse {
                    Err("catalogue temporarily unavailable".into())
                } else {
                    let mut rows = listing("codex", "fixture-codex", "Early Codex");
                    if complete {
                        rows.extend(listing("cursor", "fixture-cursor", "Late Cursor"));
                    }
                    Ok(rows)
                };
                (id, result)
            });
        })));
        let mut s = State::default();
        s.engine = Some(Kind::Native);
        s.selected = 0;
        s.teammates.push(Teammate {
            id: "fixture".into(), name: "Fixture".into(), role: "Build".into(),
            runtime: Some("codex".into()), model: Some("fixture-codex".into()),
            account: None, busy: false, runs_in: "ask".into(), folder: None,
        });
        s.conversations.insert("fixture".into(), Conversation::default());
        s.settings_panel.agents = Some(["codex", "cursor"].into_iter().map(|id| Found {
            id: id.into(), display_name: id.into(), installed: true, version: None, auth: Auth::Authenticated,
            ready: true, status: Probe::Ready, unsupported_note: None, through_cli: false, checking: false,
        }).collect());
        s.models.insert("fixture".into(), listing("codex", "fixture-codex", "Early Codex"));
        s.model_menu = Some("fixture".into());
        s.settings_panel.settings.metal = "off".into();
        s.layout_pref = "wide".into();
        s.reduced_motion.set(true);
        // No data folder and no real host/probe/agent. The actual window
        // poll takes only the fixture's catalogue worker's answer.
        s.browser.initialized = true;
        crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
        let (wake, heard) = std::sync::mpsc::channel();
        s.model_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = Box::new(rune::Runtime::new(s, crate::view,
            (1219.0, 800.0), rune::Env::new(true, 1.0)));
        rt.set_system_reduced_motion(true);
        rt.poll = Some(crate::poll);
        rt.on_key = Some(crate::on_key);
        rt.frame(0.0);
        rt.frame(0.0);
        (Self { prior, heard }, rt)
    }

    fn calls(&self) -> usize {
        RETRY_READS.with(|calls| calls.borrow().len())
    }

    fn answer(&self, rt: &mut rune::Runtime<State>) {
        self.heard.recv_timeout(Duration::from_secs(30)).expect("the fake catalogue worker wakes the window");
        rt.woken(); rt.frame(0.0);
        rt.frame(0.0);
    }
}

impl Drop for RetryHost {
    fn drop(&mut self) {
        crate::MODEL_REQUEST.with(|hook| hook.set(self.prior));
        RETRY_GATE.with_borrow_mut(|gate|*gate=None);
    }
}

#[test]
fn job210_the_visible_model_picker_asks_again_at_five_seconds_and_stops_when_complete() {
    let _own = locust_core::models::own_claude_listed_for_this_thread();
    let (host, mut rt) = RetryHost::fixture(true, false);
    let existing = "model-codex-fixture-codex";
    let late = "model-cursor-fixture-cursor";
    assert!(rt.find(existing).is_some(), "the earlier catalogue is drawn");
    assert!(rt.find(late).is_none(), "usable Cursor has not listed its model");
    assert_eq!(host.calls(), 0);
    let deadline = rt.wake_deadline().expect("an idle picker asks for the missing catalogue at its own deadline");
    assert!((deadline - 5.0).abs() < 0.001, "App.tsx:2761–2764, 5000ms: {deadline}");
    rt.frame(4.999);
    assert_eq!(host.calls(), 0);
    rt.frame(0.002);
    assert_eq!(host.calls(), 1);
    // No click, no new message, only the clock and the fake job's wake.
    host.answer(&mut rt);
    assert!(rt.find(existing).is_some());
    assert!(rt.find(late).is_some(), "the real picker receives the late name");
    rt.frame(75.0);
    assert_eq!(host.calls(), 1, "nothing missing means no later retry");
}

#[test]
fn job210_model_retries_keep_the_previous_picker_on_refusal_and_spend_only_twelve_tries() {
    let _own = locust_core::models::own_claude_listed_for_this_thread();
    let (host, mut rt) = RetryHost::fixture(false, true);
    for n in 1..=12 {
        rt.frame(5.001);
        assert_eq!(host.calls(), n, "only one request at this deadline");
        host.answer(&mut rt);
        assert!(rt.find("model-codex-fixture-codex").is_some(), "a refusal leaves the previous drawn menu");
        assert!(rt.find("model-cursor-fixture-cursor").is_none());
    }
    rt.frame(20.0);
    assert_eq!(host.calls(), 12, "no thirteenth retry for an unrepresented runtime");
}

#[test]
fn job210_leaving_the_composer_cancels_its_retry_and_a_new_view_keeps_the_budget() {
    let _own = locust_core::models::own_claude_listed_for_this_thread();
    let (host, mut rt) = RetryHost::fixture(false, false);
    rt.frame(5.001);
    host.answer(&mut rt);
    assert_eq!(host.calls(), 1);
    rt.update(|s, _| crate::pages::show_without_draft(s, crate::pages::Page::Board));
    rt.frame(0.0);
    rt.frame(20.0);
    assert_eq!(host.calls(), 1, "the hidden composer does not read on a repeating clock");
    // The actual sidebar face opens the conversation. Its mount owns the
    // first look even when that press was the last input of the session.
    let (x, y) = rt.find("teammate-fixture").expect("the real sidebar face");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.find("model-chip").is_some(), "the conversation's real composer is back");
    let ready = |rt: &rune::Runtime<State>| rt.has_pending_input()
        || rt.wake_deadline().is_some_and(|due| due <= 25.02);
    assert!(ready(&rt), "reopening the composer asks for a first data look");
    for _ in 0..4 { if ready(&rt) { rt.frame(0.0); } }
    // The window's minimum wake may also be a layout/paint wake. Read this
    // effect's actual deadline and drive the real host request across it.
    let due = rt.state.runtime_commands.model_retry.as_ref().map(|(_, due)| *due)
        .expect("the remounted composer owns a catalogue deadline");
    let remaining = due - rt.state.frame_clock;
    assert!((remaining - 5.0).abs() < 0.03, "catalogue remaining {remaining}, next window wake {:?}", rt.wake_deadline());
    assert!(rt.wake_deadline().is_some_and(|wake| wake <= due + 0.001));
    rt.frame(remaining - 0.01);
    assert_eq!(host.calls(), 1);
    rt.frame(0.02);
    host.answer(&mut rt);
    assert_eq!(host.calls(), 2, "a visible composer gets a new five-second deadline");
    for n in 3..=12 {
        rt.frame(5.001);
        host.answer(&mut rt);
        assert_eq!(host.calls(), n);
    }
    rt.frame(15.0);
    assert_eq!(host.calls(), 12, "showing the composer again does not reset the window's budget");
}

/// The actual Home/workroom composer sees the first list that arrives
/// without starting a turn, and drops V1's command when V2 is discovered.
#[test]
fn job231_opencode_commands_reach_the_real_slash_menu_before_a_run_and_clear_on_v2(){
    use locust_core::agents::{Auth,Found,Probe};
    let root=std::env::temp_dir().join(format!("locust-opencode-pre-run-{}",locust_core::invariants::unique_nanos()));
    let mut s=State::default();
    crate::scenes::composer_base_scene(&mut s,false);
    s.browser.initialized=true;
    s.teammates[s.selected].runtime=Some("opencode".into());
    s.data=Some(locust_core::store::Store::new(root.join("native"),root.join("electron")).unwrap());
    let (sent,heard)=std::sync::mpsc::channel();
    s.runtime_commands.test_reader=Some(std::sync::Arc::new(move|_,_,_,version,_|{
        sent.send(version.map(str::to_owned)).unwrap();
        let mut result=std::collections::BTreeMap::new();
        if version==Some("1.18.27") {
            result.insert("opencode".into(),vec![CommandInfo{name:"preflight".into(),description:"Read the fixture".into(),argument_hint:"target".into()}]);
        }
        result
    }));
    let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1200.,1200.),rune::Env::new(true,1.)));
    rt.on_key=Some(crate::on_key);
    rt.poll=Some(|s,_,_|super::poll(s));
    rt.frame(0.016);
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)).unwrap(),None);
    let wait=|rt:&mut rune::Runtime<State>|{
        let until=std::time::Instant::now()+Duration::from_secs(30);
        while rt.state.runtime_commands_job.is_pending(){assert!(std::time::Instant::now()<until);std::thread::yield_now();}
        rt.frame(0.016);
    };
    wait(&mut rt);
    let (x,y)=rt.find("composer").expect("actual message field");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    rt.paste("/pre");rt.frame(0.016);
    assert_eq!(rt.state.draft.text,"/pre");
    let ready=|v:&str|Found{id:"opencode".into(),display_name:"OpenCode".into(),installed:true,
        version:Some(v.into()),auth:Auth::NotApplicable,ready:true,status:Probe::Ready,unsupported_note:None,through_cli:false,checking:false};
    rt.update(|s,_|s.settings_panel.agents=Some(vec![ready("1.18.27")]));
    rt.frame(0.016);
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)).unwrap().as_deref(),Some("1.18.27"));
    wait(&mut rt);rt.settle_all();rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.help.as_deref()==Some("/preflight target — Read the fixture")),
        "the actual runtime command is painted before any turn");
    assert!(rt.state.flight.is_none());
    rt.update(|s,_|s.settings_panel.agents=Some(vec![ready("2.1.1")]));
    rt.frame(0.016);
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)).unwrap().as_deref(),Some("2.1.1"));
    wait(&mut rt);rt.settle_all();rt.frame(0.016);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.help.as_deref()==Some("/preflight target — Read the fixture")));
    assert_eq!(rt.state.draft.text,"/pre");
    rt.update(|s,_|s.settings_panel.agents=Some(vec![ready("1.18.27")]));
    rt.frame(0.016);
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)).unwrap().as_deref(),Some("1.18.27"));
    wait(&mut rt);rt.settle_all();rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.help.as_deref()==Some("/preflight target — Read the fixture")));
    let _=std::fs::remove_dir_all(root);
}


// A held worker separates the real model deadline and the real receipt.
// Count renderer commits and changed instance streams, not elapsed CPU
// time, and do not pretend that an OS wake did not happen.
fn startup_signature(rt:&rune::Runtime<State>)->u64{
    use std::hash::{Hash,Hasher};
    let mut hash=std::collections::hash_map::DefaultHasher::new();
    rt.instances.len().hash(&mut hash);
    for i in &rt.instances{
        for v in [i.rect,i.radii,i.fill,i.border,i.params,i.uv,i.clip]{
            for n in v{n.to_bits().hash(&mut hash);}
        }
        i.fade.hash(&mut hash);
    }
    hash.finish()
}

fn startup_retry_window(refuse:bool){
    let _own=locust_core::models::own_claude_listed_for_this_thread();
    let (host,mut rt)=RetryHost::fixture(false,refuse);
    let (release,held)=std::sync::mpsc::channel();
    RETRY_GATE.with_borrow_mut(|gate|*gate=Some(std::sync::Arc::new(std::sync::Mutex::new(held))));
    rt.update(|s,_|{
        s.model_menu=None;
        if let Some(missing)=s.settings_panel.agents.as_mut().and_then(|agents|agents.iter_mut().find(|agent|agent.id=="cursor")){
            missing.id="opencode".into();missing.display_name="OpenCode".into();
        }
        let items=vec![ledger::Item::User("Read the fixture.".into()),ledger::Item::Assistant{
            item_id:"fixture-answer".into(),text:"The fixture is finished.".into(),r#final:true}];
        s.ledger=Some(LedgerPane{header:s.teammates[0].clone(),conversation:Conversation{
            conversation_id:Some("m_old_0".into()),turns:Vec::new()},items:items.clone(),
            dir:std::path::PathBuf::new(),worker:None,snapshot:ledger::Snapshot{
                items,tip:"m_old_0".into(),..Default::default()},cold_tip:None,due:f64::INFINITY,loading:false,
            after_tip:None,after_tip_deadline:None,backoff:0.0});
        for n in 0..200{
            let id=format!("m_old_{n}");
            let name=format!("Named old conversation {n}");
            let at="2020-01-02T10:00:00Z".to_owned();
            s.recent.push(engine::ConversationRow{id:id.clone(),teammate:"Fixture".into(),title:name.clone(),
                started_by:"the person".into(),state:"completed".into(),updated:at.clone()});
            s.ledger_summaries.insert(id.clone(),ledger::Summary{mission_id:id.clone(),title:name.clone(),
                words:name.clone(),created_at:at.clone(),updated:at,..Default::default()});
            s.org.titles.insert(id.clone(),name);
            s.mission_owners.insert(id,"fixture".into());
        }
    });
    rt.settle_all();rt.frame(0.0);rt.frame(0.0);
    assert!(rt.find("model-chip").is_some());
    assert!(rt.elements().iter().filter_map(|e|e.text.as_deref()).any(|words|words.contains("The fixture is finished.")));
    let initial_polls=crate::DATA_POLLS.with(std::cell::Cell::get);
    let (initial_commits,initial_paint)=(rt.stats.commits,startup_signature(&rt));
    let mut draws=0usize;
    for n in 1..=12{
        let due=rt.state.runtime_commands.model_retry.as_ref().unwrap().1;
        let before=rt.stats.commits;
        let delta=(due-rt.clock).max(0.0)+0.001;
        let (_,asks)=rune::Tx::audit_wakes(||rt.frame(delta));
        let deadline_paint=startup_signature(&rt);
        draws+=usize::from(deadline_paint!=initial_paint);
        eprintln!("JOB248_MODEL_FRAME {} deadline asks={:?} commits={} changed={}",n,
            asks.iter().map(|(file,line,paint,_)|(file.rsplit('/').next().unwrap_or(file),line,paint)).collect::<Vec<_>>(),
            rt.stats.commits-before,deadline_paint!=initial_paint);
        assert_eq!(host.calls(),n);
        release.send(()).unwrap();
        host.heard.recv_timeout(Duration::from_secs(30)).expect("the actual worker's answer wakes");
        let before=rt.stats.commits;
        let (_,asks)=rune::Tx::audit_wakes(||rt.frame(0.0));
        let answer_paint=startup_signature(&rt);
        draws+=usize::from(answer_paint!=deadline_paint);
        eprintln!("JOB248_MODEL_FRAME {} receipt asks={:?} commits={} changed={}",n,
            asks.iter().map(|(file,line,paint,_)|(file.rsplit('/').next().unwrap_or(file),line,paint)).collect::<Vec<_>>(),
            rt.stats.commits-before,answer_paint!=deadline_paint);
    }
    assert_eq!(host.calls(),12);
    assert!(rt.state.runtime_commands.model_retry.is_none(),"no later deadline after the minute budget");
    assert_eq!(rt.stats.commits-initial_commits,0,"no rebuild for twelve unchanged model replies");
    assert_eq!(draws,0,"none of the requested checks changed this finished conversation's picture");
    eprintln!("JOB248_MODEL_TOTAL refuse={refuse} checks=12 deadline_and_receipt_frames=24 changed_streams={draws} commits={} data_polls={}",
        rt.stats.commits-initial_commits,crate::DATA_POLLS.with(std::cell::Cell::get)-initial_polls);
}
// Like the history warmer's fixture, the idle picture census needs
// its own process. Other mounted tests publish real process-wide signals
// while running beside it; those are not this fixture's catalogue wakes.
// No extra time or repaint tolerance: retain the exact zero assertions.
fn startup_census_in_own_process(name:&str,refuse:bool){
    const CHILD:&str="LOCUST_JOB248_MODEL_CHILD";
    if std::env::var_os(CHILD).is_some(){startup_retry_window(refuse);return;}
    let test=format!("runtime_commands_ui::claude_models_read_again_tests::{name}");
    let out=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact",&test,"--nocapture","--test-threads=1"])
        .env(CHILD,"1").output().expect("start isolated startup census");
    let stdout=String::from_utf8_lossy(&out.stdout);
    let stderr=String::from_utf8_lossy(&out.stderr);
    println!("{stdout}");eprintln!("{stderr}");
    assert!(out.status.success()&&stdout.contains("1 passed"),"isolated startup census failed");
}
#[test]
fn job248_unchanged_startup_catalogues_do_not_rebuild_the_finished_thread(){
    startup_census_in_own_process("job248_unchanged_startup_catalogues_do_not_rebuild_the_finished_thread",false);
}
#[test]
fn job248_refused_startup_catalogues_do_not_rebuild_the_finished_thread(){
    startup_census_in_own_process("job248_refused_startup_catalogues_do_not_rebuild_the_finished_thread",true);
}

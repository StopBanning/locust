use super::*;
use locust_core::{
    approval::{Decision, Request}, approval_rules::RuleEffect, engine_api::EngineApi,
    ledger_write::{Continuation, LedgerWriter}, store::Store,
};
use std::sync::mpsc::{self, Receiver, Sender};

const WAIT: Duration = Duration::from_secs(8);
const ANCHOR: &str = "issue_anchor";
const TIP: &str = "issue_started";
const WORDS: &str = "Follow up on GitHub issue #23.";

fn issue() -> StartedIssue {
    StartedIssue {
        number: 23, title: "Keep the issue with the send".into(),
        url: "https://github.com/acme/locust/issues/23".into(),
    }
}

// A controlled host, not a substitute Send: the mounted composer and queue
// call the app's real send job. The host publishes a real readable ledger and
// holds its acknowledgment behind a channel, as the shared engine can do.
struct Host {
    store: Store,
    admitted: Sender<Option<StartedIssue>>,
    release: Mutex<Receiver<()>>,
}
impl EngineApi for Host {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, job: native::Send, origin: native::Origin) -> Result<engine::Started, String> {
        assert_eq!(job.conversation.as_deref(), Some(ANCHOR));
        assert_eq!(job.prompt, WORDS);
        let mut writer = LedgerWriter::create_continuing(
            &self.store, TIP, &job.prompt, "synthetic-model", "fixture-agent",
            Some(&Continuation { mission_id: ANCHOR.into(), thread: None }),
        ).unwrap();
        writer.append("run.started", serde_json::json!({}), None).unwrap();
        self.admitted.send(origin.issue.clone()).unwrap();
        self.release.lock().unwrap().recv_timeout(WAIT).unwrap();
        // Model remember_admitted's host-side write (native.rs:4541), using
        // precisely the issue delivered by the real queue/Send route.
        if let Some(issue) = origin.issue {
            let docs = serde_json::Value::Object(serde_json::Map::from_iter([
                (TIP.into(), issue.to_json()),
            ]));
            self.store.save_json(github_issues::ISSUE_ORIGINS_FILE, &docs).unwrap();
        }
        Ok(engine::Started { conversation_id: ANCHOR.into(), mode: "ask".into(), turn: None })
    }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<Request> { vec![] }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn separate_process(test: &str) -> bool {
    const CHILD: &str = "LOCUST_JOB177_ISSUE_PROCESS";
    if std::env::var_os(CHILD).is_some() { return false; }
    let temp = Temp(std::env::temp_dir().join(format!(
        "locust-job177-issue-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&temp.0).unwrap();
    let path = format!("{}::{test}", module_path!());
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", path.split_once("::").unwrap().1, "--nocapture"])
        .env(CHILD, "1").env("LOCUST_NATIVE_DATA", &temp.0)
        .env_remove("LOCUST_ELECTRON_DATA").output().unwrap();
    assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
        "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
    true
}

fn pending_job() -> (Waker, Receiver<()>) {
    let (wake, done) = mpsc::channel();
    (Arc::new(move || { let _ = wake.send(()); }), done)
}

fn press(rt: &mut rune::Runtime<State>, p: [f32; 2]) {
    rt.pointer_down(p[0], p[1]);
    rt.pointer_up(p[0], p[1]);
    rt.frame(0.016);
}

fn chip(rt: &rune::Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("thread-issue-chip-text"))
        .and_then(|e| e.text)
}

fn fixture(queued: bool) {
    let store = Store::local().unwrap();
    let mut before = LedgerWriter::create(&store, ANCHOR, "Previous turn", "synthetic-model", "fixture-agent").unwrap();
    before.append("run.started", serde_json::json!({}), None).unwrap();
    before.append("run.completed", serde_json::json!({}), None).unwrap();
    drop(before);
    let dir = store.ledger_dir().unwrap();
    let (admitted, admission) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    locust_core::engine_api::install(Arc::new(Host {
        store: store.clone(), admitted, release: Mutex::new(blocked),
    })).unwrap();
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.demo = false;
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    let home = store.root().to_string_lossy().into_owned();
    let pane = s.ledger.as_mut().unwrap();
    pane.header.folder = Some(home.clone());
    pane.dir = dir.clone();
    pane.conversation.conversation_id = Some(ANCHOR.into());
    pane.snapshot.tip = ANCHOR.into();
    s.home.folder_path = Some(home);

    let (queue_waker, queue_done) = pending_job();
    if queued {
        let saved = composer::QueuedRow {
            id: "issue_row".into(), key: ANCHOR.into(), wait_for: None, text: WORDS.into(),
            origin: composer::queue::Origin::Person, issue: Some(issue().to_json()),
            attachments: Vec::new(), restored: false, held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
        };
        composer::write_queue(&store, &[saved]).unwrap();
        s.queue_io.set_waker(queue_waker);
        crate::load_composer_store(&mut s);
        queue_done.recv_timeout(WAIT).expect("saved queue read");
        s.issues.pending = None;
    } else {
        s.data = Some(store.clone());
        s.issues.pending = Some(issue());
        s.issues.staged = Some(StagedIssue { target: target(&s).unwrap(), brief: WORDS.into() });
        s.draft.replace_text(WORDS);
    }
    let (issue_waker, issue_done) = pending_job();
    set_waker(&mut s, issue_waker);
    let (send_waker, receipt_done) = pending_job();
    s.sending.set_waker(send_waker);
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0)));
    if queued { rt.update(|s, tx| assert!(crate::poll_queue_io(s, tx))); }
    for _ in 0..6 { rt.frame(0.016); }
    if queued {
        let [x,y,w,h] = rt.elements().into_iter().find(|e| !e.exiting
            && e.text.as_deref() == Some("Send now") && e.path.contains("/queued"))
            .expect("the saved message offers Send now").rect;
        press(&mut rt, [x+w/2.0, y+h/2.0]);
        queue_done.recv_timeout(WAIT).expect("pressed Send now wrote the queue removal");
        rt.update(|s, tx| assert!(crate::poll_queue_io(s, tx)));
    } else {
        let (x,y) = rt.find("send").expect("the real Send");
        press(&mut rt, [x,y]);
    }
    let sent_issue = admission.recv_timeout(WAIT).expect("the mounted Send reached the engine");
    assert!(rt.state.sending.is_pending(), "the start receipt is still held");
    let mut reader = native::session_for(dir, ANCHOR.into(), rt.state.home.folder_path.as_deref());
    let snapshot = reader.poll().expect("the real ledger can be read ahead of the receipt");
    assert_eq!(snapshot.tip, TIP);
    // Land exactly what the existing ledger reader produced. The receipt
    // remains held until after the background lookup has actually settled.
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.items = snapshot.items.clone();
        pane.snapshot = snapshot;
        assert!(!pane.loading);
        poll_remembered(s);
    });
    issue_done.recv_timeout(WAIT).expect("the first issue read finished before the host write");
    rt.update(|s, _| {
        // The request poll may itself have consumed a fast read.
        poll_remembered(s);
        assert!(!s.issues.remembered_job.is_pending());
    });
    rt.frame(0.016);
    assert_eq!(rt.state.issues.requested_issue.as_deref(), Some(TIP));
    assert!(rt.state.issues.remembered_issue.is_none());
    assert_eq!(chip(&rt), None);

    release.send(()).unwrap();
    receipt_done.recv_timeout(WAIT).expect("host wrote the origin and released the real start reply");
    rt.update(|s, tx| assert!(crate::poll_data(s, 0.0, tx)));
    assert!(rt.state.send_origin.is_none(), "the main window accepted the receipt");
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip, TIP);
    if queued {
        assert_eq!(sent_issue, Some(issue()), "the Send now row's issue reached the engine origin");
        assert!(composer::read_queue(&store).unwrap().is_empty());
    }
    assert_eq!(github_issues::remembered(&store, TIP), Some(issue()), "the admitted run has the issue, not just the box");
    // The active receipt runs after the issue poll in poll_data. A miss on
    // this same tip must be invalidated, not just retried on a further tip.
    let retry = rt.state.issues.requested_issue.is_none();
    rt.update(|s, _| { poll_remembered(s); });
    if retry {
        issue_done.recv_timeout(WAIT).expect("the receipt-triggered reread finished");
        rt.update(|s, _| {
            // The request poll may itself have consumed a fast read.
            poll_remembered(s);
            assert!(!s.issues.remembered_job.is_pending());
        });
    }
    rt.frame(0.016);
    assert_eq!(chip(&rt).as_deref(), Some("#23"), "the header reflects the admitted mission's issue");
}

// case: App.tsx:3051–3057,10342–10345 and main/index.ts:10283–10290
#[test]
fn the_start_receipt_reloads_an_issue_missing_from_the_first_read_of_its_tip() {
    if !separate_process("the_start_receipt_reloads_an_issue_missing_from_the_first_read_of_its_tip") {
        fixture(false);
    }
}

// case: App.tsx:5738–5740,11098–11102,11124,10342–10345
#[test]
fn sending_a_saved_issue_from_the_queue_keeps_it_in_the_origin_and_header() {
    if !separate_process("sending_a_saved_issue_from_the_queue_keeps_it_in_the_origin_and_header") {
        fixture(true);
    }
}

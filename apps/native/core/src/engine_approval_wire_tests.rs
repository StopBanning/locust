//! Approval presentation is decided by the engine, not reconstructed in the window process.
use super::*;
use crate::approval;
use std::{
    fs,
    process::{Child, Command},
    time::Instant,
};

#[cfg(not(target_os = "macos"))]
use std::net::{TcpListener, SocketAddr};

const TEST: &str = "engine_process::approval_wire_tests::the_other_process_draws_the_engines_tool_attribution_and_rule_reason";
const SIDE: &str = "LOCUST_APPROVAL_WIRE_TEST_SIDE";
const ROOT: &str = "LOCUST_APPROVAL_WIRE_TEST_ROOT";
const TOOL: &str = "toolu_fixture";
#[cfg(not(windows))]
const FOLDER: &str = "/work/shop";
#[cfg(windows)]
const FOLDER: &str = r"C:\work\shop";

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    loop {
        if let Some(value) = read() { return value; }
        assert!(Instant::now() < deadline, "approval wire fixture did not reach its state");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Electron permission-host.ts:295 gives the card the runtime's tool id. index.ts:2550,2582
/// gives it the rule's own reason, drawn exactly in ApprovalCard.tsx:566-567.
#[test]
fn the_other_process_draws_the_engines_tool_attribution_and_rule_reason() {
    if let Some(side) = std::env::var_os(SIDE) {
        let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
        if side == "engine" {
            let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
            let _guard = native::hooks::install(store.clone(), None);
            crate::approval_rule_store::add(&store, crate::approval_rules::ApprovalRuleDraft {
                effect: RuleEffect::Allow,
                kind: crate::approval_rules::RuleKind::Command,
                pattern: "npm test".into(),
                teammate_id: None,
                folder: Some(FOLDER.into()),
            }).unwrap();
            let channel = native::approvals_channel();
            let owner = channel.clone();
            let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
            let ask = std::thread::spawn(move || owner.ask_claude(
                "run_fixture", "mission_fixture", TOOL, "Bash",
                &json!({"command":"npm test; rm -rf build"}), FOLDER,
                &|| Instant::now() >= deadline,
            ));
            let card = wait_for(|| channel.waiting().into_iter().next());
            assert_eq!(approval::tool_use_of(&card.approval_id).as_deref(), Some(TOOL));
            assert_eq!(approval::asked_again_of(&card.approval_id).as_deref(),
                Some(crate::approval_rules::COMPOUND_REFUSAL));
            // The real product socket on the Mac. The Linux isolated worker
            // cannot reliably create AF_UNIX sockets, so it uses the same
            // wire dispatcher on a private loopback listener below.
            #[cfg(target_os = "macos")]
            {
                let _server = Server::start(store.root()).unwrap();
                fs::write(root.join("address"), "unix").unwrap();
                assert_eq!(ask.join().unwrap().unwrap()["behavior"], "deny");
                // The card's answer is delivered before the command's reply
                // is sent. Keep the server until the client has read its reply.
                wait_for(|| root.join("window_done").exists().then_some(()));
                return;
            }
            #[cfg(not(target_os = "macos"))]
            {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                fs::write(root.join("address.tmp"), listener.local_addr().unwrap().to_string()).unwrap();
                fs::rename(root.join("address.tmp"), root.join("address")).unwrap();
                for op in ["reads", "decide"] {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut line = String::new();
                    BufReader::new(&mut stream).read_line(&mut line).unwrap();
                    let request: Value = serde_json::from_str(&line).unwrap();
                    assert_eq!(request["op"], op);
                    writeln!(stream, "{}", answer(&InProcess, &request)).unwrap();
                }
                assert_eq!(ask.join().unwrap().unwrap()["behavior"], "deny");
                return;
            }
        }
        #[cfg(target_os = "macos")]
        let client = Client::resting_for_test(root.join("native").join(SOCKET));
        #[cfg(not(target_os = "macos"))]
        let client = {
            let address: SocketAddr = fs::read_to_string(root.join("address")).unwrap().parse().unwrap();
            Client::chat_loopback(address)
        };
        let cards = client.waiting();
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!(card.mission_id, "mission_fixture");
        assert_eq!(approval::tool_use_of(&card.approval_id).as_deref(), Some(TOOL),
            "the window needs the engine's tool call id to name the helper that asked");
        assert_eq!(approval::card_note(card),
            format!("Nothing has happened yet. {}", crate::approval_rules::COMPOUND_REFUSAL),
            "the window draws the exact rule refusal, not its generic Always line");
        client.decide(&card.approval_id, Decision::Deny, None).unwrap();
        fs::write(root.join("window_done"), []).unwrap();
        return;
    }
    let root = PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").unwrap()).join(
        format!("ap-{}-{:x}", std::process::id(), crate::invariants::unique_nanos() % 0xffff_ffff_ffff));
    // Store::new canonicalizes this runner's already-absolute temporary root.
    #[cfg(target_os = "macos")]
    assert!(root.join("native").join(SOCKET).as_os_str().len() < 104);
    fs::create_dir_all(root.join("native")).unwrap();
    fs::create_dir_all(root.join("electron")).unwrap();
    let root = Fixture(root);
    let child = |side: &str| Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(SIDE, side).env(ROOT, &root.0).spawn().unwrap();
    let mut engine = Worker(child("engine"));
    wait_for(|| {
        assert!(engine.0.try_wait().unwrap().is_none(), "approval engine fixture exited before offering its card");
        root.0.join("address").exists().then_some(())
    });
    let mut window = Worker(child("window"));
    let status = wait_for(|| window.0.try_wait().unwrap());
    assert!(status.success(), "approval window failed: {status}");
    let status = wait_for(|| engine.0.try_wait().unwrap());
    assert!(status.success(), "approval engine failed: {status}");
}

fn question(id: &str, skippable: bool, answer_in: Option<&str>) -> Request {
    Request {
        approval_id: id.into(), mission_id: "mission_fixture".into(), runtime: "antigravity".into(),
        kind: Kind::Question, summary: "A question".into(), detail: String::new(), cwd: None,
        requested_at: "2026-11-12T00:00:00Z".into(), always_covers: None, always_key: None,
        data_sent_says: None, reversible_says: None, patch: None, claude_input: None,
        skippable, answer_in: answer_in.map(str::to_owned),
        questions: approval::questions_of(&json!({"questions":[{"id":"0","question":"Which option?","options":[{"label":"A","description":""}]}]})),
    }
}

#[test]
fn a_wire_question_keeps_skip_and_where_it_can_be_answered_and_old_cards_still_read() {
    // Electron antigravity-mission.ts:459 and ApprovalCard.tsx:479-482:
    // a located waiting step has Skip; an unlocated one can only be answered elsewhere.
    let skip = question("ap_skip_fixture", true, None);
    let elsewhere = question("ap_elsewhere_fixture", false, Some("Antigravity"));
    let encoded = json!({"waiting": [card_json(&skip), card_json(&elsewhere)]});
    let (reads, _) = reads_from(&encoded);
    assert_eq!(reads.waiting.len(), 2);
    assert!(reads.waiting[0].skippable);
    assert_eq!(reads.waiting[0].answer_in, None);
    assert!(!reads.waiting[1].skippable);
    assert_eq!(reads.waiting[1].answer_in.as_deref(), Some("Antigravity"));
    assert_eq!(reads.waiting[0].questions, skip.questions);

    let mut legacy = card_json(&question("ap_old_fixture", true, Some("Antigravity")));
    for field in ["skippable", "answerIn", "toolUseId", "askedAgain"] {
        legacy.as_object_mut().unwrap().remove(field);
    }
    let (reads, _) = reads_from(&json!({"waiting":[legacy]}));
    let old = &reads.waiting[0];
    assert!(!old.skippable);
    assert_eq!(old.answer_in, None);
    assert_eq!(approval::tool_use_of(&old.approval_id), None);
    assert_eq!(approval::asked_again_of(&old.approval_id), None);
}

#[test]
fn repeated_engine_reads_do_not_crowd_out_another_card_and_incoming_cards_cannot_set_its_words() {
    const CHILD: &str = "LOCUST_APPROVAL_DISPLAY_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        // These two caches are process-wide; other core tests can also be asking
        // for approvals. Give this bounded-cache witness its own process.
        let result = Command::new(std::env::current_exe().unwrap()).args([
            "--exact", "engine_process::approval_wire_tests::repeated_engine_reads_do_not_crowd_out_another_card_and_incoming_cards_cannot_set_its_words",
            "--nocapture", "--test-threads=1",
        ]).env(CHILD, "1").output().unwrap();
        assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        return;
    }
    let wire = |id: &str, tool: &str, why: &str| {
        let mut card = card_json(&question(id, false, None));
        card["toolUseId"] = json!(tool);
        card["askedAgain"] = json!(why);
        card
    };
    let first = wire("ap_first_fixture", "tool_first", "The first rule reason.");
    // card_from also decodes a window's save-rule-and-decide command.
    let parsed = card_from(&first).unwrap();
    assert_eq!(approval::tool_use_of(&parsed.approval_id), None);
    assert_eq!(approval::asked_again_of(&parsed.approval_id), None);

    let _ = reads_from(&json!({"waiting":[first]}));
    let second = wire("ap_second_fixture", "tool_second", "The second rule reason.");
    for _ in 0..(approval::MAX_PENDING + 1) {
        let _ = reads_from(&json!({"waiting":[second.clone()]}));
    }
    assert_eq!(approval::tool_use_of("ap_first_fixture").as_deref(), Some("tool_first"));
    assert_eq!(approval::asked_again_of("ap_first_fixture").as_deref(), Some("The first rule reason."));
    assert_eq!(approval::tool_use_of("ap_second_fixture").as_deref(), Some("tool_second"));
    assert_eq!(approval::asked_again_of("ap_second_fixture").as_deref(), Some("The second rule reason."));

    // A card from an older engine, or malformed metadata, must not show the
    // last value we heard for this card. No new tool id is guessed.
    let mut stale = second;
    stale["toolUseId"] = json!("not an id");
    stale.as_object_mut().unwrap().remove("askedAgain");
    let _ = reads_from(&json!({"waiting":[stale]}));
    assert_eq!(approval::tool_use_of("ap_second_fixture"), None);
    assert_eq!(approval::asked_again_of("ap_second_fixture"), None);
}

#[test]
fn f501_checked_phone_wire_keeps_the_question_and_approves_only_ordinary_cards() {
    let root = std::env::temp_dir().join(format!("locust-f501-wire-{}", crate::invariants::unique_nanos()));
    let root = Fixture(root);
    let store = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let _guard = native::hooks::install(store, None);
    let channel = native::approvals_channel();
    let mission = "mission_f501_wire";
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let asking = channel.clone();
    let question = std::thread::spawn(move || asking.ask_codex_with_changes(
        "run_f501_wire", mission, "codex", "item/tool/requestUserInput",
        &json!({"questions":[{"id":"q1","question":"Which option?","options":[{"label":"First"}]}]}),
        json!(1), None, &|| Instant::now() >= deadline));
    let card = wait_for(|| channel.waiting_for_mission(mission).pop());
    let reply = answer(&InProcess, &json!({"op":"decide-phone","approvalId":card.approval_id,"approve":true}));
    let still = channel.waiting_for_mission(mission);
    let desktop = answer(&InProcess, &json!({"op":"answer","approvalId":card.approval_id,"answers":[["q1",["First"]]]}));
    let heard = question.join().unwrap();
    assert_eq!(reply, json!({"error":"Answer this one in Locust on your computer."}));
    assert_eq!(still.len(), 1);
    assert_eq!(still[0].approval_id, card.approval_id);
    assert_eq!(desktop, json!({"ok":null}));
    assert_eq!(heard, Ok(json!({"answers":{"q1":{"answers":["First"]}}})));

    for (mission, approve, expected) in [("mission_f501_allow", true, "accept"), ("mission_f501_deny", false, "decline")] {
        let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
        let asking = channel.clone();
        let run = format!("run_{mission}");
        let command = std::thread::spawn(move || asking.ask_codex_with_changes(
            &run, mission, "codex", "item/commandExecution/requestApproval", &json!({"command":"echo fixture"}),
            json!(1), None, &|| Instant::now() >= deadline));
        let card = wait_for(|| channel.waiting_for_mission(mission).pop());
        let reply = answer(&InProcess, &json!({"op":"decide-phone","approvalId":card.approval_id,"approve":approve}));
        if reply != json!({"ok":null}) {
            // Clean up quickly if a planted break refuses the call instead.
            let _ = native::decide_approval(&card.approval_id, Decision::Deny, None);
        }
        let heard = command.join().unwrap();
        assert_eq!(reply, json!({"ok":null}));
        assert_eq!(heard.unwrap()["decision"], expected);
        assert!(channel.waiting_for_mission(mission).is_empty());
    }
}

//! Mounted composer chat-kind controls: pinned Electron Composer.tsx and App.tsx at 3f8b2e0b2.
//! The owner and local-send entry both use stand-ins; no provider, GitHub account, or sign-in page.
use super::*;
use super::stand_in::StandIn;
use crate::{Conversation, LedgerPane, State};
use locust_core::cloud_turns::CloudFolder;
use rune::{Env, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Policy;
impl Drop for Policy {
    fn drop(&mut self) {
        locust_core::org_policy::use_policy_on_this_thread(None);
    }
}

struct World {
    root: PathBuf,
    cloud: Arc<StandIn>,
    sends: Arc<AtomicUsize>,
    // Restores the process's policy for this test thread only.
    _policy: Policy,
}
impl Drop for World {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

/// The window's state is made in a frame of its own: 399 KB of it was held under every first drawing.
fn window(runtime: &str, enabled: bool, managed: bool, latest: Option<&str>) -> (World, Runtime<State>) {
    let (world, mut rt) = made(runtime, enabled, managed, latest);
    rt.frame(0.0);
    poll_cloud(&mut rt);
    (world, rt)
}

#[inline(never)]
fn made(runtime: &str, enabled: bool, managed: bool, latest: Option<&str>) -> (World, Runtime<State>) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-chat-choice-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("folder")).unwrap();
    let root = root.canonicalize().unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let cloud = Arc::new(StandIn::default());
    let sends = Arc::new(AtomicUsize::new(0));
    let mut policy = serde_json::Map::new();
    if managed { policy.insert("cloud".into(), serde_json::json!(false)); }
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        policy, present: managed, path: "test-policy.json".into(), error: None,
    }));
    let mut s = State::default();
    crate::scenes::empty_scene(&mut s);
    s.teammates[0].runtime = Some(runtime.into());
    s.teammates[0].folder = Some(root.join("folder").to_string_lossy().into_owned());
    crate::scenes::seed_picture_agents(&mut s);
    s.conversations.get_mut("codec").unwrap().conversation_id = Some("older".into());
    s.home.folder_path = Some(root.join("folder").to_string_lossy().into_owned());
    s.browser.initialized = true;
    s.demo = false;
    s.nothing_installed = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.data = Some(store);
    let local = Arc::clone(&sends);
    s.test_send = Some(Arc::new(move |_, _| {
        local.fetch_add(1, Ordering::SeqCst);
        Err("test local send".into())
    }));
    s.reduced_motion.set(true);
    if let Some(mission) = latest {
        s.ledger = Some(LedgerPane {
            header: s.teammates[0].clone(), conversation: Conversation { conversation_id: Some("older".into()), turns: vec![] },
            items: vec![], snapshot: locust_core::ledger::Snapshot {
                tip: mission.into(), turn_metas: vec![locust_core::ledger::Metadata {
                    mission_id: mission.into(), runtime: runtime.into(), ..Default::default()
                }], ..Default::default()
            },
            dir: root.join("folder"), worker: None, cold_tip: None, due: f64::INFINITY,
            loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
    }
    setup_with(&mut s, Arc::new(|| {}), enabled.then_some(std::ffi::OsStr::new("1")));
    use_stand_in(&mut s, cloud.make());
    let rt = Runtime::new(s, crate::view, (1215.0, 900.0), Env::new(true, 1.0));
    (World { root, cloud, sends, _policy: Policy }, rt)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 { rt.frame(1.0 / 60.0); }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key} in {:?}", words(rt)));
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(rt);
}

fn poll_cloud(rt: &mut Runtime<State>) {
    rt.update(|s, _| { super::poll(s, true); });
    settle(rt);
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn row(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn kind(rt: &Runtime<State>, expected: &str, hint: &str) {
    let chip = row(rt, "compare-mode-chip");
    assert_eq!(chip.label.as_deref(), Some(expected));
    assert_eq!(chip.help.as_deref(), Some(hint));
}

fn placeholder(rt: &Runtime<State>, expected: &str) {
    let tree = rt.accessibility_tree();
    let node = &tree.nodes.iter().find(|(_, node)| node.author_id() == Some("composer")).unwrap().1;
    assert_eq!(node.placeholder(), Some(expected));
}

fn check(r: &Request) -> bool { matches!(r, Request::ForFolder(_)) }
fn ask_reply() -> Reply {
    Reply::Folder(CloudFolder { repo: "example/fixture".into(), branch: Some("main".into()), computer: None })
}

#[test]
// Composer.tsx:504–524,2430,2480–2485; App.tsx:11000–11024: both makers have their Cloud AND Cloud computer.
fn job212_a_makers_keep_cloud_and_offer_their_agent_on_the_computer_before_background() {
    for (runtime, agent, description) in [
        ("codex", CloudAgent::Codex, "Codex runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done"),
        ("claude", CloudAgent::Claude, "Claude Code runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done"),
    ] {
        let (world, mut rt) = window(runtime, true, false, None);
        press(&mut rt, "compare-mode-chip");
        assert!(row(&rt, "compare-mode-blind").rect[1] < row(&rt, "compare-mode-cloud").rect[1]);
        assert!(row(&rt, "compare-mode-cloud").rect[1] < row(&rt, "compare-mode-computer").rect[1]);
        if runtime == "claude" {
            assert!(row(&rt, "compare-mode-computer").rect[1] < row(&rt, "compare-mode-background").rect[1]);
        }
        assert!(words(&rt).iter().any(|line| line == description));
        assert_eq!(row(&rt, "compare-mode-computer-glyph").rect[2], 15.0);
        press(&mut rt, "compare-mode-computer");
        kind(&rt, "Chat mode: Cloud computer", description);
        placeholder(&rt, "Describe a task for your cloud computer…");
        assert!(world.cloud.requests().iter().any(|r| matches!(r, Request::ForFolder(folder)
            if folder == &world.root.join("folder"))));
        world.cloud.last(check).answer(Ok(ask_reply()));
        poll_cloud(&mut rt);
        // The setup screen names the selected agent, not some other maker.
        assert!(words(&rt).iter().any(|line| line.starts_with(&format!("{} goes on it, signed in with your ", agent.display_name()))),
            "the actual setup dialogue names the agent: {:?}", words(&rt));
        assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
    }
}

#[test]
// Composer.tsx:511,522,1153; App.tsx:11000–11003,9159–9167,11667–11673.
fn job212_a_opencode_cloud_holds_the_check_while_the_composer_still_takes_keys_and_not_now_turns_it_off() {
    let (world, mut rt) = window("opencode", true, false, None);
    press(&mut rt, "compare-mode-chip");
    assert!(rt.find("compare-mode-computer").is_none());
    press(&mut rt, "compare-mode-cloud");
    kind(&rt, "Chat mode: Cloud", "Runs on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done");
    placeholder(&rt, "Describe a task for your cloud computer…");
    press(&mut rt, "composer");
    rt.paste("A thought while waiting");
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "A thought while waiting");
    assert!(row(&rt, "composer").focused, "real input still has the keys");
    assert_eq!(world.cloud.count(check), 1);
    assert!(rt.find("cloud-setup-SetUp").is_none());
    world.cloud.last(check).answer(Ok(ask_reply()));
    poll_cloud(&mut rt);
    assert!(rt.find("cloud-setup-SetUp").is_some());
    press(&mut rt, "cloud-setup-Close");
    kind(&rt, "Chat mode: Direct", "Chat with one model at a time");
    assert_eq!(rt.state.draft.text, "A thought while waiting");
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
}

#[test]
// App.tsx:4336–4361: per conversation, not per teammate; Composer.tsx:2457–2471 explicit Direct turns it off.
fn job212_a_the_cloud_choice_belongs_to_that_conversation_not_the_next_and_is_retained_on_return() {
    let (world, mut rt) = window("codex", true, false, None);
    press(&mut rt, "compare-mode-chip");
    press(&mut rt, "compare-mode-computer");
    let late = world.cloud.last(check);
    rt.update(|s, _| s.conversations.get_mut("codec").unwrap().conversation_id = Some("second".into()));
    poll_cloud(&mut rt);
    kind(&rt, "Chat mode: Direct", "Chat with one model at a time");
    // A late check for the first conversation cannot ask a question for the second one.
    late.answer(Ok(ask_reply()));
    poll_cloud(&mut rt);
    assert!(rt.find("cloud-setup-SetUp").is_none());
    rt.update(|s, _| s.conversations.get_mut("codec").unwrap().conversation_id = Some("older".into()));
    poll_cloud(&mut rt);
    kind(&rt, "Chat mode: Cloud computer", "Codex runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done");
    press(&mut rt, "compare-mode-chip");
    press(&mut rt, "compare-mode-direct");
    kind(&rt, "Chat mode: Direct", "Chat with one model at a time");
    assert_eq!(world.cloud.count(check), 1, "moving through chats is not a new setup request");
}

#[test]
// App.tsx:4324–4335: the last cloud turn restores the route from its record, not a guess while the read is still held.
fn job212_a_a_reopened_conversation_does_not_send_here_while_cloud_attribution_is_unknown() {
    let (world, mut rt) = window("codex", true, false, Some("last"));
    let held = world.cloud.last(|r| matches!(r, Request::Of(m) if m == "last"));
    press(&mut rt, "composer");
    rt.paste("Continue the work");
    settle(&mut rt);
    press(&mut rt, "send");
    assert_eq!(rt.state.draft.text, "Continue the work");
    assert!(words(&rt).iter().any(|line| line == "Locust has not confirmed where this conversation can continue. Choose Direct to work on this computer."));
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    held.answer(Ok(Reply::Of(Some(("task".into(), "owned-computer".into())))));
    poll_cloud(&mut rt);
    kind(&rt, "Chat mode: Cloud computer", "Codex runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done");
    press(&mut rt, "compare-mode-chip");
    press(&mut rt, "compare-mode-direct");
    for _ in 0..3 { poll_cloud(&mut rt); }
    kind(&rt, "Chat mode: Direct", "Chat with one model at a time");
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Of(_))), 1);
}

#[test]
// Composer.tsx:2429,2437; organizationPolicy.tsx:7–9: both Cloud rows are disabled, not silent refusals.
fn job212_a_managed_cloud_rows_say_who_set_them_and_own_their_disabled_presses() {
    let (world, mut rt) = window("codex", true, true, None);
    press(&mut rt, "compare-mode-chip");
    assert!(words(&rt).iter().any(|line| line == "Set by your organization"));
    for key in ["compare-mode-cloud", "compare-mode-computer"] {
        let tree = rt.accessibility_tree();
        let node = &tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap().1;
        assert!(node.is_disabled());
        assert!(node.description().unwrap().contains("Set by your organization"));
        press(&mut rt, key);
    }
    assert_eq!(world.cloud.count(check), 0);
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
    kind(&rt, "Chat mode: Direct", "Chat with one model at a time");
}

#[test]
// User's off-by-default switch: no new visible chat choice and no owner/attribution/folder request on the real menu.
fn job212_a_off_keeps_the_old_maker_menu_and_opencode_absence_with_no_cloud_owner_or_read() {
    for runtime in ["codex", "claude", "opencode"] {
        let (world, mut rt) = window(runtime, false, false, Some("last"));
        press(&mut rt, "compare-mode-chip");
        assert!(rt.find("compare-mode-computer").is_none());
        assert_eq!(rt.find("compare-mode-cloud").is_some(), runtime != "opencode");
        let mut rows: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "menuitemradio"
            && e.key.as_deref().is_some_and(|key| key.starts_with("compare-mode-"))).collect();
        rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        let mut expected = vec!["Direct", "Compare", "Blind"];
        if runtime != "opencode" { expected.push("Cloud"); }
        if runtime == "claude" { expected.push("Background"); }
        assert_eq!(rows.iter().filter_map(|e| e.label.as_deref()).collect::<Vec<_>>(), expected);
        assert_eq!(row(&rt, "compare-mode-menu").rect[2], 306.0);
        press(&mut rt, "compare-mode-direct");
        poll_cloud(&mut rt);
        assert_eq!(world.cloud.built.load(Ordering::SeqCst), 0);
        assert!(world.cloud.requests().is_empty());
        assert!(port(&rt.state).is_none());
    }
}

// ---- 212 B: the send packet is held by its exact asynchronous request ----------------------------

fn cloud_send_box(runtime: &str) -> (World, Runtime<State>) {
    use locust_core::cloud_turns::{CloudAgentState, CloudComputerReading, Codespace};
    let (world, mut rt) = window(runtime, true, false, None);
    press(&mut rt, "compare-mode-chip");
    press(&mut rt, if runtime == "opencode" { "compare-mode-cloud" } else { "compare-mode-computer" });
    world.cloud.last(check).answer(Ok(Reply::Folder(CloudFolder {
        repo: "example/fixture".into(), branch: Some("main".into()),
        computer: Some(CloudComputerReading {
            computer: Codespace {
                name: "owned-computer".into(), display_name: "Locust".into(),
                state: "Available".into(), repository: "example/fixture".into(), last_used_at: None,
            },
            agents: [("claude".into(), CloudAgentState::SignedIn), ("codex".into(), CloudAgentState::SignedIn)].into_iter().collect(),
            hours_this_month: None,
        })
    })));
    poll_cloud(&mut rt);
    assert!(rt.find("cloud-setup-dialog").is_none());
    (world, rt)
}

fn is_dispatch(r: &Request) -> bool { matches!(r, Request::Dispatch(_)) }

#[test]
// App.tsx:5969–5983: no setup is purchased on Send; the typed refusal restores
// the exact original packet and opens the question over its actual folder.
fn job212_b_the_held_send_asks_once_and_setup_refusal_gives_the_words_and_files_back() {
    use locust_core::{cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudSetup};
    let (world, mut rt) = cloud_send_box("opencode");
    press(&mut rt, "composer");
    rt.paste("Check the report");
    rt.update(|s, _| s.attached = vec![".locust/attachments/report.txt".into()]);
    settle(&mut rt);
    press(&mut rt, "send");
    assert_eq!(world.cloud.count(is_dispatch), 1);
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    let req = world.cloud.requests().into_iter().find(is_dispatch).unwrap();
    let Request::Dispatch(dispatch) = req else { unreachable!() };
    assert_eq!(dispatch.runtime, "opencode");
    assert_eq!(dispatch.folder, world.root.join("folder"));
    assert!(dispatch.prompt.contains("Check the report"));
    assert!(dispatch.prompt.contains(".locust/attachments/report.txt"));
    assert!(rt.state.draft.text.is_empty());
    // While the owner is held, the window still types, but cannot send twice.
    press(&mut rt, "composer");
    rt.paste("A newer note");
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "A newer note");
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().find(|(_, node)| node.author_id() == Some("send")).unwrap().1.is_disabled(), "the drawn Send is off");
    press(&mut rt, "send");
    assert_eq!(world.cloud.count(is_dispatch), 1);
    assert!(rt.state.flight.is_none(), "no local mission was recorded");
    let reply = Reply::Dispatch(Err(CloudDispatchError::CloudSetupNeeded {
        message: "Your cloud computer for this repository is not set up yet.".into(),
        setup: CloudSetup { repo: "example/fixture".into(), branch: Some("main".into()), permission: false },
    }));
    world.cloud.last(is_dispatch).answer(Ok(reply));
    poll_cloud(&mut rt);
    assert!(rt.find("cloud-setup-SetUp").is_some());
    assert_eq!(rt.state.draft.text, "Check the report\n\nA newer note");
    assert_eq!(rt.state.attached, [".locust/attachments/report.txt"]);
    assert_eq!(rt.state.draft_return_note.as_deref(), Some("Not sent: your cloud computer is not set up for this repository yet. Your message is back in the box."));
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

#[test]
// App.tsx:5985–5995 and Composer.tsx:1323–1340: the answer is addressed
// to the box where the words were written, even after navigation.
fn job212_b_sign_in_refusal_returns_to_its_own_conversation_not_the_next_teammate() {
    use locust_core::{cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudSignIn};
    let (world, mut rt) = cloud_send_box("codex");
    rt.update(|s, _| crate::composer_wiring::sync_draft_key(s));
    press(&mut rt, "composer");
    rt.paste("Read my note");
    settle(&mut rt);
    press(&mut rt, "send");
    let held = world.cloud.last(is_dispatch);
    press(&mut rt, "teammate-scout");
    press(&mut rt, "composer");
    rt.paste("Other conversation");
    settle(&mut rt);
    held.answer(Ok(Reply::Dispatch(Err(CloudDispatchError::CloudSignInNeeded {
        message: "Codex is not signed in on your cloud computer yet.".into(),
        sign_in: CloudSignIn { computer: "owned-computer".into(), repo: "example/fixture".into(), agent: CloudAgent::Codex },
    }))));
    poll_cloud(&mut rt);
    assert_eq!(rt.state.draft.text, "Other conversation");
    assert!(rt.find("cloud-setup-SignIn").is_some(), "{:?}", words(&rt));
    assert_eq!(rt.state.cloud_computer.setup.as_ref().and_then(|d| d.agent), Some(CloudAgent::Codex));
    // Dismiss the offer; returning to the first conversation reveals its own draft.
    press(&mut rt, "cloud-setup-Close");
    press(&mut rt, "teammate-codec");
    assert_eq!(rt.state.draft.text, "Read my note");
    assert!(world.sends.load(Ordering::SeqCst) == 0);
    assert_eq!(world.cloud.count(is_dispatch), 1);
}

#[test]
// shared/start-phase.ts:27–34: preparation words come from the held request,
// not from a local turn's start phase. The full thread live line still needs
// an engine admission receipt.
fn job212_b_a_held_cloud_request_shows_each_readying_phase_and_an_unknown_answer_is_not_resent() {
    use locust_core::{cloud_service::Progress, cloud_turns::CloudStartPhase::*};
    let (world, mut rt) = cloud_send_box("opencode");
    press(&mut rt, "composer");
    rt.paste("One cloud request");
    settle(&mut rt);
    press(&mut rt, "send");
    let held = world.cloud.last(is_dispatch);
    for (phase, words_here) in [
        (CloudMaking, "Making your cloud computer, about a minute"),
        (CloudWaking, "Waking your cloud computer, about a minute and a half"),
        (CloudInstalling, "Setting up OpenCode on your cloud computer"),
        (CloudBringing, "Bringing this folder to your cloud computer"),
    ] {
        held.step(Progress::Prepare(phase));
        poll_cloud(&mut rt);
        assert!(words(&rt).iter().any(|t| t == words_here), "{:?}", words(&rt));
    }
    held.answer(Err(CloudComputerError::Other("The cloud worker stopped before it finished.".into())));
    poll_cloud(&mut rt);
    assert!(rt.find("cloud-send-uncertain").is_some());
    assert!(words(&rt).iter().any(|t| t == "One cloud request"));
    assert!(rt.state.draft.text.is_empty());
    for _ in 0..3 { poll_cloud(&mut rt); }
    assert_eq!(world.cloud.count(is_dispatch), 1);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

#[test]
// codex-mission.ts:1686–1689: a named local account cannot be carried there.
fn job212_b_an_added_account_refuses_before_the_port_and_keeps_the_box() {
    let (world, mut rt) = cloud_send_box("codex");
    rt.update(|s, _| s.teammates[0].account = Some("local-account".into()));
    press(&mut rt, "composer");
    rt.paste("Keep this draft");
    settle(&mut rt);
    press(&mut rt, "send");
    assert_eq!(world.cloud.count(is_dispatch), 0);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    assert_eq!(rt.state.draft.text, "Keep this draft");
    assert!(words(&rt).iter().any(|t| t.contains("Added accounts run on this computer.")), "{:?}", words(&rt));
}

#[test]
// codex-mission.ts:1954–1956: an unavailable cloud transport says so, not a
// local start. This is also the intentional production boundary for 212.
fn job212_b_a_port_without_engine_admission_never_takes_the_words_or_starts_locally() {
    let (world, mut rt) = cloud_send_box("codex");
    world.cloud.blocked_dispatch.store(true, Ordering::SeqCst);
    press(&mut rt, "composer");
    rt.paste("No local fallback");
    settle(&mut rt);
    press(&mut rt, "send");
    assert_eq!(rt.state.draft.text, "No local fallback");
    assert!(words(&rt).iter().any(|t| t == "Not sent: Cloud is not available in this window."));
    assert_eq!(world.cloud.count(is_dispatch), 0);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

#[test]
// IdleTeammate.tsx:187–190 and the same unavailable-route refusal in
// codex-mission.ts:1954–1956: the direct starter road must not bypass the
// chosen cloud routing, even though it calls the shared send entry.
fn job212_b_the_real_starter_cannot_bypass_the_cloud_boundary() {
    let (world, mut rt) = cloud_send_box("codex");
    world.cloud.blocked_dispatch.store(true, Ordering::SeqCst);
    press(&mut rt, "idle-starter-0");
    assert_eq!(world.cloud.count(is_dispatch), 0);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    assert!(rt.state.flight.is_none());
    assert!(words(&rt).iter().any(|t| t == "Not sent: Cloud is not available in this window."));
    assert!(!rt.state.draft.text.is_empty(), "the starter's words are still in the box");
}

#[test]
// App.tsx:5715–5735,5969–5995 sends the full composer packet to admission,
// not a cloud service request that has already started recording its own turn.
fn job213_b_cloud_send_uses_the_normal_start_worker_and_returns_its_packet_once() {
    use locust_core::{cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudSetup};
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (world, mut rt) = cloud_send_box("codex");
    let (sent, received) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let (wake, landed) = mpsc::channel();
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        s.cloud_computer.test_admission = Some(Arc::new(move |job, origin| {
            sent.send((job.prompt, job.conversation, job.teammate.id,
                origin.folder, origin.window_send_id, origin.as_runtime_command, origin.picked_files)).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Err(CloudDispatchError::CloudSetupNeeded {
                message: "Your cloud computer for this repository is not set up yet.".into(),
                setup: CloudSetup { repo: "example/fixture".into(), branch: Some("main".into()), permission: false },
            })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    });
    press(&mut rt, "composer");
    rt.paste("A cloud answer");
    rt.update(|s, _| s.attached = vec![".locust/attachments/report.txt".into()]);
    press(&mut rt, "send");
    let (prompt, conversation, teammate, folder, window_id, as_command, picked) = received.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(prompt.contains("A cloud answer") && prompt.contains(".locust/attachments/report.txt"));
    assert_eq!(conversation.as_deref(), Some("older"));
    assert_eq!(teammate, "codec");
    assert_eq!(picked, [".locust/attachments/report.txt"]);
    assert_eq!(folder, Some(world.root.join("folder")));
    assert!(window_id.is_some() && as_command);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    assert_eq!(world.cloud.count(is_dispatch), 0, "only the engine may admit a send");
    assert_eq!(world.cloud.count(|r| matches!(r, Request::Setup { .. })), 0);
    // The window continues to draw and take keys with its engine worker held.
    press(&mut rt, "composer");
    rt.paste("More words");
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "More words");
    assert!(received.try_recv().is_err());
    release.send(()).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).expect("the admission wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
    settle(&mut rt);
    assert!(rt.find("cloud-setup-SetUp").is_some(), "the mounted receipt did not show Set up: {:?}", words(&rt));
    assert_eq!(rt.state.draft.text, "A cloud answer\n\nMore words");
    assert_eq!(rt.state.attached, [".locust/attachments/report.txt"]);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    assert!(received.try_recv().is_err());
}

#[test]
fn a_refused_cloud_send_does_not_leave_its_scout_card_for_the_next_send() {
    let (world, mut rt) = cloud_send_box("codex");
    world.cloud.blocked_dispatch.store(true, Ordering::SeqCst);
    rt.update(|s, _| s.scout.pending_send_card_id = Some("card-1".into()));
    press(&mut rt, "idle-starter-0");
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
    assert_eq!(rt.state.scout.pending_send_card_id, None);
}

#[test]
// case: says each step of readying it on the live line
// Electron 3f8b2e0b2 shared/start-phase.ts:27–34 and ThreadItems.tsx:1277–1278.
// The existing start clock supplies the normal thread's swept headline, first
// under the actual Send marker, then under the admitted mission as well.
fn job214_d2_cloud_phases_reach_the_provisional_thread_live_line() {
    use locust_core::{cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudStartPhase, start_timing::Clock};
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (_world, mut rt) = cloud_send_box("codex");
    let (sent, received) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        s.cloud_computer.test_admission = Some(Arc::new(move |_, origin| {
            sent.send(origin.window_send_id.expect("an exact start id")).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Err(CloudDispatchError::RuntimeStartFailed { message: "fixture done".into() })
        }));
    });
    press(&mut rt, "composer");
    rt.paste("A live cloud turn");
    press(&mut rt, "send");
    let id = received.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(crate::send_away::phase_id(&rt.state), Some(id.as_str()));
    let clock = Clock::sent();
    clock.track(Some(&id), "codex");
    let mission = format!("mission_{}", id);
    for (at, (phase, wanted)) in [
        (CloudStartPhase::CloudMaking, "Making your cloud computer, about a minute"),
        (CloudStartPhase::CloudWaking, "Waking your cloud computer, about a minute and a half"),
        (CloudStartPhase::CloudInstalling, "Setting up Codex on your cloud computer"),
        (CloudStartPhase::CloudBringing, "Bringing this folder to your cloud computer"),
    ].into_iter().enumerate() {
        if at == 2 { clock.admitted(&mission); }
        clock.show_cloud(phase);
        assert!(rt.update_if(|s, _| crate::send_away::poll(s)), "the phase is a data change");
        settle(&mut rt);
        let drawn = row(&rt, "live-step-label");
        let sweep = format!("{wanted}…");
        assert!(drawn.text.as_deref() == Some(sweep.as_str()) || drawn.label.as_deref() == Some(sweep.as_str()),
            "drawn label {:?}, text {:?}, wanted {sweep}", drawn.label, drawn.text);
        let reads = crate::drawn_engine_presentation(&rt.state).expect("the existing presentation answer");
        assert_eq!(reads.start_label(&id), Some(wanted));
        assert_eq!(reads.start_label(&mission), (at >= 2).then_some(wanted));
    }
    release.send(()).unwrap();
}

#[test]
fn job214_d4_queue_control_persists_its_cloud_address_and_holds_unknown_send() {
    use locust_core::cloud_turn_dispatch::CloudDispatchError;
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (world, mut rt) = cloud_send_box("codex");
    let (wake, landed) = mpsc::channel();
    let (sent, received) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let (finished, admitted) = mpsc::channel();
    let wait = Duration::from_secs(30);
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        s.cloud_computer.test_admission = Some(Arc::new(move |job, origin| {
            sent.send((job.conversation, job.prompt, origin.cloud_queue, origin.cloud_after, origin.picked_files)).unwrap();
            held.lock().unwrap().recv_timeout(wait).unwrap();
            Err(CloudDispatchError::AdmissionUncertain { message: "fixture lost receipt".into() })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = finished.send(()); }));
        s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        crate::composer_wiring::begin_queue_for_test(s);
    });
    landed.recv_timeout(wait).expect("initial disk read");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
    assert!(!rt.state.queue_io.blocked(), "{:?}", words(&rt));
    rt.update(|s, _| {
        s.conversations.get_mut("codec").unwrap().turns = vec![
            ("You".into(), "A cloud turn".into()), ("Codec".into(), "Working there".into())];
        s.flight = Some(crate::Flight { teammate_id:"codec".into(), conversation_id:Some("older".into()),
            header:Some(s.teammates[0].clone()), after_tip:None, message:None });
        crate::send_away::accepted_on_screen(s, &crate::Started { conversation_id:"older".into(), mode:"ask".into(), turn:Some("cloud_turn".into()) });
        s.cloud_computer.cloud_missions.insert("cloud_turn".into());
    });
    press(&mut rt,"composer");
    rt.paste("Follow up there");
    // Picked before the cloud was chosen: the row keeps whose pick it was.
    let picked = vec!["/fixture/outside.bin".to_owned()];
    rt.update(|s, _| s.attached = picked.clone());
    settle(&mut rt);
    assert!(crate::can_queue(&rt.state));
    assert_eq!(row(&rt,"send").help.as_deref(),Some(crate::composer::QUEUE_SEND_TITLE));
    press(&mut rt,"send");
    assert!(rt.state.queue_io.writing(), "real Queue press must start an Add write: note {:?}, words {:?}", rt.state.composer_note, words(&rt));
    landed.recv_timeout(wait).expect("the Add write wakes the window");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s,tx));
    settle(&mut rt);
    let saved = crate::composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap();
    assert_eq!(saved.len(),1);
    assert_eq!(saved[0].key,"older");
    assert_eq!(saved[0].cloud_runtime.as_deref(),Some("codex"));
    assert_eq!(saved[0].cloud_after.as_deref(),Some("cloud_turn"));
    assert!(rt.find("queued").is_some());
    assert!(rt.find("queued-steer-now").is_none());
    assert!(received.try_recv().is_err());
    rt.update(|s,_| s.flight = None);
    press(&mut rt,"compare-mode-chip");
    press(&mut rt,"compare-mode-direct");
    rt.update(|s,tx| crate::composer_wiring::drain_queue_after_turn(s,tx));
    landed.recv_timeout(wait).expect("the dispatch reservation wakes the window");
    assert!(received.try_recv().is_err(), "no launch before the disk receipt is consumed");
    rt.update_if(|s,tx| crate::composer_wiring::poll_queue_io(s,tx));
    assert_eq!(received.recv_timeout(wait).unwrap(),(Some("older".into()),
        crate::composer::with_attachments("Follow up there", &picked),true,Some("cloud_turn".into()),picked));
    assert_eq!(world.sends.load(Ordering::SeqCst),0);
    release.send(()).unwrap();
    admitted.recv_timeout(wait).unwrap();
    rt.update_if(|s,tx| crate::poll_data(s,0.0,tx));
    settle(&mut rt);
    assert!(rt.find("queued").is_some());
    let saved = crate::composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap();
    assert_eq!(saved.len(),1);
    assert_eq!(saved[0].cloud_runtime.as_deref(),Some("codex"));
    assert_eq!(saved[0].cloud_after.as_deref(),Some("cloud_turn"));
    assert_eq!(saved[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    rt.update(|s,tx| crate::composer_wiring::drain_queue_after_turn(s,tx));
    assert!(received.try_recv().is_err());
    assert_eq!(world.sends.load(Ordering::SeqCst),0);
}

#[test]
// App.tsx:5715–5735,7351–7390: the message behind an unnamed cloud
// admission belongs to that start, not to an older tip in the conversation.
fn job214_d4_a_pending_cloud_conversion_has_its_own_queue_address_until_the_receipt() {
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (_world, mut rt) = cloud_send_box("codex");
    let wait = Duration::from_secs(30);
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let (called, admitted) = mpsc::channel();
    let (wake, landed) = mpsc::channel();
    let (start_wake, start_landed) = mpsc::channel();
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        s.conversations.get_mut("codec").unwrap().turns = vec![
            ("You".into(), "An earlier local message".into()), ("Codec".into(), "Earlier reply".into())];
        s.cloud_computer.test_admission = Some(Arc::new(move |job, _| {
            assert_eq!(job.conversation.as_deref(),Some("older"));
            called.send(()).unwrap();
            held.lock().unwrap().recv_timeout(wait).unwrap();
            Ok(crate::Started { conversation_id:"older".into(),mode:"ask".into(),turn:Some("first_cloud".into()) })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = start_wake.send(()); }));
        s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        crate::composer_wiring::begin_queue_for_test(s);
    });
    landed.recv_timeout(wait).unwrap();
    rt.update_if(|s,tx| crate::composer_wiring::poll_queue_io(s,tx));
    press(&mut rt,"composer");
    rt.paste("Use the cloud");
    press(&mut rt,"send");
    admitted.recv_timeout(wait).expect("cloud admission is held");
    let pending = crate::composer_wiring::queue_key_now(&rt.state).unwrap();
    assert!(pending.starts_with("pending-start:"));
    assert!(pending.ends_with(":older"));
    press(&mut rt,"composer");
    rt.paste("Follow it there");
    settle(&mut rt);
    assert_eq!(row(&rt,"send").help.as_deref(),Some(crate::composer::QUEUE_SEND_TITLE));
    press(&mut rt,"send");
    landed.recv_timeout(wait).expect("the Queue Add lands");
    rt.update_if(|s,tx| crate::composer_wiring::poll_queue_io(s,tx));
    let rows = crate::composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap();
    assert_eq!(rows[0].key,pending);
    assert!(rows[0].cloud_after.is_none());
    release.send(()).unwrap();
    start_landed.recv_timeout(wait).expect("the cloud start answers");
    rt.update_if(|s,tx| crate::poll_data(s,0.0,tx));
    landed.recv_timeout(wait).expect("the named queue address is saved");
    rt.update_if(|s,tx| crate::composer_wiring::poll_queue_io(s,tx));
    let rows = crate::composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap();
    assert_eq!(rows[0].key,"older");
    assert_eq!(rows[0].cloud_after.as_deref(),Some("first_cloud"));
}

/// A box on the cloud with its queue read from disk, in a conversation whose last turn ran on this computer.
fn cloud_box_with_queue(rows: serde_json::Value) -> (World, Box<Runtime<State>>, std::sync::mpsc::Receiver<()>) {
    let (world, rt) = cloud_send_box("codex");
    let mut rt = Box::new(rt); // a whole window by value in every caller is too much for a test thread
    let (wake, landed) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        s.cloud_computer.test_admission = Some(Arc::new(|_, _| panic!("nothing is sent to the cloud")));
        let path = crate::composer::queue_store::queue_path(s.data.as_ref().unwrap()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::json!({"schemaVersion":1,"rows":rows}).to_string()).unwrap();
        s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        crate::composer_wiring::begin_queue_for_test(s);
    });
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("initial disk read");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
    (world, rt, landed)
}

/// A saved row with no cloud turn before it could be neither sent nor handed on. The words stay in the box, and it says why.
#[test]
fn a_cloud_message_behind_a_local_turn_stays_in_the_box_and_says_why() {
    let (world, mut rt, _landed) = cloud_box_with_queue(serde_json::json!([]));
    rt.update(|s, _| {
        s.conversations.get_mut("codec").unwrap().turns = vec![
            ("You".into(), "A local turn".into()), ("Codec".into(), "Working here".into())];
        s.flight = Some(crate::Flight { teammate_id:"codec".into(), conversation_id:Some("older".into()),
            header:Some(s.teammates[0].clone()), after_tip:None, message:None });
    });
    press(&mut rt, "composer");
    rt.paste("Then do this there");
    settle(&mut rt);
    press(&mut rt, "send");
    assert!(!rt.state.queue_io.writing(), "nothing is saved that could never be sent");
    assert!(rt.state.queue_rows.is_empty());
    assert_eq!(rt.state.draft.text, "Then do this there");
    assert!(rt.state.composer_note.as_deref().is_some_and(|n| n.contains("still working")), "{:?}", rt.state.composer_note);
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

/// A send nobody can vouch for may be running on the same copy, so nothing queued follows it there.
#[test]
fn a_queued_cloud_message_waits_while_an_earlier_send_is_unconfirmed() {
    let (world, mut rt, _landed) = cloud_box_with_queue(serde_json::json!([
        {"id":"q","key":"older","text":"Follow up there","cloudRuntime":"codex","cloudAfter":"cloud_turn"}]));
    let row = rt.state.queue_rows[0].clone();
    assert!(super::queue_admission(&rt.state, &row).is_ok(), "the row could go before the unconfirmed send");
    rt.update(|s, _| {
        let key = super::composer_key(s).unwrap();
        super::send::keep_uncertain_for_test(s, key, crate::composer::BoxDraft { words:"Sent, maybe".into(), files:vec![], why:None });
    });
    assert!(super::queue_admission(&rt.state, &row).err().is_some_and(|why| why.contains("may already have been sent")));
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

/// A row whose cloud copy was never confirmed cannot be sent, so Edit has to give its words back.
#[test]
fn edit_gives_back_the_words_of_an_unconfirmed_cloud_row_and_says_to_check_where_they_go() {
    let (_world, mut rt, landed) = cloud_box_with_queue(serde_json::json!([
        {"id":"q","key":"older","text":"Follow up there","cloudRuntime":"codex"}]));
    rt.update(|s, _| { assert!(crate::composer_wiring::unqueue(s, true)); });
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("the removal lands");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
    assert_eq!(rt.state.draft.text, "Follow up there");
    assert!(rt.state.queue_rows.is_empty());
    assert!(rt.state.composer_note.as_deref().is_some_and(|n| n.contains("Check where it goes")), "{:?}", rt.state.composer_note);
}

/// A queued cloud message goes only behind the turn it was written for, in the conversation it was written in.
#[test]
fn a_queued_cloud_message_goes_only_behind_its_own_turn_and_an_unconfirmed_send_blocks_the_next_press() {
    let (world, mut rt, _landed) = cloud_box_with_queue(serde_json::json!([
        {"id":"q","key":"older","text":"Follow up there","cloudRuntime":"codex","cloudAfter":"cloud_turn"}]));
    let row = rt.state.queue_rows[0].clone();
    let queued = super::queue_admission(&rt.state, &row).unwrap().expect("a cloud row goes to the cloud");
    let refused = |row: &crate::composer::QueuedRow| super::queue_admission(&rt.state, row).err();
    let mut nowhere = row.clone();
    nowhere.cloud_after = None;
    assert_eq!(refused(&nowhere).as_deref(), Some(super::CHOICE_UNKNOWN));
    let mut elsewhere = row.clone();
    elsewhere.key = "another".into();
    assert_eq!(refused(&elsewhere).as_deref(), Some(super::CHOICE_UNKNOWN));
    let direct = super::admission(&rt.state).unwrap().expect("this conversation goes to the cloud");
    let key = super::composer_key(&rt.state).unwrap();
    let packet = || crate::composer::BoxDraft { words:"Sent, maybe".into(), files:vec![], why:None };
    rt.update(|s, _| {
        // The queue keeps its own held row, so its unconfirmed send is not also kept as one from the box.
        super::refused(s, &queued, &key, packet(), crate::engine::DOWN);
        assert!(super::uncertain_here(s).is_none());
        super::refused(s, &direct, &key, packet(), crate::engine::DOWN);
        assert_eq!(super::uncertain_here(s).map(|kept| kept.words.as_str()), Some("Sent, maybe"));
        assert!(super::admission(s).err().is_some_and(|why| why.contains("may already have been sent")), "the next press would send it twice");
    });
    assert_eq!(world.sends.load(Ordering::SeqCst), 0);
}

/// Where a reopened conversation last ran is not known yet: the send is refused, never quietly started on this computer.
#[test]
fn a_send_is_refused_while_its_conversations_place_is_unknown() {
    let (_world, rt) = window("codex", true, false, Some("last"));
    assert!(super::choice_unknown(&rt.state));
    assert_eq!(super::admission(&rt.state).err().as_deref(), Some(super::CHOICE_UNKNOWN));
}

#[test]
fn a_named_account_never_goes_to_the_cloud_computer() {
    let (_world, mut rt, _landed) = cloud_box_with_queue(serde_json::json!([]));
    assert!(super::admission(&rt.state).unwrap().is_some());
    rt.update(|s, _| s.teammates[0].account = Some("work".into()));
    assert_eq!(super::admission(&rt.state).err().as_deref(),
        Some("Not sent: Added accounts run on this computer. Choose This PC's sign-in for a cloud turn."));
}

/// The set-up question a refused send opens: the permission page when that is what is missing, over the folder it was sent for.
#[test]
fn a_send_refused_for_permission_opens_the_permission_page_for_its_own_folder() {
    use locust_core::{cloud_turn_dispatch::CloudDispatchError, cloud_turns::CloudSetup};
    let (world, mut rt, _landed) = cloud_box_with_queue(serde_json::json!([]));
    let cloud = super::admission(&rt.state).unwrap().unwrap();
    let said = cloud.report(CloudDispatchError::CloudSetupNeeded {
        message: "GitHub needs your permission.".into(),
        setup: CloudSetup { repo: "example/fixture".into(), branch: None, permission: true },
    });
    rt.update(|s, _| {
        s.cloud_computer.check_path = None;
        super::refused(s, &cloud, "older", crate::composer::BoxDraft { words: "Try".into(), files: vec![], why: None }, &said);
        assert_eq!(s.cloud_computer.setup.as_ref().map(|d| d.phase), Some(crate::cloud_setup::Phase::Permission));
        assert_eq!(s.cloud_computer.check_path, Some(world.root.join("folder")));
    });
}

/// The person has gone to another conversation by the time a cloud send is named. The new conversation stays on the cloud,
/// and the message queued behind it is addressed to that very turn.
#[test]
fn a_cloud_send_named_off_screen_keeps_its_place_and_its_queued_message() {
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (_world, mut rt, landed) = cloud_box_with_queue(serde_json::json!([]));
    let wait = Duration::from_secs(30);
    let cloud = super::admission(&rt.state).unwrap().unwrap();
    rt.update(|s, _| {
        super::admitted(s, "new-draft", &cloud, "named", Some("turn"));
        assert!(s.cloud_computer.choices.get("named") == Some(&Some(super::ChatChoice::Computer)));
    });
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let (called, admitted) = mpsc::channel();
    let (start_wake, start_landed) = mpsc::channel();
    rt.update(|s, _| {
        s.conversations.get_mut("codec").unwrap().turns = vec![
            ("You".into(), "An earlier local message".into()), ("Codec".into(), "Earlier reply".into())];
        s.cloud_computer.test_admission = Some(Arc::new(move |_, _| {
            called.send(()).unwrap();
            held.lock().unwrap().recv_timeout(wait).unwrap();
            Ok(crate::Started { conversation_id: "older".into(), mode: "ask".into(), turn: Some("first_cloud".into()) })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = start_wake.send(()); }));
    });
    press(&mut rt, "composer");
    rt.paste("Use the cloud");
    press(&mut rt, "send");
    admitted.recv_timeout(wait).expect("cloud admission is held");
    press(&mut rt, "composer");
    rt.paste("Follow it there");
    press(&mut rt, "send");
    landed.recv_timeout(wait).expect("the Queue Add lands");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
    press(&mut rt, "teammate-scout");
    assert_eq!(rt.state.detached_sends.len(), 1);
    release.send(()).unwrap();
    start_landed.recv_timeout(wait).expect("the cloud start answers");
    rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
    landed.recv_timeout(wait).expect("the named queue address is saved");
    rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
    let rows = crate::composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap();
    assert_eq!(rows[0].key, "older");
    assert_eq!(rows[0].cloud_after.as_deref(), Some("first_cloud"));
}

// Job 215 A: the actual press's receipt is the only automatic exit from an
// unconfirmed send. The fake engine never contacts a provider.
struct LostCloudStart {
    world: World,
    rt: Box<Runtime<State>>,
    marker: String,
    release: std::sync::mpsc::Sender<()>,
    landed: std::sync::mpsc::Receiver<()>,
    calls: Arc<AtomicUsize>,
}

fn held_cloud_start() -> LostCloudStart { held_cloud_start_in(false) }

fn held_cloud_start_in(fresh: bool) -> LostCloudStart {
    use locust_core::cloud_turn_dispatch::CloudDispatchError;
    use std::{sync::{mpsc, Mutex}, time::Duration};
    let (world, mut rt, _) = cloud_box_with_queue(serde_json::json!([]));
    if fresh {
        rt.update(|s, _| {
            s.conversations.get_mut("codec").unwrap().conversation_id = None;
            s.ledger = None;
            let key = super::composer_key(s).unwrap();
            assert!(key.starts_with("pending:"));
            s.cloud_computer.choices.insert(key, Some(super::ChatChoice::Computer));
            crate::composer_wiring::sync_draft_key(s);
        });
    }
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let (sent, received) = mpsc::channel();
    let (wake, landed) = mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    rt.update(|s, _| {
        s.cloud_computer.test_admission = Some(Arc::new(move |_, origin| {
            counted.fetch_add(1, Ordering::SeqCst);
            sent.send(origin.window_send_id.expect("the real Send marks itself")).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Err(CloudDispatchError::AdmissionUncertain { message: "fixture lost answer".into() })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    });
    press(&mut rt, "composer");
    rt.paste("Original words");
    rt.update(|s, _| s.attached = vec![".locust/attachments/original.txt".into()]);
    press(&mut rt, "send");
    let marker = received.recv_timeout(Duration::from_secs(30)).expect("the real Send reached the fake engine");
    LostCloudStart { world, rt, marker, release, landed, calls }
}

fn lose_cloud_answer(f: &mut LostCloudStart) {
    use std::time::{Duration, Instant};
    f.release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        f.rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
        if f.rt.state.send_origin.is_none() && f.rt.state.detached_sends.is_empty() { break; }
        assert!(Instant::now() < deadline, "the held start's answer did not land");
        let _ = f.landed.recv_timeout(Duration::from_millis(50));
    }
    settle(&mut f.rt);
}

fn read_cloud_receipt(rt: &mut Runtime<State>, marker: &str, mission: &str) {
    use std::time::{Duration, Instant};
    // Land a real recent-list job; this is the same data wake that an
    // independent ledger read raises, not a second cloud poller.
    let (wake, landed) = std::sync::mpsc::channel();
    let marker = marker.to_owned();
    let expected = marker.clone();
    let mission = mission.to_owned();
    let target = mission.clone();
    rt.update(|s, _| {
        s.recents.cancel();
        s.recents.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        s.recents.request((), move |()| Ok(crate::RecentBatch {
            rows: vec![],
            summaries: std::collections::HashMap::from([(mission.clone(), locust_core::ledger::Summary {
                mission_id: mission, window_send_id: Some(marker), runtime: "codex".into(),
                title: "Original words".into(), ..Default::default()
            })]),
            workroom_messages: Default::default(), mission_owners: Default::default(),
            relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
            local: true, total: None, damage: Default::default(),
        }));
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
        if rt.state.ledger_summaries.get(&target).and_then(|s| s.window_send_id.as_deref()) == Some(expected.as_str()) { break; }
        assert!(Instant::now() < deadline, "the ledger list did not land");
        let _ = landed.recv_timeout(Duration::from_millis(50));
    }
    settle(rt);
}

#[test]
fn job215_a_only_the_exact_ledger_marker_clears_the_held_send_even_if_the_turn_has_a_new_name() {
    let mut f = held_cloud_start();
    lose_cloud_answer(&mut f);
    assert!(f.rt.find("cloud-send-uncertain").is_some());
    assert!(f.rt.state.draft.text.is_empty());
    read_cloud_receipt(&mut f.rt, "another_window_press", "other");
    assert!(f.rt.find("cloud-send-uncertain").is_some(), "the same words and a different marker prove nothing");
    read_cloud_receipt(&mut f.rt, &f.marker, "newly_named_turn");
    assert!(f.rt.find("cloud-send-uncertain").is_none(), "the exact marker was read");
    assert!(words(&f.rt).iter().all(|word| !word.contains("Send not confirmed.")), "the proven start is no longer an uncertain status");
    assert!(f.rt.state.draft.text.is_empty(), "admission does not put sent words back in the box");
    assert!(f.rt.state.attached.is_empty());
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.world.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn job215_a_putting_the_uncertain_packet_back_preserves_new_words_and_files_and_never_sends_it() {
    let mut f = held_cloud_start();
    lose_cloud_answer(&mut f);
    for _ in 0..3 { poll_cloud(&mut f.rt); }
    assert!(f.rt.find("cloud-send-uncertain").is_some(), "elapsed time is not admission");
    press(&mut f.rt, "composer");
    f.rt.paste("Newer words");
    f.rt.update(|s, _| s.attached = vec![".locust/attachments/original.txt".into(), ".locust/attachments/new.txt".into()]);
    press(&mut f.rt, "cloud-send-restore");
    assert!(f.rt.find("cloud-send-uncertain").is_none());
    assert_eq!(f.rt.state.draft.text, "Original words\n\nNewer words");
    assert_eq!(f.rt.state.attached, [".locust/attachments/original.txt", ".locust/attachments/new.txt"]);
    assert!(words(&f.rt).iter().any(|text| text.contains("may already have been sent")));
    assert!(words(&f.rt).iter().all(|word| !word.contains("Send not confirmed.")), "only the explicit handback warning remains");
    // The actual keyboard is back on the composer, not on the removed button.
    f.rt.paste(" plus");
    settle(&mut f.rt); // Rune dispatches the queued paste on its next frame.
    assert!(f.rt.state.draft.text.contains(" plus"));
    assert!(super::admission(&f.rt.state).unwrap().is_some(), "a new press is allowed");
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.world.sends.load(Ordering::SeqCst), 0);
    let (sent, received) = std::sync::mpsc::channel();
    let counted = f.calls.clone();
    f.rt.update(|s, _| s.cloud_computer.test_admission = Some(Arc::new(move |job, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        sent.send(job.prompt).unwrap();
        Err(locust_core::cloud_turn_dispatch::CloudDispatchError::RuntimeStartFailed { message: "test refusal".into() })
    })));
    press(&mut f.rt, "send");
    let prompt = received.recv_timeout(std::time::Duration::from_secs(30)).expect("a person's own second press can send");
    assert!(prompt.contains("Original words") && prompt.contains("Newer words"));
    assert!(prompt.contains(".locust/attachments/original.txt") && prompt.contains(".locust/attachments/new.txt"));
    assert_eq!(f.calls.load(Ordering::SeqCst), 2);
    assert_eq!(f.world.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn job215_a_a_receipt_read_before_the_lost_answer_clears_only_its_own_send_after_leaving_the_box() {
    let mut f = held_cloud_start();
    press(&mut f.rt, "teammate-scout");
    press(&mut f.rt, "composer");
    f.rt.paste("Different box");
    read_cloud_receipt(&mut f.rt, &f.marker, "named_while_away");
    // A later list no longer contains this turn. Its receipt was already
    // read; the pending admission must not forget it with the list.
    read_cloud_receipt(&mut f.rt, "another_press", "another_recent_turn");
    lose_cloud_answer(&mut f);
    assert_eq!(f.rt.state.draft.text, "Different box");
    assert!(f.rt.find("cloud-send-uncertain").is_none());
    press(&mut f.rt, "teammate-codec");
    assert!(f.rt.find("cloud-send-uncertain").is_none(), "the previously read exact marker proved it went");
    assert!(f.rt.state.draft.text.is_empty());
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn job215_a_the_unconfirmed_send_and_restore_control_stay_with_their_own_box_and_switch() {
    let mut f = held_cloud_start();
    press(&mut f.rt, "teammate-scout");
    press(&mut f.rt, "composer");
    f.rt.paste("Other box");
    lose_cloud_answer(&mut f);
    assert_eq!(f.rt.state.draft.text, "Other box");
    assert!(f.rt.find("cloud-send-restore").is_none());
    press(&mut f.rt, "teammate-codec");
    assert!(f.rt.find("cloud-send-restore").is_some());
    f.rt.update(|s, _| s.cloud_computer.switch = false);
    settle(&mut f.rt);
    assert!(f.rt.find("cloud-send-uncertain").is_none());
    assert!(f.rt.find("cloud-send-restore").is_none());
    f.rt.update(|s, _| s.cloud_computer.switch = true);
    settle(&mut f.rt);
    press(&mut f.rt, "cloud-send-restore");
    assert_eq!(f.rt.state.draft.text, "Original words");
    assert_eq!(f.rt.state.attached, [".locust/attachments/original.txt"]);
    press(&mut f.rt, "teammate-scout");
    assert_eq!(f.rt.state.draft.text, "Other box");
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn job215_a_a_full_existing_ledger_read_proves_a_non_tip_turn_without_a_recent_summary() {
    use std::time::{Duration, Instant};
    let mut f = held_cloud_start();
    lose_cloud_answer(&mut f);
    assert!(f.rt.find("cloud-send-restore").is_some());
    let dir = f.world.root.join("ledger");
    std::fs::create_dir_all(&dir).unwrap();
    for (id, parent, marker, at) in [
        ("older", None, "previous_press", "2026-01-01T00:00:00Z"),
        ("received", Some("older"), f.marker.as_str(), "2026-01-01T00:01:00Z"),
        ("newest", Some("received"), "newer_press", "2026-01-01T00:02:00Z"),
    ] {
        let mut record = serde_json::json!({"schemaVersion":27,"recordType":"mission.created",
            "metadata":{"missionId":id,"runtime":"codex","model":"sample","prompt":"A turn","createdAt":at,"windowSendId":marker}});
        if let Some(parent) = parent { record["metadata"]["continuesFrom"] = serde_json::json!({"missionId":parent}); }
        let end = serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":at,"type":"run.completed","payload":{}}});
        std::fs::write(dir.join(format!("{id}.jsonl")), format!("{record}\n{end}\n")).unwrap();
    }
    let (wake, landed) = std::sync::mpsc::channel();
    f.rt.update(|s, _| {
        s.recents.cancel();
        s.ledger_summaries.clear();
        s.ledger_job.cancel();
        s.ledger_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        s.ledger = Some(LedgerPane {
            header: s.teammates[0].clone(), conversation: Conversation { conversation_id: Some("older".into()), turns: vec![] },
            items: vec![], snapshot: locust_core::ledger::Snapshot::default(),
            dir: dir.clone(), worker: Some(locust_core::ledger::Session::new(dir, "older".into())),
            cold_tip: None, due: 0.0, loading: true, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        f.rt.update_if(|s, tx| crate::ledger_tick(s, 0.0, tx));
        if f.rt.state.ledger.as_ref().is_some_and(|pane| pane.snapshot.tip == "newest") { break; }
        assert!(Instant::now() < deadline, "the full ledger did not land");
        let _ = landed.recv_timeout(Duration::from_millis(50));
    }
    settle(&mut f.rt);
    assert!(f.rt.find("cloud-send-restore").is_none(), "the marker of a non-tip turn was read");
    assert!(f.rt.state.draft.text.is_empty());
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_conversation_left_open_behind_this_one_proves_a_cloud_send_too() {
    let mut f = held_cloud_start();
    let dir = f.world.root.join("ledger");
    std::fs::create_dir_all(&dir).unwrap();
    let at = "2026-01-01T00:00:00Z";
    let record = serde_json::json!({"schemaVersion":27,"recordType":"mission.created",
        "metadata":{"missionId":"behind","runtime":"codex","model":"sample","prompt":"A turn","createdAt":at,"windowSendId":f.marker}});
    let end = serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":at,"type":"run.completed","payload":{}}});
    std::fs::write(dir.join("behind.jsonl"), format!("{record}\n{end}\n")).unwrap();
    let mut worker = locust_core::ledger::Session::new(dir.clone(), "behind".into());
    worker.poll().unwrap();
    f.rt.update(|s, _| {
        s.ledger_summaries.clear();
        s.parked_ledgers.push(LedgerPane {
            header: s.teammates[0].clone(), conversation: Conversation { conversation_id: Some("behind".into()), turns: vec![] },
            items: vec![], snapshot: locust_core::ledger::Snapshot::default(), dir, worker: Some(worker),
            cold_tip: None, due: f64::MAX, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
    });
    lose_cloud_answer(&mut f);
    assert!(f.rt.find("cloud-send-uncertain").is_none(), "its record was already read behind the open one");
    assert!(f.rt.state.draft.text.is_empty());
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn proof_of_one_send_keeps_the_warning_for_another_from_the_same_box() {
    let mut f = held_cloud_start();
    let key = super::composer_key(&f.rt.state).unwrap();
    lose_cloud_answer(&mut f);
    f.rt.update(|s, _| super::send::keep_uncertain_for_test(s, key,
        crate::composer::BoxDraft { words: "Second packet".into(), files: vec![], why: None }));
    let warned = |rt: &Runtime<State>| words(rt).iter().any(|word| word.contains("Send not confirmed."));
    assert!(warned(&f.rt), "the box says its send was not confirmed");
    let marker = f.marker.clone();
    read_cloud_receipt(&mut f.rt, &marker, "proved");
    assert!(warned(&f.rt), "the second one is still unconfirmed");
    assert!(f.rt.find("cloud-send-restore").is_some());
    // The one still offered is the second, never the one the record proved sent.
    press(&mut f.rt, "cloud-send-restore");
    assert_eq!(f.rt.state.draft.text, "Second packet");
    assert!(f.rt.find("cloud-send-restore").is_none(), "nothing else is held for this box");
}

#[test]
fn job215_a_two_uncertain_packets_for_one_box_are_restored_once_each_and_a_stale_action_cannot_restore_the_second() {
    let (_world, mut rt, _) = cloud_box_with_queue(serde_json::json!([]));
    let key = super::composer_key(&rt.state).unwrap();
    rt.update(|s, _| {
        super::send::keep_uncertain_for_test(s, key.clone(), crate::composer::BoxDraft { words:"First packet".into(), files:vec![], why:None });
        super::send::keep_uncertain_for_test(s, key, crate::composer::BoxDraft { words:"Second packet".into(), files:vec![], why:None });
    });
    settle(&mut rt);
    let first = super::restore_handle(&rt.state).unwrap();
    press(&mut rt, "cloud-send-restore");
    assert_eq!(rt.state.draft.text, "First packet");
    assert!(rt.find("cloud-send-restore").is_some(), "the second packet was not overwritten");
    // A stale press callback carrying the first card's exact identity cannot
    // consume the new card that occupies the same control's place.
    rt.update(|s, tx| super::restore_uncertain_here(s, tx, first));
    assert_eq!(rt.state.draft.text, "First packet");
    assert!(rt.find("cloud-send-restore").is_some());
    press(&mut rt, "cloud-send-restore");
    assert_eq!(rt.state.draft.text, "Second packet\n\nFirst packet");
    assert!(rt.find("cloud-send-restore").is_none());
}

#[test]
fn job215_a_restoring_an_unknown_send_does_not_release_the_queue_that_waited_for_its_receipt() {
    use std::time::{Duration, Instant};
    let mut f = held_cloud_start();
    let (wake, landed) = std::sync::mpsc::channel();
    f.rt.update(|s, _| s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); })));
    press(&mut f.rt, "composer");
    f.rt.paste("Queued behind that send");
    press(&mut f.rt, "send");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        f.rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
        if f.rt.state.queue_rows.iter().any(|row| row.text == "Queued behind that send") { break; }
        assert!(Instant::now() < deadline, "the real Queue press did not save");
        let _ = landed.recv_timeout(Duration::from_millis(50));
    }
    lose_cloud_answer(&mut f);
    press(&mut f.rt, "cloud-send-restore");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        f.rt.update_if(|s, tx| crate::composer_wiring::poll_queue_io(s, tx));
        if !f.rt.state.queue_io.writing() && f.rt.state.queue_rows.iter().any(|row|
            row.text == "Queued behind that send" && row.restored) { break; }
        assert!(Instant::now() < deadline, "the queue handback was not held");
        let _ = landed.recv_timeout(Duration::from_millis(50));
    }
    f.rt.update(|s, tx| crate::composer_wiring::drain_queue_after_turn(s, tx));
    assert_eq!(f.rt.state.draft.text, "Original words");
    assert!(f.rt.state.queue_rows.iter().any(|row| row.text == "Queued behind that send" && row.restored && row.cloud_after.is_none()));
    assert_eq!(f.calls.load(Ordering::SeqCst), 1, "restoring does not release the queue or resend");
    assert_eq!(f.world.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn job215_a_an_older_uncertain_packet_cannot_be_put_in_a_different_unnamed_row_while_it_starts() {
    let mut f = held_cloud_start_in(true);
    assert!(crate::send_away::on_starting_row(&f.rt.state));
    let key = super::composer_key(&f.rt.state).unwrap();
    // The earlier detached first send's uncertain answer arrives while this
    // other first send is being prepared from the same teammate's new slot.
    f.rt.update(|s, _| super::send::keep_uncertain_for_test(s, key,
        crate::composer::BoxDraft { words:"First unnamed packet".into(), files:vec![], why:None }));
    settle(&mut f.rt);
    assert!(f.rt.find("cloud-send-uncertain").is_some());
    assert!(f.rt.find("cloud-send-restore").is_none(), "a different provisional row must not absorb the earlier packet");
    lose_cloud_answer(&mut f);
    press(&mut f.rt, "cloud-send-restore");
    assert_eq!(f.rt.state.draft.text, "First unnamed packet");
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
}

/// Cloud with a Codex model is a send like any other. From a conversation that works here, even one at work, the task
/// starts its own; in one that is in Codex Cloud it goes on there. Refused, the words and the choice come back.
#[test]
fn a_codex_cloud_task_opens_as_a_conversation() {
    use std::time::{Duration, Instant};
    for (in_the_cloud, goes_to) in [(false, None), (true, Some("older".to_owned()))] {
        let (_world, mut rt) = window("codex", false, false, Some("tip"));
        let sent = Arc::new(std::sync::Mutex::new(Vec::<(Option<String>, String)>::new()));
        let heard = sent.clone();
        rt.update(|s, tx| {
            s.engine = Some(crate::Kind::Native);
            let pane = s.ledger.as_mut().unwrap();
            pane.snapshot.turn_metas[0].codex_cloud = in_the_cloud;
            pane.snapshot.running = !in_the_cloud;
            // As the window has it while a turn on screen works.
            s.flight = (!in_the_cloud).then(|| crate::Flight {
                teammate_id: "codec".into(), conversation_id: Some("older".into()), header: None, after_tip: None, message: None,
            });
            s.test_send = Some(Arc::new(move |conversation, words| {
                heard.lock().unwrap().push((conversation, words));
                Err("Not now".to_owned())
            }));
            s.cloud.codex.on = true;
            s.draft.replace_text("Look at it");
            crate::submit_composer(s, tx, false);
        });
        let end = Instant::now() + Duration::from_secs(20);
        while sent.lock().unwrap().is_empty() || rt.state.sending.is_pending() || rt.state.draft.text.is_empty() {
            assert!(Instant::now() < end, "sent {:?}, note {:?}", sent.lock().unwrap(), rt.state.composer_note);
            rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
            rt.frame(0.02);
        }
        assert_eq!(*sent.lock().unwrap(), [(goes_to, "Look at it".to_owned())], "in the cloud already: {in_the_cloud}");
        assert_eq!(rt.state.draft.text, "Look at it");
        assert!(rt.state.cloud.codex.on, "the next press is still for the cloud");
    }
}

/// An edit left open with Cloud on: the new cloud chat is no edit, so the files of the conversation it leaves are not put
/// back to how they were before that message.
#[test]
fn a_new_cloud_chat_is_no_edit_of_the_conversation_on_screen() {
    for on in [true, false] {
        let (_world, mut rt) = window("codex", false, false, Some("tip"));
        rt.update(|s, tx| {
            s.engine = Some(crate::Kind::Native);
            crate::composer_wiring::sync_draft_key(s);
            s.edit.editing = Some(crate::edit_message::Editing {
                conversation: "older".into(), tip: "tip".into(), turn: "tip".into(), before: None, set_aside: vec!["tip".into()],
                folder: None, offer: None, put_back: true, key: crate::composer_wiring::conversation_draft_key(s), kept: ("A draft of my own".into(), Vec::new()),
            });
            s.cloud.codex.on = on;
            s.draft.replace_text("Look at it");
            assert_eq!(crate::cloud_tasks::starts_its_own_chat(s), on);
            assert_eq!(crate::edit_message::for_send(s).is_some(), !on, "Cloud on: {on}");
            crate::submit_composer(s, tx, false);
            assert!(s.flight.is_some(), "{:?}", s.composer_note);
            assert_eq!(s.edit.editing.is_some(), !on, "the edit is let go with the conversation it was in");
            assert_eq!(s.draft_return_note, None, "its words went, so none are said to be waiting");
            // What was being written there before the edit is not sent along, and waits in its own box.
            assert_eq!(s.flight.as_ref().unwrap().message.as_deref(), Some("Look at it"));
            if on {
                let left = crate::composer::draft_key(Some("older"), "codec");
                assert_eq!(s.drafts.current().as_deref(), Some(left.as_str()));
                crate::composer_wiring::sync_draft_key(s);
                assert_eq!((s.drafts.get(&left), s.draft.text.as_str()), (Some("A draft of my own"), ""));
            }
        });
    }
}

/// Cloud is picked for the box it was picked in. Another conversation of the same teammate once took it along, and a
/// follow-up meant for this computer went off as a new cloud task.
#[test]
fn cloud_picked_in_one_conversation_is_not_on_in_the_next() {
    let (_world, mut rt) = window("codex", false, false, Some("tip"));
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        crate::cloud_tasks::choose(s, true);
        crate::cloud_tasks::poll(s, 0.0);
        assert!(s.cloud.codex.on, "it stays on where it was picked");
        s.conversations.get_mut("codec").unwrap().conversation_id = Some("another".into());
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("another".into());
        crate::cloud_tasks::poll(s, 0.0);
        assert!(!s.cloud.codex.on);
    });
}

/// In Codex Cloud no mode of Locust's reaches the task: the chip says where the chat works, and no road picks a mode.
#[test]
fn a_chat_in_codex_cloud_says_so_and_offers_no_mode() {
    let chip = |rt: &Runtime<State>| row(rt, "mode-chip").label.unwrap();
    let (_world, mut rt) = window("codex", false, false, Some("tip"));
    rt.update(|s, _| s.engine = Some(crate::Kind::Native));
    settle(&mut rt);
    let here = chip(&rt);
    assert_ne!(here, "Mode: Codex Cloud");
    // Cloud picked for a new task, and then a conversation that works there already.
    for in_the_cloud in [false, true] {
        rt.update(|s, _| {
            s.cloud.codex.on = !in_the_cloud;
            s.ledger.as_mut().unwrap().snapshot.turn_metas[0].codex_cloud = in_the_cloud;
        });
        settle(&mut rt);
        assert_eq!(chip(&rt), "Mode: Codex Cloud");
        assert!(!row(&rt, "mode-chip").focusable);
        press(&mut rt, "mode-chip");
        assert!(!rt.state.mode_menu, "nothing to pick");
        let before = rt.state.composer_mode.clone();
        rt.update(|s, _| crate::composer_wiring::cycle_mode(s));
        assert_eq!(rt.state.composer_mode, before, "Shift+Tab changes no mode there");
        let plan = crate::composer::SlashCommand { name: "plan".into(), detail: String::new(),
            action: crate::composer::SlashAction::Mode("plan"), group: None, hint: None, weighted: false };
        rt.update(|s, _| crate::composer_wiring::run_slash_command(s, &plan));
        assert_eq!(rt.state.composer_mode, before);
        assert_eq!(rt.state.composer_note.as_deref(), Some(crate::cloud_tasks::NO_MODE_HERE));
    }
    // The conversation is left behind on Home: what is sent from there is a task of its own.
    rt.update(|s, _| s.cloud.codex.on = true);
    assert!(!crate::cloud_tasks::starts_its_own_chat(&rt.state));
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    assert!(crate::cloud_tasks::starts_its_own_chat(&rt.state), "never sent on in the conversation behind Home");
    rt.update(|s, _| { crate::pages::show(s, crate::pages::Page::Conversation); s.cloud.codex.on = false; });
    // A conversation that works here has its mode back.
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas[0].codex_cloud = false);
    settle(&mut rt);
    assert_eq!(chip(&rt), here);
}

/// Home has a model of its own. A conversation left behind it, or a teammate picked last, once decided for it: with a Codex
/// model on the chip, Cloud said "pick one of their models first".
#[test]
fn cloud_on_home_follows_the_model_on_homes_own_chip() {
    for (beside, picked) in [("claude", "codex"), ("codex", "claude"), ("opencode", "codex")] {
        let (_world, mut rt) = window(beside, false, false, Some("tip"));
        rt.update(|s, _| {
            s.engine = Some(crate::Kind::Native);
            // A conversation nobody in the team owns leaves nobody picked.
            s.selected = usize::MAX;
            crate::pages::show(s, crate::pages::Page::Home);
            let id = crate::composer_target(s).unwrap().teammate.id.clone();
            crate::pick_composer_model(s, &id, crate::TurnPick { runtime: Some(picked.into()), model: "synthetic".into(), effort: None, account: None });
        });
        assert_eq!(crate::cloud_tasks::codex_picked(&rt.state), picked == "codex", "{beside} behind, {picked} picked");
        assert_eq!(crate::claude_cloud_panel::claude_picked(&rt.state), picked == "claude", "{beside} behind, {picked} picked");
        if picked != "codex" { continue; }
        rt.update(|s, _| s.compare.mode_menu = true);
        settle(&mut rt);
        press(&mut rt, "compare-mode-cloud");
        assert!(rt.state.cloud.codex.on, "{beside} behind");
        assert_eq!(rt.state.composer_note, None);
        rt.update(|s, _| { crate::cloud_tasks::poll(s, 0.0); });
        assert!(rt.state.cloud.codex.on, "it stays on for what is sent next");
        assert!(!rt.state.cloud.open, "a task that is a chat is followed in the chat, with no list opened beside it");
    }
}

/// Codex Cloud keeps a chat's model: another Codex model picked there says why not, and the chip never names it. Another
/// agent can be picked, which hands the chat to this computer.
#[test]
fn a_chat_in_codex_cloud_keeps_its_model() {
    let (_world, mut rt) = window("codex", false, false, Some("tip"));
    let on_the_chip = |rt: &Runtime<State>| {
        let target = crate::composer_target(&rt.state).unwrap();
        let (runtime, model, ..) = crate::thread_view::route_on_the_chip(&rt.state, &target);
        (runtime, model)
    };
    let route = |runtime: &str, model: &str| (runtime.to_owned(), model.to_owned());
    let pick = |rt: &mut Runtime<State>, runtime: &str, model: &str| {
        let pick = crate::TurnPick { runtime: Some(runtime.into()), model: model.into(), effort: None, account: None };
        rt.update(|s, _| {
            s.composer_note = None;
            let id = crate::composer_target(s).unwrap().teammate.id.clone();
            crate::pick_composer_model(s, &id, pick);
        });
    };
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        let meta = &mut s.ledger.as_mut().unwrap().snapshot.turn_metas[0];
        (meta.codex_cloud, meta.model) = (true, "began-with".into());
    });
    pick(&mut rt, "codex", "another");
    assert_eq!(on_the_chip(&rt), route("codex", "began-with"));
    assert_eq!(rt.state.composer_note.as_deref(), Some(crate::cloud_tasks::NO_MODEL_HERE));
    pick(&mut rt, "claude", "elsewhere");
    assert_eq!(on_the_chip(&rt), route("claude", "elsewhere"), "a hand-off to this computer");
    assert_eq!(rt.state.composer_note, None);
    assert!(!crate::cloud_tasks::in_codex_cloud(&rt.state));
    pick(&mut rt, "codex", "began-with");
    assert_eq!(on_the_chip(&rt), route("codex", "began-with"), "and back");
    assert_eq!(rt.state.composer_note, None);
    // One picked in another conversation of the same teammate is not this chat's.
    rt.update(|s, _| {
        let id = s.teammates[0].id.clone();
        s.picks.insert(id, crate::TurnPick { runtime: Some("codex".into()), model: "another".into(), effort: None, account: None });
    });
    assert_eq!(on_the_chip(&rt), route("codex", "began-with"));
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas[0].codex_cloud = false);
    assert_eq!(on_the_chip(&rt), route("codex", "another"));
}

/// A model picked in another conversation of the same teammate waits for that one: a follow-up in a cloud chat, which
/// keeps its own, once used the pick up. A conversation that works here takes it.
#[test]
fn a_follow_up_in_a_cloud_chat_leaves_a_pick_made_elsewhere_for_its_own_conversation() {
    for in_the_cloud in [true, false] {
        let (_world, mut rt) = window("codex", false, false, Some("tip"));
        rt.update(|s, tx| {
            s.engine = Some(crate::Kind::Native);
            crate::composer_wiring::sync_draft_key(s);
            let id = s.teammates[0].id.clone();
            s.ledger.as_mut().unwrap().snapshot.turn_metas[0].codex_cloud = in_the_cloud;
            s.picks.insert(id.clone(), crate::TurnPick { runtime: Some("codex".into()), model: "another".into(), effort: None, account: None });
            s.draft.replace_text("And then?");
            crate::submit_composer(s, tx, false);
            assert!(s.flight.is_some(), "{:?}", s.composer_note);
            assert_eq!(s.picks.contains_key(&id), in_the_cloud, "in the cloud: {in_the_cloud}");
        });
    }
}

/// The engine notes a chat's task on its own: the sidebar's Cloud tasks once showed it only after a restart.
#[test]
fn the_sidebar_counts_a_cloud_chats_task_while_it_works() {
    let (_world, mut rt) = window("codex", false, false, Some("tip"));
    // The answer of a read has landed: only that writes this count. It can land in the very poll that asked for it.
    let read = |rt: &mut Runtime<State>| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        rt.state.cloud.panel.codex_tasks = usize::MAX;
        rt.update(|s, _| assert!(crate::cloud_tasks::poll(s, 0.0), "the tasks are read"));
        while rt.state.cloud.panel.codex_tasks == usize::MAX {
            crate::cloud_tasks::poll(&mut rt.state, 0.0);
            assert!(std::time::Instant::now() < end, "the read did not land");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        crate::cloud_tasks::sidebar_count(&rt.state)
    };
    rt.update(|s, _| {
        s.engine = Some(crate::Kind::Native);
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.turn_metas[0].codex_cloud = true;
        pane.snapshot.running = true;
    });
    assert_eq!(read(&mut rt), 0);
    let folder = rt.state.teammates[0].folder.clone().unwrap();
    let store = rt.state.data.clone().unwrap();
    std::fs::write(locust_core::cloud_task_service::store_path_of(&store), serde_json::json!([{
        "taskId": "6b000000-0000-83e9-b000-000000000001", "url": "", "runtime": "codex", "repo": "example/demo", "branch": "main",
        "prompt": "Look at it", "folder": folder, "createdAt": "2026-12-30T00:00:00.000Z", "status": {"state": "pending"},
    }]).to_string()).unwrap();
    rt.update(|s, _| s.ledger.as_mut().unwrap().items.push(locust_core::ledger::Item::User("Look at it".into())));
    assert_eq!(read(&mut rt), 1, "once the chat had news");
}

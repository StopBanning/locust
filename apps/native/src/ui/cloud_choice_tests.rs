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

fn window(runtime: &str, enabled: bool, managed: bool, latest: Option<&str>) -> (World, Runtime<State>) {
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
    let mut rt = Runtime::new(s, crate::view, (1215.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    poll_cloud(&mut rt);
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

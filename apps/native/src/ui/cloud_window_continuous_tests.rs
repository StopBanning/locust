//! The mounted window's real Send, Cloud card and Settings road. The engine
//! runs its ordinary admission and actual owner, with only provider I/O faked.
//! Each case executes in a fresh child: the global engine owner lives exactly
//! as long as that child's window. No test hook or environment leaks to peers.
use super::*;
use locust_core::{
    cloud_service::window_fixture::{self, Fixture},
    native,
    store::Store,
};
use rune::{Env, Runtime};
use serde_json::Value;
use std::{fs, sync::atomic::Ordering, time::{Duration, Instant}};

pub(super) struct World {
    pub(super) rt: Box<Runtime<State>>,
    pub(super) store: Store,
    pub(super) folder: PathBuf,
    pub(super) fixture: Arc<Fixture>,
    pub(super) wakes: Arc<std::sync::atomic::AtomicUsize>,
    _engine: native::hooks::Guard,
    _free_routes: locust_core::model_lists::HeldForTest,
    _root: Root,
}
struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[inline(never)]
pub(super) fn world(agent: &str, signed_in: bool) -> World {
    let root = std::env::temp_dir().join(format!("locust-cloud-continuous-{}", std::process::id()));
    fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    fs::create_dir_all(root.join("folder")).unwrap();
    let root = root.canonicalize().unwrap();
    let folder = root.join("folder");
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId":"codec","name":"Codec","role":"Custom","folder":folder,
            "route":{"runtime":agent,"model":"synthetic-model","mode":"ask"}}],
        "missionOwners": {}, "settings": {}
    })).unwrap();
    locust_core::org_policy::use_policy(None); // isolated child, never the machine policy
    let engine = native::hooks::install(store.clone(), Some(("/bin/false".into(), vec![])));
    let free_routes = locust_core::model_lists::hold_free_routes_for_test(false);
    let fixture = window_fixture::install(&store, &folder, signed_in);
    let mut s = State::default();
    crate::scenes::empty_scene(&mut s);
    s.teammates.truncate(1);
    s.teammates[0].runtime = Some(agent.into());
    s.teammates[0].model = Some("synthetic-model".into());
    s.teammates[0].folder = Some(folder.to_string_lossy().into_owned());
    s.home.folder_path = Some(folder.to_string_lossy().into_owned());
    crate::scenes::seed_picture_agents(&mut s);
    s.settings_panel.agents.as_mut().unwrap()[0].version = Some("0.40.0".into());
    s.browser.initialized = true;
    s.demo = false;
    s.nothing_installed = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.engine = Some(crate::Kind::Native);
    s.data = Some(store.clone());
    s.recent.clear();
    s.reduced_motion.set(true);
    let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = wakes.clone();
    let wake: rune::Waker = Arc::new(move || { counter.fetch_add(1, Ordering::SeqCst); });
    setup_with(&mut s, wake.clone(), Some(std::ffi::OsStr::new("1")));
    // Only these jobs use this fixture's wake; no other owner or discovery
    // routine is started. The full polling road remains the real window's.
    s.sending.set_waker(wake.clone());
    s.send_waker = Some(wake.clone());
    s.opening.set_waker(wake.clone());
    s.ledger_job.set_waker(wake);
    let mut rt = Box::new(Runtime::new(s, crate::view, (1219.0, 1100.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    // The ordinary poll builds EnginePort, not a test send or card host.
    frame_drawn();
    rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
    settle(&mut rt);
    World { rt, store, folder, fixture, wakes, _engine: engine, _free_routes: free_routes, _root: Root(root) }
}

pub(super) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 { rt.frame(0.05); }
}
pub(super) fn words(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}
pub(super) fn press(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}: {}", words(rt)));
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(rt);
}
pub(super) fn pump(rt: &mut Runtime<State>, what: &str, done: impl Fn(&Runtime<State>) -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let started = START.get_or_init(Instant::now);
    // The request can already have answered in the look that asked for it.
    while !done(rt) {
        assert!(Instant::now() < until, "waiting for {what}: {}", words(rt));
        rt.update(|s, tx| { crate::poll(s, started.elapsed().as_secs_f64(), tx); });
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(5));
    }
}
pub(super) fn choose(rt: &mut Runtime<State>) {
    press(rt, "compare-mode-chip");
    press(rt, "compare-mode-computer");
    pump(rt, "folder checked by engine", |rt| rt.state.cloud_computer.setup_waits.is_empty());
}

pub(super) fn send_and_card(w: &mut World, prompt: &str) -> String {
    press(&mut w.rt, "composer");
    w.rt.paste(prompt);
    settle(&mut w.rt);
    press(&mut w.rt, "send");
    pump(&mut w.rt, "real cloud turn and change card", |rt| {
        rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("cloud-turn-") && k.ends_with("-apply")) && !e.exiting)
    });
    let key = w.rt.elements().into_iter().find_map(|e| {
        if e.exiting { return None; }
        let key = e.key?;
        Some(key.strip_prefix("cloud-turn-")?.strip_suffix("-apply")?.to_owned())
    }).unwrap();
    let ledger = fs::read_to_string(w.store.write_path(&key).unwrap()).unwrap();
    assert!(ledger.contains("mission.created") && ledger.contains(prompt) && ledger.contains("run.completed"), "{ledger}");
    let created: Value = serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
    assert_eq!(created["metadata"]["cloudComputer"], true);
    assert_eq!(created["metadata"]["missionId"], key);
    assert!(created["metadata"]["windowSendId"].as_str().is_some_and(|id| !id.is_empty()));
    assert!(words(&w.rt).contains("hello.txt") && words(&w.rt).contains("Fixture made a change there."));
    assert_eq!(w.fixture.protocol().lines().filter(|line| line.contains("\"launch\": true")).count(), 1);
    assert_eq!(w.fixture.log().iter().filter(|s| *s == "bring").count(), 1, "the real prepare made this fresh copy");
    assert!(locust_core::cloud_turns::recorded_of(&w.store.root().join("cloud-turns.json"), &key).is_some());
    key
}

pub(super) fn child(test: &str, mode: &str) {
    // An isolated process is also isolated from the machine's installed
    // providers and real profile. Only git (local fixture checkout) and
    // Python (guarded protocol fixture) are permitted on this PATH.
    use std::os::unix::fs::{symlink, PermissionsExt};
    let path = std::env::temp_dir().join(format!("locust-cloud-home-{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap()));
    let bin = path.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let _private = Root(path.clone());
    let original_path = std::env::var_os("PATH").unwrap();
    for name in ["git", "python3"] {
        let executable = std::env::split_paths(&original_path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("local fixture needs {name}"));
        symlink(executable, bin.join(name)).unwrap();
    }
    // A gh stub on PATH is essential: Mac discovery otherwise falls back to
    // Homebrew's absolute path. None of these commands can reach a provider.
    for name in ["gh", "codex", "claude", "opencode", "kilo", "cursor", "gemini", "npm", "node", "xdg-open", "open"] {
        let stub = bin.join(name);
        fs::write(&stub, "#!/bin/sh\nexit 99\n").unwrap();
        fs::set_permissions(stub, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("HOME", &path)
        .env("XDG_CONFIG_HOME", path.join("config"))
        .env("XDG_DATA_HOME", path.join("data"))
        .env("XDG_CACHE_HOME", path.join("cache"))
        .env("PATH", &bin)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GITHUB_CODESPACE_TOKEN")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .env_remove("SSH_AUTH_SOCK")
        .env_remove("LOCUST_NATIVE_SELF_UPDATE")
        .env("LOCUST_NATIVE_CLOUD", "1")
        .env_remove("LOCUST_FREE_ONLY")
        .env("LOCUST_TEST_CLOUD_CONTINUOUS", mode)
        .output().unwrap();
    assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

#[test]
fn job215_d1_real_mounted_send_to_apply_discard_and_pull_request() {
    let Ok(action) = std::env::var("LOCUST_TEST_CLOUD_CONTINUOUS") else {
        for action in ["apply", "discard", "pr"] {
            child(&format!("{}::job215_d1_real_mounted_send_to_apply_discard_and_pull_request", module_path!().split_once("::").unwrap().1), action);
        }
        return;
    };
    let mut w = world("codex", true);
    choose(&mut w.rt);
    assert!(w.rt.find("cloud-setup-dialog").is_none());
    let mission = send_and_card(&mut w, "Make the fixture change");
    let key = format!("cloud-turn-{mission}");
    let (said, state) = match action.as_str() {
        "apply" => {
            press(&mut w.rt, &format!("{key}-apply"));
            ("Brought into this folder", "home")
        }
        "discard" => {
            press(&mut w.rt, &format!("{key}-discard-ask"));
            assert!(words(&w.rt).contains("Put the cloud copy back to where this conversation began there?"));
            press(&mut w.rt, &format!("{key}-discard"));
            ("Its change was put back on your cloud computer", "discarded")
        }
        "pr" => {
            press(&mut w.rt, &format!("{key}-pull-request"));
            // CloudTurn.tsx:248–250 drafts the original ask and teammate
            // in the message. Edit its real field, not its internal state.
            assert_eq!(w.rt.state.cloud_computer.pull_request_messages[&mission].text,
                "Make the fixture change\n\nLocust-Teammate: Codec");
            press(&mut w.rt, &format!("{key}-message"));
            w.rt.key(rune::KeyEvent { key: rune::Key::Command('a'),
                mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), logo: cfg!(target_os = "macos"), ..Default::default() } });
            settle(&mut w.rt);
            w.rt.paste("Fixture pull request\n\nIts own body.");
            settle(&mut w.rt);
            assert_eq!(w.rt.state.cloud_computer.pull_request_messages[&mission].text, "Fixture pull request\n\nIts own body.");
            press(&mut w.rt, &format!("{key}-send"));
            ("Sent to pull request #17", "pr")
        }
        _ => panic!("unknown fixture case"),
    };
    pump(&mut w.rt, "a resolved or refused change", |rt| {
        let shown = words(rt);
        ["Brought into this folder", "Its change was put back on your cloud computer", "Sent to pull request #", "Sent to a pull request on GitHub"]
            .iter().any(|said| shown.contains(said)) || rt.find(&format!("{key}-problem")).is_some()
    });
    assert!(words(&w.rt).contains(said), "a different answer came: {}", words(&w.rt));
    let receipt: Value = serde_json::from_slice(&fs::read(w.store.root().join("cloud-turns.json")).unwrap()).unwrap();
    assert_eq!(receipt["turns"][&mission]["state"], state);
    if action == "pr" {
        // CloudTurn.tsx:94–109 draws the number, branch target and link
        // for a confirmed request. No browser may be opened by this test.
        assert_eq!(receipt["turns"][&mission]["pullRequest"]["number"], 17);
        assert!(words(&w.rt).contains("into main"));
        assert!(words(&w.rt).contains("Open on GitHub"));
    }
    let operations = w.fixture.log();
    let count = |name| operations.iter().filter(|entry| entry.as_str() == name).count();
    assert_eq!(count("apply"), usize::from(action == "apply"));
    assert_eq!(count("apply-check"), usize::from(action == "apply"));
    assert_eq!(count("discard"), usize::from(action == "discard"));
    assert_eq!(count("open-pr"), usize::from(action == "pr"));
    assert_eq!(count("push-pr"), usize::from(action == "pr"));
    assert_eq!(fs::read_to_string(w.folder.join("hello.txt")).unwrap(), if action == "apply" { "new\n" } else { "old\n" });
}

#[test]
fn job215_d2_real_send_updates_the_hours_drawn_in_settings() {
    if std::env::var_os("LOCUST_TEST_CLOUD_CONTINUOUS").is_none() {
        child(&format!("{}::job215_d2_real_send_updates_the_hours_drawn_in_settings", module_path!().split_once("::").unwrap().1), "hours");
        return;
    }
    let mut w = world("codex", true);
    choose(&mut w.rt);
    let path = w.store.root().join("cloud-turns.json");
    assert!(locust_core::cloud_turns::recorded_usage(&path, chrono::Utc::now()).is_none(),
        "merely choosing the cloud computer does not count hours");
    send_and_card(&mut w, "Make the fixture change");
    let before_listing = locust_core::cloud_turns::recorded_usage(&path, chrono::Utc::now()).expect("a real send recorded its hours");
    assert!(before_listing.hours > 0.);
    assert_eq!(before_listing.hours, before_listing.by_computer["owned-space"]);
    w.rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(SettingsPageId::Cloud);
    });
    pump(&mut w.rt, "hours from the one engine owner", |rt| matches!(rt.state.cloud_computer.listing, Listing::Listed(_)));
    let usage = match &w.rt.state.cloud_computer.listing {
        Listing::Listed(reading) => reading.usage.as_ref().unwrap(),
        _ => panic!("hours without a list"),
    };
    assert_eq!(usage.hours, usage.by_computer["owned-space"]);
    let after_listing = locust_core::cloud_turns::recorded_usage(&path, chrono::Utc::now()).unwrap();
    // The owner's view was taken between these two reads of the same
    // durable intervals; the elapsed, still-idle minutes may keep growing.
    assert!(usage.hours >= before_listing.hours && usage.hours <= after_listing.hours,
        "Settings total did not come from this send's durable interval");
    let marked = format!("About {} of the 60 GitHub includes free, or 90 with Pro", usage.words);
    assert!(words(&w.rt).contains(&marked));
    let meter = w.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("cloud-hours-meter")).unwrap();
    let fill = w.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("cloud-hours-meter-fill")).unwrap();
    let fraction = (usage.hours / 60.0).min(1.0).max(0.01) as f32;
    fn range(node: &Value) -> Option<&Value> {
        if node["role"] == "meter" && node["name"] == "Hours used this month" { return node.get("range"); }
        node["children"].as_array()?.iter().find_map(range)
    }
    assert_eq!(range(&w.rt.accessibility_json()), Some(&serde_json::json!([(usage.hours * 10.0).round() / 10.0, 0.0, 60.0, null])));
    assert!((fill.rect[2] / meter.rect[2] - fraction).abs() < 0.01,
        "meter did not use the recorded exact total");
}

#[test]
fn job215_d3_mounted_both_agents_sign_in_and_stop_through_the_engine_owner() {
    let Ok(agent) = std::env::var("LOCUST_TEST_CLOUD_CONTINUOUS") else {
        for agent in ["codex", "claude"] {
            child(&format!("{}::job215_d3_mounted_both_agents_sign_in_and_stop_through_the_engine_owner", module_path!().split_once("::").unwrap().1), agent);
        }
        return;
    };
    let mut w = world(&agent, false);
    let agent = if agent == "codex" { CloudAgent::Codex } else { CloudAgent::Claude };
    choose(&mut w.rt);
    assert!(w.rt.find("cloud-setup-SignIn").is_some());
    assert!(words(&w.rt).contains(&format!("{} is not signed in on your cloud computer yet.", agent.display_name())));
    assert_eq!(w.fixture.opened.load(Ordering::SeqCst), 0);
    press(&mut w.rt, "cloud-setup-SignIn");
    pump(&mut w.rt, "the hosted browser authorization", |rt| words(rt).contains("Finish in your browser, then come back here."));
    assert_eq!(w.fixture.opened.load(Ordering::SeqCst), 1);
    assert!(!w.fixture.is_signed_in(agent));
    press(&mut w.rt, "cloud-setup-StopSignIn");
    let stopped = format!("Signing {} in was stopped.", agent.display_name());
    pump(&mut w.rt, "the real cancellation", |rt| words(rt).contains("was stopped."));
    assert!(words(&w.rt).contains(&stopped));
    assert!(!w.fixture.is_signed_in(agent));
    assert!(locust_core::cloud_turns::recorded_agent_states(&w.store.root().join("cloud-turns.json"), "owned-space")
        .get(agent.as_str()) != Some(&locust_core::cloud_turns::CloudAgentState::SignedIn));
    // The two private connection processes have both been closed, once each.
    let count = |name: &str| w.fixture.log().iter().filter(|entry| entry.as_str() == name).count();
    assert_eq!(count("stop-login/1"), 1);
    assert_eq!(count("stop-login/2"), 1);
    // Retry is a deliberate second press, never a repeat of an unknown answer.
    press(&mut w.rt, "cloud-setup-SignIn");
    pump(&mut w.rt, "the explicitly retried sign in", |rt| words(rt).contains("Finish in your browser, then come back here."));
    assert_eq!(w.fixture.opened.load(Ordering::SeqCst), 2);
    let before = w.wakes.load(Ordering::SeqCst);
    w.fixture.release_sign_in.store(true, Ordering::Release);
    let signed = format!("{} is signed in on your cloud computer.", agent.display_name());
    // No press after the fake callback. Either it lands in the asking look,
    // or the owner wakes this window for the late answer.
    let until = Instant::now() + Duration::from_secs(30);
    while w.wakes.load(Ordering::SeqCst) == before && !words(&w.rt).contains(&signed) {
        assert!(Instant::now() < until, "sign-in reply did not wake the window");
        std::thread::yield_now();
    }
    pump(&mut w.rt, "completed and recorded sign in", |rt| words(rt).contains(&signed));
    assert!(w.fixture.is_signed_in(agent));
    assert_eq!(locust_core::cloud_turns::recorded_agent_states(&w.store.root().join("cloud-turns.json"), "owned-space").get(agent.as_str()),
        Some(&locust_core::cloud_turns::CloudAgentState::SignedIn));
    assert_eq!(count("stop-login/1"), 2);
    assert_eq!(count("stop-login/2"), 2);
    assert_eq!(count(&format!("login/{}", agent.as_str())), 2);
    assert!(w.rt.find("cloud-setup-Close").is_some());
    press(&mut w.rt, "cloud-setup-Close");
    assert!(w.rt.find("cloud-setup-dialog").is_none());
}

#[path = "cloud_window_attachment_continuous_tests.rs"]
mod attachments;

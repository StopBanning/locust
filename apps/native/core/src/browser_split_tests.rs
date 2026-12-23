//! One browser belongs to the window, even when a turn lives in another process.
use super::*;
use std::{fs, path::Path, process::Command as Process};

const SIDE: &str = "LOCUST_BROWSER_SPLIT_SIDE";
const ROOT: &str = "LOCUST_BROWSER_SPLIT_ROOT";
const TEST: &str = "browser_tools::split_tests::a_window_browser_answers_a_separately_started_turn";

fn child(side: &str, root: &Path) -> Process {
    let mut command = Process::new(std::env::current_exe().unwrap());
    command.args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(SIDE, side).env(ROOT, root);
    command
}

#[test]
fn a_window_browser_answers_a_separately_started_turn() {
    if let Some(side) = std::env::var_os(SIDE) {
        let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let _hooks = crate::native::hooks::install(store.clone(), None);
        if side == "window" {
            let host = Arc::new(Mutex::new(crate::browser::Host::default()));
            host.lock().unwrap().add(Profile(None)).unwrap();
            crate::engine_api::install(Arc::new(crate::engine_process::Client::new(store.root().join(crate::engine_process::SOCKET)))).unwrap();
            install_for_window(host, Some(&store));
            assert!(CALLBACK.lock().unwrap().is_some(), "window offered the actual private callback");
            fs::write(root.join("ready"), b"").unwrap();
            let until = Instant::now() + Duration::from_secs(30);
            while !root.join("done").exists() {
                assert!(Instant::now() < until, "engine witness did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
            return;
        }
        let _engine = crate::engine_process::Server::start(store.root()).unwrap();
        let mut command = Process::new("unused");
        let _registration = Registration::prepare(
            &mut command, "claude", "m_browser_split", "tm_fixture", &root,
            crate::approval::Channel::new(), Arc::new(AtomicBool::new(false)),
        ).unwrap().expect("the engine's new turn gets the window's browser MCP registration");
        let cfg = config("m_browser_split").unwrap();
        let mut stream = UnixStream::connect(cfg["args"][1].as_str().unwrap()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        writeln!(stream, "{}", json!({"name":"browser_tabs","arguments":{"action":"list"}})).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_ne!(answer["isError"], true, "{answer}");
        let tabs: Value = serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(tabs[0]["id"], "tab_1");
        return;
    }
    let root = std::env::temp_dir().join(format!("browser-split-{}", crate::native::uuid_v4().unwrap()));
    fs::create_dir_all(root.join("native")).unwrap();
    let mut window = child("window", &root).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while !root.join("ready").exists() {
        assert!(window.try_wait().unwrap().is_none(), "window exited before offering its browser");
        assert!(Instant::now() < until, "window did not offer its browser");
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child("engine", &root).output().unwrap();
    fs::write(root.join("done"), b"").unwrap();
    assert!(window.wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
    assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

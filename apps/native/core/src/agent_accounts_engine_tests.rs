//! Account changes and the turn's admission have one authority (codex-mission.ts:3829,
//! agent-accounts.ts:80–119 at 3f8b2e0b2). Two processes, real engine dispatcher, fake CLI.
use super::*;
use super::new_conversation_sends::Drive;
use std::io::{BufRead, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const SIDE: &str = "LOCUST_ACCOUNT_OWNER_TEST_SIDE";
const ROOT: &str = "LOCUST_ACCOUNT_OWNER_TEST_ROOT";
const NAME: &str = "agent_accounts::tests::engine_accounts::a_window_cannot_change_the_account_an_engine_is_admitting_or_using";

fn wait_for(root: &Path, file: &str) -> String {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    loop {
        match std::fs::read_to_string(root.join(file)) {
            Ok(value) => return value,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => panic!("{file}: {e}"),
        }
        assert!(Instant::now() < deadline, "waiting for {file}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn put(root: &Path, file: &str, body: &str) {
    let tmp = root.join(format!("{file}.tmp"));
    std::fs::write(&tmp, body).unwrap();
    std::fs::rename(tmp, root.join(file)).unwrap();
}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(address: std::net::SocketAddr, request: Value) -> Value {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(crate::load_waits::UNDER_LOAD)).unwrap();
    writeln!(stream, "{request}").unwrap();
    let mut line = String::new();
    std::io::BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn child(root: &Path) {
    let drive = Drive::with_engine_account_gate(true);
    let chosen = drive.accounts.add("codex", "Fixture").unwrap().id;
    let other = drive.accounts.add("claude", "Another").unwrap().id;
    drive.sign_in(&chosen, true);
    drive.sign_in(&other, true);
    let checking = chosen.clone();
    let other_checking = other.clone();
    let hold = root.to_owned();
    *crate::native::hooks::ON_ACCOUNT_START.lock().unwrap() = Some(Box::new(move || {
        put(&hold, "starting", &json!([crate::native::account_in_use(Agent::Codex, &checking),crate::native::account_in_use(Agent::Claude, &other_checking)]).to_string());
        wait_for(&hold, "admit");
    }));
    let hold = root.to_owned();
    *crate::native::hooks::ON_BEFORE_RUNTIME.lock().unwrap() = Some(Box::new(move || {
        put(&hold, "active", "");
        wait_for(&hold, "finish");
    }));
    BEFORE_REMOVE_SAVE.with(|hook| *hook.borrow_mut() = Some(Box::new(|| {
        assert!(matches!(ADMISSION.try_lock(), Err(std::sync::TryLockError::WouldBlock)),
            "the admitted removal keeps the startup gate held through the disk change");
    })));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    put(root, "engine", &json!({"address":listener.local_addr().unwrap().to_string(),"chosen":chosen,"other":other}).to_string());
    std::thread::scope(|scope| {
        let job = drive.job("codex", None);
        let id = chosen.clone();
        // Holding the first hook proves this is the starting set, not a previously registered run.
        let mut start = Some(scope.spawn(move || crate::native::send_from(job, crate::native::Origin {
            account: Some(Some(id)), ..Default::default()
        }).unwrap()));
        for connection in listener.incoming() {
            let mut socket = connection.unwrap();
            socket.set_read_timeout(Some(crate::load_waits::UNDER_LOAD)).unwrap();
            let mut line = String::new();
            std::io::BufReader::new(&mut socket).read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            if req["op"] == "fixture-done" { break; }
            if req["op"] == "fixture-login-ended" {
                drive.finish_cancelled_sign_in();
                writeln!(socket, "{}", json!({"ok":true})).unwrap();
                continue;
            }
            if req["op"] == "fixture-settle" {
                let started = start.take().unwrap().join().unwrap();
                let tip = crate::native::real_tip(&started.conversation_id).unwrap();
                drive.observe("codex", &tip, Some(chosen.as_str()), 1);
                let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
                while crate::native::account_in_use(Agent::Codex, &chosen) {
                    assert!(Instant::now() < deadline, "waiting for the account's release");
                    std::thread::sleep(Duration::from_millis(5));
                }
                writeln!(socket, "{}", json!({"ok":true})).unwrap();
                continue;
            }
            let answer = crate::engine_process::answer_chat_loopback(&req);
            writeln!(socket, "{answer}").unwrap();
        }
    });
}

#[test]
fn a_window_cannot_change_the_account_an_engine_is_admitting_or_using() {
    if std::env::var_os(SIDE).is_some() {
        child(&PathBuf::from(std::env::var_os(ROOT).unwrap()));
        return;
    }
    let fixture = scratch();
    let mut worker = Worker(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
        .env(SIDE, "engine").env(ROOT, &fixture.0).spawn().unwrap());
    let metadata: Value = serde_json::from_str(&wait_for(&fixture.0, "engine")).unwrap();
    let address = metadata["address"].as_str().unwrap().parse().unwrap();
    let chosen = metadata["chosen"].as_str().unwrap();
    let other = metadata["other"].as_str().unwrap();
    let call = |change, id| request(address, json!({"op":"agent-accounts","change":change,"id":id}));
    assert_eq!(wait_for(&fixture.0, "starting"), "[true,true]", "Electron counts the starting set, even before a run has a name");
    assert_eq!(call("login", chosen)["error"], BUSY_LOGIN);
    assert_eq!(call("remove", chosen)["error"], BUSY_REMOVE);
    // Electron refuses any account while it is deciding what will start.
    assert_eq!(call("remove", other)["error"], BUSY_REMOVE);
    put(&fixture.0, "admit", "");
    wait_for(&fixture.0, "active");
    assert_eq!(call("login", chosen)["error"], BUSY_LOGIN);
    assert_eq!(call("remove", chosen)["error"], BUSY_REMOVE);
    let removed_other = call("remove", other);
    assert!(removed_other["ok"]["accounts"].as_array().unwrap().iter().all(|a| a["id"] != other), "another account is not active");
    put(&fixture.0, "finish", "");
    assert_eq!(request(address, json!({"op":"fixture-settle"}))["ok"], true);
    let signed = call("login", chosen);
    assert_eq!(signed["ok"]["accounts"].as_array().unwrap().iter().find(|a| a["id"] == chosen).unwrap()["state"], "waiting");
    use crate::engine_api::EngineApi;
    let client = crate::engine_process::Client::chat_loopback(address);
    let read = client.accounts(Change::Read).unwrap();
    assert_eq!(read.accounts.iter().find(|a| a.id == chosen).unwrap().state, AccountState::Waiting);
    assert_eq!(call("remove", chosen)["error"], BUSY_REMOVE, "the window sees a pending sign-in owned by the engine");
    let cancelled = call("cancel", chosen);
    assert_eq!(cancelled["ok"]["accounts"].as_array().unwrap().iter().find(|a| a["id"] == chosen).unwrap()["state"], "failed");
    assert_eq!(call("remove", chosen)["error"], BUSY_REMOVE, "a cancelled sign-in is still using the account until its child exits");
    assert_eq!(request(address, json!({"op":"fixture-login-ended"}))["ok"], true);
    let removed = call("remove", chosen);
    assert!(removed["ok"]["accounts"].as_array().unwrap().iter().all(|a| a["id"] != chosen));
    // Close test listener without a real request. Child is killed by Drop on any failure.
    let mut stream = TcpStream::connect(address).unwrap();
    writeln!(stream, "{{\"op\":\"fixture-done\"}}").unwrap();
    assert!(worker.0.wait().unwrap().success());
}

#[test]
fn an_older_engine_refuses_account_commands_without_a_window_owner() {
    use crate::engine_api::EngineApi;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(crate::load_waits::UNDER_LOAD)).unwrap();
        let mut line = String::new();
        std::io::BufReader::new(&mut socket).read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["op"], "agent-accounts");
        writeln!(socket, "{}", json!({"error":"The engine does not know the request agent-accounts."})).unwrap();
    });
    let client = crate::engine_process::Client::chat_loopback(address);
    assert_eq!(client.accounts(Change::Read), Err(UNSUPPORTED.to_owned()));
    worker.join().unwrap();
}

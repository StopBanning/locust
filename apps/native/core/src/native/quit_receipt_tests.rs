//! A private loopback wire between two real process owners. The engine cuts
//! short a synthetic ledger; the window may install only with an explicit
//! final receipt, and a second request must not perform another write.
//! Electron main/index.ts:11512–11559 and bounded-shutdown.ts.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

const FIXTURE: &str = "LOCUST_TEST_QUIT_RECEIPT_FIXTURE";

#[test]
fn the_engine_keeps_its_final_quit_receipt_for_the_window() {
    if let Some(rendezvous) = std::env::var_os(FIXTURE) {
        let rendezvous = PathBuf::from(rendezvous);
        let torn = fs::read_to_string(rendezvous.join("kind")).unwrap() == "torn";
        let t = Temp::new();
        let _guard = hooks::install(t.store(), None);
        let id = format!("mission_native_{}_{}", std::process::id(), crate::invariants::unique_nanos());
        let mut writer = LedgerWriter::create_runtime_with(
            &t.store(), &id, "Synthetic prompt", "m", "codex", "codex", &[], None,
            &json!({"mode":"ask","sandbox":"read-only"}),
        ).unwrap();
        writer.append("run.started", json!({}), None).unwrap();
        writer.append("run.cancelled", json!({}), None).unwrap();
        drop(writer);
        let path = path_of(&t, &id);
        if torn {
            let bytes = fs::read_to_string(&path).unwrap();
            fs::write(&path, bytes.trim_end_matches('\n')).unwrap();
        }
        // The running registry is in the engine, never in the window fixture.
        let flag = Arc::new(AtomicBool::new(false));
        with_running(|m| m.insert(id.clone(), flag.clone()));
        let settle = std::thread::spawn(move || {
            wait("the quit to ask the synthetic turn to stop", || flag.load(Ordering::Relaxed));
            with_running(|m| m.remove(&id));
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        fs::write(rendezvous.join("port.tmp"), listener.local_addr().unwrap().to_string()).unwrap();
        fs::rename(rendezvous.join("port.tmp"), rendezvous.join("port")).unwrap();
        for _ in 0..2 {
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("Window did not ask for a receipt: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let request = serde_json::from_str::<Value>(&line).unwrap();
            let reply = crate::engine_process::answer_chat_loopback(&request);
            writeln!(stream, "{reply}").unwrap();
        }
        settle.join().unwrap();
        let checkpoints = fs::read_to_string(&path).unwrap().lines()
            .filter(|line| line.contains("\"recordType\":\"mission.checkpoint\"")).count();
        assert_eq!(checkpoints, if torn { 0 } else { 1 }, "the ledger was not checkpointed twice");
        return;
    }

    for torn in [true, false] {
        let rendezvous = Temp::new();
        fs::write(rendezvous.0.join("kind"), if torn { "torn" } else { "whole" }).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::tests::quit_receipt_tests::the_engine_keeps_its_final_quit_receipt_for_the_window", "--nocapture"])
            .env(FIXTURE, &rendezvous.0)
            .spawn().unwrap();
        struct Guard(Option<std::process::Child>);
        impl Drop for Guard {
            fn drop(&mut self) { if let Some(mut child) = self.0.take() { let _ = child.kill(); let _ = child.wait(); } }
        }
        let mut child = Guard(Some(child));
        wait("the separate engine to publish its fixture socket", || rendezvous.0.join("port").exists());
        let address = fs::read_to_string(rendezvous.0.join("port")).unwrap();
        let ask = || {
            let mut stream = TcpStream::connect(&address).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
            writeln!(stream, "{}", json!({"op":"shut-down"})).unwrap();
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        let first = ask();
        let second = ask();
        assert!(child.0.take().unwrap().wait().unwrap().success());
        assert_eq!(first, second, "the already-decided quit keeps its last receipt");
        if torn {
            let error = first["error"].as_str().expect("the window must not mistake a failed engine write for success");
            assert!(error.contains("nothing is written past it"), "{error}");
        } else {
            assert_eq!(first, json!({"ok":{"shutdown":"complete"}}), "only the explicitly confirmed receipt permits install");
        }
    }
}

#[test]
fn a_single_window_never_reasks_or_accepts_an_unconfirmed_quit() {
    use crate::engine_api::EngineApi;
    for (wire, success) in [
        (Some(json!({"ok":{"shutdown":"complete"}})), true),
        (Some(json!({"ok":null})), false),
        (Some(json!({"error":"Synthetic ledger write failed"})), false),
        (None, false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = crate::engine_process::Client::chat_loopback(listener.local_addr().unwrap());
        let first = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&socket).read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["op"], "shut-down");
            if let Some(wire) = wire { writeln!(socket, "{wire}").unwrap(); }
            drop(socket);
            listener
        });
        client.shut_down();
        let result = client.shutdown_receipt();
        assert_eq!(result.is_ok(), success, "{result:?}");
        let listener = first.join().unwrap();
        client.shut_down();
        assert_eq!(result, client.shutdown_receipt());
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock,
            "the second request never reaches the engine");
    }
}

#[test]
fn a_late_receipt_cannot_turn_an_unknown_quit_into_success() {
    use crate::quit_receipt::{QuitReceipt, MISSING};
    let receipt = Arc::new(QuitReceipt::new());
    let (release, held) = std::sync::mpsc::channel();
    let (finished, answer) = std::sync::mpsc::channel();
    receipt.ask("test-quit", || move || {
        held.recv().unwrap();
        finished.send(()).unwrap();
        Ok(())
    });
    assert_eq!(receipt.wait(Duration::from_millis(1)), Err(MISSING.into()));
    release.send(()).unwrap();
    answer.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(receipt.wait(Duration::from_secs(30)), Err(MISSING.into()));
    receipt.ask("test-quit", || -> fn() -> Result<(), String> { panic!("quit asked twice") });
}

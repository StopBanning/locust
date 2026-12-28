//! index.ts:3058–3061: keeping a changed runtime list tells an already-open window.
use super::*;
use crate::{runtime_commands::{self, CommandInfo}, store::Store};
use std::{io::{BufReader, BufRead, Write}, net::{TcpListener, TcpStream}, process::Command, time::{Duration, Instant}};

const CHILD: &str = "LOCUST_JOB201_COMMANDS_WINDOW";
const TEST: &str = "engine_process::conversation_starts::command_feed_tests::a_learning_engine_tells_a_resting_window_without_another_read";

fn fixture() -> (std::path::PathBuf, Store) {
    let dir = std::env::temp_dir().join(format!("lc-cmd-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    (dir, store)
}

fn command() -> CommandInfo {
    CommandInfo { name: "synthetic-review".into(), description: "Review the fixture".into(), argument_hint: "[scope]".into() }
}

fn take(input: &mut impl BufRead) -> String {
    let mut line = String::new();
    assert_ne!(input.read_line(&mut line).expect("the resting window hears the engine"), 0);
    line
}

fn take_window_notice(store: &Store, input: &mut impl BufRead) {
    let before = runtime_commands::list_changes();
    let line = take(input);
    crate::engine_process::scout_notice_line_for_test(store.root(), &line);
    assert_ne!(runtime_commands::list_changes(), before, "the current slash menu's read is invalidated by this notice: {line}");
}

fn attach_window(root: &Path, id: u64, stream: TcpStream) {
    crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default()
        .attach(id, Box::new(stream), true, true).unwrap();
}

#[test]
fn a_learning_engine_tells_a_resting_window_without_another_read() {
    if let Some(address) = std::env::var_os(CHILD) {
        let dir = std::path::PathBuf::from(std::env::var_os("LOCUST_JOB201_COMMANDS_ROOT").unwrap());
        let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
        let mut stream = TcpStream::connect(address.to_str().unwrap()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut input = BufReader::new(stream.try_clone().unwrap());
        assert_eq!(take(&mut input).trim_end(), UNCHANGED);
        assert_eq!(take(&mut input).trim_end(), READY);
        take_window_notice(&store, &mut input); // reread on joining, even if the engine restarted
        assert!(!runtime_commands::for_store(&store).list().contains_key("claude"));
        writeln!(stream, "ready").unwrap();
        take_window_notice(&store, &mut input);
        assert_eq!(runtime_commands::for_store(&store).list().get("claude"), Some(&vec![command()]));
        // An identical list is not sent again. The next item is the unrelated start we use as a barrier.
        assert_eq!(take(&mut input).trim_end(), STARTED);
        return;
    }

    let (dir, store) = fixture();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap()).args(["--exact", TEST, "--nocapture"])
        .env(CHILD, listener.local_addr().unwrap().to_string())
        .env("LOCUST_JOB201_COMMANDS_ROOT", &dir).spawn().unwrap();
    listener.set_nonblocking(true).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let deadline = Instant::now() + Duration::from_secs(30);
        let (stream, _) = loop {
            match listener.accept() {
                Ok(peer) => break peer,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    assert!(child.try_wait().unwrap().is_none(), "the window exited before connecting");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("the window did not connect: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        let mut input = BufReader::new(stream.try_clone().unwrap());
        attach_window(store.root(), 1, stream);
        assert_eq!(take(&mut input).trim_end(), "ready");
        let rows = [command()];
        // The real durable writer that keep_learned (native.rs:5530) and the initial list reader share.
        assert!(runtime_commands::for_store(&store).set("claude", &rows).unwrap());
        assert!(!runtime_commands::for_store(&store).set("claude", &rows).unwrap());
        announce(store.root());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < deadline, "the window never finished");
            std::thread::sleep(Duration::from_millis(10));
        }
    }));
    let _ = child.kill();
    let _ = child.wait();
    close(store.root());
    let _ = std::fs::remove_dir_all(dir);
    if let Err(why) = result { std::panic::resume_unwind(why); }
}

#[test]
fn a_window_without_command_events_still_gets_only_the_notices_it_knows() {
    let (dir, store) = fixture();
    let mut old = tests::test_stream(store.root(), true);
    assert_eq!(take(&mut old).trim_end(), UNCHANGED);
    assert_eq!(take(&mut old).trim_end(), READY);
    assert!(runtime_commands::for_store(&store).set("claude", &[command()]).unwrap());
    announce(store.root());
    assert_eq!(take(&mut old).trim_end(), STARTED);
    close(store.root());
    let _ = std::fs::remove_dir_all(dir);
}

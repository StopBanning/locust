//! LIVE2 #15: a second Locust on the same data folder took the engine and deleted the door file. Electron keeps one
//! instance per data folder (a second launch focuses the first), and quitting never removes another process's door
//! file.
use super::tests::{echo_door, temp};
use super::*;
#[cfg(unix)]
use crate::engine_process::{Client, LOCK, SOCKET, Server};

fn file_text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The door the file names still listens (the real door's tools are not asked: only that it is there).
#[cfg(unix)]
fn listens(connection: &Path) -> bool {
    let (url, _) = read_connection(connection).expect("a connection file");
    let port = url::Url::parse(&url).unwrap().port().unwrap();
    TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(2)).is_ok()
}

fn answers(connection: &Path) -> bool {
    bridge_call(connection, "list_teammates", &json!({}))["content"][0]["text"] != NOT_RUNNING
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn a_second_launch_on_one_data_folder_finds_the_doors_engine_and_never_starts_its_own() {
    // Short: `engine.sock`'s whole path must fit a Unix socket's name.
    let dir = std::env::temp_dir().join(format!("l15-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    // The engine's data folder is this one, as `--serve-door`'s is the app's (and no other test's engine runs meanwhile).
    let _hook = crate::native::hooks::install(store.clone(), None);
    // `--serve-door`: its door is open and it is this folder's engine.
    let (engine, door) = serve_door_in(store.clone(), "/Applications/Locust Native.app/x").unwrap();
    let file = door.connection_path();
    let written = file_text(&file);
    assert!(listens(&file));
    assert!(store.root().join(LOCK).exists());
    // A window launched now finds an engine answering, so `join_or_start` joins it and starts nothing.
    assert!(Client::new(store.root().join(SOCKET)).answers());
    // The window that joins sees the door that is open, through the engine: the door `--serve-door` opened is the
    // engine's own (adopt_door), not a second, closed one over the same file. Asking it to load changes nothing.
    let window = Client::new(store.root().join(SOCKET));
    let seen = crate::engine_api::EngineApi::door(&window, crate::engine_api::DoorChange::Read).unwrap();
    assert!(seen.settings.enabled, "the joined window sees the open door: {:?}", seen.message);
    let file_named = file.to_string_lossy().into_owned();
    assert!(seen.claude_command.as_deref().is_some_and(|c| c.contains(&file_named)), "{:?}", seen.claude_command);
    let loaded = crate::engine_api::EngineApi::door(&window, crate::engine_api::DoorChange::Load).unwrap();
    assert!(loaded.settings.enabled && loaded.message.is_none(), "{:?}", loaded.message);
    assert_eq!(file_text(&file), written, "the joined window's load leaves the open door's file alone");
    // The engine a second launch would start refuses, and so does a second `--serve-door`.
    assert_eq!(Server::start(store.root()).err().as_deref(), Some("Another Locust engine is already running."));
    assert!(serve_door_in(store.clone(), "/Applications/Locust Native.app/x").is_err());
    // The first one's door is untouched and still answers.
    assert_eq!(file_text(&file), written);
    assert!(listens(&file));
    door.dispose();
    // The engine lets go while its socket is still there to wake it.
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quitting_never_deletes_or_replaces_a_door_file_another_live_door_owns() {
    let dir = temp("two-doors");
    let first = echo_door(&dir);
    first.load();
    assert!(first.set_enabled(true).settings.enabled);
    let file = first.connection_path();
    let written = file_text(&file);

    // A second Locust on the same folder, its switch saved on: it opens nothing and says why.
    let second = echo_door(&dir);
    let state = second.load();
    assert_eq!(state.message.as_deref(), Some(ANOTHER_DOOR));
    assert!(!state.settings.enabled);
    assert_eq!(file_text(&file), written, "the live door's file is not removed at load");
    let state = second.set_enabled(true);
    assert_eq!((state.settings.enabled, state.message.as_deref()), (false, Some(ANOTHER_DOOR)));
    assert_eq!(file_text(&file), written, "nor replaced by turning the second one on");
    // The second one quits: the first one's file stays, and its door still answers.
    second.dispose();
    drop(second);
    assert_eq!(file_text(&file), written, "quitting never removes another process's door file");
    assert!(answers(&file));

    // The owner's own quit removes it, and a file left by a door that no longer answers is a dead one's: it goes.
    first.dispose();
    assert!(!file.exists(), "the owner's quit removes its own file");
    drop(first);
    std::fs::write(&file, &written).unwrap();
    let third = echo_door(&dir);
    third.load();
    assert_ne!(file_text(&file), written, "a dead door's token is never reused");
}

/// After a crash the file stays, and any program may have its port by the next start.
#[test]
fn a_program_that_is_not_locust_on_the_old_port_does_not_keep_the_door_shut() {
    let dir = temp("old-port");
    std::fs::create_dir_all(&dir).unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in other.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            // The whole request first: closing with words unread can lose the answer.
            let (mut asked, mut chunk) = (Vec::new(), [0u8; 1024]);
            while !asked.ends_with(b"{}") {
                match stream.read(&mut chunk) {
                    Ok(n) if n > 0 => asked.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        }
    });
    let door = echo_door(&dir);
    std::fs::write(door.connection_path(), json!({"url": format!("http://127.0.0.1:{port}/tools/call"), "token": "a".repeat(64)}).to_string()).unwrap();
    let state = door.set_enabled(true);
    assert!(state.settings.enabled, "{:?}", state.message);
    door.dispose();
}

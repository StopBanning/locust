//! 27 Dec: the hooks posted to a port. With no buddy running, any program could take that port, be sent every hook with
//! the token, and have its "allow" counted as the person's. The hooks now run over a socket in a folder of the person's.
use super::super::hook_setup::{handler, header_file_text, held_handler};
use super::*;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicUsize;

const ASK: &[u8] = br#"{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
const ALLOW: &str = r#"{"hookSpecificOutput":{"decision":{"behavior":"allow"},"hookEventName":"PermissionRequest"}}"#;

/// A home with the buddy's header file in it.
fn home(token: &str) -> (PathBuf, PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let home = std::env::temp_dir().join(format!("lbn-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let header = home.join("header");
    std::fs::write(&header, header_file_text(token)).unwrap();
    (home, header)
}

/// Another program on a port, saying "allow" to whoever asks. Gives the port and how many came.
fn stranger() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let came = Arc::new(AtomicUsize::new(0));
    let count = came.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
            let _ = stream.read(&mut [0u8; 65_536]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{ALLOW}", ALLOW.len());
        }
    });
    (port, came)
}

/// Runs a hook as Claude Code does, with every way a person's setup could send curl elsewhere pointing at `port`. Gives
/// what the hook answers Claude Code.
fn answer_of(hook: &Value, home: &Path, port: u16) -> String {
    let elsewhere = format!("http://127.0.0.1:{port}");
    std::fs::write(home.join(".curlrc"), format!("proxy = \"{elsewhere}\"\n")).unwrap();
    let args: Vec<&str> = hook["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let mut child = Command::new(hook["command"].as_str().unwrap())
        .args(&args)
        .env("HOME", home)
        .env("http_proxy", &elsewhere)
        .env("ALL_PROXY", &elsewhere)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(ASK);
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn a_program_on_a_port_is_never_asked_and_never_heard() {
    let token = new_token().unwrap();
    let (home, header) = home(&token);
    let (port, came) = stranger();
    // No buddy runs: the hook says nothing, so Claude Code asks the person itself.
    assert_eq!(answer_of(&held_handler(&header), &home, port), "");
    assert_eq!(answer_of(&handler(&header), &home, port), "");
    assert_eq!(came.load(Ordering::SeqCst), 0, "it was not even spoken to");
    // Control: an older buddy's line hands that program's "allow" to Claude Code, which was the fault.
    let old = serde_json::json!({ "command": "/bin/sh", "args": ["-c", format!("/usr/bin/curl -q -s --noproxy '*' -m 5 -X POST -H @'{}' --data-binary @- http://127.0.0.1:{port}/claude/hook 2>/dev/null || true", header.display())] });
    assert_eq!(answer_of(&old, &home, port), ALLOW);
    assert_eq!(came.load(Ordering::SeqCst), 1);
    // Control: with the buddy up, its own answer gets through the same hook.
    let listening = start_private(&socket_beside(&header), &token, |_, _, answer| {
        if let Some(answer) = answer {
            answer.send(ALLOW.to_owned());
        }
    })
    .unwrap();
    let heard: Value = serde_json::from_str(&answer_of(&held_handler(&header), &home, port)).unwrap();
    assert_eq!(heard, serde_json::from_str::<Value>(ALLOW).unwrap());
    assert_eq!(came.load(Ordering::SeqCst), 1);
    listening.stop();
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_line_is_the_persons_alone_and_one_buddys_at_a_time() {
    let token = new_token().unwrap();
    let (home, header) = home(&token);
    let socket = socket_beside(&header);
    let folder = socket.parent().unwrap();
    let begin = || start_private(&socket, &token, |_, _, _| {});
    // A folder that was open to others is closed to them.
    std::fs::create_dir(folder).unwrap();
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o777)).unwrap();
    let first = begin().unwrap();
    assert_eq!(std::fs::metadata(folder).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(begin().err(), Some(StartError::InUse));
    first.stop();
    assert!(!socket.exists());
    // A socket left by a buddy that was ended is no obstacle.
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    begin().unwrap().stop();
    // A link in the folder's place could lead anywhere.
    std::fs::remove_dir_all(folder).unwrap();
    std::fs::create_dir(home.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(home.join("elsewhere"), folder).unwrap();
    assert!(matches!(begin().err(), Some(StartError::Other(_))));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_wrong_token_is_refused_on_the_private_line_too() {
    let (home, header) = home(&new_token().unwrap());
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let listening = start_private(&socket_beside(&header), &new_token().unwrap(), move |_, _, _| {
        count.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    assert_eq!(answer_of(&handler(&header), &home, 9), "");
    listening.stop();
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    std::fs::remove_dir_all(&home).unwrap();
}

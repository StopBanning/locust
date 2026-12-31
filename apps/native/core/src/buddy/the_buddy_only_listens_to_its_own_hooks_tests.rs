use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

type Seen = (Value, Option<i32>);

fn up() -> (Listening, String, Receiver<Seen>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let token = new_token().unwrap();
    let listening = start(0, &token, move |event, pid| {
        let _ = tx.lock().unwrap().send((event, pid));
    })
    .expect("start on a free port");
    (listening, token, rx)
}

/// Sends `head_lines` and `body` as one POST-or-other request and returns the status line and the body of the answer.
fn send(port: u16, request_line: &str, headers: &[String], body: &[u8]) -> (String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut head = format!("{request_line}\r\nhost: 127.0.0.1\r\ncontent-length: {}\r\n", body.len());
    for h in headers {
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    read_answer(&mut stream)
}

fn read_answer(stream: &mut TcpStream) -> (String, String) {
    let mut text = Vec::new();
    let _ = stream.read_to_end(&mut text);
    let text = String::from_utf8_lossy(&text).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head.lines().next().unwrap_or("").to_owned(), body.to_owned())
}

fn hook(port: u16, token: &str, extra: &[&str], body: &[u8]) -> (String, String) {
    let mut headers = vec![format!("authorization: Bearer {token}")];
    headers.extend(extra.iter().map(|h| h.to_string()));
    send(port, "POST /claude/hook HTTP/1.1", &headers, body)
}

const GOOD: &[u8] = br#"{"hook_event_name":"Stop","session_id":"s1"}"#;

fn good_event() -> Value {
    serde_json::from_slice(GOOD).unwrap()
}

/// The control that follows a dropped request: the next good post is the first and only event the buddy saw.
fn only_the_control_arrived(port: u16, token: &str, rx: &Receiver<Seen>) {
    assert_eq!(hook(port, token, &[], GOOD).0, "HTTP/1.1 200 OK");
    let first = rx.recv_timeout(Duration::from_secs(5)).expect("the control event");
    assert_eq!(first, (good_event(), None));
    assert!(rx.try_recv().is_err(), "nothing else reached the buddy");
}

#[test]
fn a_post_with_the_token_reaches_the_buddy() {
    let (listening, token, rx) = up();
    let (status, body) = hook(listening.port, &token, &["x-claude-pid: 4242"], GOOD);
    assert_eq!((status.as_str(), body.as_str()), ("HTTP/1.1 200 OK", ""));
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), (good_event(), Some(4242)));
    listening.stop();
}

#[test]
fn a_post_without_the_token_is_refused() {
    let (listening, token, rx) = up();
    let port = listening.port;
    assert_eq!(send(port, "POST /claude/hook HTTP/1.1", &[], GOOD).0, "HTTP/1.1 401 Unauthorized");
    let wrong = "0".repeat(64);
    assert_eq!(hook(port, &wrong, &[], GOOD).0, "HTTP/1.1 401 Unauthorized");
    assert_eq!(hook(port, "short", &[], GOOD).0, "HTTP/1.1 401 Unauthorized");
    // Control: the right token is let in, and it is the only event the buddy saw.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

#[test]
fn a_post_from_a_web_page_is_refused() {
    let (listening, token, rx) = up();
    let port = listening.port;
    assert_eq!(hook(port, &token, &["origin: http://example.com"], GOOD).0, "HTTP/1.1 403 Forbidden");
    // Control: the same post without an Origin is let in.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

#[test]
fn anything_but_a_post_to_the_hook_path_is_refused() {
    let (listening, token, rx) = up();
    let port = listening.port;
    let auth = vec![format!("authorization: Bearer {token}")];
    assert_eq!(send(port, "GET /claude/hook HTTP/1.1", &auth, b"").0, "HTTP/1.1 403 Forbidden");
    assert_eq!(send(port, "POST /tools/call HTTP/1.1", &auth, GOOD).0, "HTTP/1.1 403 Forbidden");
    // Control: a POST to the hook path is let in.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

#[test]
fn a_body_that_is_not_json_is_answered_and_dropped() {
    let (listening, token, rx) = up();
    let port = listening.port;
    for body in [&b"not json"[..], b"[1,2]", b"\"text\"", b""] {
        assert_eq!(hook(port, &token, &[], body), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    }
    // Control: a JSON object is passed on, and the listener still answers.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

#[test]
fn a_five_megabyte_body_is_answered_and_dropped() {
    let (listening, token, rx) = up();
    let port = listening.port;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let size = 5 * 1024 * 1024;
    let head = format!("POST /claude/hook HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-length: {size}\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    // The body goes out on its own thread (the listener may close before it ends) while this one reads the answer.
    let mut writer = stream.try_clone().unwrap();
    let sender = std::thread::spawn(move || {
        let json = format!(r#"{{"pad":"{}"}}"#, "x".repeat(size - 10));
        let _ = writer.write_all(json.as_bytes());
    });
    assert_eq!(read_answer(&mut stream), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    let _ = sender.join();
    // Control: the listener is still up and a normal post reaches the buddy, the only event it saw.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

#[test]
fn a_second_buddy_finds_the_port_taken() {
    for round in 1..=5 {
        let (listening, token, _rx) = up();
        let port = listening.port;
        let second = start(port, &token, |_, _| {});
        assert_eq!(second.err(), Some(StartError::InUse));
        // Control: once the first has stopped, the port is free again. The system chose it, and may hand it to another
        // test at that moment: then a fresh pair tries, and one that never gives its port back fails every round.
        listening.stop();
        match start(port, &token, |_, _| {}) {
            Ok(again) => {
                assert_eq!(again.port, port);
                again.stop();
                return;
            }
            Err(StartError::InUse) if round < 5 => {}
            Err(error) => panic!("the port is free after the first stopped: {error:?}"),
        }
    }
}

#[test]
fn a_bad_pid_header_is_no_pid() {
    let (listening, token, rx) = up();
    // Control: the last row is a good pid.
    for (value, expected) in [("abc", None), ("-1", None), ("0", None), ("99999999999", None), ("4242", Some(4242))] {
        hook(listening.port, &token, &[&format!("x-claude-pid: {value}")], GOOD);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().1, expected, "pid header {value:?}");
    }
    listening.stop();
}

#[test]
fn the_answer_is_sent_before_the_buddy_finishes() {
    let token = new_token().unwrap();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let (entered, started) = std::sync::mpsc::channel::<()>();
    let (wait, entered) = (Mutex::new(wait), Mutex::new(entered));
    let listening = start(0, &token, move |_, _| {
        let _ = entered.lock().unwrap().send(());
        let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
    })
    .unwrap();
    // The buddy's work is held up; the answer still comes, and the connection is closed.
    assert_eq!(hook(listening.port, &token, &[], GOOD).0, "HTTP/1.1 200 OK");
    // Control: the buddy's work did start, and is still waiting.
    started.recv_timeout(Duration::from_secs(5)).expect("on_event was entered");
    let _ = release.send(());
    listening.stop();
}

#[test]
fn a_post_with_no_length_or_a_chunked_body_is_answered_and_dropped() {
    let (listening, token, rx) = up();
    let port = listening.port;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let head = format!("POST /claude/hook HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(GOOD).unwrap();
    assert_eq!(read_answer(&mut stream), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let head = format!("POST /claude/hook HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ntransfer-encoding: chunked\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(format!("{:x}\r\n", GOOD.len()).as_bytes()).unwrap();
    stream.write_all(GOOD).unwrap();
    stream.write_all(b"\r\n0\r\n\r\n").unwrap();
    assert_eq!(read_answer(&mut stream), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    // Control: a normal post still works and is the only event the buddy saw.
    only_the_control_arrived(port, &token, &rx);
    listening.stop();
}

const ASK: &[u8] = br#"{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
const HOLD: &str = "x-locust-buddy-hold: 1";

/// A listener that hands each held ask's answer out, so the test can press it.
fn up_holding() -> (Listening, String, Receiver<(Value, Option<Answer>)>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let token = new_token().unwrap();
    let listening = start_holding(0, &token, move |event, _pid, answer| {
        let _ = tx.lock().unwrap().send((event, answer));
    })
    .expect("start on a free port");
    (listening, token, rx)
}

#[test]
fn a_waiting_ask_is_answered_with_what_the_bubble_sends() {
    let (listening, token, rx) = up_holding();
    let port = listening.port;
    let post = std::thread::spawn(move || hook(port, &token, &[HOLD], ASK));
    let (event, answer) = rx.recv_timeout(Duration::from_secs(5)).expect("the ask arrived");
    assert_eq!(event["hook_event_name"], "PermissionRequest");
    let answer = answer.expect("a waiting ask can be answered");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!post.is_finished(), "the reply is held until the bubble answers");
    answer.send(r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#.to_owned());
    let (status, body) = post.join().unwrap();
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["hookSpecificOutput"]["decision"]["behavior"], "allow");
    listening.stop();
}

#[test]
fn an_answer_let_go_or_an_ask_not_marked_to_wait_gets_an_empty_reply_at_once() {
    let (listening, token, rx) = up_holding();
    // Let go: the bubble had nothing to offer, or the person answered in Claude Code.
    let port = listening.port;
    let t = token.clone();
    let post = std::thread::spawn(move || hook(port, &t, &[HOLD], ASK));
    let (_, answer) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(answer);
    assert_eq!(post.join().unwrap(), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    // Not marked to wait (an older install's quick hook): answered first, never handed an answer.
    let started = Instant::now();
    assert_eq!(hook(listening.port, &token, &[], ASK), ("HTTP/1.1 200 OK".to_owned(), String::new()));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().1.is_none());
    // Marked, but not an ask or a question: nothing to wait for.
    assert_eq!(hook(listening.port, &token, &[HOLD], GOOD).1, "");
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().1.is_none());
    listening.stop();
}

#[test]
fn job249_c0_buddy_key_refuses_instead_of_panicking_or_using_zeros() {
    let err = crate::secure_random::failing(new_token).unwrap_err();
    assert_eq!(err, "Locust Buddy could not make a secure key. Nothing was started or changed.");
}

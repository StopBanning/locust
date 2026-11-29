//! Claude's permission-prompt-tool route, with a private Unix socket instead of
//! Electron's token-authenticated HTTP hop. No Node/Electron dependency.
use crate::approval::Channel;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::fd::AsRawFd,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub struct Bridge {
    dir: PathBuf,
    /// The MCP config naming this bridge, for Claude's one `--mcp-config` (claude::print_args).
    config: String,
    stopped: Arc<AtomicBool>,
    channel: Arc<Channel>,
    mission: String,
}
impl Bridge {
    pub fn prepare(
        channel: Arc<Channel>,
        mission: &str,
        run: &str,
        cwd: &str,
        cancel: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        // Short enough for the socket path limit even under an app's long TMPDIR (invariants::socket_dir).
        let dir = crate::invariants::socket_dir("lcp")?;
        let socket = dir.join("host");
        let listener = UnixListener::bind(&socket)?;
        let config = dir.join("mcp.json");
        let executable = bridge_executable()?;
        fs::write(&config, json!({"mcpServers":{"locust":{"command":executable,"args":["--permission-bridge",socket]}}}).to_string())?;
        let config = config
            .to_str()
            .ok_or_else(|| io::Error::other("Permission config path is not UTF-8"))?
            .to_owned();
        let stopped = Arc::new(AtomicBool::new(false));
        let end = stopped.clone();
        let ch = channel.clone();
        let mid = mission.to_owned();
        let rid = run.to_owned();
        let folder = cwd.to_owned();
        // Waits in `accept` until a connection comes; dropping the bridge wakes it with one of its own (speed-3 row 5:
        // a 20 ms poll woke the Mac 50 times a second while a Claude turn ran outside Auto).
        std::thread::Builder::new().name("locust-permission-bridge".into()).spawn(move || {
            crate::quiet_listener::accept_until_stopped(
                &listener,
                || end.load(Ordering::SeqCst),
                crate::quiet_listener::OnError::End,
                |(mut stream, _)| {
                    let ch = ch.clone();
                    let mid = mid.clone();
                    let rid = rid.clone();
                    let folder = folder.clone();
                    let end = end.clone();
                    let cancel = cancel.clone();
                    std::thread::spawn(move || {
                        // macOS hands an accepted connection the listener's non-blocking flag: without this a
                        // request whose line comes a moment late reads as nothing and is denied unasked.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut line = String::new();
                        let read = BufReader::new(&stream).take(262145).read_line(&mut line);
                        let answer = (|| {
                            read.ok()?;
                            if line.len() > 262144 { return None; }
                            let v: Value = serde_json::from_str(&line).ok()?;
                            let name = v["tool_name"].as_str()?;
                            let deadline = std::time::Instant::now() + Duration::from_secs(600);
                            let cancelled = || end.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) || std::time::Instant::now() >= deadline || peer_closed(&stream);
                            let answer = ch.ask_claude(&rid, &mid, v["tool_use_id"].as_str().unwrap_or("permission"), name, &v["input"], &folder, &cancelled).ok()?;
                            if cancelled() { None } else { Some(answer) }
                        })().unwrap_or_else(|| json!({"behavior":"deny","message":"Locust could not ask you: the run ended or the request was invalid."}));
                        let _ = writeln!(stream, "{answer}");
                    });
                },
            );
        })?;
        Ok(Self {
            dir,
            config,
            stopped,
            channel,
            mission: mission.into(),
        })
    }
}
impl Bridge {
    pub fn config(&self) -> &str {
        &self.config
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // The listener waits in `accept`: one connection of its own wakes it to see the flag (speed-3 row 5).
        crate::quiet_listener::wake_unix(&self.dir.join("host"));
        self.channel.release(&self.mission);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// This app's own binary, which serves the bridge, the browser tools and the command guard hook.
pub fn bridge_executable() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    // Unit tests run in libtest, whose main cannot serve MCP. Live ignored
    // tests use the adjacent release binary built by `cargo build --release`.
    #[cfg(any(test, feature = "test-hooks"))]
    let executable = executable
        .parent()
        .and_then(|p| p.parent())
        .ok_or_else(|| io::Error::other("Missing release directory"))?
        .join("locust-native");
    Ok(executable)
}

fn peer_closed(stream: &UnixStream) -> bool {
    let mut byte = 0u8;
    let read = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            (&mut byte as *mut u8).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    read == 0 || (read < 0 && io::Error::last_os_error().kind() != io::ErrorKind::WouldBlock)
}

pub fn serve(socket: &str) -> io::Result<()> {
    serve_from(io::stdin().lock(), &mut io::stdout(), socket)
}

/// The bridge's MCP side over any reader and writer: each request is one whole line, decoded only once it is all
/// there, so a character split across two reads arrives whole (Electron's L11).
pub fn serve_from(input: impl BufRead, out: &mut impl Write, socket: &str) -> io::Result<()> {
    for line in input.lines() {
        let v: Value = serde_json::from_str(&line?)?;
        if v.get("id").is_none() {
            continue;
        }
        let result = match v["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion":v["params"]["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"locust","version":"1"}})
            }
            "tools/list" => {
                json!({"tools":[{"name":"approve","description":"Ask the person using Locust whether this tool call may proceed.","inputSchema":{"type":"object","properties":{"tool_name":{"type":"string"},"input":{"type":"object"},"tool_use_id":{"type":"string"}},"required":["tool_name"]}}]})
            }
            "tools/call" => {
                let answer = (|| -> io::Result<Value> {
                    if v["params"]["name"] != "approve" { return Err(io::Error::other("Unknown tool")); }
                    let mut stream = UnixStream::connect(socket)?;
                    stream.set_read_timeout(Some(Duration::from_secs(600)))?;
                    writeln!(stream, "{}", v["params"]["arguments"])?;
                    let mut answer = String::new(); BufReader::new(stream).take(262145).read_line(&mut answer)?;
                    Ok(serde_json::from_str(&answer)?)
                })().unwrap_or_else(|_| json!({"behavior":"deny","message":"Locust could not ask you: the window is not reachable."}));
                json!({"content":[{"type":"text","text":answer.to_string()}]})
            }
            _ => json!({}),
        };
        writeln!(out, "{}", json!({"jsonrpc":"2.0","id":v["id"],"result":result}))?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approval::{Answer, Decision};

    /// Electron the-permission-bridge-keeps-its-characters.test.ts: one tools/call line fed in two reads, split inside
    /// "é", reaches the window as the input it was given.
    #[test]
    fn keeps_a_character_split_across_two_reads_whole() {
        struct Pieces(Vec<Vec<u8>>);
        impl Read for Pieces {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                // At most one piece a read: a character split between pieces is never in one read.
                let piece = &mut self.0[0];
                let n = piece.len().min(buf.len());
                buf[..n].copy_from_slice(&piece[..n]);
                piece.drain(..n);
                if piece.is_empty() {
                    self.0.remove(0);
                }
                Ok(n)
            }
        }
        let dir = crate::invariants::socket_dir("lct").unwrap();
        let socket = dir.join("host");
        let listener = UnixListener::bind(&socket).unwrap();
        let window = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            writeln!(stream, "{}", json!({"behavior": "allow", "updatedInput": {}})).unwrap();
            line
        });
        let line = format!("{}\n", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "approve", "arguments": {"tool_name": "mcp__notes__save", "input": {"title": "café 🦗"}}}}));
        let bytes = line.into_bytes();
        let cut = bytes.iter().position(|b| *b == 0xc3).unwrap() + 1;
        let mut out = Vec::new();
        serve_from(BufReader::with_capacity(8, Pieces(vec![bytes[..cut].to_vec(), bytes[cut..].to_vec()])), &mut out, socket.to_str().unwrap()).unwrap();
        let received: Value = serde_json::from_str(&window.join().unwrap()).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(received["input"], json!({"title": "café 🦗"}));
        let answered: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(answered["id"], 1);
    }
    #[test]
    fn permission_tool_routes_decisions_and_refuses_after_end() {
        let channel = Channel::new();
        let bridge = Bridge::prepare(
            channel.clone(),
            "bridge_mission",
            "run_bridge_mission",
            "/project",
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert!(fs::read_to_string(bridge.config()).unwrap().contains("--permission-bridge"));
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&bridge.dir).unwrap().permissions()) & 0o777,
            0o700
        );
        let mut answered = Vec::new();
        for decision in [Decision::Deny, Decision::ApproveOnce] {
            let mut stream = UnixStream::connect(bridge.dir.join("host")).unwrap();
            writeln!(stream, "{}", json!({"tool_name":"Write","input":{"file_path":"/project/hello.txt","content":"hello\n"}})).unwrap();
            // Wait for THIS request: the one answered last round can still be listed for a moment under load.
            let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
            let request = loop {
                if let Some(r) = channel.waiting().into_iter().find(|r| !answered.contains(&r.approval_id)) {
                    break r;
                }
                assert!(std::time::Instant::now() < deadline, "the bridge's request never reached the channel");
                std::thread::sleep(Duration::from_millis(10));
            };
            answered.push(request.approval_id.clone());
            channel
                .decide(Answer::Decision {
                    approval_id: request.approval_id,
                    decision: decision.clone(),
                    reason: Some("No writes".into()),
                })
                .unwrap();
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line).unwrap();
            let v: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(
                v["behavior"],
                if decision == Decision::Deny {
                    "deny"
                } else {
                    "allow"
                }
            );
            if decision == Decision::ApproveOnce {
                assert_eq!(v["updatedInput"]["content"], "hello\n");
            }
        }
        channel.release("bridge_mission");
        let mut stream = UnixStream::connect(bridge.dir.join("host")).unwrap();
        writeln!(stream, "{}", json!({"tool_name":"Write","input":{}})).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap()["behavior"],
            "deny"
        );
        assert!(channel.waiting().is_empty());
        let dir = bridge.dir.clone();
        drop(bridge);
        assert!(!dir.exists());
    }
}

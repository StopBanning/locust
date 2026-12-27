//! Claude's permission-prompt-tool route, with a private Unix socket instead of
//! Electron's token-authenticated HTTP hop. No Node/Electron dependency.
use crate::approval::Channel;
use serde_json::{Value, json};
#[cfg(unix)]
use std::{
    fs,
    io::{BufReader, Read},
    os::fd::AsRawFd,
    os::unix::net::{UnixListener, UnixStream},
    sync::atomic::Ordering,
    time::Duration,
};
use std::{
    io::{self, BufRead, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

#[cfg(unix)]
pub struct Bridge {
    dir: PathBuf,
    /// The MCP config naming this bridge, for Claude's one `--mcp-config` (claude::print_args).
    config: String,
    stopped: Arc<AtomicBool>,
    channel: Arc<Channel>,
    mission: String,
}
#[cfg(windows)]
pub struct Bridge {
    _config_file: super::windows_pipe::Config,
    config: String,
    stopped: super::windows_pipe::Stop,
    channel: Arc<Channel>,
    mission: String,
}
#[cfg(not(any(unix, windows)))]
pub struct Bridge {
    config: String,
}
impl Bridge {
    pub fn prepare(channel: Arc<Channel>, mission: &str, run: &str, cwd: &str, cancel: Arc<AtomicBool>) -> io::Result<Self> {
        Self::prepare_in(channel, mission, run, cwd, cancel, None)
    }

    /// The bridge for a run whose mode limits its writes: in Plan, `plans` is Claude Code's plans folder, and a
    /// file-writing tool is answered here with no card (`plan_write_answer`).
    #[cfg(unix)]
    pub fn prepare_in(
        channel: Arc<Channel>,
        mission: &str,
        run: &str,
        cwd: &str,
        cancel: Arc<AtomicBool>,
        plans: Option<PathBuf>,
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
                    let plans = plans.clone();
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
                            // Plan: a write goes to the plan file or nowhere, answered here with no card.
                            if let Some(answer) = plans.as_deref().and_then(|plans| plan_write_answer(plans, &folder, name, &v["input"])) {
                                return Some(answer);
                            }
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

    #[cfg(windows)]
    pub fn prepare_in(
        channel: Arc<Channel>, mission: &str, run: &str, cwd: &str,
        cancel: Arc<AtomicBool>, plans: Option<PathBuf>,
    ) -> io::Result<Self> {
        windows::prepare(channel, mission, run, cwd, cancel, plans)
    }

    #[cfg(not(any(unix, windows)))]
    pub fn prepare_in(
        _channel: Arc<Channel>,
        _mission: &str,
        _run: &str,
        _cwd: &str,
        _cancel: Arc<AtomicBool>,
        _plans: Option<PathBuf>,
    ) -> io::Result<Self> {
        Err(io::Error::other("Claude's permission bridge is unavailable on this platform."))
    }
}
impl Bridge {
    pub fn config(&self) -> &str {
        &self.config
    }
}
#[cfg(unix)]
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // The listener waits in `accept`: one connection of its own wakes it to see the flag (speed-3 row 5).
        crate::quiet_listener::wake_unix(&self.dir.join("host"));
        self.channel.release(&self.mission);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(windows)]
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.signal();
        self.channel.release(&self.mission);
        // Config's own Drop removes only its fresh private file and directory.
    }
}

#[cfg(windows)]
#[path = "permission_bridge_windows.rs"]
mod windows;

/// What Claude Code is told when, in Plan, it tries to write anywhere but its plan file.
pub const PLAN_WRITE_REFUSED: &str = "Plan mode changes nothing but the plan file. That write was refused and nothing was changed: put the change in the plan instead, and the person decides.";

/// The folder Claude Code keeps its plan files in for a run with this environment: its config folder's `plans`.
pub fn claude_plans_dir(launch_env: &[(&str, String)]) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    claude_plans_dir_for_home(launch_env, home.as_deref())
}

/// Use the caller's already resolved home. A named account's launch config
/// takes precedence. Do not discover another account/home in the bridge.
pub fn claude_plans_dir_for_home(launch_env: &[(&str, String)], home: Option<&Path>) -> Option<PathBuf> {
    let config = launch_env
        .iter()
        .find(|(k, v)| *k == "CLAUDE_CONFIG_DIR" && !v.is_empty())
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| home.filter(|h| !h.as_os_str().is_empty()).map(|h| h.join(".claude")))?;
    Some(config.join("plans"))
}


/// A path made absolute against `cwd` with `.` and `..` taken out by their names, then with every part that exists
/// resolved through its links, so a link out of a folder is seen for where it leads.
#[cfg(not(windows))]
fn resolved(path: &Path, cwd: &Path) -> PathBuf {
    let joined = if path.is_absolute() { path.to_path_buf() } else { cwd.join(path) };
    let mut lexical = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                lexical.pop();
            }
            Component::CurDir => {}
            other => lexical.push(other),
        }
    }
    // The longest part that exists, resolved; the rest (a file not written yet) kept by name.
    let mut existing = lexical.clone();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    while !existing.as_os_str().is_empty() {
        if let Ok(real) = existing.canonicalize() {
            return rest.iter().rev().fold(real, |at, name| at.join(name));
        }
        match existing.file_name() {
            Some(name) => rest.push(name.to_owned()),
            None => break,
        }
        existing.pop();
    }
    lexical
}

#[cfg(windows)]
fn windows_plan_path(path: &Path, cwd: &Path) -> Option<PathBuf> {
    use std::path::Prefix;
    // Device namespaces, ADS, and drive-relative/root-relative names
    // do not name a known ordinary plan file. A junction that resolves
    // elsewhere must be checked at its actual destination.
    let absolute = path.is_absolute();
    if path.components().any(|c| match c {
        Component::Prefix(p) => !absolute || !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
        Component::RootDir => !absolute,
        Component::ParentDir => false,
        Component::Normal(n) => !crate::store_windows_rules::valid_leaf(n),
        Component::CurDir => false,
    }) { return None; }
    let joined = if absolute { path.to_path_buf() } else { cwd.join(path) };
    if !joined.is_absolute() { return None; }
    crate::store::resolved(&joined).ok()
}

/// In Plan, Locust's answer to a file-writing tool with no card: allowed inside the plans folder, refused anywhere
/// else. `None` for every other tool, which is asked as usual.
pub fn plan_write_answer(plans: &Path, cwd: &str, tool: &str, input: &Value) -> Option<Value> {
    if !matches!(tool, "Write" | "Edit" | "MultiEdit" | "NotebookEdit") {
        return None;
    }
    let refused = json!({"behavior": "deny", "message": PLAN_WRITE_REFUSED});
    let target = input["file_path"].as_str().or_else(|| input["notebook_path"].as_str()).filter(|p| !p.is_empty());
    let Some(target) = target else { return Some(refused) };
    #[cfg(not(windows))]
    let (plans, target) = (resolved(plans, Path::new("/")), resolved(Path::new(target), Path::new(cwd)));
    #[cfg(windows)]
    let (Some(plans), Some(target)) = (windows_plan_path(plans, Path::new("")), windows_plan_path(Path::new(target), Path::new(cwd))) else {
        return Some(refused);
    };
    if target != plans && target.starts_with(&plans) {
        Some(json!({"behavior": "allow", "updatedInput": input}))
    } else {
        Some(refused)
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
        .join(if cfg!(windows) { "locust-native.exe" } else { "locust-native" });
    Ok(executable)
}

#[cfg(unix)]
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
    serve_from_with(input, out, |arguments| {
        #[cfg(unix)]
        {
            let mut stream = UnixStream::connect(socket)?;
            stream.set_read_timeout(Some(Duration::from_secs(600)))?;
            writeln!(stream, "{}", arguments)?;
            let mut answer = String::new(); BufReader::new(stream).take(262145).read_line(&mut answer)?;
            Ok(serde_json::from_str(&answer)?)
        }
        #[cfg(windows)]
        { windows::ask(socket, arguments) }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (socket, arguments);
            Err(io::Error::other("Claude's permission bridge is unavailable on this platform."))
        }
    })
}

fn serve_from_with(input: impl BufRead, out: &mut impl Write,
    mut ask: impl FnMut(&Value) -> io::Result<Value>) -> io::Result<()> {
    #[cfg(windows)]
    let lines = windows::bounded_lines(input);
    #[cfg(not(windows))]
    let lines = input.lines();
    for line in lines {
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
                    ask(&v["params"]["arguments"])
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
#[path = "claude_plan_write_tests.rs"]
mod claude_plan_write_tests;

// The permission bridge listens on a private Unix socket.
#[cfg(all(test, unix))]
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

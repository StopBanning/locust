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
                crate::quiet_listener::OnError::Pause(Duration::from_millis(50)),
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
                        let answer = answer_request(BufReader::new(&stream), |v| {
                            let name = v["tool_name"].as_str()?;
                            // Plan: a write goes to the plan file or nowhere, answered here with no card.
                            if let Some(answer) = plans.as_deref().and_then(|plans| plan_write_answer(plans, &folder, name, &v["input"])) {
                                return Some(answer);
                            }
                            let deadline = std::time::Instant::now() + APPROVAL_WAIT;
                            let ended = || end.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) || peer_closed(&stream);
                            let cancelled = || ended() || std::time::Instant::now() >= deadline;
                            let answer = ch.ask_claude(&rid, &mid, v["tool_use_id"].as_str().unwrap_or("permission"), name, &v["input"], &folder, &cancelled).ok();
                            settled(answer, ended(), std::time::Instant::now() >= deadline)
                        });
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
    let config = launch_env
        .iter()
        .find(|(k, v)| *k == "CLAUDE_CONFIG_DIR" && !v.is_empty())
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| crate::home_folder::path().map(|h| h.join(".claude")))?;
    Some(config.join("plans"))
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


/// Where a path leads as the system walks it: each part that exists is resolved through its links before the next one,
/// so `..` after a link climbs out of the folder the link leads to. A name that does not exist yet is kept. `None` when
/// a part cannot be told: a link to nothing (a write would make the file it names), or a folder that cannot be read.
#[cfg(not(windows))]
fn walked(path: &Path) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                at.pop();
            }
            Component::CurDir => {}
            other => {
                at.push(other);
                match at.canonicalize() {
                    Ok(real) => at = real,
                    Err(_) if std::fs::symlink_metadata(&at).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) => {}
                    Err(_) => return None,
                }
            }
        }
    }
    Some(at)
}

/// The two places a path can mean, against `cwd`: with `..` taken out by name first, as Claude Code reads it, and as the
/// system walks it. They differ only where a link stands before a `..`.
#[cfg(not(windows))]
fn resolved(path: &Path, cwd: &Path) -> Option<[PathBuf; 2]> {
    let joined = if path.is_absolute() { path.to_path_buf() } else { cwd.join(path) };
    let mut by_name = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                by_name.pop();
            }
            Component::CurDir => {}
            other => by_name.push(other),
        }
    }
    Some([walked(&by_name)?, walked(&joined)?])
}

#[cfg(windows)]
fn open_windows_plan_root(plans: &Path) -> io::Result<(PathBuf, std::fs::File)> {
    let local = crate::store_windows::preview_local_spelling(plans)?;
    let held = crate::store_windows::open_preview_root(&local)?;
    let actual = crate::store_windows::preview_final_path(&held)?;
    if !crate::store_windows::preview_path_matches(&local, &actual) {
        return Err(io::Error::other("Claude Code's plans folder could not be checked."));
    }
    Ok((local, held))
}

#[cfg(any(windows,test))]
fn plan_start_directory_answer(prefix:io::Result<bool>,derived_plans:bool)->bool{
    match prefix{
        Ok(true)=>true,
        // Only the derived Claude config's plans name may not exist yet.
        // Claude creates it, not the permission host. The actual Write
        // still opens the complete ordinary root (windows_plan_target).
        Ok(false)=>derived_plans,
        Err(_)=>false,
    }
}

#[cfg(windows)]
fn checked_windows_plan_root(plans: &Path) -> bool {
    let derived=plans.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.eq_ignore_ascii_case("plans"));
    plan_start_directory_answer(crate::store_windows::preview_directory_prefix(plans),derived)
}

#[cfg(test)]
#[test]
fn job252_plan_start_allows_only_existing_or_proven_missing_derived_directory(){
    assert!(plan_start_directory_answer(Ok(true),true));
    assert!(plan_start_directory_answer(Ok(true),false));
    assert!(plan_start_directory_answer(Ok(false),true));
    assert!(!plan_start_directory_answer(Ok(false),false));
    for code in [2,3,5,32,4395]{
        assert!(!plan_start_directory_answer(Err(io::Error::from_raw_os_error(code)),true));
    }
}

#[cfg(all(windows,test))]
thread_local! {
    static PLAN_DESCENTS: std::cell::RefCell<Vec<std::ffi::OsString>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(windows)]
fn windows_plan_relative(plans: &Path, path: &Path, cwd: &Path) -> Option<PathBuf> {
    use std::path::Prefix;
    let absolute = path.is_absolute();
    // Reject a drive-relative or root-relative name before joining it to cwd.
    if !absolute && path.components().any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
        return None;
    }
    let joined = if absolute { path.to_path_buf() } else { cwd.join(path) };
    if !joined.is_absolute() { return None; }
    let mut lexical = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::Prefix(p) if !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => return None,
            Component::Normal(n) if !crate::store_windows_rules::valid_leaf(n) => return None,
            Component::ParentDir => {
                // A lexical climb through the already checked plan root or
                // its ancestors is safe (plans/../plans/file). Never erase
                // an untrusted child which could itself be a junction.
                let before = crate::store_windows::preview_local_spelling(&lexical).ok()?;
                if !plans.starts_with(&before) { return None; }
                if !lexical.pop() { return None; }
            }
            Component::CurDir => {}
            other => lexical.push(other.as_os_str()),
        }
    }
    let normalized = crate::store_windows::preview_local_spelling(&lexical).ok()?;
    let relative = normalized.strip_prefix(plans).ok()?;
    (!relative.as_os_str().is_empty()).then(|| relative.to_path_buf())
}

#[cfg(windows)]
fn windows_plan_target(plans: &Path, path: &Path, cwd: &Path) -> bool {
    // Containment by ordinary local names before any untrusted disk lookup.
    let Ok(local) = crate::store_windows::preview_local_spelling(plans) else { return false; };
    let Some(relative) = windows_plan_relative(&local,path,cwd) else { return false; };
    let Ok((local,root)) = open_windows_plan_root(&local) else { return false; };
    let mut held = vec![root];
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else { return false; };
        #[cfg(test)]
        PLAN_DESCENTS.with(|seen|seen.borrow_mut().push(name.to_owned()));
        // The same checked-root primitive used by a local page. On Windows
        // it opens only this one name from a held directory, OPEN_REPARSE /
        // OBJ_DONT_REPARSE, rejects the tag and checks the actual opened name.
        match crate::page_preview::open_beneath(held.last().unwrap(),Path::new(name)) {
            Ok(next) => {
                let Ok(meta) = next.metadata() else {return false;};
                if (parts.peek().is_some() && !meta.is_dir()) || (parts.peek().is_none() && !meta.is_file()) {
                    return false;
                }
                held.push(next);
            }
            // A genuinely missing ordinary name under the checked held
            // parent is safe to propose. All remaining names were validated
            // above; do not look beneath a missing component.
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(_) => return false,
        }
    }
    crate::store_windows::preview_root_matches(&local,&held[0])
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
    let allowed = {
        match (walked(plans), resolved(Path::new(target), Path::new(cwd))) {
            (Some(plans), Some(places)) => places.iter().all(|at| *at != plans && at.starts_with(&plans)),
            _ => false,
        }
    };
    #[cfg(windows)]
    let allowed = windows_plan_target(plans, Path::new(target), Path::new(cwd));
    if allowed {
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

/// How long a card waits for the person.
#[cfg(any(unix, windows))]
const APPROVAL_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// What Claude is told once a card is over: nothing when the run ended, that nobody answered when the wait ran out, or
/// the person's answer.
#[cfg(any(unix, windows))]
fn settled(answer: Option<Value>, ended: bool, late: bool) -> Option<Value> {
    match (ended, late) {
        (true, _) => None,
        (false, true) => Some(json!({"behavior":"deny","message":super::claude_events::NOBODY_ANSWERED})),
        (false, false) => answer,
    }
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

// The complete frame, including its ending newline, has the same 256 KiB
// limit as before. This is a transport refusal, not a permission decision.
#[cfg(any(unix, windows, test))]
const REQUEST_FRAME_LIMIT: usize = 256 * 1024;
use super::claude_events::TOO_LARGE_TO_ASK as REQUEST_TOO_LARGE;

#[derive(Debug)]
struct RequestTooLarge;
impl std::fmt::Display for RequestTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(REQUEST_TOO_LARGE) }
}
impl std::error::Error for RequestTooLarge {}

fn request_too_large_answer() -> Value {
    json!({"behavior":"deny","message":REQUEST_TOO_LARGE})
}
fn is_request_too_large(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|cause| cause.is::<RequestTooLarge>())
}

// Serialize exactly the existing compact JSON frame, with room for its newline.
// Stop at the boundary rather than allocating a second copy of an oversized
// request at the helper. This does not change which complete frames fit.
#[cfg(any(unix, windows, test))]
fn checked_request_frame(value: &Value) -> io::Result<Vec<u8>> {
    struct Frame { bytes: Vec<u8>, too_large: bool }
    impl Write for Frame {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > REQUEST_FRAME_LIMIT - 1 - self.bytes.len() {
                self.too_large = true;
                return Err(io::Error::other(RequestTooLarge));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    let mut frame = Frame { bytes: Vec::new(), too_large: false };
    let result = serde_json::to_writer(&mut frame, value);
    if frame.too_large { return Err(io::Error::other(RequestTooLarge)); }
    result?;
    frame.bytes.push(b'\n');
    Ok(frame.bytes)
}

// A failed read or malformed UTF-8/JSON retains the previous generic denial.
// A successfully read line beyond the existing cap has a distinct reason.
#[cfg(unix)]
fn read_request(input: impl BufRead) -> io::Result<Value> {
    let mut line = String::new();
    input.take((REQUEST_FRAME_LIMIT + 1) as u64).read_line(&mut line)?;
    if line.len() > REQUEST_FRAME_LIMIT { return Err(io::Error::other(RequestTooLarge)); }
    Ok(serde_json::from_str(&line)?)
}

#[cfg(unix)]
fn answer_request(input: impl BufRead, answer: impl FnOnce(Value) -> Option<Value>) -> Value {
    match read_request(input) {
        Err(error) if is_request_too_large(&error) => Some(request_too_large_answer()),
        Err(_) => None,
        Ok(request) => answer(request),
    }.unwrap_or_else(|| json!({"behavior":"deny","message":"Locust could not ask you: the run ended or the request was invalid."}))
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
            let frame = checked_request_frame(arguments)?;
            let mut stream = UnixStream::connect(socket)?;
            // A little longer than the card waits, so that what it says about the wait is what Claude hears.
            stream.set_read_timeout(Some(APPROVAL_WAIT + Duration::from_secs(10)))?;
            stream.write_all(&frame)?;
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
        // A blank or broken line is passed over, as Electron does: the questions after it are still asked.
        let Ok(v) = serde_json::from_str::<Value>(&line?) else { continue };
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
                })().unwrap_or_else(|error| {
                    if is_request_too_large(&error) { request_too_large_answer() }
                    else { json!({"behavior":"deny","message":"Locust could not ask you: the window is not reachable."}) }
                });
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
mod job258_size_tests {
    use super::*;
    use std::io::Cursor;

    fn argument_with_frame_size(size: usize) -> Value {
        let mut value = json!({"tool_name":"fixture","input":{"text":""}});
        let overhead = format!("{value}\n").len();
        value["input"]["text"] = json!("x".repeat(size - overhead));
        value
    }

    #[test]
    fn job258_size_refusal_at_the_existing_wire_boundary() {
        let fits = argument_with_frame_size(REQUEST_FRAME_LIMIT);
        let frame = checked_request_frame(&fits).unwrap();
        assert_eq!(frame.len(), 256 * 1024);
        assert_eq!(frame, format!("{fits}\n").into_bytes());
        let large = argument_with_frame_size(REQUEST_FRAME_LIMIT + 1);
        assert!(is_request_too_large(&checked_request_frame(&large).unwrap_err()));
    }

    #[test]
    fn job258_permission_helper_preserves_the_too_large_reason_not_generic_errors() {
        // The MCP envelope itself fits Windows' existing separate stdin limit.
        // Use a synthetic local ask closure: no socket, pipe, card or real tool.
        let call = json!({"jsonrpc":"2.0","id":42,"method":"tools/call",
            "params":{"name":"approve","arguments":{"tool_name":"fixture","input":{}}}});
        let line = format!("{call}\n");
        for too_large in [true, false] {
            let mut output = Vec::new();
            serve_from_with(line.as_bytes(), &mut output, |_| {
                if too_large {
                    checked_request_frame(&argument_with_frame_size(REQUEST_FRAME_LIMIT + 1))?;
                    panic!("oversized request must not proceed")
                }
                Err(io::Error::other("Permission request was too large."))
            }).unwrap();
            let response: Value = serde_json::from_slice(&output).unwrap();
            let answer: Value = serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(response["id"], 42);
            assert_eq!(answer["behavior"], "deny");
            assert_eq!(answer["message"], if too_large { REQUEST_TOO_LARGE } else { "Locust could not ask you: the window is not reachable." });
        }
    }

    #[cfg(unix)]
    #[test]
    fn job258_host_keeps_oversized_frames_out_of_the_request_reader() {
        let fits = argument_with_frame_size(REQUEST_FRAME_LIMIT);
        assert_eq!(read_request(Cursor::new(format!("{fits}\n"))).unwrap(), fits);
        let large = argument_with_frame_size(REQUEST_FRAME_LIMIT + 1);
        let mut input = Cursor::new(format!("{large}\n").into_bytes());
        let response = answer_request(&mut input, |_| panic!("oversized request reached the answer callback"));
        assert_eq!(response["behavior"], "deny");
        assert_eq!(response["message"], REQUEST_TOO_LARGE);
        assert_eq!(input.position() as usize, REQUEST_FRAME_LIMIT + 1);
        for malformed in [&b"{broken}\n"[..], &[0xff,b'\n'][..]] {
            let response = answer_request(Cursor::new(malformed), |_| panic!("malformed request reached the answer callback"));
            assert_eq!(response["behavior"], "deny");
            assert_eq!(response["message"], "Locust could not ask you: the run ended or the request was invalid.");
        }
    }
}

#[cfg(test)]
#[path = "claude_plan_write_tests.rs"]
mod claude_plan_write_tests;

// The permission bridge listens on a private Unix socket.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::approval::{Answer, Decision};

    #[test]
    fn job258_permission_helper_says_why_a_large_change_was_refused() {
        let call = json!({"jsonrpc":"2.0","id":17,"method":"tools/call","params":{
            "name":"approve","arguments":{"tool_name":"fixture","input":{"text":"x".repeat(256 * 1024)}}}});
        let line = format!("{call}\n");
        let mut output = Vec::new();
        // Empty path cannot connect to a permission host. There is no
        // running tool and no permission decision in this local fixture.
        serve_from(line.as_bytes(), &mut output, "").unwrap();
        let reply: Value = serde_json::from_slice(&output).unwrap();
        let answer: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(reply["id"], 17);
        assert_eq!(answer["behavior"], "deny");
        assert_eq!(answer["message"], "Locust could not ask about this: it was too large to show, so it did not run. Do it in smaller parts.");
    }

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
    /// One line that is not a message used to end the helper, and with it every later question of the turn.
    #[test]
    fn a_broken_line_does_not_end_the_questions_after_it() {
        let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "approve", "arguments": {"tool_name": "Write", "input": {}}}});
        let input = format!("\n{{oops\n{call}\n");
        let mut out = Vec::new();
        let mut asked = 0;
        serve_from_with(input.as_bytes(), &mut out, |_| {
            asked += 1;
            Ok(json!({"behavior": "allow"}))
        })
        .unwrap();
        let answered: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!((asked, &answered["id"]), (1, &json!(7)));
    }

    #[test]
    fn a_card_nobody_answered_says_so_and_not_that_the_run_ended() {
        let yes = json!({"behavior": "allow"});
        assert_eq!(settled(Some(yes.clone()), false, false), Some(yes.clone()));
        assert_eq!(settled(None, false, true).unwrap()["message"], super::super::claude_events::NOBODY_ANSWERED);
        assert_eq!(APPROVAL_WAIT.as_secs(), 10 * 60, "the words name the wait");
        assert_eq!(settled(Some(yes), true, true), None);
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

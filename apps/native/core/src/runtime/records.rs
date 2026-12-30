//! process-runner.ts's transport rules for a runtime that writes one JSON record per line: how large a record may be,
//! what stands in for one that is not carried, how many may wait unread, what of the machine's environment a child
//! sees, and what of its stderr is kept. The drivers keep their own protocols; these are the limits they share.
use std::{
    ffi::OsString,
    io::Read,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

/// process-runner.ts maxRecordBytes: an ordinary record past this is skipped, and the run carries on.
pub const MAX_RECORD_BYTES: usize = 256 * 1024;
/// maxResultRecordBytes: a turn's `result` repeats the whole answer, so it gets a larger cap of its own.
pub const MAX_RESULT_RECORD_BYTES: usize = 8 * 1024 * 1024;
/// maxQueuedRecords. It was 64 (and 256 here): a fast runtime pushes more than that while one batch is written, and a
/// run was stopped for being productive (measured 2026-09-08). Overflow stays fatal: it means an unknown hole.
pub const MAX_QUEUED_RECORDS: usize = 2_048;
/// maxStderrBytes: what is kept of a child's stderr; the rest is counted, never held.
pub const MAX_STDERR_BYTES: usize = 64 * 1024;
/// cancellationGraceMs, terminationConfirmationMs, lingerAfterResultMs.
pub const CANCELLATION_GRACE: Duration = Duration::from_millis(1_500);
pub const TERMINATION_CONFIRMATION: Duration = Duration::from_millis(2_000);
pub const LINGER_AFTER_RESULT: Duration = Duration::from_secs(60);
/// Said when the queue overflowed (claude-events.ts finish, outputLimitExceeded).
pub const OUTPUT_LIMIT_MESSAGE: &str = "Claude Code sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";

/// RUNTIME_ENVIRONMENT_ALLOWLIST: executable resolution, account homes, temporary files, locale, proxies and TLS
/// roots. Provider keys, the app's own variables and anything else on the machine are not passed on.
pub const ENVIRONMENT_ALLOWLIST: &[&str] = &[
    "APPDATA",
    "CLAUDE_CONFIG_DIR",
    "COMSPEC",
    "CODEX_HOME",
    "HOME",
    "HOMEDRIVE",
    "HOMEPATH",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "LANG",
    "LC_ALL",
    "LOCALAPPDATA",
    "LOGNAME",
    "NODE_EXTRA_CA_CERTS",
    "NO_COLOR",
    "NODEFAULTCURRENTDIRECTORYINEXEPATH",
    "NO_PROXY",
    "PATH",
    "PATHEXT",
    "SHELL",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "USER",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
];

/// Windows' executable-search switch, set by Electron before its first import.
#[cfg(any(windows, test))]
pub(crate) fn cwd_search_switch(windows: bool) -> Option<(&'static str, &'static str)> {
    windows.then_some(("NoDefaultCurrentDirectoryInExePath", "1"))
}

/// Set before any program starts or reduced child environment is made.
/// Windows makes this environment variable's presence disable the implicit
/// current-directory search in NeedCurrentDirectoryForExePathW. Not a PATH edit.
pub fn refuse_executables_from_the_working_folder() {
    #[cfg(windows)]
    if let Some((name, value)) = cwd_search_switch(true) {
        // SAFETY: this is called as the first step of main. On Windows
        // environment mutation is thread-safe even without that constraint.
        unsafe { std::env::set_var(name, value); }
    }
}

/// How one run is bounded; `Limits::default()` is Electron's.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_record_bytes: usize,
    pub max_result_record_bytes: usize,
    pub max_queued_records: usize,
    pub max_stderr_bytes: usize,
    pub cancellation_grace: Duration,
    pub termination_confirmation: Duration,
    pub linger_after_result: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_record_bytes: MAX_RECORD_BYTES,
            max_result_record_bytes: MAX_RESULT_RECORD_BYTES,
            max_queued_records: MAX_QUEUED_RECORDS,
            max_stderr_bytes: MAX_STDERR_BYTES,
            cancellation_grace: CANCELLATION_GRACE,
            termination_confirmation: TERMINATION_CONFIRMATION,
            linger_after_result: LINGER_AFTER_RESULT,
        }
    }
}

/// minimalEnvironment then `{...environment, ...spec.env}`: of the machine's variables only the allowlisted ones (by
/// upper-case name), with the spec's own on top, where nothing on the machine can undo them.
pub fn child_environment(
    machine: impl IntoIterator<Item = (OsString, OsString)>,
    spec: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    let mut out: Vec<(OsString, OsString)> = machine
        .into_iter()
        .filter(|(k, _)| {
            let upper = k.to_string_lossy().to_ascii_uppercase();
            ENVIRONMENT_ALLOWLIST.contains(&upper.as_str())
        })
        .collect();
    for (k, v) in spec {
        out.retain(|(have, _)| have != k);
        out.push((k.clone(), v.clone()));
    }
    out
}

/// Give `command` only the allowlisted environment: what it sets itself stays and wins; what it removes stays removed.
pub fn keep_allowlisted_environment(command: &mut Command) {
    let mut spec = Vec::new();
    let mut removed = Vec::new();
    for (k, v) in command.get_envs() {
        match v {
            Some(v) => spec.push((k.to_owned(), v.to_owned())),
            None => removed.push(k.to_owned()),
        }
    }
    let kept = child_environment(std::env::vars_os(), &spec);
    command.env_clear();
    for (k, v) in kept {
        if !removed.contains(&k) {
            command.env(k, v);
        }
    }
}

/// startsAsTurnResult: from its first 64 bytes alone, whether a line is a turn's `result` record. Read from the start
/// because the line may be too long to hold whole.
pub fn starts_as_turn_result(line: &[u8]) -> bool {
    let head = &line[..line.len().min(64)];
    let mut at = 0;
    let space = |at: &mut usize| {
        while head.get(*at).is_some_and(|b| b.is_ascii_whitespace()) {
            *at += 1;
        }
    };
    let take = |at: &mut usize, word: &[u8]| {
        if head[*at..].starts_with(word) {
            *at += word.len();
            true
        } else {
            false
        }
    };
    space(&mut at);
    if !take(&mut at, b"{") {
        return false;
    }
    space(&mut at);
    if !take(&mut at, b"\"type\"") {
        return false;
    }
    space(&mut at);
    if !take(&mut at, b":") {
        return false;
    }
    space(&mut at);
    if !take(&mut at, b"\"result\"") {
        return false;
    }
    space(&mut at);
    matches!(head.get(at), Some(b',' | b'}'))
}

/// isTurnResult: a whole record whose type is `result`, not text that mentions one.
pub fn is_turn_result(raw: &str) -> bool {
    raw.contains("\"result\"")
        && serde_json::from_str::<serde_json::Value>(raw).is_ok_and(|v| v["type"] == "result")
}

#[cfg(test)]
thread_local! {
    /// Bytes `Lines` looked at for a line end or moved, on this thread: tests count work, never time it.
    static LINE_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn line_steps() -> usize {
    LINE_STEPS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn step(n: usize) {
    LINE_STEPS.with(|s| s.set(s.get() + n));
}

#[cfg(not(test))]
fn step(_: usize) {}

/// What one stretch of stdout came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// A whole record within its cap, as the runtime wrote it (no line end).
    Record(String),
    /// A record too large to carry: its first bytes (for a stand-in), its size (at least what was held), and whether
    /// it began as the turn's result, which still ends the turn.
    Dropped { head: String, bytes: usize, ends_turn: bool },
}

/// acceptStdout: splits bytes into records at line ends. A character split across reads is whole by the time its line
/// is; `\r\n` and blank lines are read as Electron reads them. A line past its cap is dropped and counted once, and
/// the rest of it is skipped up to its line end, so a tail is never read as a record of its own.
#[derive(Debug)]
pub struct Lines {
    held: Vec<u8>,
    skipping: bool,
    max_record: usize,
    max_result: usize,
    pub dropped: usize,
}
impl Lines {
    pub fn new(limits: &Limits) -> Self {
        Self {
            held: Vec::new(),
            skipping: false,
            max_record: limits.max_record_bytes,
            max_result: limits.max_result_record_bytes.max(limits.max_record_bytes),
            dropped: 0,
        }
    }
    fn cap_for(&self, line: &[u8]) -> usize {
        if starts_as_turn_result(line) { self.max_result } else { self.max_record }
    }
    fn emit(&mut self, line: &[u8], out: &mut Vec<Piece>) {
        if line.is_empty() {
            return;
        }
        if line.len() > self.cap_for(line) {
            self.dropped += 1;
            out.push(dropped(line, line.len()));
            return;
        }
        out.push(Piece::Record(String::from_utf8_lossy(line).into_owned()));
    }
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Piece> {
        let mut out = Vec::new();
        // Only the new bytes are searched for a line end (what was held has none), and the lines are cut from the
        // front once per read, not once per line.
        let mut held = std::mem::take(&mut self.held);
        let mut from = held.len();
        held.extend_from_slice(bytes);
        let mut start = 0;
        while let Some(at) = held[from..].iter().position(|b| *b == b'\n') {
            let end = from + at;
            step(at + 1);
            let mut line = &held[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            if self.skipping {
                self.skipping = false;
            } else {
                self.emit(line, &mut out);
            }
            start = end + 1;
            from = start;
        }
        step(held.len() - from);
        // What follows the last line end (all of it from this read) moves to the front once.
        if start > 0 {
            step(held.len() - start);
            held.drain(..start);
        }
        self.held = held;
        if self.held.len() > self.cap_for(&self.held) {
            let held = std::mem::take(&mut self.held);
            if !self.skipping {
                self.skipping = true;
                self.dropped += 1;
                out.push(dropped(&held, held.len()));
            }
        }
        out
    }
    /// The stream ended: a last line with no line end is a record, unless its head was already dropped.
    pub fn end(&mut self) -> Vec<Piece> {
        let mut out = Vec::new();
        let mut held = std::mem::take(&mut self.held);
        if held.last() == Some(&b'\r') {
            held.pop();
        }
        if !self.skipping {
            self.emit(&held, &mut out);
        }
        self.skipping = false;
        out
    }
}

fn dropped(line: &[u8], bytes: usize) -> Piece {
    let head = &line[..line.len().min(65_536)];
    Piece::Dropped {
        head: String::from_utf8_lossy(head).into_owned(),
        bytes,
        ends_turn: starts_as_turn_result(line),
    }
}

/// standInFor: what takes a dropped record's place for a runtime that asked: its size, its type and the calls its
/// first 4 KB name, and none of its content.
/// The record a line read as that is not a JSON object (claude-events.ts accept): a stand-in the normalizer says as a
/// `claude.malformed_record` diagnostic, the line kept as scrubbed text, and the run reads on.
pub const MALFORMED_RECORD: &str = "locust.malformed_record";

/// A Claude stream-json line as the runtime hands it on: the record it parses to, or, for a line that did not parse
/// or parsed to something other than an object, the stand-in above with the line and why.
pub fn claude_record(raw: &str) -> serde_json::Value {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(value) if value.is_object() => value,
        Ok(_) => serde_json::json!({"type": MALFORMED_RECORD, "line": raw, "why": "A Claude record was not an object."}),
        Err(_) => serde_json::json!({"type": MALFORMED_RECORD, "line": raw, "why": "A Claude record could not be parsed."}),
    }
}

pub fn stand_in(head: &str, bytes: usize) -> serde_json::Value {
    super::cursor::oversized_stand_in(head, bytes).unwrap_or_else(|| serde_json::json!({"type": "locust.oversized", "bytes": bytes, "callIds": []}))
}

/// appendBounded: the first `limit` bytes of stderr, and how many arrived in all.
#[derive(Debug, Default)]
pub struct BoundedStderr {
    kept: Vec<u8>,
    total: usize,
    limit: usize,
    /// The pipe reached its end (or failed): nothing more will arrive.
    drained: bool,
}
impl BoundedStderr {
    pub(crate) fn ignored() -> Self { Self { drained: true, ..Default::default() } }
    pub fn new(limit: usize) -> Self {
        Self { kept: Vec::new(), total: 0, limit, drained: false }
    }
    pub fn push(&mut self, bytes: &[u8]) {
        self.total += bytes.len();
        let room = self.limit.saturating_sub(self.kept.len());
        self.kept.extend_from_slice(&bytes[..bytes.len().min(room)]);
    }
    /// What was kept, with the prompt redacted, and whether anything was cut.
    pub fn text(&self, prompt: &str) -> (String, bool) {
        (redact_prompt(&String::from_utf8_lossy(&self.kept), prompt), self.total > self.kept.len())
    }
}

/// Drain a child's stderr into a bounded capture (a pipe nobody drains stalls a chatty CLI).
pub fn capture_stderr(mut pipe: impl Read + Send + 'static, limit: usize) -> Arc<Mutex<BoundedStderr>> {
    let held = Arc::new(Mutex::new(BoundedStderr::new(limit)));
    let output = held.clone();
    std::thread::spawn(move || {
        let mut bytes = [0u8; 8192];
        while let Ok(n) = pipe.read(&mut bytes) {
            if n == 0 {
                break;
            }
            crate::invariants::lock(&output).push(&bytes[..n]);
        }
        crate::invariants::lock(&output).drained = true;
    });
    held
}

/// Wait, at most `limit`, for the stderr drain to reach the pipe's end, so a process that wrote its last words and
/// exited is read with them. The child's exit closes the pipe at once; the limit only covers a grandchild that kept
/// it open, which must not hold up the terminal event.
pub fn wait_for_stderr(held: &Arc<Mutex<BoundedStderr>>, limit: std::time::Duration) {
    let deadline = std::time::Instant::now() + limit;
    while !crate::invariants::lock(held).drained && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A runtime's stderr as its run's last event carries it: drained while it runs, the person's prompt taken out.
#[derive(Default)]
pub struct KeptStderr {
    held: Arc<Mutex<BoundedStderr>>,
    prompt: String,
}
impl KeptStderr {
    pub fn of(child: &mut std::process::Child) -> Self {
        let held = match child.stderr.take() {
            Some(pipe) => capture_stderr(pipe, MAX_STDERR_BYTES),
            // Spawned without the pipe: there is nothing to wait for.
            None => Arc::new(Mutex::new(BoundedStderr { drained: true, ..Default::default() })),
        };
        Self { held, prompt: String::new() }
    }
    pub fn hide(&mut self, prompt: &str) {
        self.prompt = prompt.to_owned();
    }
    /// What it said and whether that was cut, read to the pipe's end: a moment at most.
    pub fn said(&self) -> (String, bool) {
        wait_for_stderr(&self.held, Duration::from_secs(2));
        crate::invariants::lock(&self.held).text(&self.prompt)
    }
}

/// redactPrompt: the person's own words never ride out in a runtime's stderr.
pub fn redact_prompt(value: &str, prompt: &str) -> String {
    if prompt.is_empty() || !value.contains(prompt) {
        return value.to_owned();
    }
    value.replace(prompt, "[prompt redacted]")
}

/// A start that failed says which failure it was by the system's own code, and nothing else of the error (which can
/// carry a path or an argument).
pub fn launch_error(error: &std::io::Error) -> std::io::Error {
    let code = error.raw_os_error().and_then(errno_name);
    let message = match code {
        Some(code) => format!("Runtime process failed to start ({code})"),
        None => "Runtime process failed to start".to_owned(),
    };
    std::io::Error::new(error.kind(), message)
}

fn errno_name(code: i32) -> Option<&'static str> {
    #[cfg(unix)]
    {
        Some(match code {
            libc::ENOENT => "ENOENT",
            libc::EACCES => "EACCES",
            libc::ENOTDIR => "ENOTDIR",
            libc::EPERM => "EPERM",
            libc::ENOEXEC => "ENOEXEC",
            libc::E2BIG => "E2BIG",
            libc::EMFILE => "EMFILE",
            libc::ENOMEM => "ENOMEM",
            libc::EAGAIN => "EAGAIN",
            libc::ETXTBSY => "ETXTBSY",
            libc::ELOOP => "ELOOP",
            libc::ENAMETOOLONG => "ENAMETOOLONG",
            _ => return None,
        })
    }
    #[cfg(windows)]
    {Some(windows_launch_code(code))}
    #[cfg(not(any(unix,windows)))]
    {let _=code;None}
}

/// Names that Node/libuv exposes on the Windows spawn path. This is its
/// Windows system error translation, not a Unix errno integer table.
#[cfg(any(windows,test))]
fn windows_launch_code(code:i32)->&'static str{
    match code{
        // FILE_NOT_FOUND, PATH_NOT_FOUND, INVALID_DRIVE, INVALID_NAME,
        // MOD_NOT_FOUND, BAD_PATHNAME, DIRECTORY.
        2|3|15|123|126|161|267=>"ENOENT",
        // ACCESS_DENIED, PRIVILEGE_NOT_HELD.
        5|1314=>"EPERM",
        193=>"EFTYPE", // BAD_EXE_FORMAT
        87=>"EINVAL",
        4=>"EMFILE",
        8|14=>"ENOMEM",
        111|206=>"ENAMETOOLONG",
        _=>"UNKNOWN",
    }
}

/// A real launch that might already have begun remains uncertain. Never
/// discard the marker that prevents a fallback or repeat.
pub(super) fn owned_launch_error(error:std::io::Error)->std::io::Error{
    if super::process::startup_exit_unconfirmed(&error){error}else{launch_error(&error)}
}


/// requestTermination's clock: SIGINT first, SIGKILL after the grace period, and a run whose close never comes is
/// settled as unconfirmed once the confirmation window is over. A driver asks `due` on each poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Termination {
    /// Nothing to do yet.
    Wait,
    /// The grace period is over: end the tree.
    Force,
    /// The forced signal went unanswered for the whole window: settle without a close.
    Unconfirmed,
}
#[derive(Debug, Clone, Copy)]
pub struct Stopping {
    pub requested: std::time::Instant,
    pub forced: Option<std::time::Instant>,
}
impl Stopping {
    pub fn new(now: std::time::Instant) -> Self {
        Self { requested: now, forced: None }
    }
    pub fn due(&mut self, now: std::time::Instant, limits: &Limits) -> Termination {
        match self.forced {
            None if now.duration_since(self.requested) >= limits.cancellation_grace => {
                self.forced = Some(now);
                Termination::Force
            }
            Some(at) if now.duration_since(at) >= limits.termination_confirmation => Termination::Unconfirmed,
            _ => Termination::Wait,
        }
    }
}

#[cfg(test)]
#[path = "process_runner_tests.rs"]
mod process_runner_tests;

#[cfg(test)]
#[path = "a_result_too_large_tests.rs"]
mod a_result_too_large_tests;

#[cfg(test)]
mod planted_executable_tests {
    use super::*;

    #[test]
    fn job249_windows_search_switch_reaches_a_real_reduced_environment_child() {
        const CHILD: &str = "LOCUST_JOB249_SEARCH_SWITCH_CHILD";
        let stage = std::env::var(CHILD).ok();
        if stage.is_some() {
            assert_eq!(std::env::var("NoDefaultCurrentDirectoryInExePath").as_deref(), Ok("1"));
            if stage.as_deref() == Some("inner") { return; }
        }
        let mut c = Command::new(std::env::current_exe().unwrap());
        if stage.is_none() {
            assert!(cwd_search_switch(false).is_none(), "Unix startup changes nothing");
            let (k, v) = cwd_search_switch(true).expect("Windows' switch");
            c.env(k, v).env(CHILD, "outer");
        } else {
            // This child inherits the switch from the machine environment;
            // it is not in the child's own spec, so the allowlist is tested.
            c.env(CHILD, "inner");
            keep_allowlisted_environment(&mut c);
        }
        // No mutation of the test suite's global environment on Unix.
        c.args(["--exact", "runtime::records::planted_executable_tests::job249_windows_search_switch_reaches_a_real_reduced_environment_child", "--nocapture"]);
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"), "the child test actually ran");
    }

    // The cmd.exe search witness below does not prove what Rust's direct
    // Command::new("git") does. In a separate process, make the project
    // both the parent's cwd and the child's cwd; each possible git is
    // this same harmless test program, not a real git executable.
    #[cfg(windows)]
    #[test]
    fn job249_windows_direct_rust_git_uses_path_not_the_working_folder() {
        use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
        const STAGE:&str="LOCUST_JOB249_DIRECT_GIT_STAGE";
        const PROJECT:&str="LOCUST_JOB249_DIRECT_GIT_PROJECT";
        const TRUSTED:&str="LOCUST_JOB249_DIRECT_GIT_TRUSTED";
        const TEST:&str="runtime::records::planted_executable_tests::job249_windows_direct_rust_git_uses_path_not_the_working_folder";
        let stage=std::env::var(STAGE).ok();
        if stage.as_deref()==Some("git"){
            let expected=PathBuf::from(std::env::var_os(TRUSTED).unwrap()).join("git.exe");
            let actual=std::env::current_exe().unwrap();
            assert!(actual.canonicalize().unwrap()==expected.canonicalize().unwrap(),"the planted Git executable ran");
            return;
        }
        if stage.as_deref()==Some("outer"){
            let project=PathBuf::from(std::env::var_os(PROJECT).unwrap());
            let trusted=PathBuf::from(std::env::var_os(TRUSTED).unwrap());
            assert!(std::env::current_dir().unwrap().canonicalize().unwrap()==project.canonicalize().unwrap());
            assert!(std::env::var_os("PATH").as_deref()==Some(trusted.as_os_str()));
            // Rust 1.101.0 resolves both inherited and explicit child PATH
            // without implicitly searching cwd. Check both, with and without
            // the separate Windows shell-search switch.
            for explicit in [false,true] {
                let mut child=Command::new("git");
                child.current_dir(&project).env(STAGE,"git").args(["--exact",TEST,"--nocapture"]);
                if explicit{child.env("PATH",&trusted);}
                let answer=child.output().unwrap();
                assert!(answer.status.success(),"the direct Git stand-in failed");
                assert!(String::from_utf8_lossy(&answer.stdout).contains("1 passed"),"the known stand-in did not run");
            }
            return;
        }
        static NEXT:AtomicU64=AtomicU64::new(0);
        let root=std::env::temp_dir().join(format!("locust-direct-git-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        struct Fixture(PathBuf);
        impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let f=Fixture(root);
        let project=f.0.join("project");
        let trusted=f.0.join("trusted");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir(&trusted).unwrap();
        let me=std::env::current_exe().unwrap();
        // Inherited PATH is searched after executable/system directories.
        // Refuse to start this witness if any of those holds a real git.
        let system=PathBuf::from(std::env::var_os("SystemRoot").expect("Windows root"));
        for directory in [me.parent().unwrap(),system.as_path(),system.join("System32").as_path(),system.join("SysWOW64").as_path()]{
            assert!(!directory.join("git.exe").exists(),"another Git executable would make this fixture ambiguous");
        }
        fs::copy(&me,project.join("git.exe")).unwrap();
        fs::copy(&me,trusted.join("git.exe")).unwrap();
        for guard in [false,true]{
            let mut outer=Command::new(&me);
            outer.current_dir(&project).env("PATH",&trusted).env(PROJECT,&project).env(TRUSTED,&trusted)
                .env(STAGE,"outer").env_remove("NoDefaultCurrentDirectoryInExePath").args(["--exact",TEST,"--nocapture"]);
            if guard{let (key,value)=cwd_search_switch(true).unwrap();outer.env(key,value);}
            let answer=outer.output().unwrap();
            assert!(answer.status.success(),"the direct Git witness failed");
            assert!(String::from_utf8_lossy(&answer.stdout).contains("1 passed"),"the isolated witness did not run");
        }
    }

    // Electron's planted-git test uses Windows alone to witness its search
    // semantics. Both candidates here are harmless batch-file stand-ins.
    #[cfg(windows)]
    #[test]
    fn job249_windows_bare_git_skips_the_working_folders_planted_command() {
        let root = std::env::temp_dir().join(format!("locust-search-{}", crate::invariants::unique_nanos()));
        let project = root.join("project");
        let trusted = root.join("trusted bin");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&trusted).unwrap();
        let result = (|| {
            std::fs::write(project.join("git.cmd"), "@echo planted\r\n").unwrap();
            std::fs::write(trusted.join("git.cmd"), "@echo trusted\r\n").unwrap();
            let cmd = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("Windows root")).join("System32/cmd.exe");
            let run = |guard: bool| {
                let mut c = Command::new(&cmd);
                c.current_dir(&project).env("PATH", &trusted).env("PATHEXT", ".CMD")
                    .env_remove("NoDefaultCurrentDirectoryInExePath")
                    .args(["/d", "/c"]);
                // cmd parses the command tail in its own grammar, not the
                // normal Windows argv quoting of a single string argument.
                use std::os::windows::process::CommandExt;
                c.raw_arg("git --version");
                if guard {
                    let (k,v) = cwd_search_switch(true).unwrap();
                    c.env(k,v);
                }
                let out = c.output().unwrap();
                assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
                String::from_utf8_lossy(&out.stdout).trim().to_owned()
            };
            assert_eq!(run(false), "planted");
            assert_eq!(run(true), "trusted");
        })();
        let _ = std::fs::remove_dir_all(root);
        result
    }
}

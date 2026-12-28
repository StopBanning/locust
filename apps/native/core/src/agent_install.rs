//! Install an agent from its row (Electron `main/runtime-installer.ts`): run `npm install -g <package>`, exactly the
//! line the row shows, for someone who has nothing on their machine yet.
//!
//! What it is careful about, as Electron's is:
//!
//! - **It runs exactly the command the screen showed.** The line a person read and the arguments spawned come from one
//!   place ([`crate::agents::install_command`]), split from the same string.
//! - **One install at a time**, so a line of output belongs to one install.
//! - **A failure is classified, not dumped**: what happened and what to do, each a sentence, and the command stays on
//!   screen to run by hand.
//! - **A clean exit with nothing to run is detected**: the caller asks the machine again after npm says fine.
//! - Off Windows, a permission failure (npm's global folder is the system's) is tried once more into `~/.npm-global`,
//!   which the PATH Locust runs with already searches, and says so.
//!
//! Electron also carries an npm of its own for a machine with none. This app carries no Node: there, an agent whose maker
//! has an installer of its own is installed by that ([`Installer::install_by_maker`]), and the rest wait for npm.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How an install ended, in the shape the row draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// One sentence: what happened.
    pub what: String,
    /// One sentence: what to do about it.
    pub next: String,
    /// Whether looking again (Electron: restarting Locust) is the action, rather than running it again.
    pub restart: bool,
    /// The command to show when it is not the one that just failed (a permission failure's remedy).
    pub command: Option<String>,
}

pub type Outcome = Result<(), Failure>;

/// Run a command with its arguments, handing each printed line over as it arrives; how it ended and what it printed.
pub trait Run: Send + Sync {
    fn run(&self, command: &str, args: &[String], on_line: &mut dyn FnMut(&str)) -> (Option<i32>, String);
}

/// The most output kept. Bounded: this is not a terminal.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

fn matches(pattern: &'static str, text: &str) -> bool {
    crate::invariants::regex(pattern).is_match(text)
}

const NETWORK: &str = r"(?i)ENOTFOUND|EAI_AGAIN|ECONNREFUSED|ECONNRESET|ETIMEDOUT|network|getaddrinfo";
const PROXY: &str = r"(?i)407|proxy|tunneling socket|ERR_PROXY";
const PERMISSION: &str = r"(?i)EACCES|EPERM|permission denied|operation not permitted";
const IN_USE: &str = r"(?i)EBUSY|EPERM[^\n]{0,80}\b(?:rename|unlink|rmdir|scandir|open|copyfile)\b";
const PACKAGE: &str = r"(?i)E404|ETARGET|notarget|is not in this registry|No matching version";

fn failure(what: impl Into<String>, next: impl Into<String>) -> Failure {
    Failure { what: what.into(), next: next.into(), restart: false, command: None }
}

/// Read npm's own words and say which of the six this was. A proxy failure usually looks like a network one too, and
/// naming the proxy is the more useful, so it is asked first.
pub fn classify(package: &str, display_name: &str, output: &str, seconds: u64, platform: &str) -> Failure {
    let windows = platform == "windows";
    if matches(PROXY, output) {
        return failure("The npm registry refused the connection.", "If this machine uses a proxy, npm needs to be told about it. The command below works in a terminal that already has one configured.");
    }
    if matches(NETWORK, output) {
        return failure("npm could not reach the registry.", "Check this machine's connection and try again.");
    }
    if windows && matches(IN_USE, output) {
        return failure(
            format!("A running program is holding {display_name}'s files, so npm could not replace them."),
            format!("Close anything using {display_name} — a terminal running it, or a Locust mission on it — and try again."),
        );
    }
    if matches(PERMISSION, output) {
        let prefix = if windows { "%LOCALAPPDATA%\\npm-global" } else { "~/.npm-global" };
        return Failure {
            command: Some(format!("npm config set prefix \"{prefix}\"\nnpm install -g {package}")),
            ..failure(
                "npm could not write to its global folder.",
                format!("Point npm at a folder you own and install again. Add {prefix}{} to your PATH afterwards so Locust can find it.", if windows { "" } else { "/bin" }),
            )
        };
    }
    if matches(PACKAGE, output) {
        return failure(format!("npm could not install {package}."), "The package name may have changed. The command below is the one Locust would have run.");
    }
    failure(format!("npm stopped with an error after {seconds}s."), "Show the output below \u{2014} the last lines usually name the cause.")
}

const UNREACHED: &str = r"(?i)curl: \((?:5|6|7|28|35|52|55|56)\)|could not resolve|failed to connect|unreachable|timed out";

/// What went wrong in a maker's own installer, in the same shape. `line` is the one that ran, to try by hand.
fn classify_maker(line: &str, display_name: &str, output: &str, seconds: u64) -> Failure {
    let failed = |what: String, next: String| Failure { command: Some(line.to_owned()), ..failure(what, next) };
    if matches(r"(?i)\b407\b|proxy", output) {
        return failed(format!("{display_name}\u{2019}s installer was refused the connection."), "If this machine uses a proxy, the command below works in a terminal that already has one configured.".into());
    }
    if matches(UNREACHED, output) {
        return failed(format!("{display_name}\u{2019}s installer could not be reached."), "Check this machine's connection and try again.".into());
    }
    let last = output.lines().rev().map(str::trim).find(|line| !line.is_empty());
    failed(
        format!("{display_name}\u{2019}s installer stopped with an error after {seconds}s."),
        match last {
            Some(last) => format!("Its last words were: {}", last.chars().take(300).collect::<String>()),
            None => "Try again, or run the command below in a terminal.".into(),
        },
    )
}

/// A line as a terminal would leave it: no colours, and what a carriage return wrote over is gone.
fn as_drawn(line: &str) -> String {
    let line = crate::invariants::regex(r"\x1b\[[0-9;?]*[A-Za-z]").replace_all(line, "");
    line.trim_end().rsplit('\r').next().unwrap_or_default().trim().to_owned()
}

/// npm said fine and the command is still not there.
pub fn installed_but_not_found(display_name: &str) -> Failure {
    Failure {
        restart: true,
        ..failure(
            format!("{display_name} installed, but Locust still cannot find the command."),
            "It may need a new terminal session, or it may not be on this machine\u{2019}s PATH. Restart Locust and it will look again.",
        )
    }
}

/// The only shape an install argument may take: what an npm package or flag needs (`@ / . _ - :`), nothing a shell
/// reads as syntax. Nothing here goes through a shell, and every argument comes from a constant table today; this is
/// for the day one does not.
pub fn safe_to_spawn(token: &str) -> bool {
    matches(r"^[A-Za-z0-9@/._:-]+$", token)
}

fn is_version(v: &str) -> bool {
    matches(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?$", v)
}

pub struct Installer {
    run: Arc<dyn Run>,
    /// Whether the agent can now be found; asked only after a clean exit.
    now_installed: Box<dyn Fn(&str) -> bool + Send + Sync>,
    /// Off Windows: where an install goes when npm's global folder is not this user's (`~/.npm-global`, absolute).
    user_prefix: Option<String>,
    platform: &'static str,
    running: AtomicBool,
}

struct Running<'a>(&'a AtomicBool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Installer {
    pub fn new(run: Arc<dyn Run>, now_installed: Box<dyn Fn(&str) -> bool + Send + Sync>, user_prefix: Option<String>, platform: &'static str) -> Self {
        Installer { run, now_installed, user_prefix, platform, running: AtomicBool::new(false) }
    }

    /// True while an install runs; every other Install waits on it.
    pub fn busy(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn alone(&self) -> Result<Running<'_>, Failure> {
        if self.running.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err(failure("Another install is already running.", "Wait for it to finish, then try this one."));
        }
        Ok(Running(&self.running))
    }

    /// Install `id` with its maker's own installer, where npm cannot be run ([`crate::agents::maker_line`]).
    pub fn install_by_maker(&self, id: &str, display_name: &str, on_line: &mut dyn FnMut(&str)) -> Outcome {
        let Some(line) = crate::agents::maker_line(id) else {
            return Err(failure("That runtime does not install from a package manager.", "Its own page has the installer."));
        };
        let _running = self.alone()?;
        let started = std::time::Instant::now();
        // `pipefail`: a download that failed hands the shell nothing, which it runs without a word and calls a success.
        let args = ["-o", "pipefail", "-c", line].map(str::to_owned);
        let mut said = |line: &str| {
            let line = as_drawn(line);
            if !line.is_empty() { on_line(&line); }
        };
        let (code, output) = self.run.run("bash", &args, &mut said);
        if code != Some(0) {
            let seconds = started.elapsed().as_secs_f64().round().max(1.0) as u64;
            let output: String = output.lines().map(|line| as_drawn(line) + "\n").collect();
            return Err(classify_maker(line, display_name, &output, seconds));
        }
        if (self.now_installed)(id) { Ok(()) } else { Err(installed_but_not_found(display_name)) }
    }

    /// Install `id` (or, with `version`, that release over the one there), handing npm's lines to `on_line`.
    pub fn install(&self, id: &str, display_name: &str, version: Option<&str>, on_line: &mut dyn FnMut(&str)) -> Outcome {
        if let Some(v) = version
            && !is_version(v)
        {
            return Err(failure(format!("\"{v}\" is not a version Locust installs."), "Nothing was changed."));
        }
        let (Some(plain), Some(package)) = (crate::agents::install_command(id), crate::agents::install_package(id)) else {
            return Err(failure("That runtime does not install from a package manager.", "Its own page has the installer."));
        };
        let line = match version {
            Some(v) => format!("{plain}@{v}"),
            None => plain,
        };
        let _running = self.alone()?;
        let started = std::time::Instant::now();
        // Split from the same string the row showed, so the arguments and the line cannot drift apart.
        let mut words = line.split(' ').map(str::to_owned);
        let command = words.next().unwrap_or_else(|| "npm".into());
        let args: Vec<String> = words.collect();
        let (mut code, mut output) = self.run.run(&command, &args, on_line);
        // An exact update must not create a second installation behind the existing one on PATH.
        if code != Some(0)
            && version.is_none()
            && self.platform != "windows"
            && let Some(prefix) = self.user_prefix.as_deref().filter(|p| safe_to_spawn(p))
            && matches(PERMISSION, &output)
        {
            on_line(&format!("npm's global folder belongs to the system; installing into {prefix} instead."));
            let mut again = args.clone();
            again.extend(["--prefix".to_owned(), prefix.to_owned()]);
            (code, output) = self.run.run(&command, &again, on_line);
        }
        if code != Some(0) {
            let seconds = started.elapsed().as_secs_f64().round().max(1.0) as u64;
            return Err(classify(&package, display_name, &output, seconds, self.platform));
        }
        // A clean exit is not the same as something to run.
        if (self.now_installed)(id) { Ok(()) } else { Err(installed_but_not_found(display_name)) }
    }
}

/// The Windows install shell receives only the already checked install tokens;
/// its launcher path is the locators' absolute file, not another shell token.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
struct WindowsNpmPlan {
    file: String,
    args: Vec<String>,
    verbatim: bool,
}

#[cfg(any(windows, test))]
fn windows_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

#[cfg(any(windows, test))]
fn windows_npm_plan(launcher: &str, args: &[String], system_root: &str) -> Result<WindowsNpmPlan, String> {
    if let Some(bad) = args.iter().find(|arg| !safe_to_spawn(arg)) {
        return Err(format!("Locust would not run this install: {bad:?} contains characters a shell reads as syntax."));
    }
    let lower = launcher.to_ascii_lowercase();
    if !windows_absolute(launcher) || launcher.contains(['"', '\r', '\n', '\0']) {
        return Err("Locust could not find npm at an absolute path.".into());
    }
    if lower.ends_with(".exe") || lower.ends_with(".com") {
        return Ok(WindowsNpmPlan { file: launcher.to_owned(), args: args.to_vec(), verbatim: false });
    }
    // A percent expression is expanded even between cmd quotes. The path
    // need not pass the package-token regexp, but it must not be evaluable.
    if !lower.ends_with(".cmd") || launcher.contains(['%', '!']) || !windows_absolute(system_root) {
        return Err("Locust could not start npm safely through its Windows command launcher.".into());
    }
    let shell = format!("{}\\System32\\cmd.exe", system_root.trim_end_matches(['\\', '/']));
    // /s strips the outer quotes; the inner pair protects the discovered
    // filename (including spaces). /d skips AutoRun, /v:off disables
    // delayed expansion. The joined argv consists only of SAFE_ARGUMENT.
    let line = format!("/d /v:off /s /c \"\"{launcher}\" {}\"", args.join(" "));
    Ok(WindowsNpmPlan { file: shell, args: vec![line], verbatim: true })
}

#[cfg(windows)]
fn windows_npm_command(plan: &WindowsNpmPlan) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut child = std::process::Command::new(&plan.file);
    child.creation_flags(0x0800_0000); // CREATE_NO_WINDOW (Electron windowsHide)
    if plan.verbatim {
        for arg in &plan.args { child.raw_arg(arg); }
    } else {
        child.args(&plan.args);
    }
    child
}

/// A command ready to start: `npm` on Windows is a `.cmd` file, which only its checked launcher starts.
pub(crate) fn install_process(command: &str, args: &[String]) -> Result<std::process::Command, String> {
    #[cfg(windows)]
    if command == "npm" {
        // PATH only: the ordinary beyond-PATH npm-prefix fallback itself
        // asks npm, and must not be called merely to locate npm.
        let path = std::env::var_os("PATH").unwrap_or_default();
        let found = crate::runtime::discovery::find_beyond_path("npm", &path, || None)
            .map_err(|e| e.to_string())?;
        let launcher = found.to_str().ok_or("Locust could not read npm's path.")?;
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let plan = windows_npm_plan(launcher, args, &root)?;
        return Ok(windows_npm_command(&plan));
    }
    let mut child = std::process::Command::new(command);
    child.args(args);
    Ok(child)
}

/// npm on this machine, its lines handed over as they arrive. Direct on
/// Unix; on Windows a discovered npm.cmd needs the checked command launcher.
/// Refuses an argument shaped like shell syntax; a maker's own is known whole.
pub struct Npm;

impl Run for Npm {
    fn run(&self, command: &str, args: &[String], on_line: &mut dyn FnMut(&str)) -> (Option<i32>, String) {
        use std::io::{BufRead, BufReader};
        let makers = command == "bash" && matches!(args, [o, pipefail, c, line]
            if o == "-o" && pipefail == "pipefail" && c == "-c" && crate::agents::is_maker_line(line));
        if !makers && let Some(unsafe_token) = std::iter::once(command).chain(args.iter().map(String::as_str)).find(|t| !safe_to_spawn(t)) {
            return (None, format!("Locust would not run this install: {unsafe_token:?} contains characters a shell reads as syntax."));
        }
        if cfg!(test) {
            return (None, "no install runs in a test".into());
        }
        let mut process = match install_process(command, args) {
            Ok(process) => process,
            Err(why) => return (None, why),
        };
        let child = process.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => return (None, format!("{command} could not be started: {e}")),
        };
        // stderr on its own thread into a channel, stdout here: both reach on_line in the order they arrive.
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let readers: Vec<_> = [child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>)]
            .into_iter()
            .flatten()
            .map(|stream| {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(stream).lines().map_while(Result::ok) {
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                })
            })
            .collect();
        drop(tx);
        let mut output = String::new();
        for line in rx {
            if output.len() < MAX_OUTPUT_BYTES {
                output.push_str(&line);
                output.push('\n');
            }
            let said = line.trim();
            if !said.is_empty() {
                on_line(said);
            }
        }
        for r in readers {
            let _ = r.join();
        }
        match child.wait() {
            Ok(status) => (status.code(), output),
            Err(e) => (None, format!("{output}{e}")),
        }
    }
}

/// This machine's one installer: npm, `~/.npm-global` for a global folder that is the system's, and the agent's command
/// looked for again after npm says fine.
pub fn for_this_machine() -> &'static Installer {
    static ONE: std::sync::OnceLock<Installer> = std::sync::OnceLock::new();
    ONE.get_or_init(|| {
        let prefix = crate::home_folder::text().map(|home| format!("{home}/.npm-global"));
        let found = |id: &str| crate::agents::command_of(id).is_some_and(|c| crate::runtime::discovery::find_named(c).is_ok());
        Installer::new(Arc::new(Npm), Box::new(found), prefix, if cfg!(windows) { "windows" } else { std::env::consts::OS })
    })
}

#[cfg(test)]
#[path = "agent_install_tests.rs"]
mod tests;

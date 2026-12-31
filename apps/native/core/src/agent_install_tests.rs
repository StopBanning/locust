//! Electron's main/runtime-installer.test.ts: what a person sees when Install does not work, and that it runs the line
//! the row showed.
use super::*;
use std::sync::Mutex;
use std::sync::mpsc;

type Answer = (Option<i32>, String);

/// Answers each run in turn (the last one again once they run out), printing `lines` first; keeps what it was asked.
struct Fake {
    answers: Mutex<Vec<Answer>>,
    lines: Vec<String>,
    asked: Mutex<Vec<(String, Vec<String>)>>,
    /// When set, a run waits here until the test lets it go.
    hold: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Fake {
    fn new(answers: Vec<Answer>, lines: &[&str]) -> Arc<Fake> {
        Arc::new(Fake { answers: Mutex::new(answers), lines: lines.iter().map(|s| s.to_string()).collect(), asked: Mutex::new(vec![]), hold: Mutex::new(None) })
    }
    fn asked(&self) -> Vec<(String, Vec<String>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Run for Fake {
    fn run(&self, command: &str, args: &[String], on_line: &mut dyn FnMut(&str)) -> Answer {
        self.asked.lock().unwrap().push((command.to_owned(), args.to_vec()));
        if let Some(rx) = self.hold.lock().unwrap().take() {
            let _ = rx.recv();
        }
        for line in &self.lines {
            on_line(line);
        }
        let mut answers = self.answers.lock().unwrap();
        if answers.len() > 1 { answers.remove(0) } else { answers[0].clone() }
    }
}

fn installer(run: Arc<Fake>, found: bool, platform: &'static str, prefix: Option<&str>) -> Installer {
    Installer::new(run, Box::new(move |_| found), prefix.map(str::to_owned), platform)
}

fn ok(output: &str) -> Answer {
    (Some(0), output.into())
}

fn quiet(i: &Installer, id: &str) -> Outcome {
    i.install(id, "OpenCode", None, &mut |_| {})
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|s| s.to_string()).collect()
}

// ---- a global folder that is the system's (0.515) ----

const EACCES: &str = "npm ERR! code EACCES\nnpm ERR! Error: EACCES: permission denied, mkdir '/usr/local/lib/node_modules/opencode-ai'";

#[test]
fn off_windows_tries_once_more_into_the_persons_own_folder_and_says_so() {
    let run = Fake::new(vec![(Some(243), EACCES.into()), ok("added 1 package")], &[]);
    let i = installer(run.clone(), true, "macos", Some("/Users/ian/.npm-global"));
    let mut lines = vec![];
    assert_eq!(i.install("opencode", "OpenCode", None, &mut |l| lines.push(l.to_owned())), Ok(()));
    assert_eq!(run.asked()[1], ("npm".into(), strings(&["install", "-g", "opencode-ai", "--prefix", "/Users/ian/.npm-global"])));
    assert!(lines.contains(&"npm's global folder belongs to the system; installing into /Users/ian/.npm-global instead.".to_owned()));
}

#[test]
fn a_refused_exact_update_is_not_installed_to_a_second_prefix_and_called_current() {
    let run = Fake::new(vec![(Some(243), EACCES.into()), ok("added 1 package")], &[]);
    let i = installer(run.clone(), true, "macos", Some("/Users/fixture/.npm-global"));
    let said = i.install("codex", "Codex CLI", Some("0.168.0"), &mut |_| {}).unwrap_err();
    assert_eq!(said.what, "npm could not write to its global folder.");
    assert_eq!(run.asked(), vec![("npm".into(), strings(&["install", "-g", "@openai/codex@0.168.0"]))]);
}

#[test]
fn not_on_windows_where_a_permission_failure_is_a_lock_or_a_policy_and_not_for_any_other_failure() {
    let on_windows = Fake::new(vec![(Some(1), EACCES.into())], &[]);
    let _ = quiet(&installer(on_windows.clone(), true, "windows", Some("C:/x")), "opencode");
    assert_eq!(on_windows.asked().len(), 1);
    let other = Fake::new(vec![(Some(1), "npm ERR! 404 Not Found".into())], &[]);
    let _ = quiet(&installer(other.clone(), true, "macos", Some("/Users/ian/.npm-global")), "opencode");
    assert_eq!(other.asked().len(), 1);
}

#[test]
fn and_when_the_second_try_fails_too_it_says_what_the_first_said() {
    let run = Fake::new(vec![(Some(243), EACCES.into())], &[]);
    let said = quiet(&installer(run.clone(), true, "macos", Some("/Users/ian/.npm-global")), "opencode").unwrap_err();
    assert_eq!(run.asked().len(), 2);
    assert_eq!(said.what, "npm could not write to its global folder.");
}

// ---- running the install the screen showed ----

#[test]
fn runs_exactly_the_command_the_person_read_not_a_reconstruction_of_it() {
    let run = Fake::new(vec![ok("added 213 packages")], &[]);
    let _ = quiet(&installer(run.clone(), true, "macos", None), "opencode");
    assert_eq!(run.asked(), vec![("npm".to_owned(), strings(&["install", "-g", "opencode-ai"]))]);
    let shown = crate::agents::install_command("opencode").unwrap();
    let (command, args) = &run.asked()[0];
    assert_eq!(format!("{command} {}", args.join(" ")), shown, "the line on the row, word for word");
}

#[test]
fn an_update_installs_that_release_and_refuses_what_is_not_a_version() {
    let run = Fake::new(vec![ok("")], &[]);
    let i = installer(run.clone(), true, "macos", None);
    assert_eq!(i.install("codex", "Codex CLI", Some("0.168.0"), &mut |_| {}), Ok(()));
    assert_eq!(run.asked()[0].1, strings(&["install", "-g", "@openai/codex@0.168.0"]));
    let refused = i.install("codex", "Codex CLI", Some("latest; rm -rf ~"), &mut |_| {}).unwrap_err();
    assert_eq!((refused.what.as_str(), refused.next.as_str()), ("\"latest; rm -rf ~\" is not a version Locust installs.", "Nothing was changed."));
    assert_eq!(run.asked().len(), 1, "nothing ran");
}

#[test]
fn hands_every_line_npm_prints_to_the_screen_as_it_arrives() {
    struct Printing(Arc<Mutex<Vec<String>>>);

    impl Run for Printing {
        fn run(&self, _: &str, _: &[String], on_line: &mut dyn FnMut(&str)) -> Answer {
            on_line("npm warn deprecated x");
            assert_eq!(*self.0.lock().unwrap(), ["npm warn deprecated x"]);
            on_line("added 213 packages in 12s");
            assert_eq!(*self.0.lock().unwrap(), ["npm warn deprecated x", "added 213 packages in 12s"]);
            ok("")
        }
    }

    let seen = Arc::new(Mutex::new(vec![]));
    let installer = Installer::new(Arc::new(Printing(seen.clone())), Box::new(|_| true), None, "macos");
    let _ = installer.install("opencode", "OpenCode", None, &mut |line| seen.lock().unwrap().push(line.to_owned()));
    assert_eq!(*seen.lock().unwrap(), ["npm warn deprecated x", "added 213 packages in 12s"]);
}

#[test]
fn refuses_a_second_install_while_one_is_running() {
    let run = Fake::new(vec![ok("")], &[]);
    let (release, wait) = mpsc::channel();
    *run.hold.lock().unwrap() = Some(wait);
    let i = Arc::new(installer(run.clone(), true, "macos", None));
    let first = {
        let i = i.clone();
        std::thread::spawn(move || quiet(&i, "opencode"))
    };
    while run.asked().is_empty() {
        std::thread::yield_now();
    }
    assert!(i.busy());
    let second = i.install("claude", "Claude Code", None, &mut |_| {}).unwrap_err();
    assert!(second.what.contains("already running"));
    release.send(()).unwrap();
    assert_eq!(first.join().unwrap(), Ok(()));
    assert!(!i.busy());
}

#[test]
fn will_not_offer_to_install_something_that_does_not_come_from_a_package_manager() {
    let run = Fake::new(vec![ok("")], &[]);
    assert!(quiet(&installer(run.clone(), true, "macos", None), "cursor").is_err());
    assert!(run.asked().is_empty());
}

// ---- a clean exit is not the same as something to run ----

#[test]
fn says_so_when_npm_succeeded_and_the_command_still_is_not_there() {
    let said = quiet(&installer(Fake::new(vec![ok("added 1 package")], &[]), false, "macos", None), "opencode").unwrap_err();
    assert!(said.what.contains("still cannot find"));
    assert!(said.restart);
}

#[test]
fn reports_success_when_the_command_really_is_there_afterwards() {
    assert_eq!(quiet(&installer(Fake::new(vec![ok("added 1 package")], &[]), true, "macos", None), "opencode"), Ok(()));
}

// ---- the six ways an install fails, each said in a person's words ----

fn classified(output: &str) -> Failure {
    classify("opencode-ai", "OpenCode", output, 9, "macos")
}

#[test]
fn no_network() {
    assert!(classified("npm error code ENOTFOUND\nnpm error getaddrinfo ENOTFOUND registry.npmjs.org").what.contains("could not reach the registry"));
}

#[test]
fn a_proxy_refusing_which_also_looks_like_a_network_failure_and_is_not() {
    let seen = classified("npm error tunneling socket could not be established, statusCode=407\nECONNRESET");
    assert!(seen.what.contains("refused the connection"));
    assert!(seen.next.contains("proxy"));
}

#[test]
fn permissions() {
    assert!(classified("npm error code EACCES\nnpm error syscall mkdir").what.contains("global folder"));
}

#[test]
fn the_package_itself() {
    assert!(classified("npm error code E404\nnpm error 404 Not Found").what.contains("opencode-ai"));
}

#[test]
fn anything_else_with_the_elapsed_time_rather_than_a_guess_at_the_cause() {
    let seen = classified("npm error something nobody has seen before");
    assert!(seen.what.contains("9s"));
    assert!(seen.next.contains("output"));
}

#[test]
fn and_the_one_that_is_not_npms_fault_at_all() {
    let seen = installed_but_not_found("OpenCode");
    assert!(seen.what.contains("OpenCode installed"));
    assert!(seen.restart);
}

#[test]
fn a_file_held_open_on_windows_is_a_lock_not_a_permission() {
    let seen = classify("opencode-ai", "OpenCode", "npm error EBUSY: resource busy or locked, rename", 3, "windows");
    assert!(seen.what.contains("holding OpenCode's files"));
    assert_eq!(seen.next, "Close anything using OpenCode — a terminal running it, or a Locust mission on it — and try again.");
    assert!(classify("opencode-ai", "OpenCode", "npm error EBUSY: resource busy or locked, rename", 3, "macos").what.contains("stopped with an error"));
}

#[test]
fn every_failure_says_both_what_happened_and_what_to_do() {
    for output in ["ENOTFOUND", "407 proxy", "EACCES", "E404", "who knows"] {
        let seen = classified(output);
        assert!(seen.what.len() > 10 && seen.next.len() > 10, "{output}: {seen:?}");
    }
}

// ---- a permission failure offers the remedy, not a re-run of itself ----

fn eacces(platform: &str) -> Failure {
    classify("opencode-ai", "OpenCode", "npm ERR! code EACCES\nnpm ERR! syscall mkdir", 3, platform)
}

#[test]
fn sets_a_prefix_the_user_owns_then_installs() {
    let command = eacces("linux").command.unwrap();
    assert!(command.contains("npm config set prefix") && command.contains("~/.npm-global") && command.contains("npm install -g opencode-ai"));
}

#[test]
fn uses_a_windows_shaped_path_on_windows() {
    assert!(eacces("windows").command.unwrap().contains("%LOCALAPPDATA%"));
}

#[test]
fn says_to_put_it_on_path_because_installing_is_only_half_of_it() {
    assert!(eacces("linux").next.contains("PATH"));
}

#[test]
fn no_longer_tells_them_to_re_run_the_thing_that_just_failed() {
    assert!(!eacces("linux").next.to_lowercase().contains("terminal with permission"));
}

#[test]
fn leaves_every_other_failure_showing_the_command_locust_ran() {
    let offline = classify("opencode-ai", "OpenCode", "npm ERR! network request to https://registry.npmjs.org failed, reason: getaddrinfo ENOTFOUND", 2, "linux");
    assert_eq!(offline.command, None);
}

// ---- what may be handed to an install ----

#[test]
fn accepts_the_shapes_a_real_npm_install_needs() {
    for token in ["npm", "install", "-g", "opencode-ai", "@anthropic-ai/claude-code", "@openai/codex", "some.pkg_v2", "npm:alias@1.2.3"] {
        assert!(safe_to_spawn(token), "{token}");
    }
}

#[test]
fn refuses_every_character_a_shell_would_read_as_syntax() {
    for token in ["pkg; rm -rf /", "pkg && curl evil.sh", "pkg | tee out", "pkg $(whoami)", "pkg `whoami`", "pkg > file", "pkg\nnext-line", "pkg with space", "pkg'quoted'", "pkg\"quoted\"", ""] {
        assert!(!safe_to_spawn(token), "{token:?}");
    }
    let (code, said) = Npm.run("npm", &strings(&["install", "-g", "pkg; rm -rf /"]), &mut |_| {});
    assert_eq!(code, None);
    assert!(said.contains("characters a shell reads as syntax"));
}

#[test]
fn passes_every_install_line_the_app_can_actually_build_today() {
    for id in ["opencode", "claude", "codex", "copilot", "kilo"] {
        let line = crate::agents::install_command(id).unwrap_or_else(|| panic!("{id}"));
        for token in line.split(' ') {
            assert!(safe_to_spawn(token), "{id}: {token}");
        }
    }
}

#[test]
fn no_install_runs_in_a_test() {
    assert_eq!(Npm.run("npm", &strings(&["install", "-g", "opencode-ai"]), &mut |_| {}), (None, "no install runs in a test".to_owned()));
}

// ---- a maker's own installer, where there is no npm ---------------------------------------------------------------

#[cfg(not(windows))]
mod makers {
    use super::*;

    fn by_maker(answer: Answer, lines: &[&str], found: bool) -> (Outcome, Vec<(String, Vec<String>)>, Vec<String>) {
        let run = Fake::new(vec![answer], lines);
        let mut said = vec![];
        let outcome = installer(run.clone(), found, "macos", None).install_by_maker("claude", "Claude Code", &mut |line| said.push(line.to_owned()));
        (outcome, run.asked(), said)
    }

    #[test]
    fn runs_the_makers_line_whole_and_a_download_that_fails_fails_it() {
        let (outcome, asked, _) = by_maker(ok(""), &[], true);
        assert_eq!(outcome, Ok(()));
        assert_eq!(asked, [("bash".to_owned(), strings(&["-o", "pipefail", "-c", "curl -fsSL https://claude.ai/install.sh | bash"]))]);
        // What the option is for: without it the shell on the right, handed nothing, calls that a success.
        let ends = |options: &[&str]| std::process::Command::new("bash").args(options).args(["-c", "false | bash"]).status().unwrap().success();
        assert!(!ends(&["-o", "pipefail"]) && ends(&[]));
    }

    #[test]
    fn only_the_three_with_one_and_only_where_npm_is_not() {
        use crate::agents::{install_line, waits_for_npm};
        for id in ["claude", "codex", "opencode"] {
            assert!(install_line(id, true).unwrap().starts_with("npm install -g "), "{id}");
            assert!(install_line(id, false).unwrap().starts_with("curl -fsSL https://"), "{id}");
            assert!(!waits_for_npm(id, false) && !waits_for_npm(id, true));
        }
        for id in ["copilot", "kilo"] {
            assert_eq!(install_line(id, false), install_line(id, true), "{id}");
            assert!(waits_for_npm(id, false) && !waits_for_npm(id, true), "{id}");
        }
        assert!(!waits_for_npm("cursor", false), "its page has the installer, npm or not");
        let run = Fake::new(vec![ok("")], &[]);
        assert!(installer(run.clone(), true, "macos", None).install_by_maker("kilo", "Kilo", &mut |_| {}).is_err());
        assert!(run.asked().is_empty());
    }

    #[test]
    fn its_lines_are_shown_as_a_terminal_leaves_them() {
        let (_, _, said) = by_maker(ok(""), &["\u{1b}[0;2mInstalling \u{1b}[0mopencode", "\u{1b}[?25l", "#   3%\r### 40%\r##### 100%"], true);
        assert_eq!(said, ["Installing opencode", "##### 100%"]);
    }

    #[test]
    fn says_what_went_wrong_and_leaves_the_line_to_try() {
        let ended = |output: &str| by_maker((Some(1), output.into()), &[], false).0.unwrap_err();
        let away = ended("curl: (6) Could not resolve host: claude.ai\n");
        assert_eq!(away.what, "Claude Code\u{2019}s installer could not be reached.");
        assert_eq!(ended("curl: (56) Received HTTP code 407 from proxy after CONNECT\n").what, "Claude Code\u{2019}s installer was refused the connection.");
        let other = ended("==> Checking\n\u{1b}[31mChecksum verification failed\u{1b}[0m\n\n");
        assert_eq!(other.what, "Claude Code\u{2019}s installer stopped with an error after 1s.");
        assert_eq!(other.next, "Its last words were: Checksum verification failed");
        for failure in [away, other] {
            assert_eq!(failure.command.as_deref(), Some("curl -fsSL https://claude.ai/install.sh | bash"));
        }
        assert!(by_maker(ok(""), &[], false).0.unwrap_err().restart, "it ended well and there is nothing to run");
    }

    #[test]
    fn only_a_makers_whole_line_gets_past_the_shell_check() {
        let mine = |line: &str| Npm.run("bash", &strings(&["-o", "pipefail", "-c", line]), &mut |_| {}).1;
        assert_eq!(mine("curl -fsSL https://claude.ai/install.sh | bash"), "no install runs in a test");
        for other in ["curl -fsSL https://claude.ai/install.sh | bash; id", "curl -fsSL https://example.com/install.sh | bash"] {
            assert!(mine(other).contains("would not run this install"), "{other}");
        }
    }
}

// runtime-installer.ts:313–354: npm.cmd is a checked shell invocation,
// not a bare Command that splits the path at Program Files.
#[test]
fn job249_windows_npm_command_keeps_a_discovered_spaced_path_whole() {
    use crate::runtime::discovery::{self, Look};
    let env = |key: &str| match key {
        "PATH" => Some(r".;C:\Program Files\nodejs".to_owned()),
        "SystemRoot" => Some(r"C:\Windows".to_owned()),
        _ => None,
    };
    let exists = |p: &str| matches!(p, r"C:\Program Files\nodejs\npm.cmd" | r"C:\Windows\System32\cmd.exe" | "npm.cmd");
    let look = Look { windows: true, env: &env, is_executable: &exists, read_dir: &|_| vec![],
        read_file: &|_| None, npm_bin: &|| None };
    let found = discovery::locate("npm", &look).unwrap();
    assert_eq!(found.discovered, r"C:\Program Files\nodejs\npm.cmd");
    let args = strings(&["install", "-g", "@openai/codex"]);
    let plan = windows_npm_plan(found.program().unwrap(), &args, r"C:\Windows").unwrap();
    assert_eq!(plan.file, r"C:\Windows\System32\cmd.exe");
    assert!(plan.verbatim);
    assert_eq!(plan.args, vec![r#"/d /v:off /s /c ""C:\Program Files\nodejs\npm.cmd" install -g @openai/codex""#.to_owned()]);
    let native = windows_npm_plan(r"C:\Tools With Space\npm.exe", &args, r"C:\Windows").unwrap();
    assert_eq!(native.file, r"C:\Tools With Space\npm.exe");
    assert_eq!(native.args, args);
    assert!(!native.verbatim);
}

#[test]
fn job249_windows_npm_command_rejects_shell_tokens_and_untrusted_launcher_shapes() {
    let launcher = r"C:\Program Files\nodejs\npm.cmd";
    for bad in ["", "pkg & echo other", "pkg\nnext", "pkg\r", "pkg%PATH%", "pkg!PATH!", "pkg; other", "pkg quoted", "pkg|other", "pkg>out", "pkg\"quoted\""] {
        let err = windows_npm_plan(launcher, &strings(&["install", "-g", bad]), r"C:\Windows").unwrap_err();
        assert!(err.contains("contains characters a shell reads as syntax"), "{err}");
    }
    let args = strings(&["install", "-g", "@openai/codex"]);
    for bad in ["npm.cmd", r"relative\npm.cmd", r"C:relative\npm.cmd", r"C:\%PATH%\npm.cmd", r"C:\!TEMP!\npm.cmd", r"C:\tools\npm.ps1", "C:\\new\nline\\npm.cmd", "C:\\quoted\"\\npm.cmd"] {
        assert!(windows_npm_plan(bad, &args, r"C:\Windows").is_err(), "{bad}");
    }
    assert!(windows_npm_plan(launcher, &args, "relative").is_err());
}

// The actual OS parser can only be witnessed on Windows, and the shim is
// a local echo file, not npm and never a network install.
#[cfg(windows)]
#[test]
fn job249_windows_npm_cmd_in_a_spaced_folder_receives_the_tokens_whole() {
    let root = std::env::temp_dir().join(format!("locust npm fixture {}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("npm.cmd");
    std::fs::write(&file, "@echo off\r\necho %1^|%2^|%3\r\n").unwrap();
    let system = std::env::var("SystemRoot").unwrap();
    let plan = windows_npm_plan(file.to_str().unwrap(), &strings(&["install", "-g", "@openai/codex"]), &system).unwrap();
    let out = windows_npm_command(&plan).output().unwrap();
    let _ = std::fs::remove_dir_all(root);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "install|-g|@openai/codex");
}

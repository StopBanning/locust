//! Electron `main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts`, the cases Rust carries so far.
//! Expected words and values are Electron's (`shared/organization-policy.ts`, `main/organization-policy.ts`,
//! `main/terminal-folder.ts`).

use super::*;
use crate::org_policy::{PolicyState, parse_policy, terminal_refusal};
use serde_json::json;
use std::cell::RefCell;

fn state(policy: serde_json::Value) -> PolicyState {
    PolicyState {
        path: "/etc/locust/policy.json".into(),
        present: true,
        policy: policy.as_object().cloned().unwrap_or_default(),
        error: None,
    }
}

// a terminal owned by the person

// case: an organization terminal restriction refuses even a direct host request
#[test]
fn an_organization_terminal_restriction_refuses_even_a_direct_host_request() {
    let parsed = parse_policy(&json!({"terminal": false}), &mut |_| {}).expect("a policy");
    let off = PolicyState { policy: parsed, ..state(json!({})) };
    let dir = std::env::temp_dir().join(format!("locust-terminal-refused-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("started");
    let script = format!("touch {}", marker.display());
    let refused = Terminal::open_unless(terminal_refusal(Some(&off)), &dir, Path::new("/bin/sh"), &["-c", &script]).err().expect("refused");
    assert!(refused.contains("Set by your organization"), "{refused}");
    // Nothing was spawned.
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!marker.exists());
    let _ = std::fs::remove_dir_all(&dir);
    let wrong = parse_policy(&json!({"terminal": "false"}), &mut |_| {}).expect_err("refused");
    assert!(wrong.contains("terminal"), "{wrong}");
    assert_eq!(terminal_refusal(Some(&state(json!({"terminal": true})))), None);
    // The machine's own policy file, read where every terminal opens (check_policy), refuses the same way.
    let file = std::env::temp_dir().join(format!("locust-terminal-policy-{}.json", crate::invariants::unique_nanos()));
    std::fs::write(&file, r#"{"terminal": false}"#).unwrap();
    let refused = check_policy_at(&file.to_string_lossy()).expect_err("refused");
    std::fs::write(&file, r#"{"terminal": true}"#).unwrap();
    let allowed = check_policy_at(&file.to_string_lossy());
    let _ = std::fs::remove_file(&file);
    assert!(refused.contains("Set by your organization"), "{refused}");
    assert_eq!(allowed, Ok(()));
}

// case: an unrestricted terminal cannot bypass other organization restrictions
#[test]
fn an_unrestricted_terminal_cannot_bypass_other_organization_restrictions() {
    for policy in [json!({"highestMode": "ask"}), json!({"allowedAgents": []}), json!({"allowedModels": {}}), json!({"monthlyLimitUsd": 0})] {
        let refused = terminal_refusal(Some(&PolicyState { path: "/policy".into(), ..state(policy.clone()) })).unwrap_or_default();
        assert!(refused.contains("Set by your organization"), "{policy}: {refused}");
    }
    let broken = PolicyState { path: "/policy".into(), error: Some("Invalid organization policy".into()), ..state(json!({})) };
    assert_eq!(terminal_refusal(Some(&broken)).as_deref(), Some("Invalid organization policy"));
}

// a terminal's folder comes from Locust's own state

struct Options {
    mission: Option<String>,
    teammates: Vec<TerminalTeammate>,
    trees: Vec<(String, String)>,
    asked: RefCell<Vec<String>>,
}

fn options() -> Options {
    Options {
        mission: Some("ws_other".into()),
        teammates: vec![TerminalTeammate { teammate_id: "alice".into(), folder: None, worktree: true }],
        trees: vec![("alice".into(), "/conversation/.locust/worktrees/alice".into())],
        asked: RefCell::new(Vec::new()),
    }
}

fn folder(context: TerminalContext, o: &Options) -> Option<String> {
    terminal_folder(
        &context,
        &TerminalFolderFacts {
            current: &|| Some("/project".into()),
            mission: &|_| o.mission.clone(),
            folder_of: &|_| Some("/conversation".into()),
            owner_of: &|_| Some("alice".into()),
            teammates: &|| o.teammates.clone(),
            trees: &|root| {
                o.asked.borrow_mut().push(root.to_owned());
                o.trees.clone()
            },
        },
    )
}

fn mission(id: &str) -> TerminalContext {
    TerminalContext { mission_id: Some(id.into()), teammate_id: None }
}

#[test]
fn uses_the_current_project_before_a_first_message_and_a_conversations_own_worktree_afterwards() {
    let o = options();
    assert_eq!(folder(TerminalContext::default(), &o).as_deref(), Some("/project"));
    assert_eq!(folder(mission("mission_1"), &o).as_deref(), Some("/conversation/.locust/worktrees/alice"));
    assert_eq!(o.asked.borrow().last().map(String::as_str), Some("/conversation"));
    let no_worktree = Options { teammates: vec![TerminalTeammate { teammate_id: "alice".into(), folder: None, worktree: false }], ..options() };
    assert_eq!(folder(mission("mission_1"), &no_worktree).as_deref(), Some("/conversation"));
}

#[test]
fn refuses_unknown_conversations_teammates_and_worktrees_instead_of_guessing_a_folder() {
    assert_eq!(folder(mission("unknown"), &Options { mission: None, ..options() }), None);
    assert_eq!(folder(TerminalContext { mission_id: None, teammate_id: Some("unknown".into()) }, &options()), None);
    assert_eq!(folder(TerminalContext { mission_id: None, teammate_id: Some("alice".into()) }, &Options { trees: Vec::new(), ..options() }), None);
}

// Lane check: Electron `policyTerminalRefusal` refuses when `highestMode !== undefined && highestMode !== 'auto'`.
#[test]
fn a_highest_mode_of_auto_leaves_the_terminal_to_the_person_and_any_lower_one_refuses_it() {
    assert_eq!(terminal_refusal(Some(&state(json!({ "highestMode": "auto" })))), None);
    for lower in ["plan", "ask", "accept-edits", "approve-each"] {
        assert!(terminal_refusal(Some(&state(json!({ "highestMode": lower })))).is_some(), "{lower}");
    }
}

// case: closes Unix foreground and background descendants before ending their shell
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:26–34.
#[cfg(unix)]
#[test]
fn closes_foreground_and_background_descendants_before_the_owned_shell_group() {
    let mut signals = Vec::new();
    process::signal_terminal_tree(10, "10 1\n20 10\n30 20\n40 10\n99 1\ninvalid\n1 0",
        |target| { signals.push(target); true }, || panic!("a successful group signal does not use the PTY fallback"));
    assert_eq!(signals, [30, 40, 20, -10], "individual descendants, never an unrelated PID, go before the shell group");
}

// case: still ends a Unix shell when its process group has already gone
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:35–39.
#[cfg(unix)]
#[test]
fn the_owned_pty_closes_once_when_the_group_is_already_gone() {
    let mut fallback = 0;
    let mut signals = Vec::new();
    process::signal_terminal_tree(10, "", |target| { signals.push(target); false }, || fallback += 1);
    assert_eq!(signals, [-10], "try the exact owned group before the PTY handle");
    assert_eq!(fallback, 1, "ESRCH on the group must end the shell with its owned PTY handle");
}

// case: pauses a flooding shell and routes input and geometry only to a live tab
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:90–105.
#[cfg(unix)]
#[test]
fn terminal_input_and_geometry_only_reach_the_live_pty() {
    use std::io::{self, Write};
    use std::sync::{Arc, Mutex, mpsc};
    // A test-only fence goes down the same writer lane after the attempted
    // post-EOF input. Its acknowledgment proves all earlier packets drained;
    // closing the lane first could hide a wrongly admitted queued packet.
    const FENCE: &[u8] = b"writer fence";
    struct Trace(Arc<Mutex<Vec<u8>>>,mpsc::Sender<Vec<u8>>);
    impl Write for Trace {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if data != FENCE {crate::invariants::lock(&self.0).extend_from_slice(data);}
            self.1.send(data.to_vec()).unwrap();
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    super::terminal_frames::tests::a_flood_cannot_queue_more_than_a_frame_budget_and_releases_the_producer();
    let mut terminal = Terminal::open(&std::env::temp_dir(), Path::new("/bin/sh"), &["-c", "sleep 120"]).unwrap();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (landed,seen)=mpsc::channel();
    let ceiling=std::time::Duration::from_secs(30);
    terminal.writer.close();
    terminal.writer=InputPipe::start(Box::new(Trace(sent.clone(),landed)));
    terminal.input(b"\x03").unwrap();
    assert_eq!(seen.recv_timeout(ceiling).unwrap(),b"\x03","live input reaches the actual writer");
    terminal.resize(90, 30).unwrap();
    assert_eq!(crate::invariants::lock(&terminal.screen).screen().size(), (std::num::NonZero::new(30).unwrap(), std::num::NonZero::new(90).unwrap()));
    // Model the reader's real exit boundary; the fixture keeps the shell owned so Drop reaps it.
    terminal.eof.store(true, std::sync::atomic::Ordering::Release);
    terminal.input(b"after").unwrap();
    terminal.resize(80, 24).unwrap();
    terminal.writer.input(FENCE).unwrap();
    assert_eq!(seen.recv_timeout(ceiling).unwrap(),FENCE,"the post-EOF input did not precede the writer fence");
    assert_eq!(*crate::invariants::lock(&sent), b"\x03", "no input is forwarded after the reader ends");
    assert_eq!(crate::invariants::lock(&terminal.screen).screen().size(), (std::num::NonZero::new(30).unwrap(), std::num::NonZero::new(90).unwrap()), "no resize is forwarded after the reader ends");
}

// Electron: apps/desktop/src/main/terminal-host.ts:14-52 and the-terminal-lists-wsl-by-distribution.test.ts:14-35.
#[test]
fn windows_shells_match_electron_names_order_arguments_and_wsl_distributions() {
    let reg = |names: &[&str]| -> String {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                format!(
                    "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{{guid-{i}}}\r\n    DistributionName    REG_SZ    {name}\r\n    BasePath    REG_SZ    C:\\Users\\person\\AppData\\Local\\Packages\\distro"
                )
            })
            .collect::<Vec<_>>()
            .join("\r\n\r\n")
    };
    let present = [
        "C:\\Windows\\System32",
        "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
        "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
        "C:\\Windows\\System32\\cmd.exe",
        "C:\\Tools\\Git\\cmd\\git.exe",
        "C:\\Tools\\Git\\bin\\bash.exe",
    ];
    let env = |key: &str| match key {
        "Path" => Some("relative;C:\\Tools\\Git\\cmd".to_owned()),
        "ProgramFiles" => Some("C:\\Program Files".to_owned()),
        _ => None,
    };
    let reg_out = reg(&["Ubuntu", "Debian", "My Distro 22.04", "Ubuntu"]);
    let shells = terminal_shells_with(
        "win32",
        &env,
        &|p| present.contains(&p),
        &|reg_exe| {
            assert_eq!(reg_exe, "C:\\Windows\\System32\\reg.exe");
            Ok(reg_out.clone())
        },
    );
    let summary: Vec<(&str, &str, String, Vec<String>)> = shells
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str(), s.file.to_string_lossy().into_owned(), s.args.clone()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("pwsh", "PowerShell 7", "C:\\Program Files\\PowerShell\\7\\pwsh.exe".into(), vec!["-NoLogo".into()]),
            ("powershell", "Windows PowerShell", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe".into(), vec!["-NoLogo".into()]),
            ("cmd", "Command Prompt", "C:\\Windows\\System32\\cmd.exe".into(), vec![]),
            ("git-bash", "Git Bash", "C:\\Tools\\Git\\bin\\bash.exe".into(), vec!["--login".into(), "-i".into()]),
            ("wsl:Ubuntu", "Ubuntu (WSL)", "C:\\Windows\\System32\\wsl.exe".into(), vec!["-d".into(), "Ubuntu".into()]),
            ("wsl:Debian", "Debian (WSL)", "C:\\Windows\\System32\\wsl.exe".into(), vec!["-d".into(), "Debian".into()]),
            ("wsl:My Distro 22.04", "My Distro 22.04 (WSL)", "C:\\Windows\\System32\\wsl.exe".into(), vec!["-d".into(), "My Distro 22.04".into()]),
        ]
    );
    // Failed registry read or empty output lists no WSL distributions and never a bare `wsl` id.
    assert!(parse_wsl_distributions("").is_empty());
    let no_wsl = terminal_shells_with("win32", &|_| None, &|p| p == "C:\\Windows\\System32" || p == "C:\\Windows\\System32\\cmd.exe", &|_| Err("no such key".into()));
    assert_eq!(no_wsl.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["cmd"]);
    // When C:\Windows\System32 is absent, SystemRoot supplies the Windows folder; pwsh on PATH wins over ProgramFiles.
    let alt_env = |key: &str| match key {
        "SystemRoot" => Some("D:\\Win".to_owned()),
        "PATH" => Some("D:\\bin".to_owned()),
        _ => None,
    };
    let alt_present = ["D:\\bin\\pwsh.exe", "D:\\Win\\System32\\cmd.exe"];
    let alt = terminal_shells_with("win32", &alt_env, &|p| alt_present.contains(&p), &|reg_exe| {
        assert_eq!(reg_exe, "D:\\Win\\System32\\reg.exe");
        Ok(String::new())
    });
    assert_eq!(alt[0].file.to_string_lossy(), "D:\\bin\\pwsh.exe");
    assert_eq!(alt[1].file.to_string_lossy(), "D:\\Win\\System32\\cmd.exe");
}

#[test]
fn non_windows_shells_keep_login_shell_or_bin_sh_fallback() {
    let mac = terminal_shells_with("darwin", &|k| (k == "SHELL").then(|| "/bin/zsh".into()), &|p| p == "/bin/zsh", &|_| panic!("no registry on mac"));
    assert_eq!(mac, vec![TerminalShell { id: "login".into(), name: "zsh".into(), file: PathBuf::from("/bin/zsh"), args: vec!["-l".into()] }]);
    let fallback = terminal_shells_with("darwin", &|k| (k == "SHELL").then(|| "relative/zsh".into()), &|_| true, &|_| panic!("no registry on mac"));
    assert_eq!(fallback, vec![TerminalShell { id: "login".into(), name: "sh".into(), file: PathBuf::from("/bin/sh"), args: vec!["-l".into()] }]);
}

// Electron: apps/desktop/src/main/organization-policy.ts:43-55 and an-organization-policy-is-read-before-work-starts.test.ts:23-29.
#[test]
fn terminal_policy_check_reads_each_platforms_machine_wide_path_and_fails_closed_on_windows_error() {
    use crate::org_policy::PolicyOptions;
    let seen = RefCell::new(Vec::<String>::new());
    let read_refuse = |path: &str| -> std::io::Result<Vec<u8>> {
        seen.borrow_mut().push(path.to_owned());
        Ok(br#"{"terminal": false}"#.to_vec())
    };
    let read_missing = |path: &str| -> std::io::Result<Vec<u8>> {
        seen.borrow_mut().push(path.to_owned());
        Err(std::io::Error::from(std::io::ErrorKind::NotFound))
    };

    let win = PolicyOptions {
        packaged: true,
        platform: "win32",
        env: &|k| (k == "ProgramData").then(|| "C:\\person\\escape".into()),
        common_data: &|| Ok("D:\\ProgramData".into()),
    };
    let refused = check_policy_with(&win, &read_refuse).expect_err("refused on Windows policy");
    assert!(refused.contains("Set by your organization"), "{refused}");
    assert_eq!(seen.borrow().last().map(String::as_str), Some("D:\\ProgramData\\Locust\\policy.json"));
    assert_eq!(check_policy_with(&win, &read_missing), Ok(()));

    // Windows refusing to name Common AppData fails closed instead of allowing the terminal.
    let win_broken = PolicyOptions {
        packaged: true,
        platform: "win32",
        env: &|_| None,
        common_data: &|| Err("Windows did not identify its machine-wide application data folder.".into()),
    };
    let broken = check_policy_with(&win_broken, &read_missing).expect_err("fails closed");
    assert!(broken.contains("cannot use the organization policy"), "{broken}");

    // macOS and Linux paths stay unchanged.
    let mac = PolicyOptions { packaged: true, platform: "darwin", env: &|_| None, common_data: &|| panic!("unused") };
    assert_eq!(check_policy_with(&mac, &read_missing), Ok(()));
    assert_eq!(seen.borrow().last().map(String::as_str), Some("/Library/Application Support/Locust/policy.json"));

    let linux = PolicyOptions { packaged: true, platform: "linux", env: &|_| None, common_data: &|| panic!("unused") };
    assert_eq!(check_policy_with(&linux, &read_missing), Ok(()));
    assert_eq!(seen.borrow().last().map(String::as_str), Some("/etc/locust/policy.json"));
}

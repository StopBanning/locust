//! Electron `main/a-conversation-opens-in-its-own-terminal.test.ts`, case by case. Expected words and values are
//! Electron's (`main/open-in-terminal.ts`, `main/runtime-sign-in.ts`).

use super::*;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| (*w).to_owned()).collect()
}

fn node(script: &str) -> TerminalLaunch {
    TerminalLaunch {
        command_name: "codex".into(),
        executable_path: "C:\\Program Files\\nodejs\\node.exe".into(),
        prefix_args: words(&[script]),
        env: None,
    }
}
fn codex() -> TerminalLaunch {
    node("C:\\Users\\Jane Doe\\AppData\\Roaming\\npm\\node_modules\\@openai\\codex\\bin\\codex.js")
}
fn claude() -> TerminalLaunch {
    TerminalLaunch { command_name: "claude".into(), executable_path: "C:\\npm\\claude.exe".into(), prefix_args: Vec::new(), env: None }
}
fn cursor() -> TerminalLaunch {
    TerminalLaunch {
        command_name: "cursor-agent".into(),
        executable_path: "C:\\Windows\\System32\\cmd.exe".into(),
        prefix_args: words(&["/d", "/s", "/c", "C:\\Users\\Jane Doe\\AppData\\Local\\cursor-agent\\cursor-agent.cmd"]),
        env: None,
    }
}

const ID: &str = "28232cc1-50b4-4789-9d84-c756818e8eec";

// the words that resume a session, read off each CLI's own --help on 2026-09-26

#[test]
fn are_each_runtimes_own_flag() {
    assert_eq!(resume_args("codex", ID), Some(words(&["resume", ID])));
    assert_eq!(resume_args("claude", ID), Some(words(&["--resume", ID])));
    assert_eq!(resume_args("copilot", ID), Some(vec![format!("--resume={ID}")]));
    assert_eq!(resume_args("cursor", ID), Some(vec![format!("--resume={ID}")]));
    assert_eq!(resume_args("opencode", "ses_3f1a9c"), Some(words(&["--session", "ses_3f1a9c"])));
    assert_eq!(resume_args("muse", ID), Some(words(&["resume", ID])));
    // Antigravity CLI (0.543): agy --conversation <id>.
    assert_eq!(resume_args("antigravity", ID), Some(words(&["--conversation", ID])));
}

#[test]
fn do_not_exist_for_a_runtime_that_does_not_run_here() {
    assert_eq!(resume_args("gemini", ID), None);
    assert_eq!(resume_args("omniroute", ID), None);
}

#[test]
fn take_a_session_id_only_when_it_is_a_plain_token_never_an_option_never_a_shell_word() {
    for good in [ID, "ses_3f1a9c", "my-session.2", "a:b"] {
        assert!(is_resumable_session_id(good), "{good}");
    }
    let long = "x".repeat(201);
    for bad in ["", "-rf", "--resume", "a b", "a;b", "a&b", "a|b", "\"a\"", "%PATH%", "^a", "a\nb", long.as_str()] {
        assert!(!is_resumable_session_id(bad), "{bad}");
        assert_eq!(resume_args("claude", bad), None, "{bad}");
    }
}

// the program a terminal starts

// case: is the Node script, the native binary, or the .cmd launcher itself -- never cmd wrapping cmd
#[test]
fn is_the_node_script_the_native_binary_or_the_cmd_launcher_itself_never_cmd_wrapping_cmd() {
    let (codex, claude, cursor) = (codex(), claude(), cursor());
    assert_eq!(
        terminal_program(&codex, &words(&["resume", "abc"])),
        TerminalProgram { file: codex.executable_path.clone(), args: vec![codex.prefix_args[0].clone(), "resume".into(), "abc".into()] }
    );
    assert_eq!(
        terminal_program(&claude, &words(&["--resume", "abc"])),
        TerminalProgram { file: claude.executable_path.clone(), args: words(&["--resume", "abc"]) }
    );
    assert_eq!(
        terminal_program(&cursor, &words(&["--resume=abc"])),
        TerminalProgram { file: cursor.prefix_args[3].clone(), args: words(&["--resume=abc"]) }
    );
}

#[test]
fn goes_to_windows_terminal_as_a_new_window_titled_for_the_conversation_in_the_teammates_folder() {
    let program = terminal_program(&claude(), &words(&["--resume", "abc"]));
    assert_eq!(
        windows_terminal_args(&program, "C:\\work\\wren", "Wren · Claude Code"),
        Some(words(&["-w", "new", "new-tab", "--title", "Wren · Claude Code", "-d", "C:\\work\\wren", "C:\\npm\\claude.exe", "--resume", "abc"]))
    );
}

#[test]
fn does_not_go_to_windows_terminal_with_a_anywhere_in_it_wt_splits_its_own_commands_there() {
    let program = terminal_program(&claude(), &words(&["--resume", "abc"]));
    assert_eq!(windows_terminal_args(&program, "C:\\a;b", "Wren · Claude Code"), None);
    assert_eq!(windows_terminal_args(&program, "C:\\work", "Wren; Pip"), None);
}

#[test]
fn in_a_console_window_is_one_cmd_line_with_every_path_quoted_the_way_the_sign_in_window_does_it() {
    let (codex, cursor) = (codex(), cursor());
    let resume = words(&["resume", "abc"]);
    assert_eq!(
        console_line(&terminal_program(&codex, &resume), &resume),
        format!("/d /k \"\"{}\" \"{}\" resume abc\"", codex.executable_path, codex.prefix_args[0])
    );
    let resume = words(&["--resume=abc"]);
    assert_eq!(console_line(&terminal_program(&cursor, &resume), &resume), format!("/d /k \"\"{}\" --resume=abc\"", cursor.prefix_args[3]));
}

fn request() -> TerminalRequest {
    TerminalRequest { runtime: "claude".into(), session_id: "abc-123".into(), cwd: "C:\\work\\wren".into(), launch: claude(), title: "Wren · Claude Code".into() }
}

/// Opens `request` on `platform` with a spawn that starts or fails as told, and the calls it was asked.
fn open(request: &TerminalRequest, platform: &str, local: Option<&str>, outcomes: &'static [bool]) -> (Result<&'static str, String>, Vec<TerminalSpawn>) {
    // Electron's `fakeSpawn`: records what it was asked, and starts or fails as told.
    let mut calls = Vec::new();
    let result = open_in_terminal_with(request, platform, local, &mut |ask| {
        let start = outcomes.get(calls.len()).copied().unwrap_or(false);
        calls.push(ask.clone());
        if start { Ok(()) } else { Err("spawn wt.exe ENOENT".to_owned()) }
    });
    (result, calls)
}

// opening it

#[test]
fn starts_windows_terminal_when_it_is_there_detached_and_says_so() {
    let (answer, calls) = open(&request(), "win32", Some("C:\\Users\\J\\AppData\\Local"), &[true]);
    assert_eq!(answer, Ok("Windows Terminal"));
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].file, "C:\\Users\\J\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe");
    assert!(calls[0].detached);
}

#[test]
fn falls_back_to_a_console_window_of_its_own_when_windows_terminal_will_not_start() {
    let (answer, calls) = open(&request(), "win32", None, &[false, true]);
    assert_eq!(answer, Ok("a console window"));
    assert_eq!(calls[1].file, "cmd.exe");
    assert_eq!(calls[1].cwd.as_deref(), Some("C:\\work\\wren"));
    assert!(calls[1].detached && calls[1].windows_verbatim_arguments && !calls[1].windows_hide);
    assert_eq!(calls[1].args, words(&["/d /k \"\"C:\\npm\\claude.exe\" --resume abc-123\""]));
}

// case: goes straight to the console window for a CLI run under Locust's own Node, with its environment
#[test]
fn goes_straight_to_the_console_window_for_a_cli_run_under_locusts_own_node_with_its_environment() {
    let own_node = TerminalLaunch {
        executable_path: "C:\\Program Files\\Locust\\Locust.exe".into(),
        env: Some(vec![("ELECTRON_RUN_AS_NODE".into(), "1".into())]),
        ..codex()
    };
    let (answer, calls) = open(&TerminalRequest { runtime: "codex".into(), launch: own_node, ..request() }, "win32", None, &[true]);
    assert_eq!(answer, Ok("a console window"));
    assert_eq!(calls[0].file, "cmd.exe");
    assert!(calls[0].env.as_ref().is_some_and(|env| env.contains(&("ELECTRON_RUN_AS_NODE".into(), "1".into()))));
}

// case: starts nothing for a session id that is not a plain token, or on a system with no terminal Locust knows (macOS and Linux: a-mac-opens-its-own-terminal, a-linux-terminal-is-the-one-the-desktop-has)
#[test]
fn starts_nothing_for_a_session_id_that_is_not_a_plain_token_or_on_a_system_with_no_terminal_locust_knows() {
    let (answer, calls) = open(&TerminalRequest { session_id: "a & calc".into(), ..request() }, "win32", None, &[true, true]);
    assert!(answer.is_err());
    assert!(calls.is_empty());
    let (answer, calls) = open(&request(), "freebsd", None, &[true, true]);
    assert!(answer.is_err());
    assert!(calls.is_empty());
}

// which conversation, and where

struct Facts {
    live: Vec<&'static str>,
    mission: Option<TerminalMission>,
    owner: Option<(String, String)>,
    cwd: Option<String>,
    launch: Option<TerminalLaunch>,
}

fn facts() -> Facts {
    Facts {
        live: Vec::new(),
        mission: Some(TerminalMission { runtime: "claude".into(), model: "opus".into(), session: Some("abc-123".into()) }),
        owner: Some(("tm_wren".into(), "Wren".into())),
        cwd: Some("C:\\work\\wren-worktree".into()),
        launch: Some(claude()),
    }
}

fn request_for(f: &Facts) -> Result<TerminalRequest, String> {
    terminal_request_for(
        "m1",
        &TerminalFacts {
            live: &|id| f.live.contains(&id),
            mission: &|id| if id == "m1" { f.mission.clone() } else { None },
            owner_of: &|id| if id == "m1" { f.owner.clone() } else { None },
            cwd_for: &|id| if id == "tm_wren" { f.cwd.clone() } else { None },
            workspace_path: "C:\\work".into(),
            launch_for: &|_| f.launch.clone(),
        },
    )
}

fn mission(runtime: &str, model: &str, session: Option<&str>) -> Option<TerminalMission> {
    Some(TerminalMission { runtime: runtime.into(), model: model.into(), session: session.map(str::to_owned) })
}

// case: is the mission's own session, in its teammate's folder, titled for them
#[test]
fn is_the_missions_own_session_in_its_teammates_folder_titled_for_them() {
    assert_eq!(
        request_for(&facts()),
        Ok(TerminalRequest {
            runtime: "claude".into(),
            session_id: "abc-123".into(),
            cwd: "C:\\work\\wren-worktree".into(),
            launch: claude(),
            title: "Wren · Claude Code".into()
        })
    );
    // Nobody's conversation, or a teammate with no folder of its own: the project folder.
    let nobody = request_for(&Facts { owner: None, ..facts() }).expect("a request");
    assert_eq!((nobody.cwd.as_str(), nobody.title.as_str()), ("C:\\work", "Locust · Claude Code"));
    assert_eq!(request_for(&Facts { cwd: None, ..facts() }).expect("a request").cwd, "C:\\work");
}

#[test]
fn is_refused_while_the_run_is_going_and_says_why() {
    let refused = request_for(&Facts { live: vec!["m1"], ..facts() }).expect_err("refused");
    assert!(refused.contains("still running"), "{refused}");
}

// case: is refused, with the reason, for Antigravity, a model of your own, a turn with no session, and a CLI not found
#[test]
fn is_refused_with_the_reason_for_antigravity_a_model_of_your_own_a_turn_with_no_session_and_a_cli_not_found() {
    let refused = |f: Facts| request_for(&f).expect_err("refused");
    // Through its app (no CLI found): refused. Through Antigravity CLI: opened with agy.
    assert!(refused(Facts { mission: mission("antigravity", "flash", Some("c1")), ..facts() }).contains("Antigravity's own window"));
    let agy = TerminalLaunch { command_name: "agy".into(), ..claude() };
    let opened = request_for(&Facts { mission: mission("antigravity", "gemini-3.8-flash", Some("c1")), launch: Some(agy.clone()), ..facts() })
        .expect("opened with agy");
    assert_eq!((opened.runtime.as_str(), opened.session_id.as_str(), &opened.launch), ("antigravity", "c1", &agy));
    assert!(refused(Facts { mission: mission("opencode", "own-1a2b3c4d/acme-70b", Some("ses_1")), ..facts() }).contains("model of your own"));
    assert!(refused(Facts { mission: mission("claude", "opus", None), ..facts() }).contains("no Claude Code session"));
    assert!(refused(Facts { launch: None, ..facts() }).contains("could not find Claude Code"));
    assert!(refused(Facts { mission: None, ..facts() }).contains("not in the ledger"));
}

// Lane check: Electron's `terminalProgram` unwraps only `cmd.exe /d /s /c <launcher>`; a cmd line with any other
// switch (`/k` keeps the window open, `/q` turns echo off) is not one it may take the launcher out of.
#[test]
fn takes_the_launcher_out_of_cmd_only_for_exactly_d_s_c() {
    let cursor = cursor();
    assert_eq!(&cursor.prefix_args[..3], ["/d", "/s", "/c"]);
    let resume = words(&["--resume=abc"]);
    for (at, other) in [(0, "/q"), (1, "/x"), (2, "/k")] {
        let mut launch = cursor.clone();
        launch.prefix_args[at] = other.into();
        let program = terminal_program(&launch, &resume);
        assert_eq!(program.file, launch.executable_path, "{other} at {at} stays wrapped");
        assert_eq!(program.args, launch.prefix_args.iter().chain(&resume).cloned().collect::<Vec<_>>());
    }
}

#[test]
fn takes_the_launcher_out_of_a_program_named_cmd_exe_and_never_one_that_only_ends_that_way() {
    let mut launch = cursor();
    for executable in ["C:\\Windows\\System32\\CMD.EXE", "cmd.exe", "/usr/bin/cmd.exe"] {
        launch.executable_path = executable.into();
        assert_eq!(terminal_program(&launch, &[]).file, launch.prefix_args[3], "{executable}");
    }
    launch.executable_path = "C:\\tools\\xcmd.exe".into();
    assert_eq!(terminal_program(&launch, &[]).file, launch.executable_path);
}

// Electron: apps/desktop/src/main/a-linux-terminal-is-the-one-the-desktop-has.test.ts:17-111.
#[test]
fn linux_terminals_follow_electron_desktop_order_and_deduplicate() {
    let installed = |names: &'static [&'static str]| move |file: &str| names.iter().any(|n| file == format!("/usr/bin/{n}"));
    let env_gnome = |k: &str| match k {
        "PATH" => Some("/usr/local/bin:/usr/bin".into()),
        "XDG_CURRENT_DESKTOP" => Some("ubuntu:GNOME".into()),
        _ => None,
    };
    let found = linux_terminals("/tmp/run.sh", "/home/ian/pebble", &env_gnome, &installed(&["xterm", "gnome-terminal", "ptyxis"]));
    assert_eq!(found.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["Ptyxis", "GNOME Terminal", "xterm"]);
    assert_eq!(
        found[1],
        LinuxTerminal {
            command: "/usr/bin/gnome-terminal".into(),
            name: "GNOME Terminal".into(),
            args: words(&["--working-directory=/home/ian/pebble", "--", "/tmp/run.sh"]),
        }
    );

    let env_kde = |k: &str| match k {
        "PATH" => Some("/usr/local/bin:/usr/bin".into()),
        "XDG_CURRENT_DESKTOP" => Some("KDE".into()),
        _ => None,
    };
    assert_eq!(
        linux_terminals("/tmp/run.sh", "/w", &env_kde, &installed(&["gnome-terminal", "konsole"]))[0],
        LinuxTerminal {
            command: "/usr/bin/konsole".into(),
            name: "Konsole".into(),
            args: words(&["--workdir", "/w", "-e", "/tmp/run.sh"]),
        }
    );

    let env_kitty = |k: &str| match k {
        "PATH" => Some("/usr/local/bin:/usr/bin".into()),
        "XDG_CURRENT_DESKTOP" => Some("KDE".into()),
        "TERMINAL" => Some("kitty".into()),
        _ => None,
    };
    let chosen = linux_terminals("/tmp/run.sh", "/w", &env_kitty, &installed(&["konsole", "kitty"]));
    assert_eq!(chosen.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["kitty", "Konsole"]);
    assert_eq!(chosen[0].args, words(&["--directory", "/w", "/tmp/run.sh"]));

    let env_unknown = |k: &str| match k {
        "PATH" => Some("/usr/local/bin:/usr/bin".into()),
        "TERMINAL" => Some("/opt/zed-term/bin/zterm".into()),
        _ => None,
    };
    let unknown = linux_terminals("/tmp/run.sh", "/w", &env_unknown, &|f| f == "/opt/zed-term/bin/zterm");
    assert_eq!(
        unknown[0],
        LinuxTerminal {
            command: "/opt/zed-term/bin/zterm".into(),
            name: "zterm".into(),
            args: words(&["-e", "/tmp/run.sh"]),
        }
    );

    let env_hypr = |k: &str| match k {
        "PATH" => Some("/usr/local/bin:/usr/bin".into()),
        "XDG_CURRENT_DESKTOP" => Some("Hyprland".into()),
        _ => None,
    };
    let hypr = linux_terminals("/tmp/run.sh", "/w", &env_hypr, &installed(&["x-terminal-emulator", "xterm"]));
    assert_eq!(hypr.iter().map(|t| t.command.as_str()).collect::<Vec<_>>(), vec!["/usr/bin/x-terminal-emulator", "/usr/bin/xterm"]);

    assert!(linux_terminals("/tmp/run.sh", "/w", &env_hypr, &|_| false).is_empty());
    assert_eq!(
        on_path_linux("xterm", Some("/a::/b"), &|f| f == "/b/xterm" || f == "/c/xterm").as_deref(),
        Some("/b/xterm")
    );
}

#[test]
fn linux_terminal_script_matches_electron_line_for_line() {
    let script = linux_terminal_script(
        Path::new("/home/ian/it's/claude"),
        &words(&["--resume", "a b"]),
        Path::new("/home/ian/my project"),
        &[("ELECTRON_RUN_AS_NODE", "1"), ("BAD NAME", "x")],
    );
    assert_eq!(
        script.split('\n').collect::<Vec<_>>(),
        vec![
            "#!/bin/sh",
            "rm -f -- \"$0\"",
            "cd '/home/ian/my project' || exit 1",
            "export ELECTRON_RUN_AS_NODE='1'",
            "'/home/ian/it'\"'\"'s/claude' '--resume' 'a b'",
            "status=$?",
            "if [ \"$status\" -ne 0 ]; then",
            "  printf '\\n%s' 'It ended with an error. Press Enter to close this window.'",
            "  read -r _",
            "fi",
            "exit \"$status\"",
            "",
        ]
    );
}

#[test]
fn open_in_linux_carries_path_in_script_tries_next_on_failure_and_cleans_up() {
    let env = |k: &str| match k {
        "PATH" => Some("/usr/bin".into()),
        "XDG_CURRENT_DESKTOP" => Some("GNOME".into()),
        _ => None,
    };
    let installed = |f: &str| matches!(f, "/usr/bin/ptyxis" | "/usr/bin/gnome-terminal" | "/usr/bin/xterm");
    let mut written = String::new();
    let mut removed = false;
    let mut tried = Vec::new();
    let outcomes = [
        LinuxSpawnOutcome::Exited(Some(1)),
        LinuxSpawnOutcome::Error("spawn ENOENT".into()),
        LinuxSpawnOutcome::Stays,
    ];
    let answer = open_in_linux_with(
        Path::new("/usr/bin/codex"),
        &words(&["resume", "s1"]),
        Path::new("/home/ian/pebble"),
        "/tmp/locust-test.sh",
        &[("ELECTRON_RUN_AS_NODE", "1")],
        &env,
        &installed,
        &mut |body| {
            written = body.to_owned();
            Ok(())
        },
        &mut || removed = true,
        &mut |term| {
            let i = tried.len();
            tried.push(term.command.clone());
            outcomes[i].clone()
        },
    );
    assert_eq!(answer, Ok("xterm".into()));
    assert_eq!(tried, vec!["/usr/bin/ptyxis", "/usr/bin/gnome-terminal", "/usr/bin/xterm"]);
    assert!(!removed);
    assert!(written.contains("export PATH='/usr/bin'"));
    assert!(written.contains("export ELECTRON_RUN_AS_NODE='1'"));

    // No terminal installed: exact Electron error and nothing written.
    let mut wrote_none = false;
    let none = open_in_linux_with(
        Path::new("/usr/bin/claude"),
        &[],
        Path::new("/w"),
        "/tmp/none.sh",
        &[],
        &env,
        &|_| false,
        &mut |_| {
            wrote_none = true;
            Ok(())
        },
        &mut || {},
        &mut |_| panic!("must not spawn"),
    );
    assert_eq!(
        none.unwrap_err(),
        "No terminal app was found on this computer. Install one, such as GNOME Terminal, Konsole or xterm, and try again."
    );
    assert!(!wrote_none);

    // Every candidate fails: script is removed and last error is reported.
    let mut cleaned = false;
    let all_fail = open_in_linux_with(
        Path::new("/usr/bin/claude"),
        &[],
        Path::new("/w"),
        "/tmp/fail.sh",
        &[],
        &env,
        &|f| f == "/usr/bin/xterm",
        &mut |_| Ok(()),
        &mut || cleaned = true,
        &mut |_| LinuxSpawnOutcome::Exited(Some(2)),
    );
    assert!(cleaned);
    assert_eq!(
        all_fail.unwrap_err(),
        "The terminal could not be opened (xterm exited with 2). The conversation is here, as it was."
    );
}

#[test]
fn script_and_windows_quoting_preserve_spaces_quotes_percent_ampersand_and_caret() {
    let tricky_folder = r#"C:\work\my "dir" 'o' %PATH% & ^test"#;
    let tricky_args = words(&[
        r#"plain arg with spaces"#,
        r#"has "double" and 'single' quotes"#,
        r#"%PATH% & ^caret"#,
        r#"quote "inside & between" quotes"#,
    ]);

    // 1. Windows Terminal keeps every argument separate without shell parsing.
    let prog = TerminalProgram { file: r"C:\Program Files\A & B\tool.exe".into(), args: tricky_args.clone() };
    let wt = windows_terminal_args(&prog, tricky_folder, "Locust").expect("no semicolon");
    assert_eq!(wt[..7], ["-w", "new", "new-tab", "--title", "Locust", "-d", tricky_folder]);
    assert_eq!(wt[7], r"C:\Program Files\A & B\tool.exe");
    assert_eq!(&wt[8..], tricky_args.as_slice());

    // 2. Windows .cmd script escapes % as %%, guards & and ^ outside quotes, and preserves Win32 argv quoting.
    let cmd_script = windows_cmd_script(r"C:\Program Files\A & B\tool.exe", &tricky_args, tricky_folder);
    assert!(cmd_script.starts_with("@echo off\r\nsetlocal DisableDelayedExpansion\r\n"));
    assert!(cmd_script.contains("%%PATH%%"), "{cmd_script}");
    assert!(!cmd_script.contains(" %PATH% "), "raw %PATH% must not appear: {cmd_script}");
    // In `"quote \"inside & between\" quotes"`, the `&` falls between cmd.exe's quote toggles so it must be `^&`.
    assert!(cmd_script.contains(r#"\"inside ^& between\""#), "{cmd_script}");
    // Inside cmd.exe quotes (`"plain arg with spaces"`, `"%PATH% & ^caret"`), spaces and & stay inside quotes.
    assert!(cmd_script.contains("\"plain arg with spaces\""), "{cmd_script}");
    assert!(cmd_script.contains("\"%%PATH%% & ^caret\""), "{cmd_script}");

    // 3. Windows console fallback without " or % keeps spaces, &, ^ quoted in one cmd.exe /d /k line.
    let safe_args = words(&["--resume", "abc-123", "dir & ^name"]);
    assert_eq!(
        windows_console_line(r"C:\Program Files\A & B\tool.exe", &safe_args),
        r#"/d /k ""C:\Program Files\A & B\tool.exe" --resume abc-123 "dir & ^name"""#
    );

    // 4. open_in_windows_with uses wt.exe first, falls back to cmd.exe, and writes a .cmd script when % or " appears.
    let mut calls = Vec::new();
    let mut wrote = String::new();
    let res = open_in_windows_with(
        Path::new(r"C:\Program Files\tool.exe"),
        &tricky_args,
        Path::new(tricky_folder),
        "Locust",
        &[("CODEX_HOME", r"C:\Users\me\.codex")],
        Some(r"C:\Users\J\AppData\Local"),
        &mut |body| {
            wrote = body.to_owned();
            Ok(r"C:\Users\J\AppData\Local\Locust\terminal-1.cmd".into())
        },
        &mut |ask| {
            calls.push(ask.clone());
            Ok(())
        },
    );
    assert_eq!(res, Ok("a console window"));
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].file, "cmd.exe");
    assert!(calls[0].windows_verbatim_arguments);
    assert_eq!(calls[0].args, vec![r#"/d /k ""C:\Users\J\AppData\Local\Locust\terminal-1.cmd"""#]);
    assert!(wrote.contains("setlocal DisableDelayedExpansion"));
    assert!(wrote.contains("%%PATH%%"));
    assert_eq!(calls[0].env, Some(vec![("CODEX_HOME".into(), r"C:\Users\me\.codex".into())]));

    // 5. POSIX scripts (Linux and Mac) single-quote every word so spaces, quotes, %, &, ^ are literal.
    let linux_folder = Path::new(r#"/tmp/dir "q" 's' %PATH% & ^end"#);
    let linux_script = linux_terminal_script(Path::new("/usr/bin/tool"), &tricky_args, linux_folder, &[]);
    assert!(linux_script.contains(r#"cd '/tmp/dir "q" '"'"'s'"'"' %PATH% & ^end' || exit 1"#), "{linux_script}");
    assert!(linux_script.contains(r#"'has "double" and '"'"'single'"'"' quotes'"#), "{linux_script}");
    assert!(linux_script.contains(r#"'%PATH% & ^caret'"#), "{linux_script}");
}

#[cfg(unix)]
#[test]
fn linux_terminal_script_executes_with_tricky_folder_and_separate_arguments() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("locust-tricky-{}", crate::invariants::unique_nanos()));
    let folder = base.join(r#"my "dir" 'o' %PATH% & ^test"#);
    std::fs::create_dir_all(&folder).unwrap();
    let capture_bin = base.join("capture.sh");
    let out_file = base.join("captured.txt");
    std::fs::write(
        &capture_bin,
        format!(
            "#!/bin/sh\npwd > '{}'\nfor a in \"$@\"; do printf 'ARG:%s\\n' \"$a\" >> '{}'; done\n",
            out_file.display(),
            out_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&capture_bin, std::fs::Permissions::from_mode(0o700)).unwrap();

    let tricky_args = words(&[
        r#"space arg"#,
        r#"single ' and "double""#,
        r#"%PATH% & ^caret"#,
        r#"$(echo nope); & | ^"#,
    ]);
    let script_path = base.join("run.sh");
    let body = linux_terminal_script(&capture_bin, &tricky_args, &folder, &[("MY_VAR", r#"v "1" '2' % & ^"#)]);
    std::fs::write(&script_path, body).unwrap();
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700)).unwrap();

    let status = std::process::Command::new("/bin/sh").arg(&script_path).status().unwrap();
    assert!(status.success());
    assert!(!script_path.exists(), "script removes itself");
    let captured = std::fs::read_to_string(&out_file).unwrap();
    let mut lines = captured.lines();
    assert_eq!(lines.next().unwrap(), std::fs::canonicalize(&folder).unwrap().to_string_lossy());
    let got_args: Vec<&str> = lines.map(|l| l.strip_prefix("ARG:").unwrap()).collect();
    assert_eq!(got_args, tricky_args.iter().map(String::as_str).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&base);
}

//! Every answer Electron's own AI agents screen gives (parity/agents.json, from scripts/agents-goldens.mjs).
use super::*;
use serde_json::Value;

fn goldens() -> Value {
    serde_json::from_str(include_str!("../../parity/agents.json")).expect("parity/agents.json")
}

fn found(id: &str, display_name: &str, state: &Value) -> Found {
    let text = |k: &str| state[k].as_str().map(str::to_owned);
    Found {
        id: id.into(),
        display_name: display_name.into(),
        installed: state["installed"] == true,
        version: text("version"),
        auth: match state["auth"].as_str().unwrap() {
            "authenticated" => Auth::Authenticated,
            "unauthenticated" => Auth::Unauthenticated,
            "not-applicable" => Auth::NotApplicable,
            _ => Auth::Unknown,
        },
        ready: state["ready"] == true,
        status: match state["status"].as_str().unwrap() {
            "ready" => Probe::Ready,
            "auth-required" => Probe::AuthRequired,
            "unsupported" => Probe::Unsupported,
            "offline" => Probe::Offline,
            "probe-failed" => Probe::ProbeFailed,
            "missing" => Probe::Missing,
            _ => Probe::Unknown,
        },
        unsupported_note: text("unsupportedNote"),
        through_cli: state["throughCli"] == true,
        checking: state["checking"] == true,
    }
}

#[test]
fn every_row_says_what_electrons_agents_screen_says() {
    let g = goldens();
    let rows = g["rows"].as_array().unwrap();
    assert!(rows.len() > 300, "the grid is whole");
    let mut differ = Vec::new();
    for r in rows {
        let (id, name) = (r["id"].as_str().unwrap(), r["displayName"].as_str().unwrap());
        let state = &g["states"][r["state"].as_str().unwrap()];
        let integration = integration_of(id);
        assert_eq!(integration.as_str(), r["integration"], "{id}'s integration");
        let got = row_status(&found(id, name, state), integration, r["active"] == true, r["limited"].as_str());
        let mut want = r["status"].clone();
        // Cursor's page installs Grok Build now, so its row gives the line for Cursor's own program.
        if id == "cursor" && got.tag == "NOT INSTALLED" {
            want["detail"] = install_sentence(id, name).into();
        }
        if got.tag != want["tag"] || got.selectable != want["selectable"].as_bool().unwrap() || got.detail != want["detail"] {
            differ.push(format!("{id}/{}/active={}/limited={}: got {got:?}, Electron {want}", r["state"], r["active"], !r["limited"].is_null()));
        }
    }
    assert!(differ.is_empty(), "{} of {} rows differ:\n{}", differ.len(), rows.len(), differ.join("\n"));
}

#[test]
fn install_and_sign_in_lines_are_electrons() {
    let g = goldens();
    for (id, want) in g["install"].as_object().unwrap() {
        let name = g["rows"].as_array().unwrap().iter().find(|r| r["id"] == *id).unwrap()["displayName"].as_str().unwrap();
        assert_eq!(install_command(id).as_deref(), want["command"].as_str(), "{id} install command");
        // Cursor's own sentence has a test of its own.
        if id != "cursor" {
            assert_eq!(install_sentence(id, name), want["sentence"].as_str().unwrap(), "{id} install sentence");
        }
        // Electron opens a bare `claude`, `codex`, `copilot` or `agy`, where the person has to type /login. Each has a login
        // command of its own now, so ours starts that.
        let ours = match id.as_str() {
            "claude" => (Some("run claude auth login"), want["signInAgain"].as_str()),
            "codex" => (Some("run codex login"), want["signInAgain"].as_str()),
            "copilot" => (Some("run copilot login"), Some("run copilot login")),
            "antigravity" => (Some("run agy login"), want["signInAgain"].as_str()),
            _ => (want["signIn"].as_str(), want["signInAgain"].as_str()),
        };
        assert_eq!(sign_in_command(id, false).as_deref(), ours.0, "{id} sign in");
        assert_eq!(sign_in_command(id, true).as_deref(), ours.1, "{id} sign in again");
    }
}

fn answer_from(v: &Value) -> Answer {
    Answer {
        exit: v["exitCode"].as_i64().map(|c| c as i32),
        stdout: v["stdout"].as_str().unwrap_or("").into(),
        stderr: v["stderr"].as_str().unwrap_or("").into(),
        timed_out: v["timedOut"] == true,
    }
}

fn ok(stdout: &str) -> Answer {
    Answer { exit: Some(0), stdout: stdout.into(), stderr: String::new(), timed_out: false }
}

fn probe_word(p: Probe) -> &'static str {
    match p {
        Probe::Ready => "ready",
        Probe::AuthRequired => "auth-required",
        Probe::Unsupported => "unsupported",
        Probe::Offline => "offline",
        Probe::ProbeFailed => "probe-failed",
        Probe::Missing => "not-installed",
        Probe::Unknown => "unknown",
    }
}

fn auth_word(a: Auth) -> &'static str {
    match a {
        Auth::Authenticated => "authenticated",
        Auth::Unauthenticated => "unauthenticated",
        Auth::NotApplicable => "not-applicable",
        Auth::Unknown => "unknown",
    }
}

#[test]
fn discovery_decides_what_electrons_discovery_decides() {
    // parity/discovery.json: Electron's discoverInstalledRuntimes and publicStatus over made-up check answers, with
    // the real help texts this Mac's agents printed. The fake runner here answers exactly as the script's did.
    let g: Value = serde_json::from_str(include_str!("../../parity/discovery.json")).expect("parity/discovery.json");
    let results = g["results"].as_array().unwrap();
    assert!(results.len() >= 72, "the grid is whole");
    let mut differ = Vec::new();
    for r in results {
        let (id, scenario) = (r["id"].as_str().unwrap(), r["scenario"].as_str().unwrap());
        let (well, s) = (&g["well"][id], &g["scenarios"][scenario]);
        let help = std::fs::read_to_string(format!("{}/../parity/agents/{id}-help.txt", env!("CARGO_MANIFEST_DIR"))).unwrap_or_default();
        let command = well["command"].as_str().unwrap().to_owned();
        let find = |c: &str| (s["found"] != false && c == command).then(|| std::path::PathBuf::from(format!("/usr/local/bin/{c}")));
        let run = |_: &std::path::Path, args: &[&str]| -> Option<Answer> {
            let joined = args.join(" ");
            let readiness = s.get("readiness").map(answer_from);
            Some(if joined == "--version" && s.get("version").is_some() {
                answer_from(&s["version"])
            } else if joined == "--version" && matches!(id, "copilot" | "muse" | "kilo") && readiness.is_some() {
                readiness.unwrap()
            } else if joined == "--version" {
                ok(s["versionText"].as_str().unwrap_or_else(|| well["version"].as_str().unwrap()))
            } else if joined.ends_with("--help") {
                s.get("help").map(answer_from).unwrap_or_else(|| ok(&help))
            } else if well.get("models").is_some() && (joined == "--list-models" || joined == "models --verbose") {
                readiness.unwrap_or_else(|| ok(well["models"].as_str().unwrap()))
            } else {
                readiness.unwrap_or_else(|| ok(well["ready"].as_str().unwrap_or("")))
            })
        };
        let exists = |_: &std::path::Path| s["credentials"] != false;
        let seams = Seams { find: &find, run: &run, exists: &exists, home: Some("/home/someone".into()), xdg_config_home: None, recall: None };
        let got = discover_one(id, &seams).expect("a known agent");
        let want = &r["status"];
        let same = got.installed == (want["installed"] == true)
            && got.version.as_deref() == want["version"].as_str()
            && auth_word(got.auth) == want["auth"]
            && probe_word(got.status) == want["status"]
            && got.ready == (want["ready"] == true)
            && got.unsupported_note.as_deref() == want["unsupportedNote"].as_str();
        if !same {
            differ.push(format!("{id}/{scenario}: got {got:?}\n   Electron {want}"));
        }
    }
    assert!(differ.is_empty(), "{} of {} differ:\n{}", differ.len(), results.len(), differ.join("\n"));
}

#[test]
fn a_check_that_does_not_answer_in_time_is_ended_and_said_so() {
    // A real process: `sleep 5` with a limit of 0.2 s is cut off and reads as timed out, not as a failure with words.
    let sleep = crate::runtime::discovery::find_named("sleep").expect("sleep on PATH");
    let start = std::time::Instant::now();
    let a = run_bounded(&sleep, &["5"], std::time::Duration::from_millis(200)).unwrap();
    assert!(a.timed_out && a.exit.is_none(), "{a:?}");
    assert!(start.elapsed() < std::time::Duration::from_secs(3), "it was ended, not waited out");
    // And one that answers gives its exit code and output.
    let echo = crate::runtime::discovery::find_named("echo").expect("echo on PATH");
    let b = run_bounded(&echo, &["codex-cli", "0.153.0"], PROBE_TIMEOUT).unwrap();
    assert_eq!((b.exit, b.stdout.trim()), (Some(0), "codex-cli 0.153.0"));
}

#[test]
fn antigravity_is_ready_with_a_model_list_signed_out_without_one_and_unconfirmed_when_silent() {
    // antigravity-host.ts: a list is ready, an answer with no list is signed out, no answer is not confirmed.
    let check = |models: Option<Answer>| {
        let find = |c: &str| (c == "agy").then(|| std::path::PathBuf::from("/usr/local/bin/agy"));
        let run = |_: &std::path::Path, a: &[&str]| -> Option<Answer> {
            if a == ["--version"] { Some(ok("1.2.14")) } else { models.clone() }
        };
        let exists = |_: &std::path::Path| true;
        discover_antigravity(&Seams { find: &find, run: &run, exists: &exists, home: None, xdg_config_home: None, recall: None })
    };
    let ready = check(Some(ok("Fetching available models...\ngemini-4-argon-high\tGemini 4 Argon (High)\n")));
    assert_eq!((ready.status, ready.auth, ready.through_cli, ready.version.as_deref()), (Probe::Ready, Auth::Authenticated, true, Some("1.2.14")));
    // Ready through its own CLI reads READY, not EXPERIMENTAL.
    assert_eq!(row_status(&ready, integration_of("antigravity"), false, None).tag, "READY");
    let out = check(Some(Answer { exit: Some(1), stdout: "Please sign in".into(), stderr: String::new(), timed_out: false }));
    assert_eq!((out.status, out.auth), (Probe::AuthRequired, Auth::Unauthenticated));
    let silent = check(Some(Answer { exit: None, stdout: String::new(), stderr: String::new(), timed_out: true }));
    assert_eq!((silent.status, silent.auth), (Probe::ProbeFailed, Auth::Unknown));
    assert_eq!(row_status(&silent, integration_of("antigravity"), false, None).tag, "CHECKING");
}

#[test]
fn names_the_exact_package_for_each_of_the_four_that_install_from_npm() {
    assert_eq!(install_command("claude").as_deref(), Some("npm install -g @anthropic-ai/claude-code"));
    assert_eq!(install_command("codex").as_deref(), Some("npm install -g @openai/codex"));
    assert_eq!(install_command("copilot").as_deref(), Some("npm install -g @github/copilot"));
    assert_eq!(install_command("opencode").as_deref(), Some("npm install -g opencode-ai"));
}

#[test]
fn offers_no_command_for_the_ones_that_do_not_install_from_npm() {
    assert_eq!(install_command("cursor"), None);
    assert_eq!(install_package("cursor"), None);
    assert_eq!(
        runtime_install_facts("cursor").map(|f| f.install),
        Some(RuntimeInstall::Vendor("https://cursor.com/cli")),
    );
    assert_eq!(install_command("antigravity"), None);
    assert_eq!(install_package("antigravity"), None);
}

#[test]
fn knows_the_one_runtime_that_needs_no_account_and_that_the_others_do() {
    assert_eq!(FREE_START_RUNTIME, "opencode");
    let opencode = runtime_install_facts("opencode").unwrap();
    assert_eq!(opencode.sign_in, None);
    assert_eq!(opencode.account, None);
    for id in ["claude", "codex", "copilot", "cursor"] {
        let f = runtime_install_facts(id).unwrap();
        assert!(f.sign_in.is_some_and(|s| !s.is_empty()), "{id} sign_in");
        assert!(f.account.is_some_and(|s| !s.is_empty()), "{id} account");
    }
}

#[test]
fn says_what_to_do_next_not_only_what_is_missing() {
    assert_eq!(
        install_sentence("opencode", "OpenCode"),
        "OpenCode was not found on this machine. Press Install. It needs no account and no sign-in, and its free model runs as soon as it is there.",
    );
    assert_eq!(
        install_sentence("claude", "Claude Code"),
        "Claude Code was not found on this machine. Press Install, then Sign in. It needs an Anthropic account.",
    );
    assert_eq!(
        install_sentence("copilot", "Copilot CLI"),
        "Copilot CLI was not found on this machine. Press Install, then Sign in. It needs a GitHub Copilot subscription.",
    );
    assert_eq!(
        install_sentence("kilo", "Kilo"),
        "Kilo was not found on this machine. Press Install. Its free model needs no account; run kilo auth login only for a paid model.",
    );
    assert_eq!(
        install_sentence("cursor", "Cursor Agent"),
        format!("Cursor Agent was not found on this machine. Cursor is now Grok Build. Locust runs Cursor\u{2019}s own program, cursor-agent, and can\u{2019}t run the new grok yet.{}",
            if cfg!(windows) { "" } else { " This line installs Cursor\u{2019}s own; run it in a terminal." }),
    );
    assert_eq!(by_hand_line("cursor").is_some(), !cfg!(windows));
    assert_eq!(by_hand_line("codex"), None);
    // It is for the person to run: Install never runs it by itself.
    assert_eq!(install_line("cursor", false), None);
}

#[test]
fn answers_nothing_for_an_id_that_names_no_installable_thing() {
    assert_eq!(install_command("omniroute"), None);
    assert_eq!(runtime_install_facts("omniroute"), None);
    assert_eq!(install_sentence("omniroute", "Omniroute"), "Omniroute was not found on this machine.");
    assert_eq!(runtime_install_facts("gemini"), None);
}

#[test]
fn sign_in_opened_line_notes_in_window_account_switch_only_when_signing_in_again() {
    assert_eq!(sign_in_opened_line("claude", false), "Sign in on the page that opens in your browser.");
    assert_eq!(sign_in_opened_line("claude", true), "Sign in on the page that opens in your browser.");
    assert_eq!(sign_in_opened_line("antigravity", false), "Sign in on the page that opens in your browser.");
    // These two ask in their own window.
    assert_eq!(sign_in_opened_line("kilo", false), "Finish in the window that opened.");
    assert_eq!(sign_in_opened_line("muse", false), "Finish in the window that opened.");
    assert_eq!(
        sign_in_opened_line("antigravity", true),
        "In the window that opened, type /logout, then /login, and choose the account.",
    );
}

#[test]
fn antigravity_runs_version_and_models_concurrently_and_coalesces() {
    use std::sync::{Arc, Barrier, atomic::{AtomicUsize, Ordering}};
    // `--version`, `models` and, since 27 Nov 2026, `acp --help`: all three at once.
    let barrier = Arc::new(Barrier::new(3));
    let calls = Arc::new(AtomicUsize::new(0));
    let find = |_: &str| Some(std::path::PathBuf::from("/usr/local/bin/agy"));
    let run = {
        let barrier = barrier.clone();
        let calls = calls.clone();
        move |_: &std::path::Path, args: &[&str]| {
            calls.fetch_add(1, Ordering::SeqCst);
            // Only returns if both threads enter concurrently.
            barrier.wait();
            if args == ["--version"] {
                Some(Answer { exit: Some(0), stdout: "1.2.17\n".into(), stderr: String::new(), timed_out: false })
            } else if args == ["acp", "--help"] {
                Some(Answer { exit: Some(0), stdout: String::new(), stderr: "Usage: agy acp [flags]\n\nStart the Agent Client Protocol (ACP) stdio server\n".into(), timed_out: false })
            } else {
                Some(Answer { exit: Some(0), stdout: "Fetching available models...\ngemini-3.8-flash-high\tGemini 3.8 Flash (High)\n".into(), stderr: String::new(), timed_out: false })
            }
        }
    };
    let probe = AntigravityProbe::default();
    let pending = probe.pending_record(true);
    assert!(pending.installed && !pending.ready && pending.checking && pending.auth == Auth::Unknown);
    let found = probe.discovery_record(&find, &run);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(found.status, Probe::Ready);
    assert_eq!(found.version.as_deref(), Some("1.2.17"));
}

#[test]
fn antigravity_discovery_keeps_what_agy_acp_help_said_for_the_turn() {
    // A file that is there but cannot run: what the turn reads afterwards can only be what the sweep kept.
    let dir = std::env::temp_dir().join(format!("locust-agy-sweep-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let agy = dir.join("agy");
    std::fs::write(&agy, "not a program").unwrap();
    let path = agy.clone();
    let find = move |_: &str| Some(path.clone());
    let run = |_: &std::path::Path, args: &[&str]| match args {
        ["--version"] => Some(Answer { exit: Some(0), stdout: "1.5.18\n".into(), stderr: String::new(), timed_out: false }),
        ["acp", "--help"] => Some(Answer { exit: Some(0), stdout: String::new(), stderr: "Start the Agent Client Protocol (ACP) stdio server\n".into(), timed_out: false }),
        _ => Some(Answer { exit: Some(0), stdout: "gemini-3.8-flash-low\tGemini 3.8 Flash (Low)\n".into(), stderr: String::new(), timed_out: false }),
    };
    discover_antigravity_concurrent(&find, &run);
    assert!(crate::runtime::antigravity::agy_speaks_acp(&agy), "the sweep's reading of `agy acp --help` is kept for the turn");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn antigravity_timeout_is_probe_failed_not_auth_required_and_pending_models_not_cached() {
    let find = |_: &str| Some(std::path::PathBuf::from("/usr/local/bin/agy"));
    let timed_out = |_: &std::path::Path, args: &[&str]| {
        if args == ["--version"] {
            Some(Answer { exit: Some(0), stdout: "1.2.17\n".into(), stderr: String::new(), timed_out: false })
        } else {
            Some(Answer { exit: None, stdout: String::new(), stderr: String::new(), timed_out: true })
        }
    };
    let found = discover_antigravity_concurrent(&find, &timed_out);
    assert_eq!(found.status, Probe::ProbeFailed);
    assert_eq!(found.auth, Auth::Unknown);
    assert!(crate::models::antigravity_model_list_is_pending(found.installed, found.status));
    assert!(!crate::models::antigravity_model_list_is_pending(true, Probe::Ready));
    assert!(!crate::models::antigravity_model_list_is_pending(true, Probe::AuthRequired));
    assert!(!crate::models::antigravity_model_list_is_pending(false, Probe::ProbeFailed));

    let signed_out = |_: &std::path::Path, args: &[&str]| {
        if args == ["--version"] {
            Some(Answer { exit: Some(0), stdout: "1.2.17\n".into(), stderr: String::new(), timed_out: false })
        } else {
            Some(Answer { exit: Some(1), stdout: "Please sign in\n".into(), stderr: String::new(), timed_out: false })
        }
    };
    let found_out = discover_antigravity_concurrent(&find, &signed_out);
    assert_eq!(found_out.status, Probe::AuthRequired);
    assert_eq!(found_out.auth, Auth::Unauthenticated);
}

// ---- an-unsupported-opencode-version-reaches-the-window.test.ts ----
fn opencode_at(version: &str) -> Found {
    let g: Value = serde_json::from_str(include_str!("../../parity/discovery.json")).unwrap();
    let well = g["well"]["opencode"].clone();
    let help = std::fs::read_to_string(format!("{}/../parity/agents/opencode-help.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let version = version.to_owned();
    let find = |c: &str| (c == "opencode").then(|| std::path::PathBuf::from("/usr/local/bin/opencode"));
    let run = |_: &std::path::Path, args: &[&str]| -> Option<Answer> {
        Some(match args.join(" ").as_str() {
            "--version" => ok(&version),
            "run --help" => ok(&help),
            "models --verbose" => ok(well["models"].as_str().unwrap()),
            _ => ok(well["ready"].as_str().unwrap()),
        })
    };
    let exists = |_: &std::path::Path| true;
    let seams = Seams { find: &find, run: &run, exists: &exists, home: Some("/home/someone".into()), xdg_config_home: None, recall: None };
    discover_one("opencode", &seams).unwrap()
}

#[test]
fn an_agent_whose_help_lacks_a_flag_locust_needs_is_too_old_and_not_silent() {
    let shown = |help: Answer| {
        let find = |c: &str| (c == "codex").then(|| std::path::PathBuf::from("/usr/local/bin/codex"));
        let run = |_: &std::path::Path, args: &[&str]| -> Option<Answer> {
            Some(if args.last() == Some(&"--help") { help.clone() } else { ok("codex-cli 0.153.0") })
        };
        let exists = |_: &std::path::Path| true;
        let seams = Seams { find: &find, run: &run, exists: &exists, home: Some("/home/someone".into()), xdg_config_home: None, recall: None };
        discover_one("codex", &seams).unwrap()
    };
    let old = shown(ok("Usage: codex exec [PROMPT]"));
    assert_eq!((probe_word(old.status), old.ready), ("unsupported", false), "{old:?}");
    assert_eq!(old.unsupported_note.as_deref(), Some("This version of Codex CLI is too old for Locust. Update it, then check again."));
    // Help that said nothing tells nothing of its age.
    assert_eq!(probe_word(shown(ok("")).status), "probe-failed");
}

// case: reaches the window as unsupported, with why and what to do
#[test]
fn an_opencode_locust_does_not_run_yet_reaches_the_window_as_unsupported_with_why_and_what_to_do() {
    let shown = opencode_at("opencode v3.0.0");
    assert_eq!((probe_word(shown.status), shown.ready), ("unsupported", false), "{shown:?}");
    let note = shown.unsupported_note.unwrap();
    assert!(note.contains("OpenCode 3.0.0 is installed; this Locust supports OpenCode 1 and OpenCode 2."), "{note}");
    assert!(note.contains("OpenCode 1 or OpenCode 2"));
}

// case: leaves every other runtime as it was (control)
#[test]
fn a_supported_opencode_is_left_as_it_was() {
    let shown = opencode_at("1.19.5");
    assert_eq!((probe_word(shown.status), shown.ready), ("ready", true), "{shown:?}");
    assert_eq!(shown.unsupported_note, None);
}

// ---- qa-0365-fresh.test.ts ----
// case: is not reported to the window as signed in
// case: still reports a runtime whose readiness DOES mean an account
#[test]
fn a_ready_opencode_is_not_said_to_be_signed_in_and_a_ready_codex_is() {
    // OpenCode answers its model list with no account at all: ready says the CLI works, not that anyone signed in.
    let opencode = opencode_at("1.19.5");
    assert!(opencode.ready);
    assert_eq!(auth_word(opencode.auth), "not-applicable");
    // The control: Codex's readiness is its sign-in.
    let g: Value = serde_json::from_str(include_str!("../../parity/discovery.json")).unwrap();
    let well = g["well"]["codex"].clone();
    let help = std::fs::read_to_string(format!("{}/../parity/agents/codex-help.txt", env!("CARGO_MANIFEST_DIR"))).unwrap_or_default();
    let find = |c: &str| (c == "codex").then(|| std::path::PathBuf::from("/usr/local/bin/codex"));
    let run = |_: &std::path::Path, args: &[&str]| -> Option<Answer> {
        let joined = args.join(" ");
        Some(if joined == "--version" { ok(well["version"].as_str().unwrap()) } else if joined.ends_with("--help") { ok(&help) } else { ok(well["ready"].as_str().unwrap()) })
    };
    let exists = |_: &std::path::Path| true;
    let seams = Seams { find: &find, run: &run, exists: &exists, home: Some("/home/someone".into()), xdg_config_home: None, recall: None };
    let codex = discover_one("codex", &seams).unwrap();
    assert!(codex.ready, "{codex:?}");
    assert_eq!(auth_word(codex.auth), "authenticated");
}

// ---- a-slow-agent-row-says-it-is-being-checked.test.ts and an-unsupported-opencode-version-is-not-offered.test.ts ----
fn opencode_row(status: Probe, ready: bool, checking: bool, note: Option<&str>) -> Found {
    Found {
        id: "opencode".into(),
        display_name: "OpenCode".into(),
        installed: true,
        version: None,
        auth: Auth::NotApplicable,
        ready,
        status,
        unsupported_note: note.map(Into::into),
        through_cli: false,
        checking,
    }
}
// case: says it is being checked, and that Locust asks again -- not that it did not answer its version probe
// case: still says what it always did for an agent that really did not answer
#[test]
fn an_agent_still_being_checked_says_so_and_one_that_did_not_answer_says_that() {
    let row = row_status(&opencode_row(Probe::ProbeFailed, false, true, None), Integration::Live, false, None);
    assert_eq!((row.tag, row.selectable), ("CHECKING", false));
    assert!(row.detail.contains("OpenCode is still being checked"), "{}", row.detail);
    for wrong in ["version probe", "sign", "could not be reached"] {
        assert!(!row.detail.to_lowercase().contains(wrong), "{}", row.detail);
    }
    let silent = row_status(&opencode_row(Probe::ProbeFailed, false, false, None), Integration::Live, false, None);
    assert!(silent.detail.contains("did not answer its version probe in time"), "{}", silent.detail);
}
// case: is not offered in the picker, and says why rather than "checking"
#[test]
fn an_unsupported_opencode_is_not_offered_and_says_why() {
    let note = "OpenCode 3.0.0 is installed; this Locust supports OpenCode 1 and OpenCode 2.";
    let row = row_status(&opencode_row(Probe::Unsupported, false, false, Some(note)), Integration::Live, false, None);
    assert_eq!((row.tag, row.selectable, row.detail.as_str()), ("UNAVAILABLE", false, note));
}

// apps/desktop/src/main/qa-0365-fresh.test.ts:62
// case: still reports a signed-out runtime as signed out
#[test]
fn a_signed_out_codex_is_unauthenticated_in_the_agents_row() {
    let found = discover_one("codex", &Seams {
        find: &|command| (command == "codex").then(|| "/synthetic/codex".into()),
        run: &|_, args| Some(match args {
            ["--version"] => ok("codex-cli 0.174.0"),
            ["exec", "--help"] => ok("--json stdin --cd --sandbox read-only"),
            ["login", "status"] => Answer { exit: Some(1), stdout: "Not logged in".into(), ..Answer::default() },
            other => panic!("unexpected readiness check {other:?}"),
        }),
        exists: &|_| false,
        home: None,
        xdg_config_home: None,
        recall: None,
    }).unwrap();
    assert_eq!(auth_word(found.auth), "unauthenticated");
    assert_eq!(found.status, Probe::AuthRequired);
    assert!(!found.ready);
}

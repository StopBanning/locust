//! The command grid: Electron's own builders against Rust's, for every agent, mode and option a turn can carry.
//!
//! `parity/commands.json` is written by `scripts/command-grid.mjs` from Electron's TypeScript (it names the Electron
//! commit). For each case this test builds what the Rust engine would send, the way `native.rs` puts a turn's command
//! together, and compares. The ten guard differences are checked separately. Other differences are listed in
//! `parity/commands-not-yet.txt`. The list may only shrink: a new difference fails, and so does a listed case that
//! now matches until it is taken off the list.
//!
//! `LOCUST_WRITE_NOT_YET=1 cargo test -p locust-core command_grid` rewrites the list, with each case's first
//! difference beside it.
//!
//! The adapter below mirrors `native.rs` (`command_for_turn`, Claude's Approve-each swap, the permission bridge and
//! the browser registration). Paths those make at run time are replaced by the grid's placeholders. When B3 moves
//! that composition into one pure builder, this test calls it instead.

use crate::approval::Mode;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const WORKSPACE: &str = "/work/project";
const REFERENCE: &str = "/work/reference";
const SKILLS: &str = "/locust/skills";
const BRIDGE: &str = "/locust/bridge/mcp.json";
const BROWSER: &str = "/locust/browser/mcp.json";
const GUARD_SETTINGS: &str = "/locust/guard/settings.json";
const GUARD_PLUGIN: &str = "/locust/guard";
const BROWSER_COPILOT: &str = "/locust/browser/copilot-mcp.json";
const OPENCODE_GUARD: &str = "file:///guard/locust-command-guard.mjs";
const COPILOT_SESSION: &str = "00000000-0000-4000-8000-000000000000";
/// Both placeholders are replaced by the prompt file's path before Muse starts.
const TS_PROMPT_FILE: &str = "<locust:prompt-file>";

const CLAUDE_GUARD_REASON: &str = "Native always passes the command guard settings. Electron's host never omits them.";
const OPENCODE_GUARD_REASON: &str = "Native always loads the command guard plugin. Electron's host never omits it.";
const DIFFERS_ON_PURPOSE: &[(&str, &str)] = &[
    ("claude/accept-edits/no-guard", CLAUDE_GUARD_REASON),
    ("claude/approve-each/no-guard", CLAUDE_GUARD_REASON),
    ("claude/ask/no-guard", CLAUDE_GUARD_REASON),
    ("claude/auto/no-guard", CLAUDE_GUARD_REASON),
    ("claude/plan/no-guard", CLAUDE_GUARD_REASON),
    ("opencode/accept-edits/no-guard", OPENCODE_GUARD_REASON),
    ("opencode/approve-each/no-guard", OPENCODE_GUARD_REASON),
    ("opencode/ask/no-guard", OPENCODE_GUARD_REASON),
    ("opencode/auto/no-guard", OPENCODE_GUARD_REASON),
    ("opencode/plan/no-guard", OPENCODE_GUARD_REASON),
];

type Env = BTreeMap<String, String>;

fn text<'a>(case: &'a Value, key: &str) -> Option<&'a str> {
    case[key].as_str()
}

/// What the Rust engine would run for this case: its arguments and the environment it sets, or its refusal.
fn rust_command(case: &Value) -> Result<(Vec<String>, Env), String> {
    let runtime = text(case, "runtime").unwrap();
    let mode = Mode::parse(text(case, "mode").unwrap()).unwrap();
    let model = text(case, "model");
    let effort = text(case, "effort");
    let resume = text(case, "resume");
    let browser = case["browser"].as_bool().unwrap();
    let folder = Path::new(WORKSPACE);
    let references: Vec<&str> = if case["references"] == true { vec![REFERENCE] } else { vec![] };
    let skills: Option<&str> = (case["skills"] == true).then_some(SKILLS);
    let mut env = Env::new();
    let mut args: Vec<String> = match runtime {
        "claude" => {
            // native.rs sets claude::RUN_ENV on every Claude turn (the background-task switch).
            for (key, value) in super::claude::RUN_ENV {
                env.insert((*key).into(), (*value).into());
            }
            let connectors: Vec<&str> = case["connectors"]
                .as_array().unwrap().iter().map(|name| name.as_str().unwrap()).collect();
            crate::native::claude_args_for_turn(
                super::claude::PrintOptions {
                    mode,
                    bridge: Some(BRIDGE),
                    browser: browser.then_some(BROWSER),
                    guard_settings: Some(GUARD_SETTINGS),
                    model,
                    effort,
                    resume,
                    fork: case["fork"].as_bool().unwrap(),
                    references: &references,
                    skills: skills.as_slice(),
                    connectors: &connectors,
                    ..Default::default()
                },
                false,
            )?
        }
        "codex" => super::codex::app_server_args(Some("0.160.0")),
        "cursor" => {
            if let Some(why) = super::cursor::refusal(mode, effort) {
                return Err(why.into());
            }
            super::cursor::print_args(folder, mode, model, resume, skills).map_err(|e| e.to_string())?
        }
        "copilot" => {
            if mode == Mode::ApproveEach {
                let mut a = vec!["--acp".to_string(), super::copilot::EXCLUDED_TOOLS.into()];
                if let Some(m) = model {
                    a.extend(["--model".into(), m.into()]);
                }
                if let Some(e) = effort {
                    a.extend(["--effort".into(), e.into()]);
                }
                if let Some(dir) = skills {
                    a.extend(["--plugin-dir".into(), dir.into()]);
                }
                a
            } else {
                let session = resume.is_none().then_some(COPILOT_SESSION);
                super::copilot::prompt_args("Say hi.", mode, model, effort, resume, session, &references, skills)
            }
        }
        // An agy without `agy acp` still gets `-p`, which is what this Electron runs. antigravity_tests.rs has the other.
        "antigravity" => {
            if mode == Mode::ApproveEach {
                return Err("Antigravity does not support Approve-each in the native driver.".into());
            }
            super::antigravity::print_args(mode, model, effort, resume, &references, skills)
        }
        "muse" => {
            if mode == Mode::ApproveEach {
                return Err("Muse does not support Approve-each in the native driver.".into());
            }
            super::muse::exec_args(folder, mode, model, effort, resume)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|a| if a == super::muse::PROMPT_FILE_PLACEHOLDER { TS_PROMPT_FILE.into() } else { a })
                .collect()
        }
        // OpenCode 1 through its local server (opencode.rs), configured by opencode_config::configure.
        "opencode" => {
            let config = super::opencode_config::with_references(super::opencode_config::legacy_config(mode, Some(OPENCODE_GUARD)), mode, &references);
            env.insert("OPENCODE_CONFIG_CONTENT".into(), config.to_string());
            if matches!(mode, Mode::Ask | Mode::Plan) {
                env.insert("OPENCODE_PURE".into(), "1".into());
            }
            ["serve", "--port", "0", "--hostname", "127.0.0.1"].map(String::from).to_vec()
        }
        other => panic!("no Rust adapter for {other}"),
    };
    // native.rs: Copilot's guard plugin, appended before the browser registration.
    if runtime == "copilot" && case["guard"].as_bool().unwrap() {
        args.extend(["--plugin-dir".into(), GUARD_PLUGIN.into()]);
    }
    // browser_tools::Registration::prepare
    if browser {
        match runtime {
            // Claude's browser file is in print_args' one --mcp-config.
            "copilot" => {
                let mut command = std::process::Command::new("copilot");
                command.args(args);
                super::copilot::add_browser_config(&mut command, Path::new(BROWSER_COPILOT));
                args = command.get_args().map(|arg| arg.to_str().unwrap().to_owned()).collect();
            }
            "opencode" => {
                let mut op: Value = serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
                op["mcp"]["locust_browser"] = serde_json::json!({"type":"local","command":["/locust/locust-native","--browser-bridge","/locust/browser/host"],"environment":{},"enabled":true});
                op["permission"]["locust_browser_*"] = serde_json::json!("allow");
                env.insert("OPENCODE_CONFIG_CONTENT".into(), op.to_string());
            }
            _ => {}
        }
    }
    if runtime == "opencode" && skills.is_some() {
        let op: Value = serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        env.insert("OPENCODE_CONFIG_CONTENT".into(), super::opencode_config::with_skills(op, skills, &[]).to_string());
    }
    Ok((args, env))
}

/// Colin's ask 50 (7 Dec 2026, round 32): each agent's own plan mode, ask and to-do tools in place of Locust's pasted
/// text. These differ from Electron on purpose. Each is checked to be there, then put back to what Electron builds, so
/// the rest of the command is still compared with Electron's.
fn colins_ask_50(case: &Value, rust: Result<(Vec<String>, Env), String>) -> Result<(Vec<String>, Env), String> {
    let id = text(case, "id").unwrap();
    let mode = Mode::parse(text(case, "mode").unwrap()).unwrap();
    let Ok((mut args, mut env)) = rust else { return rust };
    if text(case, "runtime") == Some("claude") && mode == Mode::Plan {
        // Claude Code's own plan mode, where Electron sends `default` (commands.ts:1005 at 3f8b2e0b2).
        let at = args
            .windows(2)
            .position(|pair| pair == ["--permission-mode", "plan"])
            .unwrap_or_else(|| panic!("{id}: Plan starts Claude Code in its own plan mode"));
        args[at + 1] = "default".into();
    }
    if text(case, "runtime") == Some("claude") {
        // Claude Code's own ask and plan tools beside the bridge (every mode but Auto) and its own to-do tools in every
        // mode, after the tools Electron lists; Plan's plan file Write and Edit last (9 Dec 2026, Claude Code 2.1.336
        // writes its plan to <config>/plans; the bridge refuses them anywhere else, permission_bridge::plan_write_answer).
        let at = args.iter().position(|a| a == "--tools").unwrap_or_else(|| panic!("{id}: no --tools"));
        let own = match mode {
            Mode::Auto => ",TaskCreate,TaskUpdate",
            Mode::Plan => ",AskUserQuestion,ExitPlanMode,TaskCreate,TaskUpdate,Write,Edit",
            _ => ",AskUserQuestion,ExitPlanMode,TaskCreate,TaskUpdate",
        };
        let listed = args[at + 1].strip_suffix(own).unwrap_or_else(|| panic!("{id}: {own} ends the tools: {}", args[at + 1]));
        args[at + 1] = listed.to_owned();
    }
    if text(case, "runtime") == Some("antigravity") && mode == Mode::Plan {
        // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode. Electron sends no mode either, so the rest is compared as it is.
        assert!(!args.windows(2).any(|pair| pair == ["--mode", "plan"]), "{id}: Plan sends agy no --mode plan");
    }
    if text(case, "runtime") == Some("opencode") && mode == Mode::Plan {
        // OpenCode's own plan agent, asking what the run asks once the process is spawned (opencode.rs), where
        // Electron configures no agent.
        let config = env.get_mut("OPENCODE_CONFIG_CONTENT").unwrap_or_else(|| panic!("{id}: no OpenCode config"));
        let mut parsed = super::opencode_config::plan_agent_as_run(serde_json::from_str(config).unwrap());
        let agent = parsed.as_object_mut().unwrap().remove("agent");
        assert_eq!(agent, Some(serde_json::json!({"plan": {"permission": parsed["permission"].clone()}})), "{id}: Plan configures OpenCode's plan agent");
        *config = parsed.to_string();
    }
    Ok((args, env))
}

/// The first way the two commands differ, in a line; None when they are the same.
fn difference(case: &Value, rust: Result<(Vec<String>, Env), String>) -> Option<String> {
    let electron = &case["electron"];
    // A mode Electron's app never offers this agent: no person can reach it there, so Rust refusing it is a match.
    if case["offered"] == false {
        return match rust {
            Err(_) => None,
            Ok(_) => Some("Electron's app never offers this mode for this agent; Rust builds it".into()),
        };
    }
    match (electron.get("refused").and_then(Value::as_str), rust) {
        (Some(_), Err(_)) => None,
        (Some(why), Ok(_)) => Some(format!("Electron refuses ({why}); Rust builds it")),
        (None, Err(why)) => Some(format!("Rust refuses ({why})")),
        (None, Ok((args, env))) => {
            let want: Vec<String> =
                electron["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_owned()).collect();
            // The stored Electron grid is from the Unix builder. Electron
            // codex-mission.test.ts:1641 explicitly omits this pair on
            // Windows, which refuses the native Cursor sandbox flag.
            #[cfg(windows)]
            let want={
                let mut want=want;
                if case["runtime"]=="cursor"&&matches!(text(case,"mode"),Some("ask"|"plan")){
                    let at=want.windows(2).position(|pair|pair==["--sandbox","enabled"])
                        .expect("Unix oracle includes precisely the Cursor read-only sandbox pair");
                    want.drain(at..at+2);
                    assert!(!want.iter().any(|argument|argument=="--sandbox"),"only that one platform pair differs");
                }
                want
            };
            if args != want {
                let have: BTreeSet<&String> = args.iter().collect();
                let need: BTreeSet<&String> = want.iter().collect();
                let missing: Vec<&str> = want.iter().filter(|a| !have.contains(a)).map(String::as_str).collect();
                let extra: Vec<&str> = args.iter().filter(|a| !need.contains(a)).map(String::as_str).collect();
                return Some(match (missing.is_empty(), extra.is_empty()) {
                    (true, true) => "same arguments in another order".into(),
                    _ => format!("Rust lacks {missing:?}; Rust adds {extra:?}"),
                });
            }
            let want_env = electron["env"].as_object().unwrap();
            for (key, value) in want_env {
                let value = value.as_str().unwrap();
                match env.get(key) {
                    None => return Some(format!("Rust does not set {key}")),
                    Some(have) if key.ends_with("CONFIG_CONTENT") => {
                        let (a, b): (Value, Value) =
                            (serde_json::from_str(have).unwrap(), serde_json::from_str(value).unwrap());
                        if a != b {
                            return Some(format!("{key} differs: {}", json_difference(&b, &a, "")));
                        }
                    }
                    Some(have) if have != value => return Some(format!("{key} is {have:?}, Electron {value:?}")),
                    _ => {}
                }
            }
            for key in env.keys() {
                if !want_env.contains_key(key) {
                    return Some(format!("Rust also sets {key}"));
                }
            }
            None
        }
    }
}

/// Where two JSON values first part, as a path.
fn json_difference(electron: &Value, rust: &Value, at: &str) -> String {
    match (electron, rust) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                match b.get(k) {
                    None => return format!("Rust lacks {at}/{k}"),
                    Some(w) if w != v => return json_difference(v, w, &format!("{at}/{k}")),
                    _ => {}
                }
            }
            for k in b.keys() {
                if !a.contains_key(k) {
                    return format!("Rust adds {at}/{k}");
                }
            }
            format!("{at} differs")
        }
        _ => format!("{at}: Electron {electron}, Rust {rust}"),
    }
}

/// Verify the guard is present in Rust, then compare everything else to Electron.
fn check_guard_difference(case: &Value, rust: Result<(Vec<String>, Env), String>, reason: &str) {
    let id = text(case, "id").unwrap();
    assert_eq!(case["guard"], false, "{id} must be an Electron fixture without the guard");
    let (mut args, mut env) = rust.unwrap_or_else(|err| panic!("{id}: {err}"));
    match text(case, "runtime").unwrap() {
        "claude" => {
            let guard = args
                .windows(2)
                .position(|pair| pair == ["--settings", GUARD_SETTINGS])
                .unwrap_or_else(|| panic!("{id}: {reason} Guard settings are missing."));
            args.drain(guard..guard + 2);
        }
        "opencode" => {
            let config = env.get_mut("OPENCODE_CONFIG_CONTENT").unwrap();
            let mut parsed: Value = serde_json::from_str(config).unwrap();
            let plugin = parsed.as_object_mut().unwrap().remove("plugin");
            assert_eq!(plugin, Some(serde_json::json!([OPENCODE_GUARD])), "{id}: {reason}");
            *config = parsed.to_string();
        }
        runtime => panic!("{id}: no guard comparison for {runtime}"),
    }
    let other = difference(case, Ok((args, env)));
    assert!(other.is_none(), "{id} differs beyond the command guard: {other:?}");
}

#[test]
fn the_claude_command_grid_distinguishes_forks_from_ordinary_resumes() {
    let grid: Value = serde_json::from_str(include_str!("../../../parity/commands.json")).unwrap();
    for case in grid["cases"].as_array().unwrap() {
        if text(case, "runtime") == Some("claude") {
            let (args, _) = rust_command(case).unwrap();
            let expected = case["fork"] == true && text(case, "resume").is_some();
            assert_eq!(
                args.iter().any(|arg| arg == "--fork-session"),
                expected,
                "{}",
                case["id"]
            );
        }
    }
}

#[test]
fn rust_builds_what_electron_builds_or_the_case_is_listed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../parity");
    let grid: Value = serde_json::from_str(&std::fs::read_to_string(root.join("commands.json")).unwrap()).unwrap();
    let cases = grid["cases"].as_array().unwrap();
    assert!(cases.len() >= 300, "the grid has {} cases; it should have at least 300", cases.len());
    let mut intentional: BTreeMap<_, _> = DIFFERS_ON_PURPOSE.iter().copied().collect();
    assert_eq!(DIFFERS_ON_PURPOSE.len(), 10, "review any change to the intentional differences");
    assert_eq!(intentional.len(), DIFFERS_ON_PURPOSE.len(), "duplicate intentional difference");
    let differs: BTreeMap<String, String> = cases
        .iter()
        .filter_map(|case| {
            let id = text(case, "id").unwrap();
            let rust = colins_ask_50(case, rust_command(case));
            if let Some(reason) = intentional.remove(id) {
                check_guard_difference(case, rust, reason);
                return None;
            }
            difference(case, rust).map(|why| (id.to_owned(), why))
        })
        .collect();
    assert!(intentional.is_empty(), "intentional differences missing from the grid: {intentional:?}");
    let list_path = root.join("commands-not-yet.txt");
    let listed: BTreeSet<String> = std::fs::read_to_string(&list_path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').next().unwrap().to_owned())
        .collect();
    let new: Vec<String> =
        differs.iter().filter(|(id, _)| !listed.contains(*id)).map(|(id, why)| format!("{id}: {why}")).collect();
    assert!(new.is_empty(), "Rust now differs from Electron in cases not on the list:\n{}", new.join("\n"));
    eprintln!(
        "command grid: {} of {} cases match Electron {}, {} differ on purpose, {} still differ",
        cases.len() - DIFFERS_ON_PURPOSE.len() - differs.len(),
        cases.len(),
        grid["electronCommit"].as_str().unwrap_or("?"),
        DIFFERS_ON_PURPOSE.len(),
        differs.len()
    );
    if std::env::var_os("LOCUST_WRITE_NOT_YET").is_some() {
        let mut out = format!(
            "# Command grid cases where Rust does not yet build what Electron {} builds.\n\
             # Written by LOCUST_WRITE_NOT_YET=1 cargo test -p locust-core command_grid; may only shrink.\n",
            grid["electronCommit"].as_str().unwrap_or("?")
        );
        for (id, why) in &differs {
            out.push_str(&format!("{id}\t{why}\n"));
        }
        std::fs::write(&list_path, out).unwrap();
    } else {
        let fixed: Vec<_> = listed.iter().filter(|id| !differs.contains_key(*id)).map(String::as_str).collect();
        assert!(
            fixed.is_empty(),
            "these cases match or differ on purpose; take them off parity/commands-not-yet.txt:\n{}",
            fixed.join("\n")
        );
    }
}

//! codex-and-opencode-teammates-get-their-skills.test.ts:197-204 over codex-mission.ts:2546-2548 and 3432-3434 (at
//! 3f8b2e0b2): the mission service hands the run's skills folder to Codex (on its app-server), OpenCode, Copilot,
//! Antigravity and Cursor, and removes it when the run is over. Electron's case reads its own source; here native's
//! turn start is driven for each agent, and the copy is looked for on disk while the agent runs and after.
use super::*;

/// A skill in Locust's own library, so every run that reads skills gets a copy of it.
fn a_skill(t: &Temp) {
    let skill = t.store().root().join("skill-library/skills/review/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, "---\nname: review\ndescription: Review a change.\n---\nRead twice.\n").unwrap();
}

/// The copies of the run's skills on disk, by name, while the agent ran (`None`: the agent never started).
fn copies_while_running(runtime: &str) -> (Option<Vec<String>>, Vec<PathBuf>) {
    let t = Temp::new();
    a_skill(&t);
    let copies = t.store().root().join("run-skills");
    let seen = t.0.join("agent-saw.json");
    let script = t.0.join("agent-looks.py");
    fs::write(&script, format!(r#"import json, os
here = {copies:?}
open({seen:?}, 'w').write(json.dumps(sorted(os.listdir(here)) if os.path.isdir(here) else []))
"#)).unwrap();
    let _installed = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])));
    let agent = Teammate { id: format!("tm_{runtime}"), runtime: Some(runtime.into()), model: None, ..codex(&t) };
    let started = send(Send { teammate: agent, model: None, ..job(&t, None, "Review.") }).unwrap();
    finished(&started.conversation_id);
    let saw = fs::read_to_string(&seen).ok().map(|text| serde_json::from_str::<Vec<String>>(&text).unwrap());
    let after = fs::read_dir(&copies).map(|dir| dir.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    (saw, after)
}

// case: hands the folder to Codex on its app-server, OpenCode, Copilot and Antigravity, never on a cloud computer, and removes it after
#[test]
fn codex_opencode_copilot_antigravity_and_cursor_runs_have_the_skills_folder_while_they_run_and_not_after() {
    for runtime in ["codex", "opencode", "copilot", "antigravity", "cursor"] {
        let (saw, after) = copies_while_running(runtime);
        let saw = saw.unwrap_or_else(|| panic!("{runtime} was started"));
        assert_eq!(saw.len(), 1, "{runtime} had its copy of the skills while it ran: {saw:?}");
        assert_eq!(after, Vec::<PathBuf>::new(), "{runtime}'s copy went when the run ended");
    }
}

/// Claude Code is handed its skills as plugins of its own (claude-skills.ts), never the run folder; an agent outside the
/// list (codex-mission.ts:2547) is handed nothing.
#[test]
fn a_claude_or_muse_run_is_handed_no_run_skills_folder() {
    for runtime in ["claude", "muse"] {
        let (saw, after) = copies_while_running(runtime);
        assert_eq!(saw.unwrap_or_default(), Vec::<String>::new(), "{runtime} is handed no run folder");
        assert_eq!(after, Vec::<PathBuf>::new(), "{runtime}");
    }
}

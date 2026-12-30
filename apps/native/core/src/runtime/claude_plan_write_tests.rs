//! Plan mode's plan file (9 Dec 2026, Claude Code 2.1.336): Plan writes its plan to `<config>/plans/<name>.md` before
//! ExitPlanMode. Locust gives Plan Write and Edit beside the bridge, and the bridge lets them reach that folder and
//! nothing else, with no card (docs/KNOWN-DIFFERENCES.md, "Claude: the turn's model and window").
use super::*;
#[cfg(unix)]
use crate::approval::Channel;
use std::fs;

/// A fresh folder for one test, with `config/plans` and a `project` beside it.
fn folders(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("lpw-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let plans = root.join("config").join("plans");
    let project = root.join("project");
    fs::create_dir_all(&plans).unwrap();
    fs::create_dir_all(&project).unwrap();
    (root, plans, project)
}

fn write(path: &str) -> Value {
    json!({"file_path": path, "content": "# Plan\n1. One step\n"})
}

fn allowed(answer: &Option<Value>) -> bool {
    answer.as_ref().is_some_and(|a| a["behavior"] == "allow")
}

fn refused(answer: &Option<Value>) -> bool {
    answer.as_ref().is_some_and(|a| a["behavior"] == "deny" && a["message"] == PLAN_WRITE_REFUSED)
}

#[test]
fn a_write_into_the_plans_folder_is_allowed_with_its_own_input() {
    let (root, plans, project) = folders("inside");
    let input = write(&plans.join("add-a-flag.md").to_string_lossy());
    let answer = plan_write_answer(&plans, &project.to_string_lossy(), "Write", &input);
    assert!(allowed(&answer));
    assert_eq!(answer.unwrap()["updatedInput"], input, "the write goes ahead exactly as Claude asked");
    // An edit of the plan it already wrote, too.
    let edit = json!({"file_path": plans.join("add-a-flag.md"), "old_string": "One", "new_string": "First"});
    assert!(allowed(&plan_write_answer(&plans, &project.to_string_lossy(), "Edit", &edit)));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_write_in_the_project_is_refused_and_says_why() {
    let (root, plans, project) = folders("project");
    let cwd = project.to_string_lossy().into_owned();
    for tool in ["Write", "Edit", "MultiEdit"] {
        let answer = plan_write_answer(&plans, &cwd, tool, &write(&project.join("hello.py").to_string_lossy()));
        assert!(refused(&answer), "{tool}");
    }
    let notebook = json!({"notebook_path": project.join("n.ipynb"), "new_source": "x"});
    assert!(refused(&plan_write_answer(&plans, &cwd, "NotebookEdit", &notebook)));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn a_climb_out_of_a_linked_folder_and_a_link_to_a_file_not_made_yet_are_refused() {
    let (root, plans, project) = folders("link-climb");
    let cwd = project.to_string_lossy().into_owned();
    fs::create_dir_all(project.join("nested")).unwrap();
    std::os::unix::fs::symlink(project.join("nested"), plans.join("sub")).unwrap();
    // By name this is plans/hello.py; the system goes through the link first and writes project/hello.py.
    let climb = format!("{}/sub/../hello.py", plans.to_string_lossy());
    assert!(refused(&plan_write_answer(&plans, &cwd, "Write", &write(&climb))));
    // Writing through a link to nothing makes the file it names.
    std::os::unix::fs::symlink(project.join("new.py"), plans.join("p.md")).unwrap();
    assert!(refused(&plan_write_answer(&plans, &cwd, "Write", &write(&plans.join("p.md").to_string_lossy()))));
    // A folder of its own inside the plans folder, and back up from it, is still the plans folder.
    fs::create_dir_all(plans.join("own")).unwrap();
    let inside = format!("{}/own/../plan.md", plans.to_string_lossy());
    assert!(allowed(&plan_write_answer(&plans, &cwd, "Write", &write(&inside))));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn dot_dot_out_of_the_plans_folder_is_refused() {
    let (root, plans, project) = folders("dotdot");
    let escape = format!("{}/../../project/hello.py", plans.to_string_lossy());
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&escape))));
    // Up into a folder that does not exist yet is still out.
    let nowhere = format!("{}/../nowhere/p.md", plans.to_string_lossy());
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&nowhere))));
    // Up out of a folder that does not exist: the missing name cannot hide the climb out.
    let hidden = format!("{}/ghost/../../../project/hello.py", plans.to_string_lossy());
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&hidden))));
    // Down and back into the folder is still the folder.
    let back = format!("{}/../plans/p.md", plans.to_string_lossy());
    assert!(allowed(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&back))));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_relative_path_is_read_from_the_runs_folder() {
    let (root, plans, project) = folders("relative");
    // From the project, "plan.md" is the project's file.
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write("plan.md"))));
    // From the config folder, "plans/p.md" is the plans folder's.
    let config = plans.parent().unwrap().to_string_lossy().into_owned();
    assert!(allowed(&plan_write_answer(&plans, &config, "Write", &write("plans/p.md"))));
    let _ = fs::remove_dir_all(root);
}

// Creating symlinks without elevation is Unix-only.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_plans_folder_is_refused() {
    let (root, plans, project) = folders("link");
    // A folder link inside plans that leads into the project.
    std::os::unix::fs::symlink(&project, plans.join("out")).unwrap();
    let through = plans.join("out").join("hello.py");
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&through.to_string_lossy()))));
    // A file link inside plans to a project file.
    fs::write(project.join("real.py"), "x").unwrap();
    std::os::unix::fs::symlink(project.join("real.py"), plans.join("p.md")).unwrap();
    assert!(refused(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&plans.join("p.md").to_string_lossy()))));
    let _ = fs::remove_dir_all(root);
}

// Creating symlinks without elevation is Unix-only.
#[cfg(unix)]
#[test]
fn a_plans_folder_reached_through_a_link_still_takes_its_plan() {
    // macOS's temp folder is itself a link (/var -> /private/var): both sides are read through their links.
    let (root, plans, project) = folders("linked-config");
    let linked = root.join("linked-config");
    std::os::unix::fs::symlink(plans.parent().unwrap(), &linked).unwrap();
    let target = linked.join("plans").join("p.md");
    assert!(allowed(&plan_write_answer(&plans, &project.to_string_lossy(), "Write", &write(&target.to_string_lossy()))));
    assert!(allowed(&plan_write_answer(&linked.join("plans"), &project.to_string_lossy(), "Write", &write(&plans.join("q.md").to_string_lossy()))));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn the_folder_itself_or_no_path_is_refused() {
    let (root, plans, project) = folders("nopath");
    let cwd = project.to_string_lossy().into_owned();
    assert!(refused(&plan_write_answer(&plans, &cwd, "Write", &write(&plans.to_string_lossy()))));
    assert!(refused(&plan_write_answer(&plans, &cwd, "Write", &json!({"content": "x"}))));
    assert!(refused(&plan_write_answer(&plans, &cwd, "Write", &write(""))));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn every_other_tool_is_asked_as_usual() {
    let (root, plans, project) = folders("others");
    for tool in ["Bash", "Read", "WebFetch", "mcp__notes__save", "Writer"] {
        assert_eq!(plan_write_answer(&plans, &project.to_string_lossy(), tool, &write(&plans.join("p.md").to_string_lossy())), None, "{tool}");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn the_plans_folder_is_the_runs_config_folders() {
    let account = vec![("CLAUDE_CONFIG_DIR", "/data/agent-accounts/account_1".to_owned()), ("ANTHROPIC_API_KEY", String::new())];
    assert_eq!(claude_plans_dir(&account), Some(PathBuf::from("/data/agent-accounts/account_1/plans")));
    // An empty value is no folder: the run falls back to the person's own.
    let empty = vec![("CLAUDE_CONFIG_DIR", String::new())];
    assert_ne!(claude_plans_dir(&empty), Some(PathBuf::from("plans")));
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let expected = config.unwrap_or_else(|| crate::home_folder::path().unwrap().join(".claude"));
    assert_eq!(claude_plans_dir(&empty), Some(expected.join("plans")));
}

/// Sends one request to the bridge and reads its answer.
#[cfg(unix)]
fn ask(bridge: &Bridge, tool: &str, input: Value) -> std::thread::JoinHandle<Value> {
    let mut stream = UnixStream::connect(bridge.dir.join("host")).unwrap();
    writeln!(stream, "{}", json!({"tool_name": tool, "input": input, "tool_use_id": "toolu_1"})).unwrap();
    std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    })
}

// The permission bridge listens on a private Unix socket.
#[cfg(unix)]
#[test]
fn a_plan_runs_bridge_answers_writes_itself_and_asks_the_rest() {
    let (root, plans, project) = folders("bridge");
    let channel = Channel::new();
    let bridge = Bridge::prepare_in(channel.clone(), "plan_mission", "run_plan_mission", &project.to_string_lossy(), Arc::new(AtomicBool::new(false)), Some(plans.clone())).unwrap();
    let inside = ask(&bridge, "Write", write(&plans.join("p.md").to_string_lossy())).join().unwrap();
    assert_eq!(inside["behavior"], "allow");
    let outside = ask(&bridge, "Write", write(&project.join("hello.py").to_string_lossy())).join().unwrap();
    assert_eq!(outside["behavior"], "deny");
    assert_eq!(outside["message"], PLAN_WRITE_REFUSED);
    assert!(channel.waiting().is_empty(), "no card for either write");
    // Anything else still reaches the person.
    let _bash = ask(&bridge, "Bash", json!({"command": "ls"}));
    let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
    while channel.waiting().is_empty() {
        assert!(std::time::Instant::now() < deadline, "the Bash request never reached the person");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(bridge);
    let _ = fs::remove_dir_all(root);
}

// The permission bridge listens on a private Unix socket.
#[cfg(unix)]
#[test]
fn a_bridge_outside_plan_asks_about_a_plans_folder_write_too() {
    let (root, plans, project) = folders("bridge-ask");
    let channel = Channel::new();
    let bridge = Bridge::prepare(channel.clone(), "ask_mission", "run_ask_mission", &project.to_string_lossy(), Arc::new(AtomicBool::new(false))).unwrap();
    let _write = ask(&bridge, "Write", write(&plans.join("p.md").to_string_lossy()));
    let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
    while channel.waiting().is_empty() {
        assert!(std::time::Instant::now() < deadline, "outside Plan a write is the person's to decide");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(bridge);
    let _ = fs::remove_dir_all(root);
}

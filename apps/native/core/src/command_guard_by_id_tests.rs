//! Ids a command ends one after another, read as `endedIds` in resources/locust-command-guard.mjs reads them.

use super::*;
use std::collections::BTreeMap;

fn row(ppid: u32, name: &str, line: &str, created: u64) -> GuardedProcess {
    GuardedProcess { ppid, name: name.into(), line: line.into(), created }
}

/// The person's Chrome (50), under launchd; Locust (900), its agent (901) and the hook's shell (902).
fn look() -> Option<ProcessLook> {
    let table = BTreeMap::from([
        (1, row(0, "launchd", "", 0)),
        (50, row(1, "Google Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", 10)),
        (900, row(1, "locust", "", 100)),
        (901, row(900, "claude", "", 200)),
        (902, row(901, "bash", "", 300)),
    ]);
    Some(ProcessLook { table, root: 900, agent: Some(901), above: vec![902, 901, 900] })
}

fn ctx() -> GuardContext {
    GuardContext { fix_copy: false, started_pids: Vec::new() }
}

// Every id is found, whatever separates one kill from the next.
#[test]
fn every_id_of_kills_in_a_row_is_found() {
    for command in ["kill 100\nkill 200", "kill 100;kill 200", "kill 100 ; kill 200", "kill -9 100&&kill 200"] {
        assert_eq!(ended_ids(command), vec![100, 200], "{command:?}");
    }
}

// The person's Chrome, ended by id after another kill, is refused before it runs.
#[test]
fn the_persons_browser_after_another_kill_is_refused() {
    for command in ["kill 100\nkill 50", "kill 100;kill 50"] {
        let reason = stopped_because_with(command, &ctx(), Some(&look)).unwrap_or_default();
        assert!(reason.contains("process 50 is Chrome, which no teammate started"), "{command:?}: {reason:?}");
    }
}

// A loop's variable written `${p}` is that variable too: its ids are looked up.
#[test]
fn a_loop_ending_its_braced_variable_is_read() {
    assert_eq!(ended_ids("for p in 100 200; do kill -9 ${p}; done"), vec![100, 200]);
    assert_eq!(ended_ids("for p in 100 200; do taskkill //F //PID ${p}; done"), vec![100, 200]);
    let reason = stopped_because_with("for p in 100 50; do kill -9 ${p}; done", &ctx(), Some(&look)).unwrap_or_default();
    assert!(reason.contains("process 50 is Chrome, which no teammate started"), "{reason:?}");
}

// "Everything" names nobody, so it is refused by itself, with or without the process table.
#[test]
fn ending_everything_at_once_is_refused() {
    let commands = [
        "kill -9 -1", "kill -- -1", "kill -s KILL -1; echo done", "kill -KILL -- -1 2>/dev/null", "npm test && kill -15 100 -1",
        "bash -c 'kill -9 -1'", "node -e \"process.kill(-1, 'SIGKILL')\"",
    ];
    for command in commands {
        let reason = stopped_because_with(command, &ctx(), Some(&look)).unwrap_or_default();
        assert!(reason.contains("ends every program of the person's"), "{command:?}: {reason:?}");
        assert!(stopped_because(command, &ctx()).is_some(), "{command:?}");
    }
    // Signal 1 to one process, a job of the shell's own, and a word that only ends in kill.
    for command in ["kill -1 1234", "kill -HUP 1234", "kill %1", "kill -9 -12", "skill -9 -1"] {
        assert_eq!(stopped_because_with(command, &ctx(), Some(&look)), None, "{command:?}");
    }
    // The copy OpenCode runs reads them the same way.
    let script = include_str!("runtime/resources/locust-command-guard.mjs");
    assert!(script.contains("ENDS_EVERYTHING.some((pattern) => pattern.test(command))"));
}

// A group is ended by its leader's id with a dash before it: the leader is looked up like any other.
#[test]
fn a_group_is_known_by_its_leader() {
    assert_eq!(ended_ids("kill -9 -100 -200"), vec![100, 200]);
    assert_eq!(ended_ids("kill -- -100"), vec![100]);
    assert_eq!(ended_ids("kill -s TERM -100; kill -9 200"), vec![200, 100]);
    assert_eq!(ended_ids("process.kill(-100)"), vec![100]);
    assert!(ended_ids("kill -9").is_empty());
    let reason = stopped_because_with("kill -9 -50", &ctx(), Some(&look)).unwrap_or_default();
    assert!(reason.contains("process 50 is Chrome, which no teammate started"), "{reason:?}");
    let reason = stopped_because_with("kill -TERM -- -901", &ctx(), Some(&look)).unwrap_or_default();
    assert!(reason.contains("process 901 is the agent this run is"), "{reason:?}");
    // One this run started is its own to end.
    let with_mine = || look().map(|mut seen| {
        seen.table.insert(903, row(902, "Google Chrome", "", 400));
        seen
    });
    assert_eq!(stopped_because_with("kill -9 -903", &ctx(), Some(&with_mine)), None);
}

// This app's own program is called `locust-native`: by name, by id, and in the copy OpenCode runs.
#[test]
fn locust_is_known_by_this_apps_own_name() {
    let native = || look().map(|mut seen| {
        seen.table.insert(900, row(1, "locust-native", "", 100));
        seen.table.insert(77, row(1, "Locust Native", "", 10));
        seen
    });
    for (command, said) in [
        ("kill 900", "Locust itself"), ("kill 77", "process 77 is Locust, which no teammate started"),
        ("pkill locust-native", "Locust"), ("killall 'Locust Native'", "Locust"),
    ] {
        let reason = stopped_because_with(command, &ctx(), Some(&native)).unwrap_or_default();
        assert!(reason.contains(said), "{command:?}: {reason:?}");
    }
    assert_eq!(stopped_because_with("pkill locust-scratch", &ctx(), Some(&native)), None);
    let script = include_str!("runtime/resources/locust-command-guard.mjs");
    assert!(script.contains("names: ['locust', 'locust native', 'locust-native']"));
}

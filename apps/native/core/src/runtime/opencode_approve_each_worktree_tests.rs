//! Approve each in a worktree asks before OpenCode reaches outside the folder, as it does anywhere else; only the
//! parent repository's `.git` is let through (commands.ts createOpenCodeServeCommand, Approve each:
//! `{ [gitDirPattern(root)]: "allow", "*": "ask" }`). It was refused outright, with no card.
use crate::approval::Mode;
use crate::runtime::opencode_config::{configure_with_seal, for_run, rewrite_config};
use crate::store::Store;
use serde_json::{Value, json};
use std::process::Command;

/// The run's config as native.rs builds it: the mode's own, then what a run in a worktree adds.
fn worktree_config(mode: Mode) -> Value {
    let root = std::env::temp_dir().join(format!(
        ".opencode-each-worktree-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut command = Command::new("opencode");
    configure_with_seal(&mut command, mode, &store, false, false).unwrap();
    rewrite_config(&mut command, |config| {
        for_run(config, mode, false, Some("/home/u/repo"), None, "/home/u/repo/.locust/worktrees/tm_wren")
    });
    let config = command
        .get_envs()
        .find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT")
        .and_then(|(_, v)| v)
        .map(|v| serde_json::from_str::<Value>(v.to_str().unwrap()).unwrap())
        .unwrap();
    let _ = std::fs::remove_dir_all(&root);
    config
}

#[test]
fn approve_each_in_a_worktree_asks_before_reaching_outside_it() {
    assert_eq!(
        worktree_config(Mode::ApproveEach)["permission"]["external_directory"],
        json!({ "/home/u/repo/.git/*": "allow", "*": "ask" })
    );
}

#[test]
fn the_other_modes_in_a_worktree_still_refuse_outside_it() {
    for mode in [Mode::Ask, Mode::Plan, Mode::AcceptEdits] {
        assert_eq!(
            worktree_config(mode)["permission"]["external_directory"],
            json!({ "/home/u/repo/.git/*": "allow", "*": "deny" }),
            "{mode:?}"
        );
    }
}

//! The test tooling's flags (round 32, Track B piece 1): the build that ships refuses every one of them before any
//! window or engine starts, and a tooling build marks a run with one as headless. Expected flags are the round's own
//! list ("`--scene`, `--list-scenes`, `--snap`, `--tree`, `--strip`, `--script`, `--video`, `--out`, `--bench*`") and
//! the bench options scripts/bench-pair.mjs and tests/main_headless_engine.rs pass.
use super::*;

fn first(args: &[&str]) -> Option<String> {
    tooling_flag(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()).map(str::to_owned)
}

#[test]
fn every_flag_the_round_names_is_tooling() {
    for flag in ["--scene", "--list-scenes", "--snap", "--tree", "--strip", "--script", "--video", "--out"] {
        assert_eq!(first(&[flag, "x"]).as_deref(), Some(flag), "{flag} is test tooling");
    }
}

#[test]
fn every_bench_option_is_tooling() {
    for flag in ["--bench", "--bench-headless", "--bench-conversation", "--bench-seconds", "--now", "--assume-live"] {
        assert_eq!(first(&[flag, "x"]).as_deref(), Some(flag), "{flag} is test tooling");
    }
}

#[test]
fn ask_which_feeds_the_replay_scene_is_tooling() {
    // scenes.rs: "`--ask <teammate> <message>` ... saves what came back; the "replay" scene draws that file headless".
    assert_eq!(first(&["--ask", "Codec", "hello"]).as_deref(), Some("--ask"));
}

#[test]
fn a_tooling_flag_counts_wherever_it_stands() {
    // electron-refs.mjs: `--scene NAME --snap out.png --tree out.json --at 1 --scale 1`; the first one is named.
    assert_eq!(first(&["--at", "1", "--scale", "1", "--snap", "a.png", "--tree", "t.json"]).as_deref(), Some("--snap"));
    assert_eq!(first(&["--scale", "1", "--scene", "empty"]).as_deref(), Some("--scene"));
}

#[test]
fn the_products_own_starts_are_not_tooling() {
    for args in [&[][..], &["--quick"], &["--acp", "Codec"], &["--engine"], &["--version"],
        &["--run", "Codec"], &["--models"], &["--agents"], &["--serve-door"], &["--permission-bridge", "sock"]]
    {
        assert_eq!(first(args), None, "{args:?} is the product, not tooling");
    }
}

#[test]
fn a_test_build_has_the_named_scenes() {
    // picture-lock.sh and electron-refs.mjs render `empty` and `team` through `--scene`.
    for name in ["empty", "team", "thread-decision-light", "settings-reference-general"] {
        assert!(SCENES.iter().any(|(candidate, _)| *candidate == name), "{name} is a named scene in a tooling build");
    }
}

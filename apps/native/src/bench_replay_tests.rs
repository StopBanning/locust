use super::*;

fn parse(
    args: &[&str],
    headless: bool,
) -> Result<(std::path::PathBuf, Duration, BenchOptions), String> {
    parse_bench(
        &args.iter().map(|arg| (*arg).into()).collect::<Vec<_>>(),
        headless,
    )
}

#[test]
fn headless_replay_accepts_capture_clock_and_live_options() {
    let (_, _, options) = parse(
        &[
            "--bench-headless",
            "out.json",
            "--bench-conversation",
            "mission_a",
            "--snap",
            "out.png",
            "--tree",
            "tree.json",
            "--now",
            "1000",
            "--assume-live",
        ],
        true,
    )
    .unwrap();
    assert_eq!(options.conversation, "mission_a");
    assert_eq!(options.snap.unwrap(), std::path::Path::new("out.png"));
    assert_eq!(options.tree.unwrap(), std::path::Path::new("tree.json"));
    assert_eq!(options.now.unwrap().timestamp_millis(), 1000);
    assert!(options.assume_live);
}

#[test]
fn window_benchmark_rejects_replay_flags() {
    for extras in [
        &["--now", "1000"][..],
        &["--assume-live"],
        &["--snap", "out.png"],
        &["--tree", "tree.json"],
    ] {
        let mut args = vec!["--bench", "out.json", "--bench-conversation", "mission_a"];
        args.extend(extras);
        assert!(parse(&args, false).is_err());
    }
    assert!(bench_now().is_none());
}

#[test]
fn headless_replay_requires_a_conversation_and_valid_flag_values() {
    assert!(parse(&["--bench-headless", "out.json"], true).is_err());
    for extras in [
        &["--now", "oops"][..],
        &["--snap"],
        &["--tree", "--assume-live"],
    ] {
        let mut args = vec![
            "--bench-headless",
            "out.json",
            "--bench-conversation",
            "mission_a",
        ];
        args.extend(extras);
        assert!(parse(&args, true).is_err());
    }
}

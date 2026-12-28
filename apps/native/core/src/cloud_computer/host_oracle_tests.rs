//! gh requests captured by executing main/cloud-computer.ts at 3f8b2e0b2 with
//! mocked gh, git, process spawn and clock. No command in the fixture ran.
use super::*;
use serde_json::{Value, json};

#[test]
fn every_provider_request_matches_the_offline_electron_capture() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    let electron: Value = serde_json::from_str(include_str!("fixtures/electron-host-3f8b2e0b2.json")).unwrap();
    assert_eq!(electron["source"], "3f8b2e0b2");
    let actual_replay = Mutex::new(BTreeMap::<&str, Vec<Value>>::new());
    let repo = "acme/hearth";
    let name = "locust-hearth-abc";
    let task = "t_ab12cd34";
    let base = "a".repeat(40);
    let target_new = PullRequestTarget::New {
        from: Some("main".into()),
        wanted: "locust/greeting".into(),
    };
    let target_add = PullRequestTarget::Add {
        branch: "locust/greeting".into(),
    };
    let common = ScratchIndex::new().unwrap();
    let git = |req: GitRequest<'_>| {
        if req
            .args
            .get(1)
            .is_some_and(|arg| arg == "--path-format=absolute")
        {
            return CommandAnswer {
                code: 0,
                stdout: common.0.as_os_str().as_encoded_bytes().to_vec(),
                stderr: Vec::new(),
            };
        }
        if req.args.get(1).is_some_and(|arg| arg == "--verify") {
            return CommandAnswer {
                code: 1,
                stdout: Vec::new(),
                stderr: Vec::new(),
            };
        }
        let stdout = if req.args.first().is_some_and(|first| first == "write-tree") {
            "b".repeat(40).into_bytes()
        } else if req.args.iter().any(|arg| arg == "commit-tree") {
            base.as_bytes().to_vec()
        } else if req.args.first().is_some_and(|first| first == "bundle") {
            b"fixture-bundle".to_vec()
        } else {
            Vec::new()
        };
        CommandAnswer { code: 0, stdout, stderr: Vec::new() }
    };
    for label in [
        "find", "list", "make", "when_ready", "ensure_opencode", "ensure_claude", "ensure_codex",
        "claude_status", "codex_status", "bring", "count", "diff", "settle_here", "settle_pr", "discard",
        "carry", "push_new", "push_add", "open_pr", "pr_open", "drop_branch", "stop", "remove",
    ] {
        let gh = |req: GhRequest<'_>| {
            let mut argv = req.args.to_vec();
            let raw = argv.last_mut().expect("an actual gh request");
            // Native applies the agent guard to version, installer and sign-in status subprocesses too.
            // Keep those intentional differences visible: pin the exact extra pieces before comparing bytes.
            let additional = match label {
                "ensure_opencode" | "ensure_claude" | "ensure_codex" => 3,
                "claude_status" | "codex_status" => 1,
                _ => 0,
            };
            if additional != 0 {
                let extra = format!("{AGENT_GUARD} ");
                assert_eq!(raw.matches(&extra).count(), additional, "extra guard at {label}");
                *raw = raw.replace(&extra, "");
            }
            let mut observed = json!({ "args": argv, "timeoutMs": req.timeout.as_millis() });
            if let Some(input) = req.input {
                observed["input"] = json!(std::str::from_utf8(input).expect("fixture stdin contains only test bytes"));
            }
            actual_replay.lock().unwrap().entry(label).or_default().push(observed);
            let text = match label {
                "find" | "list" => json!([{ "name": name, "repository": repo, "displayName": "locust-hearth", "state": "Available" }]).to_string(),
                "make" => format!("{name}\n"),
                "when_ready" => "Finished configuring codespace\n".into(),
                "ensure_opencode" => "1.18.27\n".into(),
                "ensure_claude" => "2.1.296 (Claude Code)\nLOCUST_HOME=/home/fixture\n".into(),
                "ensure_codex" => "codex-cli 0.162.1\nLOCUST_HOME=/home/fixture\n".into(),
                "claude_status" => "{\"loggedIn\":true}\nLOCUST_STATUS=0\n".into(),
                "codex_status" => "Logged in using ChatGPT\nLOCUST_STATUS=0\n".into(),
                "count" | "diff" if req.args.last().is_some_and(|last| last.contains("--numstat")) => "1\t0\tgreeting.txt\n".into(),
                "diff" => "diff --git a/greeting.txt b/greeting.txt\n".into(),
                "settle_here" | "settle_pr" => format!("{base}\n"),
                "carry" => "LOCUST_CARRIED\n".into(),
                "push_new" | "push_add" => "LOCUST_BRANCH=locust/greeting\nLOCUST_INTO=main\n".into(),
                "open_pr" => "https://github.com/acme/hearth/pull/12\n".into(),
                "pr_open" => "{\"state\":\"OPEN\"}\n".into(),
                "bring" | "discard" | "drop_branch" | "stop" | "remove" => String::new(),
                _ => panic!("unexpected fixture request for {label}"),
            };
            CommandAnswer { code: 0, stdout: text.into_bytes(), stderr: Vec::new() }
        };
        let host = CloudComputerHost::new(&gh, &git, [(name.to_owned(), repo.to_owned())]);
        match label {
            "find" => assert_eq!(host.find(repo).unwrap().unwrap().name, name),
            "list" => assert_eq!(host.list().unwrap().len(), 1),
            "make" => assert_eq!(host.make(repo, Some("main")).unwrap(), name),
            "when_ready" => host.when_ready_with(name, || Duration::ZERO, |_| panic!("the fake is already ready")).unwrap(),
            "ensure_opencode" => assert_eq!(host.ensure_open_code(name, "1.18.27").unwrap(), "1.18.27"),
            "ensure_claude" => assert_eq!(host.ensure_agent(name, CloudAgent::Claude, "2.1.296").unwrap().bin, "/home/fixture/.locust/npm/bin/claude"),
            "ensure_codex" => assert_eq!(host.ensure_agent(name, CloudAgent::Codex, "0.162.1").unwrap().bin, "/home/fixture/.locust/npm/bin/codex"),
            "claude_status" => assert!(host.agent_signed_in(name, CloudAgent::Claude).unwrap()),
            "codex_status" => assert!(host.agent_signed_in(name, CloudAgent::Codex).unwrap()),
            "bring" => assert_eq!(host.bring(name, repo, Path::new("/fixture/hearth"), task).unwrap(), base),
            "count" => assert_eq!(host.counts(name, task, &base).unwrap()[0].path, "greeting.txt"),
            "diff" => assert!(host.change(name, task, &base).unwrap().patch.starts_with(b"diff --git")),
            "settle_here" => assert_eq!(host.settle(name, task, SettleTarget::Here).unwrap(), base),
            "settle_pr" => assert_eq!(host.settle(name, task, SettleTarget::PullRequest).unwrap(), base),
            "discard" => host.discard(name, task, &base).unwrap(),
            "carry" => host.carry(name, task, &[CarriedFile { path: ".locust/attachments/shot.png".into(), bytes: b"png".to_vec() }]).unwrap(),
            "push_new" => assert_eq!(host.push_change(name, repo, task, &base, &target_new, "Add a greeting").unwrap().branch, "locust/greeting"),
            "push_add" => assert_eq!(host.push_change(name, repo, task, &base, &target_add, "Add a greeting").unwrap().branch, "locust/greeting"),
            "open_pr" => assert_eq!(host.open_pull_request(repo, "locust/greeting", "main", "--draft", "A fixture").unwrap().number, 12),
            "pr_open" => assert!(host.pull_request_open(repo, 12).unwrap()),
            "drop_branch" => host.drop_branch(repo, "locust/greeting").unwrap(),
            "stop" => host.stop(name).unwrap(),
            "remove" => host.remove(name).unwrap(),
            _ => unreachable!(),
        }
        let all = actual_replay.lock().unwrap();
        assert_eq!(Value::Array(all[label].clone()), electron["calls"][label], "{label}: argv, stdin and timeout");
    }
    assert_eq!(actual_replay.into_inner().unwrap().len(), electron["calls"].as_object().unwrap().len());
}

/// A change whose text is not UTF-8 comes home as the bytes it is, not as an error.
#[test]
fn a_change_whose_text_is_not_utf8_is_read_as_its_bytes() {
    let git = |_req: GitRequest<'_>| CommandAnswer { code: 0, stdout: Vec::new(), stderr: Vec::new() };
    let gh = |req: GhRequest<'_>| {
        let stdout = if req.args.last().is_some_and(|last| last.contains("--numstat")) {
            b"1\t0\tlatin.txt\n".to_vec()
        } else {
            b"diff --git a/latin.txt b/latin.txt\n+caf\xe9\n".to_vec()
        };
        CommandAnswer { code: 0, stdout, stderr: Vec::new() }
    };
    let host = CloudComputerHost::new(&gh, &git, [("locust-hearth-abc".to_owned(), "acme/hearth".to_owned())]);
    let change = host.change("locust-hearth-abc", "t_ab12cd34", &"a".repeat(40)).unwrap();
    assert!(change.patch.ends_with(b"caf\xe9\n"));
    assert_eq!(change.files[0].path, "latin.txt");
}

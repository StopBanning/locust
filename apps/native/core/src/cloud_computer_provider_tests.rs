use super::*;
use crate::cloud_tasks::Ran;
use crate::cloud_turns::{CloudPrepared, CloudStartPhase, CloudTurns, PrepareInput};
use serde_json::json;

const NAME: &str = "locust-hearth-abc";
const REPO: &str = "acme/hearth";
const TASK: &str = "t_ab12cd34";
const VERSION: &str = "1.18.27";
const TEST_TOKEN: &str = "ghp_fixture-never-an-actual-credential";
const BASE: &str = "cccccccccccccccccccccccccccccccccccccccc";
const TREE: &str = "dddddddddddddddddddddddddddddddddddddddd";
fn receipt() -> [(String, String); 1] {
    [(NAME.into(), REPO.into())]
}

fn answer(stdout: impl Into<Vec<u8>>) -> CommandAnswer {
    CommandAnswer {
        code: 0,
        stdout: stdout.into(),
        stderr: Vec::new(),
    }
}

fn failed(stderr: &str) -> CommandAnswer {
    CommandAnswer {
        code: 1,
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

fn never_git(_: GitRequest<'_>) -> CommandAnswer {
    panic!("git was not needed")
}

fn row(name: &str, display: &str, repo: &str) -> serde_json::Value {
    json!({"name":name,"displayName":display,"state":"Available","repository":repo})
}

fn fake_bundle(request: GitRequest<'_>) -> CommandAnswer {
    match request.args.first().map(String::as_str) {
        Some("write-tree") => answer(TREE),
        Some("bundle") => answer("BUNDLE-BYTES"),
        Some("-c") => answer(BASE),
        _ => answer(""),
    }
}

// case: starts OpenCode's server there on a port free here, forwarded by the ssh connection itself
#[test]
fn server_uses_guarded_forwarding_through_the_real_host_call() {
    let gh = |_: GhRequest<'_>| panic!("launch must use the supplied start port");
    let computer = CloudComputerHost::new(&gh, &never_git, receipt());
    let args = words(&["serve", "--port", "0", "--hostname", "127.0.0.1"]);
    let started = computer
        .serve(
            NAME,
            TASK,
            57033,
            &args,
            &[("OPENCODE_SERVER_PASSWORD".into(), "pw".into())],
            |args| Some(args.to_vec()),
        )
        .unwrap();
    assert_eq!(
        &started[..7],
        words(&[
            "codespace",
            "ssh",
            "-c",
            NAME,
            "--",
            "-L",
            "57033:127.0.0.1:57033"
        ])
    );
    let line = &started[7];
    assert!(line.contains("'serve' '--port' '57033' '--hostname' '127.0.0.1'"));
    assert!(line.contains(AGENT_GUARD));
    assert!(!line.contains("bash -l"));
    assert!(
        computer
            .serve(
                NAME,
                TASK,
                57033,
                &args,
                &[("GH_TOKEN".into(), TEST_TOKEN.into())],
                |_| -> Option<()> { panic!("credential env must not reach a launch") }
            )
            .is_err()
    );
    assert!(
        computer
            .serve(
                "my-own-computer",
                TASK,
                57033,
                &args,
                &[],
                |_| -> Option<()> { panic!("unowned computer must not be started") }
            )
            .is_err()
    );
}

// case: finds only the one Locust made for the repository, never one the person made
#[test]
fn only_the_admitted_machine_for_the_same_repository_is_found() {
    let gh = |r: GhRequest<'_>| {
        assert_eq!(
            r.args,
            words(&[
                "codespace",
                "list",
                "--repo",
                "ACME/hearth",
                "--json",
                "name,displayName,state,repository,lastUsedAt",
                "--limit",
                "100"
            ])
        );
        answer(
            json!([
                row("mine-123456789", "my own", REPO),
                row("fake-123456789", "locust-hearth", REPO),
                row(NAME, "locust-hearth", "other/hearth"),
                row(NAME, "locust-hearth", REPO)
            ])
            .to_string(),
        )
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    let found = CloudComputers::find(&host, "ACME/hearth").unwrap().unwrap();
    assert_eq!(found.name, NAME);
    assert_eq!(found.repository, REPO);
}

// case: says plainly when GitHub has not let Locust make codespaces
#[test]
fn permission_failures_are_typed_but_never_repeat_the_cli_output() {
    let gh = |_: GhRequest<'_>| {
        failed(&format!(
            "HTTP 403: Must have admin rights to Repository. This API requires the codespace scope. {TEST_TOKEN}"
        ))
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.find(REPO),
        Err(CloudComputerError::Permission(MISSING_PERMISSION.into()))
    );
    let gh = |_: GhRequest<'_>| CommandAnswer {
        code: 1,
        stdout: TEST_TOKEN.into(),
        stderr: TEST_TOKEN.into(),
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.counts(NAME, TASK, BASE).unwrap_err(),
        "The change could not be read: It did not say why."
    );
    assert_eq!(
        host.find(REPO),
        Err(CloudComputerError::Other(
            "GitHub did not list your codespaces: It did not say why.".into()
        ))
    );
}

// case: makes a small one that stops itself and is deleted after a week, named so it is found again
#[test]
fn create_records_only_a_successful_eligible_repository_machine() {
    let gh = |r: GhRequest<'_>| {
        assert_eq!(
            r.args,
            words(&[
                "codespace",
                "create",
                "--repo",
                REPO,
                "--branch",
                "main",
                "--machine",
                "basicLinux32gb",
                "--idle-timeout",
                "10m",
                "--retention-period",
                "168h",
                "--display-name",
                "locust-hearth",
                "--default-permissions",
            ])
        );
        assert!(r.input.is_none());
        assert_eq!(r.timeout, Duration::from_secs(300));
        answer(
            "  ✓ Codespaces usage for this repository is paid for by acme\nlocust-hearth-x7q9r2\n",
        )
    };
    let host = CloudComputerHost::new(&gh, &never_git, []);
    assert_eq!(
        host.make(REPO, Some("main")).unwrap(),
        "locust-hearth-x7q9r2"
    );
    assert_eq!(
        host.creation_receipts()
            .get("locust-hearth-x7q9r2")
            .map(String::as_str),
        Some(REPO)
    );

    let gh = |_: GhRequest<'_>| answer(TEST_TOKEN);
    let host = CloudComputerHost::new(&gh, &never_git, []);
    assert_eq!(
        host.make(REPO, None),
        Err(CloudComputerError::Other(
            "GitHub did not make the cloud computer: It did not say why.".into()
        ))
    );
    assert!(host.creation_receipts().is_empty());
}

// case: sends this folder as one commit made with a scratch index, so the person's own staging is untouched
#[test]
fn bring_uses_only_the_scratch_index_and_streams_bundle_bytes_to_the_owned_machine() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    let git_calls = Mutex::new(Vec::new());
    let common = ScratchIndex::new().unwrap();
    let git = |r: GitRequest<'_>| {
        assert_eq!(r.folder, Path::new("fixture-folder"));
        git_calls.lock().unwrap().push((
            r.args.to_vec(),
            r.env.first().map(|(key, path)| {
                assert_eq!(*key, "GIT_INDEX_FILE");
                assert!(
                    path.parent().unwrap().is_dir(),
                    "the scratch index lives in a private temporary directory"
                );
                (*path).to_owned()
            }),
        ));
        if r.args
            .get(1)
            .is_some_and(|arg| arg == "--path-format=absolute")
        {
            return answer(common.0.to_str().unwrap());
        }
        if r.args.get(1).is_some_and(|arg| arg == "--verify") {
            return CommandAnswer {
                code: 1,
                ..answer("")
            };
        }
        fake_bundle(r)
    };
    let gh = |r: GhRequest<'_>| {
        assert_eq!(r.input, Some(b"BUNDLE-BYTES".as_slice()));
        assert_eq!(&r.args[..5], words(&["codespace", "ssh", "-c", NAME, "--"]));
        assert_eq!(
            r.args[5],
            own_line(&bring_steps("/workspaces/hearth", TASK, BASE).unwrap()).unwrap()
        );
        answer("")
    };
    let host = CloudComputerHost::new(&gh, &git, receipt());
    assert_eq!(
        host.bring(NAME, REPO, Path::new("fixture-folder"), TASK)
            .unwrap(),
        BASE
    );
    assert!(
        host.bring(NAME, "else/hearth", Path::new("fixture-folder"), TASK)
            .is_err()
    );
    let calls = git_calls.into_inner().unwrap();
    let scratch: Vec<_> = calls
        .iter()
        .filter(|(_, path)| path.is_some())
        .map(|(args, _)| args[0].as_str())
        .collect();
    assert_eq!(scratch, ["read-tree", "add", "write-tree"]);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].1, calls[2].1);
    assert!(!calls[0].1.as_ref().unwrap().parent().unwrap().exists());
    assert!(calls.iter().any(|(args, _)| args
        == &words(&[
            "bundle",
            "create",
            "-",
            "refs/locust/t_ab12cd34",
            "--not",
            "--remotes=origin"
        ])));
    assert_eq!(
        calls.last().unwrap().0,
        words(&[
            "update-ref",
            "--no-deref",
            "-d",
            "refs/locust/t_ab12cd34",
            BASE
        ])
    );
}

// case: sends them over a plain shell, not a login one: nothing there needs GitHub
#[test]
fn sends_attachment_script_on_stdin_to_a_plain_shell() {
    let gh = |r: GhRequest<'_>| {
        assert_eq!(
            r.args,
            words(&[
                "codespace",
                "ssh",
                "-c",
                NAME,
                "--",
                "cd '/workspaces/.locust/t_ab12cd34' && bash -s"
            ])
        );
        let input = std::str::from_utf8(r.input.unwrap()).unwrap();
        assert!(input.contains(".locust/attachments/shot.png"));
        assert!(input.contains("cG5n"));
        answer("LOCUST_CARRIED\n")
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    host.carry(
        NAME,
        TASK,
        &[CarriedFile {
            path: ".locust/attachments/shot.png".into(),
            bytes: b"png".to_vec(),
        }],
    )
    .unwrap();
}

// case: says a change that leans on this folder's own edits in words, not git's
#[test]
fn a_patch_refusal_never_repeats_git_output_for_the_person() {
    let gh = |r: GhRequest<'_>| {
        assert_eq!(r.input, Some(b"Add it\n".as_slice()));
        failed(&format!(
            "error: patch failed: greeting.txt:1\nerror: greeting.txt: patch does not apply\n{TEST_TOKEN}\n"
        ))
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.push_change(
            NAME,
            REPO,
            TASK,
            BASE,
            &PullRequestTarget::New {
                from: Some("main".into()),
                wanted: "locust/x".into(),
            },
            "Add it"
        )
        .unwrap_err(),
        "The change builds on edits in this folder that GitHub does not have, so it cannot go to GitHub on its own. Apply it here instead, then commit and push."
    );
}

// case: opens the pull request from this computer, each value joined to its flag
#[test]
fn pulls_from_this_computer_without_turning_a_title_into_a_flag() {
    let gh = |r: GhRequest<'_>| {
        assert_eq!(
            r.args,
            words(&[
                "pr",
                "create",
                "--repo",
                REPO,
                "--head=locust/x",
                "--base=main",
                "--title=--draft",
                "--body=Body"
            ])
        );
        answer("https://github.com/acme/hearth/pull/12\n")
    };
    let host = CloudComputerHost::new(&gh, &never_git, []);
    assert_eq!(
        host.open_pull_request(REPO, "locust/x", "main", "--draft", "Body")
            .unwrap(),
        OpenedPullRequest {
            number: 12,
            url: "https://github.com/acme/hearth/pull/12".into()
        }
    );
}

#[test]
fn real_cloud_turn_prepare_uses_the_owner_gate_before_any_agent_install_or_bundle() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    let gh_calls = Mutex::new(Vec::new());
    let gh = |r: GhRequest<'_>| {
        gh_calls.lock().unwrap().push(r.args.to_vec());
        if r.args[1] == "list" {
            return answer(json!([row(NAME, "locust-hearth", REPO)]).to_string());
        }
        assert_eq!(r.args[3], NAME);
        let line = &r.args[5];
        if line == READY_LINE {
            return answer("Finished configuring codespace\n");
        }
        if line.contains("opencode-ai@") {
            assert_eq!(
                line.matches(AGENT_GUARD).count(),
                3,
                "the install hooks and version probes cannot inherit GitHub credentials"
            );
            return answer(VERSION);
        }
        assert!(line.starts_with("bash -lc 'cd /workspaces/hearth && git fetch -q origin"));
        assert_eq!(r.input, Some(b"BUNDLE-BYTES".as_slice()));
        answer("")
    };
    let git = |args: &[&str], _: &Path| {
        Ok(Ran::ok(if args[0] == "remote" {
            "https://github.com/acme/hearth.git"
        } else {
            "main"
        }))
    };
    let work = ScratchIndex::new().unwrap();
    let prepare = |host: &CloudComputerHost<'_>| {
        let cloud = CloudTurns::new(work.0.join("cloud.json"), host, &git, &git);
        let mut phases = Vec::new();
        let result = cloud.prepare(
            PrepareInput {
                mission_id: "m_cloud",
                folder: Path::new("fixture-folder"),
                follows: None,
                open_code_version: Some(VERSION),
                agent: None,
                set_up: false,
            },
            &mut |phase| phases.push(phase),
        );
        (result, phases)
    };
    let unknown = CloudComputerHost::new(&gh, &fake_bundle, []);
    assert!(matches!(
        prepare(&unknown).0,
        CloudPrepared::Err { setup: Some(_), .. }
    ));
    assert_eq!(gh_calls.lock().unwrap().len(), 1);
    gh_calls.lock().unwrap().clear();

    let known_git = |r: GitRequest<'_>| {
        if r.args
            .get(1)
            .is_some_and(|arg| arg == "--path-format=absolute")
        {
            return answer(work.0.to_str().unwrap());
        }
        if r.args.get(1).is_some_and(|arg| arg == "--verify") {
            return CommandAnswer {
                code: 1,
                ..answer("")
            };
        }
        fake_bundle(r)
    };
    let known = CloudComputerHost::new(&gh, &known_git, receipt());
    let (outcome, phases) = prepare(&known);
    assert!(
        matches!(outcome, CloudPrepared::Ok { ref codespace, bin: None, .. } if codespace == NAME),
        "{outcome:?}"
    );
    assert_eq!(
        phases,
        [
            CloudStartPhase::CloudInstalling,
            CloudStartPhase::CloudBringing
        ]
    );
    assert_eq!(gh_calls.lock().unwrap().len(), 4);
}

#[test]
fn local_git_snapshot_preserves_index_worktree_and_head_without_any_remote() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    use std::process::Command;
    let scratch = ScratchIndex::new().unwrap();
    let directory = &scratch.0;
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(directory)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", directory)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    run(&["init", "-q", "--object-format=sha1"]);
    run(&["config", "user.name", "Fixture"]);
    run(&["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(directory.join("body.txt"), "first").unwrap();
    run(&["add", "body.txt"]);
    run(&["commit", "-qm", "first"]);
    std::fs::write(directory.join("body.txt"), "staged").unwrap();
    run(&["add", "body.txt"]);
    std::fs::write(directory.join("body.txt"), "working").unwrap();
    std::fs::write(directory.join("new.txt"), "new attachment-free file").unwrap();
    let index_before = run(&["diff", "--cached", "--binary"]);
    let work_before = run(&["diff", "--binary"]);
    let head_before = run(&["rev-parse", "HEAD"]);
    let git = |r: GitRequest<'_>| {
        assert!(
            !r.args
                .iter()
                .any(|a| matches!(a.as_str(), "fetch" | "push" | "pull"))
        );
        let out = Command::new("git")
            .args(r.args)
            .current_dir(r.folder)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", r.folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(r.env.iter().copied())
            .output()
            .unwrap();
        CommandAnswer {
            code: out.status.code().unwrap_or(1),
            stdout: out.stdout,
            stderr: out.stderr,
        }
    };
    let gh = |r: GhRequest<'_>| {
        assert!(r.input.unwrap().starts_with(b"# v2 git bundle"));
        answer("")
    };
    let host = CloudComputerHost::new(&gh, &git, receipt());
    let base = host.bring(NAME, REPO, directory, TASK).unwrap();
    assert_eq!(run(&["show", &format!("{base}:body.txt")]), b"working");
    assert_eq!(
        run(&["show", &format!("{base}:new.txt")]),
        b"new attachment-free file"
    );
    assert_eq!(run(&["diff", "--cached", "--binary"]), index_before);
    assert_eq!(run(&["diff", "--binary"]), work_before);
    assert_eq!(run(&["rev-parse", "HEAD"]), head_before);
    assert!(run(&["for-each-ref", "refs/locust/"]).is_empty());
}

#[test]
fn provider_does_not_copy_raw_transport_errors_back_from_agent_status() {
    let gh = |r: GhRequest<'_>| {
        assert!(r.args[5].starts_with(AGENT_GUARD));
        assert!(r.args[5].ends_with("login status; echo \"LOCUST_STATUS=$?\""));
        CommandAnswer {
            code: 1,
            stdout: TEST_TOKEN.into(),
            stderr: TEST_TOKEN.into(),
        }
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.agent_signed_in(NAME, CloudAgent::Codex).unwrap_err(),
        "Your cloud computer did not say whether Codex is signed in: It did not say why."
    );
}

#[test]
fn a_refusal_keeps_a_safe_last_reason_and_never_copies_a_credential() {
    // cloud-computer.ts:568–571,654–659: stderr comes after stdout and the
    // SSH exit wrapper is not a reason.
    let reason = "You have used all of your included Codespaces hours.";
    let gh = |_: GhRequest<'_>| CommandAnswer {
        code: 1,
        stdout: TEST_TOKEN.into(),
        stderr: format!("{reason}\r\nshell closed: exit status 1\n").into(),
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.find(REPO),
        Err(CloudComputerError::Other(format!(
            "GitHub did not list your codespaces: {reason}"
        )))
    );

    let arbitrary = ["invented", "credential", "do-not-print"].join("-");
    for unsafe_line in [
        TEST_TOKEN.to_owned(),
        format!("GH_TOKEN={TEST_TOKEN}"),
        format!("Authorization: Bearer {arbitrary}"),
        format!("password = {arbitrary}"),
        format!("https://github.com/login/device?code={arbitrary}"),
        format!("https://user:{arbitrary}@github.com/"),
        format!("http://127.0.0.1:19000/callback?code={arbitrary}"),
        format!("{reason} {arbitrary}"),
        format!("\u{1b}[31m{arbitrary}"),
    ] {
        for stderr in [false, true] {
            let gh = |_: GhRequest<'_>| CommandAnswer {
                code: 1,
                stdout: if stderr {
                    vec![]
                } else {
                    unsafe_line.as_bytes().to_vec()
                },
                stderr: if stderr {
                    unsafe_line.as_bytes().to_vec()
                } else {
                    vec![]
                },
            };
            let host = CloudComputerHost::new(&gh, &never_git, receipt());
            let refusal = host.find(REPO).err();
            // Do not put unexpected provider text in assertion output.
            assert!(
                matches!(
                    refusal,
                    Some(CloudComputerError::Other(ref text))
                        if text == "GitHub did not list your codespaces: It did not say why."
                ),
                "unsafe reason escaped"
            );
        }
    }
}

#[test]
fn bring_says_why_git_refused_a_local_step() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    // cloud-computer.ts:793–796: the local git step supplies the reason.
    let git = |_: GitRequest<'_>| {
        failed("fatal: not a git repository (or any of the parent directories): .git")
    };
    let host = CloudComputerHost::new(&|_| panic!("gh was not needed"), &git, receipt());
    assert_eq!(
        host.bring(NAME, REPO, Path::new("."), TASK).unwrap_err(),
        "This folder could not be sent: fatal: not a git repository (or any of the parent directories): .git"
    );
}

fn interrupted_bundle(mark_owned: bool, another_sender: bool) {
    use std::process::Command;
    let scratch = ScratchIndex::new().unwrap();
    let directory = &scratch.0;
    let git = |r: GitRequest<'_>| {
        let out = Command::new("git")
            .args(r.args)
            .current_dir(r.folder)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", r.folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .envs(r.env.iter().copied())
            .output()
            .unwrap();
        CommandAnswer {
            code: out.status.code().unwrap_or(1),
            stdout: out.stdout,
            stderr: out.stderr,
        }
    };
    let run = |args: &[&str]| {
        let out = git(GitRequest {
            args: &words(args),
            folder: directory,
            env: &[],
        });
        assert_eq!(
            out.code,
            0,
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    run(&["init", "-q", "--object-format=sha1"]);
    run(&["commit", "--allow-empty", "-qm", "first"]);
    std::fs::write(directory.join("work.txt"), "fresh contents").unwrap();
    let reference = format!("refs/locust/{TASK}");
    if mark_owned {
        let cancel_git = |r: GitRequest<'_>| {
            if r.args.first().is_some_and(|a| a == "bundle") {
                panic!("simulate process exit after the claim has landed");
            }
            git(r)
        };
        let no_gh = |_: GhRequest<'_>| panic!("send must not run after interruption");
        let old = CloudComputerHost::new(&no_gh, &cancel_git, receipt());
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || old.bring(NAME, REPO, directory, TASK)
            ))
            .is_err()
        );
    } else {
        // Use the same namespace, but claim it ourselves without the marker.
        run(&["update-ref", &reference, "HEAD"]);
    }
    let before = run(&["rev-parse", &reference]);
    let held = if another_sender {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(directory.join(".git/locust-cloud-bundle.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        Some(lock)
    } else {
        None
    };
    let sent = std::sync::atomic::AtomicBool::new(false);
    let gh = |r: GhRequest<'_>| {
        assert!(r.input.unwrap().starts_with(b"# v2 git bundle"));
        sent.store(true, std::sync::atomic::Ordering::Relaxed);
        answer("")
    };
    let host = CloudComputerHost::new(&gh, &git, receipt());
    let result = host.bring(NAME, REPO, directory, TASK);
    if mark_owned && !another_sender {
        let tip = result.unwrap();
        assert_eq!(run(&["show", &format!("{tip}:work.txt")]), "fresh contents");
        assert!(run(&["for-each-ref", "refs/locust/"]).is_empty());
        assert!(sent.load(std::sync::atomic::Ordering::Relaxed));
    } else {
        assert!(result.is_err());
        assert_eq!(run(&["rev-parse", &reference]), before);
        assert!(!sent.load(std::sync::atomic::Ordering::Relaxed));
    }
    drop(held);
}

#[test]
fn bring_recovers_the_ref_left_by_an_interrupted_send() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    interrupted_bundle(true, false)
}

#[test]
fn bring_never_reclaims_a_ref_it_did_not_mark() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    interrupted_bundle(false, false)
}

#[test]
fn bring_does_not_reclaim_a_ref_while_a_sender_holds_the_repository() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    interrupted_bundle(true, true)
}

#[test]
fn a_clean_unfamiliar_provider_reason_reaches_the_cloud_refusal() {
    // Electron cloud-computer.ts:568–571, 654–659 keeps an unfamiliar last reason.
    let reason = "The account is temporarily unavailable. Try again tomorrow.";
    let gh = |_: GhRequest<'_>| failed(reason);
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    assert_eq!(
        host.find(REPO),
        Err(CloudComputerError::Other(format!(
            "GitHub did not list your codespaces: {reason}"
        )))
    );
    assert_eq!(
        safe_provider_reason("fatal: could not read /tmp/a-very-long-directory-name/index"),
        Some("fatal: could not read /tmp/a-very-long-directory-name/index")
    );
}

#[test]
fn unfamiliar_reasons_drop_every_potential_secret_instead_of_a_partial_line() {
    let short = ["local", "fake", "value"].join("-");
    let long = ["A1bcdefG3", "hijK45lmn", "opQ678rst"].join("");
    let alphabetic = ["Qwertyuiop", "Asdfghjklz", "Xcvbnmqwert"].join("");
    let jwt = ["eyJabcdef012", "eyJabcdef345", "abcdef123456"].join(".");
    let github = format!("ghp_{long}");
    let cases = [
        format!("Refusal: {github}"),
        format!("Refusal: {jwt}"),
        format!("Refusal: {long}"),
        format!("Refusal: {alphabetic}"),
        format!("failure: token {short}"),
        format!("failure: password: {short}"),
        format!("failure: AUTHORIZATION={short}"),
        format!("failure: bearer {short}"),
        format!("failure: code {short}"),
        format!("failure: access_token={short}"),
        format!("failure: https://example.invalid/sign-in?state={short}"),
        format!("failure: ssh://user:{short}@example.invalid"),
        format!("failure: www.example.invalid/{short}"),
        format!("Refusal: gho_{long}"),
        format!("Refusal: ghs_{long}"),
        format!("Refusal: github_pat_{long}"),
        "Refusal: ABCD-1234".into(),
        format!(
            "Refusal: {}",
            ["U2FtcGxl", "/Xk9uZw+", "Y3JlZGVu", "dGlhbFN/", "bXBsZQ=="].join("")
        ),
        format!(
            "Refusal: {}",
            ["A1bcdefG3", "hijK45lmn", "opQ678rst"].join(":")
        ),
        format!("Refusal: example.invalid/{short}"),
        format!("Refusal: /tmp/{long}/index"),
        format!("failure: mailto:{short}@example.invalid"),
        format!("failure: {short}\nTry again."),
        format!("failure: \u{1b}[31m{short}"),
        format!("failure: {}", "a ".repeat(160)),
    ];
    for (index, diagnostic) in cases.iter().enumerate() {
        assert!(
            safe_provider_reason(diagnostic).is_none(),
            "unsafe case {index}"
        );
    }
}

#[test]
fn a_refused_pull_request_does_not_ask_for_the_codespaces_permission() {
    let gh = |_: GhRequest<'_>| failed("HTTP 403: Resource not accessible by integration");
    let host = CloudComputerHost::new(&gh, &never_git, []);
    let opened = host.open_pull_request(REPO, "locust/x", "main", "Title", "Body").unwrap_err();
    assert!(opened.starts_with("GitHub did not open the pull request") && opened != MISSING_PERMISSION, "{opened}");
    let read = host.pull_request_open(REPO, 12).unwrap_err();
    assert!(read.starts_with("GitHub did not say whether the pull request is open"), "{read}");
}

#[test]
fn a_folder_past_the_limit_is_said_to_be_too_big_and_its_temporary_ref_still_goes() {
    let calls = Mutex::new(Vec::new());
    let common = ScratchIndex::new().unwrap();
    let git = |r: GitRequest<'_>| {
        calls.lock().unwrap().push(r.args.to_vec());
        match r.args.get(1).map(String::as_str) {
            Some("--path-format=absolute") => answer(common.0.to_str().unwrap()),
            Some("--verify") => CommandAnswer { code: 1, ..answer("") },
            // What the runner answers for a program that wrote more than it may.
            Some("create") => CommandAnswer { code: 125, ..answer("") },
            _ => fake_bundle(r),
        }
    };
    let gh = |_: GhRequest<'_>| panic!("nothing is sent");
    let host = CloudComputerHost::new(&gh, &git, receipt());
    let why = host.bring(NAME, REPO, Path::new("fixture-folder"), TASK).unwrap_err();
    assert!(why.contains("more than 100 MB"), "{why}");
    assert_eq!(calls.into_inner().unwrap().last().unwrap()[..3], words(&["update-ref", "--no-deref", "-d"]));
}

// Electron cloud-computer.ts:865–871 accepts a pull number only as digits.
#[test]
fn pull_request_address_rejects_a_signed_number() {
    // A leading plus parses as u64, so parsing alone would accept this receipt.
    let gh = |_: GhRequest<'_>| answer("https://github.com/acme/hearth/pull/+12\n");
    let host = CloudComputerHost::new(&gh, &never_git, []);
    assert_eq!(
        host.open_pull_request(REPO, "locust/x", "main", "Title", "Body").unwrap_err(),
        "GitHub did not open the pull request: It did not say why."
    );
}

/// A shell that ends well but never says the files were unpacked has not carried them: the turn is told they did not go.
#[test]
fn files_the_cloud_computer_did_not_confirm_are_said_not_to_have_gone() {
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let gh = |_: GhRequest<'_>| {
        asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        answer("")
    };
    let host = CloudComputerHost::new(&gh, &never_git, receipt());
    let file = CarriedFile { path: ".locust/attachments/shot.png".into(), bytes: b"png".to_vec() };
    let refused = host.carry(NAME, TASK, &[file]).unwrap_err();
    assert!(refused.contains("could not be sent to your cloud computer"), "{refused}");
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

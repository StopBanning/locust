use super::*;
use serde_json::{Value, json};

const TASK: &str = "t_ab12cd34";
const FOLDER: &str = "/workspaces/.locust/t_ab12cd34";
const REPO: &str = "/workspaces/hearth";
const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const GREET: &str = "locust/add-a-greeting";
const CONFIG: &str = r#"{"permission":{"edit":"allow"}}"#;

fn referee() -> &'static Value {
    static FIXTURE: OnceLock<Value> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!("lines_ref.json")).unwrap();
        assert_eq!(value["referee"], "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f");
        value
    })
}

fn strings(input: &[&str]) -> Vec<String> {
    input.iter().map(|word| (*word).into()).collect()
}

fn bytes_match(key: &str, generated: &str) {
    let expected = referee()[key].as_str().unwrap();
    assert_eq!(
        generated.as_bytes(),
        expected.as_bytes(),
        "{key} differs:\n{generated}\n!=\n{expected}"
    );
}

fn all_bytes_match(key: &str, generated: &[String]) {
    let fixture = referee();
    let expected = fixture[key].as_array().unwrap();
    assert_eq!(generated.len(), expected.len(), "{key} count");
    for (index, (word, expected)) in generated.iter().zip(expected).enumerate() {
        assert_eq!(
            word.as_bytes(),
            expected.as_str().unwrap().as_bytes(),
            "{key}[{index}]"
        );
    }
}

// case: starts the agent in its task folder with GitHub's token and its loaders taken away
#[test]
fn agent_line_matches_the_pinned_guard_and_quoted_base64_configuration() {
    let line = agent_line(
        FOLDER,
        CLOUD_OPENCODE,
        &strings(&["serve", "--port", "4096", "--hostname", "127.0.0.1"]),
        &[("OPENCODE_CONFIG_CONTENT".into(), CONFIG.into())],
    )
    .unwrap();
    bytes_match("guard", AGENT_GUARD);
    bytes_match("agentLine", &line);
    bytes_match(
        "envAssignment",
        &env_assignment("OPENCODE_CONFIG_CONTENT", CONFIG).unwrap(),
    );
    bytes_match(
        "emptyEnvAssignment",
        &env_assignment("OPENCODE_CONFIG_CONTENT", "").unwrap(),
    );
    assert!(!line.contains("\"permission\""));
}

#[cfg(unix)]
#[test]
fn the_generated_agent_line_takes_fake_credentials_out_of_its_process() {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;
    // Fake local process. No real environment, gh, network, git or agent is used.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let folder = std::env::temp_dir().join(format!("locust-guard-fixture-{}-{}", std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    let cleanup = GuardDirectory(folder.clone());
    let program = folder.join("fake-agent");
    let mut file = std::fs::File::create(&program).unwrap();
    file.write_all(
        br#"#!/bin/sh
for name in GITHUB_TOKEN GH_TOKEN GITHUB_CODESPACE_TOKEN SSH_CONNECTION SSH_CLIENT SSH_TTY; do
  if printenv "$name" > /dev/null; then exit 41; fi
done
test "$GIT_TERMINAL_PROMPT" = 0 && test "$GIT_CONFIG_COUNT" = 1 || exit 42
test "$GIT_CONFIG_KEY_0" = credential.helper && test -z "$GIT_CONFIG_VALUE_0" || exit 43
test "$1" = "fixture arg" || exit 44
test "$OPENCODE_CONFIG_CONTENT" = '{"permission":{"edit":"allow"}}' || exit 45
printf 'fixture saw no credentials\n'
"#,
    )
    .unwrap();
    file.set_permissions(std::fs::Permissions::from_mode(0o700))
        .unwrap();
    file.flush().unwrap();
    // This script is the synthetic observer of the guard's environment, not
    // the executable under test. Keep its writable descriptor so Linux
    // proves the interpreter route survives an inherited writer.
    let ordinary_fixture_input = "offline-fixture-token";
    let line = agent_line(
        folder.to_str().unwrap(),
        "/bin/sh",
        &strings(&[program.to_str().unwrap(), "fixture arg"]),
        &[("OPENCODE_CONFIG_CONTENT".into(), CONFIG.into())],
    )
    .unwrap();
    assert!(!line.contains(ordinary_fixture_input));
    let output = Command::new("/bin/sh")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_TERMINAL_PROMPT", "1")
        .env("GIT_CONFIG_VALUE_0", "fixture-helper")
        .envs(
            [
                "GITHUB_TOKEN",
                "GH_TOKEN",
                "GITHUB_CODESPACE_TOKEN",
                "SSH_CONNECTION",
                "SSH_CLIENT",
                "SSH_TTY",
            ]
            .map(|name| (name, ordinary_fixture_input)),
        )
        .args(["-c", &line])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fake process guard failed with {}",
        output.status
    );
    assert_eq!(output.stdout, b"fixture saw no credentials\n");
    assert!(output.stderr.is_empty());
    drop(file);
    drop(cleanup);
}

#[cfg(unix)]
struct GuardDirectory(std::path::PathBuf);

#[cfg(unix)]
impl Drop for GuardDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn neither_environment_boundary_encodes_token_or_loader_names() {
    let fixture = "offline-fixture-token";
    let encoded = base64(fixture.as_bytes());
    let refused_names = [
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "GITHUB_CODESPACE_TOKEN",
        "SSH_CONNECTION",
        "SSH_CLIENT",
        "SSH_TTY",
        "BASH_ENV",
        "ENV",
        "GIT_TERMINAL_PROMPT",
        "GIT_CONFIG_KEY_0",
        "GIT_CONFIG_COUNT",
    ];
    for name in refused_names {
        let Err(direct) = env_assignment(name, fixture) else {
            panic!("a protected variable was encoded");
        };
        let Err(inside) = agent_line(
            FOLDER,
            CLOUD_OPENCODE,
            &[],
            &[(name.into(), fixture.into())],
        ) else {
            panic!("a protected variable entered the agent line");
        };
        for refusal in [&direct, &inside] {
            assert!(!refusal.contains(name));
            assert!(!refusal.contains(fixture));
            assert!(!refusal.contains(&encoded));
        }
    }
    assert!(
        agent_line(
            FOLDER,
            CLOUD_OPENCODE,
            &[],
            &[("PATH".into(), "/some/path".into())]
        )
        .is_err()
    );
}

// case: refuses a word with a quote or a control character rather than escaping it
#[test]
fn refuses_quotes_control_and_non_program_words() {
    bytes_match("shellWord", &shell_word("model or folder").unwrap());
    bytes_match("emptyShellWord", &shell_word("").unwrap());
    for word in [
        "it's",
        "line\nbreak",
        "tabs\ttoo",
        "\0nul",
        "\u{007f}",
        "\u{0085}",
    ] {
        assert_eq!(shell_word(word).unwrap_err(), WORD_REFUSAL);
        assert!(agent_line(FOLDER, CLOUD_OPENCODE, &strings(&[word]), &[]).is_err());
    }
    assert!(env_assignment("not a name", "x").is_err());
    assert!(agent_line(FOLDER, "not an installed program", &[], &[]).is_err());
}

// case: runs Locust's own steps as a login shell, and brings the folder into a copy of its own
#[test]
fn puts_the_folder_in_its_own_copy_using_the_pinned_login_line() {
    let steps = bring_steps(REPO, TASK, BASE).unwrap();
    all_bytes_match("bringSteps", &steps);
    bytes_match("bringLine", &own_line(&steps).unwrap());
    bytes_match(
        "ownLine",
        &own_line(&strings(&["git fetch -q origin", "echo done"])).unwrap(),
    );
    assert!(bring_steps(REPO, TASK, "not a commit").is_err());
    assert!(bring_steps(REPO, "../outside", BASE).is_err());
    assert!(bring_steps("/workspaces/it's", TASK, BASE).is_err());
    assert!(bring_steps("/workspaces/..", TASK, BASE).is_err());
}

// case: reads a change with the files it added, and its counts with a binary file as changed
#[test]
fn change_lines_include_added_files_and_count_binary_without_fabricating_lines() {
    bytes_match("patchLine", &change_line(TASK, BASE, true).unwrap());
    bytes_match("countsLine", &change_line(TASK, BASE, false).unwrap());
    let files = change_files_of(
        "12\t4\tsrc/dates.ts\r\n6\t2\ttests/dates.test.ts\n-\t-\tlogo.png\nbad line\n",
    );
    assert_eq!(files.len(), 3);
    let facts: Vec<_> = files
        .iter()
        .map(|file| {
            let mut value =
                json!({"path": file.path, "added": file.added, "removed": file.removed});
            if file.binary {
                value["binary"] = json!(true);
            }
            value
        })
        .collect();
    assert_eq!(json!(facts), referee()["changeFiles"]);
    assert!(change_line(TASK, "not a base", true).is_err());
}

// case: installs only an exact OpenCode version, into a folder of its own
#[test]
fn installs_only_an_exact_opencode_version_into_its_own_prefix() {
    bytes_match("installLine", &open_code_install_line("1.18.27").unwrap());
    for extra in ["latest", "1.18", "1.18.27.4", "1.18.27-beta", "1.18.27\n"] {
        assert!(open_code_install_line(extra).is_err());
    }
}

#[test]
fn the_host_forward_uses_electrons_exact_arguments_and_guard() {
    let wanted = strings(&["serve", "--port", "0", "--hostname", "127.0.0.1"]);
    let args = cloud_serve_args(
        "locust-hearth-abc123xyz",
        FOLDER,
        57033,
        &wanted,
        &[("OPENCODE_SERVER_PASSWORD".into(), "pw".into())],
    )
    .unwrap();
    all_bytes_match("forward", &args);
    assert!(cloud_serve_args("locust-hearth-abc123xyz", FOLDER, 57033, &[], &[]).is_err());
    assert!(cloud_serve_args("locust-hearth-abc123xyz", FOLDER, 0, &wanted, &[]).is_err());
}

// case: sends only files under .locust/attachments, never a step back out of it
#[test]
fn paths_for_the_attachment_script_use_the_existing_scope_check() {
    for path in [
        ".locust/attachments/shot.png",
        ".locust/attachments/spec/page-1.png",
    ] {
        assert!(carried_path(path));
        assert!(carry_script(&[attachment(path, &[])]).is_ok());
    }
    for path in [
        "src/app.ts",
        ".locust/attachments/../../outside",
        ".locust/attachments/..",
        r".locust/attachments\..\x",
        ".locust/attachments/",
    ] {
        assert!(!carried_path(path));
        assert!(carry_script(&[attachment(path, &[])]).is_err());
    }
}

fn attachment(path: &str, bytes: &[u8]) -> CarriedFile {
    CarriedFile {
        path: path.into(),
        bytes: bytes.into(),
    }
}

// case: writes each file from base64 between its own markers, its name quoted, and keeps .locust/ out of the change
#[test]
fn attachment_script_carries_bytes_and_refuses_control_characters() {
    let bytes = [137, 80, 78, 71, 13, 10];
    let script = carry_script(&[
        attachment(".locust/attachments/a shot.png", &bytes),
        attachment(".locust/attachments/spec/page-1.png", &[]),
        attachment(".locust/attachments/76columns.bin", &[255; 100]),
    ])
    .unwrap();
    bytes_match("carryScript", &script);
    // cloud-computer.ts:361-364,390 quotes path words in script input.
    assert!(
        referee()["carryQuoted"]
            .as_str()
            .unwrap()
            .contains("Colin'\\''s photo.png")
    );
    for path in [".locust/attachments/a\nb", ".locust/attachments/a\u{007f}b"] {
        assert_eq!(
            carry_script(&[attachment(path, &bytes)]).unwrap_err(),
            WORD_REFUSAL
        );
    }
}

// case: pushes only the change, onto GitHub's copy of the branch, from a scratch copy beside the task
#[test]
fn new_pull_request_uses_a_scratch_copy_and_the_pinned_login_steps() {
    for (step_key, line_key, from) in [
        ("newPr", "newPrLine", Some("main".into())),
        ("defaultPr", "defaultPrLine", None),
    ] {
        let steps = pull_request_steps(
            REPO,
            TASK,
            BASE,
            &PullRequestTarget::New {
                from,
                wanted: GREET.into(),
            },
        )
        .unwrap();
        all_bytes_match(step_key, &steps);
        bytes_match(line_key, &own_line(&steps).unwrap());
    }
}

// case: adds to an open one on its own branch
#[test]
fn existing_pull_request_targets_its_actual_branch() {
    let steps = pull_request_steps(
        REPO,
        TASK,
        BASE,
        &PullRequestTarget::Add {
            branch: GREET.into(),
        },
    )
    .unwrap();
    all_bytes_match("addPr", &steps);
    bytes_match("addPrLine", &own_line(&steps).unwrap());
}

// case: refuses a branch name a shell could read as more than a name
#[test]
fn refuses_a_quoted_or_non_branch_name_before_the_login_wrapper() {
    for invalid in ["a branch", "it's", "-delete", "new\nname"] {
        for target in [
            PullRequestTarget::Add {
                branch: invalid.into(),
            },
            PullRequestTarget::New {
                from: Some(invalid.into()),
                wanted: GREET.into(),
            },
            PullRequestTarget::New {
                from: None,
                wanted: invalid.into(),
            },
        ] {
            assert!(pull_request_steps(REPO, TASK, BASE, &target).is_err());
        }
    }
}

#[test]
fn permission_patterns_agree_with_the_pinned_github_error_classifier() {
    for (words, result) in referee()["permission"].as_object().unwrap() {
        assert_eq!(
            needs_codespace_permission(words),
            result.as_bool().unwrap(),
            "{words:?}"
        );
    }
}

#[test]
fn shell_word_and_agent_argument_keep_double_quoted_json() {
    let arg = r#"{"mode":"test"}"#;
    bytes_match("jsonShellWord", &shell_word(arg).unwrap());
    bytes_match(
        "jsonAgentLine",
        &agent_line(FOLDER, CLOUD_OPENCODE, &strings(&[arg]), &[]).unwrap(),
    );
}

#[test]
fn attachment_script_quotes_an_apostrophe_as_electron_does() {
    let bytes = [137, 80, 78, 71, 13, 10];
    bytes_match(
        "carryQuoted",
        &carry_script(&[attachment(".locust/attachments/Colin's photo.png", &bytes)]).unwrap(),
    );
}

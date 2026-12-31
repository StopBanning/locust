use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cloud_tasks::Ran;

use super::{
    AgentInstalled, CarriedFile, CloudAgent, CloudChange, CloudChangeFile, CloudComputerError, CloudComputers,
    CloudPrepared, CloudPullRequestAction, CloudStartPhase, CloudTurnAction, CloudTurnOutcome,
    CloudTurnState, CloudTurns, Codespace, OpenedPullRequest, PrepareInput, PublicCloudTurn,
    PullRequestTarget, PushedBranch, SettleTarget,
};

const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SETTLED: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Default)]
struct FakeOptions {
    on_github: bool,
    existing: Option<Codespace>,
    still_open: bool,
    refuse_open: bool,
    /// Which `git apply` answers with a failure: "check" for the trial run, "apply" for the real one.
    apply_fails: Option<&'static str>,
}

impl FakeOptions {
    fn default_github() -> Self {
        Self {
            on_github: true,
            existing: None,
            still_open: true,
            refuse_open: false,
            apply_fails: None,
        }
    }

    fn with_existing(state: &str) -> Self {
        Self {
            on_github: true,
            existing: Some(Codespace {
                name: "locust-hearth-x7q9".into(),
                display_name: "locust-hearth".into(),
                state: state.into(),
                repository: "acme/hearth".into(),
                last_used_at: None,
            }),
            still_open: true,
            refuse_open: false,
            apply_fails: None,
        }
    }
}

struct FakeComputers {
    space: RefCell<Option<Codespace>>,
    calls: RefCell<Vec<String>>,
    still_open: bool,
    refuse_open: bool,
    signed_in: std::cell::Cell<bool>,
    signed_checks: std::cell::Cell<usize>,
    install_answer: RefCell<Option<AgentInstalled>>,
    open_code_version: RefCell<Option<String>>,
    find_failure: RefCell<Option<CloudComputerError>>,
    make_failure: RefCell<Option<CloudComputerError>>,
    settle_failures: std::cell::Cell<usize>,
    carry_refused: std::cell::Cell<bool>,
    carried_bytes: RefCell<Vec<Vec<u8>>>,
}

impl FakeComputers {
    fn new(opts: &FakeOptions) -> Self {
        Self {
            space: RefCell::new(opts.existing.clone()),
            calls: RefCell::new(Vec::new()),
            still_open: opts.still_open,
            refuse_open: opts.refuse_open,
            signed_in: std::cell::Cell::new(true),
            signed_checks: std::cell::Cell::new(0),
            install_answer: RefCell::new(None),
            open_code_version: RefCell::new(None),
            find_failure: RefCell::new(None),
            make_failure: RefCell::new(None),
            settle_failures: std::cell::Cell::new(0),
            carry_refused: std::cell::Cell::new(false),
            carried_bytes: RefCell::new(Vec::new()),
        }
    }
}

impl CloudComputers for FakeComputers {
    fn find(&self, _repo: &str) -> Result<Option<Codespace>, CloudComputerError> {
        if let Some(error) = self.find_failure.borrow().clone() { return Err(error) }
        Ok(self.space.borrow().clone())
    }

    fn make(&self, _repo: &str, _branch: Option<&str>) -> Result<String, CloudComputerError> {
        self.calls.borrow_mut().push("make".into());
        if let Some(error) = self.make_failure.borrow().clone() { return Err(error) }
        let made = Codespace {
            name: "locust-hearth-x7q9".into(),
            display_name: "locust-hearth".into(),
            state: "Available".into(),
            repository: "acme/hearth".into(),
            last_used_at: None,
        };
        let name = made.name.clone();
        *self.space.borrow_mut() = Some(made);
        Ok(name)
    }

    fn when_ready(&self, _name: &str) -> Result<(), String> {
        self.calls.borrow_mut().push("ready".into());
        Ok(())
    }

    fn ensure_open_code(&self, _name: &str, version: &str) -> Result<String, String> {
        self.calls.borrow_mut().push(format!("opencode@{version}"));
        Ok(self.open_code_version.borrow().clone().unwrap_or(version.into()))
    }

    fn ensure_agent(
        &self,
        _name: &str,
        agent: CloudAgent,
        version: &str,
    ) -> Result<AgentInstalled, String> {
        self.calls
            .borrow_mut()
            .push(format!("{}@{version}", agent.as_str()));
        Ok(self.install_answer.borrow().clone().unwrap_or_else(|| AgentInstalled {
            version: version.into(),
            bin: format!("/home/codespace/.locust/npm/bin/{}", agent.as_str()),
        }))
    }

    fn agent_signed_in(&self, _name: &str, _agent: CloudAgent) -> Result<bool, String> {
        self.signed_checks.set(self.signed_checks.get() + 1);
        Ok(self.signed_in.get())
    }

    fn bring(
        &self,
        _name: &str,
        _repo: &str,
        _folder: &Path,
        task_id: &str,
    ) -> Result<String, String> {
        self.calls.borrow_mut().push(format!("bring:{task_id}"));
        Ok(BASE.into())
    }

    fn counts(
        &self,
        _name: &str,
        _task_id: &str,
        base: &str,
    ) -> Result<Vec<CloudChangeFile>, String> {
        self.calls
            .borrow_mut()
            .push(format!("change:{}", &base[..1]));
        Ok(vec![CloudChangeFile {
            path: "greeting.txt".into(),
            added: 1,
            removed: 0,
            binary: false,
        }])
    }

    fn change(&self, _name: &str, _task_id: &str, base: &str) -> Result<CloudChange, String> {
        self.calls
            .borrow_mut()
            .push(format!("change:{}", &base[..1]));
        Ok(CloudChange {
            patch: "diff --git a/greeting.txt b/greeting.txt\n".into(),
            files: vec![CloudChangeFile {
                path: "greeting.txt".into(),
                added: 1,
                removed: 0,
                binary: false,
            }],
        })
    }

    fn settle(&self, _name: &str, _task_id: &str, went: SettleTarget) -> Result<String, String> {
        self.calls.borrow_mut().push(match went {
            SettleTarget::PullRequest => "settle:pull-request".into(),
            SettleTarget::Here => "settle".into(),
        });
        if self.settle_failures.get() > 0 {
            self.settle_failures.set(self.settle_failures.get() - 1);
            return Err("Your cloud computer did not answer.".into());
        }
        Ok(SETTLED.into())
    }

    fn discard(&self, _name: &str, _task_id: &str, _base: &str) -> Result<(), String> {
        self.calls.borrow_mut().push("discard".into());
        Ok(())
    }

    fn carry(&self, _name: &str, _task_id: &str, files: &[CarriedFile]) -> Result<(), String> {
        self.carried_bytes.borrow_mut().extend(files.iter().map(|file| file.bytes.clone()));
        let joined = files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>()
            .join(",");
        self.calls.borrow_mut().push(format!("carry:{joined}"));
        if self.carry_refused.get() { Err("fixture refused".into()) } else { Ok(()) }
    }

    fn push_change(
        &self,
        _name: &str,
        _repo: &str,
        _task_id: &str,
        base: &str,
        target: &PullRequestTarget,
        _message: &str,
    ) -> Result<PushedBranch, String> {
        let label = match target {
            PullRequestTarget::New { from, wanted } => {
                format!("new:{wanted}:{}", from.as_deref().unwrap_or("-"))
            }
            PullRequestTarget::Add { branch } => format!("add:{branch}"),
        };
        self.calls
            .borrow_mut()
            .push(format!("push:{}:{label}", &base[..1]));
        Ok(match target {
            PullRequestTarget::New { wanted, .. } => PushedBranch {
                branch: wanted.clone(),
                into: "main".into(),
            },
            PullRequestTarget::Add { branch } => PushedBranch {
                branch: branch.clone(),
                into: branch.clone(),
            },
        })
    }

    fn open_pull_request(
        &self,
        _repo: &str,
        head: &str,
        base: &str,
        title: &str,
        _body: &str,
    ) -> Result<OpenedPullRequest, String> {
        self.calls
            .borrow_mut()
            .push(format!("open:{head}->{base}:{title}"));
        if self.refuse_open {
            return Err("GitHub did not open the pull request: a pull request already exists".into());
        }
        Ok(OpenedPullRequest {
            number: 7,
            url: "https://github.com/acme/hearth/pull/7".into(),
        })
    }

    fn pull_request_open(&self, _repo: &str, number: u64) -> Result<bool, String> {
        self.calls.borrow_mut().push(format!("state:{number}"));
        Ok(self.still_open)
    }

    fn drop_branch(&self, _repo: &str, branch: &str) -> Result<(), String> {
        self.calls.borrow_mut().push(format!("drop:{branch}"));
        Ok(())
    }
}

fn with_world<F>(opts: FakeOptions, body: F)
where
    F: FnOnce(
        &Path,
        &CloudTurns<'_, FakeComputers>,
        &FakeComputers,
        &RefCell<Vec<PublicCloudTurn>>,
        &RefCell<Vec<String>>,
    ),
{
    let dir = TempDir::new("locust-cloud-turns");
    let computers = FakeComputers::new(&opts);
    let told: RefCell<Vec<PublicCloudTurn>> = RefCell::new(Vec::new());
    let applied: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let on_github = opts.on_github;
    let apply_fails = opts.apply_fails;
    let git = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        Ok(match args.first().copied() {
            Some("remote") if !on_github => Ran::new(2, "", "no such remote"),
            Some("remote") => Ran::new(0, "https://github.com/acme/hearth.git\n", ""),
            Some("rev-parse") => Ran::new(0, "main\n", ""),
            _ => Ran::new(0, "", ""),
        })
    };
    let git_run = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        applied.borrow_mut().push(args.join(" "));
        let trial = args.get(1) == Some(&"--check");
        Ok(match (args.first().copied(), apply_fails) {
            (Some("apply"), Some("check")) if trial => Ran::new(1, "", "error: patch does not apply"),
            (Some("apply"), Some("apply")) if !trial => Ran::new(1, "", "error: greeting.txt: Permission denied"),
            _ => Ran::new(0, "", ""),
        })
    };
    let turns = CloudTurns::new(
        dir.path.join("cloud-turns.json"),
        &computers,
        &git,
        &git_run,
    )
    .with_on_change(|t| told.borrow_mut().push(t.clone()))
    .with_now(|| "2026-10-12T19:00:00.000Z".into());
    body(&dir.path, &turns, &computers, &told, &applied);
}

#[test]
// case: is refused in words for a folder that is not on GitHub
fn is_refused_in_words_for_a_folder_that_is_not_on_github() {
    let mut opts = FakeOptions::default_github();
    opts.on_github = false;
    with_world(opts, |folder, turns, _computers, _told, _applied| {
        assert!(matches!(turns.for_folder(folder), Err(CloudComputerError::NotOnGitHub(said)) if said.contains("is not on GitHub")));
        let ready = turns.prepare(
            PrepareInput {
                mission_id: "mission_1",
                folder,
                follows: None,
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: false,
            },
            &mut |_| {},
        );
        match ready {
            CloudPrepared::Err { message, .. } => assert!(message.contains("is not on GitHub")),
            CloudPrepared::Ok { .. } => panic!("expected refusal"),
        }
    });
}

#[test]
// case: asks first when the repository has no cloud computer, and makes nothing until it is told to
fn asks_first_when_the_repository_has_no_cloud_computer_and_makes_nothing_until_it_is_told_to() {
    with_world(FakeOptions::default_github(), |folder, turns, computers, _told, _applied| {
        let ready = turns.prepare(
            PrepareInput {
                mission_id: "mission_1",
                folder,
                follows: None,
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: false,
            },
            &mut |_| {},
        );
        match ready {
            CloudPrepared::Err { setup: Some(s), .. } => {
                assert_eq!(s.repo, "acme/hearth");
                assert_eq!(s.branch.as_deref(), Some("main"));
            }
            other => panic!("expected setup ask, got {other:?}"),
        }
        assert!(computers.calls.borrow().is_empty());
    });
}

#[test]
// case: makes one when told to, says each step as it begins, and starts the turn in a copy of its own
fn makes_one_when_told_to_says_each_step_as_it_begins_and_starts_the_turn_in_a_copy_of_its_own() {
    with_world(FakeOptions::default_github(), |folder, turns, computers, told, _applied| {
        let mut phases = Vec::new();
        let ready = turns.prepare(
            PrepareInput {
                mission_id: "mission_1",
                folder,
                follows: None,
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: true,
            },
            &mut |p| phases.push(p),
        );
        assert!(matches!(ready, CloudPrepared::Ok { .. }));
        assert_eq!(
            phases,
            vec![
                CloudStartPhase::CloudMaking,
                CloudStartPhase::CloudInstalling,
                CloudStartPhase::CloudBringing,
            ]
        );
        let calls = computers.calls.borrow();
        assert_eq!(&calls[0..3], &["make", "ready", "opencode@1.18.27"]);
        assert!(calls[3].starts_with("bring:t_"));
        let last = told.borrow().last().cloned().expect("told");
        assert_eq!(last.mission_id, "mission_1");
        assert_eq!(last.state, CloudTurnState::Working);
        assert_eq!(last.repo, "acme/hearth");
        assert_eq!(last.branch.as_deref(), Some("main"));
        assert_eq!(last.codespace, "locust-hearth-x7q9");
    });
}

#[test]
// case: carries on in the conversation's own copy on the next turn, without bringing the folder again
fn carries_on_in_the_conversations_own_copy_on_the_next_turn_without_bringing_the_folder_again() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            let mut phases = Vec::new();
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |p| phases.push(p),
            );
            let brings = computers
                .calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("bring:"))
                .count();
            assert_eq!(brings, 1);
            assert!(phases.is_empty());
            assert_eq!(
                turns.of("mission_2").map(|t| t.0),
                turns.of("mission_1").map(|t| t.0)
            );
        },
    );
}

#[test]
// case: wakes a stopped one first, and says so
fn wakes_a_stopped_one_first_and_says_so() {
    with_world(
        FakeOptions::with_existing("Shutdown"),
        |folder, turns, _computers, _told, _applied| {
            let mut phases = Vec::new();
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |p| phases.push(p),
            );
            assert_eq!(phases.first().copied(), Some(CloudStartPhase::CloudWaking));
        },
    );
}

#[test]
// case: keeps its change there once it ends, and only the newest turn offers it
fn keeps_its_change_there_once_it_ends_and_only_the_newest_turn_offers_it() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, _computers, told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            let last = told.borrow().last().cloned().expect("told");
            assert_eq!(last.mission_id, "mission_1");
            assert_eq!(last.state, CloudTurnState::There);
            assert_eq!(
                last.files,
                Some(vec![CloudChangeFile {
                    path: "greeting.txt".into(),
                    added: 1,
                    removed: 0,
                    binary: false,
                }])
            );

            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_2");
            let list = turns.turns(&["mission_1", "mission_2"]);
            assert_eq!(list[0].state, CloudTurnState::Carried);
            assert_eq!(list[1].state, CloudTurnState::There);
        },
    );
}

#[test]
// case: brings it home on Apply, and the copy starts again from what was brought
fn brings_it_home_on_apply_and_the_copy_starts_again_from_what_was_brought() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            match turns.apply("mission_1") {
                CloudTurnAction::Ok { turn } => {
                    assert_eq!(turn.state, CloudTurnState::Home);
                    assert_eq!(
                        turn.applied_at.as_deref(),
                        Some("2026-10-12T19:00:00.000Z")
                    );
                }
                CloudTurnAction::Err { message } => panic!("expected ok, got {message}"),
            }
            assert!(
                applied
                    .borrow()
                    .iter()
                    .any(|c| c.starts_with("apply --check --binary"))
            );
            assert!(computers.calls.borrow().iter().any(|c| c == "settle"));

            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_2");
            let last_change = computers
                .calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("change:"))
                .last()
                .cloned();
            assert_eq!(last_change.as_deref(), Some("change:b"));
            assert!(matches!(
                turns.apply("mission_1"),
                CloudTurnAction::Err { .. }
            ));
        },
    );
}

#[test]
// case: puts the copy back on Discard
fn puts_the_copy_back_on_discard() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            match turns.discard("mission_1") {
                CloudTurnAction::Ok { turn } => {
                    assert_eq!(turn.state, CloudTurnState::Discarded);
                }
                CloudTurnAction::Err { message } => panic!("expected ok, got {message}"),
            }
            assert!(computers.calls.borrow().iter().any(|c| c == "discard"));
        },
    );
}

#[test]
// case: sends the change to a new pull request, named from the message, and the copy moves on
fn sends_the_change_to_a_new_pull_request_named_from_the_message_and_the_copy_moves_on() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            match turns.pull_request("mission_1", "Add a greeting file\n\nLocust-Teammate: Wren") {
                CloudPullRequestAction::Ok { turn, added } => {
                    assert!(!added);
                    assert_eq!(turn.state, CloudTurnState::Pr);
                    let pr = turn.pull_request.expect("pr");
                    assert_eq!(pr.number, 7);
                    assert_eq!(pr.url, "https://github.com/acme/hearth/pull/7");
                    assert_eq!(pr.into.as_deref(), Some("main"));
                }
                CloudPullRequestAction::Err { message } => panic!("expected ok, got {message}"),
            }
            let calls = computers.calls.borrow().clone();
            assert!(calls.contains(&"push:a:new:locust/add-a-greeting-file:main".into()));
            assert!(calls.contains(&"open:locust/add-a-greeting-file->main:Add a greeting file".into()));
            assert!(calls.contains(&"settle:pull-request".into()));
            assert_eq!(told.borrow().last().unwrap().state, CloudTurnState::Pr);
            assert!(matches!(
                turns.pull_request("mission_1", "Again"),
                CloudPullRequestAction::Err { .. }
            ));

            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_2");
            let last_change = computers
                .calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("change:"))
                .last()
                .cloned();
            assert_eq!(last_change.as_deref(), Some("change:b"));
        },
    );
}

#[test]
// case: adds the next change to the conversation's pull request while it is open
fn adds_the_next_change_to_the_conversations_pull_request_while_it_is_open() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            let _ = turns.pull_request("mission_1", "Add a greeting file");
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_2");
            let waiting = &turns.turns(&["mission_2"])[0];
            assert_eq!(waiting.state, CloudTurnState::There);
            assert_eq!(waiting.open_pull_request.as_ref().map(|p| p.number), Some(7));

            match turns.pull_request("mission_2", "Say goodbye too") {
                CloudPullRequestAction::Ok { turn, added } => {
                    assert!(added);
                    assert_eq!(turn.state, CloudTurnState::Pr);
                    let pr = turn.pull_request.expect("pr");
                    assert_eq!(pr.number, 7);
                    assert_eq!(pr.into.as_deref(), Some("main"));
                }
                CloudPullRequestAction::Err { message } => panic!("expected ok, got {message}"),
            }
            let calls = computers.calls.borrow();
            assert!(calls.contains(&"state:7".into()));
            assert!(calls.contains(&"push:b:add:locust/add-a-greeting-file".into()));
            assert_eq!(
                calls.iter().filter(|c| c.starts_with("open:")).count(),
                1
            );
        },
    );
}

#[test]
// case: opens a new one when the last was merged or closed
fn opens_a_new_one_when_the_last_was_merged_or_closed() {
    let mut opts = FakeOptions::with_existing("Available");
    opts.still_open = false;
    with_world(opts, |folder, turns, computers, _told, _applied| {
        let _ = turns.prepare(
            PrepareInput {
                mission_id: "mission_1",
                folder,
                follows: None,
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: false,
            },
            &mut |_| {},
        );
        turns.settled("mission_1");
        let _ = turns.pull_request("mission_1", "Add a greeting file");
        let _ = turns.prepare(
            PrepareInput {
                mission_id: "mission_2",
                folder,
                follows: Some("mission_1"),
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: false,
            },
            &mut |_| {},
        );
        turns.settled("mission_2");
        match turns.pull_request("mission_2", "Say goodbye too") {
            CloudPullRequestAction::Ok { added, .. } => assert!(!added),
            CloudPullRequestAction::Err { message } => panic!("expected ok, got {message}"),
        }
        assert!(
            computers
                .calls
                .borrow()
                .contains(&"push:b:new:locust/say-goodbye-too:main".into())
        );
    });
}

#[test]
// case: takes its branch away again when GitHub will not open the pull request, and keeps the change waiting
fn takes_its_branch_away_again_when_github_will_not_open_the_pull_request_and_keeps_the_change_waiting() {
    let mut opts = FakeOptions::with_existing("Available");
    opts.refuse_open = true;
    with_world(opts, |folder, turns, computers, _told, _applied| {
        let _ = turns.prepare(
            PrepareInput {
                mission_id: "mission_1",
                folder,
                follows: None,
                open_code_version: Some("1.18.27"),
                agent: None,
                set_up: false,
            },
            &mut |_| {},
        );
        turns.settled("mission_1");
        match turns.pull_request("mission_1", "Add a greeting file") {
            CloudPullRequestAction::Err { message } => {
                assert!(message.contains("already exists"));
            }
            CloudPullRequestAction::Ok { .. } => panic!("expected refusal"),
        }
        let calls = computers.calls.borrow();
        assert!(calls.contains(&"drop:locust/add-a-greeting-file".into()));
        assert!(!calls.contains(&"settle:pull-request".into()));
        assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::There);
    });
}

#[test]
// case: needs a title, the first line of its message
fn needs_a_title_the_first_line_of_its_message() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            assert!(matches!(
                turns.pull_request("mission_1", "   \n\n"),
                CloudPullRequestAction::Err { .. }
            ));
            assert!(
                !computers
                    .calls
                    .borrow()
                    .iter()
                    .any(|c| c.starts_with("push:"))
            );
        },
    );
}

#[test]
// case: says where the earlier turns a change held went, once it goes somewhere
fn says_where_the_earlier_turns_a_change_held_went_once_it_goes_somewhere() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, _computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_1");
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_2",
                    folder,
                    follows: Some("mission_1"),
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            turns.settled("mission_2");
            let before = &turns.turns(&["mission_1"])[0];
            assert_eq!(before.state, CloudTurnState::Carried);
            assert_eq!(before.outcome, None);
            let _ = turns.apply("mission_2");
            let after = &turns.turns(&["mission_1"])[0];
            assert_eq!(after.state, CloudTurnState::Carried);
            assert_eq!(after.outcome, Some(CloudTurnOutcome::Home));
        },
    );
}

#[test]
// case: sends a message's own files to the copy there, and nothing outside .locust/attachments
fn sends_a_messages_own_files_to_the_copy_there_and_nothing_outside_locust_attachments() {
    with_world(
        FakeOptions::with_existing("Available"),
        |folder, turns, computers, _told, _applied| {
            let _ = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: Some("1.18.27"),
                    agent: None,
                    set_up: false,
                },
                &mut |_| {},
            );
            fs::create_dir_all(folder.join(".locust/attachments")).expect("mkdir");
            fs::write(
                folder.join(".locust/attachments/shot.png"),
                [137u8, 80, 78, 71],
            )
            .expect("write png");
            turns.carry(
                "mission_1",
                folder,
                &[
                    ".locust/attachments/shot.png",
                    ".locust/attachments/missing.txt",
                    "src/app.ts",
                    ".locust/attachments/../../secret.txt",
                ],
            );
            let carries: Vec<String> = computers
                .calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("carry:"))
                .cloned()
                .collect();
            assert_eq!(carries, vec!["carry:.locust/attachments/shot.png"]);
            assert_eq!(*computers.carried_bytes.borrow(), [vec![137, 80, 78, 71]]);
        },
    );
}

#[test]
// case: cannot put a different OpenCode there than the one it reads here
fn cannot_put_a_different_opencode_there_than_the_one_it_reads_here() {
    with_world(
        FakeOptions::default_github(),
        |folder, turns, _computers, _told, _applied| {
            let ready = turns.prepare(
                PrepareInput {
                    mission_id: "mission_1",
                    folder,
                    follows: None,
                    open_code_version: None,
                    agent: None,
                    set_up: true,
                },
                &mut |_| {},
            );
            match ready {
                CloudPrepared::Err { message, .. } => {
                    assert!(message.contains("which OpenCode"));
                }
                CloudPrepared::Ok { .. } => panic!("expected refusal"),
            }
        },
    );
}

#[path = "cloud_turn_usage_tests.rs"]
mod usage;

#[path = "cloud_turn_setup_tests.rs"]
mod setup;

#[test]
fn folder_inspection_does_not_create_and_explicit_setup_does_not_start_a_turn() {
    use super::{CloudComputerSetupInput, CloudSetupStep};
    with_world(FakeOptions::default_github(), |folder, turns, computers, told, _| {
        let found = turns.for_folder(folder).unwrap();
        assert_eq!(found.repo, "acme/hearth");
        assert_eq!(found.branch.as_deref(), Some("main"));
        assert!(found.computer.is_none());
        assert!(computers.calls.borrow().is_empty());
        let mut steps = Vec::new();
        let made = turns.set_up(CloudComputerSetupInput {
            folder, reviewed_repo: "acme/hearth", open_code_version: Some("1.18.27"), agent: None,
            open: &mut |_| panic!("OpenCode must not open a sign-in page"),
            step: &mut |s, waiting| { assert!(!waiting); steps.push(s); },
            cancelled: &|| false,
        }, |_, _, _, _| panic!("OpenCode has no agent sign-in")).unwrap();
        assert_eq!(made.computer.unwrap().computer.state, "Available");
        assert_eq!(steps, [CloudSetupStep::Making, CloudSetupStep::Readying, CloudSetupStep::Installing, CloudSetupStep::Ready]);
        assert_eq!(*computers.calls.borrow(), ["make", "ready", "opencode@1.18.27"]);
        assert!(told.borrow().is_empty());
        assert!(turns.of("mission_1").is_none());
    });
}

#[test]
fn cancelling_setup_at_the_making_step_does_not_create() {
    use super::{CloudComputerSetupInput, CloudSetupStep};
    with_world(FakeOptions::default_github(), |folder, turns, computers, _, _| {
        let cancelled = std::cell::Cell::new(false);
        assert!(turns.set_up(CloudComputerSetupInput {
            folder, reviewed_repo: "acme/hearth", open_code_version: Some("1.18.27"), agent: None,
            open: &mut |_| panic!("stopped setup does not sign in"),
            step: &mut |step, _| { assert_eq!(step, CloudSetupStep::Making); cancelled.set(true); },
            cancelled: &|| cancelled.get(),
        }, |_, _, _, _| panic!("stopped setup does not sign in")).is_err());
        assert!(computers.calls.borrow().is_empty());
    });
}

#[test]
fn patch_and_startup_recovery_use_the_saved_mission_receipt() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, told, _| {
        assert!(turns.patch("mission_unknown").is_none());
        assert!(computers.calls.borrow().is_empty());
        let ready = turns.prepare(PrepareInput {
            mission_id: "mission_1", folder, follows: None, open_code_version: Some("1.18.27"),
            agent: None, set_up: false,
        }, &mut |_| {});
        assert!(matches!(ready, CloudPrepared::Ok { .. }));
        assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::Working);
        let before = std::fs::read(&turns.file).unwrap();
        assert_eq!(turns.patch("mission_1").as_deref(), Some("diff --git a/greeting.txt b/greeting.txt\n"));
        assert_eq!(std::fs::read(&turns.file).unwrap(), before);
        turns.settle_leftover_until(&|| true);
        assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::Working);
        turns.settle_leftover();
        assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::There);
        assert_eq!(told.borrow().last().unwrap().state, CloudTurnState::There);
        let calls = computers.calls.borrow().len();
        turns.settle_leftover();
        assert_eq!(computers.calls.borrow().len(), calls);
        let list = turns.computers(|p| Ok(p.space.borrow().iter().cloned().collect())).unwrap();
        let computer = &list.computers[0];
        assert_eq!(computer.computer.repository, "acme/hearth");
        assert_eq!(computer.hours_this_month, list.usage.as_ref().and_then(|u| u.by_computer.get(&computer.computer.name).copied()));
    });
}

fn begin(turns: &CloudTurns<'_, FakeComputers>, folder: &Path, mission_id: &str, follows: Option<&str>) {
    let ready = turns.prepare(PrepareInput {
        mission_id, folder, follows, open_code_version: Some("1.18.27"), agent: None, set_up: false,
    }, &mut |_| {});
    assert!(matches!(ready, CloudPrepared::Ok { .. }));
}

// GitHub has the pull request, and only the copy's own last step failed: pressing again finishes that step.
#[test]
fn a_second_press_after_the_last_step_failed_does_not_open_a_second_pull_request() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, _told, _applied| {
        begin(turns, folder, "mission_1", None);
        turns.settled("mission_1");
        computers.settle_failures.set(1);
        assert!(matches!(turns.pull_request("mission_1", "Add a greeting file"), CloudPullRequestAction::Err { .. }));
        match turns.pull_request("mission_1", "Add a greeting file") {
            CloudPullRequestAction::Ok { turn, .. } => {
                assert_eq!(turn.state, CloudTurnState::Pr);
                assert_eq!(turn.pull_request.expect("pr").number, 7);
            }
            CloudPullRequestAction::Err { message } => panic!("expected ok, got {message}"),
        }
        let calls = computers.calls.borrow();
        assert_eq!(calls.iter().filter(|c| c.starts_with("push:")).count(), 1);
        assert_eq!(calls.iter().filter(|c| c.starts_with("open:")).count(), 1);
    });
}

#[test]
fn a_second_press_after_the_last_step_failed_does_not_bring_the_change_in_twice() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, _told, applied| {
        begin(turns, folder, "mission_1", None);
        turns.settled("mission_1");
        computers.settle_failures.set(1);
        assert!(matches!(turns.apply("mission_1"), CloudTurnAction::Err { .. }));
        match turns.apply("mission_1") {
            CloudTurnAction::Ok { turn } => assert_eq!(turn.state, CloudTurnState::Home),
            CloudTurnAction::Err { message } => panic!("expected ok, got {message}"),
        }
        assert_eq!(applied.borrow().iter().filter(|c| c.starts_with("apply --binary")).count(), 1);
    });
}

#[test]
fn a_follow_up_read_after_a_restart_takes_the_earlier_cards_offer_away() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, _computers, _told, _applied| {
        begin(turns, folder, "mission_1", None);
        turns.settled("mission_1");
        begin(turns, folder, "mission_2", Some("mission_1"));
        turns.settle_leftover();
        let list = turns.turns(&["mission_1", "mission_2"]);
        assert_eq!(list[0].state, CloudTurnState::Carried);
        assert_eq!(list[1].state, CloudTurnState::There);
    });
}

#[test]
fn a_new_cloud_copy_after_restart_never_reuses_the_old_process_first_name() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, _, _, _| {
        let held = "t_000000000001";
        let room = serde_json::json!({
            "tasks": {held: {"taskId":held,"codespace":"locust-hearth-x7q9","repo":"acme/hearth","folder":"original-folder","base":BASE,"createdAt":"2026-10-12T18:55:00.000Z"}},
            "turns": {"mission_old":{"missionId":"mission_old","taskId":held,"state":"none","at":"2026-10-12T19:00:00.000Z"}}
        });
        fs::write(folder.join("cloud-turns.json"), room.to_string()).unwrap();
        let prepared = turns.prepare(PrepareInput {
            mission_id: "mission_new", folder, follows: None, open_code_version: Some("1.18.27"),
            agent: None, set_up: false,
        }, &mut |_| {});
        assert!(matches!(prepared, CloudPrepared::Ok { .. }));
        let new_task = turns.of("mission_new").unwrap().0;
        assert_ne!(held, new_task);
        assert_eq!(new_task.len(), 14);
        assert!(new_task.strip_prefix("t_").unwrap().bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(turns.of("mission_old").unwrap().0, held);
        let ledger: serde_json::Value = serde_json::from_str(&fs::read_to_string(folder.join("cloud-turns.json")).unwrap()).unwrap();
        assert_eq!(ledger["tasks"][held]["folder"], "original-folder");
    });
}

#[test]
fn a_damaged_cloud_receipt_is_not_a_new_send() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, told, _| {
        let bytes = b"{\"tasks\":{},\"turns\":{\"mission_1\":null}}";
        fs::write(&turns.file, bytes).unwrap();
        assert_eq!(turns.prepare(PrepareInput {
            mission_id: "mission_1", folder, follows: None, open_code_version: Some("1.18.27"),
            agent: None, set_up: false,
        }, &mut |_| {}), CloudPrepared::Err {
            message: super::PREPARE_RECEIPT_FAILED.into(), setup: None, sign_in: None,
        });
        assert!(computers.calls.borrow().is_empty());
        assert!(told.borrow().is_empty());
        assert_eq!(fs::read(&turns.file).unwrap(), bytes);
    });
}

#[cfg(unix)]
#[test]
fn preparation_does_not_publish_a_turn_it_could_not_save() {
    use std::os::unix::fs::PermissionsExt;
    with_world(FakeOptions::with_existing("Available"), |folder, turns, _, told, _| {
        // Hold the failure at the exact before-publish seam: provider preparation
        // and its use-meter receipt already finished (codex-mission.ts:2831–2857).
        let mode = fs::metadata(folder).unwrap().permissions();
        let result = turns.prepare_scoped(PrepareInput {
            mission_id: "mission_1", folder, follows: None, open_code_version: Some("1.18.27"),
            agent: None, set_up: false,
        }, &mut |_| {}, |_| Ok(()), |_| {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
            Ok(())
        });
        fs::set_permissions(folder, mode).unwrap();
        assert_eq!(result, CloudPrepared::Err {
            message: super::PREPARE_RECEIPT_FAILED.into(), setup: None, sign_in: None,
        });
        assert!(told.borrow().is_empty());
        assert!(turns.of("mission_1").is_none());
    });
}

#[test]
fn the_cloud_preparation_phases_use_the_live_lines_own_words() {
    // start-phase.ts:27–34. This names the words, not a mounted live-line case.
    assert_eq!(CloudStartPhase::CloudMaking.label("Codex"), "Making your cloud computer, about a minute");
    assert_eq!(CloudStartPhase::CloudWaking.label("Codex"), "Waking your cloud computer, about a minute and a half");
    assert_eq!(CloudStartPhase::CloudInstalling.label("Claude Code"), "Setting up Claude Code on your cloud computer");
    assert_eq!(CloudStartPhase::CloudBringing.label("OpenCode"), "Bringing this folder to your cloud computer");
}

#[cfg(unix)]
#[test]
fn a_carried_attachment_link_cannot_read_a_local_guard_or_an_outside_file() {
    use std::os::unix::fs::symlink;
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, _, _| {
        let prepared = turns.prepare(PrepareInput {
            mission_id: "mission_1", folder, follows: None, open_code_version: Some("1.18.27"),
            agent: None, set_up: false,
        }, &mut |_| {});
        assert!(matches!(prepared, CloudPrepared::Ok { .. }));
        let attachments = folder.join(".locust/attachments");
        fs::create_dir_all(&attachments).unwrap();
        let unrelated = folder.join("not-an-attachment");
        fs::create_dir(&unrelated).unwrap();
        fs::write(unrelated.join("private.txt"), "not for the cloud").unwrap();
        fs::write(attachments.join("picked.txt"), "the person's file").unwrap();
        symlink(unrelated.join("private.txt"), attachments.join("link.txt")).unwrap();
        symlink(&unrelated, attachments.join("linked-directory")).unwrap();
        // cloud-computer.ts:367; only a file in the attachments folder can
        // come along, not a file the agent has substituted for it.
        turns.carry("mission_1", folder, &[
            ".locust/attachments/picked.txt",
            ".locust/attachments/link.txt",
            ".locust/attachments/linked-directory/private.txt",
        ]);
        let calls = computers.calls.borrow();
        assert_eq!(calls.iter().filter(|c| c.starts_with("carry:")).map(String::as_str).collect::<Vec<_>>(),
            ["carry:.locust/attachments/picked.txt"]);
    });
}

#[cfg(any(target_os="linux",target_os="macos"))]
#[test]
fn job223_f_cloud_read_refuses_a_replaced_receipts_parent_after_check(){
    let t=TempDir::new("cloud-view");
    let dir=t.path.join("native");fs::create_dir(&dir).unwrap();
    let elsewhere=t.path.join("elsewhere");fs::create_dir(&elsewhere).unwrap();
    let file=dir.join("cloud-turns.json");
    fs::write(&file,r#"{"turns":{},"tasks":{}}"#).unwrap();
    fs::write(elsewhere.join("cloud-turns.json"),r#"{"turns":{},"tasks":{}}"#).unwrap();
    let old=t.path.join("old");
    assert!(super::read_for_view_before_open(&file,||{
        fs::rename(&dir,&old).unwrap();
        std::os::unix::fs::symlink(&elsewhere,&dir).unwrap();
    }).is_err());
}

/// The folder is one inside its repository, and the turn changed a file above it: the whole change comes home, or none.
#[test]
fn a_change_comes_home_whole_in_a_folder_inside_a_repository() {
    let spot = TempDir::new("locust-cloud-whole");
    let real = |args: &[&str], cwd: &Path| {
        let out = std::process::Command::new("git").args(args).current_dir(crate::child_paths::ordinary(cwd).unwrap()).output().unwrap();
        Ok(Ran { code: out.status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&out.stdout).into(), stderr: String::from_utf8_lossy(&out.stderr).into() })
    };
    let shop = spot.path.join("shop");
    fs::create_dir_all(&shop).unwrap();
    assert_eq!(real(&["init", "-q"], &spot.path).map(|ran| ran.code), Ok::<_, String>(0));
    let added = |path: &str| format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+new\n");
    super::apply_here(&shop, format!("{}{}", added("above.txt"), added("shop/inside.txt")).as_bytes(), &real).unwrap();
    assert!(spot.path.join("above.txt").is_file() && shop.join("inside.txt").is_file());
    // Text that is not UTF-8 comes home as the bytes it is.
    let mut latin = b"diff --git a/latin.txt b/latin.txt\nnew file mode 100644\n--- /dev/null\n+++ b/latin.txt\n@@ -0,0 +1 @@\n+caf".to_vec();
    latin.extend_from_slice(b"\xe9\n");
    super::apply_here(&shop, &latin, &real).unwrap();
    assert_eq!(fs::read(spot.path.join("latin.txt")).unwrap(), b"caf\xe9\n");
}

#[test]
// case: a change that no longer fits the folder is not called home, and the copy there keeps it
fn a_change_that_does_not_fit_or_does_not_go_in_is_not_called_home_and_stays_there() {
    for (fails, said) in [("check", "no longer fits"), ("apply", "could not be applied")] {
        let mut opts = FakeOptions::with_existing("Available");
        opts.apply_fails = Some(fails);
        with_world(opts, |folder, turns, computers, _told, applied| {
            begin(turns, folder, "mission_1", None);
            turns.settled("mission_1");
            let CloudTurnAction::Err { message } = turns.apply("mission_1") else {
                panic!("{fails}: called home though git refused it")
            };
            assert!(message.contains(said), "{fails}: {message}");
            assert!(applied.borrow().iter().any(|c| c.starts_with("apply")), "{fails}: git apply was never asked");
            assert_eq!(turns.turns(&["mission_1"])[0].state, CloudTurnState::There, "{fails}");
            assert_eq!(turns.turns(&["mission_1"])[0].applied_at, None, "{fails}");
            assert!(!computers.calls.borrow().iter().any(|c| c.starts_with("settle")), "{fails}: the copy moved on");
        });
    }
}

#[test]
// case: a follow-up asked from another folder brings that folder, and its change is that folder's
fn a_follow_up_from_another_folder_brings_that_folder_and_does_not_carry_on_in_the_old_copy() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, _told, _applied| {
        begin(turns, folder, "mission_1", None);
        let other = folder.join("other");
        fs::create_dir_all(&other).unwrap();
        begin(turns, &other, "mission_2", Some("mission_1"));
        let brings = computers.calls.borrow().iter().filter(|c| c.starts_with("bring:")).count();
        assert_eq!(brings, 2, "{:?}", computers.calls.borrow());
        assert_ne!(turns.of("mission_2").map(|t| t.0), turns.of("mission_1").map(|t| t.0));
    });
}

#[test]
fn job258_cloud_carry_reports_each_failed_file_without_retrying() {
    with_world(FakeOptions::with_existing("Available"), |folder, turns, computers, _, _| {
        assert!(matches!(turns.prepare(PrepareInput {
            mission_id:"mission_1", folder, follows:None, open_code_version:Some("1.18.27"), agent:None, set_up:false,
        }, &mut |_| {}), CloudPrepared::Ok { .. }));
        let dir=folder.join(".locust/attachments");
        fs::create_dir_all(&dir).unwrap();
        fs::File::create(dir.join("big.png")).unwrap().set_len(crate::cloud_computer::MAX_CARRY_BYTES as u64+1).unwrap();
        fs::write(dir.join("small.txt"),"fixture").unwrap();
        let files=[".locust/attachments/big.png",".locust/attachments/missing.pdf",".locust/attachments/small.txt"];
        computers.carry_refused.set(true);
        let refused=turns.carry("mission_1",folder,&files);
        assert_eq!(refused.iter().map(|f| (f.path.as_str(),f.reason)).collect::<Vec<_>>(), [
            (files[0],"is too large"),(files[1],"could not be read"),(files[2],"was not confirmed by the cloud computer"),
        ]);
        assert_eq!(computers.calls.borrow().iter().filter(|c|c.starts_with("carry:")).map(String::as_str).collect::<Vec<_>>(),["carry:.locust/attachments/small.txt"]);
    });
}

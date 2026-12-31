//! O52 (optimisation sweep, 16 Dec): a look at the watched runs comes in two halves around its `claude agents` asks
//! (`begin_poll`, `ask_agents`, `finish_poll`), so the window can run the asks on a thread of its own and never wait.
use super::*;
use std::cell::RefCell;

/// A `claude` per account: what each says, and which accounts were asked, in order.
struct Accounts {
    said: Vec<(Option<String>, ClaudeCliOutput)>,
    asked: RefCell<Vec<Option<String>>>,
}

impl BackgroundHost for &Accounts {
    fn run_claude(&self, _args: &[String], _cwd: &Path, account: Option<&str>) -> ClaudeCliOutput {
        self.asked.borrow_mut().push(account.map(str::to_owned));
        self.said.iter().find(|(a, _)| a.as_deref() == account).map(|(_, out)| out.clone())
            .unwrap_or(ClaudeCliOutput { code: 1, stdout: String::new(), stderr: "not signed in".into() })
    }
    fn session_of(&self, _conversation: &str, _account: Option<&str>) -> Option<String> {
        None
    }
    fn bring_in(&self, _run: &BackgroundRun) -> BringInOutcome {
        BringInOutcome::Refused("not in this test".into())
    }
}

fn listed(json: &str) -> ClaudeCliOutput {
    ClaudeCliOutput { code: 0, stdout: json.into(), stderr: String::new() }
}

/// Two working runs, one on account "a" and one on "b", watched from the file.
fn two_runs<'a>(tag: &str, host: &'a Accounts) -> (PathBuf, BackgroundRuns<&'a Accounts>) {
    let dir = std::env::temp_dir().join(format!("locust-bg-o52-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("claude-background.json");
    let run = |id: &str, account: &str| serde_json::json!({
        "id": id, "folder": dir, "prompt": "measure", "startedAt": "2026-12-16T05:00:00Z", "state": "working",
        "account": account,
    });
    fs::write(&file, serde_json::to_vec(&[run("0b52a1fe", "a"), run("0b52b2fe", "b")]).unwrap()).unwrap();
    let mut runs = BackgroundRuns::new(file, host);
    assert_eq!(runs.resume().len(), 2);
    (dir, runs)
}

// case (O52): the first half asks for nothing to run here; it says what to ask, once per account
#[test]
fn a_look_begins_with_what_to_ask_and_runs_nothing() {
    let host = Accounts { said: vec![], asked: RefCell::new(vec![]) };
    let (dir, mut runs) = two_runs("begin", &host);
    let PollStart::Ask(ask) = runs.begin_poll() else { panic!("a folder is there: something to ask") };
    assert_eq!(ask.args, vec!["agents", "--json", "--all"]);
    assert_eq!(ask.folder, dir);
    assert_eq!(ask.accounts, vec![Some("a".to_string()), Some("b".to_string())]);
    assert!(host.asked.borrow().is_empty(), "beginning a look runs no claude");
    let file = dir.join("claude-background.json");
    let mut rows: Vec<Value> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let mut same_account = rows[0].clone();
    same_account["id"] = json!("0b52a3fe");
    rows.push(same_account);
    fs::write(&file, serde_json::to_vec(&rows).unwrap()).unwrap();
    let mut three = BackgroundRuns::new(file, &host);
    assert_eq!(three.resume().len(), 3);
    let PollStart::Ask(ask) = three.begin_poll() else { panic!("all three runs are watched") };
    assert_eq!(ask.accounts, vec![Some("a".into()), Some("b".into())]);
    assert!(host.asked.borrow().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

// case (O52): the answers, handed back, finish the look as one claude call per account always did
#[test]
fn the_answers_handed_back_finish_the_look() {
    let host = Accounts {
        said: vec![
            (Some("a".into()), listed(r#"[{"id":"0b52a1fe","kind":"background","state":"done"}]"#)),
            (Some("b".into()), listed(r#"[{"id":"0b52b2fe","kind":"background","state":"working"}]"#)),
        ],
        asked: RefCell::new(vec![]),
    };
    let (dir, mut runs) = two_runs("finish", &host);
    let PollStart::Ask(ask) = runs.begin_poll() else { panic!("something to ask") };
    let answers = ask_agents(&&host, &ask);
    assert_eq!(answers.len(), 2);
    let outcome = runs.finish_poll(&answers).expect("both listed");
    assert!(outcome.schedule_next, "one run still works");
    let states: Vec<_> = runs.list().iter().map(|r| (r.id.clone(), r.state)).collect();
    assert!(states.contains(&("0b52a1fe".into(), BackgroundState::Done)), "{states:?}");
    assert!(states.contains(&("0b52b2fe".into(), BackgroundState::Working)), "{states:?}");
    assert_eq!(runs.watching(), vec!["0b52b2fe".to_string()]);
    let _ = fs::remove_dir_all(&dir);
}

// case (O52): an account that gives no list ends the look there: the next is not asked, and nothing is marked over
#[test]
fn an_account_with_no_list_ends_the_look_and_marks_nothing_over() {
    let host = Accounts {
        said: vec![(Some("b".into()), listed(r#"[{"id":"0b52b2fe","kind":"background","state":"done"}]"#))],
        asked: RefCell::new(vec![]),
    };
    let (dir, mut runs) = two_runs("fails", &host);
    let PollStart::Ask(ask) = runs.begin_poll() else { panic!("something to ask") };
    let answers = ask_agents(&&host, &ask);
    assert_eq!(*host.asked.borrow(), vec![Some("a".to_string())], "b is not asked once a gave no list");
    assert!(runs.finish_poll(&answers).is_err());
    assert_eq!(runs.watching().len(), 2, "both runs are still watched");
    assert!(runs.list().iter().all(|r| r.state == BackgroundState::Working));
    let _ = fs::remove_dir_all(&dir);
}

// case (O52): no answers at all (the asking thread is gone) is no list, never "every run is over"
#[test]
fn no_answers_at_all_mark_nothing_over() {
    let host = Accounts { said: vec![], asked: RefCell::new(vec![]) };
    let (dir, mut runs) = two_runs("none", &host);
    let PollStart::Ask(_) = runs.begin_poll() else { panic!("something to ask") };
    assert!(runs.finish_poll(&[]).is_err());
    assert_eq!(runs.watching().len(), 2, "both runs are still watched");
    let PollStart::Ask(_) = runs.begin_poll() else { panic!("asked again") };
    assert!(runs.looking(), "a look is in flight until its answers come");
    runs.abandon_poll();
    assert!(!runs.looking(), "an abandoned look is over");
    assert_eq!(runs.watching().len(), 2, "an abandoned look marks nothing over either");
    assert!(runs.list().iter().all(|r| r.state == BackgroundState::Working));
    let _ = fs::remove_dir_all(&dir);
}

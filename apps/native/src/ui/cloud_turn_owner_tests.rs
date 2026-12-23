//! The change card answered by the cloud computer's owner (round 42 B): Patch, Apply, Discard and the pull request are
//! each one request to the service for one press (CloudTurn.tsx:119-154 at 3f8b2e0b2; App.tsx:9093-9124 `threadCloud`),
//! and an answer that is not the one asked for is said, never sent again. The owner is a stand-in that answers only
//! when the test says.
use super::*;
use crate::cloud_window::stand_in::StandIn;
use locust_core::cloud_service::{Reply, Request};
use locust_core::cloud_turns::{CloudChangeFile, CloudComputerError, CloudTurnAction, CloudPullRequestAction};
use rune::{Env, Runtime};

struct Thread {
    turn: PublicCloudTurn,
    host: Arc<dyn Host>,
    messages: HashMap<String, TextEdit>,
}

fn turn() -> PublicCloudTurn {
    PublicCloudTurn {
        mission_id: "mission_owner".into(),
        codespace: "locust-hearth-x7q9".into(),
        repo: "acme/hearth".into(),
        branch: Some("main".into()),
        task_id: "t_owner".into(),
        state: CloudTurnState::There,
        files: Some(vec![CloudChangeFile { path: "src/dates.ts".into(), added: 12, removed: 4, binary: false }]),
        applied_at: None,
        problem: None,
        pull_request: None,
        open_pull_request: None,
        outcome: None,
    }
}

fn view(t: &Thread, _: &mut rune::Cx<Thread>) -> El {
    let diff = |file: &locust_core::changes::File| text(format!("diff of {}", file.path));
    let lens: Message<Thread> = Rc::new(|t: &mut Thread, mission: &str| t.messages.entry(mission.to_owned()).or_default());
    let around = Around {
        host: Some(t.host.clone()),
        message: Some((lens, t.messages.get(&t.turn.mission_id).cloned().unwrap_or_default())),
        asks: vec!["Add a dates helper.".into()],
        teammate: Some("Wren".into()),
        open_link: Rc::new(|_: &mut Thread, _: &str| Ok(())),
        now_ms: 1_796_000_000_000,
        diff: &diff,
    };
    col().w(640.0).child(card(&t.turn, &around, &Palette::new(true)).unwrap_or_else(|| col()))
}

fn mount() -> (Runtime<Thread>, Arc<StandIn>) {
    let cloud = Arc::new(StandIn::default());
    let host: Arc<dyn Host> = Arc::new(Owner { port: cloud.clone(), waker: None });
    let mut rt = Runtime::new(Thread { turn: turn(), host, messages: HashMap::new() }, view, (700.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    (rt, cloud)
}

const K: &str = "cloud-turn-mission_owner";

fn press(rt: &mut Runtime<Thread>, part: &str) {
    let key = format!("{K}-{part}");
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("no {key}"));
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
}

/// Until the card's worker has asked `n` requests that match.
fn asked(cloud: &StandIn, n: usize, matches: impl Fn(&Request) -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while cloud.count(&matches) < n {
        assert!(std::time::Instant::now() < until, "never asked: {:?}", cloud.requests().len());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn landed(rt: &mut Runtime<Thread>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !answers_waiting() {
        assert!(std::time::Instant::now() < until, "no answer came back");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    rt.update(|_, _| {});
    rt.frame(1.0 / 60.0);
}

fn words(rt: &Runtime<Thread>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

#[test]
// Apply: two quick presses are one request to the service, and its refusal is said, not sent again
fn apply_through_the_owner_is_one_request_for_two_quick_presses() {
    let (mut rt, cloud) = mount();
    press(&mut rt, "apply");
    press(&mut rt, "apply");
    rt.frame(1.0 / 60.0);
    let is_apply = |r: &Request| *r == Request::Apply("mission_owner".into());
    asked(&cloud, 1, is_apply);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(cloud.count(is_apply), 1, "one press, one request");
    cloud.last(is_apply).answer(Ok(Reply::TurnAction(CloudTurnAction::Err { message: "Your folder has changes to src/dates.ts.".into() })));
    landed(&mut rt);
    assert!(words(&rt).contains("Your folder has changes to src/dates.ts."), "{}", words(&rt));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(cloud.count(is_apply), 1, "the refusal is not sent again");
}

#[test]
// an answer the card did not ask for is said, never sent again
fn an_uncertain_answer_is_said_and_never_sent_again() {
    let (mut rt, cloud) = mount();
    press(&mut rt, "discard-ask");
    rt.frame(1.0 / 60.0);
    press(&mut rt, "discard");
    rt.frame(1.0 / 60.0);
    let is_discard = |r: &Request| *r == Request::Discard("mission_owner".into());
    asked(&cloud, 1, is_discard);
    cloud.last(is_discard).answer(Ok(Reply::Done));
    landed(&mut rt);
    assert!(words(&rt).contains(DID_NOT_ANSWER), "{}", words(&rt));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(cloud.count(is_discard), 1);
    // And a refusal from the owner itself (closing, say) is said in its words.
    press(&mut rt, "apply");
    rt.frame(1.0 / 60.0);
    let is_apply = |r: &Request| *r == Request::Apply("mission_owner".into());
    asked(&cloud, 1, is_apply);
    cloud.last(is_apply).answer(Err(CloudComputerError::Other("Locust is closing. That cloud request was not started.".into())));
    landed(&mut rt);
    assert!(words(&rt).contains("Locust is closing. That cloud request was not started."));
}

#[test]
// the pull request's words go to the service once; the change as a patch is asked once
fn the_pull_request_and_the_patch_go_to_the_owner_once() {
    let (mut rt, cloud) = mount();
    press(&mut rt, "show");
    press(&mut rt, "show");
    rt.frame(1.0 / 60.0);
    let is_patch = |r: &Request| *r == Request::Patch("mission_owner".into());
    asked(&cloud, 1, is_patch);
    cloud.last(is_patch).answer(Ok(Reply::Patch(None)));
    landed(&mut rt);
    assert_eq!(cloud.count(is_patch), 1);
    press(&mut rt, "pull-request");
    rt.frame(1.0 / 60.0);
    press(&mut rt, "send");
    press(&mut rt, "send");
    rt.frame(1.0 / 60.0);
    let is_pr = |r: &Request| matches!(r, Request::PullRequest { .. });
    asked(&cloud, 1, is_pr);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(cloud.count(is_pr), 1);
    cloud.last(is_pr).answer(Ok(Reply::PullRequest(CloudPullRequestAction::Err { message: "GitHub would not take the branch.".into() })));
    landed(&mut rt);
    assert!(words(&rt).contains("GitHub would not take the branch."));
}

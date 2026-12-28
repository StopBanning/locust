//! The change card of a turn on the cloud computer (CloudTurn.tsx `CloudChangeCard` at main 3f8b2e0b2), against
//! Electron's own cases in a-cloud-turn-says-where-it-ran.test.tsx and the card's presses. Rune runs the presses that
//! came in since the last frame at the next one, in turn, before the view runs again: each press is made, and made
//! again, against the card as drawn, as a quick second click would be, and what it did is read after that frame.
use super::*;
use rune::{ElementInfo, Env, Key, KeyEvent, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

/// A cloud computer that counts what it was asked and answers only when the test says.
#[derive(Default)]
struct Cloud {
    patches: AtomicUsize,
    applies: AtomicUsize,
    discards: AtomicUsize,
    sends: AtomicUsize,
    sent: Mutex<Vec<String>>,
    pull_requests: bool,
    answers: Mutex<Option<mpsc::Receiver<Option<String>>>>,
}

impl Cloud {
    fn answer(&self) -> Option<String> {
        let held = self.answers.lock().unwrap();
        held.as_ref().and_then(|rx| rx.recv_timeout(std::time::Duration::from_secs(20)).ok().flatten())
    }
}

impl Host for Cloud {
    fn patch(&self, _: &str) -> Option<String> {
        self.patches.fetch_add(1, Ordering::SeqCst);
        self.answer()
    }
    fn apply(&self, _: &str) -> Option<String> {
        self.applies.fetch_add(1, Ordering::SeqCst);
        self.answer()
    }
    fn discard(&self, _: &str) -> Option<String> {
        self.discards.fetch_add(1, Ordering::SeqCst);
        self.answer()
    }
    fn pull_request(&self, _: &str, message: &str) -> Option<String> {
        self.sends.fetch_add(1, Ordering::SeqCst);
        self.sent.lock().unwrap().push(message.to_owned());
        self.answer()
    }
    fn opens_pull_requests(&self) -> bool {
        self.pull_requests
    }
}

/// The window the card is drawn in: the turn, the cloud computer, and where the pull request's message is kept.
struct Thread {
    turn: PublicCloudTurn,
    cloud: Option<Arc<Cloud>>,
    lend: bool,
    messages: HashMap<String, TextEdit>,
    asks: Vec<String>,
    opened: Vec<String>,
    refuse: Option<String>,
}

fn turn(state: CloudTurnState) -> PublicCloudTurn {
    PublicCloudTurn {
        mission_id: "mission_1".into(),
        codespace: "locust-hearth-x7q9".into(),
        repo: "acme/hearth".into(),
        branch: Some("main".into()),
        task_id: "t_ab12cd34ef56".into(),
        state,
        files: Some(vec![
            CloudChangeFile { path: "src/dates.ts".into(), added: 12, removed: 4, binary: false },
            CloudChangeFile { path: "tests/dates.test.ts".into(), added: 6, removed: 2, binary: false },
        ]),
        applied_at: None,
        problem: None,
        pull_request: None,
        open_pull_request: None,
        outcome: None,
    }
}

const NOW: i64 = 1_796_000_000_000;

fn view(t: &Thread, _: &mut rune::Cx<Thread>) -> El {
    let diff = |file: &locust_core::changes::File| text(format!("diff of {}", file.path)).key(format!("diff/{}", file.path));
    let lens: Message<Thread> = Rc::new(|t: &mut Thread, mission: &str| t.messages.entry(mission.to_owned()).or_default());
    let around = Around {
        host: t.cloud.clone().map(|c| c as Arc<dyn Host>),
        message: t.lend.then(|| (lens, t.messages.get(&t.turn.mission_id).cloned().unwrap_or_default())),
        asks: t.asks.clone(),
        teammate: Some("Wren".into()),
        open_link: Rc::new(|t: &mut Thread, url: &str| match t.refuse.clone() {
            Some(why) => Err(why),
            None => {
                t.opened.push(url.to_owned());
                Ok(())
            }
        }),
        now_ms: NOW,
        diff: &diff,
    };
    col().w(640.0).child(card(&t.turn, &around, &Palette::new(true)).unwrap_or_else(|| col().key("nothing")))
}

fn thread(turn: PublicCloudTurn, cloud: Option<Arc<Cloud>>, lend: bool) -> Thread {
    Thread { turn, cloud, lend, messages: HashMap::new(), asks: vec!["Add a dates helper.".into()], opened: Vec::new(), refuse: None }
}

fn thread_of(turn: PublicCloudTurn, cloud: Option<Arc<Cloud>>, lend: bool) -> Runtime<Thread> {
    let mut rt = Runtime::new(thread(turn, cloud, lend), view, (700.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn cloud(pull_requests: bool) -> (Arc<Cloud>, mpsc::Sender<Option<String>>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(Cloud { pull_requests, answers: Mutex::new(Some(rx)), ..Cloud::default() }), tx)
}

fn said(rt: &Runtime<Thread>, words: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn keyed(rt: &Runtime<Thread>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn words(rt: &Runtime<Thread>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<Thread>, key: &str) {
    let e = keyed(rt, key).unwrap_or_else(|| panic!("no {key} on the card: {:?}", words(rt)));
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
}

/// The presses made since the last frame run, and the view runs again.
fn frame(rt: &mut Runtime<Thread>) {
    rt.frame(1.0 / 60.0);
}

/// Until what the cloud computer answered has come back, then the frame that draws it: the host's wake is the
/// window's update.
fn landed(rt: &mut Runtime<Thread>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !answers_waiting() {
        assert!(std::time::Instant::now() < until, "no answer came back");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    rt.update(|_, _| {});
    frame(rt);
}

const K: &str = "cloud-turn-mission_1";

fn key(part: &str) -> String {
    format!("{K}-{part}")
}

// case: offers its change, still there, with what it touched
#[test]
fn offers_its_change_still_there_with_what_it_touched() {
    let rt = thread_of(turn(CloudTurnState::There), None, false);
    let card = keyed(&rt, K).expect("the card");
    assert_eq!((card.role, card.label.as_deref()), ("region", Some(REGION)));
    assert_eq!(said(&rt, TITLE).expect("its title").role, "heading");
    assert!(said(&rt, "2 files · +18 −6 · not here yet").is_some(), "{:?}", words(&rt));
    for each in ["src/dates.ts", "+12", "−4", "tests/dates.test.ts", "+6", "−2", SHOW_THE_CHANGE, "Apply to this folder", "Discard…", NOTE_BUTTONS] {
        assert!(said(&rt, each).is_some(), "{each} is not on the card: {:?}", words(&rt));
    }
    assert!(NOTE_BUTTONS.contains("the next turn carries on from it there"));
    assert_eq!(keyed(&rt, &key("apply")).unwrap().help.as_deref(), Some(APPLY_TITLE));
    assert_eq!(keyed(&rt, &key("show")).unwrap().expanded, Some(false));

    // Six files listed, then how many more; a binary file says so in place of its counts; counts that are both zero
    // draw nothing, and their dot goes with them.
    let mut many = turn(CloudTurnState::There);
    many.files = Some((0..8).map(|i| CloudChangeFile { path: format!("f{i}.txt"), added: 0, removed: 0, binary: i == 0 }).collect());
    let rt = thread_of(many, None, false);
    assert!(said(&rt, "8 files · not here yet").is_some(), "{:?}", words(&rt));
    assert!(said(&rt, "binary").is_some());
    assert!(said(&rt, "f5.txt").is_some() && said(&rt, "f6.txt").is_none());
    assert!(said(&rt, "and 2 more").is_some());
    let mut one = turn(CloudTurnState::There);
    one.files = Some(vec![CloudChangeFile { path: "a.txt".into(), added: 0, removed: 3, binary: false }]);
    assert!(said(&thread_of(one, None, false), "1 file · −3 · not here yet").is_some());
}

// case: says it was brought home, and says nothing more for a change a later turn carries
#[test]
fn says_it_was_brought_home_and_says_nothing_more_for_a_change_a_later_turn_carries() {
    let mut home = turn(CloudTurnState::Home);
    home.applied_at = chrono::DateTime::from_timestamp_millis(NOW - 3 * 60_000).map(|at| at.to_rfc3339());
    let rt = thread_of(home.clone(), None, false);
    assert!(said(&rt, "Brought into this folder 3 minutes ago").is_some(), "{:?}", words(&rt));
    assert!(said(&rt, "2 files · +18 −6").is_some());
    assert_eq!(keyed(&rt, K).unwrap().role, "status");
    home.applied_at = None;
    home.files = Some(Vec::new());
    let rt = thread_of(home, None, false);
    assert!(said(&rt, BROUGHT_HOME).is_some());
    assert!(keyed(&rt, &key("counts")).is_none(), "no counts for no files");

    let rt = thread_of(turn(CloudTurnState::Carried), None, false);
    assert!(keyed(&rt, "nothing").is_some() && keyed(&rt, K).is_none());
    assert!(!words(&rt).iter().any(|w| w.contains("cloud")));

    // Drawn only once the turn has ended: its change is being read.
    let rt = thread_of(turn(CloudTurnState::Working), None, false);
    assert!(said(&rt, "Reading what it changed on your cloud computer…").is_some());
    assert_eq!(keyed(&rt, &key("note")).unwrap().role, "status");
}

#[test]
fn a_change_put_back_or_unread_says_so_in_a_note() {
    assert!(said(&thread_of(turn(CloudTurnState::Discarded), None, false), PUT_BACK).is_some());
    let mut none = turn(CloudTurnState::None);
    none.files = Some(Vec::new());
    assert!(said(&thread_of(none, None, false), NOTHING_CHANGED).is_some());
    let mut failed = turn(CloudTurnState::Failed);
    failed.problem = Some("GitHub did not answer.".into());
    assert!(said(&thread_of(failed.clone(), None, false), "What it changed on your cloud computer could not be read. GitHub did not answer.").is_some());
    failed.problem = None;
    assert!(said(&thread_of(failed, None, false), COULD_NOT_BE_READ).is_some(), "no trailing space without a problem");
}

// case: offers a pull request beside Apply, and the open one by its number
#[test]
fn offers_a_pull_request_beside_apply_and_the_open_one_by_its_number() {
    let (c, _tx) = cloud(true);
    let rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    let apply = said(&rt, "Apply to this folder").unwrap();
    let offered = said(&rt, "Open a pull request").unwrap_or_else(|| panic!("{:?}", words(&rt)));
    assert!(offered.rect[0] > apply.rect[0], "beside Apply, after it");
    let mut open = turn(CloudTurnState::There);
    open.open_pull_request = Some(CloudPullRequest { number: 7, url: "https://github.com/acme/hearth/pull/7".into(), into: None });
    assert!(said(&thread_of(open, Some(c), true), "Add to pull request #7").is_some());
    // Not offered where the host cannot open one.
    let (c, _tx) = cloud(false);
    for rt in [thread_of(turn(CloudTurnState::There), None, true), thread_of(turn(CloudTurnState::There), Some(c), true)] {
        assert!(!words(&rt).iter().any(|w| w.contains("pull request")), "{:?}", words(&rt));
    }
}

// case: says a change went to a pull request, with a way to open it
#[test]
fn says_a_change_went_to_a_pull_request_with_a_way_to_open_it() {
    let mut sent = turn(CloudTurnState::Pr);
    sent.pull_request = Some(CloudPullRequest { number: 7, url: "https://github.com/acme/hearth/pull/7".into(), into: Some("main".into()) });
    let mut rt = thread_of(sent.clone(), None, false);
    for each in ["Sent to pull request #7", "into main", "2 files · +18 −6", OPEN_ON_GITHUB] {
        assert!(said(&rt, each).is_some(), "{each}: {:?}", words(&rt));
    }
    assert_eq!(keyed(&rt, &key("open")).unwrap().role, "button");
    press(&mut rt, &key("open"));
    frame(&mut rt);
    assert_eq!(rt.state.opened, ["https://github.com/acme/hearth/pull/7"]);
    // The host may refuse the address, and the line says why.
    rt.update(|t, _| t.refuse = Some("Locust does not open that address.".into()));
    press(&mut rt, &key("open"));
    frame(&mut rt);
    assert_eq!(said(&rt, "Locust does not open that address.").and_then(|e| e.key), Some(key("refusal")));
    assert_eq!(rt.state.opened.len(), 1);
    // No number: the words without one, and nothing to open.
    sent.mission_id = "mission_2".into();
    sent.pull_request = None;
    let rt = thread_of(sent, None, false);
    assert!(said(&rt, SENT_TO_A_PULL_REQUEST).is_some() && said(&rt, OPEN_ON_GITHUB).is_none());
}

#[test]
fn nothing_reaches_the_cloud_computer_without_a_press() {
    let (c, _tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    for _ in 0..30 {
        frame(&mut rt);
    }
    let asked = [&c.patches, &c.applies, &c.discards, &c.sends].map(|n| n.load(Ordering::SeqCst));
    assert_eq!(asked, [0, 0, 0, 0]);
}

#[test]
fn apply_runs_once_for_a_double_press_and_its_answer_lands_on_the_card() {
    let (c, tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    press(&mut rt, &key("apply"));
    press(&mut rt, &key("apply"));
    frame(&mut rt);
    assert_eq!(card_of("mission_1").busy, Some(Busy::Apply));
    assert!(said(&rt, "Applying…").is_some(), "{:?}", words(&rt));
    // While it runs, nothing else on the card can start.
    press(&mut rt, &key("discard-ask"));
    press(&mut rt, &key("pull-request"));
    press(&mut rt, &key("apply"));
    frame(&mut rt);
    assert!(!card_of("mission_1").confirming && !card_of("mission_1").composing);
    assert!(!rt.state.messages.contains_key("mission_1"), "no box opened");
    tx.send(Some("Your folder has changes to src/dates.ts. Commit or put them away first.".into())).unwrap();
    landed(&mut rt);
    assert_eq!(c.applies.load(Ordering::SeqCst), 1, "one press, one apply");
    let problem = said(&rt, "Your folder has changes to src/dates.ts. Commit or put them away first.").expect("the reason");
    assert_eq!(problem.role, "alert");
    assert!(said(&rt, "Apply to this folder").is_some());
    // Pressed again, the reason goes while it runs.
    press(&mut rt, &key("apply"));
    frame(&mut rt);
    assert_eq!(card_of("mission_1").problem, None);
    tx.send(None).unwrap();
    landed(&mut rt);
    assert_eq!(c.applies.load(Ordering::SeqCst), 2);
    assert!(card_of("mission_1").busy.is_none());
}

#[test]
fn discard_asks_first_and_runs_once_only_from_its_ask() {
    let (c, tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    press(&mut rt, &key("discard-ask"));
    press(&mut rt, &key("discard-ask"));
    frame(&mut rt);
    assert_eq!(c.discards.load(Ordering::SeqCst), 0, "Discard… only asks");
    assert!(said(&rt, ASK).is_some(), "{:?}", words(&rt));
    assert_eq!(keyed(&rt, &key("asking")).unwrap().label.as_deref(), Some("Discard the change"));
    assert!(said(&rt, "Apply to this folder").is_none(), "the ask stands in for the buttons");
    // Keep it puts the ask away and discards nothing.
    press(&mut rt, &key("keep"));
    frame(&mut rt);
    assert!(said(&rt, ASK).is_none() && c.discards.load(Ordering::SeqCst) == 0);
    press(&mut rt, &key("discard-ask"));
    frame(&mut rt);
    press(&mut rt, &key("discard"));
    press(&mut rt, &key("discard"));
    // Keep it, pressed on the ask as drawn after Discard has started: the ask stays until the discard answers.
    press(&mut rt, &key("keep"));
    frame(&mut rt);
    assert!(card_of("mission_1").confirming);
    assert!(said(&rt, "Discarding…").is_some());
    tx.send(None).unwrap();
    landed(&mut rt);
    assert_eq!(c.discards.load(Ordering::SeqCst), 1, "one press, one discard");
    assert!(said(&rt, ASK).is_none(), "the ask goes when the discard has answered");
}

#[test]
fn a_press_on_a_card_that_has_changed_since_it_was_drawn_runs_nothing() {
    let (c, _tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    // Drawn with its buttons: Discard… is pressed, and before the ask is drawn the old Apply is pressed too.
    press(&mut rt, &key("discard-ask"));
    press(&mut rt, &key("apply"));
    // And the old pull request button: the card is asking now, so no box opens.
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    assert_eq!(card_of("mission_1").busy, None);
    assert!(card_of("mission_1").confirming && !card_of("mission_1").composing);
    assert!(said(&rt, ASK).is_some());
    // Drawn asking: Keep it is pressed, and the old Discard after it.
    press(&mut rt, &key("keep"));
    press(&mut rt, &key("discard"));
    frame(&mut rt);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!([c.applies.load(Ordering::SeqCst), c.discards.load(Ordering::SeqCst)], [0, 0]);
    assert!(said(&rt, "Apply to this folder").is_some());
}

#[test]
fn show_reads_the_change_once_and_hide_puts_it_away() {
    let (c, tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    press(&mut rt, &key("show"));
    press(&mut rt, &key("show"));
    frame(&mut rt);
    assert!(said(&rt, READING_THE_CHANGE).is_some(), "{:?}", words(&rt));
    assert!(said(&rt, HIDE_THE_CHANGE).is_some());
    assert_eq!(keyed(&rt, &key("show")).unwrap().expanded, Some(true));
    tx.send(Some("--- /dev/null\n+++ b/src/dates.ts\n@@ -0,0 +1,2 @@\n+export const a = 1\n+export const b = 2\n".into())).unwrap();
    landed(&mut rt);
    assert_eq!(c.patches.load(Ordering::SeqCst), 1, "one read for two presses");
    assert!(said(&rt, READING_THE_CHANGE).is_none());
    let region = keyed(&rt, &key("change/src/dates.ts")).expect("the file's section");
    assert_eq!((region.role, region.label.as_deref()), ("region", Some("src/dates.ts")));
    assert!(said(&rt, "added").is_some() && said(&rt, "diff of src/dates.ts").is_some(), "{:?}", words(&rt));
    press(&mut rt, &key("show"));
    press(&mut rt, &key("show"));
    frame(&mut rt);
    assert!(keyed(&rt, &key("change")).is_none() && said(&rt, SHOW_THE_CHANGE).is_some());
    assert_eq!(c.patches.load(Ordering::SeqCst), 1, "Hide reads nothing");
    // A cloud computer that does not answer says so where the change would be.
    press(&mut rt, &key("show"));
    frame(&mut rt);
    tx.send(None).unwrap();
    landed(&mut rt);
    assert!(said(&rt, DID_NOT_ANSWER).is_some());
}

#[test]
fn with_no_cloud_computer_the_card_answers_as_electron_does_with_no_bridge() {
    let mut rt = thread_of(turn(CloudTurnState::There), None, true);
    press(&mut rt, &key("apply"));
    frame(&mut rt);
    assert!(said(&rt, NOT_READY).is_some(), "{:?}", words(&rt));
    press(&mut rt, &key("discard-ask"));
    frame(&mut rt);
    press(&mut rt, &key("discard"));
    frame(&mut rt);
    assert!(said(&rt, NOT_READY).is_some() && said(&rt, ASK).is_none());
    press(&mut rt, &key("show"));
    frame(&mut rt);
    assert!(said(&rt, DID_NOT_ANSWER).is_some());
}

#[test]
fn a_pull_request_opens_on_a_draft_sends_once_and_keeps_the_words_when_refused() {
    let (c, tx) = cloud(true);
    let mut rt = thread_of(turn(CloudTurnState::There), Some(c.clone()), true);
    rt.update(|t, _| t.asks = vec!["Add a dates helper.".into(), "Now test it.".into()]);
    frame(&mut rt);
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    let draft = locust_core::folder_commit::commit_draft(&rt.state.asks, Some("Wren"));
    assert_eq!(rt.state.messages["mission_1"].text, draft);
    assert!(rt.state.messages["mission_1"].focused, "the box takes the keys as it opens");
    assert_eq!(keyed(&rt, &key("writing")).unwrap().label.as_deref(), Some("Open a pull request"));
    assert!(said(&rt, "Message").is_some() && said(&rt, "Open the pull request").is_some() && said(&rt, NOTE_NEW_PULL_REQUEST).is_some());
    assert!(said(&rt, "Apply to this folder").is_none());
    // Its words as they stand when Send is pressed, once for two presses.
    rt.update(|t, _| t.messages.get_mut("mission_1").unwrap().text = "Add a dates helper\n\nWith tests.".into());
    frame(&mut rt);
    press(&mut rt, &key("send"));
    press(&mut rt, &key("send"));
    frame(&mut rt);
    assert!(said(&rt, "Opening…").is_some(), "{:?}", words(&rt));
    // Escape does not put the box away while it sends.
    rt.key(KeyEvent::from(Key::Escape));
    frame(&mut rt);
    assert!(card_of("mission_1").composing);
    tx.send(Some("That change touches a file GitHub's copy does not have. Apply it here instead.".into())).unwrap();
    landed(&mut rt);
    assert_eq!(*c.sent.lock().unwrap(), ["Add a dates helper\n\nWith tests."]);
    assert!(said(&rt, "That change touches a file GitHub's copy does not have. Apply it here instead.").is_some());
    assert!(said(&rt, "Apply to this folder").is_some(), "refused, it goes back to its buttons");
    // The next press brings the words back, not a new draft, and the reason goes.
    rt.update(|t, _| t.messages.get_mut("mission_1").unwrap().text = "something else".into());
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    assert_eq!(rt.state.messages["mission_1"].text, "Add a dates helper\n\nWith tests.");
    assert_eq!(card_of("mission_1").problem, None);
    // Empty words send nothing.
    rt.update(|t, _| t.messages.get_mut("mission_1").unwrap().text = "  \n ".into());
    frame(&mut rt);
    press(&mut rt, &key("send"));
    frame(&mut rt);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(c.sends.load(Ordering::SeqCst), 1);
    assert!(!answers_waiting() && card_of("mission_1").busy.is_none());
    // Cancel and Escape put the box away and send nothing.
    press(&mut rt, &key("cancel"));
    frame(&mut rt);
    assert!(said(&rt, "Apply to this folder").is_some() && !card_of("mission_1").composing);
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    frame(&mut rt);
    rt.key(KeyEvent::from(Key::Escape));
    frame(&mut rt);
    assert!(!card_of("mission_1").composing, "{:?}", words(&rt));
    // Sent: the words are not kept.
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    rt.update(|t, _| t.messages.get_mut("mission_1").unwrap().text = "Second try".into());
    frame(&mut rt);
    press(&mut rt, &key("send"));
    frame(&mut rt);
    tx.send(None).unwrap();
    landed(&mut rt);
    assert_eq!(card_of("mission_1").kept, None);
    assert_eq!(c.sends.load(Ordering::SeqCst), 2);
}

#[test]
fn more_for_the_open_pull_request_says_its_number_while_it_is_written_and_sent() {
    let (c, tx) = cloud(true);
    let mut open = turn(CloudTurnState::There);
    open.open_pull_request = Some(CloudPullRequest { number: 7, url: "https://github.com/acme/hearth/pull/7".into(), into: None });
    let mut rt = thread_of(open, Some(c), true);
    press(&mut rt, &key("pull-request"));
    frame(&mut rt);
    assert_eq!(keyed(&rt, &key("writing")).unwrap().label.as_deref(), Some("Add to pull request #7"));
    assert!(said(&rt, "Add to pull request #7").is_some() && said(&rt, &note_add_to(7)).is_some());
    press(&mut rt, &key("send"));
    frame(&mut rt);
    assert!(said(&rt, "Adding…").is_some());
    tx.send(None).unwrap();
    landed(&mut rt);
}

#[test]
fn the_head_sets_title_and_counts_on_one_line_inside_the_cards_padding_in_both_smoothings() {
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let _scope = rune::text::with_families("Figtree", "Geist Mono");
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(thread(turn(CloudTurnState::There), None, false), view, (700.0, 900.0), Env::new(true, 1.0), fonts);
        rt.frame(0.0);
        let card = keyed(&rt, K).unwrap();
        let title = keyed(&rt, &key("title")).unwrap();
        let counts = keyed(&rt, &key("counts")).unwrap();
        // `.lc-cloudchange` padding 12/16 (space-5, space-6) inside its 1-point edge, the cloud at 15, then space-4.
        assert!((title.rect[0] - (card.rect[0] + 1.0 + 16.0 + 15.0 + 8.0)).abs() < 0.6, "{smoothing:?}: title at {:?} in {:?}", title.rect, card.rect);
        assert!(title.rect[1] >= card.rect[1] + 1.0 + 12.0 - 0.6, "{smoothing:?}");
        // One line: the counts beside the title, at the head's far end, and the title takes the room between.
        assert!((counts.rect[1] + counts.rect[3] / 2.0 - (title.rect[1] + title.rect[3] / 2.0)).abs() < 1.0, "{smoothing:?}");
        assert!(counts.rect[0] >= title.rect[0] + title.rect[2] + 7.4, "{smoothing:?}");
        assert!((counts.rect[0] + counts.rect[2] - (card.rect[0] + card.rect[2] - 1.0 - 16.0)).abs() < 0.6, "{smoothing:?}: counts end at the padding");
    }
}

fn sidecar(root: &std::path::Path, turns: serde_json::Value) -> std::path::PathBuf {
    std::fs::create_dir_all(root).unwrap();
    let file = root.join("cloud-turns.json");
    std::fs::write(
        &file,
        serde_json::json!({
            "tasks": {
                "t_ab12cd34ef56": {"taskId": "t_ab12cd34ef56", "codespace": "locust-hearth-x7q9", "repo": "acme/hearth", "branch": "main",
                    "pullRequest": {"number": 7, "url": "https://github.com/acme/hearth/pull/7", "branch": "locust/cloud", "into": "main"}},
                "t_badrepo1234": {"taskId": "t_badrepo1234", "codespace": "x", "repo": "acme/../etc"},
                "nope": {"taskId": "nope", "codespace": "x", "repo": "acme/hearth"}
            },
            "turns": turns
        })
        .to_string(),
    )
    .unwrap();
    file
}

#[test]
fn reads_each_turn_from_the_sidecar_as_the_cloud_computer_makes_it_public() {
    let root = std::env::temp_dir().join(format!("locust-cloud-card-{}", locust_core::invariants::unique_nanos()));
    // A made-up token, put together here so no token-shaped text sits in this public file.
    let token = ["ghp", "_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let file = sidecar(
        &root,
        serde_json::json!({
            "m_there": {"missionId": "m_there", "taskId": "t_ab12cd34ef56", "state": "there", "files": [{"path": "a.txt", "added": 1, "removed": 0}]},
            "m_pr": {"missionId": "m_pr", "taskId": "t_ab12cd34ef56", "state": "pr", "pullRequest": {"number": 8, "url": "https://github.com/acme/hearth/pull/8", "into": "main"}},
            "m_failed": {"missionId": "m_failed", "taskId": "t_ab12cd34ef56", "state": "failed", "problem": format!("token {token} refused")},
            "m_odd": {"missionId": "m_odd", "taskId": "t_ab12cd34ef56", "state": "sideways"},
            "m_bad_repo": {"missionId": "m_bad_repo", "taskId": "t_badrepo1234", "state": "there"},
            "m_bad_task": {"missionId": "m_bad_task", "taskId": "nope", "state": "there"},
            "m_other": {"missionId": "m_else", "taskId": "t_ab12cd34ef56", "state": "there"},
            "../x": {"missionId": "../x", "taskId": "t_ab12cd34ef56", "state": "there"}
        }),
    );
    let turns = recorded_turns(&[file]);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(turns.keys().collect::<Vec<_>>(), ["m_failed", "m_odd", "m_pr", "m_there"]);
    // The conversation's own pull request, offered only while the change waits there.
    assert_eq!(turns["m_there"].open_pull_request.as_ref().map(|pr| pr.number), Some(7));
    assert_eq!(turns["m_pr"].open_pull_request, None);
    assert_eq!(turns["m_pr"].pull_request.as_ref().and_then(|pr| pr.into.as_deref()), Some("main"));
    assert_eq!(turns["m_odd"].state, CloudTurnState::Failed);
    let problem = turns["m_failed"].problem.as_deref().unwrap();
    assert!(!problem.contains(&token), "{problem}");
}

#[test]
fn a_pull_requests_draft_asks_for_the_turn_and_the_earlier_turns_carried_into_its_change() {
    let meta = |id: &str, prompt: &str| ledger::Metadata { mission_id: id.into(), prompt: prompt.into(), ..Default::default() };
    let metas = vec![meta("m0", "Unrelated"), meta("m1", "First ask"), meta("m2", "Second ask"), meta("m3", "Third ask"), meta("m4", "Later")];
    let at = |id: &str, state: CloudTurnState, task: &str, outcome: Option<CloudTurnOutcome>| {
        let mut t = turn(state);
        t.mission_id = id.into();
        t.task_id = task.into();
        t.outcome = outcome;
        (id.to_owned(), t)
    };
    let turns: BTreeMap<String, PublicCloudTurn> = [
        at("m0", CloudTurnState::Carried, "t_othertask01", None),
        at("m1", CloudTurnState::Carried, "t_ab12cd34ef56", None),
        at("m2", CloudTurnState::Carried, "t_ab12cd34ef56", Some(CloudTurnOutcome::Home)),
        at("m3", CloudTurnState::There, "t_ab12cd34ef56", None),
    ]
    .into_iter()
    .collect();
    assert_eq!(asks_for(&metas, &turns["m3"], &turns), ["First ask", "Third ask"]);
}

// The call site: the window's thread draws the card under the turn's work, and not under the last turn while it runs.
#[test]
fn the_thread_draws_the_card_under_the_turns_work_and_not_while_the_turn_runs() {
    let root = std::env::temp_dir().join(format!("locust-cloud-card-thread-{}", locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    sidecar(
        store.electron(),
        serde_json::json!({"mission_1": {"missionId": "mission_1", "taskId": "t_ab12cd34ef56", "state": "there",
            "files": [{"path": "src/dates.ts", "added": 12, "removed": 4}]}}),
    );
    let mut state = super::super::tests_live_state();
    state.data = Some(store);
    let pane = state.ledger.as_mut().unwrap();
    pane.snapshot.tip = "mission_2".into();
    pane.snapshot.turn_metas = vec![
        ledger::Metadata { mission_id: "mission_1".into(), ..Default::default() },
        ledger::Metadata { mission_id: "mission_2".into(), ..Default::default() },
    ];
    pane.items = vec![
        ledger::Item::User("First question".into()),
        ledger::Item::Assistant { item_id: "a1".into(), text: "First work".into(), r#final: true },
        ledger::Item::User("Second question".into()),
        ledger::Item::Assistant { item_id: "a2".into(), text: "Second work".into(), r#final: true },
    ];
    let mut rt = Runtime::new(
        state,
        |s: &State, _: &mut rune::Cx<State>| super::super::message_column(&s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(true), s),
        (1000.0, 1800.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let y = |rt: &Runtime<State>, wanted: &str| rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(wanted)).map(|e| e.rect[1]);
    let title = y(&rt, TITLE).expect("the card in the thread");
    assert!(y(&rt, "First work").unwrap() < title && title < y(&rt, "Second question").unwrap());
    assert!(y(&rt, "1 file · +12 −4 · not here yet").is_some());
    // No cloud computer answers this window: Apply says so on the card.
    let apply = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key("apply").as_str())).unwrap();
    rt.pointer_down(apply.rect[0] + apply.rect[2] / 2.0, apply.rect[1] + apply.rect[3] / 2.0);
    rt.pointer_up(apply.rect[0] + apply.rect[2] / 2.0, apply.rect[1] + apply.rect[3] / 2.0);
    rt.frame(0.1);
    assert!(y(&rt, NOT_READY).is_some());
    // The last turn, while it runs, has no card yet.
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.tip = "mission_1".into();
        pane.snapshot.turn_metas.truncate(1);
        pane.items.truncate(2);
        pane.snapshot.running = true;
    });
    rt.frame(0.2);
    assert!(y(&rt, TITLE).is_none());
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = false);
    rt.frame(0.3);
    assert!(y(&rt, TITLE).is_some());
    let _ = std::fs::remove_dir_all(&root);
}


#[test]
fn job214_d3_the_existing_engine_generation_refreshes_the_mounted_change_card_even_with_the_same_file_metadata() {
    use locust_core::engine_api::PresentationReads;
    let root = std::env::temp_dir().join(format!("locust-cloud-revision-{}", locust_core::invariants::unique_nanos()));
    let native = root.join("native");
    let file = sidecar(&native, serde_json::json!({
        "m_revision": {"missionId": "m_revision", "taskId": "t_ab12cd34ef56", "state": "working"}
    }));
    let first = std::fs::read_to_string(&file).unwrap();
    // Hold the observed metadata exactly equal, as on a filesystem whose
    // timestamp precision cannot distinguish consecutive same-size writes.
    let before = std::fs::metadata(&file).unwrap();
    let after = first.replace("\"working\"", "\"none\"   ");
    assert_ne!(first, after);
    assert_eq!(first.len(), after.len());
    let mut s = State::default();
    s.data = Some(locust_core::store::Store::new(native, root.join("electron")).unwrap());
    let presentation = |revision| {
        let mut answer = PresentationReads::default();
        answer.cloud_revision = Some(revision);
        Arc::new(answer)
    };
    s.engine_presentation = Some(presentation(1));
    // Off still reads historical attribution as before, but does not key a
    // new read to the cloud generation even if a stand-in supplies one.
    let view = |s: &State, _: &mut rune::Cx<State>| {
        col().w(640.0).child(in_thread(s, "m_revision", &Palette::new(true)).unwrap_or_else(col))
    };
    let said = |rt: &Runtime<State>, words| {
        rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
    };
    let mut rt = Runtime::new(s, view, (700.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(said(&rt, READING_WHAT_IT_CHANGED));

    std::fs::write(&file, after).unwrap();
    std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(before.modified().unwrap()).unwrap();
    let metadata = std::fs::metadata(&file).unwrap();
    assert_eq!(metadata.modified().unwrap(), before.modified().unwrap());
    assert_eq!(metadata.len(), before.len());
    rt.update(|s, _| s.engine_presentation = Some(presentation(2)));
    rt.frame(1.0);
    assert!(said(&rt, READING_WHAT_IT_CHANGED), "off adds no generation-based read");
    rt.update(|s, _| s.cloud_computer.switch = true);
    rt.frame(1.0);
    assert!(said(&rt, NOTHING_CHANGED), "the existing presentation revision refreshes the real sidecar-backed card");
    assert!(!said(&rt, READING_WHAT_IT_CHANGED));
    drop(rt);
    std::fs::remove_dir_all(&root).unwrap();
}

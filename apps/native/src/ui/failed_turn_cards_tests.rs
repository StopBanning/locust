//! A turn that did not go through, drawn headless through the message column the way the window draws the newest
//! turn. Electron's `Thread.tsx` (`DiagnosticLine`, `ReceiptCard`) and, for a usage limit, Big Brother's review of
//! 26 Nov (`docs/REVIEW-ui-changes-2026-11-26.md`, change 2, approved by Colin as better than Electron's
//! `Thread.tsx:557-564`): ONE amber card, "Claude Code reached its 5-hour limit · resets Wed 8:30 PM", the carry-on
//! button inside it, no raw tag, no second line repeating the limit, and the receipt folded to "Details".
use super::*;
use crate::messages::message_column;
use locust_core::ledger::{Item, Snapshot};
use std::collections::BTreeMap;

const LIMIT: &str = "5-hour window 100% used \u{b7} resets 2026-11-26T01:30:00.000Z";
const SAID: &str = "You've hit your 5-hour limit \u{b7} resets 8:30pm";

fn meta() -> ledger::Metadata {
    ledger::Metadata {
        mission_id: "mission_8f3a91c2d4".into(),
        prompt: "Do the looks pass".into(),
        runtime: "claude".into(),
        model: "opus".into(),
        cli_version: Some("2.1.322".into()),
        ..Default::default()
    }
}

/// A turn that ended on Claude's limit: the limit, the run's own sentence about it, and the offer to carry on.
fn limited_items() -> Vec<Item> {
    vec![
        Item::User("Do the looks pass".into()),
        Item::Limit { kind: "quota-exhausted".into(), text: LIMIT.into() },
        Item::Note { level: "error".into(), text: SAID.into() },
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "plan".into() },
    ]
}

/// A turn that failed for a real reason: the error alone.
fn failed_items() -> Vec<Item> {
    vec![
        Item::User("Do the looks pass".into()),
        Item::Note { level: "error".into(), text: "Claude Code could not start: spawn ENOENT".into() },
    ]
}

thread_local! { static THREAD: std::cell::RefCell<Vec<Item>> = const { std::cell::RefCell::new(Vec::new()) }; }

/// The newest turn in a window of its own (a press needs the app's state to be the State alone).
fn window(items: Vec<Item>, tweak: impl FnOnce(&mut Snapshot, &mut State)) -> Box<rune::Runtime<State>> {
    let mut snapshot = Snapshot { turn_metas: vec![meta()], tip: "mission_8f3a91c2d4".into(), failed: true, ..Default::default() };
    let mut s = State::default();
    tweak(&mut snapshot, &mut s);
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("mission_8f3a91c2d4".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    THREAD.with(|held| *held.borrow_mut() = items);
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| THREAD.with(|held| message_column(&held.borrow(), "Wren", &Palette::new(true), s)), (800.0, 3000.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

fn drawn(items: Vec<Item>, tweak: impl FnOnce(&mut Snapshot)) -> Vec<rune::ElementInfo> {
    window(items, |snapshot, _| tweak(snapshot)).elements()
}


fn words(drawn: &[rune::ElementInfo]) -> Vec<String> {
    let mut with_words: Vec<_> = drawn.iter().filter(|e| e.text.is_some()).collect();
    with_words.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    with_words.iter().filter_map(|e| e.text.clone()).collect()
}

fn find<'a>(drawn: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    drawn.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("nothing drawn under {key}: {:?}", words(drawn)))
}

fn with_offer(s: &mut State) {
    s.carry_offer = Some(("codex".into(), None, None));
}

fn card_of(drawn: &[rune::ElementInfo]) -> &rune::ElementInfo {
    let amber = crate::look::controls::Look::new(true).c("amber-tint");
    drawn.iter().find(|e| e.fill == amber).unwrap_or_else(|| panic!("no amber card: {:?}", words(drawn)))
}

fn inside(inner: &rune::ElementInfo, outer: &rune::ElementInfo) -> bool {
    let (i, o) = (inner.rect, outer.rect);
    i[0] >= o[0] - 0.5 && i[1] >= o[1] - 0.5 && i[0] + i[2] <= o[0] + o[2] + 0.5 && i[1] + i[3] <= o[1] + o[3] + 0.5
}

#[test]
fn a_usage_limit_is_one_amber_card_saying_who_reached_which_limit_and_when_it_resets() {
    let d = drawn(limited_items(), |_| {});
    card_of(&d);
    let said = find(&d, "limit-said").text.clone().unwrap();
    let shape = locust_core::invariants::regex(r"^Claude Code reached its 5-hour limit · resets ([A-Z][a-z]{2} )?\d{1,2}:\d{2} (AM|PM)$");
    assert!(shape.is_match(&said), "{said}");
    assert_eq!(words(&d).iter().filter(|w| w.starts_with("Claude Code reached")).count(), 1, "said once: {:?}", words(&d));
}

#[test]
fn the_limit_card_has_no_raw_tag_no_red_and_no_second_line_repeating_the_limit() {
    let d = drawn(limited_items(), |_| {});
    let w = words(&d);
    assert!(!w.iter().any(|x| x == "Usage limit reached" || x == "QUOTA-EXHAUSTED" || x.contains("quota")), "{w:?}");
    assert!(!w.iter().any(|x| x == SAID || x.contains("hit your 5-hour limit")), "the run's own sentence is the same news: {w:?}");
    assert!(!w.iter().any(|x| x.contains("2026-11-26T")), "{w:?}");
    let red = crate::look::controls::Look::new(true).c("red-tint");
    assert!(d.iter().all(|e| e.fill != red), "nothing red for a limit");
}

#[test]
fn carrying_on_is_a_button_inside_the_card_not_a_second_card_beside_it() {
    let d = window(limited_items(), |_, s| with_offer(s)).elements();
    let button = find(&d, "carry-on-button");
    assert!(inside(button, card_of(&d)), "button {:?} in card {:?}", button.rect, card_of(&d).rect);
    let w = words(&d);
    assert!(w.iter().any(|x| x == "Carry on with Codex CLI"), "{w:?}");
    assert_eq!(w.iter().filter(|x| *x == "Choose another agent").count(), 1, "{w:?}");
    assert!(!w.iter().any(|x| x.contains("ran out of its plan")), "the limit is not said twice: {w:?}");
    assert!(w.iter().any(|x| x.starts_with("What it did is kept")), "what carrying on keeps is still said: {w:?}");
}

/// Claude's plan ran out, Codex carried the work on and then failed for a reason of its own: each says what is its own.
#[test]
fn after_a_carry_on_each_agents_stop_is_its_own() {
    let claude = meta();
    let codex = ledger::Metadata { mission_id: "mission_carried".into(), runtime: "codex".into(), ..Default::default() };
    let mut items = limited_items();
    items.truncate(3);
    items.push(Item::Handoff { from: Box::new(claude), to: Box::new(codex.clone()) });
    items.push(Item::Note { level: "error".into(), text: "Codex could not start: spawn ENOENT".into() });
    let said = words(&drawn(items, |snapshot| { snapshot.turn_metas = vec![codex]; snapshot.tip = "mission_carried".into(); }));
    assert!(said.iter().any(|line| line.starts_with("Claude Code reached its 5-hour limit")), "{said:?}");
    assert!(!said.iter().any(|line| line.starts_with("Codex reached")), "{said:?}");
    assert!(said.iter().any(|line| line.contains("Codex could not start")), "its own failure is not folded away: {said:?}");
    assert!(!said.iter().any(|line| line == SAID), "Claude's limit is still said once");
}

#[test]
fn a_limit_turn_that_is_still_going_offers_no_carry_on() {
    let d = window(limited_items(), |snapshot, s| {
        with_offer(s);
        snapshot.running = true;
    })
    .elements();
    assert!(d.iter().all(|e| e.key.as_deref() != Some("carry-on-button")));
}

#[test]
fn after_any_other_stop_carrying_on_is_the_card_it_was() {
    let items = vec![
        Item::User("Do the looks pass".into()),
        Item::Note { level: "error".into(), text: "Claude Code stopped".into() },
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "process".into() },
    ];
    let d = window(items, |_, s| with_offer(s)).elements();
    let w = words(&d);
    assert!(w.iter().any(|x| x.contains("stopped because its process failed")), "{w:?}");
    assert!(w.iter().any(|x| x == "Carry on with Codex CLI"), "{w:?}");
    assert!(w.iter().any(|x| x == "Claude Code stopped"), "a real error is still its own line: {w:?}");
}

#[test]
fn after_any_other_stop_a_turn_still_going_offers_no_carry_on() {
    let items = vec![
        Item::User("Do the looks pass".into()),
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "process".into() },
    ];
    let d = window(items, |snapshot, s| {
        with_offer(s);
        snapshot.running = true;
    })
    .elements();
    assert!(words(&d).iter().all(|x| !x.starts_with("Carry on with") && !x.starts_with("Claude Code stopped because")), "{:?}", words(&d));
}

#[test]
fn a_limit_turn_folds_its_receipt_to_details_and_the_press_brings_it_up() {
    let mut rt = window(limited_items(), |_, _| {});
    let w = words(&rt.elements());
    assert!(w.iter().any(|x| x == "Details"), "{w:?}");
    assert!(!w.iter().any(|x| x == "DURABLE RECEIPT"), "{w:?}");
    let (x, y) = rt.find("receipt-details").expect("Details is a press");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let opened = words(&rt.elements());
    assert!(opened.iter().any(|x| x == "DURABLE RECEIPT") && opened.iter().any(|x| x == "Failed"), "{opened:?}");
    // One press, as Electron's single `open`: the card's rows show at once.
    assert!(opened.iter().any(|x| x == "Runtime") && opened.iter().any(|x| x == "Ledger"), "{opened:?}");
}

#[test]
fn red_stays_for_a_real_error_and_its_receipt_stays_a_card() {
    let d = drawn(failed_items(), |_| {});
    let said = d.iter().find(|e| e.text.as_deref() == Some("Claude Code could not start: spawn ENOENT")).expect("the error line");
    assert_eq!(said.text_color, Some(crate::look::controls::Look::new(true).c("red-text")));
    assert_eq!(find(&d, "receipt-title").text.as_deref(), Some("DURABLE RECEIPT"));
    assert!(words(&d).iter().all(|x| x != "Details"));
}

#[test]
fn a_warning_that_is_only_a_temporary_limit_is_a_line_not_the_card() {
    let items = vec![Item::User("hi".into()), Item::Limit { kind: "temporary-rate-limit".into(), text: LIMIT.into() }];
    let d = drawn(items, |snapshot| snapshot.failed = false);
    let line = words(&d).into_iter().find(|w| w.starts_with("5-hour window")).expect("the warning is said");
    assert!(!line.contains("2026-11-26T"), "{line}");
    assert!(d.iter().all(|e| e.fill != crate::look::controls::Look::new(true).c("amber-tint")));
}

#[test]
fn a_warning_is_its_sentence_in_amber_with_no_warning_label() {
    let items = vec![Item::User("hi".into()), Item::Note { level: "warning".into(), text: "Codex retried the connection".into() }];
    let d = drawn(items, |snapshot| snapshot.failed = false);
    let said = d.iter().find(|e| e.text.as_deref() == Some("Codex retried the connection")).unwrap_or_else(|| panic!("{:?}", words(&d)));
    assert_eq!(said.text_color, Some(crate::look::controls::Look::new(true).c("amber-text")));
}

#[test]
fn a_failed_turn_ends_on_the_durable_receipt() {
    // The app's own faces: without them both faces are the same stand-in, and as wide.
    crate::look::configure_fonts(&Default::default(), false);
    let d = drawn(failed_items(), |_| {});
    let tag = find(&d, "receipt-tag");
    assert_eq!(tag.text.as_deref(), Some("Failed"), "shell.css:26156–26180: not capitals");
    assert_eq!(tag.text_color, Some(crate::look::controls::Look::new(true).c("red-text")));
    assert_eq!(find(&d, "receipt-line").text.as_deref(), Some("claude 2.1.322 / opus \u{b7} no checkpoints \u{b7} record readable"));
    // Thread.tsx:763 .lc-rail__meta: the mono face at 11.5, as the rest of the receipt's rail.
    let kept = d.iter().find(|e| e.text.as_deref() == Some("restored from local ledger")).unwrap();
    let wide = |font| rune::text::advance("restored from local ledger", font);
    let (mono, plain) = (wide(crate::look::type_::COMMAND_NOTE.mono()), wide(crate::look::type_::COMMAND_NOTE));
    assert!((kept.rect[2] - mono).abs() < 1.0 && (plain - mono).abs() > 2.0, "{} against {mono}, not {plain}", kept.rect[2]);
    assert!(find(&d, "durable-receipt").rect[1] > d.iter().find(|e| e.text.as_deref() == Some("Claude Code could not start: spawn ENOENT")).unwrap().rect[1]);
}

// status.ts:506, shell.css:2896: a finished turn's opened receipt says Completed in blue.
#[test]
fn a_finished_turns_opened_receipt_says_completed_in_blue() {
    let mut rt = window(vec![Item::User("hi".into())], |snapshot, s| {
        snapshot.failed = false;
        s.activity_open.insert(format!("receipt:{}", snapshot.tip), true);
    });
    rt.frame(0.3);
    let d = rt.elements();
    let tag = find(&d, "receipt-tag");
    assert_eq!(tag.text.as_deref(), Some("Completed"));
    assert_eq!(tag.text_color, Some(crate::look::controls::Look::new(true).c("blue-text")));
}

#[test]
fn the_receipts_line_counts_checkpoints_and_names_what_never_reported_back() {
    let d = drawn(failed_items(), |snapshot| {
        snapshot.turn_metas[0].checkpoint_unsettled = BTreeMap::from([(1, 0), (2, 2)]);
    });
    assert_eq!(find(&d, "receipt-line").text.as_deref(), Some("claude 2.1.322 / opus \u{b7} 2 checkpoints \u{b7} record readable \u{b7} 2 unverified"));
}

#[test]
fn a_record_that_could_not_be_read_says_incomplete_and_a_stopped_turn_has_no_second_receipt() {
    let d = drawn(failed_items(), |snapshot| snapshot.damaged = true);
    assert_eq!(find(&d, "receipt-line").text.as_deref(), Some("claude 2.1.322 / opus \u{b7} no checkpoints \u{b7} record incomplete"));
    // A routine, finished turn carries no news: no card (Electron draws its quiet "Details" link instead).
    let ok = drawn(vec![Item::User("hi".into()), Item::Assistant { item_id: "a".into(), text: "Done.".into(), r#final: true }], |snapshot| snapshot.failed = false);
    assert!(ok.iter().all(|e| e.key.as_deref() != Some("durable-receipt")), "{:?}", words(&ok));
}

#[test]
fn a_turn_still_running_has_no_receipt_yet() {
    let d = drawn(failed_items(), |snapshot| snapshot.running = true);
    assert!(d.iter().all(|e| e.key.as_deref() != Some("durable-receipt")));
}

#[test]
fn the_receipt_line_opens_the_rest_of_the_record() {
    let items = failed_items();
    let mut snapshot = Snapshot { turn_metas: vec![meta()], tip: "mission_8f3a91c2d4".into(), failed: true, ..Default::default() };
    snapshot.turn_metas[0].cwd = Some("/Users/c/work/locust".into());
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("mission_8f3a91c2d4".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    // A press needs the app's state to be the State alone, and a view function that holds no items of its own.
    thread_local! { static THREAD: std::cell::RefCell<Vec<Item>> = const { std::cell::RefCell::new(Vec::new()) }; }
    THREAD.with(|held| *held.borrow_mut() = items);
    let mut rt = rune::Runtime::new(s, |s, _| THREAD.with(|held| message_column(&held.borrow(), "Wren", &Palette::new(true), s)), (800.0, 3000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(!words(&rt.elements()).iter().any(|w| w == "Checkpoints"), "closed at rest");
    let (x, y) = rt.find("receipt-summary").expect("the line is a press");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let opened = words(&rt.elements());
    for label in ["Runtime", "Ran on", "Run", "Checkpoints", "Ledger"] {
        assert!(opened.iter().any(|w| w == label), "{label} in {opened:?}");
    }
    assert!(opened.iter().any(|w| w == "8f3a91c2"), "{opened:?}");
    assert!(opened.iter().any(|w| w.ends_with("locust") && w.contains('\u{b7}')), "the folder is named: {opened:?}");
}

// Receives the actual engine request from the press, without any provider or real account.
struct CarryAccountEngine(
    std::sync::mpsc::Sender<(String, String, Option<String>)>,
    Option<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>,
);

impl locust_core::engine_api::EngineApi for CarryAccountEngine {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<engine::Started, String> { unreachable!() }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, id: &str, runtime: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> {
        self.0.send((id.into(), runtime.into(), None)).unwrap();
        if let Some(gate) = &self.1 {
            gate.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            return Err("fixture refusal".into());
        }
        Ok(("carried".into(), None, "ask".into()))
    }
    fn carry_with(&self, id: &str, runtime: &str, _: Option<&str>, also: &locust_core::carry_on::CarryOnAlso) -> Result<(String, Option<String>, String), String> {
        self.0.send((id.into(), runtime.into(), also.account.clone())).unwrap();
        Ok(("carried".into(), None, "ask".into()))
    }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

// case: offers the card’s carry-on on another signed-in account of the same agent before any other agent
#[test]
fn the_limit_card_offers_the_other_signed_in_account_first() {
    use locust_core::agent_accounts::{Account, AccountState, Agent};
    const SPENT: &str = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const WORK: &str = "account_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    // The fake engine is process-wide, so it exists only in this exact test's own child.
    const CHILD: &str = "LOCUST_CARRY_ACCOUNT_CARD_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::the_limit_card_offers_the_other_signed_in_account_first");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1").args(["--exact", name.split_once("::").unwrap().1, "--nocapture"]).output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (sent, received) = std::sync::mpsc::channel();
    locust_core::engine_api::install(std::sync::Arc::new(CarryAccountEngine(sent, None))).unwrap();
    let mut rt = window(limited_items(), |snapshot, s| {
        s.engine = Some(Kind::Native);
        s.agent_accounts.accounts = vec![
            Account { id: SPENT.into(), agent: Agent::Claude, name: "Spent".into(), state: AccountState::Ready },
            Account { id: WORK.into(), agent: Agent::Claude, name: "Work".into(), state: AccountState::Ready },
        ];
        snapshot.items = limited_items();
        snapshot.turn_metas[0].resolved_route_id = format!("claude-account:{SPENT}");
        s.carry_offer = crate::carry_offer_for(s, snapshot);
    });
    assert!(words(&rt.elements()).iter().any(|line| line == "Carry on with Claude Code · Work"), "{:?}", words(&rt.elements()));
    let ready = vec!["claude".to_owned(), "codex".to_owned()];
    let chosen = locust_core::carry_on::PlanRunsOut { runtime: "codex".into(), model: None, automatic: false };
    assert_eq!(crate::carry_offer_route(&rt.state, "claude", Some(SPENT), Some(&chosen), &ready), Some(("codex".into(), None, None)));
    // App.tsx:6590 asks for the other account whatever stopped the turn, and `carryOnReady` leaves out an agent at its limit.
    assert_eq!(crate::carry_offer_route(&rt.state, "claude", Some(SPENT), None, &ready), Some(("claude".into(), None, Some(WORK.into()))));
    rt.state.limited_runtimes.insert("codex".into(), "resets at 6pm".into());
    assert_eq!(crate::carry_offer_route(&rt.state, "claude", Some(SPENT), Some(&chosen), &ready), Some(("claude".into(), None, Some(WORK.into()))));
    rt.state.agent_accounts.accounts.clear();
    assert_eq!(crate::carry_offer_route(&rt.state, "claude", Some(SPENT), Some(&chosen), &ready), None);
    rt.state.limited_runtimes.clear();
    let (x, y) = rt.find("carry-on-button").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Rune queues a press on release; the frame delivers it to the handler.
    rt.frame(0.0);
    assert!(rt.state.flight.is_some(), "the button pressed the real carry action");
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
        ("mission_8f3a91c2d4".into(), "claude".into(), Some(WORK.into())));
}

/// App.tsx:6543–6568 derives the offer from the discovery and settings the window already holds.
/// A finished ledger answer mounts the real carry-on button without reading the roster or probing installed tools.
#[test]
fn job210_carry_card_reads_the_held_plan_and_only_the_ready_cli_agents_when_the_ledger_lands() {
    use locust_core::agents::{Found, Auth, Probe};
    let ready = |id: &str, ready: bool, through_cli: bool| Found {
        id: id.into(), display_name: id.into(), installed: true, version: None,
        auth: if ready { Auth::Authenticated } else { Auth::Unauthenticated },
        ready, status: if ready { Probe::Ready } else { Probe::AuthRequired },
        unsupported_note: None, through_cli, checking: false,
    };
    let mut rt = window(limited_items(), |snapshot, s| {
        // This is a rendered ledger answer on stand-ins only: no real engine or roster discovery.
        s.demo = true;
        crate::take_team_connectors(s, serde_json::json!({"settings":{"planRunsOut":{
            "runtime":"cursor","model":"sample-model","automatic":false
        }}}));
        s.settings_panel.agents = Some(vec![
            ready("codex", false, true), ready("antigravity", true, false), ready("cursor", true, true)
        ]);
        snapshot.items = limited_items();
    });
    // The real answer is already here; there is no next read to ask for.
    rt.state.ledger.as_mut().unwrap().due = f64::INFINITY;
    let snapshot = rt.state.ledger.as_ref().unwrap().snapshot.clone();
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.ledger_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    rt.state.ledger_job.request(snapshot, |snapshot| Ok((
        ledger::Session::new(std::path::PathBuf::new(), snapshot.tip.clone()),
        snapshot.into(), false, Vec::new()
    )));
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("the ledger answer wakes the window");
    rt.update(|s, tx| { crate::ledger_tick(s, 0.0, tx); });
    rt.frame(0.0);
    assert!(words(&rt.elements()).iter().any(|w| w == "Carry on with sample-model"), "{:?}", words(&rt.elements()));
    // The agent signs out, the other agent was never ready, and Antigravity does not have its CLI.
    // The old actionable offer must disappear even though the ledger has not changed.
    rt.update(|s, _| {
        s.settings_panel.agents.as_mut().unwrap()[2] = ready("cursor", false, true);
        crate::refresh_carry_offer(s);
    });
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("carry-on-button")));
}

/// App.tsx:6561 works the offer out from the setting on every render: a new choice in Settings changes the card.
#[test]
fn a_new_choice_in_settings_changes_the_open_carry_on_card() {
    use locust_core::agents::{Auth, Found, Probe};
    use locust_core::carry_on::PlanRunsOut;
    let dir = std::env::temp_dir().join(format!("locust-carry-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let ready = |id: &str| Found {
        id: id.into(), display_name: id.into(), installed: true, version: None, auth: Auth::Authenticated, ready: true,
        status: Probe::Ready, unsupported_note: None, through_cli: true, checking: false,
    };
    let mut rt = window(limited_items(), |snapshot, s| {
        s.data = Some(store);
        s.settings_panel.agents = Some(vec![ready("codex"), ready("cursor")]);
        snapshot.items = limited_items();
    });
    rt.update(|s, _| {
        crate::refresh_carry_offer(s);
    });
    rt.frame(0.0);
    assert!(words(&rt.elements()).iter().any(|w| w == "Carry on with Codex CLI"), "{:?}", words(&rt.elements()));
    rt.update(|s, _| crate::settings_panel::set_plan(s, Some(PlanRunsOut { runtime: "cursor".into(), model: None, automatic: false })));
    rt.frame(0.0);
    assert!(words(&rt.elements()).iter().any(|w| w == "Carry on with Cursor Agent"), "{:?}", words(&rt.elements()));
    crate::settings_panel::finish_io_test(&mut rt.state);
    let _ = std::fs::remove_dir_all(&dir);
}

// Thread.tsx:2128 and App.tsx:6576–6587: while this exact carry-on request
// is waiting, its failed turn's remedy stays drawn but disabled.
#[test]
fn job216_carry_on_keeps_starting_disabled_until_its_real_request_answers() {
    const CHILD: &str = "LOCUST_JOB216_CARRY_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::job216_carry_on_keeps_starting_disabled_until_its_real_request_answers");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1").args(["--exact", name.split_once("::").unwrap().1, "--nocapture"]).output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (seen, calls) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    locust_core::engine_api::install(std::sync::Arc::new(CarryAccountEngine(seen, Some(std::sync::Mutex::new(held))))).unwrap();
    let items = vec![
        Item::User("Do the looks pass".into()),
        Item::Note { level: "error".into(), text: "Claude Code stopped".into() },
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "process".into() },
    ];
    let mut rt = Box::new(window(items, |_, s| { with_offer(s); s.engine = Some(Kind::Native); }));
    let click = |rt: &mut rune::Runtime<State>| {
        let (x, y) = rt.find("carry-on-button").expect("carry-on remedy remains drawn");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    };
    // Queue both actual presses while they are still shown from the idle
    // frame. The starting receipt also owns the old-frame model link.
    for key in ["carry-on-button", "carry-on-choose-another"] {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap().0, "mission_8f3a91c2d4");
    assert!(rt.state.model_menu.is_none());
    for _ in 0..40 { rt.frame(0.016); }
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("carry-on-button")).expect("the pending remedy stays mounted");
    assert!(!button.focusable && button.opacity < 0.6, "held answer does not let the remedy be pressed twice: {button:?}");
    let disabled = rt.accessibility_tree().nodes.into_iter().find(|(_, n)| n.author_id() == Some("carry-on-button")).unwrap().1.is_disabled();
    assert!(disabled, "the disabled state is also spoken");
    assert!(rt.accessibility_tree().nodes.into_iter()
        .find(|(_, n)| n.author_id() == Some("carry-on-choose-another")).unwrap().1.is_disabled());
    assert!(words(&rt.elements()).iter().any(|word| word == "Starting…"));
    click(&mut rt);
    assert!(calls.try_recv().is_err(), "the second physical press starts nothing");
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.sending.is_pending() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    // The existing receipt road takes the refusal and releases the flight.
    rt.update(|s, tx| { crate::poll_data(s, 0.0, tx); });
    for _ in 0..40 { rt.frame(0.016); }
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some("carry-on-button") && e.focusable), "on refusal the remedy is available again");
    assert!(words(&rt.elements()).iter().any(|word| word == "fixture refusal"), "and the card says why");
}

/// The answer that came while another conversation was on screen is with its own turn when the person returns, and an
/// agent list that came back empty is not still loading.
#[test]
fn a_refused_carry_on_and_an_empty_agent_list_are_said_on_the_card() {
    let items = || vec![
        Item::User("Do the looks pass".into()),
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "process".into() },
    ];
    for (turn, shown) in [("mission_8f3a91c2d4", true), ("another-turn", false)] {
        let said = words(&window(items(), |_, s| {
            with_offer(s);
            s.carry_refusals.lock().unwrap().insert(turn.into(), "Codex is not signed in.".into());
            s.models.insert(crate::CARRY_TARGET.into(), Vec::new());
            s.model_menu = Some(crate::CARRY_TARGET.into());
        }).elements());
        assert_eq!(said.iter().any(|word| word == "Codex is not signed in."), shown, "{said:?}");
        assert!(said.iter().any(|word| word == "No models found."), "{said:?}");
        assert!(!said.iter().any(|word| word.starts_with("Loading models")), "{said:?}");
    }
}

#[test]
fn a_ledger_folder_that_could_not_be_shown_is_said() {
    let mut s = State::default();
    let (wake, woke) = std::sync::mpsc::channel();
    s.ledger_reveal.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    for (answer, said) in [(None, false), (Some("The ledger folder could not be opened.".to_owned()), true)] {
        s.ledger_reveal.request(answer, |answer| answer);
        woke.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(crate::failed_turn_cards::ledger_reveal_answered(&mut s), said);
        assert_eq!(s.composer_note.is_some(), said);
    }
}

/// A different admission or a normal user Send must not borrow this
/// failed mission's Starting… label (App.tsx:6576 addresses missionId).
#[test]
fn job216_only_the_matching_carry_admission_keeps_the_failed_offer_mounted() {
    for (wrong_tip, ordinary_send, wrong_conversation, running) in [
        (true,false,false,false),
        (false,true,false,false),
        (false,false,true,false),
        (false,false,false,true),
    ] {
        let mut rt = Box::new(window(vec![
            Item::User("Do the looks pass".into()),
            Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: "process".into() },
        ], |snapshot,s| {
            snapshot.running=running;
            with_offer(s);
            s.flight=Some(Flight {
                teammate_id: "tm_wren".into(),
                conversation_id: Some(if wrong_conversation { "another" } else { "mission_8f3a91c2d4" }.into()),
                after_tip: Some(if wrong_tip { "another" } else { "mission_8f3a91c2d4" }.into()),
                header: None,
                message: ordinary_send.then(|| "A different message".into()),
            });
        }));
        rt.frame(0.0);
        assert!(rt.find("carry-on-button").is_none(), "another admission must not mount the failed remedy");
    }
}

// Electron Thread.tsx:1971–2046: actual persistence failures have one card
// and the local ledger path with its real action, not a generic warning line.
#[test]
fn job217_a_failed_write_offers_only_its_own_ledger_folder() {
    let (_dir, store) = crate::org::tests::temp_store();
    let (sent, received) = std::sync::mpsc::channel();
    let window_thread = std::thread::current().id();
    let sentence = locust_core::ledger_failure::sentence(Some("The record could not be appended."));
    let id = meta().mission_id;
    let mut rt = Box::new(window(failed_items(), |_, s| {
        s.data = Some(store.clone());
        s.ledger_failures.insert(id.clone(), sentence.clone());
        s.relay_live.notices = locust_core::ledger_failure::lines(Some("The record could not be appended."), None, false)
            .into_iter().map(|message| native::RelayNotice { mission_id: id.clone(), message, level: "warning".into() }).collect();
        s.ledger_reveal_test = Some(Arc::new(move |path| { sent.send((path, std::thread::current().id())).unwrap(); }));
    }));
    let drawn = rt.elements();
    assert_eq!(words(&drawn).iter().filter(|word| word.as_str() == locust_core::ledger_failure::TITLE).count(), 1);
    let card = find(&drawn, "ledger-persistence-card");
    let button = find(&drawn, "show-ledger-folder");
    assert!(inside(button, card));
    assert!(words(&drawn).iter().any(|word| word == "Show the ledger folder"));
    assert!(words(&drawn).iter().any(|word| word == &store.root().join("mission-ledger").to_string_lossy()));
    assert!(words(&drawn).iter().any(|word| word == "AT RISK"));
    let (x,y) = rt.find("show-ledger-folder").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.0);
    let (path, worker) = received.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(path, store.ledger_dir().unwrap());
    assert_ne!(worker, window_thread, "the reveal never waits on the window");
    // Queue the real press on the old drawing, then replace the conversation
    // before the next look runs that callback. No request may be submitted.
    let (x,y) = rt.find("show-ledger-folder").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.state.ledger.as_mut().unwrap().snapshot.tip = "m_other".into();
    rt.frame(0.0);
    assert_eq!(rt.state.ledger_reveal_test_requests, 1, "the old real press did not submit a worker for another mission");
    assert!(rt.find("show-ledger-folder").is_none(), "the other mission has no write failure");
}

#[test]
fn job217_a_runtime_error_or_missing_path_does_not_offer_a_ledger_action() {
    let mut rt = Box::new(window(failed_items(), |_, _| {}));
    assert!(rt.find("ledger-persistence-card").is_none());
    rt.update(|s,_| { s.ledger_failures.insert(meta().mission_id, locust_core::ledger_failure::sentence(None)); });
    rt.frame(0.0);
    assert!(rt.find("ledger-persistence-card").is_some());
    assert!(rt.find("show-ledger-folder").is_none(), "there is no path to reveal, as Thread.tsx:2029");
}

struct PersistenceEngine(std::sync::Mutex<Option<Arc<locust_core::engine_api::PresentationReads>>>);
impl locust_core::engine_api::EngineApi for PersistenceEngine {
    fn presentation_snapshot(&self) -> Option<Arc<locust_core::engine_api::PresentationReads>> { self.0.lock().unwrap().clone() }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<engine::Started, String> { unreachable!() }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

#[test]
fn job217_a_held_or_old_engine_answer_cannot_withdraw_the_known_failure_card() {
    const CHILD: &str = "LOCUST_JOB217_FAILURE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::job217_a_held_or_old_engine_answer_cannot_withdraw_the_known_failure_card");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1").args(["--exact", name.split_once("::").unwrap().1, "--nocapture"]).output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = Arc::new(PersistenceEngine(std::sync::Mutex::new(None)));
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store) = crate::org::tests::temp_store();
    let mut rt = window(failed_items(), |_,s| s.data = Some(store.clone()));
    let poll = |rt: &mut rune::Runtime<State>| { rt.update(|s,_| { crate::read_engine_presentation(s); }); rt.frame(0.0); };
    poll(&mut rt);
    assert!(rt.find("show-ledger-folder").is_none());
    let mut known = locust_core::engine_api::PresentationReads::default();
    known.ledger_failures = Some(std::collections::BTreeMap::from([(meta().mission_id, locust_core::ledger_failure::sentence(None))]));
    *engine.0.lock().unwrap() = Some(Arc::new(known));
    poll(&mut rt);
    assert!(rt.find("show-ledger-folder").is_some());
    *engine.0.lock().unwrap() = None;
    poll(&mut rt);
    assert!(rt.find("show-ledger-folder").is_some(), "no answer is not a withdrawal");
    *engine.0.lock().unwrap() = Some(Arc::new(locust_core::engine_api::PresentationReads::default()));
    poll(&mut rt);
    assert!(rt.find("show-ledger-folder").is_some(), "an older engine did not report an empty list");
    let mut empty = locust_core::engine_api::PresentationReads::default();
    empty.ledger_failures = Some(Default::default());
    *engine.0.lock().unwrap() = Some(Arc::new(empty));
    poll(&mut rt);
    assert!(rt.find("show-ledger-folder").is_none(), "a known empty answer is distinct");
}

#[test]
fn job217_the_failed_admission_uses_the_original_box_and_says_nothing_ran() {
    let (_dir, store) = crate::org::tests::temp_store();
    let mut rt = window(failed_items(), |_,s| s.data = Some(store.clone()));
    rt.update(|s,_| {
        crate::pages::show_without_draft(s, crate::pages::Page::Conversation);
        let key = crate::conversation_draft_key(s).unwrap();
        let origin = crate::send_away::Origin { draft_key: key, queue_key: None, words: "Keep my message".into(), files: Some(vec![]), carried: Default::default() };
        crate::send_away::return_draft(s, &origin, &locust_core::ledger_failure::sentence(Some("The record could not be made.")));
    });
    rt.frame(0.0);
    assert!(rt.find("show-ledger-folder").is_some());
    assert_eq!(rt.state.draft.text, "Keep my message");
    let all = words(&rt.elements());
    assert!(all.iter().any(|line| line.contains("nothing ran, nothing was changed")));
    assert!(!all.iter().any(|line| line == "NOT UNDONE"));
    rt.update(|s,_| s.draft_return_note = Some("Local conversation could not be read.".into()));
    rt.frame(0.0);
    assert!(rt.find("show-ledger-folder").is_none());
}

#[test]
fn job231_failed_receipt_keeps_verification_and_unverified_ink_and_opens_its_tip_facts(){
    let mut rt=window(failed_items(),|snapshot,_|{
        snapshot.damaged=true;
        snapshot.turn_metas[0].checkpoint_unsettled.insert(2,2);
        snapshot.tip_receipt=Some(ledger::TipReceiptFacts{
            events:17,truncated:true,cost:Some(locust_core::benchmark::RunCost{usd:Some(0.42),..Default::default()})
        });
        snapshot.cost=Some(locust_core::benchmark::RunCost{usd:Some(99.0),..Default::default()});
    });
    let l=crate::look::controls::Look::new(true);
    let nodes=rt.elements();
    let line=find(&nodes,"receipt-line");
    assert_eq!(line.text_style.unwrap().size,type_::COMMAND_NOTE.size);
    let amber=l.c("amber-text").premul(1.0);
    let rect=line.rect;
    let at=|i:&rune::render::Instance|i.rect[0]>=rect[0]-2.0&&i.rect[1]>=rect[1]-2.0
        &&i.rect[0]+i.rect[2]<=rect[0]+rect[2]+2.0&&i.rect[1]+i.rect[3]<=rect[1]+rect[3]+2.0
        &&i.fill.iter().zip(amber).all(|(a,b)|(a-b).abs()<0.002);
    assert!(rt.instances.iter().filter(|i|at(i)).count()>10,"the actual folded words include both amber facts");
    let (x,y)=rt.find("receipt-summary").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    let nodes=rt.elements();
    let unverified=find(&nodes,"receipt-value-Unverified");
    let events=find(&nodes,"receipt-value-Events");
    let cost=find(&nodes,"receipt-value-Cost");
    let ledger=find(&nodes,"receipt-value-Ledger");
    assert_eq!(unverified.text.as_deref(),Some("2 actions started and never reported an outcome"));
    assert_eq!(events.text.as_deref(),Some("17 recorded · window truncated for display"));
    assert_eq!(cost.text.as_deref(),Some("$0.42"));
    assert_eq!(unverified.text_color,Some(l.c("amber-text")));
    assert_eq!(ledger.text_color,Some(l.c("amber-text")));
    assert_eq!(cost.text_color,Some(l.c("text-secondary")));
    assert_eq!(cost.text_style.unwrap().size,type_::BODY.size);
    assert_eq!(find(&nodes,"receipt-title").text_style.unwrap().size,type_::COMMAND_NOTE.size);
    for value in [events,cost,unverified,ledger]{
        assert!(value.rect[2]<=rune::text::advance("0",type_::BODY)*60.0+0.6);
    }
}

// Thread.tsx:2050-2057 over shell.css:1890-1957: Locust's own failure is the red card, its head in the words' colour;
// the agent's last word stays a line, and an earlier turn's failure is never a card.
#[test]
fn a_failure_on_locusts_own_side_is_a_card_and_the_agents_own_is_a_line() {
    let why = "The connection to Codex dropped before it answered.";
    let items = |later: bool| {
        let mut items = vec![Item::User("Do the looks pass".into()), Item::Note { level: "error".into(), text: "Codex stopped.".into() },
            Item::Note { level: "error".into(), text: why.into() }];
        if later { items.push(Item::User("Again".into())); }
        items
    };
    let titles = |els: &[rune::ElementInfo]| els.iter().filter(|e| e.text.as_deref() == Some("The run could not continue")).count();
    let els = drawn(items(false), |snap| snap.host_card = Some(why.into()));
    let find = |said: &str| els.iter().find(|e| e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("{said} not drawn"));
    let look = crate::look::tokens(true);
    let card = els.iter().find(|e| e.fill == look.color("red-tint") && e.border == look.color("red-border")).expect("the card");
    assert_eq!(find("The run could not continue").text_color, Some(look.color("text-primary")));
    assert_eq!(find(why).text_color, Some(look.color("text-secondary")));
    assert_eq!(find("Codex stopped.").text_color, Some(look.color("red-text")));
    assert_eq!((find(why).rect[0] - card.rect[0]).round(), 13.0, "12 of padding inside the 1 point border");
    assert_eq!(titles(&els), 1);
    assert_eq!(titles(&drawn(items(false), |_| ())), 0, "no word from the host, no card");
    assert_eq!(titles(&drawn(items(false), |snap| { snap.host_card = Some(why.into()); snap.running = true; })), 0, "not while it runs");
    assert_eq!(titles(&drawn(items(true), |snap| snap.host_card = Some(why.into()))), 0, "an earlier turn's failure is a line");
}

// Thread.tsx:1984–1991: the red receipt header is an inline SVG then one
// literal space and the actual failure title. The SVG bottom shares the
// UI line baseline, not the centre of a line-height box (shell.css:1898–1906).
#[test]
fn job236_persistence_failure_head_uses_one_inline_space_and_the_text_baseline() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let rt=job236_failed_window(true);
    let nodes=rt.elements();
    let shield=find(&nodes,"ledger-persistence-card-shield");
    let title=find(&nodes,"ledger-persistence-card-title");
    let l=crate::look::controls::Look::new(true);
    assert_eq!(shield.rect[2..],[13.0,13.0]);
    assert_eq!(title.text.as_deref(),Some(locust_core::ledger_failure::TITLE));
    assert_eq!(title.text_style,Some(l.ty.control));
    let space=rune::text::advance(" ",l.ty.control);
    assert!((title.rect[0]-shield.rect[0]-shield.rect[2]-space).abs()<0.6,
        "shield {:?}, title {:?}, one space {space}",shield.rect,title.rect);
    let mut fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let line=fonts.layout_rich(title.text.as_deref().unwrap(),&[],l.ty.control,1.0,None);
    let baseline=line.lines().next().unwrap().metrics().baseline;
    assert!((shield.rect[1]+shield.rect[3]-title.rect[1]-baseline).abs()<0.75,
        "shield {:?}, title {:?}, baseline {baseline}",shield.rect,title.rect);
    eprintln!("failure shield {:?}; title {:?}; CSS space {space}; text baseline {baseline}",shield.rect,title.rect);
}

// Thread.tsx:760 and :763; shell.css:9461–9465. Although only the title
// carries the redundant lc-mono class, both metadata spans are mono.
// Measure both actual runs against the same mono advance and their line box.
#[test]
fn job236_durable_receipt_title_and_restoration_are_both_mono_metadata() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let rt=job236_failed_window(false);
    let nodes=rt.elements();
    let title=find(&nodes,"receipt-title");
    let restored=nodes.iter().find(|e|e.text.as_deref()==Some("restored from local ledger")).unwrap();
    let l=crate::look::controls::Look::new(true);
    let mono=type_::COMMAND_NOTE.mono();
    let mut fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    for words in [title,restored] {
        let text=words.text.as_deref().unwrap();
        let (w,h)=fonts.measure(text,mono,1.0);
        let (plain,_)=fonts.measure(text,type_::COMMAND_NOTE,1.0);
        assert!((plain-w).abs()>2.0,"independent faces really differ for {text}");
        assert_eq!(words.text_style,Some(mono));
        assert_eq!(words.text_color,Some(l.c("text-muted")));
        assert!((words.rect[2]-w).abs()<0.75&&(words.rect[3]-h).abs()<0.75,"{text}: {:?} vs {w}×{h}",words.rect);
        assert!(words.visible.iter().zip(words.rect).all(|(a,b)|(a-b).abs()<0.75),"{text} clipped");
        eprintln!("durable metadata {text:?}: actual {:?}, mono {w}×{h}, UI width {plain}",words.rect);
    }
    assert!((title.rect[1]+title.rect[3]/2.0-restored.rect[1]-restored.rect[3]/2.0).abs()<0.75);
}

#[inline(never)]
fn job236_failed_window(persistence:bool)->Box<rune::Runtime<State>> {
    let mut s=State::default();
    let snapshot=Snapshot{turn_metas:vec![meta()],tip:"mission_8f3a91c2d4".into(),failed:true,..Default::default()};
    if persistence {
        s.ledger_failures.insert(snapshot.tip.clone(),locust_core::ledger_failure::sentence(Some("The record could not be appended.")));
    }
    s.ledger=Some(LedgerPane {
        cold_tip:None,
        header:Teammate{id:"tm_wren".into(),name:"Wren".into(),role:"Engineer".into(),runtime:None,model:None,account:None,busy:false,runs_in:"local".into(),folder:None},
        conversation:Conversation{conversation_id:Some(snapshot.tip.clone()),turns:Vec::new()},
        items:failed_items(),dir:std::path::PathBuf::new(),worker:None,snapshot,due:0.0,loading:false,
        after_tip:None,after_tip_deadline:None,backoff:0.0,
    });
    let mut rt=Box::new(rune::Runtime::with_text(s,|s,_|message_column(&s.ledger.as_ref().unwrap().items,"Wren",&Palette::new(true),s),
        (800.0,1800.0),rune::Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    rt
}

// Thread.tsx:2121–2132: provider, process and plan are different sentences,
// one suggested route, held during another run. The approved 26 Nov
// limit consolidation only moves the plan action into its amber card;
// the additional agent chooser is also a decided Native difference.
#[test]
fn job237_carry_on_renders_each_reason_and_its_one_suggested_action() {
    for (why,expected) in [
        ("provider","Claude Code stopped on an error before it did anything, so another agent can do the task from the start."),
        ("process","Claude Code stopped because its process failed. The next agent is told to reconcile unfinished actions before carrying on."),
        ("plan","What it did is kept, and the next agent is told what was done and what is left."),
    ] {job237_measure_carry_reason(why,expected);}
}

#[inline(never)]
fn job237_measure_carry_reason(why:&str,expected:&str) {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let items=if why=="plan" {limited_items()}else{vec![
        Item::User("Do the looks pass".into()),
        Item::Note{level:"error".into(),text:"Claude Code stopped".into()},
        Item::CarryOn{conversation_id:"mission_8f3a91c2d4".into(),from:"claude".into(),why:why.into()}
    ]};
    let mut rt=window(items,|_,s|with_offer(s));
    rt.frame(0.1);
    let l=crate::look::controls::Look::new(true);
    let nodes=rt.elements();
    let note=nodes.iter().find(|e|e.text.as_deref()==Some(expected)).expect("the reason's precise words");
    let press=find(&nodes,"carry-on-button");
    assert_eq!(nodes.iter().filter(|e|e.key.as_deref()==Some("carry-on-button")).count(),1);
    assert_eq!((press.label.as_deref(),press.role),(Some("Carry on with Codex CLI"),"button"));
    assert_eq!((press.rect[3],press.fill,press.border),(28.0,l.c("lime-tint"),l.c("lime-border")));
    assert_eq!((note.text_style.unwrap().size,note.text_color),(13.0,Some(l.c("text-muted"))));
    assert!(note.rect[0]+note.rect[2]<=press.rect[0]-12.0+0.75);
    assert!((note.rect[1]+note.rect[3]/2.0-press.rect[1]-press.rect[3]/2.0).abs()<0.75);
    if why=="plan" {assert!(inside(press,card_of(&nodes)),"the approved single amber card");}
    eprintln!("carry {why}: reason {:?}, actual suggested button {:?}",note.rect,press.rect);
    rt.update(|s,_|s.ledger.as_mut().unwrap().snapshot.running=true);
    rt.frame(0.1);
    assert!(rt.find("carry-on-button").is_none(),"no suggested action while another turn is in progress");
}

fn agent(id: &str, ready: bool) -> locust_core::agents::Found {
    use locust_core::agents::{Auth, Found, Probe};
    Found {
        id: id.into(), display_name: id.into(), installed: true, version: None,
        auth: if ready { Auth::Authenticated } else { Auth::Unauthenticated }, ready,
        status: if ready { Probe::Ready } else { Probe::AuthRequired },
        unsupported_note: None, through_cli: true, checking: false,
    }
}

const AHEAD: &str = "What it did is kept. Try again when your usage resets, or connect another AI agent in Settings to carry on now.";
const UNKNOWN: &str = "What it did is kept. Try again when usage is available, or connect another AI agent in Settings to carry on now.";
const PAST: &str = "What it did is kept. The reset time has passed, so you can try again.";

/// The newest turn at its limit, read `hours` from its reset, with these agents found.
fn at_the_limit(items: Vec<Item>, hours: i64, agents: Option<Vec<locust_core::agents::Found>>) -> Box<rune::Runtime<State>> {
    let reset = chrono::DateTime::parse_from_rfc3339("2026-11-26T01:30:00Z").unwrap().timestamp_millis();
    window(items.clone(), move |snapshot, s| {
        s.scene_live_now_ms = Some(reset + hours * 3_600_000);
        s.settings_panel.agents = agents;
        snapshot.items = items;
        s.carry_offer = crate::carry_offer_for(s, snapshot);
    })
}

/// What the row under the limit says: the one line that begins with what is kept.
fn kept(rt: &rune::Runtime<State>) -> String {
    let lines: Vec<_> = words(&rt.elements()).into_iter().filter(|w| w.contains("What it did is kept")).collect();
    assert_eq!(lines.len(), 1, "said once: {lines:?}");
    lines[0].clone()
}

fn drawn_key(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn a_limit_nobody_can_carry_on_says_when_to_try_again() {
    let only = || Some(vec![agent("claude", true)]);
    let mut unknown = limited_items();
    unknown[1] = Item::Limit { kind: "quota-exhausted".into(), text: "5-hour window 100% used".into() };
    for (items, hours, line) in [(limited_items(), -2, AHEAD), (unknown, -2, UNKNOWN), (limited_items(), 2, PAST)] {
        let rt = at_the_limit(items, hours, only());
        assert_eq!(kept(&rt), line);
        assert!(!drawn_key(&rt, "carry-on-button"));
        assert!(!drawn_key(&rt, "carry-on-choose-another"), "its list would be empty");
        assert!(inside(rt.elements().iter().find(|e| e.text.as_deref() == Some(line)).unwrap(), card_of(&rt.elements())));
    }
}

#[test]
fn connecting_an_agent_puts_the_button_where_the_line_was() {
    let mut rt = at_the_limit(limited_items(), -2, Some(vec![agent("claude", true), agent("codex", false)]));
    assert_eq!(kept(&rt), AHEAD);
    rt.update(|s, _| {
        s.settings_panel.agents = Some(vec![agent("claude", true), agent("codex", true)]);
        crate::refresh_carry_offer(s);
    });
    rt.frame(0.0);
    assert!(drawn_key(&rt, "carry-on-button") && drawn_key(&rt, "carry-on-choose-another"));
    assert_eq!(kept(&rt), "What it did is kept, and the next agent is told what was done and what is left.");
}

#[test]
fn the_line_waits_until_the_installed_agents_are_known() {
    let mut half = agent("codex", false);
    half.checking = true;
    for agents in [None, Some(vec![agent("claude", true), half])] {
        let rt = at_the_limit(limited_items(), -2, agents);
        assert!(kept(&rt).starts_with("What it did is kept, and the next agent"), "{}", kept(&rt));
    }
}

#[test]
fn an_agent_at_its_own_limit_can_still_be_chosen_by_hand() {
    let mut rt = at_the_limit(limited_items(), -2, Some(vec![agent("claude", true), agent("codex", true)]));
    rt.update(|s, _| {
        s.limited_runtimes.insert("codex".into(), "resets at 6pm".into());
        crate::refresh_carry_offer(s);
    });
    rt.frame(0.0);
    assert_eq!(kept(&rt), AHEAD);
    assert!(drawn_key(&rt, "carry-on-choose-another") && !drawn_key(&rt, "carry-on-button"));
}

#[test]
fn a_turn_that_finished_after_its_limit_says_nothing_about_trying_again() {
    let mut items = limited_items();
    items.truncate(2);
    items.push(Item::Assistant { item_id: "said".into(), text: "Done.".into(), r#final: true });
    let rt = at_the_limit(items, -2, Some(vec![agent("claude", true)]));
    assert!(words(&rt.elements()).iter().all(|w| !w.contains("What it did is kept") && !w.contains("ry again")), "{:?}", words(&rt.elements()));
}

/// OpenAI's own sentence ends in advice; the row under it gives better advice, and the two never stand together.
#[test]
fn the_advice_after_a_spent_plan_is_given_once() {
    let said = locust_core::provider_error::provider_error_sentence(r#"{"error":{"message":"No credits left","code":"insufficient_quota"},"status":429}"#, Some("codex"));
    assert!(said.ends_with(locust_core::provider_error::USAGE_LIMIT_ADVICE), "{said}");
    let items = || vec![
        Item::User("Do the looks pass".into()),
        Item::Note { level: "error".into(), text: said.clone() },
        Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "codex".into(), why: "plan".into() },
    ];
    let rt = at_the_limit(items(), -2, Some(vec![agent("codex", true)]));
    let w = words(&rt.elements());
    assert!(w.iter().any(|x| x == "OpenAI reported that its usage limit has been reached."), "{w:?}");
    assert_eq!(kept(&rt), format!("Codex CLI ran out of its plan. {UNKNOWN}"));
    assert_eq!(w.iter().filter(|x| x.contains("when usage is available")).count(), 1, "{w:?}");
    // With somebody to carry it on, the provider's sentence is whole.
    let rt = at_the_limit(items(), -2, Some(vec![agent("codex", true), agent("claude", true)]));
    assert!(words(&rt.elements()).iter().any(|x| *x == said));
}

/// Provider and process stops keep their words, whoever is there to carry on.
#[test]
fn a_stop_that_was_not_the_plan_keeps_its_own_words() {
    for why in ["provider", "process"] {
        let items = vec![
            Item::User("Do the looks pass".into()),
            Item::CarryOn { conversation_id: "mission_8f3a91c2d4".into(), from: "claude".into(), why: why.into() },
        ];
        let rt = at_the_limit(items, -2, Some(vec![agent("claude", true)]));
        let sentence = locust_core::carry_on::stopped_sentence("claude", why);
        assert!(words(&rt.elements()).iter().any(|w| *w == sentence));
        assert!(drawn_key(&rt, "carry-on-choose-another"));
    }
}

/// Codex, Antigravity and Muse give their limit in words of their own: the card lost which one it was, and when it ends.
#[test]
fn a_limit_said_without_percentages_still_says_which_and_when_it_resets() {
    let now = chrono::DateTime::parse_from_rfc3339("2026-11-25T12:00:00Z").unwrap().to_utc();
    let at = "2026-11-26T01:30:00.000Z";
    let when = locust_core::usage_words::usage_window_label(at, now);
    let said = |agent, words: &str| crate::failed_turn_cards::limit_sentence(agent, words, now);
    assert_eq!(said("Codex", &format!("5-hour limit reached, resets {at}")), format!("Codex reached its 5-hour limit \u{b7} resets {when}"));
    assert_eq!(said("Antigravity", &format!("Antigravity's quota is used up \u{b7} resets {at}")), format!("Antigravity reached its usage limit \u{b7} resets {when}"));
    assert_eq!(said("Codex", "You've hit your usage limit."), "Codex reached its usage limit");
}

//! The chat apps' production hook on approval cards (main/index.ts: showApproval's `link.cardRaised`, answerApproval's
//! and withdrawCard's `link.cardSettled`, and phoneAlerts' send handing `link.alert` the cards still waiting), driven
//! by the real approval channel (`approval::Channel`, the one `native::approvals_channel` holds) through
//! `watch_once`, the look the host's watch thread takes. The chat app is a stand-in transport: nothing reaches
//! Discord, Slack or Telegram. A card's answer reaches its turn's record the way the turn loop writes it
//! (`LedgerWriter::append_approval` of `Channel::take_recorded_for`, native.rs `flush_approvals`).
use super::*;
use crate::approval::Decision;
use crate::chat_apps::{ChatAppBot, ChatAppCode, ChatAppLink};
use crate::chat_link::{
    ChatApp, ChatBot, ChatCommand, ChatEvents, ChatIncoming, ChatPress, ChatSendExtra, ChatTransport, ChatWords,
    ParsedCommand, create_chat_link,
};
use crate::ledger_write::LedgerWriter;
use crate::own_models::SecretBox;
use crate::scout::scheduler::FakeScheduler;
use crate::store::Store;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

struct XorBox;
impl SecretBox for XorBox {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        Ok(format!("sealed:{}", text.bytes().map(|b| format!("{:02x}", b ^ 0x5a)).collect::<String>()))
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        let hex = sealed.strip_prefix("sealed:").ok_or("bad seal")?;
        let bytes: Result<Vec<u8>, _> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map(|b| b ^ 0x5a)).collect();
        String::from_utf8(bytes.map_err(|_| "bad hex")?).map_err(|_| "bad utf8".into())
    }
}

#[derive(Clone, Debug)]
struct Sent {
    text: String,
    extra: ChatSendExtra,
}

#[derive(Default)]
struct Wire {
    sent: Mutex<Vec<Sent>>,
    edited: Mutex<Vec<(String, String)>>,
    next: AtomicU64,
    journal: Option<PathBuf>,
}

impl Wire {
    fn record(&self, word: &str) {
        if let Some(path) = &self.journal {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
            writeln!(file, "{word}").unwrap();
        }
    }
}

impl ChatTransport for Wire {
    fn stop(&self) { self.record("stop"); }
    fn send(&self, _place: &str, text: &str, extra: &ChatSendExtra) -> Option<String> {
        if text.contains("needs your approval") { self.record("card"); }
        if text.contains("The synthetic answer.") { self.record("reply"); }
        if text.contains("Fixture waits for your OK") { self.record("routine-alert"); }
        self.sent.lock().unwrap().push(Sent { text: text.to_owned(), extra: extra.clone() });
        Some(format!("msg_{}", self.next.fetch_add(1, Ordering::SeqCst)))
    }
    fn edit(&self, _place: &str, message: &str, text: &str) {
        self.edited.lock().unwrap().push((message.to_owned(), text.to_owned()));
    }
    fn commands(&self, _list: &[ChatCommand]) -> Result<(), String> {
        Ok(())
    }
}

/// A stand-in chat app: plain markup, `/name text` commands, a pairing link with `start=<code>`.
struct StandIn {
    id: ChatAppId,
    words: ChatWords,
    wire: Arc<Wire>,
    codes: AtomicU64,
}

impl ChatApp for StandIn {
    fn id(&self) -> ChatAppId {
        self.id
    }
    fn file(&self) -> &'static str {
        "stand-in-chat.json"
    }
    fn escape(&self, text: &str) -> String {
        text.to_owned()
    }
    fn bold(&self, text: &str) -> String {
        format!("*{text}*")
    }
    fn italic(&self, text: &str) -> String {
        format!("_{text}_")
    }
    fn answer_parts(&self, name: &str, markdown: &str) -> Vec<String> {
        vec![format!("*{name}*\n\n{markdown}")]
    }
    fn whole(&self, text: &str, room: usize) -> String {
        crate::chat_apps::whole_within(text, room, |part| format!("`{part}`"), |more| format!("_+{more}_"))
    }
    fn card_max(&self) -> usize {
        4_000
    }
    fn parse(&self, text: &str, _bot: &ChatBot) -> Option<ParsedCommand> {
        let rest = text.trim().strip_prefix('/')?;
        let mut parts = rest.splitn(2, char::is_whitespace);
        Some(ParsedCommand { command: parts.next()?.to_lowercase(), rest: parts.next().unwrap_or("").trim().to_owned() })
    }
    fn code_in(&self, text: &str, bot: &ChatBot) -> Option<String> {
        self.parse(text, bot).filter(|p| p.command == "start" && !p.rest.is_empty()).map(|p| p.rest)
    }
    fn fresh_code(&self) -> Result<String, String> {
        Ok(format!("code_{}", self.codes.fetch_add(1, Ordering::SeqCst)))
    }
    fn pairing(&self, bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>) {
        (Some(ChatAppLink { url: format!("https://t.me/{}?start={code}", bot.username), until: until.to_owned() }), None)
    }
    fn shown(&self, bot: &ChatBot) -> ChatAppBot {
        ChatAppBot { username: bot.username.clone(), name: bot.name.clone(), invite: None, team: None, open: None }
    }
    fn shape(&self, given: &TokenInput) -> Result<String, String> {
        match given {
            TokenInput::Single(s) if s.starts_with("stand-in-") => Ok(s.clone()),
            _ => Err("not a stand-in token".into()),
        }
    }
    fn verify(&self, _secret: &str) -> Result<ChatBot, String> {
        if _secret == "stand-in-rejected" { return Err(format!("Provider refused {_secret}")); }
        Ok(ChatBot { id: "7".into(), username: "tides_bot".into(), name: "Tides".into(), extra: BTreeMap::new() })
    }
    fn keeps(&self, secret: &str) -> bool {
        secret.starts_with("stand-in-")
    }
    fn connect(&self, _secret: &str, _bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport> {
        self.wire.record("connect");
        events.connected();
        self.wire.clone()
    }
    fn words(&self) -> &ChatWords {
        &self.words
    }
}

fn words() -> ChatWords {
    ChatWords {
        address: |cmd, _| format!("/{cmd}"),
        own: |cmd| format!("/{cmd}"),
        who_line: |cmd, name, role| format!("/{cmd} {name}, {role}"),
        carry_on: "Reply to an answer to carry on that conversation.",
        reply_to_card_or_own: "Or reply to this message with an answer of your own.",
        reply_to_card_only: "Reply to this message with your answer.",
        wrong_code: "Wrong code.",
        help_more: None,
        no_token: "Paste a token first.",
        unreadable: "Token unreadable.",
    }
}

fn team() -> Vec<ChatTeammate> {
    vec![
        ChatTeammate { teammate_id: "mate_ada".into(), name: "Ada".into(), role: "Research & Briefs".into() },
        ChatTeammate { teammate_id: "mate_wren".into(), name: "Wren".into(), role: "Code & Migrations".into() },
    ]
}

struct Harness {
    root: PathBuf,
    store: Store,
    channel: Arc<Channel>,
    wire: Arc<Wire>,
    link: Arc<ChatLink>,
    hook: CardHook,
    live: Arc<Mutex<HashSet<String>>>,
    away: Arc<AtomicBool>,
    clock: Arc<FakeScheduler>,
    asking: Vec<JoinHandle<Result<bool, String>>>,
    writers: HashMap<String, LedgerWriter>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        for mission in self.live.lock().unwrap().iter() {
            self.channel.release(mission);
        }
        for asking in self.asking.drain(..) {
            let _ = asking.join();
        }
        self.link.dispose();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn harness(label: &str) -> Harness {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let root = std::env::temp_dir().join(format!("locust-chat-host-{label}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&root).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let channel = Channel::new();
    let wire = Arc::new(Wire::default());
    let live: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let turns = Arc::new(AtomicU64::new(1));
    let app = Arc::new(StandIn { id: ChatAppId::Telegram, words: words(), wire: wire.clone(), codes: AtomicU64::new(1) });
    let link = create_chat_link(
        app,
        ChatLinkOptions {
            directory: root.join("chat"),
            secrets: Arc::new(XorBox),
            refusal: Arc::new(|| None),
            computer: Arc::new(|| "DESK-PC".into()),
            team: Arc::new(team),
            start: {
                let (live, turns) = (live.clone(), turns.clone());
                Arc::new(move |_teammate, _text, _follow| {
                    let mission_id = format!("mission_{}", turns.fetch_add(1, Ordering::SeqCst));
                    live.lock().unwrap().insert(mission_id.clone());
                    ChatStart::Ok { mission_id }
                })
            },
            read: Arc::new(|_| None),
            live: {
                let live = live.clone();
                Arc::new(move |id| live.lock().unwrap().contains(id))
            },
            carried: Arc::new(|_| false),
            waiting: {
                let channel = channel.clone();
                Arc::new(move || channel.waiting().into_iter().map(|r| (r, None)).collect())
            },
            // The window's one path, as build_options' `decide` reaches it through native::decide_approval.
            decide: {
                let channel = channel.clone();
                Arc::new(move |answer| channel.decide(answer).is_ok())
            },
            changed: None,
            note: None,
            now: Some(Arc::new(|| chrono::Utc::now().timestamp_millis() as u64)),
            typing_ms: Some(60_000),
        },
    );
    let away = Arc::new(AtomicBool::new(true));
    let clock = FakeScheduler::new(1_790_000_000_000);
    let alerts = chat_alerts(
        vec![link.clone()],
        {
            let channel = channel.clone();
            Arc::new(move || channel.waiting())
        },
        {
            let away = away.clone();
            Arc::new(move || away.load(Ordering::SeqCst))
        },
        {
            let clock = clock.clone();
            Arc::new(move || clock.now_ms())
        },
        clock.clone(),
    );
    let hook = CardHook::new(vec![link.clone()], alerts);
    Harness { root, store, channel, wire, link, hook, live, away, clock, asking: Vec::new(), writers: HashMap::new() }
}

impl Harness {
    /// A token kept, a link made, and the person's chat paired by it.
    fn pair(&self) {
        let settings = self.link.set_token(TokenInput::Single("stand-in-token".into()));
        let url = settings.link.expect("a pairing link").url;
        let code = url.split("start=").nth(1).unwrap().to_owned();
        self.say(&format!("/start {code}"));
        assert!(self.sent().iter().any(|m| m.text.starts_with("Paired with Locust on *DESK-PC*.")), "{:?}", self.sent());
    }

    fn say(&self, text: &str) {
        static IDS: AtomicU64 = AtomicU64::new(1);
        let id = IDS.fetch_add(1, Ordering::SeqCst).to_string();
        self.link.handle_message(ChatIncoming {
            from: "person".into(),
            bot: false,
            place: "chat_1".into(),
            direct: true,
            id: id.clone(),
            text: Some(text.into()),
            sent_at: chrono::Utc::now().timestamp_millis() as u64,
            reply_to: None,
            answer_to: Some(id),
            name: Some("Sam".into()),
            username: Some("sam_here".into()),
            command: None,
            respond: None,
        });
    }

    /// A turn asks the person, as a runtime does through the channel, and waits for the answer on its own thread.
    fn ask(&mut self, mission: &str, teammate: &str, title: &str) -> String {
        self.ask_until(mission, teammate, title, Arc::new(AtomicBool::new(false)))
    }

    fn ask_until(&mut self, mission: &str, teammate: &str, title: &str, cancel: Arc<AtomicBool>) -> String {
        self.channel.register_teammate(mission, teammate);
        // A turn that asks is running.
        self.live.lock().unwrap().insert(mission.to_owned());
        let before: HashSet<String> = self.channel.waiting().into_iter().map(|r| r.approval_id).collect();
        let (channel, mission_owned, title_owned) = (self.channel.clone(), mission.to_owned(), title.to_owned());
        self.asking.push(std::thread::spawn(move || {
            channel.ask_browser(&mission_owned, &title_owned, "https://example.invalid/billing", &|| cancel.load(Ordering::SeqCst))
        }));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(card) = self.channel.waiting().into_iter().find(|r| r.mission_id == mission && !before.contains(&r.approval_id)) {
                return card.approval_id;
            }
            assert!(Instant::now() < until, "the card was never raised");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn look(&mut self) {
        let live = self.live.clone();
        let ledger_dir = self.store.ledger_dir().unwrap();
        watch_once(&mut self.hook, &self.channel, Some(&ledger_dir), &team, &move |id: &str| live.lock().unwrap().contains(id));
    }

    /// The turn loop writes the answers its channel recorded into the turn's record (native.rs `flush_approvals`).
    fn flush(&mut self, mission: &str) {
        let recorded = self.channel.take_recorded_for(mission);
        let store = &self.store;
        let writer = self
            .writers
            .entry(mission.to_owned())
            .or_insert_with(|| LedgerWriter::create(store, mission, "look", "gpt-5", "codex").unwrap());
        for one in recorded {
            writer.append_approval(&one.to_json()).unwrap();
        }
    }

    fn sent(&self) -> Vec<Sent> {
        self.wire.sent.lock().unwrap().clone()
    }

    fn cards_sent(&self) -> Vec<Sent> {
        self.sent().into_iter().filter(|m| m.text.contains("needs your approval")).collect()
    }

    fn edits(&self) -> Vec<(String, String)> {
        self.wire.edited.lock().unwrap().clone()
    }

    fn press(&self, message_id: &str, data: &str) -> Option<String> {
        let said = Arc::new(Mutex::new(None));
        let kept = said.clone();
        self.link.handle_press(ChatPress {
            from: "person".into(),
            place: "chat_1".into(),
            message: message_id.into(),
            data: data.into(),
            answer: Arc::new(move |t| *kept.lock().unwrap() = t.map(str::to_owned)),
        });
        said.lock().unwrap().clone()
    }
}

fn labels(card: &Sent) -> Vec<String> {
    card.extra.buttons.first().map(|row| row.iter().map(|b| b.label.clone()).collect()).unwrap_or_default()
}

// case: brings a card from its own turn with Allow once and Deny, and answers it by the window’s path
#[test]
fn a_card_raised_in_a_turn_started_in_the_chat_comes_to_the_chat_and_is_answered_through_the_channel() {
    let mut h = harness("own-turn");
    h.pair();
    h.say("/wren run the tests");
    assert!(h.live.lock().unwrap().contains("mission_1"), "the turn started");
    h.away.store(false, Ordering::SeqCst);
    let id = h.ask("mission_1", "mate_wren", "Open the billing page");
    // A card of a turn started in the window stays in the window.
    h.ask("mission_window", "mate_ada", "Open the window's page");
    h.look();
    let cards = h.cards_sent();
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(cards[0].text.starts_with("*Wren needs your approval*\nOpen the billing page"), "{}", cards[0].text);
    assert_eq!(labels(&cards[0]), ["Allow once", "Deny"]);

    // The person's press: Allow once, never Always, answered by the channel the runtime waits on.
    let message_id = format!("msg_{}", h.sent().len() - 1);
    let allow = cards[0].extra.buttons[0][0].data.clone();
    assert_eq!(h.press(&message_id, &allow).as_deref(), Some("Allowed once."));
    let asked = h.asking.remove(0).join().unwrap();
    assert_eq!(asked, Ok(true), "the runtime was told yes");
    assert!(!h.channel.waiting().iter().any(|r| r.approval_id == id));
    assert!(h.edits().last().unwrap().1.ends_with("*Allowed once.*"), "{:?}", h.edits());

    // The answer is in the turn's record; looking again says nothing more of a card answered here.
    h.flush("mission_1");
    h.look();
    h.look();
    assert_eq!(h.edits().len(), 1, "{:?}", h.edits());
    assert_eq!(h.cards_sent().len(), 1);
}

// case: tells the person here what needs them from any run, once they turn it on (0.837)
#[test]
fn a_card_from_any_run_comes_to_a_chat_whose_switch_is_on_and_goes_when_answered_in_the_window() {
    let mut h = harness("alerts");
    h.pair();
    // Off: a window turn's card is not told here.
    h.ask("mission_window", "mate_ada", "Open the first page");
    h.look();
    assert!(h.cards_sent().is_empty(), "{:?}", h.sent());

    assert_eq!(h.link.set_alerts(true).alerts, Some(true));
    let second = h.ask("mission_window", "mate_ada", "Open the second page");
    h.look();
    // Within two minutes of the first buzz, it joins the next one (phone-alerts.ts MERGE_MS).
    assert!(h.cards_sent().is_empty(), "{:?}", h.sent());
    h.clock.advance_ms(crate::phone_alerts::MERGE_MS as u64);
    let cards = h.cards_sent();
    assert_eq!(cards.len(), 1, "only the card the buzz carried: {cards:?}");
    assert!(cards[0].text.starts_with("*Ada needs your approval*\nOpen the second page"), "{}", cards[0].text);
    assert_eq!(labels(&cards[0]), ["Allow once", "Deny"]);

    // Answered in the window: the chat's card says so once its turn has recorded the answer, and loses its buttons.
    h.channel.decide(Answer::Decision { approval_id: second, decision: Decision::ApproveOnce, reason: None }).unwrap();
    h.look();
    assert!(h.edits().is_empty(), "no answer in the record yet: {:?}", h.edits());
    h.flush("mission_window");
    h.look();
    let edits = h.edits();
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert!(edits[0].1.ends_with("*Allowed in Locust.*"), "{}", edits[0].1);
    h.look();
    assert_eq!(h.edits().len(), 1, "settled once");
}

// case: stays quiet while Locust's window is in front: the window shows it
#[test]
fn no_chat_hears_of_a_card_while_the_window_is_in_front() {
    let mut h = harness("in-front");
    h.pair();
    h.link.set_alerts(true);
    h.away.store(false, Ordering::SeqCst);
    h.ask("mission_window", "mate_ada", "Open the billing page");
    h.look();
    h.clock.advance_ms(crate::phone_alerts::MERGE_MS as u64);
    assert!(h.cards_sent().is_empty(), "{:?}", h.sent());
    h.away.store(true, Ordering::SeqCst);
    h.ask("mission_window", "mate_ada", "Open the payroll page");
    h.look();
    let cards = h.cards_sent();
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(cards[0].text.contains("Open the payroll page"));
}

// case: says in the chat what became of a card answered in the window, or whose turn ended
#[test]
fn a_card_answered_in_the_window_says_so_and_one_whose_turn_ended_says_that() {
    let mut h = harness("settled");
    h.pair();
    h.say("/ada look");
    let first = h.ask("mission_1", "mate_ada", "Open the billing page");
    h.ask("mission_1", "mate_ada", "Edit README.md");
    h.look();
    assert_eq!(h.cards_sent().len(), 2, "{:?}", h.sent());
    let sent = h.sent();
    let message_for = |title: &str| {
        let index = sent.iter().position(|m| m.text.contains(title)).unwrap();
        format!("msg_{index}")
    };

    h.channel.decide(Answer::Decision { approval_id: first, decision: Decision::Deny, reason: None }).unwrap();
    h.flush("mission_1");
    h.look();
    let edits = h.edits();
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert!(edits[0].1.contains("Open the billing page") && edits[0].1.ends_with("*Denied in Locust.*"), "{}", edits[0].1);
    assert_eq!(edits[0].0, message_for("Open the billing page"));

    // The turn ends with the other card unanswered: the watch leaves it to the run-end step, however long that takes
    // to come, and the run-end step says so.
    h.channel.release("mission_1");
    h.live.lock().unwrap().remove("mission_1");
    for _ in 0..=GONE_AFTER_LOOKS {
        h.look();
    }
    assert_eq!(h.edits().len(), 1, "{:?}", h.edits());
    h.link.on_run_ended("mission_1");
    h.look();
    let edits = h.edits();
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(edits[1].1.contains("Edit README.md") && edits[1].1.ends_with("*The turn ended before this was answered.*"), "{}", edits[1].1);
    assert_eq!(edits[1].0, message_for("Edit README.md"));
    assert!(!edits.iter().any(|(_, t)| t.contains("No longer asked.")));
}

// follows: main/index.ts:2471-2476 withdrawCard (a card nothing waits on any more comes down in a chat app; no Electron test)
#[test]
fn a_card_taken_down_while_its_turn_goes_on_says_it_is_no_longer_asked() {
    let mut h = harness("withdrawn");
    h.pair();
    h.say("/wren run the tests");
    let cancel = Arc::new(AtomicBool::new(false));
    h.ask_until("mission_1", "mate_wren", "Open the billing page", cancel.clone());
    h.look();
    assert_eq!(h.cards_sent().len(), 1);
    cancel.store(true, Ordering::SeqCst);
    assert!(h.asking.remove(0).join().unwrap().is_err(), "the asking side stopped waiting");
    for _ in 1..GONE_AFTER_LOOKS {
        h.look();
    }
    assert!(h.edits().is_empty(), "its record is waited for first: {:?}", h.edits());
    h.look();
    let edits = h.edits();
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert!(edits[0].1.ends_with("*No longer asked.*"), "{}", edits[0].1);
}

// follows: main/index.ts:3114 ("A card answered since it was raised is not told at all"; no Electron test)
#[test]
fn a_card_answered_before_its_buzz_is_sent_is_not_told() {
    let mut h = harness("answered-first");
    h.pair();
    h.link.set_alerts(true);
    h.ask("mission_window", "mate_ada", "Open the first page");
    h.look();
    assert_eq!(h.cards_sent().len(), 1, "the first buzz goes at once");
    let second = h.ask("mission_window", "mate_ada", "Open the second page");
    h.look();
    h.channel.decide(Answer::Decision { approval_id: second, decision: Decision::Deny, reason: None }).unwrap();
    h.clock.advance_ms(crate::phone_alerts::MERGE_MS as u64);
    assert_eq!(h.cards_sent().len(), 1, "{:?}", h.sent());
}

#[test]
fn a_record_names_how_a_card_was_answered_and_nothing_for_another_card() {
    let mut h = harness("record");
    let id = h.ask("mission_9", "mate_ada", "Open the billing page");
    h.channel.decide(Answer::Decision { approval_id: id.clone(), decision: Decision::ApproveOnce, reason: None }).unwrap();
    h.flush("mission_9");
    let path = h.store.ledger_dir().unwrap().join("mission_9.jsonl");
    assert_eq!(answer_in_record(&path, &id), Some(SettledHow::Allowed));
    // An Always is said as allowed (answerApproval tells the links 'allowed' for approve-always).
    let always = serde_json::json!({"approvalId": "appr_always", "kind": "command", "asked": "npm test", "answer": "allowed-always", "by": "card", "askedAt": "2026-11-27T00:00:00Z", "occurredAt": "2026-11-27T00:00:01Z"});
    h.writers.get_mut("mission_9").unwrap().append_approval(&always).unwrap();
    assert_eq!(answer_in_record(&path, "appr_always"), Some(SettledHow::Allowed));
    assert_eq!(answer_in_record(&path, "appr_other"), None);
    assert_eq!(answer_in_record(&h.root.join("missing.jsonl"), &id), None);
}

// Two actual processes and the private engine socket. Only the transport, model admission
// and final ledger reply are faked; the link, persisted pairing and host entry are real.
const OWNER_STAGE: &str = "LOCUST_TEST_CHAT_OWNER_STAGE";
const OWNER_ROOT: &str = "LOCUST_TEST_CHAT_OWNER_ROOT";
#[cfg(unix)]
const OWNER_TEST: &str = "chat_host::tests::the_window_and_engine_own_one_chat_link";

fn process_link(root: &Path, journal: bool, app: &str) -> Arc<ChatLink> {
    let wire = Arc::new(Wire { journal: journal.then(|| root.join("counts")), ..Default::default() });
    create_chat_link(
        Arc::new(StandIn { id: ChatAppId::Telegram, words: words(), wire: wire.clone(), codes: AtomicU64::new(1) }),
        ChatLinkOptions {
            directory: root.join(app),
            secrets: Arc::new(XorBox),
            refusal: Arc::new(|| None),
            computer: Arc::new(|| "test computer".into()),
            team: Arc::new(team),
            start: Arc::new(move |_, _, _| {
                wire.record("start");
                ChatStart::Ok { mission_id: "m_owner".into() }
            }),
            read: Arc::new(|id| Some(ChatMission {
                mission_id: id.into(), phase: "completed".into(),
                events: vec![serde_json::json!({"type":"message.delta", "payload":{"itemId":"answer","operation":"replace","text":"The synthetic answer.","final":true}})],
                started_by_kind: None, continues_from_mission_id: None, host_failure_message: None,
            })),
            live: Arc::new(|_| false), carried: Arc::new(|_| false),
            waiting: Arc::new(Vec::new), decide: Arc::new(|_| false), changed: None,
            note: None, now: None, typing_ms: None,
        },
    )
}

pub(super) fn process_test_host() -> Option<Arc<ChatHost>> {
    let root = PathBuf::from(std::env::var_os(OWNER_ROOT)?);
    let h = Arc::new(ChatHost {
        discord: process_link(&root, true, "discord"),
        slack: process_link(&root, true, "slack"),
        telegram: process_link(&root, true, "telegram"),
        stop_watch: WatchStop::new(), alerts:Mutex::new(None), alert_inputs:Arc::new(crate::phone_alert_owner::AlertInputs::new(root.clone())), watcher: Mutex::new(None), _lease: None,
    });
    h.discord.load();
    h.slack.load();
    h.telegram.load();
    // Actual owner rules with the same fake links, but no approval watch
    // thread for this deterministic owner fixture.
    let links=vec![h.discord.clone(),h.slack.clone(),h.telegram.clone()];
    let alerts=chat_alerts_owned(links,Arc::new(native::waiting_approvals),
        Arc::new(||WINDOW_AWAY.load(Ordering::SeqCst)),Arc::new(||chrono::Utc::now().timestamp_millis()),
        crate::scout::scheduler::RealScheduler::new(),h.alert_inputs.clone());
    *crate::invariants::lock(&h.alerts)=Some(alerts);
    Some(h)
}

#[test]
fn job258_each_chat_apps_chosen_teammate_is_the_one_the_host_sends_to() {
    let root = guard_temp_dir("route-each");
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let people: Vec<_> = [("mate_ada", "Ada"), ("mate_wren", "Wren"), ("mate_cedar", "Cedar")].into_iter().map(|(id,name)| {
        serde_json::json!({"teammateId":id,"name":name,"role":"Custom","hue":"blue","createdAt":"2026-11-01T00:00:00Z",
            "folder":root.to_string_lossy(),"route":{"runtime":"codex","model":"fixture","mode":"ask"}})
    }).collect();
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion":1,"teammates":people})).unwrap();
    let sends = Arc::new(Mutex::new(Vec::new()));
    let link = |app: ChatAppId| {
        let wire = Arc::new(Wire::default());
        let team_store = store.clone();
        let send_store = store.clone();
        let captured = sends.clone();
        create_chat_link(Arc::new(StandIn { id: app, words: words(), wire, codes: AtomicU64::new(1) }), ChatLinkOptions {
            directory: root.join(app.as_str()), secrets: Arc::new(XorBox), refusal: Arc::new(|| None),
            computer: Arc::new(|| "DESK-PC".into()),
            team: Arc::new(move || read_team_in(&team_store)),
            start: Arc::new(move |id,text,follow| start_turn_in(&send_store,id,text,follow,|send| {
                let mission = format!("mission_{}", app.as_str());
                captured.lock().unwrap().push((app,send.teammate.id,send.prompt,send.conversation));
                Ok(crate::engine::Started { conversation_id:mission.clone(), mode:"ask".into(), turn:Some(mission) })
            })),
            read: Arc::new(|_| None), live: Arc::new(|_| false), carried: Arc::new(|_| false),
            waiting: Arc::new(Vec::new), decide: Arc::new(|_| false), changed: None, note: None,
            now: None, typing_ms: None,
        })
    };
    let host = ChatHost {
        discord:link(ChatAppId::Discord), slack:link(ChatAppId::Slack), telegram:link(ChatAppId::Telegram),
        stop_watch:WatchStop::new(), alerts:Mutex::new(None),
        alert_inputs:Arc::new(crate::phone_alert_owner::AlertInputs::new(root.clone())), watcher:Mutex::new(None), _lease:None,
    };

    for (app, pick) in [(ChatAppId::Discord,"/ada"),(ChatAppId::Slack,"/wren"),(ChatAppId::Telegram,"/cedar")] {
        let l = host.for_app(app);
        let settings = l.set_token(TokenInput::Single("stand-in-token".into())); // public-guard: allow
        let code = settings.link.expect("made-up local pairing").url.split("start=").nth(1).unwrap().to_owned();
        owner_incoming(l, "pair", &format!("/start {code}"));
        owner_incoming(l, "pick", pick);
    }
    assert!(sends.lock().unwrap().is_empty(), "picking a teammate sends no turn");
    for app in crate::chat_apps::CHAT_APPS {
        owner_incoming(host.for_app(app), "message", "A synthetic question");
    }
    assert_eq!(*sends.lock().unwrap(),[
        (ChatAppId::Discord,"mate_ada".into(),"A synthetic question".into(),None),
        (ChatAppId::Slack,"mate_wren".into(),"A synthetic question".into(),None),
        (ChatAppId::Telegram,"mate_cedar".into(),"A synthetic question".into(),None),
    ]);
    host.dispose();
    let _ = std::fs::remove_dir_all(root);
}

fn owner_incoming(link: &Arc<ChatLink>, id: &str, text: &str) {
    link.handle_message(ChatIncoming {
        from: "person".into(), bot: false, place: "chat_1".into(), direct: true,
        id: id.into(), text: Some(text.into()), sent_at: chrono::Utc::now().timestamp_millis() as u64,
        reply_to: None, answer_to: Some(id.into()), name: Some("Test".into()), username: None,
        command: None, respond: None,
    });
}

fn owner_work(h: &ChatHost) {
    owner_incoming(&h.telegram, "same-update", "/ada hello");
    let card = Request {
        approval_id: "a_owner".into(), mission_id: "m_owner".into(),
        runtime: "codex".into(), kind: Kind::Command, summary: "Check".into(),
        detail: "echo synthetic".into(), cwd: None, requested_at: "2026-01-01T00:00:00Z".into(),
        always_covers: None, always_key: None, data_sent_says: None, reversible_says: None,
        patch: None, claude_input: None, skippable: false, answer_in: None, questions: Vec::new(),
    };
    h.telegram.card_raised(&card, Some("Ada"));
    h.telegram.card_raised(&card, Some("Ada"));
    on_run_ended("m_owner");
    on_run_ended("m_owner");
}

fn await_word(read: &std::sync::mpsc::Receiver<String>, word: &str) -> String {
    loop {
        let line = read.recv_timeout(Duration::from_secs(30)).expect("child did not report its boundary");
        if line.starts_with(word) { return line; }
    }
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn the_window_and_engine_own_one_chat_link() {
    owner_processes(OWNER_TEST, false);
}

#[test]
fn the_window_and_engine_own_one_chat_link_over_loopback() {
    owner_processes("chat_host::tests::the_window_and_engine_own_one_chat_link_over_loopback", true);
}

#[test]
fn chat_settings_actions_and_away_use_the_engine_owner() {
    owner_processes("chat_host::tests::chat_settings_actions_and_away_use_the_engine_owner", true);
}

fn owner_processes(test_name: &str, tcp: bool) {
    let actions = test_name.ends_with("chat_settings_actions_and_away_use_the_engine_owner");
    struct RemoveOnDrop(PathBuf);
    impl Drop for RemoveOnDrop {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    struct KillOnDrop(std::process::Child);
    impl Drop for KillOnDrop {
        fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
    }
    use crate::engine_api::{self, EngineApi};
    use crate::engine_process::{Client, Server, SOCKET};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let stage = std::env::var(OWNER_STAGE).unwrap_or_default();
    if stage == "restart" {
        engine_api::InProcess.chat_startup();
        let h = host().unwrap();
        assert!(h.telegram.settings().chat.is_some(), "the next owner reads the same pairing");
        // The window may still show an older Settings row, so the owner asks the organization's policy itself.
        let off = serde_json::json!({"version": 1, "chatApps": false}).as_object().unwrap().clone();
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
            path: "/admin/policy.json".into(), present: true, policy: off, error: None,
        }));
        let refused = local_request(ChatAppId::Telegram, ChatChange::Remove).unwrap();
        crate::org_policy::use_policy_on_this_thread(None);
        assert!(refused.message.as_deref().unwrap_or_default().contains("Teammates in chat apps are off."), "{:?}", refused.message);
        assert!(refused.chat.is_some() && h.telegram.settings().chat.is_some(), "a refused change changes nothing");
        engine_api::InProcess.chat_shutdown();
        return;
    }
    if stage == "engine" {
        let root = PathBuf::from(std::env::var_os(OWNER_ROOT).unwrap());
        let _server = if tcp {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().map_while(Result::ok) {
                    let mut line = String::new();
                    BufReader::new(&mut stream).read_line(&mut line).unwrap();
                    if let Ok(request) = serde_json::from_str(&line) {
                        let reply = crate::engine_process::answer_chat_loopback(&request);
                        if actions {
                            assert!(!reply.to_string().contains("stand-in-token"), "the private reply contains only public settings");
                        }
                        writeln!(stream, "{reply}").unwrap();
                    }
                }
            });
            engine_api::InProcess.chat_startup();
            println!("OWNER_READY {address}");
            None
        } else {
            let server = Server::start(&root.join("native")).expect("engine can listen");
            assert!(server.socket().exists());
            // Before the first request: the owner starts at engine launch.
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            while !std::fs::read_to_string(root.join("counts")).unwrap_or_default().lines().any(|line| line == "connect") {
                assert!(std::time::Instant::now() < deadline, "owner never connected at startup");
                std::thread::yield_now();
            }
            println!("OWNER_READY");
            Some(server)
        };
        std::io::stdout().flush().unwrap();
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).unwrap();
        let h = host().unwrap();
        if actions {
            assert!(!WINDOW_AWAY.load(Ordering::SeqCst), "existing reads carried the window's focused state");
            let code = line.trim().strip_prefix("pair ").unwrap();
            owner_incoming(&h.telegram, "pair-action", &format!("/start {code}"));
            assert!(h.telegram.settings().chat.is_some());
        } else {
            assert_eq!(line.trim(), "prepare");
        }
        println!("OWNER_PREPARED");
        std::io::stdout().flush().unwrap();
        line.clear();
        std::io::stdin().lock().read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "work");
        if actions {
            assert!(h.telegram.settings().bot.is_none(), "window unlinked the owner");
            assert!(h.telegram.settings().chat.is_none());
        } else {
            owner_work(&h);
        }
        engine_api::InProcess.chat_shutdown();
        if !actions { owner_incoming(&h.telegram, "after-close", "/ada late"); }
        println!("OWNER_DONE");
        std::io::stdout().flush().unwrap();
        return;
    }
    if stage == "window" {
        let root = PathBuf::from(std::env::var_os(OWNER_ROOT).unwrap());
        let mut child = KillOnDrop(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test_name, "--nocapture"])
            .env(OWNER_STAGE, "engine").stdin(Stdio::piped()).stdout(Stdio::piped())
            .spawn().unwrap());
        let out = child.0.stdout.take().unwrap();
        let (say, hear) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = say.send(line);
            }
        });
        let ready = await_word(&hear, "OWNER_READY");
        let client = Arc::new(if tcp {
            Client::chat_loopback(ready.split_whitespace().nth(1).unwrap().parse().unwrap())
        } else { Client::new(root.join("native").join(SOCKET)) });
        assert!(client.answers());
        engine_api::install(client.clone()).unwrap();
        start_local();
        assert!(HOST.get().is_none(), "a window with a shared engine never opens a chat link of its own");
        if actions {
            let app = ChatAppId::Telegram;
            assert!(request(app, ChatChange::Read).unwrap().bot.is_none());
            let linked = request(app, ChatChange::Token(TokenInput::Single("stand-in-token".into()))).unwrap();
            let old_link = linked.link.unwrap();
            assert!(linked.bot.is_some());
            let fresh = request(app, ChatChange::Pair).unwrap().link.unwrap();
            assert_ne!(old_link.url, fresh.url, "Pair produces a new code at the owner");
            window_away(false);
            let _ = client.running();
            let code = fresh.url.split("start=").nth(1).unwrap();
            writeln!(child.0.stdin.as_mut().unwrap(), "pair {code}").unwrap();
            await_word(&hear, "OWNER_PREPARED");
            assert!(request(app, ChatChange::Read).unwrap().chat.is_some());
            assert_eq!(request(app, ChatChange::Alerts(true)).unwrap().alerts, Some(true));
            // Electron chat-link.ts:379,949 omits the alerts field when off; it is not a false flag.
            assert_eq!(request(app, ChatChange::Alerts(false)).unwrap().alerts, None);
            assert_eq!(request(app, ChatChange::Read).unwrap().alerts, None);
            assert_eq!(request(app, ChatChange::Alerts(true)).unwrap().alerts, Some(true));
            let off = request(app, ChatChange::Remove).unwrap();
            assert!(off.bot.is_none() && off.chat.is_none());
            assert!(request(app, ChatChange::Read).unwrap().bot.is_none());
            assert!(HOST.get().is_none(), "the window owns no transports");
            writeln!(child.0.stdin.as_mut().unwrap(), "work").unwrap();
            await_word(&hear, "OWNER_DONE");
            assert!(child.0.wait().unwrap().success());
            reader.join().unwrap();
            let counts = std::fs::read_to_string(root.join("counts")).unwrap();
            assert_eq!(counts.lines().collect::<Vec<_>>(), ["connect", "stop"]);
            return;
        }
        let shown = settings(ChatAppId::Telegram);
        assert!(shown.chat.is_some(), "opening Settings reads the kept pairing");
        let _ = client.running();
        assert_ne!(client.chat_changes(), 0, "the owner, not opening Settings, supplies a revision");
        let refused = request(ChatAppId::Telegram, ChatChange::Token(TokenInput::Single("stand-in-rejected".into()))).unwrap();
        assert!(refused.message.as_deref().unwrap().contains("Provider refused"));
        assert!(!refused.message.unwrap().contains("stand-in-rejected"));
        assert!(refused.chat.is_some(), "a refused credential did not remove pairing");
        writeln!(child.0.stdin.as_mut().unwrap(), "prepare").unwrap();
        await_word(&hear, "OWNER_PREPARED");
        let owned = HOST.get().and_then(|h| h.lock().unwrap().clone());
        // Simulate the same inbound provider update reaching whichever process
        // opened a transport. A window with no owner never has an update to deliver.
        if let Some(owned) = owned { owner_work(&owned); }
        writeln!(child.0.stdin.as_mut().unwrap(), "work").unwrap();
        await_word(&hear, "OWNER_DONE");
        assert!(child.0.wait().unwrap().success());
        reader.join().unwrap();
        let counts = std::fs::read_to_string(root.join("counts")).unwrap();
        for word in ["connect", "start", "card", "reply", "stop"] {
            assert_eq!(counts.lines().filter(|l| *l == word).count(), 1, "one {word} from the one owner; {counts}");
        }
        return;
    }

    // Seed one fake paired bot without recording transport use; no actual provider or token.
    // Keep the real Unix socket below Darwin's 104-byte sun_path limit.
    let root = std::env::temp_dir().join(format!("ch-{:x}-{}", std::process::id(), if actions { "a" } else if tcp { "t" } else { "u" }));
    std::fs::create_dir(&root).unwrap();
    let _cleanup = RemoveOnDrop(root.clone());
    if !actions {
        let seed = process_link(&root, false, "telegram");
        let ready = seed.set_token(TokenInput::Single("stand-in-token".into()));
        let link = ready.link.unwrap().url;
        owner_incoming(&seed, "seed", &format!("/start {}", link.split("start=").nth(1).unwrap()));
        assert!(seed.settings().chat.is_some());
        seed.dispose();
    }
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env(OWNER_STAGE, "window").env(OWNER_ROOT, &root).output().unwrap();
    assert!(child.status.success(), "child status {}\n{}\n{}", child.status,
        String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
    if actions { return; }
    let restart = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env(OWNER_STAGE, "restart").env(OWNER_ROOT, &root).output().unwrap();
    assert!(restart.status.success(), "restart status {}\n{}\n{}", restart.status,
        String::from_utf8_lossy(&restart.stdout), String::from_utf8_lossy(&restart.stderr));
    let counts = std::fs::read_to_string(root.join("counts")).unwrap();
    assert_eq!(counts.lines().filter(|l| matches!(*l, "connect" | "stop")).collect::<Vec<_>>(),
        ["connect", "stop", "connect", "stop"]);
    for word in ["start", "card", "reply"] {
        assert_eq!(counts.lines().filter(|l| *l == word).count(), 1);
    }
}

#[test]
fn a_second_locust_cannot_own_the_same_folders_chat_apps() {
    struct RemoveOnDrop(PathBuf);
    impl Drop for RemoveOnDrop {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let root = RemoveOnDrop(std::env::temp_dir().join(format!("chat-lease-{:x}", std::process::id())));
    let first = owner_lease(&root.0).expect("the first owner makes the folder and holds it");
    assert!(owner_lease(&root.0).is_none(), "two owners would answer every chat message twice");
    // As a program being started holds it for a moment.
    let _copy = first.try_clone().unwrap();
    drop(first);
    assert!(owner_lease(&root.0).is_some(), "the next owner can take over once the first has gone");
}

// Electron main/index.ts:11512–11559: a quit closes the chat apps too. In a process of its own: closing is for good.
#[test]
fn the_engines_own_quit_closes_its_chat_apps() {
    if std::env::var_os(OWNER_ROOT).is_some() {
        assert!(host().is_some(), "this process owns the chat apps");
        crate::native::shutdown_in_background();
        crate::native::shutdown_receipt().unwrap();
        assert!(host().is_none(), "nothing opens them again once the quit has answered");
        assert!(local_request(ChatAppId::Telegram, ChatChange::Read).is_err());
        return;
    }
    let root = std::env::temp_dir().join(format!("chat-quit-{:x}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "chat_host::tests::the_engines_own_quit_closes_its_chat_apps", "--nocapture"])
        .env(OWNER_ROOT, &root).output().unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert!(child.status.success(), "{}\n{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
}

#[test]
fn no_chat_owner_reports_no_change_to_the_window() {
    // Ordinary core tests never install a host. Just asking about a revision
    // must not invent an epoch and invalidate a window's unchanged settings.
    assert_eq!(local_changes(), 0);
    assert!(OWNER_EPOCH.get().is_none());
}

#[test]
fn chat_cards_watcher_keeps_running_after_a_panicking_look() {
    let mut h = harness("panic-watch");
    h.pair();
    h.say("/wren run the tests");
    h.away.store(false, Ordering::SeqCst);

    let alerts = chat_alerts(
        vec![h.link.clone()],
        {
            let channel = h.channel.clone();
            Arc::new(move || channel.waiting())
        },
        {
            let away = h.away.clone();
            Arc::new(move || away.load(Ordering::SeqCst))
        },
        {
            let clock = h.clock.clone();
            Arc::new(move || clock.now_ms())
        },
        h.clock.clone(),
    );
    let hook = CardHook::new(vec![h.link.clone()], alerts);
    let stop = WatchStop::new();
    let panicked = Arc::new(AtomicBool::new(false));

    let stop_bg = stop.clone();
    let panicked_bg = panicked.clone();
    let channel_bg = h.channel.clone();
    let live_bg = h.live.clone();
    let ledger_dir = h.store.ledger_dir().unwrap();
    let watcher = std::thread::spawn(move || {
        let team_once = move || {
            if !panicked_bg.swap(true, Ordering::SeqCst) {
                panic!("boom while reading team");
            }
            team()
        };
        let live_fn = move |id: &str| live_bg.lock().unwrap().contains(id);
        let channel_fn = move || channel_bg.clone();
        watch_loop(
            hook,
            &channel_fn,
            Some(&ledger_dir),
            &team_once,
            &live_fn,
            &stop_bg,
            Duration::from_millis(15),
        );
    });

    h.ask("mission_1", "mate_wren", "First card panics");
    let deadline = Instant::now() + Duration::from_millis(800);
    while !panicked.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(panicked.load(Ordering::SeqCst), "the first look should have triggered the panic");

    h.ask("mission_1", "mate_wren", "Second card still arrives");
    let deadline = Instant::now() + Duration::from_millis(800);
    while h.cards_sent().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }

    stop.stop();
    watcher.join().unwrap();

    let cards = h.cards_sent();
    assert_eq!(cards.len(), 1, "only the second card should be delivered: {cards:?}");
    assert!(
        cards[0].text.contains("Second card still arrives"),
        "expected second card after panic, got: {}",
        cards[0].text
    );
}

#[derive(Default)]
struct GuardWire {
    sent: Mutex<Vec<Sent>>,
    edited: Mutex<Vec<(String, String)>>,
    next: AtomicU64,
    panic_send_once: AtomicBool,
    panic_edit_once: AtomicBool,
}

impl ChatTransport for GuardWire {
    fn stop(&self) {}
    fn send(&self, _place: &str, text: &str, extra: &ChatSendExtra) -> Option<String> {
        if self.panic_send_once.swap(false, Ordering::SeqCst) {
            panic!("boom sending to chat");
        }
        self.sent.lock().unwrap().push(Sent { text: text.to_owned(), extra: extra.clone() });
        Some(format!("gmsg_{}", self.next.fetch_add(1, Ordering::SeqCst)))
    }
    fn edit(&self, _place: &str, message: &str, text: &str) {
        if self.panic_edit_once.swap(false, Ordering::SeqCst) {
            panic!("boom editing chat card");
        }
        self.edited.lock().unwrap().push((message.to_owned(), text.to_owned()));
    }
    fn commands(&self, _list: &[ChatCommand]) -> Result<(), String> {
        Ok(())
    }
}

struct GuardApp {
    words: ChatWords,
    wire: Arc<GuardWire>,
    codes: AtomicU64,
}

impl ChatApp for GuardApp {
    fn id(&self) -> ChatAppId { ChatAppId::Telegram }
    fn file(&self) -> &'static str { "guard-chat.json" }
    fn escape(&self, text: &str) -> String { text.to_owned() }
    fn bold(&self, text: &str) -> String { format!("*{text}*") }
    fn italic(&self, text: &str) -> String { format!("_{text}_") }
    fn answer_parts(&self, name: &str, markdown: &str) -> Vec<String> { vec![format!("*{name}*\n\n{markdown}")] }
    fn whole(&self, text: &str, room: usize) -> String {
        crate::chat_apps::whole_within(text, room, |part| format!("`{part}`"), |more| format!("_+{more}_"))
    }
    fn card_max(&self) -> usize { 4_000 }
    fn parse(&self, text: &str, _bot: &ChatBot) -> Option<ParsedCommand> {
        let rest = text.trim().strip_prefix('/')?;
        let mut parts = rest.splitn(2, char::is_whitespace);
        Some(ParsedCommand { command: parts.next()?.to_lowercase(), rest: parts.next().unwrap_or("").trim().to_owned() })
    }
    fn code_in(&self, text: &str, bot: &ChatBot) -> Option<String> {
        self.parse(text, bot).filter(|p| p.command == "start" && !p.rest.is_empty()).map(|p| p.rest)
    }
    fn fresh_code(&self) -> Result<String, String> { Ok(format!("gcode_{}", self.codes.fetch_add(1, Ordering::SeqCst))) }
    fn pairing(&self, bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>) {
        (Some(ChatAppLink { url: format!("https://t.me/{}?start={code}", bot.username), until: until.to_owned() }), None)
    }
    fn shown(&self, bot: &ChatBot) -> ChatAppBot {
        ChatAppBot { username: bot.username.clone(), name: bot.name.clone(), invite: None, team: None, open: None }
    }
    fn shape(&self, given: &TokenInput) -> Result<String, String> {
        match given {
            TokenInput::Single(s) if s.starts_with("stand-in-") => Ok(s.clone()),
            _ => Err("not a stand-in token".into()),
        }
    }
    fn verify(&self, _secret: &str) -> Result<ChatBot, String> {
        Ok(ChatBot { id: "7".into(), username: "tides_bot".into(), name: "Tides".into(), extra: BTreeMap::new() })
    }
    fn keeps(&self, secret: &str) -> bool { secret.starts_with("stand-in-") }
    fn connect(&self, _secret: &str, _bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport> {
        events.connected();
        self.wire.clone()
    }
    fn words(&self) -> &ChatWords { &self.words }
}

fn guard_temp_dir(label: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let p = std::env::temp_dir().join(format!(
        "locust-chat-host-guard-{label}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn guard_say(link: &Arc<ChatLink>, text: &str) {
    static IDS: AtomicU64 = AtomicU64::new(1);
    let id = IDS.fetch_add(1, Ordering::SeqCst).to_string();
    link.handle_message(ChatIncoming {
        from: "person".into(),
        bot: false,
        place: "chat_1".into(),
        direct: true,
        id: id.clone(),
        text: Some(text.into()),
        sent_at: chrono::Utc::now().timestamp_millis() as u64,
        reply_to: None,
        answer_to: Some(id),
        name: Some("Sam".into()),
        username: Some("sam_here".into()),
        command: None,
        respond: None,
    });
}

fn paired_guard_link(dir: PathBuf, mission_id: &'static str) -> (Arc<ChatLink>, Arc<GuardWire>) {
    let wire = Arc::new(GuardWire::default());
    let app = Arc::new(GuardApp { words: words(), wire: wire.clone(), codes: AtomicU64::new(1) });
    let link = create_chat_link(
        app,
        ChatLinkOptions {
            directory: dir,
            secrets: Arc::new(XorBox),
            refusal: Arc::new(|| None),
            computer: Arc::new(|| "DESK-PC".into()),
            team: Arc::new(team),
            start: Arc::new(move |_, _, _| ChatStart::Ok { mission_id: mission_id.into() }),
            read: Arc::new(|_| None),
            live: Arc::new(move |id| id == mission_id),
            carried: Arc::new(|_| false),
            waiting: Arc::new(Vec::new),
            decide: Arc::new(|_| false),
            changed: None,
            note: None,
            now: Some(Arc::new(|| chrono::Utc::now().timestamp_millis() as u64)),
            typing_ms: Some(60_000),
        },
    );
    let settings = link.set_token(TokenInput::Single("stand-in-token".into()));
    let code = settings.link.expect("pairing link").url.split("start=").nth(1).unwrap().to_owned();
    guard_say(&link, &format!("/start {code}"));
    (link, wire)
}

fn sample_card(approval_id: &str, mission_id: &str, summary: &str, requested_at: &str) -> Request {
    Request {
        approval_id: approval_id.into(),
        mission_id: mission_id.into(),
        runtime: "claude".into(),
        kind: Kind::Command,
        summary: summary.into(),
        detail: "Detail".into(),
        cwd: None,
        requested_at: requested_at.into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        claude_input: None,
        skippable: false,
        answer_in: None,
        questions: Vec::new(),
    }
}

#[test]
fn card_raised_continues_to_other_links_and_next_card_after_a_panicking_link() {
    let root = guard_temp_dir("raised");
    let (link_a, wire_a) = paired_guard_link(root.join("a"), "mission_1");
    let (link_b, wire_b) = paired_guard_link(root.join("b"), "mission_1");
    guard_say(&link_a, "/wren start work");
    guard_say(&link_b, "/wren start work");

    let clock = FakeScheduler::new(1_790_000_000_000);
    let alerts = chat_alerts(
        vec![link_a.clone(), link_b.clone()],
        Arc::new(Vec::new),
        Arc::new(|| false),
        {
            let c = clock.clone();
            Arc::new(move || c.now_ms())
        },
        clock,
    );
    let mut hook = CardHook::new(vec![link_a.clone(), link_b.clone()], alerts);

    wire_a.panic_send_once.store(true, Ordering::SeqCst);
    let card1 = sample_card("ap_1", "mission_1", "First approval", "2026-01-01T00:00:01Z");
    let card2 = sample_card("ap_2", "mission_1", "Second approval", "2026-01-01T00:00:02Z");
    hook.tick(vec![card1.clone()], &|_| Some("Wren".into()), &|_| None, &|_| true);

    assert!(
        wire_b.sent.lock().unwrap().iter().any(|m| m.text.contains("First approval")),
        "second link should still receive card after first link panics"
    );

    hook.tick(vec![card1, card2], &|_| Some("Wren".into()), &|_| None, &|_| true);
    assert!(
        wire_a.sent.lock().unwrap().iter().any(|m| m.text.contains("Second approval")),
        "first link should receive the next card after recovering from a panic"
    );

    link_a.dispose();
    link_b.dispose();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn card_hook_keeps_raising_next_card_when_phone_alerts_approval_panics() {
    let root = guard_temp_dir("alerts-approval");
    let (link, wire) = paired_guard_link(root.join("a"), "mission_1");
    guard_say(&link, "/wren start work");
    link.set_alerts(true);

    let clock = FakeScheduler::new(1_790_000_000_000);
    let panic_away = Arc::new(AtomicBool::new(true));
    let card1 = sample_card("ap_1", "mission_1", "First card", "2026-01-01T00:00:01Z");
    let card2 = sample_card("ap_2", "mission_1", "Second card", "2026-01-01T00:00:02Z");
    let waiting_cards = Arc::new(Mutex::new(vec![card1.clone(), card2.clone()]));
    let alerts = chat_alerts(
        vec![link.clone()],
        {
            let w = waiting_cards.clone();
            Arc::new(move || w.lock().unwrap().clone())
        },
        {
            let p = panic_away.clone();
            Arc::new(move || {
                if p.swap(false, Ordering::SeqCst) {
                    panic!("boom checking window away");
                }
                true
            })
        },
        {
            let c = clock.clone();
            Arc::new(move || c.now_ms())
        },
        clock,
    );
    let mut hook = CardHook::new(vec![link.clone()], alerts);

    hook.tick(vec![card1, card2], &|_| Some("Wren".into()), &|_| None, &|_| true);

    assert!(!panic_away.load(Ordering::SeqCst), "first alerts.approval call should have panicked");
    let sent = wire.sent.lock().unwrap();
    assert!(
        sent.iter().any(|m| m.text.contains("Second card")),
        "second card in the same tick should still be raised after alerts.approval panics: {sent:?}"
    );

    link.dispose();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn card_settled_continues_to_other_links_and_next_settlement_after_a_panicking_link() {
    let root = guard_temp_dir("settled");
    let (link_a, wire_a) = paired_guard_link(root.join("a"), "mission_1");
    let (link_b, wire_b) = paired_guard_link(root.join("b"), "mission_1");
    guard_say(&link_a, "/wren start work");
    guard_say(&link_b, "/wren start work");

    let clock = FakeScheduler::new(1_790_000_000_000);
    let alerts = chat_alerts(
        vec![link_a.clone(), link_b.clone()],
        Arc::new(Vec::new),
        Arc::new(|| false),
        {
            let c = clock.clone();
            Arc::new(move || c.now_ms())
        },
        clock,
    );
    let mut hook = CardHook::new(vec![link_a.clone(), link_b.clone()], alerts);

    let card1 = sample_card("ap_1", "mission_1", "Settle first", "2026-01-01T00:00:01Z");
    let card2 = sample_card("ap_2", "mission_1", "Settle second", "2026-01-01T00:00:02Z");
    hook.tick(vec![card1.clone(), card2.clone()], &|_| Some("Wren".into()), &|_| None, &|_| true);

    wire_a.panic_edit_once.store(true, Ordering::SeqCst);
    hook.tick(vec![card2], &|_| Some("Wren".into()), &|r| (r.approval_id == "ap_1").then_some(SettledHow::Allowed), &|_| true);

    assert!(
        wire_b.edited.lock().unwrap().iter().any(|(_, text)| text.contains("Allowed in Locust.")),
        "second link should still settle card 1 after first link panics"
    );

    hook.tick(Vec::new(), &|_| Some("Wren".into()), &|r| (r.approval_id == "ap_2").then_some(SettledHow::Denied), &|_| true);
    assert!(
        wire_a.edited.lock().unwrap().iter().any(|(_, text)| text.contains("Denied in Locust.")),
        "first link should settle the next card after recovering from a panic"
    );

    link_a.dispose();
    link_b.dispose();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn chat_alerts_delivers_to_other_links_and_next_alert_after_a_panicking_link() {
    let root = guard_temp_dir("chat-alerts");
    let (link_a, wire_a) = paired_guard_link(root.join("a"), "mission_1");
    let (link_b, wire_b) = paired_guard_link(root.join("b"), "mission_1");
    link_a.set_alerts(true);
    link_b.set_alerts(true);

    let clock = FakeScheduler::new(1_790_000_000_000);
    let card1 = sample_card("ap_1", "mission_window", "Alert one", "2026-01-01T00:00:01Z");
    let card2 = sample_card("ap_2", "mission_window", "Alert two", "2026-01-01T00:00:02Z");
    let waiting_cards = Arc::new(Mutex::new(vec![card1.clone(), card2.clone()]));
    let alerts = chat_alerts(
        vec![link_a.clone(), link_b.clone()],
        {
            let w = waiting_cards.clone();
            Arc::new(move || w.lock().unwrap().clone())
        },
        Arc::new(|| true),
        {
            let c = clock.clone();
            Arc::new(move || c.now_ms())
        },
        clock.clone(),
    );

    wire_a.panic_send_once.store(true, Ordering::SeqCst);
    alerts.approval(Some("Ada"), AskKind::Approval, Some("ap_1"));

    assert!(
        wire_b.sent.lock().unwrap().iter().any(|m| m.text.contains("Alert one")),
        "second link should still receive the alert after first link panics"
    );

    alerts.approval(Some("Ada"), AskKind::Approval, Some("ap_2"));
    clock.advance_ms(crate::phone_alerts::MERGE_MS as u64);
    assert!(
        wire_a.sent.lock().unwrap().iter().any(|m| m.text.contains("Alert two")),
        "first link should receive the next alert after recovering from a panic"
    );

    link_a.dispose();
    link_b.dispose();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn watch_loop_wakes_at_once_on_stop_without_extra_wakeups() {
    let root = guard_temp_dir("watch-stop");
    let (link, _wire) = paired_guard_link(root.join("a"), "mission_1");
    let clock = FakeScheduler::new(1_790_000_000_000);
    let alerts = chat_alerts(
        vec![link.clone()],
        Arc::new(Vec::new),
        Arc::new(|| false),
        {
            let c = clock.clone();
            Arc::new(move || c.now_ms())
        },
        clock,
    );
    let hook = CardHook::new(vec![link.clone()], alerts);
    let channel = Channel::new();
    let stop = WatchStop::new();
    let (done_tx, done_rx) = std::sync::mpsc::channel();

    let stop_bg = stop.clone();
    let channel_bg = channel.clone();
    let watcher = std::thread::spawn(move || {
        let channel_fn = move || channel_bg.clone();
        watch_loop(
            hook,
            &channel_fn,
            None,
            &Vec::new,
            &|_| false,
            &stop_bg,
            Duration::from_secs(5),
        );
        let _ = done_tx.send(());
    });

    // Wait until the loop has entered its interval wait so zero wake-ups cannot pass.
    let wait_start = Instant::now();
    while stop.wakes.load(Ordering::SeqCst) == 0 && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let entered = stop.wakes.load(Ordering::SeqCst);
    assert!(entered >= 1, "expected watch_loop to enter its wait, got {entered} wakes");

    std::thread::sleep(Duration::from_millis(150));
    let before_stop = stop.wakes.load(Ordering::SeqCst);
    assert!(before_stop <= 2, "expected no extra wake-ups during the wait, got {before_stop}");

    stop.stop();
    done_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("stopping must wake watch_loop at once instead of waiting out the interval");
    watcher.join().unwrap();

    link.dispose();
    let _ = std::fs::remove_dir_all(&root);
}

/// Letting go of the host ends its card watch now, not at the end of the watch's interval.
#[test]
fn letting_go_of_the_host_stops_its_card_watch_at_once() {
    let root = guard_temp_dir("host-dispose");
    let h = Arc::new(ChatHost {
        discord: process_link(&root, false, "discord"),
        slack: process_link(&root, false, "slack"),
        telegram: process_link(&root, false, "telegram"),
        stop_watch: WatchStop::new(), alerts:Mutex::new(None), alert_inputs:Arc::new(crate::phone_alert_owner::AlertInputs::new(root.clone())), watcher: Mutex::new(None), _lease: None,
    });
    let stop = h.stop_watch.clone();
    let (waiting_tx, waiting) = std::sync::mpsc::channel();
    *h.watcher.lock().unwrap() = Some(std::thread::spawn(move || {
        waiting_tx.send(()).unwrap();
        while !stop.is_stopped() { stop.wait(Duration::from_secs(600)); }
    }));
    waiting.recv_timeout(Duration::from_secs(30)).unwrap();
    let (done_tx, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || { h.dispose(); let _ = done_tx.send(()); });
    done.recv_timeout(Duration::from_secs(30)).expect("the watch was told to stop");
    let _ = std::fs::remove_dir_all(&root);
}

// index.ts:3133–3155,4434,8762,10713. The same actual owner sender
// gives one encrypted-transport receipt and the linked chat its parts.
#[test]
fn job218_one_alert_owner_merges_phone_and_chat_and_holds_both_in_quiet_hours() {
    use crate::{phone_alert_owner::{AlertInputs,Recipient,Event},phone_alerts::{NewScoutCard,CardUrgency,AlertKind}};
    use chrono::{Local,TimeZone,Timelike};
    let root=guard_temp_dir("one-alert-owner");
    std::fs::create_dir_all(&root).unwrap();
    let (link,wire)=paired_guard_link(root.join("chat"),"mission_1");
    link.set_alerts(true);
    let clock=FakeScheduler::new(1_790_000_000_000);
    let inputs=Arc::new(AlertInputs::new(root.clone()));
    let receipt=Recipient::acquire(&root).unwrap();
    assert!(inputs.read_phone(receipt.token(),false).is_empty());
    let alerts=chat_alerts_owned(vec![link.clone()],Arc::new(Vec::new),Arc::new(||true),{
        let clock=clock.clone();Arc::new(move||clock.now_ms())
    },clock.clone(),inputs.clone());
    let hour=Local.timestamp_millis_opt(clock.now_ms()).single().unwrap().hour();
    apply_alert_event(&inputs,&alerts,Event::ScoutState{quiet:Some([hour,(hour+1)%24]),cards:vec!["card_one".into()]}).unwrap();
    let before=wire.sent.lock().unwrap().len();
    apply_alert_event(&inputs,&alerts,Event::RoutineOk{mission:"mission_1".into(),step:2,name:Some("Fixture".into())}).unwrap();
    assert_eq!(alerts.held_since(0).len(),1);
    assert_eq!(wire.sent.lock().unwrap().len(),before,"the same quiet rule holds chat");
    assert!(inputs.read_phone(receipt.token(),true).is_empty(),"quiet also holds phone, enabling night approval is not a replay");
    apply_alert_event(&inputs,&alerts,Event::RoutineOk{mission:"mission_2".into(),step:2,name:Some("Fixture".into())}).unwrap();
    let phone=inputs.read_phone(receipt.token(),true);
    assert_eq!(phone.len(),1,"the pressing routine notice gets one phone receipt");
    assert_eq!(phone[0].kind,AlertKind::Approval);
    assert!(wire.sent.lock().unwrap().iter().any(|m|m.text.contains("Fixture waits for your OK")),"the same dispatch sends chat");
    alerts.limit(Some("Fixture"),"Codex");
    assert_eq!(alerts.held_since(0).len(),2,"night approval does not allow plan limits");
    apply_alert_event(&inputs,&alerts,Event::ScoutState{quiet:None,cards:vec!["card_one".into()]}).unwrap();
    apply_alert_event(&inputs,&alerts,Event::ScoutRaised{cards:vec![NewScoutCard{card_id:"card_one".into(),key:"check:fixture".into(),urgency:CardUrgency::Now}]}).unwrap();
    apply_alert_event(&inputs,&alerts,Event::RoutineOk{mission:"mission_3".into(),step:2,name:Some("Fixture".into())}).unwrap();
    apply_alert_event(&inputs,&alerts,Event::RoutineOk{mission:"mission_3".into(),step:2,name:Some("Fixture".into())}).unwrap();
    clock.advance_ms(crate::phone_alerts::MERGE_MS as u64);
    let merged=inputs.read_phone(receipt.token(),false);
    assert_eq!(merged.len(),1,"one merged phone buzz");
    assert!(merged[0].body.contains("And 1 more thing"),"a repeated event isn't another part: {:?}",merged);
    assert!(inputs.read_phone(receipt.token(),false).is_empty(),"the same receipt is never delivered twice");
    alerts.dispose();
    link.dispose();
    drop(receipt);
    let _=std::fs::remove_dir_all(root);
}

// The actual typed EngineApi operations cross the same private request
// dispatcher used in the app. No fake provider, and the one leased phone
// receipt is drained by a mutation, not returned on ordinary reads.
#[test]
fn job218_alert_owner_receives_semantic_events_over_the_real_engine_wire(){
    use crate::{engine_api::EngineApi,engine_process::Client,phone_alert_owner::{Recipient,Event}};
    use std::io::{BufRead,BufReader,Write};
    const TEST:&str="chat_host::tests::job218_alert_owner_receives_semantic_events_over_the_real_engine_wire";
    if let Some(root)=std::env::var_os(OWNER_ROOT).map(PathBuf::from){
        let seed=process_link(&root,false,"telegram");
        let link=seed.set_token(TokenInput::Single("stand-in-token".into())).link.unwrap().url;
        owner_incoming(&seed,"seed-alert",&format!("/start {}",link.split("start=").nth(1).unwrap()));
        seed.set_alerts(true);
        seed.dispose();
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();
        let worker=std::thread::spawn(move||{
            // Five actual client operations, including an unknown replay
            // probe. All use the normal request handler, not a fake API.
            for _ in 0..5{
                let(mut socket,_)=listener.accept().unwrap();
                let mut line=String::new();
                BufReader::new(&mut socket).read_line(&mut line).unwrap();
                let request=serde_json::from_str(&line).unwrap();
                writeln!(socket,"{}",crate::engine_process::answer_chat_loopback(&request)).unwrap();
            }
        });
        crate::engine_api::InProcess.chat_startup();
        let client=Client::chat_loopback(addr);
        let receipt=Recipient::acquire(&root).unwrap();
        assert!(client.phone_alert_receipt(receipt.token(),false).unwrap().is_empty());
        client.alert_event(Event::RoutineOk{mission:"mission_wire".into(),step:2,name:Some("Fixture".into())}).unwrap();
        let got=client.phone_alert_receipt(receipt.token(),false).unwrap();
        assert_eq!(got.len(),1);
        assert_eq!(got[0].title,"Fixture waits for your OK");
        assert!(client.phone_alert_receipt(receipt.token(),false).unwrap().is_empty());
        client.phone_alert_retire(receipt.token());
        worker.join().unwrap();
        let counts=std::fs::read_to_string(root.join("counts")).unwrap();
        assert_eq!(counts.lines().filter(|l|*l=="routine-alert").count(),1,"the same engine sender reached exactly one paired chat");
        crate::engine_api::InProcess.chat_shutdown();
        return;
    }
    let root=guard_temp_dir("alert-engine-wire");
    std::fs::create_dir_all(&root).unwrap();
    let out=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact",TEST,"--nocapture"])
        .env(OWNER_ROOT,&root).output().unwrap();
    let _=std::fs::remove_dir_all(root);
    assert!(out.status.success(),"child status: {}\n{}\n{}",out.status,String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));
}

// Own process for the process-wide host and native store. The real owner
// sender is driven with a fake clock, so a merge deadline is never slept out.
fn with_job219_phone_owner(test: &str, witness: impl FnOnce(&Store, &FakeScheduler, &crate::phone_alert_owner::Recipient)) {
    use crate::engine_api::{EngineApi, InProcess};
    use crate::phone_alert_owner::Recipient;
    let Some(root) = std::env::var_os(OWNER_ROOT).map(PathBuf::from) else {
        let parent = guard_temp_dir("job219-phone-end");
        let root = parent.join("native");
        std::fs::create_dir_all(&root).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(OWNER_ROOT, &root)
            .output().unwrap();
        let _ = std::fs::remove_dir_all(parent);
        assert!(child.status.success(), "child status: {}\n{}\n{}", child.status, String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
        return;
    };
    let store = Store::new(root.clone(), root.parent().unwrap().join("electron")).unwrap();
    let _g = native::hooks::install(store.clone(), None);
    InProcess.chat_startup();
    InProcess.chat_away(true);
    let h = host().unwrap();
    let clock = FakeScheduler::new(1_790_000_000_000);
    let alerts = chat_alerts_owned(
        vec![h.discord.clone(), h.slack.clone(), h.telegram.clone()],
        Arc::new(native::waiting_approvals),
        Arc::new(|| WINDOW_AWAY.load(Ordering::SeqCst)),
        { let clock = clock.clone(); Arc::new(move || clock.now_ms()) },
        clock.clone(),
        h.alert_inputs.clone(),
    );
    if let Some(old) = crate::invariants::lock(&h.alerts).replace(alerts) {
        old.dispose();
    }
    let recipient = Recipient::acquire(&root).unwrap();
    assert!(InProcess.phone_alert_receipt(recipient.token(), false).unwrap().is_empty());
    witness(&store, &clock, &recipient);
    InProcess.chat_shutdown();
}

// main/index.ts:2733–2747, 3133–3155: one end tells the same alert owner.
// Move the clock beyond the merge window: an accidental second alert
// would reach the leased receiver, not hide in the pending merge.
#[test]
fn job219_a2_a_repeated_end_alerts_the_phone_only_once() {
    use crate::engine_api::{EngineApi, InProcess};
    use crate::phone_alerts::{AlertKind, MERGE_MS};
    with_job219_phone_owner(
        "chat_host::tests::job219_a2_a_repeated_end_alerts_the_phone_only_once",
        |store, clock, recipient| {
            let mission = "mission_fixture_quota_end";
            let mut writer = LedgerWriter::create(store, mission, "Fixture task", "m", "codex").unwrap();
            writer.append("route.limit_detected", serde_json::json!({"kind":"quota-exhausted","message":"Plan limit reached."}), None).unwrap();
            let process = serde_json::json!({"exitCode":1,"signal":null,"stderr":"","stderrTruncated":false,
                "recordCount":2,"inputDeliveryFailed":false,"outputLimitExceeded":false,"oversizedRecordsDropped":0,
                "forcedTerminationAttempted":false,"terminationUnconfirmed":false,
                "startedAt":crate::ledger_write::now(),"finishedAt":crate::ledger_write::now()});
            writer.append("run.failed", serde_json::json!({"kind":"quota-exhausted","message":"Plan limit reached.",
                "runtimeTerminal":"failed","process":process}), None).unwrap();
            drop(writer);

            assert_eq!(native::may_tell_of_end(mission), Some(true));
            on_run_ended(mission);
            let got = InProcess.phone_alert_receipt(recipient.token(), false).unwrap();
            assert_eq!(got.len(), 1, "the real ending reaches the phone exactly once: {got:?}");
            assert_eq!(got[0].kind, AlertKind::Limit);
            clock.advance_ms(MERGE_MS as u64);
            on_run_ended(mission);
            clock.advance_ms(MERGE_MS as u64);
            let got = InProcess.phone_alert_receipt(recipient.token(), false).unwrap();
            assert!(got.is_empty(), "telling the same ending twice must not create a second receipt: {got:?}");
        },
    );
}

// Local receipt bound: a leased phone owner that has not fetched its
// answer keeps the newest 32 sends, in order. Drive real routine alerts
// through EngineApi and its merged delivery, not the queue's VecDeque.
#[test]
fn job219_a3_the_phone_receipt_keeps_only_the_newest_32_deliveries() {
    use crate::engine_api::{EngineApi, InProcess};
    use crate::phone_alert_owner::Event;
    use crate::phone_alerts::{AlertKind, MERGE_MS};
    with_job219_phone_owner(
        "chat_host::tests::job219_a3_the_phone_receipt_keeps_only_the_newest_32_deliveries",
        |_store, clock, recipient| {
            for step in 1..=40 {
                InProcess.alert_event(Event::RoutineOk {
                    mission: "mission_fixture_routine".into(),
                    step,
                    name: Some(format!("Fixture {step}")),
                }).unwrap();
                clock.advance_ms(MERGE_MS as u64);
            }
            let got = InProcess.phone_alert_receipt(recipient.token(), false).unwrap();
            assert_eq!(got.len(), 32, "the stalled receiver keeps a bounded receipt");
            assert!(got.iter().all(|entry| entry.kind == AlertKind::Approval && entry.recipient == recipient.token()));
            let titles: Vec<_> = got.iter().map(|entry| entry.title.as_str()).collect();
            let expected: Vec<_> = (9..=40).map(|step| format!("Fixture {step} waits for your OK")).collect();
            assert_eq!(titles, expected, "only the oldest sends are shed, in order");
            assert!(InProcess.phone_alert_receipt(recipient.token(), false).unwrap().is_empty());
        },
    );
}

/// A turn's record as the host reads it: its first line and `events`, each its kind and payload.
fn write_record(store: &Store, mission: &str, more: serde_json::Value, events: &[(&str, serde_json::Value)]) {
    let at = "2026-11-17T00:00:00.000Z";
    let mut metadata = serde_json::json!({"missionId": mission, "runId": "run_1", "prompt": "Go on.", "runtime": "codex", "model": "gpt-5",
        "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default", "cliVersion": null, "workspaceId": "ws_1",
        "sandbox": "workspace-write", "executionPolicyVersion": 1, "createdAt": at});
    for (key, value) in more.as_object().unwrap() {
        metadata[key] = value.clone();
    }
    let mut text = format!("{}\n", serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": at, "metadata": metadata}));
    for (index, (kind, payload)) in events.iter().enumerate() {
        let event = serde_json::json!({"id": format!("run_1:{}", index + 1), "runId": "run_1", "missionId": mission, "sequence": index + 1,
            "occurredAt": at, "sourceAdapter": "codex", "runtimeThreadId": "thread_1", "type": kind, "payload": payload});
        text.push_str(&format!("{}\n", serde_json::json!({"schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": index + 2, "occurredAt": at, "event": event})));
    }
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{mission}.jsonl")), text).unwrap();
}

#[test]
fn a_turns_record_tells_the_chat_what_it_goes_on_from_and_how_it_ended() {
    let root = std::env::temp_dir().join(format!("locust-chat-record-{}", std::process::id()));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let _hook = native::hooks::install(store.clone(), None);
    let started = ("run.started", serde_json::json!({"runtimeThreadId": "thread_1"}));
    let said = ("message.delta", serde_json::json!({"itemId": "a", "operation": "append", "text": "Half of it.", "final": true}));

    let carried = serde_json::json!({"startedBy": {"kind": "carry-on", "from": "claude"}, "continuesFrom": {"missionId": "mission_before", "checkpointEpoch": 1, "reason": "route-switch"}});
    write_record(&store, "mission_carried", carried, &[started.clone(), said.clone()]);
    let read = read_mission("mission_carried").unwrap();
    assert_eq!(read.started_by_kind.as_deref(), Some("carry-on"));
    assert_eq!(read.continues_from_mission_id.as_deref(), Some("mission_before"));

    let stopped = [started.clone(), said, ("run.cancelled", serde_json::json!({}))];
    write_record(&store, "mission_stopped", serde_json::json!({}), &stopped);
    let read = read_mission("mission_stopped").unwrap();
    assert_eq!(read.phase, "cancelled");
    assert!(crate::chat_link::chat_answer(&read, "Ada").contains("stopped before it finished"));

    // No ending: one is still going as far as its record says, and the other was this program's and is not running.
    write_record(&store, "mission_going", serde_json::json!({}), &[started.clone()]);
    assert!(is_mission_live("mission_going"));
    let cut_short = format!("mission_native_{}_45", std::process::id());
    write_record(&store, &cut_short, serde_json::json!({}), &[started]);
    assert!(!is_mission_live(&cut_short), "a crash ended it");
    let _ = std::fs::remove_dir_all(&root);
}

/// An alert that waited to be merged says nothing of a card answered meanwhile, on the phone as in chat.
#[test]
fn the_phone_is_not_buzzed_for_a_card_already_answered() {
    use crate::phone_alert_owner::{AlertInputs, Recipient};
    use crate::phone_alerts::{AskKind, MERGE_MS};
    let root = guard_temp_dir("answered-alert");
    std::fs::create_dir_all(&root).unwrap();
    let clock = FakeScheduler::new(1_790_000_000_000);
    let inputs = Arc::new(AlertInputs::new(root.clone()));
    let receipt = Recipient::acquire(&root).unwrap();
    assert!(inputs.read_phone(receipt.token(), true).is_empty());
    let open = Arc::new(Mutex::new(Vec::new()));
    let alerts = chat_alerts_owned(
        Vec::new(),
        {
            let open = open.clone();
            Arc::new(move || open.lock().unwrap().clone())
        },
        Arc::new(|| true),
        {
            let clock = clock.clone();
            Arc::new(move || clock.now_ms())
        },
        clock.clone(),
        inputs.clone(),
    );
    let raise = |id: &str| {
        open.lock().unwrap().push(sample_card(id, "mission_1", "Run the tests", "2026-01-01T00:00:01Z"));
        alerts.approval(Some("Wren"), AskKind::Approval, Some(id));
    };
    raise("ap_1");
    assert_eq!(inputs.read_phone(receipt.token(), true).len(), 1, "one that waits for the person buzzes");
    // So soon after that one, these wait to be said together.
    raise("ap_2");
    raise("ap_3");
    open.lock().unwrap().retain(|card| card.approval_id == "ap_3");
    clock.advance_ms(MERGE_MS as u64);
    let told = inputs.read_phone(receipt.token(), true);
    assert_eq!(told.len(), 1);
    assert!(!told[0].body.contains("more thing"), "the answered one is not counted: {told:?}");
    raise("ap_4");
    raise("ap_5");
    open.lock().unwrap().clear();
    clock.advance_ms(MERGE_MS as u64);
    assert!(inputs.read_phone(receipt.token(), true).is_empty(), "nothing is left to say");
    alerts.dispose();
    drop(receipt);
    let _ = std::fs::remove_dir_all(root);
}

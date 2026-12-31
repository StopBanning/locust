use crate::approval::{Answer, Decision, Kind, Question, QuestionOption, Request};
use crate::chat_apps::{
    ChatAppBot, ChatAppCode, ChatAppId, ChatAppLink, ChatAppSettings,
};
use crate::chat_link::{
    ChatAlert, ChatApp, ChatBot, ChatCommand, ChatEvents, ChatIncoming, ChatLink, ChatLinkOptions, ChatMission,
    ChatPress, ChatSendExtra, ChatStart, ChatTeammate, ChatTransport, ChatWords, MAX_ANSWER, ParsedCommand,
    TokenInput, chat_answer, create_chat_link, exact_whole,
};
use crate::own_models::SecretBox;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

struct FakeSecretBox;
impl SecretBox for FakeSecretBox {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        if text == "tok_unsealable" {
            return Err("the keychain is locked".into());
        }
        let hex: String = text.bytes().map(|b| format!("{:02x}", b ^ 0x5a)).collect();
        Ok(format!("sealed:{hex}"))
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        let hex = sealed.strip_prefix("sealed:").ok_or("bad seal")?;
        let mut out = Vec::with_capacity(hex.len() / 2);
        for i in (0..hex.len()).step_by(2) {
            let b = u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "bad hex")?;
            out.push(b ^ 0x5a);
        }
        String::from_utf8(out).map_err(|_| "bad utf8".into())
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct SentMsg {
    place: String,
    text: String,
    extra: ChatSendExtra,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct EditedMsg {
    place: String,
    message_id: String,
    text: String,
}

type DuringStart = Box<dyn FnOnce(&str) + Send>;
type DuringPost = Box<dyn FnOnce() + Send>;
type StartReceipt = Box<dyn FnOnce(String) -> ChatStart + Send>;

struct FakeTransport {
    during_post: Mutex<Option<DuringPost>>,
    lose_receipt: std::sync::atomic::AtomicBool,
    sent: Mutex<Vec<SentMsg>>,
    edited: Mutex<Vec<EditedMsg>>,
    commands: Mutex<Vec<Vec<ChatCommand>>>,
    next_id: AtomicU64,
    stopped: std::sync::atomic::AtomicBool,
}

impl FakeTransport {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            during_post: Mutex::new(None),
            lose_receipt: std::sync::atomic::AtomicBool::new(false),
            sent: Mutex::new(Vec::new()),
            edited: Mutex::new(Vec::new()),
            commands: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(100),
            stopped: std::sync::atomic::AtomicBool::new(false),
        })
    }
}

impl ChatTransport for FakeTransport {
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
    fn send(&self, place: &str, text: &str, extra: &ChatSendExtra) -> Option<String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        self.sent.lock().unwrap().push(SentMsg {
            place: place.to_owned(),
            text: text.to_owned(),
            extra: extra.clone(),
        });
        let hook = self.during_post.lock().unwrap().take();
        if let Some(hook) = hook { hook(); }
        if self.lose_receipt.swap(false, Ordering::SeqCst) { None } else { Some(id) }
    }
    fn edit(&self, place: &str, message: &str, text: &str) {
        self.edited.lock().unwrap().push(EditedMsg {
            place: place.to_owned(),
            message_id: message.to_owned(),
            text: text.to_owned(),
        });
    }
    fn commands(&self, list: &[ChatCommand]) -> Result<(), String> {
        self.commands.lock().unwrap().push(list.to_vec());
        Ok(())
    }
}

fn test_words() -> ChatWords {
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

struct FakeApp {
    words: ChatWords,
    transport: Arc<FakeTransport>,
    events: Mutex<Option<Arc<dyn ChatEvents>>>,
    code_seq: AtomicU64,
}

impl FakeApp {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            words: test_words(),
            transport: FakeTransport::new(),
            events: Mutex::new(None),
            code_seq: AtomicU64::new(1),
        })
    }
}

impl ChatApp for FakeApp {
    fn id(&self) -> ChatAppId {
        ChatAppId::Telegram
    }
    fn file(&self) -> &'static str {
        "fake-chat.json"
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
        // "|" stands for where a long answer is cut.
        format!("*{name}*\n\n{markdown}").split('|').map(str::to_owned).collect()
    }
    fn whole(&self, text: &str, room: usize) -> String {
        crate::chat_apps::whole_within(text, room, |part| format!("`{part}`"), |more| format!("_+{more}_"))
    }
    fn card_max(&self) -> usize {
        4_000
    }
    fn parse(&self, text: &str, _bot: &ChatBot) -> Option<ParsedCommand> {
        let t = text.trim();
        let rest = t.strip_prefix('/')?;
        let mut parts = rest.splitn(2, char::is_whitespace);
        let cmd = parts.next()?.to_lowercase();
        let body = parts.next().unwrap_or("").trim().to_owned();
        Some(ParsedCommand { command: cmd, rest: body })
    }
    fn code_in(&self, text: &str, bot: &ChatBot) -> Option<String> {
        let p = self.parse(text, bot)?;
        if p.command == "start" && !p.rest.is_empty() { Some(p.rest) } else { None }
    }
    fn fresh_code(&self) -> Result<String, String> {
        let n = self.code_seq.fetch_add(1, Ordering::SeqCst);
        Ok(format!("code_{n}"))
    }
    fn pairing(&self, bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>) {
        (Some(ChatAppLink { url: format!("https://t.me/{}?start={code}", bot.username), until: until.to_owned() }), None)
    }
    fn shown(&self, bot: &ChatBot) -> ChatAppBot {
        ChatAppBot { username: bot.username.clone(), name: bot.name.clone(), invite: None, team: None, open: None }
    }
    fn shape(&self, given: &TokenInput) -> Result<String, String> {
        match given {
            TokenInput::Single(s) if s.starts_with("tok_") => Ok(s.clone()),
            _ => Err("bad token shape".into()),
        }
    }
    fn verify(&self, secret: &str) -> Result<ChatBot, String> {
        if secret == "tok_bad" {
            return Err("rejected".into());
        }
        Ok(ChatBot { id: "99".into(), username: "locust_bot".into(), name: "Locust".into(), extra: BTreeMap::new() })
    }
    fn keeps(&self, secret: &str) -> bool {
        secret.starts_with("tok_")
    }
    fn connect(&self, _secret: &str, _bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport> {
        *self.events.lock().unwrap() = Some(events.clone());
        events.connected();
        self.transport.clone()
    }
    fn words(&self) -> &ChatWords {
        &self.words
    }
}

#[allow(dead_code)]
struct Harness {
    during_start: Arc<Mutex<Option<DuringStart>>>,
    start_receipt: Arc<Mutex<Option<StartReceipt>>>,
    dir: PathBuf,
    app: Arc<FakeApp>,
    link: Arc<ChatLink>,
    clock: Arc<AtomicU64>,
    started: Arc<Mutex<Vec<(String, String, Option<String>)>>>,
    missions: Arc<Mutex<HashMap<String, ChatMission>>>,
    live: Arc<Mutex<std::collections::HashSet<String>>>,
    carried: Arc<Mutex<std::collections::HashSet<String>>>,
    decided: Arc<Mutex<Vec<Answer>>>,
    waiting: Arc<Mutex<Vec<(Request, Option<String>)>>>,
    refusal: Arc<Mutex<Option<String>>>,
    changes: Arc<Mutex<Vec<ChatAppSettings>>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.link.dispose();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_dir(label: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("locust-chat-link-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::create_dir_all(&p);
    p
}

fn make_harness(label: &str, team_list: Vec<ChatTeammate>) -> Harness {
    let dir = temp_dir(label);
    let app = FakeApp::new();
    let clock = Arc::new(AtomicU64::new(1_700_000_000_000));
    let started = Arc::new(Mutex::new(Vec::new()));
    let missions = Arc::new(Mutex::new(HashMap::new()));
    let live = Arc::new(Mutex::new(std::collections::HashSet::new()));
    let carried = Arc::new(Mutex::new(std::collections::HashSet::new()));
    let decided = Arc::new(Mutex::new(Vec::new()));
    let waiting = Arc::new(Mutex::new(Vec::new()));
    let refusal = Arc::new(Mutex::new(None));
    let changes = Arc::new(Mutex::new(Vec::new()));
    let team_arc = Arc::new(team_list);
    let seq = Arc::new(AtomicU64::new(1));
    let during_start = Arc::new(Mutex::new(None::<DuringStart>));
    let start_receipt = Arc::new(Mutex::new(None::<StartReceipt>));

    let link = create_chat_link(
        app.clone(),
        ChatLinkOptions {
            directory: dir.clone(),
            secrets: Arc::new(FakeSecretBox),
            refusal: {
                let r = refusal.clone();
                Arc::new(move || r.lock().unwrap().clone())
            },
            computer: Arc::new(|| "DESK-PC".into()),
            team: {
                let t = team_arc.clone();
                Arc::new(move || (*t).clone())
            },
            start: {
                let st = started.clone();
                let lv = live.clone();
                let sq = seq.clone();
                let during = during_start.clone();
                let receipt = start_receipt.clone();
                Arc::new(move |tid, text, follow| {
                    st.lock().unwrap().push((tid.to_owned(), text.to_owned(), follow.map(str::to_owned)));
                    let id = format!("m_{}", sq.fetch_add(1, Ordering::SeqCst));
                    lv.lock().unwrap().insert(id.clone());
                    let hook = during.lock().unwrap().take();
                    if let Some(hook) = hook { hook(&id); }
                    let receipt = receipt.lock().unwrap().take();
                    receipt.map_or_else(|| ChatStart::Ok { mission_id: id.clone() }, |make| make(id.clone()))
                })
            },
            read: {
                let ms = missions.clone();
                Arc::new(move |id| ms.lock().unwrap().get(id).cloned())
            },
            live: {
                let lv = live.clone();
                Arc::new(move |id| lv.lock().unwrap().contains(id))
            },
            carried: {
                let cr = carried.clone();
                Arc::new(move |id| cr.lock().unwrap().contains(id))
            },
            waiting: {
                let wt = waiting.clone();
                Arc::new(move || wt.lock().unwrap().clone())
            },
            decide: {
                let dc = decided.clone();
                let wt = waiting.clone();
                Arc::new(move |ans| {
                    dc.lock().unwrap().push(ans.clone());
                    let id = ans.approval_id().to_owned();
                    let mut w = wt.lock().unwrap();
                    let had = w.iter().any(|(r, _)| r.approval_id == id);
                    w.retain(|(r, _)| r.approval_id != id);
                    had
                })
            },
            changed: {
                let ch = changes.clone();
                Some(Arc::new(move |s| ch.lock().unwrap().push(s)))
            },
            note: None,
            now: {
                let ck = clock.clone();
                Some(Arc::new(move || ck.load(Ordering::SeqCst)))
            },
            typing_ms: Some(1000),
        },
    );

    Harness { dir, app, link, clock, started, missions, live, carried, decided, waiting, refusal, changes, during_start, start_receipt }
}

fn two_mates() -> Vec<ChatTeammate> {
    vec![
        ChatTeammate { teammate_id: "t_ada".into(), name: "Ada".into(), role: "Research".into() },
        ChatTeammate { teammate_id: "t_wren".into(), name: "Wren".into(), role: "Code".into() },
    ]
}

fn incoming(from: &str, place: &str, id: &str, text: Option<&str>, sent_at: u64) -> ChatIncoming {
    ChatIncoming {
        from: from.into(),
        bot: false,
        place: place.into(),
        direct: true,
        id: id.into(),
        text: text.map(str::to_owned),
        sent_at,
        reply_to: None,
        answer_to: Some(id.into()),
        name: Some("Colin".into()),
        username: Some("colin".into()),
        command: None,
        respond: None,
    }
}

fn pair_chat(h: &Harness) {
    let settings = h.link.set_token(TokenInput::Single("tok_good".into()));
    assert!(settings.connected);
    let url = settings.link.unwrap().url;
    let code = url.split("start=").nth(1).unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "1", Some(&format!("/start {code}")), now));
}

#[test]
fn chat_answer_reads_final_message_failure_stop_empty_and_truncates() {
    let completed = ChatMission {
        mission_id: "m1".into(),
        phase: "completed".into(),
        events: vec![
            json!({"type": "message.delta", "payload": {"itemId": "a", "operation": "append", "text": "Hello ", "final": false}}),
            json!({"type": "message.delta", "payload": {"itemId": "a", "operation": "append", "text": "world.", "final": true}}),
        ],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    };
    assert_eq!(chat_answer(&completed, "Ada"), "Hello world.");

    let failed = ChatMission {
        mission_id: "m2".into(),
        phase: "failed".into(),
        events: vec![json!({"type": "run.failed", "payload": {"message": "boom"}})],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    };
    assert_eq!(chat_answer(&failed, "Ada"), "Ada\u{2019}s turn failed: boom");

    let stopped = ChatMission {
        mission_id: "m3".into(),
        phase: "cancelled".into(),
        events: vec![],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    };
    assert_eq!(chat_answer(&stopped, "Ada"), "Ada\u{2019}s turn stopped before it finished. What it did is in Locust.");

    let empty = ChatMission {
        mission_id: "m4".into(),
        phase: "completed".into(),
        events: vec![],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    };
    assert_eq!(chat_answer(&empty, "Ada"), "Ada finished without a written answer. What it did is in Locust.");

    let huge = "x".repeat(MAX_ANSWER + 50);
    let long = ChatMission {
        mission_id: "m5".into(),
        phase: "completed".into(),
        events: vec![json!({"type": "message.delta", "payload": {"itemId": "a", "operation": "replace", "text": huge, "final": true}})],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    };
    let ans = chat_answer(&long, "Ada");
    assert_eq!(ans.chars().count(), MAX_ANSWER + 1);
    assert!(ans.ends_with('…'));
    assert_eq!(ans, format!("{}…", "x".repeat(15_000)));
}

// case: keeps every line, the second one too
#[test]
fn keeps_every_line_the_second_one_too() {
    assert_eq!(exact_whole("Run a command", "cd ~/work &&\n  rm -rf notes"), Some("cd ~/work &&\n  rm -rf notes".into()));
}

// case: is nothing when the summary already says it
#[test]
fn is_nothing_when_the_summary_already_says_it() {
    assert_eq!(exact_whole("Run npm test in tides", "npm test"), None);
    assert_eq!(exact_whole("Run a command", "  \n \n"), None);
}

// case: drops blank lines before it and space after it, keeps indents, and reads Windows line ends
#[test]
fn drops_blank_lines_before_it_and_space_after_it_keeps_indents_and_reads_windows_line_ends() {
    assert_eq!(
        exact_whole("Run a command", "\n  \nfor f in *; do\r\n  echo \"$f\"\r\ndone  \n"),
        Some("for f in *; do\n  echo \"$f\"\ndone".into())
    );
}

#[test]
fn pairs_one_chat_ignores_strangers_and_rotates_after_ten_wrong_codes() {
    let h = make_harness("pair", two_mates());
    let s = h.link.set_token(TokenInput::Single("tok_good".into()));
    assert!(h.link.keeps_key());
    let disk = std::fs::read_to_string(h.dir.join("fake-chat.json")).unwrap();
    assert!(!disk.contains("tok_good"));

    let now = h.clock.load(Ordering::SeqCst);
    let old_url = s.link.unwrap().url;
    for i in 0..10 {
        h.link.handle_message(incoming("stranger", "chat_9", &format!("w{i}"), Some("/start wrong"), now));
    }
    let after = h.link.settings();
    assert_ne!(after.link.as_ref().unwrap().url, old_url);
    assert!(after.message.unwrap().contains("Too many wrong codes"));
    // Only 1 wrong code reply sent in the minute.
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), 1);

    // Pair with the rotated code.
    let new_code = after.link.unwrap().url.split("start=").nth(1).unwrap().to_owned();
    h.link.handle_message(incoming("user_1", "chat_1", "p1", Some(&format!("/start {new_code}")), now));
    assert_eq!(h.link.settings().chat.unwrap().name, "Colin");

    // Stranger message is ignored.
    h.link.handle_message(incoming("stranger", "chat_9", "s1", Some("/ada hi"), now));
    assert!(h.started.lock().unwrap().is_empty());
}

#[test]
fn routes_commands_followups_replies_new_and_stale_messages() {
    let h = make_harness("route", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);

    // /ada hello starts m_1
    h.link.handle_message(incoming("user_1", "chat_1", "10", Some("/ada check build"), now));
    assert_eq!(h.started.lock().unwrap().as_slice(), &[("t_ada".into(), "check build".into(), None)]);

    // Complete m_1 -> answer sent back
    h.live.lock().unwrap().remove("m_1");
    h.missions.lock().unwrap().insert("m_1".into(), ChatMission {
        mission_id: "m_1".into(),
        phase: "completed".into(),
        events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": "Green.", "final": true}})],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    });
    h.link.on_run_ended("m_1");
    let ans_msg_id = {
        let sent = h.app.transport.sent.lock().unwrap();
        assert!(sent.last().unwrap().text.contains("Green."));
        (100 + sent.len() as u64 - 1).to_string()
    };

    // Switch to Wren with "Wren: status"
    h.link.handle_message(incoming("user_1", "chat_1", "11", Some("Wren: status"), now));
    assert_eq!(h.started.lock().unwrap().last().unwrap(), &("t_wren".into(), "status".into(), None));

    // Reply to Ada's answer -> continues m_1 with Ada even though current is Wren
    let mut rep = incoming("user_1", "chat_1", "12", Some("and lint?"), now);
    rep.reply_to = Some(ans_msg_id);
    h.link.handle_message(rep);
    assert_eq!(h.started.lock().unwrap().last().unwrap(), &("t_ada".into(), "and lint?".into(), Some("m_1".into())));

    // /new starts fresh on current (Ada)
    h.link.handle_message(incoming("user_1", "chat_1", "13", Some("/new fresh topic"), now));
    assert_eq!(h.started.lock().unwrap().last().unwrap(), &("t_ada".into(), "fresh topic".into(), None));

    // Stale message (> 10 min old) does not start a turn
    h.link.handle_message(incoming("user_1", "chat_1", "14", Some("old msg"), now - 11 * 60_000));
    assert_eq!(h.started.lock().unwrap().len(), 4);
    assert!(h.app.transport.sent.lock().unwrap().last().unwrap().text.contains("while Locust was closed"));
}

#[test]
fn raises_and_settles_approval_and_question_cards() {
    let h = make_harness("cards", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);

    h.link.handle_message(incoming("user_1", "chat_1", "20", Some("/ada run"), now));
    let req = Request {
        approval_id: "appr_1".into(),
        mission_id: "m_1".into(),
        runtime: "claude".into(),
        kind: Kind::Command,
        summary: "Run a command".into(),
        detail: "cargo test".into(),
        cwd: None,
        requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: vec![],
    };
    h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
    h.link.card_raised(&req, Some("Ada"));

    let (card_msg_id, allow_data) = {
        let sent = h.app.transport.sent.lock().unwrap();
        let last = sent.last().unwrap();
        assert!(last.text.contains("Ada needs your approval"));
        assert!(last.text.contains("cargo test"));
        assert_eq!(last.extra.buttons[0].len(), 2);
        assert_eq!(last.extra.buttons[0][0].label, "Allow once");
        assert_eq!(last.extra.buttons[0][1].label, "Deny");
        let msg_id = (100 + sent.len() as u64 - 1).to_string();
        (msg_id, last.extra.buttons[0][0].data.clone())
    };

    let answered_toast = Arc::new(Mutex::new(None));
    let toast_clone = answered_toast.clone();
    h.link.handle_press(ChatPress {
        from: "user_1".into(),
        place: "chat_1".into(),
        message: card_msg_id,
        data: allow_data,
        answer: Arc::new(move |t| *toast_clone.lock().unwrap() = t.map(str::to_owned)),
    });
    assert_eq!(answered_toast.lock().unwrap().as_deref(), Some("Allowed once."));
    assert!(matches!(
        h.decided.lock().unwrap().as_slice(),
        [Answer::Decision { approval_id, decision: Decision::ApproveOnce, .. }] if approval_id == "appr_1"
    ));
    assert!(h.app.transport.edited.lock().unwrap().last().unwrap().text.contains("*Allowed once.*"));

    // Question card answered by option button and free reply
    let q_req = Request {
        approval_id: "appr_2".into(),
        mission_id: "m_1".into(),
        runtime: "codex".into(),
        kind: Kind::Question,
        summary: "Pick one".into(),
        detail: "".into(),
        cwd: None,
        requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: vec![Question {
            id: "q1".into(),
            header: Some("Mode".into()),
            question: "Which?".into(),
            options: vec![QuestionOption { label: "Fast".into(), description: None }],
            is_other: true,
            is_secret: false,
        }],
    };
    h.waiting.lock().unwrap().push((q_req.clone(), Some("t_ada".into())));
    h.link.card_raised(&q_req, Some("Ada"));
    let q_msg_id = {
        let sent = h.app.transport.sent.lock().unwrap();
        (100 + sent.len() as u64 - 1).to_string()
    };
    let mut rep = incoming("user_1", "chat_1", "21", Some("Custom answer"), now);
    rep.reply_to = Some(q_msg_id);
    h.link.handle_message(rep);
    assert!(matches!(
        h.decided.lock().unwrap().last().unwrap(),
        Answer::Answers { approval_id, answers } if approval_id == "appr_2" && answers == &[("q1".into(), vec!["Custom answer".into()])]
    ));
}

#[test]
fn unaddressed_message_asks_who_and_holds_until_chosen() {
    let h = make_harness("held", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);

    h.link.handle_message(incoming("user_1", "chat_1", "30", Some("hello team"), now));
    assert!(h.started.lock().unwrap().is_empty());
    let (ask_id, t1_data) = {
        let sent = h.app.transport.sent.lock().unwrap();
        let last = sent.last().unwrap();
        assert_eq!(last.text, "Who is this for?");
        ((100 + sent.len() as u64 - 1).to_string(), last.extra.buttons[1][0].data.clone())
    };
    h.link.handle_press(ChatPress {
        from: "user_1".into(),
        place: "chat_1".into(),
        message: ask_id,
        data: t1_data,
        answer: Arc::new(|_| {}),
    });
    assert_eq!(h.started.lock().unwrap().as_slice(), &[("t_wren".into(), "hello team".into(), None)]);
}

#[test]
fn alerts_and_refusal_and_remove_work_as_expected() {
    let h = make_harness("alerts", two_mates());
    pair_chat(&h);
    let s = h.link.set_alerts(true);
    assert_eq!(s.alerts, Some(true));
    h.link.alert(ChatAlert {
        cards: vec![],
        lines: vec![("Ada".into(), "Needs you".into())],
    });
    assert!(h.app.transport.sent.lock().unwrap().last().unwrap().text.contains("*Ada*\nNeeds you"));

    *h.refusal.lock().unwrap() = Some("Disabled by org.".into());
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "40", Some("/who"), now));
    assert!(h.app.transport.sent.lock().unwrap().last().unwrap().text.contains("Disabled by org."));

    let removed = h.link.remove();
    assert!(removed.bot.is_none());
    assert!(!h.link.keeps_key());
}

/// A made-up token, built at run time so no secret-shaped text sits in the source.
fn fake_token() -> String {
    format!("ghp_{}", "abcdefghijklmnopqrstuvwxyz0123456789")
}

// Electron, teammates-answer-their-person-in-telegram.test.ts: "takes anything shaped like a key out of an answer
// before Telegram has it".
#[test]
fn takes_anything_shaped_like_a_key_out_of_an_answer_before_the_chat_app_has_it() {
    let h = make_harness("scrub-answer", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "30", Some("/ada the token?"), now));
    assert_eq!(h.started.lock().unwrap().len(), 1);
    h.live.lock().unwrap().remove("m_1");
    h.missions.lock().unwrap().insert("m_1".into(), ChatMission {
        mission_id: "m_1".into(),
        phase: "completed".into(),
        events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": format!("It is {} in .env.", fake_token()), "final": true}})],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    });
    h.link.on_run_ended("m_1");
    let sent = h.app.transport.sent.lock().unwrap().last().unwrap().text.clone();
    assert!(!sent.contains("ghp_"), "{sent}");
    assert!(sent.contains("[secret-shaped text removed]"), "{sent}");
}

// case: takes out anything shaped like a key, on any line
#[test]
fn takes_out_anything_shaped_like_a_key_on_any_line() {
    let whole = exact_whole("Run the tests", &format!("export X=1\nnpm test --token={} in tides", fake_token())).unwrap();
    assert!(whole.starts_with("export X=1\nnpm test"), "{whole}");
    assert!(!whole.contains("ghp_"), "{whole}");
    assert!(whole.contains("[secret-shaped text removed]"), "{whole}");
}

// Electron's PAIRING_CODE is exactly eight digits (/^\d{8}$/): nine is not a code.
#[test]
fn a_pairing_code_is_exactly_eight_digits() {
    use crate::chat_apps::pairing_code_in;
    assert_eq!(pairing_code_in("4729 1836").as_deref(), Some("47291836"));
    assert_eq!(pairing_code_in("4729 18365"), None);
    assert_eq!(pairing_code_in("4729 183"), None);
}

#[test]
fn linked_chat_delivers_an_answer_when_the_run_ends_inside_admission() {
    let h = make_harness("ends-during-admission", two_mates());
    pair_chat(&h);
    let link = h.link.clone();
    let missions = h.missions.clone();
    let live = h.live.clone();
    *h.during_start.lock().unwrap() = Some(Box::new(move |id| {
        assert!(live.lock().unwrap().remove(id));
        missions.lock().unwrap().insert(id.into(), ChatMission {
            mission_id: id.into(),
            phase: "completed".into(),
            events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": "Ready in the linked chat.", "final": true}})],
            started_by_kind: None,
            continues_from_mission_id: None,
            host_failure_message: None,
        });
        link.on_run_ended(id);
    }));
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "60", Some("/ada check"), now));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("Ready in the linked chat.")).count(), 1);
    // Duplicate end notification and retried chat delivery cannot send a second answer.
    h.link.on_run_ended("m_1");
    h.link.handle_message(incoming("user_1", "chat_1", "60", Some("/ada check"), now));
    let sent = h.app.transport.sent.lock().unwrap();
    let answers: Vec<_> = sent.iter().filter(|m| m.text.contains("Ready in the linked chat.")).collect();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].extra.answer_to.as_deref(), Some("60"));
    assert_eq!(h.started.lock().unwrap().len(), 1);
}

// Electron chat-link.ts:526-545 saves the admitted missionId, not a prior turn.
#[test]
fn linked_chat_follow_up_uses_the_admitted_turn_for_ends_and_the_anchor_to_continue() {
    let h = make_harness("admitted-turn", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    let finish_inside_start = |words: &'static str| {
        let link = h.link.clone();
        let missions = h.missions.clone();
        let live = h.live.clone();
        *h.during_start.lock().unwrap() = Some(Box::new(move |id| {
            assert!(live.lock().unwrap().remove(id));
            missions.lock().unwrap().insert(id.into(), ChatMission {
                mission_id: id.into(),
                phase: "completed".into(),
                events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": words, "final": true}})],
                started_by_kind: None, continues_from_mission_id: None, host_failure_message: None,
            });
            link.on_run_ended(id);
        }));
    };
    finish_inside_start("First answer.");
    h.link.handle_message(incoming("user_1", "chat_1", "70", Some("/ada check"), now));
    finish_inside_start("Second answer.");
    *h.start_receipt.lock().unwrap() = Some(Box::new(|id| ChatStart::admitted("m_1".into(), Some(id))));
    h.link.handle_message(incoming("user_1", "chat_1", "71", Some("/ada more"), now));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("Second answer.")).count(), 1);
    h.link.handle_message(incoming("user_1", "chat_1", "72", Some("/ada again"), now));
    assert_eq!(h.started.lock().unwrap().last().unwrap().2.as_deref(), Some("m_1"));
}

#[test]
fn linked_answer_receipt_is_consumed_before_a_post_with_unknown_result() {
    let h = make_harness("answer-no-receipt", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "73", Some("/ada check"), now));
    h.live.lock().unwrap().remove("m_1");
    let path = h.dir.join("fake-chat.json");
    let link = h.link.clone();
    *h.app.transport.during_post.lock().unwrap() = Some(Box::new(move || {
        // This is the file a reopened link reads. A lost network response cannot
        // leave its turn available to resend, even during the send.
        let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(kept["turns"].as_array().is_none_or(|a| a.is_empty()));
        assert!(kept["answered"].as_array().unwrap().iter().any(|a| a["missionId"] == "m_1"));
        link.on_run_ended("m_1");
    }));
    h.app.transport.lose_receipt.store(true, Ordering::SeqCst);
    h.link.on_run_ended("m_1");
    h.link.on_run_ended("m_1");
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("answer could not be read")).count(), 1);
}

#[test]
fn job257_f1611_a_refused_answer_receipt_is_said_in_locust_and_nothing_is_posted() {
    let h = make_harness("answer-receipt-refused", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "75", Some("/ada check"), now));
    assert_eq!(h.started.lock().unwrap().len(), 1);
    h.live.lock().unwrap().remove("m_1");
    h.missions.lock().unwrap().insert("m_1".into(), ChatMission {
        mission_id: "m_1".into(),
        phase: "completed".into(),
        events: vec![json!({"type":"message.delta","payload":{"itemId":"x","operation":"append","text":"The completed answer.","final":true}})],
        started_by_kind: None, continues_from_mission_id: None, host_failure_message: None,
    });
    let file = h.dir.join("fake-chat.json");
    let before = std::fs::read(&file).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert!(saved["turns"].as_array().unwrap().iter().any(|t| t["missionId"] == "m_1"));
    // A directory at the writer's own temporary-file slot makes the real
    // save fail without permission assumptions, even for an administrator.
    let blocked = h.dir.join("fake-chat.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    let sent_before = h.app.transport.sent.lock().unwrap().len();
    let changes_before = h.changes.lock().unwrap().len();
    h.link.on_run_ended("m_1");
    assert_eq!(std::fs::read(&file).unwrap(), before, "the durable consumption was refused");
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), sent_before, "no post without the durable claim");
    let words = "The answer could not be sent because its delivery record could not be saved. The answer is in Locust.";
    assert_eq!(h.link.settings().message.as_deref(), Some(words));
    let changed = h.changes.lock().unwrap();
    assert_eq!(changed.len(), changes_before + 1, "the window's real change callback is told");
    assert_eq!(changed.last().unwrap().message.as_deref(), Some(words));
    drop(changed);
    // This existing failed-send rule is intentionally unchanged: no
    // automatic reattempt even after the temporary fault has gone away.
    std::fs::remove_dir(blocked).unwrap();
    h.link.on_run_ended("m_1");
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), sent_before);
    assert_eq!(h.changes.lock().unwrap().len(), changes_before + 1, "no second notice for the same consumed turn");
}

#[test]
fn a_linked_chat_card_posting_at_the_turn_end_is_closed_when_it_lands() {
    let h = make_harness("ends-during-card", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "61", Some("/ada check"), now));
    let req = Request {
        approval_id: "appr_1".into(),
        mission_id: "m_1".into(),
        runtime: "claude".into(),
        kind: Kind::Command,
        summary: "Run a command".into(),
        detail: "cargo test".into(),
        cwd: None,
        requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: vec![],
    };
    let live = h.live.clone();
    let link = h.link.clone();
    *h.app.transport.during_post.lock().unwrap() = Some(Box::new(move || {
        assert!(live.lock().unwrap().remove("m_1"));
        link.on_run_ended("m_1");
    }));
    h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
    let message_id = (100 + h.app.transport.sent.lock().unwrap().len() as u64).to_string();
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(h.app.transport.edited.lock().unwrap().iter().filter(|m| m.text.contains("The turn ended before this was answered.")).count(), 1);
    assert_eq!(h.app.transport.edited.lock().unwrap().last().unwrap().message_id, message_id);
    // A re-delivered end or stale alert must not edit or post the same card twice.
    h.link.on_run_ended("m_1");
    h.link.set_alerts(true);
    h.link.alert(ChatAlert { cards: vec![(req, Some("Ada".into()))], lines: vec![] });
    let edited = h.app.transport.edited.lock().unwrap();
    assert_eq!(edited.iter().filter(|m| m.text.contains("The turn ended before this was answered.")).count(), 1);
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 1);
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert!(kept["cards"].as_array().is_none_or(|a| a.is_empty()));
}

#[test]
fn an_unknown_linked_card_post_is_not_retried_by_itself_but_is_shown_when_asked_for() {
    let h = make_harness("card-no-receipt", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "74", Some("/ada check"), now));
    let req = Request {
        approval_id: "appr_uncertain".into(), mission_id: "m_1".into(), runtime: "claude".into(),
        kind: Kind::Command, summary: "Run a command".into(), detail: "cargo test".into(),
        cwd: None, requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None, always_key: None, data_sent_says: None, reversible_says: None,
        patch: None, skippable: false, answer_in: None, claude_input: None, questions: vec![],
    };
    h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
    h.app.transport.lose_receipt.store(true, Ordering::SeqCst);
    h.link.card_raised(&req, Some("Ada"));
    h.link.set_alerts(true);
    h.link.alert(ChatAlert { cards: vec![(req.clone(), Some("Ada".into()))], lines: vec![] });
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 1);
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert!(kept["cardPosts"].as_array().unwrap().iter().any(|id| id == "appr_uncertain"));
    assert!(kept["cards"].as_array().is_none_or(|a| a.is_empty()));
    // Reopen the saved link; a new waiting event still cannot make a second post.
    h.link.load();
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 1);
    // The person asks what waits: the card they never got is shown (chat-link.ts:707), and only once.
    h.app.transport.lose_receipt.store(false, Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "75", Some("/waiting"), now));
    h.link.handle_message(incoming("user_1", "chat_1", "76", Some("/waiting"), now));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 2);
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert_eq!(kept["cards"].as_array().unwrap().iter().filter(|c| c["approvalId"] == "appr_uncertain").count(), 1);
}

#[test]
fn an_unrecordable_card_attempt_sends_nothing_and_can_be_tried_after_the_disk_is_fixed() {
    let h = make_harness("card-no-disk", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "76", Some("/ada check"), now));
    let req = Request {
        approval_id: "appr_disk".into(), mission_id: "m_1".into(), runtime: "claude".into(),
        kind: Kind::Command, summary: "Run a command".into(), detail: "cargo test".into(),
        cwd: None, requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None, always_key: None, data_sent_says: None, reversible_says: None,
        patch: None, skippable: false, answer_in: None, claude_input: None, questions: vec![],
    };
    h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
    let path = h.dir.join("fake-chat.json");
    let backup = h.dir.join("backup");
    std::fs::rename(&path, &backup).unwrap();
    std::fs::create_dir(&path).unwrap(); // atomic file replacement must fail
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 0);
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&backup, &path).unwrap();
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("needs your approval")).count(), 1);
}

#[test]
fn linked_chat_closing_other_runs_during_admission_replays_only_the_links_own_ends() {
    let h = make_harness("other-ends", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "77", Some("/ada check"), now));
    let link = h.link.clone();
    let missions = h.missions.clone();
    let live = h.live.clone();
    *h.during_start.lock().unwrap() = Some(Box::new(move |id| {
        for (mission, words) in [("m_1", "Older answer."), ("not-ours", "Do not send this."), (id, "Newer answer.")] {
            live.lock().unwrap().remove(mission);
            missions.lock().unwrap().insert(mission.into(), ChatMission {
                mission_id: mission.into(), phase: "completed".into(),
                events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": words, "final": true}})],
                started_by_kind: None, continues_from_mission_id: None, host_failure_message: None,
            });
            link.on_run_ended(mission);
            link.on_run_ended(mission);
        }
    }));
    h.link.handle_message(incoming("user_1", "chat_1", "78", Some("/wren check"), now));
    let sent = h.app.transport.sent.lock().unwrap();
    let own: Vec<_> = sent.iter().filter(|m| m.text.contains("Older answer.") || m.text.contains("Newer answer.")).collect();
    assert_eq!(own.len(), 2);
    assert_eq!(own[0].extra.answer_to.as_deref(), Some("77"));
    assert_eq!(own[1].extra.answer_to.as_deref(), Some("78"));
    assert!(!sent.iter().any(|m| m.text.contains("Do not send this.")));
}

#[test]
fn a_chat_app_still_answers_after_a_panic_under_turn_lock() {
    let h = make_harness("panic-turn-lock", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    *h.app.transport.during_post.lock().unwrap() = Some(Box::new(|| {
        panic!("boom during chat reply");
    }));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.link.handle_message(incoming("user_1", "chat_1", "90", Some("/help"), now));
        }))
        .is_err()
    );
    let before = h.app.transport.sent.lock().unwrap().len();
    h.link.handle_message(incoming("user_1", "chat_1", "91", Some("/who"), now));
    let sent = h.app.transport.sent.lock().unwrap();
    assert_eq!(sent.len(), before + 1, "chat app should send a new reply after an earlier panic under turn_lock");
    assert!(
        sent.last().unwrap().text.contains("Your teammates"),
        "expected /who reply after panic, got: {}",
        sent.last().unwrap().text
    );
}

fn approval_request(approval_id: &str, mission_id: &str) -> Request {
    Request {
        approval_id: approval_id.into(),
        mission_id: mission_id.into(),
        runtime: "claude".into(),
        kind: Kind::Command,
        summary: format!("Run {approval_id}"),
        detail: format!("echo {approval_id}"),
        cwd: None,
        requested_at: "2026-11-17T00:00:00Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false,
        answer_in: None,
        claude_input: None,
        questions: vec![],
    }
}

#[test]
fn card_posts_stops_growing_for_settled_cards_while_keeping_live_and_newest() {
    let h = make_harness("card-posts-bound", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "100", Some("/ada check"), now));

    // One card whose receipt was lost but is still waiting on the person.
    let lost = approval_request("appr_still_waiting", "m_1");
    h.waiting.lock().unwrap().push((lost.clone(), Some("t_ada".into())));
    h.app.transport.lose_receipt.store(true, Ordering::SeqCst);
    h.link.card_raised(&lost, Some("Ada"));
    h.app.transport.lose_receipt.store(false, Ordering::SeqCst);

    // One posted card that stays open and unanswered.
    let open = approval_request("appr_still_open", "m_1");
    h.waiting.lock().unwrap().push((open.clone(), Some("t_ada".into())));
    h.link.card_raised(&open, Some("Ada"));

    // 220 other cards are raised and settled through the real road.
    for i in 0..220 {
        let req = approval_request(&format!("appr_done_{i:03}"), "m_1");
        h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
        h.link.card_raised(&req, Some("Ada"));
        h.waiting.lock().unwrap().retain(|(r, _)| r.approval_id != req.approval_id);
        h.link.card_settled(&req.approval_id, crate::chat_link::SettledHow::Allowed);
    }

    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    let posts: Vec<&str> = kept["cardPosts"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(posts.len(), 200, "cardPosts must stop growing past 200 entries once old cards are settled");
    assert!(posts.contains(&"appr_still_waiting"), "still-waiting lost-receipt card must be kept");
    assert!(posts.contains(&"appr_still_open"), "still-open card must be kept");
    assert!(posts.contains(&"appr_done_219"), "newest card must be kept");
    assert!(!posts.contains(&"appr_done_000"), "oldest settled card should have been shed");
}

#[test]
fn a_still_open_or_waiting_card_is_not_forgotten_before_it_is_answered_or_edited() {
    let h = make_harness("card-posts-live", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "101", Some("/ada check"), now));

    let lost = approval_request("appr_lost_live", "m_1");
    h.waiting.lock().unwrap().push((lost.clone(), Some("t_ada".into())));
    h.app.transport.lose_receipt.store(true, Ordering::SeqCst);
    h.link.card_raised(&lost, Some("Ada"));
    h.app.transport.lose_receipt.store(false, Ordering::SeqCst);

    let open = approval_request("appr_open_live", "m_1");
    h.waiting.lock().unwrap().push((open.clone(), Some("t_ada".into())));
    h.link.card_raised(&open, Some("Ada"));

    for i in 0..210 {
        let req = approval_request(&format!("appr_other_{i:03}"), "m_1");
        h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
        h.link.card_raised(&req, Some("Ada"));
        h.waiting.lock().unwrap().retain(|(r, _)| r.approval_id != req.approval_id);
        h.link.card_settled(&req.approval_id, crate::chat_link::SettledHow::Denied);
    }

    // Re-raising the still-waiting lost-receipt card must still be deduplicated (not double-posted).
    let before_sent = h.app.transport.sent.lock().unwrap().len();
    h.link.card_raised(&lost, Some("Ada"));
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), before_sent, "still-waiting card must not be double-posted");

    // Settling the still-open card must still edit its original chat message.
    h.waiting.lock().unwrap().retain(|(r, _)| r.approval_id != open.approval_id);
    h.link.card_settled(&open.approval_id, crate::chat_link::SettledHow::Allowed);
    assert!(
        h.app.transport.edited.lock().unwrap().iter().any(|m| m.text.contains("appr_open_live") && m.text.contains("Allowed in Locust.")),
        "still-open card must still be editable when settled"
    );
}

#[test]
fn wrong_code_at_prunes_expired_places_while_keeping_active_cooldowns() {
    let h = make_harness("wrong-code-bound", two_mates());
    assert!(h.link.set_token(TokenInput::Single("tok_good".into())).connected);
    let start = h.clock.load(Ordering::SeqCst);

    for i in 0..150 {
        h.link.handle_message(incoming(
            &format!("stranger_{i}"),
            &format!("place_{i:03}"),
            &format!("m_{i}"),
            Some("/start wrong"),
            start,
        ));
    }

    // Advance past the 60-second reply cooldown, then send from two active places.
    let later = start + 60_000;
    h.clock.store(later, Ordering::SeqCst);
    h.link.handle_message(incoming("fresh_a", "place_fresh_a", "f_1", Some("/start wrong"), later));
    h.link.handle_message(incoming("fresh_b", "place_fresh_b", "f_2", Some("/start wrong"), later));

    assert_eq!(
        h.link.wrong_code_at_len(),
        2,
        "expired places must be pruned from wrong_code_at while keeping active cooldowns"
    );
}

#[test]
fn wrong_code_cooldown_is_not_forgotten_early_within_sixty_seconds() {
    let h = make_harness("wrong-code-window", two_mates());
    assert!(h.link.set_token(TokenInput::Single("tok_good".into())).connected);
    let start = h.clock.load(Ordering::SeqCst);

    h.link.handle_message(incoming("stranger", "place_busy", "w_1", Some("/start wrong"), start));
    let replies_for_busy = || {
        h.app.transport.sent.lock().unwrap().iter().filter(|m| m.place == "place_busy").count()
    };
    assert_eq!(replies_for_busy(), 1);

    // 30s later (< 60s), other places trigger wrong_code, then place_busy tries again: still throttled.
    let mid = start + 30_000;
    h.clock.store(mid, Ordering::SeqCst);
    for i in 0..20 {
        h.link.handle_message(incoming(&format!("other_{i}"), &format!("other_place_{i}"), &format!("o_{i}"), Some("/start wrong"), mid));
    }
    h.link.handle_message(incoming("stranger", "place_busy", "w_2", Some("/start wrong"), mid));
    assert_eq!(replies_for_busy(), 1, "active 60s wrong-code cooldown must not be forgotten early");

    // Once 60s has elapsed, place_busy gets a reply again.
    let after = start + 60_000;
    h.clock.store(after, Ordering::SeqCst);
    h.link.handle_message(incoming("stranger", "place_busy", "w_3", Some("/start wrong"), after));
    assert_eq!(replies_for_busy(), 2);
}


#[test]
fn job249_c0_card_entropy_failure_never_posts_or_claims_and_can_recover() {
    let h = make_harness("card-no-entropy", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "entropy-command", Some("/ada check"), now));
    let req = approval_request("appr_entropy", "m_1");
    h.waiting.lock().unwrap().push((req.clone(), Some("t_ada".into())));
    let path = h.dir.join("fake-chat.json");
    let before = std::fs::read(&path).unwrap();
    let sent = || h.app.transport.sent.lock().unwrap().iter()
        .filter(|m| m.text.contains("needs your approval")).count();

    crate::secure_random::failing(|| h.link.card_raised(&req, Some("Ada")));
    assert_eq!(sent(), 0);
    assert_eq!(std::fs::read(&path).unwrap(), before, "no durable post claim without a button key");
    assert_eq!(h.link.settings().message.as_deref(),
        Some("Locust could not make a secure key for this card. It was not sent."));
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(sent(), 1, "a definite no-post must remain eligible for a later event");
    h.link.card_raised(&req, Some("Ada"));
    assert_eq!(sent(), 1, "normal durable once-only guard remains");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["cards"].as_array().unwrap().iter()
        .filter(|c| c["approvalId"] == "appr_entropy").count(), 1);
}

#[test]
fn each_who_is_this_for_sends_the_message_it_asked_about() {
    let h = make_harness("held-two", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "30", Some("one"), now));
    h.link.handle_message(incoming("user_1", "chat_1", "31", Some("two"), now));
    let asked: Vec<ChatSendExtra> = {
        let sent = h.app.transport.sent.lock().unwrap();
        sent.iter().filter(|m| m.text == "Who is this for?").map(|m| m.extra.clone()).collect()
    };
    assert_eq!(asked.len(), 2);
    let press = |data: &str| {
        h.link.handle_press(ChatPress {
            from: "user_1".into(),
            place: "chat_1".into(),
            message: "100".into(),
            data: data.into(),
            answer: Arc::new(|_| {}),
        })
    };
    press(&asked[0].buttons[1][0].data);
    press(&asked[1].buttons[0][0].data);
    assert_eq!(
        h.started.lock().unwrap().as_slice(),
        &[("t_wren".into(), "one".into(), None), ("t_ada".into(), "two".into(), None)]
    );
    // Pressed again, a message that was sent is not sent twice.
    press(&asked[0].buttons[1][0].data);
    assert_eq!(h.started.lock().unwrap().len(), 2);
}

fn question_request(question: &str, options: usize) -> Request {
    Request {
        kind: Kind::Question,
        questions: vec![Question {
            id: "q1".into(),
            header: None,
            question: question.into(),
            options: (1..=options).map(|n| QuestionOption { label: format!("Choice {n}"), description: None }).collect(),
            is_other: false,
            is_secret: false,
        }],
        ..approval_request("appr_question", "m_1")
    }
}

#[test]
fn a_question_too_long_for_one_message_is_cut_and_says_how_much_more_there_is() {
    let h = make_harness("long-question", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "50", Some("/ada check"), now));
    h.link.card_raised(&question_request(&"why ".repeat(1_250), 2), Some("Ada"));
    let sent = h.app.transport.sent.lock().unwrap().last().unwrap().clone();
    assert!(sent.text.starts_with("*Ada is asking you*\nwhy why"), "{}", sent.text);
    assert!(sent.text.encode_utf16().count() <= 4_000, "the chat app would refuse it");
    assert!(sent.text.contains("more characters are in Locust on your computer."));
    assert_eq!(sent.extra.buttons.len(), 2);
}

#[test]
fn a_question_with_more_choices_than_buttons_says_how_many_are_left_out() {
    let h = make_harness("many-choices", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "50", Some("/ada check"), now));
    h.link.card_raised(&question_request("Which one?", 12), Some("Ada"));
    let sent = h.app.transport.sent.lock().unwrap().last().unwrap().clone();
    assert_eq!(sent.extra.buttons.len(), 8);
    assert!(sent.text.contains("4 more to choose from in Locust on your computer."), "{}", sent.text);
}

#[test]
fn a_long_command_is_answered_within_what_the_app_takes_and_its_turn_gets_all_of_it() {
    let h = make_harness("long-command", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    let said = Arc::new(Mutex::new(Vec::<String>::new()));
    let asked = "word ".repeat(1_000).trim_end().to_owned();
    let mut message = incoming("user_1", "chat_1", "50", Some(&asked), now);
    message.command = Some(ParsedCommand { command: "ada".into(), rest: asked.clone() });
    let kept = said.clone();
    message.respond = Some(Arc::new(move |text, _| {
        kept.lock().unwrap().push(text.to_owned());
        Some("900".into())
    }));
    h.link.handle_message(message);
    assert_eq!(h.started.lock().unwrap().as_slice(), &[("t_ada".into(), asked, None)]);
    let said = said.lock().unwrap();
    assert_eq!(said.len(), 1);
    assert!(said[0].starts_with("*To Ada*: word word"), "{}", said[0]);
    assert!(said[0].encode_utf16().count() <= 4_000, "the chat app would refuse it");
    assert!(said[0].ends_with("_The whole message was sent._"), "{}", said[0]);
}

#[test]
fn a_new_token_that_cannot_be_kept_leaves_the_working_bot_connected() {
    let h = make_harness("token-not-kept", two_mates());
    pair_chat(&h);
    let works = |settings: &ChatAppSettings| {
        assert_eq!(settings.message.as_deref(), Some("The token could not be kept on this computer. Nothing changed."));
        assert!(settings.connected && settings.bot.is_some() && settings.chat.is_some(), "{settings:?}");
        let before = h.app.transport.sent.lock().unwrap().len();
        let now = h.clock.load(Ordering::SeqCst);
        h.link.handle_message(incoming("user_1", "chat_1", &format!("after-{before}"), Some("/who"), now));
        assert_eq!(h.app.transport.sent.lock().unwrap().len(), before + 1, "it still answers");
    };
    works(&h.link.set_token(TokenInput::Single("tok_unsealable".into())));
    assert!(!h.app.transport.stopped.load(Ordering::SeqCst), "the bot was never stopped");

    let path = h.dir.join("fake-chat.json");
    let backup = h.dir.join("backup");
    std::fs::rename(&path, &backup).unwrap();
    std::fs::create_dir(&path).unwrap(); // atomic file replacement must fail
    let settings = h.link.set_token(TokenInput::Single("tok_next".into()));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&backup, &path).unwrap();
    works(&settings);
}

#[test]
fn chat_starts_again_when_the_organization_allows_it_again() {
    let h = make_harness("allowed-again", two_mates());
    pair_chat(&h);
    h.link.dispose();
    let again = make_harness("allowed-again-next", two_mates());
    std::fs::copy(h.dir.join("fake-chat.json"), again.dir.join("fake-chat.json")).unwrap();
    *again.refusal.lock().unwrap() = Some("Disabled by org.".into());
    again.link.load();
    again.link.start_if_allowed();
    assert!(!again.link.settings().connected, "still turned off");
    *again.refusal.lock().unwrap() = None;
    again.link.start_if_allowed();
    assert!(again.link.settings().connected);
}

#[test]
fn waiting_says_so_when_every_card_is_already_in_the_chat() {
    let h = make_harness("waiting-above", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    let req = approval_request("appr_above", "m_9");
    h.waiting.lock().unwrap().push((req, Some("t_ada".into())));
    h.link.handle_message(incoming("user_1", "chat_1", "60", Some("/waiting"), now));
    let cards = || h.app.transport.sent.lock().unwrap().iter().filter(|m| m.text.contains("*Ada needs your approval*")).count();
    assert_eq!(cards(), 1);
    h.link.handle_message(incoming("user_1", "chat_1", "61", Some("/waiting"), now));
    assert_eq!(cards(), 1, "not a second card");
    let last = h.app.transport.sent.lock().unwrap().last().unwrap().text.clone();
    assert_eq!(last, "Everything waiting on you is already above. Answer it on its card.");
}

#[test]
fn sleep_keeps_an_unsent_answer_and_starts_nothing_from_an_old_message() {
    let h = make_harness("wake-answer", two_mates());
    h.clock.store(3_600_000, Ordering::SeqCst);
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.message(incoming("user_1", "chat_1", "before", Some("/ada first"), 3_600_000));
    assert_eq!(h.started.lock().unwrap().len(), 1);

    let sent_before = h.app.transport.sent.lock().unwrap().len();
    events.reconnecting(crate::chat_sleep::test_gap());
    h.clock.store(10_801_000, Ordering::SeqCst);
    h.link.on_run_ended("m_1");
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), sent_before);
    let file = h.dir.join("fake-chat.json");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(saved["turns"].as_array().unwrap().iter().any(|turn| turn["missionId"] == "m_1"));

    events.connected();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while h.app.transport.sent.lock().unwrap().len() == sent_before {
        assert!(std::time::Instant::now() < deadline, "queued answer was never sent");
        std::thread::yield_now();
    }
    h.link.on_run_ended("m_1");
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), sent_before + 1);

    // Hours old: said, and left to the person, as one that came while Locust was closed.
    let said = || h.app.transport.sent.lock().unwrap().last().unwrap().text.clone();
    let count = h.app.transport.sent.lock().unwrap().len();
    for _ in 0..2 {
        events.message(incoming("user_1", "chat_1", "during", Some("/ada while asleep"), 4_000_000));
    }
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), count + 1, "delivered twice, answered once");
    assert!(said().starts_with("This came while this computer was asleep (sent "), "{}", said());
    events.message(incoming("user_1", "chat_1", "old", Some("/ada before open"), 2_000_000));
    assert!(said().starts_with("This came while Locust was closed (sent "), "{}", said());
    assert_eq!(h.started.lock().unwrap().len(), 1);
    // One from the last minutes of the sleep still starts.
    events.message(incoming("user_1", "chat_1", "late", Some("/ada just before waking"), 10_700_000));
    assert_eq!(h.started.lock().unwrap().len(), 2);
}

#[test]
fn a_wake_from_a_removed_transport_cannot_mark_the_link_connected() {
    let h = make_harness("wake-removed", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    h.link.remove();
    events.reconnecting(crate::chat_sleep::test_gap());
    events.connected();
    assert!(h.app.transport.stopped.load(Ordering::SeqCst));
    assert!(!h.link.settings().connected);
    assert!(!events.may_reconnect());
}

fn says(h: &Harness, mission_id: &str, text: &str) {
    h.missions.lock().unwrap().insert(mission_id.into(), ChatMission {
        mission_id: mission_id.into(),
        phase: "completed".into(),
        events: vec![json!({"type": "message.delta", "payload": {"itemId": "a", "operation": "append", "text": text, "final": true}})],
        started_by_kind: None,
        continues_from_mission_id: None,
        host_failure_message: None,
    });
}

fn sent_after(h: &Harness, from: usize) -> Vec<(String, String)> {
    h.app.transport.sent.lock().unwrap()[from..].iter().map(|sent| (sent.place.clone(), sent.text.clone())).collect()
}

fn wait_for_sent(h: &Harness, count: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.app.transport.sent.lock().unwrap().len() < count {
        assert!(std::time::Instant::now() < deadline, "the answer that waited was never sent");
        std::thread::yield_now();
    }
}

fn on_next_post(h: &Harness, act: impl FnOnce() + Send + 'static) {
    *h.app.transport.during_post.lock().unwrap() = Some(Box::new(act));
}

/// The rest of a long answer belongs to the person who asked, whoever the link is paired with by then.
#[test]
fn an_answer_never_goes_on_in_the_next_persons_chat() {
    let h = make_harness("next-person", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada private"), now));
    says(&h, "m_1", "the first half|the second half");
    let before = h.app.transport.sent.lock().unwrap().len();
    let link = h.link.clone();
    on_next_post(&h, move || {
        link.remove();
        let url = link.set_token(TokenInput::Single("tok_good".into())).link.unwrap().url;
        let code = url.split("start=").nth(1).unwrap();
        link.handle_message(incoming("user_2", "chat_2", "hello", Some(&format!("/start {code}")), now));
    });
    h.link.on_run_ended("m_1");
    let sent = sent_after(&h, before);
    assert_eq!(sent[0], ("chat_1".into(), "*Ada*\n\nthe first half".into()));
    assert_eq!(sent.len(), 2, "the first half and the new person's welcome: {sent:?}");
    assert!(sent[1].0 == "chat_2" && sent[1].1.starts_with("Paired with Locust"), "{sent:?}");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert!(!saved.to_string().contains("m_1"), "nor is it anything the new person can reply to");
}

/// The computer sleeps halfway: what was sent stays sent once, and the rest follows on the next line.
#[test]
fn the_rest_of_an_answer_follows_after_a_reconnect() {
    let h = make_harness("half-answer", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada long"), now));
    says(&h, "m_1", "one|two|three");
    let before = h.app.transport.sent.lock().unwrap().len();
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let sleeping = events.clone();
    on_next_post(&h, move || sleeping.reconnecting(crate::chat_sleep::test_gap()));
    h.link.on_run_ended("m_1");
    assert_eq!(sent_after(&h, before).len(), 1, "nothing is sent on a line that is being replaced");
    h.link.on_run_ended("m_1");
    events.connected();
    wait_for_sent(&h, before + 3);
    let words: Vec<String> = sent_after(&h, before).into_iter().map(|(_, text)| text).collect();
    assert_eq!(words, ["*Ada*\n\none", "two", "three"]);
}

/// Two turns ended during the sleep: told in the order they ended, and the next message goes on from the newer one.
#[test]
fn answers_that_waited_keep_their_order_and_the_newest_conversation() {
    let h = make_harness("two-answers", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q1", Some("/ada one"), now));
    h.link.handle_message(incoming("user_1", "chat_1", "q2", Some("/ada two"), now));
    says(&h, "m_1", "the older");
    says(&h, "m_2", "the newer");
    let before = h.app.transport.sent.lock().unwrap().len();
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(crate::chat_sleep::test_gap());
    // The newer turn ended first.
    h.link.on_run_ended("m_2");
    h.link.on_run_ended("m_1");
    events.connected();
    wait_for_sent(&h, before + 2);
    let words: Vec<String> = sent_after(&h, before).into_iter().map(|(_, text)| text).collect();
    assert_eq!(words, ["*Ada*\n\nthe newer", "*Ada*\n\nthe older"]);
    // Both are settled: a message now goes on from the newer turn.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.link.still_answering() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    h.link.handle_message(incoming("user_1", "chat_1", "q3", Some("/ada and then"), now));
    assert_eq!(h.started.lock().unwrap().last().unwrap().2.as_deref(), Some("m_2"));
}

/// A message that waited for another one's turn, while the person removed the link, starts nothing.
#[test]
fn a_message_that_waited_is_dropped_with_its_link() {
    let h = make_harness("waited", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    let turn = h.link.hold_turns();
    let (came, at_the_gate) = std::sync::mpsc::channel();
    let waiting = std::thread::spawn(move || {
        crate::chat_link::AT_THE_GATE.with(|hook| *hook.borrow_mut() = Some(Box::new(move || came.send(()).unwrap())));
        events.message(incoming("user_1", "chat_1", "w", Some("/ada go"), now));
    });
    at_the_gate.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    // Until it stands at the gate, so a look at the link taken too early is one taken before the link went.
    std::thread::sleep(std::time::Duration::from_millis(50));
    h.link.remove();
    let url = h.link.set_token(TokenInput::Single("tok_good".into())).link.unwrap().url;
    let code = url.split("start=").nth(1).unwrap().to_owned();
    h.link.pair_now(&incoming("user_1", "chat_1", "again", Some(&format!("/start {code}")), now));
    drop(turn);
    waiting.join().unwrap();
    assert!(h.started.lock().unwrap().is_empty(), "it came over the link that was removed");
    h.link.handle_message(incoming("user_1", "chat_1", "after", Some("/ada go"), now));
    assert_eq!(h.started.lock().unwrap().len(), 1, "the new link does start one");
}

/// Hours old, it neither starts anything nor decides where the next message goes, and it says only what is known.
#[test]
fn an_old_message_changes_nothing() {
    let h = make_harness("old-changes-nothing", two_mates());
    let opened = h.clock.load(Ordering::SeqCst);
    pair_chat(&h);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada hello"), opened));
    says(&h, "m_1", "hi");
    h.link.on_run_ended("m_1");
    h.clock.store(opened + 7_200_000, Ordering::SeqCst);
    let kept = || std::fs::read(h.dir.join("fake-chat.json")).unwrap();
    let before = kept();
    for (id, words) in [("o1", "/new"), ("o2", "/new start over"), ("o3", "/wren"), ("o4", "/wren do this"), ("o5", "just words")] {
        h.link.handle_message(incoming("user_1", "chat_1", id, Some(words), opened + 60_000));
        let said = h.app.transport.sent.lock().unwrap().last().unwrap().text.clone();
        assert!(said.starts_with("This arrived late (sent "), "{words}: {said}");
    }
    assert_eq!(kept(), before);
    assert_eq!(h.started.lock().unwrap().len(), 1);
    h.link.handle_message(incoming("user_1", "chat_1", "new", Some("go on"), opened + 7_200_000));
    let started = h.started.lock().unwrap().last().unwrap().clone();
    assert_eq!((started.0.as_str(), started.2.as_deref()), ("t_ada", Some("m_1")));
}

/// A card is edited in the chat it was sent to, whoever is paired by the time its answer has been saved.
#[test]
fn a_settled_card_is_edited_in_its_own_chat() {
    let h = make_harness("card-chat", two_mates());
    pair_chat(&h);
    h.link.settle_as_the_chat_changes("card_7", "chat_2");
    let edited = h.app.transport.edited.lock().unwrap();
    let last = edited.last().expect("the card says how it was answered");
    assert_eq!((last.place.as_str(), last.message_id.as_str()), ("chat_1", "card_7"));
}

/// A message is not taken while the place after it cannot be saved: the next Locust would start it a second time.
#[test]
fn a_message_whose_place_cannot_be_saved_waits() {
    let h = make_harness("place-refused", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    events.set_offset(41);
    let blocked = h.dir.join("fake-chat.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    assert!(!events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    assert!(h.started.lock().unwrap().is_empty());
    assert_eq!(events.offset(), Some(41), "it is asked for again");
    std::fs::remove_dir(&blocked).unwrap();
    assert!(events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    assert_eq!(h.started.lock().unwrap().len(), 1);
    assert_eq!(events.offset(), Some(42));
}

/// The organization turns chat off, and the link's own look sees it, while the next place is being written. What comes
/// back says when the link has stopped.
fn refused_while_writing(h: &Harness) -> std::sync::mpsc::Receiver<()> {
    let (link, refusal, looked) = (h.link.clone(), h.refusal.clone(), h.link.looking());
    let (done, stopped) = std::sync::mpsc::channel();
    crate::chat_link::WRITING_THE_PLACE.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
        *refusal.lock().unwrap() = Some("Disabled by org.".into());
        std::thread::spawn(move || {
            link.stop_as_refused(&looked);
            let _ = done.send(());
        });
        // Long enough for it to have stopped by now, if it were let.
        std::thread::sleep(std::time::Duration::from_millis(200));
    })));
    stopped
}

/// The same with a place that is saved: the message is not asked for again, so whoever sent it is told, not left waiting.
#[test]
fn a_message_taken_while_the_link_stops_is_answered() {
    let h = make_harness("place-saved-stopping", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    let before = h.app.transport.sent.lock().unwrap().len();
    let stopping = refused_while_writing(&h);
    assert!(events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    stopping.recv().unwrap();
    let words: Vec<String> = sent_after(&h, before).into_iter().map(|(_, text)| text).collect();
    assert_eq!(words, ["Disabled by org."]);
    assert!(h.started.lock().unwrap().is_empty());
    assert_eq!(events.offset(), None, "and then it stopped");
}

/// Locust lets the link go just before a message's place is looked at: neither the place nor the message is taken, so
/// the next look is given it again.
#[test]
fn a_message_whose_link_is_let_go_first_is_left_for_the_next_look() {
    let h = make_harness("place-let-go", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    events.set_offset(41);
    let link = h.link.clone();
    crate::chat_link::BEFORE_THE_PLACE.with(|hook| *hook.borrow_mut() = Some(Box::new(move || link.stop_transport())));
    assert!(events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    assert!(h.started.lock().unwrap().is_empty());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert_eq!(saved["offset"], 41);
}

/// The organization turns chat off while a place is being refused by the disk. On again, the message is still asked for.
#[test]
fn a_place_refused_while_the_link_stops_is_asked_for_again() {
    let h = make_harness("place-refused-stopping", two_mates());
    pair_chat(&h);
    let before = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    before.set_offset(41);
    let blocked = h.dir.join("fake-chat.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    let stopping = refused_while_writing(&h);
    assert!(!before.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    stopping.recv().unwrap();
    assert_eq!(before.offset(), None, "the old look is over");
    assert!(h.started.lock().unwrap().is_empty());

    std::fs::remove_dir(&blocked).unwrap();
    *h.refusal.lock().unwrap() = None;
    h.link.start_if_allowed();
    let after = h.app.events.lock().unwrap().clone().unwrap();
    assert_eq!(after.offset(), Some(41), "the message nobody took is asked for again");
    assert!(after.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    assert_eq!(h.started.lock().unwrap().len(), 1);
}

/// The link is let go while the disk refuses a place: the place it had is the one it keeps, also in what is saved next.
#[test]
fn a_place_refused_as_the_link_is_let_go_is_not_kept_in_memory() {
    let h = make_harness("place-refused-let-go", two_mates());
    pair_chat(&h);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    events.set_offset(41);
    let blocked = h.dir.join("fake-chat.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    let link = h.link.clone();
    crate::chat_link::WRITING_THE_PLACE.with(|hook| *hook.borrow_mut() = Some(Box::new(move || link.stop_transport())));
    assert!(!events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
    std::fs::remove_dir(&blocked).unwrap();
    h.link.set_alerts(true);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(h.dir.join("fake-chat.json")).unwrap()).unwrap();
    assert_eq!((&saved["offset"], &saved["alerts"]), (&serde_json::json!(41), &serde_json::json!(true)));
}

/// Chat is refused while a message is in hand, and by the time that is done the person has removed the link, or chat is
/// allowed again: the late stop leaves what it finds as it is.
#[test]
fn a_late_stop_leaves_a_removed_link_and_an_allowed_one_alone() {
    for removed in [true, false] {
        let h = make_harness("late-stop", two_mates());
        pair_chat(&h);
        let events = h.app.events.lock().unwrap().clone().unwrap();
        let now = h.clock.load(Ordering::SeqCst);
        let (link, refusal, looked) = (h.link.clone(), h.refusal.clone(), h.link.looking());
        let (done, stopped) = std::sync::mpsc::channel();
        crate::chat_link::BEFORE_THE_PLACE.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
            *refusal.lock().unwrap() = Some("Disabled by org.".into());
            let late = link.clone();
            std::thread::spawn(move || {
                let _ = done.send(late.stop_as_refused(&looked));
            });
            std::thread::sleep(std::time::Duration::from_millis(100));
            if removed {
                link.remove();
            } else {
                *refusal.lock().unwrap() = None;
            }
        })));
        assert!(events.message_at(incoming("user_1", "chat_1", "q", Some("/ada go"), now), 42));
        assert!(!stopped.recv().unwrap(), "removed: {removed}");
        assert_eq!(h.link.settings().message, None, "removed: {removed}");
        assert_eq!(events.offset(), (!removed).then_some(42));
        assert_eq!(h.started.lock().unwrap().len(), usize::from(!removed));
    }
}

/// Each good look at the chat asks for the answers that waited: a second look does not send past the first.
#[test]
fn a_second_look_does_not_send_a_later_answer_past_an_earlier_one() {
    let h = make_harness("one-drain", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q1", Some("/ada one"), now));
    h.link.handle_message(incoming("user_1", "chat_1", "q2", Some("/ada two"), now));
    says(&h, "m_1", "one|two");
    says(&h, "m_2", "later");
    let before = h.app.transport.sent.lock().unwrap().len();
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(crate::chat_sleep::test_gap());
    h.link.on_run_ended("m_1");
    h.link.on_run_ended("m_2");
    let again = events.clone();
    on_next_post(&h, move || {
        again.connected();
        // Long enough for that second look to have sent something, if it were let.
        std::thread::sleep(std::time::Duration::from_millis(200));
    });
    events.connected();
    wait_for_sent(&h, before + 3);
    let words: Vec<String> = sent_after(&h, before).into_iter().map(|(_, text)| text).collect();
    assert_eq!(words, ["*Ada*\n\none", "two", "*Ada*\n\nlater"]);
}

/// The person can reply to the first half of an answer while the second half is still on its way.
#[test]
fn each_part_of_an_answer_is_known_as_soon_as_it_is_sent() {
    let h = make_harness("part-receipts", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada long"), now));
    says(&h, "m_1", "one|two");
    let (file, transport) = (h.dir.join("fake-chat.json"), h.app.transport.clone());
    let answers = move || {
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        saved["answers"].as_array().map_or(0, Vec::len)
    };
    // The question is kept too: a reply to it goes on in the same conversation.
    assert_eq!(answers(), 1, "the question");
    let (told, seen) = std::sync::mpsc::channel();
    let at_the_second = answers.clone();
    on_next_post(&h, move || {
        *transport.during_post.lock().unwrap() = Some(Box::new(move || told.send(at_the_second()).unwrap()));
    });
    h.link.on_run_ended("m_1");
    assert_eq!(seen.try_recv().unwrap(), 2, "the first part, before the second went");
    assert_eq!(answers(), 3);
}

/// A delayed message sent after wake is not a message that came during sleep.
#[test]
fn a_late_message_sent_after_wake_is_described_as_late_not_asleep() {
    use std::time::{Duration, Instant, UNIX_EPOCH};
    let h = make_harness("late-after-wake", two_mates());
    pair_chat(&h);
    let opened = h.clock.load(Ordering::SeqCst);
    let start = Instant::now();
    let wall = UNIX_EPOCH + Duration::from_millis(opened);
    let mut check = crate::chat_sleep::SleepCheck::new(start, wall);
    let wake = opened + 7_201_000;
    let gap = check.observe(start + Duration::from_secs(1), UNIX_EPOCH + Duration::from_millis(wake))
        .expect("a real clock-gap sample");
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(gap);
    events.connected();
    let sent = wake + 1;
    h.clock.store(sent + crate::chat_apps::CHAT_STALE_MS + 1, Ordering::SeqCst);
    let before = h.app.transport.sent.lock().unwrap().len();
    events.message(incoming("user_1", "chat_1", "after-wake", Some("/ada delayed"), sent));
    assert_eq!(h.app.transport.sent.lock().unwrap().len(), before + 1);
    let words = h.app.transport.sent.lock().unwrap().last().unwrap().text.clone();
    assert!(words.starts_with("This arrived late (sent "), "{words}");
    assert!(words.ends_with("Send it again to start it now."));
    assert!(h.started.lock().unwrap().is_empty(), "there must be no automatic start");
}

#[test]
fn removing_a_link_drops_its_waiting_turn_ends() {
    let h = make_harness("remove-waiting-turn", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada first"), now));
    says(&h, "m_1", "completed reply");
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(crate::chat_sleep::test_gap());
    h.link.on_run_ended("m_1");
    assert_eq!(h.link.waiting_reply_counts_for_test(), (1, 0));
    h.link.remove();
    assert_eq!(h.link.waiting_reply_counts_for_test(), (0, 0),
        "a removed link must release its pending end records immediately");
}

#[test]
fn removing_a_link_releases_the_unsent_remainder_of_its_reply() {
    let h = make_harness("remove-unsent-remainder", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada long"), now));
    says(&h, "m_1", "the first part|the second part|the last part");
    let before = h.app.transport.sent.lock().unwrap().len();
    let events = h.app.events.lock().unwrap().clone().unwrap();
    on_next_post(&h, move || events.reconnecting(crate::chat_sleep::test_gap()));
    h.link.on_run_ended("m_1");
    assert_eq!(sent_after(&h, before).len(), 1);
    assert_eq!(h.link.waiting_reply_counts_for_test(), (0, 1));
    h.link.remove();
    assert_eq!(h.link.waiting_reply_counts_for_test(), (0, 0),
        "the removed pairing's unposted reply must not remain in memory");
}

#[test]
fn repeated_end_events_during_reconnect_keep_only_one_waiting_turn() {
    let h = make_harness("repeat-waiting-end", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada first"), now));
    says(&h, "m_1", "completed reply");
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(crate::chat_sleep::test_gap());
    for _ in 0..20 { h.link.on_run_ended("m_1"); }
    assert_eq!(h.link.waiting_reply_counts_for_test(), (1, 0),
        "repeated end notices of the same turn must not grow the pending queue");
}

#[test]
fn the_replaced_transport_cannot_change_the_new_links_offset_or_status() {
    let h = make_harness("replaced-transport", two_mates());
    pair_chat(&h);
    let old = h.app.events.lock().unwrap().clone().unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    h.link.remove();
    let url = h.link.set_token(TokenInput::Single("tok_good".into())).link.unwrap().url;
    let code = url.split("start=").nth(1).unwrap().to_owned();
    h.link.pair_now(&incoming("user_1", "chat_1", "again", Some(&format!("/start {code}")), now));
    let new = h.app.events.lock().unwrap().clone().unwrap();
    new.connected();
    assert!(h.link.settings().connected);
    new.set_offset(10);
    assert_eq!(new.offset(), Some(10));
    old.set_offset(999);
    assert_eq!(new.offset(), Some(10), "a late old transport must not advance the new connection");
    old.reconnecting(crate::chat_sleep::test_gap());
    assert!(h.link.settings().connected, "a late old transport is not the new link reconnecting");
}

#[test]
fn the_received_offset_is_saved_before_work_is_admitted() {
    let h = make_harness("offset-before-admission", two_mates());
    pair_chat(&h);
    let file = h.dir.join("fake-chat.json");
    let now = h.clock.load(Ordering::SeqCst);
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.set_offset(5);
    let saved = |p: &std::path::Path| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).unwrap()).unwrap();
    assert_eq!(saved(&file)["offset"], 5);
    let at_admission = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = at_admission.clone();
    let during_file = file.clone();
    *h.during_start.lock().unwrap() = Some(Box::new(move |_| {
        *seen.lock().unwrap() = Some(saved(&during_file)["offset"].clone());
    }));
    events.message_at(incoming("user_1", "chat_1", "new-offset", Some("/ada do this"), now), 6);
    assert_eq!(h.started.lock().unwrap().len(), 1);
    assert_eq!(*at_admission.lock().unwrap(), Some(json!(6)),
        "the admitted operation must not precede its saved receive offset");
    assert_eq!(saved(&file)["offset"], 6);
}

#[test]
fn reconnect_leaves_a_pending_end_with_the_caller_already_settling_it() {
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let h = make_harness("reconnect-held-end", two_mates());
    pair_chat(&h);
    let now = h.clock.load(Ordering::SeqCst);
    h.link.handle_message(incoming("user_1", "chat_1", "q", Some("/ada do this"), now));
    assert_eq!(h.started.lock().unwrap().len(), 1);
    says(&h, "m_1", "a completed answer");
    let before = h.app.transport.sent.lock().unwrap().len();
    let events = h.app.events.lock().unwrap().clone().unwrap();
    events.reconnecting(crate::chat_sleep::test_gap());

    let (waiting, arrived) = channel();
    let (release, released) = channel();
    let link = h.link.clone();
    let owner = std::thread::spawn(move || {
        crate::chat_link::AN_END_HANDLED.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                waiting.send(()).unwrap();
                let _ = released.recv();
            }));
        });
        link.on_run_ended("m_1");
    });
    arrived.recv_timeout(Duration::from_secs(5)).expect("real end has reached its settlement boundary");
    let queued = h.link.waiting_reply_counts_for_test();
    let settling = h.link.still_answering();
    let sent_while_held = h.app.transport.sent.lock().unwrap().len();

    let (flushed, finished) = channel();
    crate::chat_link::WAITING_LOOKED_AT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || { flushed.send(()).unwrap(); }));
    });
    events.connected();
    let flush_result = finished.recv_timeout(Duration::from_secs(5));
    release.send(()).unwrap();
    owner.join().unwrap();

    assert_eq!(queued, (1, 0), "the held end is actually waiting");
    assert!(settling, "the original caller still owns settlement");
    assert_eq!(sent_while_held, before, "no answer was posted during the disconnection");
    flush_result.expect("the real reconnect worker finished while the owner was held");
    assert_eq!(sent_after(&h, before), [(String::from("chat_1"), String::from("*Ada*\n\na completed answer"))],
        "reconnect may not consume a pending end before its owner can retry");
    assert_eq!(h.link.waiting_reply_counts_for_test(), (0, 0));
    assert!(!h.link.still_answering());
    assert_eq!(h.started.lock().unwrap().len(), 1);
}

//! three-placements.test.ts, part 3: what arrived from a teammate is attributed, not explained. Drawn headless through
//! `cards_for_mission`, the card the thread shows under the turn a message reached.
use super::*;
use locust_core::peer_thread::Message;
use rune::{Env, Runtime};

fn message(id: &str, direction: &str, from: (&str, &str), to: (&str, &str), text: &str) -> Message {
    Message {
        message_id: id.into(),
        direction: direction.into(),
        from_id: from.0.into(),
        from_name: from.1.into(),
        from_mission: (direction == "received").then(|| "m_yurt_own".to_owned()),
        to_id: to.0.into(),
        to_name: to.1.into(),
        text: Some(text.into()),
        posted_at: String::new(),
    }
}

const ME: (&str, &str) = ("tm_codec", "You");
const YURT: (&str, &str) = ("tm_yurt", "Yurt");

/// A back-and-forth: two from Yurt, one answered.
fn exchange() -> Vec<Message> {
    vec![
        message("w1", "received", YURT, ME, "Can you look at the parser?"),
        message("w2", "sent", ME, YURT, "Looking now."),
        message("w3", "received", YURT, ME, "Thanks, the failing case is in tests/parse.rs."),
    ]
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().children(cards_for_mission(s, "tm_codec", "m_mine", &exchange(), &Palette::new(true)))
}

fn state() -> State {
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm_yurt".into(), name: "Yurt".into(), role: "Reviewer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.recent.push(ConversationRow { id: "m_yurt_own".into(), teammate: "Yurt".into(), title: "Parser review".into(), started_by: "native".into(), state: "completed".into(), updated: "2026-11-18T10:00:00Z".into() });
    s.peer_thread_open.insert("m_mine:tm_yurt".into(), true);
    s
}

fn drawn() -> Runtime<State> {
    let mut rt = Runtime::new(state(), view, (900.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.or(e.label)).collect()
}

#[test]
fn says_the_teammate_sent_it_rather_than_naming_them_and_stopping() {
    let rt = drawn();
    let words = texts(&rt);
    assert!(words.iter().any(|w| w == "Yurt sent"), "got {words:?}");
    // PeerThread.tsx:161–165,190–212: the header carries the bare peer name,
    // but a message author still says "sent".
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("peer-author") && e.text.as_deref() == Some("Yurt")),
        "never the bare name over a message");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("peer-header-name") && e.text.as_deref() == Some("Yurt")),
        "the header names the peer alongside their face");
}

#[test]
fn offers_the_senders_own_conversation_once_in_the_header() {
    let rt = drawn();
    let links: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("peer-open-sender-")))
        .collect();
    assert_eq!(links.len(), 1, "once per card, however many messages it holds");
    let header = rt.presented("peer-toggle-m_mine:tm_yurt").expect("the card's header").0;
    assert!((links[0].rect[1] - header[1]).abs() < header[3], "in the header, not under a message");
}

#[test]
fn beside_another_conversation_it_offers_no_button_that_would_do_nothing() {
    fn beside(s: &State, _: &mut Cx<State>) -> El {
        let side = crate::beside::BesideFiles::drawn(s, &crate::BesideState { mission_id: "m_mine".into(), ..Default::default() }, None);
        col().w_full().children(cards_beside(s, "tm_codec", "m_mine", &exchange(), &Palette::new(true), &side))
    }
    let mut s = state();
    s.peer_thread_open.insert("beside/m_mine//m_mine:tm_yurt".into(), true);
    let mut rt = Runtime::new(s, beside, (900.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(texts(&rt).iter().any(|words| words == "Looking now."), "the messages are there");
    assert!(rt.find("peer-open-sender-m_mine-tm_yurt").is_none());
}

#[test]
fn never_claims_there_is_more_which_is_the_comparison_it_cannot_make() {
    let rt = drawn();
    let words = texts(&rt).join(" ").to_lowercase();
    for claim in ["full reply", "said more", "longer than", "only part"] {
        assert!(!words.contains(claim), "{claim:?} in {words}");
    }
}

#[test]
fn reaches_the_sender_by_their_own_mission_which_the_store_always_had() {
    let mut rt = drawn();
    let (x, y) = rt.find("peer-open-sender-m_mine-tm_yurt").expect("the link to Yurt's conversation");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(
        rt.state.conversations.get("tm_yurt").and_then(|c| c.conversation_id.as_deref()),
        Some("m_yurt_own"),
        "the sender's own conversation, by the mission the message came from"
    );
}

// case: PeerThread.tsx:88–97,159–177,190–212 — exact order and origin name, real expanded state, clay fallback.
#[test]
fn peer_header_names_the_face_then_uses_the_author_hue_and_expanded_state() {
    let mut s = state();
    s.looks.insert("tm_yurt".into(), locust_core::native::FaceLook { hue: "blue".into(), ..Default::default() });
    // A stale look from a teammate removed from the roster is not authority.
    s.looks.insert("tm_codec".into(), locust_core::native::FaceLook { hue: "lime".into(), ..Default::default() });
    let mut rt = Runtime::new(s, view, (900.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let l = crate::look::controls::Look::new(true);
    let elements = rt.elements();
    let get = |key| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let toggle = get("peer-toggle-m_mine:tm_yurt");
    assert_eq!((toggle.role, toggle.expanded, toggle.focusable), ("button", Some(true), true));
    let direction = get("peer-direction");
    let face = get("peer-header-face");
    let name = get("peer-header-name");
    assert!(direction.rect[0] < face.rect[0] && face.rect[0] < name.rect[0]);
    assert_eq!(direction.text.as_deref(), Some("3 messages with"));
    assert_eq!((name.text.as_deref(), name.text_color), (Some("Yurt"), Some(l.c("blue-text"))));
    assert_eq!(elements.iter().filter(|e| e.key.as_deref() == Some("peer-message-face")).count(), 3);
    let authored: Vec<_> = elements.iter().filter(|e| e.key.as_deref() == Some("peer-author"))
        .map(|e| (e.text.as_deref(), e.text_color)).collect();
    assert_eq!(authored, [
        (Some("Yurt sent"), Some(l.c("blue-text"))),
        (Some("You sent"), Some(l.c("clay-text"))),
        (Some("Yurt sent"), Some(l.c("blue-text"))),
    ]);
    assert_eq!(get("peer-open-sender-m_mine-tm_yurt").label.as_deref(), Some("Open Yurt's conversation"));
    let (x, y) = rt.find("peer-toggle-m_mine:tm_yurt").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let elements = rt.elements();
    let changed = elements.iter().find(|e| e.key.as_deref() == Some("peer-toggle-m_mine:tm_yurt")).unwrap();
    assert_eq!(changed.expanded, Some(false));
    assert!(elements.iter().all(|e| e.key.as_deref() != Some("peer-message-face") || e.exiting));
}

// case: PeerThread.tsx:116–149 — a minute is enough to show age and the newest received message without an ID does not erase the valid origin.
#[test]
fn peer_age_starts_at_a_minute_and_origin_skips_a_newer_message_without_an_id() {
    fn pane(s: &State, _: &mut Cx<State>) -> El {
        let mut group = exchange();
        group[0].posted_at = "2026-08-31T14:59:00Z".into();
        group[2].from_mission = None;
        if s.demo { group.truncate(1); }
        let now = chrono::DateTime::parse_from_rfc3339("2026-08-31T15:00:00Z").unwrap().timestamp();
        col().w_full().children(cards_for_mission_at(s, "tm_codec", "m_mine", &group, &Palette::new(true), now))
    }
    let mut s = State::default();
    s.demo = true;
    let mut rt = Runtime::new(s, pane, (950., 700.), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("peer-age") && e.text.as_deref() == Some("sent 1 minute ago")));
    let now = chrono::DateTime::parse_from_rfc3339("2026-08-31T15:00:00Z").unwrap().timestamp();
    assert_eq!(waited_label("2026-08-31T14:59:01Z", now), None);
    rt.update(|s, _| s.demo = false);
    rt.frame(0.016);
    assert!(rt.find("peer-age").is_none());
    assert!(rt.find("peer-open-sender-m_mine-tm_yurt").is_some(), "pick the preceding received message's conversation");
}

// case: PeerThread.tsx:159–177,219–225 — Tab and Enter work on the disclosure, only a linked bubble gets the exact help.
#[test]
fn the_peer_disclosure_accepts_tab_and_enter_and_only_the_linked_message_has_reach_help() {
    let mut rt = drawn();
    rt.set_tab_visits_controls(true);
    rt.update(|s, _| {
        s.ledger_summaries.insert("m_received".into(), ledger::Summary {
            mission_id: "m_received".into(), peer_links: vec![ledger::PeerLink {
                direction: "received".into(), message_id: "w2".into(),
                peer_teammate_id: "tm_yurt".into(), occurred_at: String::new(),
            }], ..Default::default()
        });
    });
    rt.frame(0.016);
    let elements = rt.elements();
    let linked = elements.iter().find(|e| e.text.as_deref() == Some("Looking now.")).unwrap();
    assert_eq!((linked.role, linked.help.as_deref()), ("button", Some("Open the conversation this message reached")));
    let unlinked = elements.iter().find(|e| e.text.as_deref() == Some("Can you look at the parser?")).unwrap();
    assert_eq!(unlinked.help, None);
    rt.key(Key::Tab.into());
    rt.frame(0.016);
    let focus = rt.elements().into_iter().find(|e| e.focused).unwrap();
    assert_eq!((focus.key.as_deref(), focus.expanded), (Some("peer-toggle-m_mine:tm_yurt"), Some(true)));
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    let focus = rt.elements().into_iter().find(|e| e.focused).unwrap();
    assert_eq!((focus.key.as_deref(), focus.expanded), (Some("peer-toggle-m_mine:tm_yurt"), Some(false)));
}

#[test]
fn job233_peer_exchange_draws_the_recorded_prose_and_the_missing_words_differently() {
    let mut rt=Box::new(Runtime::new(state(),|s,_|{
        let mut msgs=exchange();
        msgs[1].text=None;
        col().w_full().children(cards_for_mission(s,"tm_codec","m_mine",&msgs,&Palette::new(true)))
    },(900.,700.),Env::new(true,1.0)));
    rt.frame(0.016);
    let elements=rt.elements();
    let bubble=elements.iter().find(|e|e.key.as_deref()==Some("peer-bubble-w1")).unwrap();
    let look=crate::look::controls::Look::of(&Palette::new(true));
    assert_eq!(bubble.fill,look.c("bg-bubble-peer"));
    assert_eq!(bubble.radius,look.t.px("radius-card"));
    let missing=elements.iter().find(|e|e.key.as_deref()==Some("peer-bubble-w2")).unwrap();
    assert_eq!(bubble.text_style.unwrap().family,type_::prose(&rt.state.settings_panel.settings.reply_size).family);
    assert_eq!(missing.text_color,Some(look.c("text-muted")));
    assert!(missing.text_style.unwrap().italic);
    assert!(bubble.rect[3]>=bubble.text_style.unwrap().line_px()+look.t.px("space-5")*2.0-0.5);
}

//! PeerThread.tsx ported from Electron (main 3f8b2e0b2), the 9 rows of the redraw audit's PeerThread: no card around an
//! exchange, a centred toggle with the peer's face and their name in their hue, "sent <when>" on a single old message,
//! the snippet's width and ink, the origin as a bare link under the toggle, each message as a bubble beside its
//! author's face, and "<name> sent" in the author's hue. Drawn headless through `cards_for_mission`, the card the
//! thread shows under the turn a message reached, and read off the frame. Sizes and colours are read from `shell.css`
//! (each rule read here is the same at 3f8b2e0b2) and the tokens.
use super::*;
use crate::look::controls::Look;
use locust_core::peer_thread::Message;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.rfind(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> String {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim().to_owned())
        .unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn px(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

fn ink(l: &Look, v: &str) -> Color {
    l.c(token(v))
}

/// One part of `padding: a b`, in points.
fn pad(l: &Look, selector: &str, index: usize) -> f32 {
    let all = decl(selector, "padding");
    let parts: Vec<&str> = all.split_whitespace().collect();
    px(l, parts[index.min(parts.len() - 1)])
}

/// Colours are kept linear, where two dark tones a few steps apart in sRGB differ by under 0.002, so the match is
/// near exact.
fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4 && (a.a - b.a).abs() < 1e-4
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn wide(drawn: f32, advance: f32) -> bool {
    drawn >= advance - 0.01 && drawn < advance + 1.0
}

const NOW: &str = "2026-11-18T12:00:00Z";

fn message(id: &str, direction: &str, from: (&str, &str), to: (&str, &str), text: Option<&str>, at: &str) -> Message {
    Message {
        message_id: id.into(),
        direction: direction.into(),
        from_id: from.0.into(),
        from_name: from.1.into(),
        from_mission: (direction == "received").then(|| "m_yurt_own".to_owned()),
        to_id: to.0.into(),
        to_name: to.1.into(),
        text: text.map(str::to_owned),
        posted_at: at.into(),
    }
}

const ME: (&str, &str) = ("tm_codec", "You");
const YURT: (&str, &str) = ("tm_yurt", "Yurt");

fn back_and_forth() -> Vec<Message> {
    vec![
        message("w1", "received", YURT, ME, Some("Can you look at the parser?"), NOW),
        message("w2", "sent", ME, YURT, Some("Looking now."), NOW),
        message("w3", "received", YURT, ME, None, NOW),
    ]
}

thread_local! {
    static MESSAGES: std::cell::RefCell<Vec<Message>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let msgs = MESSAGES.with(|m| m.borrow().clone());
    col().w_full().padding(40.0).children(cards_for_mission(s, "tm_codec", "m_mine", &msgs, &Palette::new(true)))
}

fn state(open: Option<bool>) -> State {
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm_yurt".into(), name: "Yurt".into(), role: "Reviewer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.teammates.push(Teammate { id: "tm_codec".into(), name: "You".into(), role: "Builder".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.looks.insert("tm_yurt".into(), locust_core::native::FaceLook { hue: "blue".into(), ..Default::default() });
    s.looks.insert("tm_codec".into(), locust_core::native::FaceLook { hue: "violet".into(), ..Default::default() });
    s.recent.push(ConversationRow { id: "m_yurt_own".into(), teammate: "Yurt".into(), title: "Parser review".into(), started_by: "native".into(), state: "completed".into(), updated: "2026-11-18T10:00:00Z".into() });
    if let Some(open) = open {
        s.peer_thread_open.insert("m_mine:tm_yurt".into(), open);
    }
    s
}

fn window(s: State, msgs: Vec<Message>) -> Runtime<State> {
    MESSAGES.with(|m| *m.borrow_mut() = msgs);
    TEST_NOW.with(|n| n.set(Some(chrono::DateTime::parse_from_rfc3339(NOW).unwrap().with_timezone(&chrono::Utc))));
    let mut rt = Runtime::new(s, view, (900.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    shown(rt).iter().any(|e| e.key.as_deref() == Some(key))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn point_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(rt);
}

const TOGGLE: &str = "peer-toggle-m_mine:tm_yurt";

#[test]
fn an_exchange_is_no_card_its_toggle_centred_and_ten_above_what_follows() {
    let l = Look::new(true);
    let rt = window(state(Some(true)), back_and_forth());
    let exchange = info(&rt, "peer-thread-m_mine-tm_yurt");
    // `.lc-peer` (shell.css:15492-15496): a column with no box, 10 between its parts.
    assert_eq!(exchange.fill.a, 0.0);
    assert_eq!(exchange.border_width, 0.0);
    let toggle = info(&rt, TOGGLE).rect;
    // `.lc-peer__toggle { align-self: center }` (:15499).
    assert!(near(toggle[0] + toggle[2] / 2.0, exchange.rect[0] + exchange.rect[2] / 2.0), "{toggle:?} {:?}", exchange.rect);
    let origin = info(&rt, "peer-open-sender-m_mine-tm_yurt").rect;
    assert!(near(origin[1] - (toggle[1] + toggle[3]), px(&l, &decl(".lc-peer", "gap"))), "{toggle:?} {origin:?}");
}

#[test]
fn the_toggle_is_a_quiet_pill_of_thirteen_that_wears_chip_ground_once_open() {
    let l = Look::new(true);
    let mut rt = window(state(Some(false)), back_and_forth());
    let toggle = info(&rt, TOGGLE);
    // `.lc-peer__toggle` (shell.css:15498-15512): 5 by 11, corners of 8, no ground, the description size, muted.
    assert_eq!(toggle.fill.a, 0.0);
    assert!(near(toggle.radius, px(&l, &decl(".lc-peer__toggle", "border-radius"))));
    let words = info(&rt, "peer-pill-words-m_mine:tm_yurt");
    assert_eq!(words.text.as_deref(), Some("3 messages with Yurt"));
    assert!(near(words.rect[0] - toggle.rect[0], pad(&l, ".lc-peer__toggle", 1)), "{:?} {:?}", words.rect, toggle.rect);
    // 5 above and below: the pill is at least the words and both paddings tall, the words centred in it.
    assert!(toggle.rect[3] >= words.rect[3] + 2.0 * pad(&l, ".lc-peer__toggle", 0) - 0.5, "{:?} {:?}", words.rect, toggle.rect);
    assert!(near(words.rect[1] - toggle.rect[1], (toggle.rect[3] - words.rect[3]) / 2.0), "{:?} {:?}", words.rect, toggle.rect);
    let size = px(&l, &decl(".lc-peer__toggle", "font-size"));
    assert!(wide(words.rect[2], rune::text::advance("3 messages with Yurt", rune::TextStyle { size, ..l.ty.body })), "{}", words.rect[2]);
    assert!(same(words.text_color.unwrap(), ink(&l, &decl(".lc-peer__toggle", "color"))));
    // Under the pointer: text-secondary on the hover surface (`.lc-peer__toggle:hover`, :15514-15517).
    point_at(&mut rt, TOGGLE);
    assert!(same(info(&rt, "peer-pill-words-m_mine:tm_yurt").text_color.unwrap(), ink(&l, &decl(".lc-peer__toggle:hover", "color"))));
    assert!(info(&rt, TOGGLE).hover > 0.99);
    // Pressed open: `.lc-peer.is-open .lc-peer__toggle` (:15519-15521), the chip ground.
    press(&mut rt, TOGGLE);
    assert_eq!(rt.state.peer_thread_open.get("m_mine:tm_yurt"), Some(&true));
    assert!(same(info(&rt, TOGGLE).fill, ink(&l, &decl(".lc-peer.is-open .lc-peer__toggle", "background"))));
    assert!(has(&rt, "peer-message-w1"));
}

#[test]
fn the_toggle_shows_the_peers_face_at_twenty_beside_the_words() {
    let l = Look::new(true);
    let rt = window(state(Some(true)), back_and_forth());
    let words = info(&rt, "peer-pill-words-m_mine:tm_yurt").rect;
    let face = info(&rt, "peer-pill-face-m_mine:tm_yurt").rect;
    // `BOT_SIZE.peerToggle` (botSizes.ts:39): 20, `.lc-peer__toggle`'s 7 from the words (shell.css:15502). Electron puts
    // it between the count words and the name (PeerThread.tsx:167-168); here it follows the name, because the name is
    // drawn inside the toggle's one text so that no bare "Yurt" stands on its own (peer_thread_tests.rs,
    // three-placements.test.ts). The order is left, and said in the round's report.
    assert!(near(face[2], 20.0), "{face:?}");
    assert!(near(face[0] - (words[0] + words[2]), px(&l, &decl(".lc-peer__toggle", "gap"))), "{words:?} {face:?}");
}

#[test]
fn a_name_wears_its_hue_where_the_page_has_a_rule_for_it() {
    let l = Look::new(true);
    // `.lc-peer__name.is-<hue>` / `.lc-peer__author.is-<hue>` (shell.css:15550-15573).
    for hue in ["lime", "blue", "violet", "clay"] {
        let want = ink(&l, &decl(&format!(".lc-peer__name.is-{hue},\n.lc-peer__author.is-{hue}"), "color"));
        assert!(same(hue_ink(&l, hue).unwrap(), want), "{hue}");
    }
    assert!(!SHELL.contains(".lc-peer__name.is-teal"));
    assert_eq!(hue_ink(&l, "teal"), None, "no rule: the ink around it");
    // PeerThread.tsx:91: a teammate no longer on the roster is clay.
    let s = state(None);
    assert_eq!(hue_of(&s, "tm_gone"), "clay");
    assert_eq!(hue_of(&s, "tm_yurt"), "blue");
}

#[test]
fn a_single_old_message_says_when_it_was_sent_and_a_fresh_one_says_nothing() {
    let l = Look::new(true);
    let old = vec![message("w1", "received", YURT, ME, Some("The schema needs a second index."), "2026-11-18T09:00:00Z")];
    let rt = window(state(None), old);
    let when = info(&rt, "peer-when-m_mine:tm_yurt");
    // PeerThread.tsx:130-134, :169; `.lc-peer__when` (shell.css:19256-19259): mono caption, muted.
    assert_eq!(when.text.as_deref(), Some("sent 3 hours ago"));
    assert!(same(when.text_color.unwrap(), ink(&l, &decl(".lc-peer__when", "color"))));
    let size = px(&l, &decl(".lc-peer__when", "font-size"));
    assert!(wide(when.rect[2], rune::text::advance("sent 3 hours ago", rune::TextStyle { size, ..l.ty.mono })));
    let fresh = vec![message("w1", "received", YURT, ME, Some("Now."), "2026-11-18T11:59:50Z")];
    assert!(!has(&window(state(None), fresh), "peer-when-m_mine:tm_yurt"), "under a minute is 'just now', unsaid");
    assert!(!has(&window(state(Some(true)), back_and_forth()), "peer-when-m_mine:tm_yurt"), "only for a single message");
    // Nor on each message's author line any more.
    let rt = window(state(Some(true)), back_and_forth());
    assert_eq!(info(&rt, "peer-author-w1").text.as_deref(), Some("Yurt sent"));
}

#[test]
fn the_closed_snippet_is_at_most_forty_two_characters_wide_muted_at_eighty_five() {
    let l = Look::new(true);
    let long = "The parser drops the last token when a line ends in a comment, and the test only covers the happy path.";
    let rt = window(state(Some(false)), vec![message("w1", "received", YURT, ME, Some(long), "2026-11-18T09:00:00Z")]);
    let snippet = info(&rt, "peer-snippet-m_mine:tm_yurt");
    // `.lc-peer__snippet` (shell.css:15532-15539): `max-width: 42ch`, muted, `opacity: 0.85`.
    let ch: f32 = decl(".lc-peer__snippet", "max-width").trim_end_matches("ch").parse().unwrap();
    let size = px(&l, &decl(".lc-peer__toggle", "font-size"));
    let zero = rune::text::advance("0", rune::TextStyle { size, ..l.ty.body });
    assert!(snippet.rect[2] <= ch * zero + 0.5, "{} > {}", snippet.rect[2], ch * zero);
    assert!(near(snippet.opacity * 100.0, decl(".lc-peer__snippet", "opacity").parse::<f32>().unwrap() * 100.0), "{}", snippet.opacity);
    assert!(same(snippet.text_color.unwrap(), ink(&l, &decl(".lc-peer__snippet", "color"))));
}

#[test]
fn the_origin_is_a_bare_mono_link_under_the_toggle_that_opens_the_senders_conversation() {
    let l = Look::new(true);
    let mut rt = window(state(Some(true)), back_and_forth());
    let origin = info(&rt, "peer-open-sender-m_mine-tm_yurt");
    let exchange = info(&rt, "peer-thread-m_mine-tm_yurt").rect;
    assert_eq!(origin.text.as_deref(), Some("Open Yurt's conversation ↗"));
    // `.lc-peer__origin` (shell.css:19240-19250): no box, mono at the label size, muted, 6 in from the left.
    assert_eq!(origin.fill.a, 0.0);
    assert_eq!(origin.border_width, 0.0);
    let margin = decl(".lc-peer__origin", "margin");
    let parts: Vec<&str> = margin.split_whitespace().collect();
    assert!(near(origin.rect[0] - exchange[0], px(&l, parts[3])), "{:?} {exchange:?}", origin.rect);
    let size = px(&l, &decl(".lc-peer__origin", "font-size"));
    assert!(wide(origin.rect[2], rune::text::advance("Open Yurt's conversation ↗", rune::TextStyle { size, ..l.ty.mono })), "{}", origin.rect[2]);
    assert!(same(origin.text_color.unwrap(), ink(&l, &decl(".lc-peer__origin", "color"))));
    // 4 above what follows (`margin: 0 0 var(--lc-space-2) …`), then the column's 10.
    let first = info(&rt, "peer-message-w1").rect;
    assert!(near(first[1] - (origin.rect[1] + origin.rect[3]), px(&l, parts[2]) + px(&l, &decl(".lc-peer", "gap"))));
    point_at(&mut rt, "peer-open-sender-m_mine-tm_yurt");
    assert!(same(info(&rt, "peer-open-sender-m_mine-tm_yurt").text_color.unwrap(), ink(&l, &decl(".lc-peer__origin:hover", "color"))));
    press(&mut rt, "peer-open-sender-m_mine-tm_yurt");
    assert!(
        rt.state.conversations.values().any(|c| c.conversation_id.as_deref() == Some("m_yurt_own")),
        "opened the sender's own conversation"
    );
}

#[test]
fn each_message_is_a_bubble_beside_its_authors_face() {
    let l = Look::new(true);
    let rt = window(state(Some(true)), back_and_forth());
    let row = info(&rt, "peer-message-w1").rect;
    let face = info(&rt, "peer-face-w1").rect;
    let bubble = info(&rt, "peer-bubble-w1");
    // `BOT_SIZE.peerOrigin` (botSizes.ts:37): 26, at the row's start; `.lc-peer__message` (shell.css:15575-15579): 10
    // to the body, at the top.
    assert!(near(face[2], 26.0) && near(face[0], row[0]) && near(face[1], row[1]), "{face:?} {row:?}");
    let author = info(&rt, "peer-author-w1").rect;
    assert!(near(author[0] - (face[0] + face[2]), px(&l, &decl(".lc-peer__message", "gap"))), "{face:?} {author:?}");
    // `.lc-peer__bubble` (:15619-15627): 12 by 16, the card's corners on the peer bubble ground.
    assert!(same(bubble.fill, ink(&l, &decl(".lc-peer__bubble", "background"))));
    assert!(near(bubble.radius, px(&l, &decl(".lc-peer__bubble", "border-radius"))));
    let words = shown(&rt).into_iter().find(|e| e.text.as_deref() == Some("Can you look at the parser?")).unwrap();
    assert!(near(words.rect[0] - bubble.rect[0], pad(&l, ".lc-peer__bubble", 1)), "{:?} {:?}", words.rect, bubble.rect);
    assert!(near(words.rect[1] - bubble.rect[1], pad(&l, ".lc-peer__bubble", 0)), "{:?} {:?}", words.rect, bubble.rect);
    // The words at the size around them, the body's 13.5 (`--lc-text-body`, tokens.css:500); `--lc-font-prose` is
    // Anthropic Sans, not bundled (type_.rs:79), so the window's sans.
    let prose = crate::look::type_::BODY_INHERITED;
    assert!(wide(words.rect[2], rune::text::advance("Can you look at the parser?", prose)), "{:?}", words.rect);
    // A long one wraps inside its bubble rather than running past it.
    let long = "The parser drops the last token when a line ends in a comment, and the test only covers the happy path, so nothing caught it until the release build.";
    let rt_long = window(state(Some(true)), vec![message("w1", "received", YURT, ME, Some(long), NOW), message("w2", "sent", ME, YURT, Some("Ok."), NOW)]);
    let (b, w) = (info(&rt_long, "peer-bubble-w1").rect, shown(&rt_long).into_iter().find(|e| e.text.as_deref() == Some(long)).unwrap().rect);
    assert!(w[0] + w[2] <= b[0] + b[2] - pad(&l, ".lc-peer__bubble", 1) + 0.5 && w[3] > 2.0 * prose.size, "{w:?} {b:?}");
    // A message no longer there is said in muted ink (`.is-missing`, :15629-15632).
    let missing = shown(&rt).into_iter().find(|e| e.text.as_deref() == Some("This message is no longer in the workroom.")).unwrap();
    assert!(same(missing.text_color.unwrap(), ink(&l, &decl(".lc-peer__bubble.is-missing", "color"))));
}

#[test]
fn who_sent_each_is_eleven_and_a_half_four_above_its_bubble() {
    let l = Look::new(true);
    let rt = window(state(Some(true)), back_and_forth());
    let author = info(&rt, "peer-author-w1");
    let bubble = info(&rt, "peer-bubble-w1").rect;
    // `.lc-peer__author` (shell.css:15586-15589): 11.5, 4 above the bubble, in the author's hue (Yurt's blue).
    let size = px(&l, &decl(".lc-peer__author", "font-size"));
    assert!(wide(author.rect[2], rune::text::advance("Yurt sent", rune::TextStyle { size, ..l.ty.body })), "{}", author.rect[2]);
    assert!(near(bubble[1] - (author.rect[1] + author.rect[3]), px(&l, &decl(".lc-peer__author", "margin-bottom"))));
    assert!(same(author.text_color.unwrap(), hue_ink(&l, "blue").unwrap()));
    assert!(same(info(&rt, "peer-author-w2").text_color.unwrap(), hue_ink(&l, "violet").unwrap()), "your own in your hue");
}

#[test]
fn a_message_that_reached_a_conversation_is_the_way_to_it() {
    let l = Look::new(true);
    let mut s = state(Some(true));
    let summary = locust_core::ledger::Summary {
        mission_id: "m_reached".into(),
        peer_links: vec![locust_core::ledger::PeerLink { direction: "received".into(), message_id: "w2".into(), peer_teammate_id: "tm_codec".into(), occurred_at: NOW.into() }],
        ..Default::default()
    };
    s.ledger_summaries.insert("m_reached".into(), summary);
    s.recent.push(ConversationRow { id: "m_reached".into(), teammate: "Yurt".into(), title: "Reached".into(), started_by: "native".into(), state: "completed".into(), updated: NOW.into() });
    let mut rt = window(s, back_and_forth());
    let bubble = info(&rt, "peer-bubble-w2");
    // PeerThread.tsx:221-227: a button that says where it goes on hover.
    assert_eq!(bubble.role, "button");
    assert_eq!(bubble.help.as_deref(), Some("Open the conversation this message reached"));
    // A bubble that is a button takes `font: inherit` (`.lc-peer__bubble.is-link`, shell.css:17958-17966): the body's
    // 13.5.
    let words = shown(&rt).into_iter().find(|e| e.text.as_deref() == Some("Looking now.")).unwrap();
    assert!(wide(words.rect[2], rune::text::advance("Looking now.", crate::look::type_::BODY_INHERITED)), "{:?}", words.rect);
    point_at(&mut rt, "peer-bubble-w2");
    // `.lc-peer__bubble.is-link:hover` (shell.css:17968-17972): the hover edge.
    let hovered = ".lc-peer__bubble.is-link:hover,\n.lc-peer__bubble.is-link:focus-visible";
    assert!(same(info(&rt, "peer-bubble-w2").border, ink(&l, &decl(hovered, "border-color"))));
    assert!(info(&rt, "peer-bubble-w2").hover > 0.99, "it lifts under the pointer");
    press(&mut rt, "peer-bubble-w2");
    assert_eq!(
        rt.state.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()),
        Some("m_reached"),
        "opened the conversation it reached"
    );
}

//! Electron has no geometry or event test for these layouts. Check the actual mounted card against its CSS,
//! and exercise the pointer after the active conversation changes but before the window draws again.
use super::*;
use rune::{Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const DOC: &str = "https://docs.google.com/document/d/abcdef/edit";
const REPLY: &str = "[Launch notes](https://docs.google.com/document/d/abcdef/edit)";
const PAIR: &str = "[Launch notes](https://docs.google.com/document/d/abcdef/edit)\n\nhttps://docs.google.com/spreadsheets/d/second/edit";
const OTHER: &str = "https://docs.google.com/spreadsheets/d/second/edit";

fn element(runtime: &Runtime<State>, key: &str) -> rune::ElementInfo {
    runtime.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn card_fixture(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().key("published-fixture").children(cards(s, PAIR, &Palette::new(true)))
}

fn draw_pair(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, card_fixture, (width, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn close_to(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.5, "{actual} ( expected {expected} )");
}

#[test]
fn published_cards_fit_the_reply_with_the_css_border_gutters_and_ink() {
    assert!(SHELL.contains(".lc-published {\n  display: flex;\n  flex-direction: column;\n  gap: var(--lc-space-2);\n  margin-top: var(--lc-space-3);\n  max-width: 560px;"));
    assert!(SHELL.contains("padding: 10px 12px;\n  border: 1px solid var(--lc-border-hairline);\n  border-radius: var(--lc-radius-control);\n  background: var(--lc-bg-raised);"));
    let mut rt = draw_pair(State::default(), 640.0);
    let tokens = crate::look::tokens(true);
    let root = element(&rt, "published-fixture");
    let list = element(&rt, "published");
    let first = element(&rt, "published-0");
    let second = element(&rt, "published-1");
    let mark = element(&rt, "published-mark");
    let title = element(&rt, "published-title");
    let desc = element(&rt, "published-description");
    let open = element(&rt, "published-open");
    close_to(list.rect[2], 560.0);
    close_to(list.rect[1] - root.rect[1], 6.0);
    close_to(first.rect[2], list.rect[2]);
    close_to(second.rect[1] - first.rect[1] - first.rect[3], 4.0);
    close_to(first.radius, 7.0);
    close_to(first.border_width, 1.0);
    assert_eq!(first.fill, tokens.color("bg-raised"));
    assert_eq!(first.border, tokens.color("border-hairline"));
    close_to(mark.rect[0] - first.rect[0], 13.0);
    close_to(title.rect[0] - mark.rect[0] - mark.rect[2], 8.0);
    close_to(first.rect[0] + first.rect[2] - open.rect[0] - open.rect[2], 13.0);
    close_to(title.rect[1] - first.rect[1], 11.0);
    close_to(title.rect[3], 13.5 * 1.55);
    close_to(desc.rect[1] - title.rect[1] - title.rect[3], 0.0);
    assert_eq!(title.text_color, Some(tokens.color("text-primary")));
    assert_eq!(desc.text_color, Some(tokens.color("text-muted")));
    assert_eq!(open.text_color, Some(tokens.color("text-secondary")));
    assert!(first.focusable);
    let (x, y) = rt.find("published-0").expect("a mounted card");
    rt.pointer_move(x, y);
    for _ in 0..30 { rt.frame(0.016); }
    assert_eq!(element(&rt, "published-0").border, tokens.color("border-strong"));
    let narrow = draw_pair(State::default(), 170.0);
    let desc = element(&narrow, "published-description");
    close_to(desc.rect[3], 13.0 * 1.55);
    assert!(desc.rect[0] + desc.rect[2] <= element(&narrow, "published-open").rect[0]);
}

#[test]
fn a_refusal_sits_only_below_the_link_that_refused_it() {
    assert!(SHELL.contains(".lc-link__refusal {\n  margin-left: 0.4em;\n  font-size: 0.86em;\n  color: var(--lc-amber-text);"));
    let mut s = State::default();
    // Own handler's refusal uses Electron main/index.ts:6458's success/failure result, not a rejected IPC promise.
    s.link_refusal = Some((DOC.into(), "Your browser could not be opened.".into()));
    let rt = draw_pair(s, 640.0);
    let first = element(&rt, "published-0");
    let refused = element(&rt, "published-refusal");
    let second = element(&rt, "published-1");
    let wrapper = element(&rt, &format!("published-item-{DOC}"));
    assert!(refused.path.starts_with(&format!("{}/", wrapper.path)));
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some("published-refusal")).count(), 1);
    assert_eq!(refused.role, "status");
    assert_eq!(refused.text.as_deref(), Some("Your browser could not be opened."));
    close_to(refused.rect[0] - first.rect[0], 13.5 * 0.86 * 0.4);
    close_to(refused.rect[1] - first.rect[1] - first.rect[3], 2.0);
    close_to(second.rect[1] - refused.rect[1] - refused.rect[3], 4.0);
    assert_eq!(refused.text_color, Some(crate::look::tokens(true).color("amber-text")));
}

fn real_reply(s: &State, _: &mut Cx<State>) -> El {
    let current = if crate::selected_conversation(s).and_then(|(_, c)| c.conversation_id.as_deref()) == Some("m_second") {
        OTHER
    } else { REPLY };
    crate::reply_actions::reply_in_thread(s, current, false, true, &Palette::new(true))
}

fn real_thread() -> Runtime<State> {
    let mut s = State::default();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    s.teammates.push(Teammate {
        id: "tm_notes".into(), name: "Notes".into(), role: String::new(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.conversations.entry("tm_notes".into()).or_default().conversation_id = Some("m_first".into());
    let mut rt = Runtime::new(s, real_reply, (800.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn a_drawn_published_link_checks_its_conversation_again_on_release() {
    // Prove this exact pointer sequence would open the drawn card if the conversation stayed put.
    let mut control = real_thread();
    let (x, y) = control.find("published-0").unwrap();
    control.pointer_move(x, y);
    control.pointer_down(x, y);
    assert!(control.pressing());
    control.pointer_up(x, y);
    control.frame(0.0);
    assert_eq!(control.state.opened_links, [DOC]);

    let mut rt = real_thread();
    let (x, y) = rt.find("published-0").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing());
    // Change the real conversation, without replacing the previously drawn control.
    rt.state.conversations.get_mut("tm_notes").unwrap().conversation_id = Some("m_second".into());
    // PublishedCards.tsx:28–53: full readable name, with the raw URL only as help.
    assert_eq!(element(&rt, "published-0").label.as_deref(), Some("Launch notes Google Doc · docs.google.com Open"));
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.opened_links.is_empty());
}

#[test]
fn the_same_reply_index_does_not_retarget_a_pointer_press_after_redraw() {
    let mut rt = real_thread();
    let old = element(&rt, "published-0").path;
    let (x, y) = rt.find("published-0").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing());
    rt.update(|s, _| { s.conversations.get_mut("tm_notes").unwrap().conversation_id = Some("m_second".into()); });
    rt.frame(0.0);
    assert_ne!(element(&rt, "published-0").path, old);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.opened_links.is_empty(), "the held press belongs only to the old URL");
}

#[test]
fn a_published_card_gets_its_open_control_only_once_the_reply_is_whole() {
    fn draw(s: &State, _: &mut Cx<State>) -> El {
        crate::reply_actions::reply_in_thread(s, REPLY, s.demo, true, &Palette::new(true))
    }
    let mut s = State { demo: true, ..State::default() };
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    let mut rt = Runtime::new(s, draw, (800.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("published").is_none(), "the still-changing reply has no published controls");
    rt.update(|s, _| { s.demo = false; });
    rt.frame(0.0);
    let card = element(&rt, "published-0");
    // PublishedCards.tsx:28–53: the three readable spans name the mounted button.
    assert_eq!(card.label.as_deref(), Some("Launch notes Google Doc · docs.google.com Open"));
}

// case: PublishedCards.tsx:28–53 — title then kind and host then Open, while the title attribute gives the URL.
#[test]
fn published_buttons_name_each_items_readable_contents_and_keep_the_url_as_help() {
    let rt = draw_pair(State::default(), 640.0);
    let first = element(&rt, "published-0");
    let next = element(&rt, "published-1");
    assert_eq!((first.role, first.label.as_deref(), first.help.as_deref()), (
        "button", Some("Launch notes Google Doc · docs.google.com Open"), Some(DOC)
    ));
    assert_eq!((next.role, next.label.as_deref(), next.help.as_deref()), (
        "button", Some("Google Sheet Google Sheet · docs.google.com Open"), Some(OTHER)
    ));
    assert!(rt.accessibility_tree().nodes.iter().all(|(_, node)| node.author_id() != Some("published-mark")),
        "the decorative file mark is not a separate accessibility stop");
}

#[test]
fn job242_published_card_keeps_its_detection_while_other_replies_fill_the_cache() {
    const HOT: &str = "[Kept local report](https://docs.google.com/document/d/job242_kept_report/edit)";
    fn hot_view(s: &State, _: &mut Cx<State>) -> El {
        col().children(cards(s, HOT, &Palette::new(true)))
    }
    let mut mounted = Runtime::new(State::default(), hot_view, (640.0, 240.0), Env::new(true, 1.0));
    mounted.frame(0.0);
    assert_eq!(element(&mounted, "published-title").text.as_deref(), Some("Kept local report"));
    for index in 0..260 {
        let another = format!("[Report {index}](https://docs.google.com/document/d/job242_other_{index}/edit)");
        assert!(cards(&mounted.state, &another, &Palette::new(true)).is_some());
        let before_hot = FINDS.with(|n| n.get());
        assert!(cards(&mounted.state, HOT, &Palette::new(true)).is_some());
        assert_eq!(FINDS.with(|n| n.get()), before_hot,
            "the still-visible card re-ran its link detector after reply {index}");
    }
    // Real mounted card is the same words and link, not a synthetic cache key.
    let before_hot = FINDS.with(|n| n.get());
    let mut mounted = Runtime::new(State::default(), hot_view, (640.0, 240.0), Env::new(true, 1.0));
    mounted.frame(0.0);
    assert_eq!(element(&mounted, "published-title").text.as_deref(), Some("Kept local report"));
    assert_eq!(FINDS.with(|n| n.get()), before_hot);
}

/// The kept answers hold 256 replies. The ones that name no address take none of those places.
#[test]
fn replies_that_name_nothing_do_not_push_out_the_ones_that_do() {
    const KEPT: &str = "[Quiet report](https://docs.google.com/document/d/quiet_replies_report/edit)";
    let s = State::default();
    let p = Palette::new(true);
    assert!(cards(&s, KEPT, &p).is_some());
    let before = FINDS.with(|n| n.get());
    for index in 0..300 {
        assert!(cards(&s, &format!("Step {index} is done, nothing to open."), &p).is_none());
    }
    assert!(cards(&s, KEPT, &p).is_some());
    assert_eq!(FINDS.with(|n| n.get()), before);
}

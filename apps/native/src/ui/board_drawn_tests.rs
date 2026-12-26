//! Electron's `a-board-of-conversations.test.tsx` through the window's Board (`board_view`): the recent rows the
//! sidebar holds, the asks the approval cards made, and the conversations still to look at. Expected words are
//! Electron's, written out.
use super::*;

fn wren() -> Teammate {
    Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None }
}

fn ago(minutes: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(minutes)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn conversation(id: &str, title: &str, state: &str, minutes_ago: i64) -> ConversationRow {
    ConversationRow { id: id.into(), teammate: "Wren".into(), title: title.into(), started_by: "the person".into(), state: state.into(), updated: ago(minutes_ago) }
}

/// The Board drawn over `rows`: (every word top to bottom, every element).
fn board(rows: Vec<ConversationRow>, prep: impl FnOnce(&mut State)) -> (Vec<String>, Vec<rune::ElementInfo>) {
    let mut s = State::default();
    s.teammates = vec![wren()];
    s.recent = rows;
    crate::pages::show(&mut s, crate::pages::Page::Board);
    prep(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| board_view(s, &Palette::new(true)), (1200.0, 3000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    (els.iter().filter_map(|e| e.text.clone()).collect(), els)
}

// case: draws each column with its count, and each card with its face, title and state
#[test]
fn the_board_draws_columns_with_counts_and_cards_with_face_title_and_state() {
    let rows = vec![
        conversation("asks", "Rename the invoices", "running", 2),
        conversation("live", "Fix the cart total", "running", 10),
        conversation("ended", "Write the brief", "completed", 30),
        conversation("old", "Yesterday", "completed", 25 * 60),
    ];
    let (words, els) = board(rows, |s| {
        s.home.asks.insert("asks".into(), BoardAsk { approval_id: "ask_1".into(), kind: "question".into(), command: None, where_: None, shown: std::time::Instant::now() });
        s.home.waiting_for.insert("asks".into(), "Run a command: git mv invoices old-invoices".into());
        s.home.to_look_at.insert("ended".into());
    });
    // Row 8: a column is titled in the section-label voice, as Electron's `.lc-boardsection` title is (notes/PAGES-NOTES.md, Row 41).
    // shell.css:25930–25952 overrides the old uppercase; BoardScreen.tsx:289–294 keeps the original title.
    for title in ["Needs you", "Working", "Ready to look at", "Done"] {
        assert!(words.iter().any(|w| w == title), "{title}: {words:?}");
    }
    assert!(words.iter().any(|w| w == "1 waiting on you · 1 working"), "{words:?}");
    assert!(els.iter().any(|e| e.key.as_deref() == Some("board-column/needs-you")), "the Needs you column");
    // Each column with its count.
    let count = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone());
    assert_eq!(count("board-needs-you-count").as_deref(), Some("1"));
    assert_eq!(count("board-working-count").as_deref(), Some("1"));
    assert_eq!(count("board-to-look-at-count").as_deref(), Some("1"));
    assert_eq!(count("board-done-count").as_deref(), Some("1"));
    // BoardScreen.tsx:198–202: inspect the combined accessible facts and each actual span separately.
    let meta = |id: &str| els.iter().find(|e| e.key.as_deref() == Some(&format!("board-card-meta-{id}"))).and_then(|e| e.label.as_deref()).unwrap();
    assert_eq!(meta("asks"), "Wren · Run a command: git mv invoices old-invoices");
    assert!(words.iter().any(|w| w == "Rename the invoices"), "{words:?}");
    assert_eq!(meta("live"), "Wren · working");
    assert!(meta("ended").starts_with("Wren · finished · "), "{words:?}");
    // The owner's face and name on its cards.
    assert!(els.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("bot") && k.contains("tm_wren"))), "Wren's face");
    // A card the column order puts first: the one waiting.
    let at = |title: &str| words.iter().position(|w| w == title).unwrap_or(usize::MAX);
    assert!(at("Rename the invoices") < at("Fix the cart total"), "{words:?}");
}

// case: says it is quiet, and lists what is done, when nothing needs the person (control)
#[test]
fn a_quiet_board_says_so_and_still_lists_what_is_done() {
    let (words, _) = board(vec![conversation("old", "Yesterday", "completed", 25 * 60)], |_| {});
    assert!(words.iter().any(|w| w == "all quiet"), "{words:?}");
    assert!(words.iter().any(|w| w.starts_with("Nothing is waiting on you and nothing is running.")), "{words:?}");
    assert!(!words.iter().any(|w| w == "Needs you"), "{words:?}");
    assert!(!words.iter().any(|w| w == "Working"), "{words:?}");
    assert!(words.iter().any(|w| w == "Yesterday"), "{words:?}");
}

#[test]
fn job231_unowned_board_card_has_the_small_placeholder_and_body_title() {
    let mut unowned = conversation("unowned", "A finished reply", "completed", 30);
    unowned.teammate.clear();
    let mut s = State::default();
    s.recent.push(unowned);
    crate::pages::show(&mut s, crate::pages::Page::Board);
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| board_view(s, &Palette::new(true)), (1200.0, 900.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    let els = rt.elements();
    let key = |name: &str| els.iter().find(|e| e.key.as_deref() == Some(name)).unwrap();
    let title = key("board-card-title-unowned");
    assert_eq!(title.text_style.unwrap().size, 13.5);
    let nobody = key("board-nobody-unowned");
    assert_eq!([nobody.rect[2], nobody.rect[3]], [16.0, 16.0]);
    assert_eq!(nobody.border_width, 1.0);
    assert_eq!(nobody.radius, 4.0);
    let seat = &els[nobody.parent.unwrap()];
    assert_eq!([seat.rect[2], seat.rect[3]], [20.0, 20.0]);
    assert_eq!(nobody.rect[0] - seat.rect[0], 2.0);
    assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_DASHED &&
        i.rect.iter().zip(nobody.rect).all(|(a,b)| (*a-b).abs()<0.6)), "actual painted dashed placeholder");
}

#[test]
fn job231_board_wait_action_grows_to_hold_words_in_a_narrow_card() {
    let mut rt = Box::new(rune::Runtime::new(false, |_,_| {
        let l = crate::look::controls::Look::new(true);
        col().child(col().w(112.0).child(crate::conversation_board::wait_card(&l,
            "waiting-card".into(), text("Waiting"), vec![], vec![
                crate::conversation_board::wait_boxed(&l, "Change it first").key("reply")
                    .on_press(|held: &mut bool| *held = true),
                crate::conversation_board::wait_boxed(&l, "Dismiss").key("dismiss")
            ])))
    }, (280.0, 400.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    let els = rt.elements();
    let entry = |key| els.iter().find(|e| e.key.as_deref()==Some(key)).unwrap();
    let reply = entry("reply");
    let dismiss = entry("dismiss");
    let card = entry("waiting-card");
    assert!(reply.rect[3] >= 32.0 && dismiss.rect[3] >= 32.0);
    assert!(reply.rect[3] > 32.0, "the long label can grow instead of clipping");
    assert!(dismiss.rect[1] >= reply.rect[1]+reply.rect[3]);
    assert!(reply.rect[0]+reply.rect[2] <= card.rect[0]+card.rect[2]+0.5);
    let (x,y) = rt.find("reply").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.0);
    assert!(rt.state);
}

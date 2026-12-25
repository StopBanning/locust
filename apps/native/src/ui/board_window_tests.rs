//! Row 8: the window's Board (`board_view`) is built from the pieces Electron's Board is made of
//! (`conversation_board::board_header`, `board_columns`, `board_column`, `conv_card`; notes/PAGES-NOTES.md "Row 41",
//! `BoardScreen.tsx`, shell.css `.lc-teamboard`, `.lc-convcard`). Before, the window drew a "Close" button, the meta
//! mid-header, one full-width column of three-line rows, and Scout's own runs in Done. Drawn headless, as the window draws it.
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

fn ask(id: &str, command: Option<&str>) -> BoardAsk {
    BoardAsk { approval_id: format!("ap_{id}"), kind: if command.is_some() { "command".into() } else { "question".into() }, command: command.map(str::to_owned), where_: None, shown: std::time::Instant::now() - std::time::Duration::from_secs(5) }
}

fn state(rows: Vec<ConversationRow>, prep: impl FnOnce(&mut State)) -> State {
    let mut s = State::default();
    s.teammates = vec![wren()];
    s.recent = rows;
    crate::pages::show(&mut s, crate::pages::Page::Board);
    prep(&mut s);
    s
}

fn runtime(s: State, width: f32) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| board_view(s, &Palette::new(true)), (width, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn elements(rt: &rune::Runtime<State>) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn rect(all: &[rune::ElementInfo], key: &str) -> [f32; 4] {
    all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}: {:?}", all.iter().filter_map(|e| e.key.clone()).filter(|k| k.starts_with("board")).collect::<Vec<_>>()))
}

fn words(all: &[rune::ElementInfo], key: &str) -> Option<String> {
    all.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone())
}

fn busy_board() -> State {
    state(
        vec![
            conversation("asks", "Rename the invoices", "running", 2),
            conversation("live", "Fix the cart total", "running", 10),
            conversation("ended", "Write the brief", "completed", 30),
            conversation("old", "Yesterday", "completed", 25 * 60),
        ],
        |s| {
            s.home.asks.insert("asks".into(), ask("asks", Some("git mv invoices old-invoices")));
            s.home.to_look_at.insert("ended".into());
        },
    )
}

#[test]
fn the_header_is_board_with_its_meta_right_beside_it_and_no_close() {
    let all = elements(&runtime(busy_board(), 1400.0));
    assert_eq!(words(&all, "board-title").as_deref(), Some("Board"));
    assert_eq!(words(&all, "board-meta").as_deref(), Some("1 waiting on you · 1 working"));
    let (title, meta) = (rect(&all, "board-title"), rect(&all, "board-meta"));
    let gap = meta[0] - (title[0] + title[2]);
    assert!((0.0..=24.0).contains(&gap), "the meta sits beside the title: {gap}");
    assert!(!all.iter().any(|e| e.text.as_deref() == Some("Close")), "Electron's Board has no Close");
}

#[test]
fn the_header_stays_while_the_columns_scroll() {
    let all = elements(&runtime(busy_board(), 1400.0));
    let (header, columns) = (rect(&all, "board-header"), rect(&all, "board-columns"));
    assert!(columns[1] >= header[1] + header[3] - 1.0, "the columns start under the header: {header:?} {columns:?}");
}

#[test]
fn the_columns_stand_side_by_side_tops_aligned() {
    let all = elements(&runtime(busy_board(), 1400.0));
    let cols: Vec<[f32; 4]> = ["needs-you", "working", "to-look-at", "done"].iter().map(|c| rect(&all, &format!("board-column/{c}"))).collect();
    for pair in cols.windows(2) {
        assert!(pair[1][0] > pair[0][0] + pair[0][2] - 1.0, "left to right: {cols:?}");
        assert!((pair[1][1] - pair[0][1]).abs() < 1.0, "tops aligned: {cols:?}");
    }
    assert!((cols[0][2] - 256.0).abs() < 1.0, "a column is 256 wide: {cols:?}");
}

#[test]
fn a_card_is_two_lines_beside_a_face_of_twenty_who_and_state_on_the_second() {
    let all = elements(&runtime(busy_board(), 1400.0));
    let card = rect(&all, "board-card-ended");
    assert_eq!(words(&all, "board-card-title-ended").as_deref(), Some("Write the brief"));
    // BoardScreen.tsx:198–202: separate owner and state spans, on one line.
    assert_eq!(words(&all, "board-card-meta-who-ended").as_deref(), Some("Wren"));
    let state = words(&all, "board-card-meta-state-ended").unwrap();
    assert!(state.starts_with("finished · "), "{state}");
    let owner = rect(&all, "board-card-meta-who-ended");
    let fact = rect(&all, "board-card-meta-state-ended");
    assert!(owner[0] < fact[0] && (owner[1] - fact[1]).abs() < 1.0);
    assert!(card[3] <= 72.0 && card[2] <= 260.0, "a two-line card in a column, not a full-width row: {card:?}");
    let face = all.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("bot") && k.contains("tm_wren")) && e.rect[1] >= card[1] && e.rect[1] <= card[1] + card[3]).expect("Wren's face on her card");
    assert!((face.rect[2] - 20.0).abs() < 1.0, "a face of 20: {:?}", face.rect);
}

#[test]
fn runs_electron_never_lists_are_not_on_the_board() {
    // Scout's and a judge's runs the sidebar already leaves out; a question on the side and a panel's own run (a commit
    // message, a walk through) it does not, and the Board must (App.tsx:2016 `isHiddenRun`, :8250).
    let kinds = [("scouts", "scout"), ("judged", "judge"), ("aside", "side"), ("commit", "commit-draft"), ("walk", "walkthrough")];
    let mut rows = vec![conversation("mine", "Fix the cart total", "completed", 90)];
    rows.extend(kinds.iter().map(|(id, _)| conversation(id, &format!("Run {id}"), "completed", 80)));
    let s = state(rows, |s| {
        for (id, kind) in kinds {
            s.ledger_summaries.insert(id.into(), locust_core::ledger::Summary { started_by_kind: Some(kind.into()), ..Default::default() });
        }
    });
    let all = elements(&runtime(s, 1400.0));
    assert!(all.iter().any(|e| e.key.as_deref() == Some("board-card-mine")));
    for (id, kind) in kinds {
        assert!(!all.iter().any(|e| e.key.as_deref() == Some(format!("board-card-{id}").as_str())), "a {kind} run is left out");
    }
    assert_eq!(words(&all, "board-done-count").as_deref(), Some("1"), "and not counted");
}

#[test]
fn a_request_and_its_buttons_are_one_card_with_its_conversation() {
    // BoardScreen.tsx:153-182 `.lc-boardwait`; shell.css:12055-12130.
    let all = elements(&runtime(busy_board(), 1400.0));
    let l = crate::look::controls::Look::new(true);
    let find = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let card = find("board-request-ap_asks");
    assert_eq!((card.fill, card.border, card.border_width), (l.c("bg-raised"), l.c("amber-tint"), 1.0));
    let open = find("board-card-asks");
    assert_eq!(open.border_width, 0.0, "the conversation has no box of its own inside the card");
    let inside = |r: [f32; 4]| r[0] >= card.rect[0] + 17.0 - 0.5 && r[0] + r[2] <= card.rect[0] + card.rect[2] - 17.0 + 0.5
        && r[1] >= card.rect[1] + 13.0 - 0.5 && r[1] + r[3] <= card.rect[1] + card.rect[3] - 13.0 + 0.5;
    let command = find("board-command-box-ap_asks");
    let (allow, deny) = (find("board-allow-asks"), find("board-deny-asks"));
    for part in [open, command, allow, deny] {
        assert!(inside(part.rect), "{:?} sits inside {:?}", part.key, card.rect);
    }
    assert!((command.rect[1] - open.rect[1] - open.rect[3] - l.t.px("space-4")).abs() < 0.6);
    assert_eq!(command.fill, l.c("bg-terminal"));
    assert_eq!((allow.rect[3], deny.rect[3]), (32.0, 32.0));
    assert!(allow.rect[1] >= command.rect[1] + command.rect[3], "the answers come after what it asks");
    assert_eq!(allow.fill, l.c("primary-bg"), "Allow once is the filled button");
    assert_eq!(allow.label.as_deref(), Some("Allow Wren to run this once"));
    assert_eq!(deny.label.as_deref(), Some("Deny Wren this command"));
    assert_eq!(words(&all, "board-card-meta-state-asks").as_deref(), Some("wants to run"));
    // That Allow once answers the request is `request_answered_on_board_tests`, on this same view.
}

#[test]
fn pressing_a_card_opens_its_conversation_and_clears_its_dot() {
    let mut rt = runtime(busy_board(), 1400.0);
    let (x, y) = rt.find("board-card-ended").expect("the card is a press");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("ended"));
    assert!(!rt.state.home.to_look_at.contains("ended"));
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Board));
}

#[test]
fn a_narrow_window_wraps_the_columns_onto_a_new_line() {
    let wide = elements(&runtime(busy_board(), 1400.0));
    let narrow = elements(&runtime(busy_board(), 560.0));
    assert!((rect(&wide, "board-column/working")[1] - rect(&wide, "board-column/needs-you")[1]).abs() < 1.0);
    assert!(rect(&narrow, "board-column/working")[1] > rect(&narrow, "board-column/needs-you")[1] + 10.0, "wrapped under, not squeezed");
}

fn posted_room(id: &str, name: &str, post_missions: &[&[(&str, &str)]]) -> locust_core::room_store::PublicRoom {
    use locust_core::room_store::{PublicRoom, RoomPost};
    PublicRoom {
        room_id: id.into(),
        name: name.into(),
        teammate_ids: vec!["tm_wren".into(), "tm_booty".into()],
        created_at: ago(60),
        posts: post_missions.iter().enumerate().map(|(i, missions)| RoomPost {
            post_id: format!("{id}-post-{i}"),
            text: format!("Post {i}"),
            at: ago(50 - i as i64),
            missions: missions.iter().map(|(mate, id)| (mate.to_string(), id.to_string())).collect(),
            queued: Vec::new(),
            starting: Vec::new(),
            refused: Default::default(),
            to: Vec::new(),
        }).collect(),
        tasks: Vec::new(),
    }
}

fn has_card(all: &[rune::ElementInfo], mission_id: &str) -> bool {
    let key = format!("board-card-{mission_id}");
    all.iter().any(|el| el.key.as_deref() == Some(key.as_str()))
}

// case: Board leaves room answers out before making its columns (App.tsx:9547-9552; BoardScreen.tsx:120,263-268; conversationBoard.ts:104-117; conversationList.ts:249-272)
#[test]
fn job181_a48_folds_every_rooms_posts_and_answers_before_making_board_columns() {
    let s = state(
        vec![
            conversation("solo-live", "Working alone", "running", 6),
            conversation("solo-done", "Finished alone", "completed", 7),
            conversation("solo-review", "Ready alone", "completed", 8),
            conversation("room-a", "First answer", "running", 5),
            conversation("room-b", "Second answer", "running", 4),
            conversation("room-c", "New post's answer", "completed", 3),
            conversation("room-d", "Another room's answer", "completed", 2),
        ],
        |s| {
            s.rooms.rooms = vec![
                posted_room("first", "Release", &[&[("tm_wren", "room-a"), ("tm_booty", "room-b")], &[("tm_wren", "room-c")]]),
                posted_room("second", "Maintenance", &[&[("tm_wren", "room-d")]]),
            ];
            s.home.asks.insert("room-b".into(), ask("room-b", None));
            s.home.to_look_at.extend(["room-d".to_owned(), "solo-review".to_owned()]);
        },
    );
    let all = elements(&runtime(s, 1219.0));
    let drawn = ["solo-live", "solo-done", "solo-review", "room-a", "room-b", "room-c", "room-d"]
        .into_iter().filter(|id| has_card(&all, id)).collect::<Vec<_>>();
    assert_eq!(drawn, ["solo-live", "solo-done", "solo-review"], "only ordinary conversations are Board cards; roster membership alone doesn't hide one");
    assert_eq!(words(&all, "board-meta").as_deref(), Some("1 working"));
    assert!(!all.iter().any(|el| el.key.as_deref() == Some("board-column/needs-you")), "a room approval isn't a Board conversation");
    for column in ["working", "done", "to-look-at"] {
        assert_eq!(words(&all, &format!("board-{column}-count")).as_deref(), Some("1"), "{column}");
    }
}

// case: Board folds a room answer found by an earlier turn (conversationList.ts:249-263; conversationBoard.ts:110-115)
#[test]
fn job181_a48_a_follow_up_to_a_room_answer_is_not_a_separate_board_conversation() {
    let s = state(
        vec![
            conversation("room-answer", "Answer in Release", "completed", 3),
            conversation("room-follow-up", "Follow-up in Release", "running", 2),
            conversation("ordinary", "Done by itself", "completed", 4),
        ],
        |s| {
            s.rooms.rooms = vec![posted_room("release", "Release", &[&[("tm_wren", "room-answer")]])];
            s.ledger_summaries.insert("room-follow-up".into(), locust_core::ledger::Summary {
                parent: Some("room-answer".into()),
                ..Default::default()
            });
        },
    );
    let all = elements(&runtime(s, 1219.0));
    assert!(!has_card(&all, "room-follow-up"));
    assert!(has_card(&all, "ordinary"));
    assert_eq!(words(&all, "board-meta").as_deref(), Some("all quiet"));
    assert!(!all.iter().any(|el| el.key.as_deref() == Some("board-column/working")));
}

// case: A quiet Board still lists Done from the unsectioned missions (BoardScreen.tsx:266-271,303-330)
#[test]
fn job181_a48_a_completed_room_answer_stays_in_the_quiet_board_fallback() {
    let s = state(vec![conversation("room-answer", "Answer in Release", "completed", 3)], |s| {
        s.rooms.rooms = vec![posted_room("release", "Release", &[&[("tm_wren", "room-answer")]])];
    });
    let all = elements(&runtime(s, 1219.0));
    assert_eq!(words(&all, "board-meta").as_deref(), Some("all quiet"));
    assert_eq!(words(&all, "board-done-count").as_deref(), Some("1"));
    assert!(has_card(&all, "room-answer"), "BoardScreen's quiet fallback does not use the sectioned members");
}

fn job182_a47_window(rows: Vec<ConversationRow>, height: f32, dark: bool) -> Vec<rune::ElementInfo> {
    let mut s = state(rows, |_| {});
    s.appearance = Some(dark);
    s.reduced_motion.set(true);
    let mut rt = rune::Runtime::new(s, crate::view, (1219.0, height), rune::Env::new(dark, 1.0));
    rt.frame(0.0);
    rt.frame(0.01);
    rt.frame(0.02);
    elements(&rt)
}

fn job182_a47_part<'a>(all: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    all.iter().find(|el| el.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn job182_a47_near(a: f32, b: f32) {
    assert!((a - b).abs() <= 0.6, "{a} != {b}");
}

// case: An empty Board says so in its centered empty treatment (BoardScreen.tsx:309-316; shell.css:11564-11601,11666-11671)
#[test]
fn job182_a47_empty_board_centres_the_columns_tile_and_its_words() {
    for (dark, height) in [(true, 800.0), (false, 960.0)] {
        let all = job182_a47_window(vec![], height, dark);
        let p = Palette::new(dark);
        let l = crate::look::controls::Look::new(p.dark);
        let scroll = rect(&all, "board-scroll");
        let header = rect(&all, "board-header");
        let block = rect(&all, "board-empty");
        let tile = job182_a47_part(&all, "board-empty-tile");
        let icon = rect(&all, "board-empty-columns");
        let title = job182_a47_part(&all, "board-empty-title");
        let description = job182_a47_part(&all, "board-empty-description");
        assert_eq!(words(&all, "board-meta").as_deref(), Some("all quiet"));
        assert_eq!(title.text.as_deref(), Some("Your board is clear"));
        assert_eq!(description.text.as_deref(), Some(BOARD_CLEAR_LINE));
        assert!(!all.iter().any(|el| el.key.as_deref() == Some("board-column/done")));
        let middle = |r: [f32; 4]| r[0] + r[2] / 2.0;
        for part in [block, tile.rect, icon, title.rect, description.rect] {
            job182_a47_near(middle(part), middle(scroll));
        }
        job182_a47_near(scroll[1] - header[1] - header[3], l.t.px("space-3"));
        job182_a47_near(block[1] - scroll[1], 14.0 + height * 0.14);
        job182_a47_near(block[2], 440.0);
        job182_a47_near(description.rect[2], 440.0 - 2.0 * l.t.px("space-6"));
        assert_eq!((tile.rect[2], tile.rect[3], tile.radius), (44.0, 44.0, 12.0));
        assert_eq!((icon[2], icon[3]), (18.0, 18.0));
        assert_eq!((tile.fill, tile.border, tile.border_width), (l.c("chip-bg"), l.c("border-hairline"), 1.0));
        assert_eq!(title.text_color, Some(l.c("text-name")));
        assert_eq!(description.text_color, Some(l.c("text-muted")));
        job182_a47_near(title.rect[1] - tile.rect[1] - tile.rect[3], l.t.px("space-2") + l.t.px("space-3"));
        job182_a47_near(title.rect[3], 15.0 * type_::LEADING);
        job182_a47_near(description.rect[1] - title.rect[1] - title.rect[3], l.t.px("space-3"));
    }
}

// case: A Done-only Board uses its note before the column rather than the empty block (BoardScreen.tsx:317-330; shell.css:11605-11612)
#[test]
fn job182_a47_done_only_board_leads_with_the_inline_columns_note() {
    let rows = (0..14).map(|i| conversation(&format!("done-{i}"), &format!("Done conversation {i}"), "completed", i)).collect();
    let all = job182_a47_window(rows, 800.0, false);
    let l = crate::look::controls::Look::new(false);
    let scroll = rect(&all, "board-scroll");
    let note = rect(&all, "board-quiet-note");
    let glyph = rect(&all, "board-quiet-columns");
    let detail = job182_a47_part(&all, "board-quiet-description");
    let done = rect(&all, "board-column/done");
    assert!(!all.iter().any(|el| el.key.as_deref() == Some("board-empty")));
    assert_eq!(words(&all, "board-meta").as_deref(), Some("all quiet"));
    assert_eq!(detail.text.as_deref(), Some(BOARD_CLEAR_LINE));
    assert_eq!(detail.text_color, Some(l.c("text-muted")));
    assert_eq!(words(&all, "board-done-count").as_deref(), Some("14"));
    assert_eq!((0..14).filter(|i| has_card(&all, &format!("done-{i}"))).count(), 12);
    job182_a47_near(note[1] - scroll[1], 14.0 + l.t.px("space-6"));
    job182_a47_near(glyph[3], 12.0);
    job182_a47_near(glyph[1] + glyph[3] / 2.0, detail.rect[1] + detail.rect[3] / 2.0);
    job182_a47_near(detail.rect[0] - glyph[0] - glyph[2], l.t.px("space-3"));
    job182_a47_near(done[1] - note[1] - note[3], 13.0);
}

// App.tsx:10758 mounts the keychain note beside, not around, the current screen.
#[test]
fn a_keychain_notice_does_not_replace_the_conversations_scroller() {
    // Done on Board is capped at twelve cards in a wrapping grid and may
    // all fit. Conversations has a bounded viewport and one row per entry.
    let rows = (0..40).map(|i| conversation(&format!("done-{i}"), &format!("Done conversation {i}"), "completed", i)).collect();
    let mut s = state(rows, |_| {});
    crate::pages::show(&mut s, crate::pages::Page::Missions);
    s.demo = true;
    s.reduced_motion.set(true);
    let mut rt = rune::Runtime::new(s, crate::view, (1219.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let position = |rt: &rune::Runtime<State>| {
        let all = elements(rt);
        rect(&all, "missions-rows")[1] - rect(&all, "missions-scroll")[1]
    };
    let at_top = position(&rt);
    let [x,y,w,h] = rect(&elements(&rt), "missions-scroll");
    assert!(rect(&elements(&rt), "missions-rows")[3] > h + 230.0, "fixture has more than one viewport of rows");
    rt.wheel(x + w / 2.0, y + h / 2.0, -230.0);
    rt.settle_all();
    rt.frame(0.016);
    let scrolled = position(&rt);
    assert!(scrolled < at_top - 20.0, "fixture must really have scrolled: {scrolled} vs {at_top}");
    for asking in [true, false] {
        rt.update(|s, _| s.keychain_asking = asking);
        rt.settle_all();
        rt.frame(0.016);
        assert_eq!(rt.find("keychain-note").is_some(), asking);
        assert!((position(&rt) - scrolled).abs() < 1.0, "the existing reader stays at the same scroll offset");
    }
}

/// shell.css:12113-12124 `.lc-boardwait__command { max-height: 9.5em; overflow: auto }`: a long command scrolls in its box.
#[test]
fn a_long_command_scrolls_inside_nine_and_a_half_lines_of_its_own_size() {
    let long = (0..40).map(|n| format!("step {n}")).collect::<Vec<_>>().join("\n");
    for (command, scrolls) in [(long.as_str(), true), ("pnpm test", false)] {
        let mut s = busy_board();
        s.home.asks.insert("asks".into(), ask("asks", Some(command)));
        let all = elements(&runtime(s, 1400.0));
        let boxed = rect(&all, "board-command-box-ap_asks")[3];
        let most = 9.5 * crate::look::type_::BOARD_COMMAND.size;
        assert!(if scrolls { (boxed - most).abs() < 0.6 } else { boxed < most / 2.0 }, "{boxed} of {most}");
    }
}

// BoardScreen.tsx:185,329 — every Done card is keyed by its conversation.
#[test]
fn a_new_done_card_does_not_replace_the_focused_existing_done_card() {
    let mut rt = runtime(state(vec![
        conversation("done-a", "First older conversation", "completed", 2),
        conversation("done-b", "Second older conversation", "completed", 3),
    ], |_| {}), 1100.0);
    let get = |rt: &rune::Runtime<State>| elements(rt).into_iter().find(|e| e.key.as_deref() == Some("board-card-done-b")).expect("the existing Done card");
    for _ in 0..6 {
        if get(&rt).focused { break; }
        rt.key(Key::Tab.into());
        rt.frame(0.016);
    }
    assert!(get(&rt).focused, "the keyboard reached the existing card");
    let before = get(&rt).path;
    rt.update(|s, _| s.recent.insert(0, conversation("new-done", "A just-finished conversation", "completed", 0)));
    rt.frame(0.016);
    assert!(has_card(&elements(&rt), "new-done"));
    assert_eq!(get(&rt).path, before, "inserting another Done card must not replace the mounted card");
    assert!(get(&rt).focused, "the previous card retains keyboard focus");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("done-b"));
}

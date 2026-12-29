//! Round 31, piece 2: the Team screen's card as Screens.tsx draws it (TeammatesScreen, 690-900), case by case from
//! `a-team-card-says-what-it-waits-on.test.tsx`, `a-dropped-free-model-is-said-before-the-send.test.tsx` and
//! `a-teammates-month-and-limit.test.tsx`, and the team notice App.tsx:8024-8054 sets after Add team from image.
use super::*;
use locust_core::approval::{Kind, Request};
use locust_core::engine::{Model, Models};
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const NOW: &str = "2026-11-25T12:00:00Z";
const QUESTION: &str = "How should we handle the two billing paths while we migrate?";

/// Wren, as the Electron tests have her (a-team-card-says-what-it-waits-on.test.tsx:14), and a second teammate.
fn state() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.roster_now = Some(NOW.parse().unwrap());
    s.browser.initialized = true;
    s.demo = true;
    let members = [("tm_wren", "Wren", "Code & Migrations"), ("tm_other", "Otto", "Research & Briefs")];
    s.people_panel.team = json!({"schemaVersion": 1, "teammates": members.map(|(id, name, role)| json!({
        "teammateId": id, "name": name, "role": role, "hue": "lime",
        "route": {"runtime": "codex", "model": "gpt-5", "mode": "ask"},
    })), "missionOwners": {}});
    s.teammates = members.into_iter().map(|(id, name, role)| crate::Teammate {
        id: id.into(), name: name.into(), role: role.into(), runtime: Some("codex".into()),
        model: Some("gpt-5".into()), account: None, busy: false, runs_in: String::new(), folder: None,
    }).collect();
    s
}

/// A conversation of `owner`'s in the list, finished at `at`.
fn conversation(s: &mut State, id: &str, owner: &str, at: &str) {
    let name = s.teammates.iter().find(|t| t.id == owner).map(|t| t.name.clone()).unwrap();
    s.recent.push(ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: name,
        started_by: "native".into(), state: "completed".into(), updated: at.into() });
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(),
        created_at: at.into(), updated: at.into(), started_by_kind: Some("native".into()), ..Default::default()
    });
    s.mission_owners.insert(id.into(), owner.into());
    s.people_panel.roster_owners.insert(id.into(), owner.into());
}

/// A question `owner` asked at the end of a turn (NeedsYouItem `decision`).
fn asks(s: &mut State, id: &str, owner: &str, words: &str) {
    conversation(s, id, owner, "2026-11-25T11:00:00Z");
    s.ledger_summaries.get_mut(id).unwrap().waiting_question = Some(words.into());
}

/// An approval `owner`'s run waits on (NeedsYouItem `approval`).
fn approval(s: &mut State, mission: &str, owner: &str, kind: Kind, summary: &str, detail: &str) {
    s.mission_owners.insert(mission.into(), owner.into());
    s.pending_approvals = vec![Request {
        approval_id: "one".into(), mission_id: mission.into(), runtime: "codex".into(), kind,
        summary: summary.into(), detail: detail.into(), cwd: None, requested_at: NOW.into(), always_covers: None,
        always_key: None, data_sent_says: None, reversible_says: None, patch: None, claude_input: None, skippable: false,
        answer_in: None, questions: Vec::new(),
    }];
}

fn draw(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (width, 1400.0), Env::new(true, 1.0));
    for _ in 0..4 { rt.frame(0.0); }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} absent"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} absent"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 { rt.frame(0.0); }
}

fn look() -> crate::look::controls::Look {
    crate::look::controls::Look::new(true)
}

fn waiting_buttons(rt: &Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("team-wait-tm_"))).count()
}

// case: uses the same waiting words as Home, for a question, a command and another approval
#[test]
fn uses_the_same_waiting_words_as_home_for_a_question_a_command_and_another_approval() {
    use locust_core::home_team_state::{Waiting, waiting_line};
    let cases: [(fn(&mut State), Waiting<'_>); 3] = [
        (|s| asks(s, "m_wait", "tm_wren", QUESTION), Waiting::Decision { what: QUESTION }),
        (|s| approval(s, "m_approval", "tm_wren", Kind::Command, "Run tests", "pnpm test"),
            Waiting::Approval { what: "pnpm test", asking: false, command: true }),
        (|s| approval(s, "m_approval", "tm_wren", Kind::FileChange, "Read a file", ""),
            Waiting::Approval { what: "Read a file", asking: false, command: false }),
    ];
    // Only one window state per sample. Retaining all three in an array overflowed
    // the default Linux libtest stack after the window gained its handoff state.
    for (prepare, home) in cases {
        let mut s = state();
        prepare(&mut s);
        let home = waiting_line(home).expect("Home has words for it");
        let rt = draw(s, 1200.0);
        let shown = info(&rt, "team-wait-question-tm_wren");
        assert_eq!(shown.text.as_deref(), Some(home.as_str()), "Home's words on the Team card");
        assert_eq!(shown.help.as_deref(), Some(home.as_str()), "its hover is its words (`title`)");
    }
    let mut command = state();
    approval(&mut command, "m_approval", "tm_wren", Kind::Command, "Run tests", "pnpm test");
    assert!(texts(&draw(command, 1200.0)).iter().any(|t| t == "Wants to run pnpm test"));
}

// case: keeps Home’s priority, ignores memory and other teammates, and offers one Answer button
#[test]
fn keeps_homes_priority_ignores_memory_and_other_teammates_and_offers_one_answer_button() {
    let mut s = state();
    s.people_panel.memories = json!({"memories": [{"memoryId": "a", "status": "proposed", "text": "x"},
        {"memoryId": "b", "status": "proposed", "text": "y"}]});
    asks(&mut s, "m_other", "tm_other", "Which folder?");
    approval(&mut s, "m_approval", "tm_wren", Kind::Command, "Run tests", "pnpm test");
    asks(&mut s, "m_wait", "tm_wren", QUESTION);
    let rt = draw(s, 1200.0);
    assert_eq!(info(&rt, "team-wait-question-tm_wren").text.as_deref(), Some("Wants to run pnpm test"), "approvals first");
    assert!(!texts(&rt).iter().any(|t| t == QUESTION), "Wren's question waits behind her approval");
    assert!(has(&rt, "team-wait-tm_wren"));
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some("team-wait-tm_wren")).count(), 1, "one button");
    assert_eq!(info(&rt, "team-wait-answer-words-tm_wren").text.as_deref(), Some("Answer"));
    assert_eq!(info(&rt, "team-wait-tm_wren").role, "button", "the question and its Answer are one button");
    // Otto's own question is his card's, not Wren's.
    assert_eq!(info(&rt, "team-wait-question-tm_other").text.as_deref(), Some("Which folder?"));

    assert_eq!(waiting_buttons(&draw(state(), 1200.0)), 0, "nothing waits: no button");
    let mut memory = state();
    memory.people_panel.memories = json!({"memories": [{"memoryId": "a", "status": "proposed", "text": "x"}]});
    assert_eq!(waiting_buttons(&draw(memory, 1200.0)), 0, "a memory waiting is not a teammate's wait");
}

// case: opens the waiting conversation, not whichever conversation was most recent
#[test]
fn opens_the_waiting_conversation_not_whichever_conversation_was_most_recent() {
    let mut s = state();
    asks(&mut s, "m_wait", "tm_wren", QUESTION);
    conversation(&mut s, "m_newer", "tm_wren", "2026-11-25T11:59:00Z");
    let mut rt = draw(s, 1200.0);
    press(&mut rt, "team-wait-tm_wren");
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team), "the press leaves Team for the conversation");
    let opened = rt.state.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone());
    assert_eq!(opened.as_deref(), Some("m_wait"), "the one that waits, not the newest");
}

// case: shows up to two lines of the question and leaves the full words available
#[test]
fn shows_up_to_two_lines_of_the_question_and_leaves_the_full_words_available() {
    let rule = |sel: &str| CSS[CSS.find(&format!("{sel} {{")).unwrap()..].split('}').next().unwrap();
    assert!(rule(".lc-rostercard__question").contains("-webkit-line-clamp: 2"));
    assert!(rule(".lc-rostercard__question").contains("line-height: 1.5"));
    // Under Needs you's 90 characters (needs_you.rs NEEDS_YOU_TEXT, needsYou.ts oneLine), so these are the item's
    // whole words; at the narrowest card they take three lines.
    let long = "How should we handle the two billing paths while we migrate the old accounts this month?";
    let mut s = state();
    asks(&mut s, "m_wait", "tm_wren", long);
    let rt = draw(s, 360.0);
    let three = rune::text::advance(long, type_::ROSTER_QUESTION);
    let q = info(&rt, "team-wait-question-tm_wren");
    let line = type_::ROSTER_QUESTION.line_height;
    assert!((line - 21.0).abs() < 0.01, "14px at 1.5 is a 21px line");
    assert!(three > 2.0 * q.rect[2], "the words need three lines here: {three} in {}", q.rect[2]);
    assert!(q.rect[3] > line + 1.0 && q.rect[3] <= 2.0 * line + 0.5, "two lines at most: {:?}", q.rect);
    assert_eq!(q.help.as_deref(), Some(long), "the whole words on hover");
    assert_eq!(q.text.as_deref(), Some(long), "and to a reader");
    assert_eq!(q.text_color, Some(look().c("text-secondary")));
    // The Answer under it, amber (shell.css:16730-16735).
    let answer = info(&rt, "team-wait-answer-tm_wren");
    assert!(answer.rect[1] >= q.rect[1] + q.rect[3], "Answer under the question");
    assert_eq!(info(&rt, "team-wait-answer-words-tm_wren").text_color, Some(look().c("amber-text")));
}

// case: never cuts off Last run and gives it more space than Runs
#[test]
fn never_cuts_off_last_run_and_gives_it_more_space_than_runs() {
    // shell.css:26000-26004 on main sets the tiles as a wrapping row (`gap: 6px 28px`) over 16671's grid; the dd keeps
    // `overflow-wrap: anywhere` and no cut.
    let dd = CSS[CSS.find(".lc-rostercard__stat dd {").unwrap()..].split('}').next().unwrap();
    assert!(dd.contains("overflow-wrap: anywhere") && !dd.contains("ellipsis") && !dd.contains("nowrap"));
    let mut s = state();
    conversation(&mut s, "m_old", "tm_wren", "2026-11-04T12:00:00Z");
    // The narrowest a quiet card gets: one 280px track (shell.css:11823-11827).
    let rt = draw(s, 320.0);
    let last = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("3 weeks ago")).expect("Last run whole");
    let width = rune::text::advance("3 weeks ago", type_::ROSTER_STAT);
    assert!(last.rect[2] + 0.5 >= width || last.rect[3] > type_::ROSTER_STAT.line_height + 1.0,
        "drawn whole or wrapped, never cut: {:?} for {width}", last.rect);
    assert!(has(&rt, "team-runs-tm_wren") && has(&rt, "team-last-run-tm_wren"));
    // 14px weight 500 (shell.css:26015-26018).
    assert_eq!((type_::ROSTER_STAT.size, type_::ROSTER_STAT.weight), (14.0, 500.0));
}

// case: leaves the actions visible at rest, and full on hover or keyboard focus
#[test]
fn leaves_the_actions_visible_at_rest_and_full_on_hover_or_keyboard_focus() {
    let mut s = state();
    s.teammates[0].busy = true; // a board: Working beside Ready
    let mut rt = draw(s, 1200.0);
    let (_, rest) = rt.presented("team-actions-tm_wren").expect("actions on the board card");
    assert!((rest - 0.45).abs() < 0.01, "0.45 at rest: {rest}");
    let [x, y, w, h] = info(&rt, "team-card-tm_wren").rect;
    rt.pointer_move(x + w / 2.0, y + h - 4.0);
    for _ in 0..30 { rt.frame(16.0); }
    let (_, hovered) = rt.presented("team-actions-tm_wren").unwrap();
    assert!((hovered - 1.0).abs() < 0.01, "full under the pointer: {hovered}");
}

// case: reads amber on the Team screen’s card too
#[test]
fn reads_amber_on_the_team_screens_card_too() {
    let pip = |dropped: bool| {
        let mut s = state();
        s.people_panel.team["teammates"][0]["name"] = json!("Pip");
        s.people_panel.team["teammates"][0]["route"] = json!({"runtime": "opencode", "model": "opencode/longcat-2.5-preview-free", "mode": "accept-edits"});
        let listed = if dropped { "opencode/another-free" } else { "opencode/longcat-2.5-preview-free" };
        s.models.insert("tm_wren".into(), vec![Models { teammate: None, runtime: "opencode".into(), model: None, effort: None,
            models: vec![Model { id: listed.into(), name: listed.into(), efforts: vec![] }] }]);
        draw(s, 1200.0)
    };
    let model_words = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("Longcat"))).expect("the model's name");
    let rt = pip(true);
    let model = model_words(&rt);
    assert_eq!(model.text_color, Some(look().c("amber-text")));
    assert_eq!(model.help.as_deref(), Some("OpenCode no longer offers Longcat 2.5 Preview Free. Message Pip to switch."));
    let rt = pip(false);
    let model = model_words(&rt);
    assert_eq!(model.text_color, Some(look().c("text-secondary")));
    assert!(model.help.is_none());
    // `.lc-rostercard__route`: the interface's face at 12.5px (shell.css:25994-25998).
    assert!(CSS.contains(".lc-rostercard__route {\n  font-family: var(--lc-font-ui);\n  font-size: 12.5px;"));
    assert_eq!(type_::ROSTER_ROUTE.size, 12.5);
    let words = model.text.clone().unwrap();
    assert!((model.rect[2] - rune::text::advance(&words, type_::ROSTER_ROUTE).ceil()).abs() < 0.5,
        "drawn at 12.5: {} for {}", model.rect[2], rune::text::advance(&words, type_::ROSTER_ROUTE));
}

fn turn(conversation: &str, usd: Option<f64>) -> locust_core::usage::UsageTurn {
    locust_core::usage::UsageTurn { at: NOW.into(), conversation: conversation.into(), runtime: "opencode".into(),
        model: "own-test/model".into(), usd, premium_requests: None, plan: false, input_tokens: Some(1),
        output_tokens: None, cache_read_tokens: None, cache_write_tokens: None }
}

// case: says runs on a model of your own beside the dollars, with why: unpriced, not $0.00 (0.689)
#[test]
fn says_runs_on_a_model_of_your_own_beside_the_dollars_with_why_unpriced_not_zero() {
    let mut s = state();
    s.people_panel.team["teammates"][0]["monthlyLimitUsd"] = json!(5.0);
    s.people_panel.team["missionOwners"] = json!({"m": "tm_wren"});
    s.people_panel.roster_owners.insert("m".into(), "tm_wren".into());
    s.people_panel.month_turns = vec![turn("m", None)];
    let rt = draw(s, 1200.0);
    let amount = info(&rt, "team-month-amount-tm_wren");
    let unpriced = info(&rt, "team-month-unpriced-tm_wren");
    assert_eq!(amount.text.as_deref(), Some("$0.00 of $5.00"));
    assert_eq!(unpriced.text.as_deref(), Some("1 run with no price"));
    assert_eq!(unpriced.help.as_deref(), Some(locust_core::teammate_month::UNPRICED_NOTE), "with why, on hover");
    assert!(unpriced.rect[1] >= amount.rect[1] + amount.rect[3] - 0.5, "its own line, under the amount");
    assert_eq!(unpriced.text_color, Some(look().c("text-muted")), "never amber: not spend");
}

/// `.lc-rostercard__cost` (shell.css:16743-16782 with 25951-25976 and 26020-26024 on main): label then amount on one
/// line, the label in the app's 12px 600 secondary, the amount mono; at the limit the amount is amber on the amber tint.
#[test]
fn this_month_is_one_line_label_then_amount_and_amber_at_the_limit() {
    let card = |usd: f64| {
        let mut s = state();
        s.people_panel.team["teammates"][0]["monthlyLimitUsd"] = json!(5.0);
        s.people_panel.team["missionOwners"] = json!({"m": "tm_wren"});
        s.people_panel.roster_owners.insert("m".into(), "tm_wren".into());
        s.people_panel.month_turns = vec![turn("m", Some(usd))];
        draw(s, 1200.0)
    };
    let l = look();
    let rt = card(3.2);
    let (label, amount) = (info(&rt, "team-month-label-tm_wren"), info(&rt, "team-month-amount-tm_wren"));
    assert_eq!(label.text.as_deref(), Some("This month"));
    assert!((label.rect[1] + label.rect[3] / 2.0 - amount.rect[1] - amount.rect[3] / 2.0).abs() < 3.0, "one line");
    assert!((amount.rect[0] - label.rect[0] - label.rect[2] - 10.0).abs() < 0.5, "10px between: {:?} {:?}", label.rect, amount.rect);
    assert_eq!(label.text_color, Some(l.c("text-secondary")));
    assert_eq!(amount.text_color, Some(l.c("text-primary")));
    assert_eq!(info(&rt, "team-month-tm_wren").fill.a, 0.0, "no box under it");
    let rt = card(5.02);
    assert_eq!(info(&rt, "team-month-label-tm_wren").text.as_deref(), Some("Limit reached"));
    assert_eq!(info(&rt, "team-month-label-tm_wren").text_color, Some(l.c("text-secondary")));
    assert_eq!(info(&rt, "team-month-amount-tm_wren").text_color, Some(l.c("amber-text")));
    assert_eq!(info(&rt, "team-month-tm_wren").fill, l.c("amber-tint"));
}

/// `.lc-boardsection__count` (shell.css:12136-12138) inside the title (25944-25976): the title's 12px weight 600 in the
/// mono face at 0.7; a Recent row's age `.lc-rostercard__missionage` (16822-16827) mono at 10.5px, no tracking.
#[test]
fn a_sections_count_and_a_recent_age_are_the_mono_faces_electron_sets() {
    assert_eq!((type_::ROSTER_COUNT.size, type_::ROSTER_COUNT.weight), (12.0, 600.0));
    assert_eq!((type_::ROSTER_AGE.size, type_::ROSTER_AGE.weight, type_::ROSTER_AGE.tracking), (10.5, 400.0, 0.0));
    let mut s = state();
    s.teammates[0].busy = true;
    conversation(&mut s, "m_old", "tm_wren", "2026-11-04T12:00:00Z");
    let rt = draw(s, 1200.0);
    let count = info(&rt, "team-section-count-Working");
    assert_eq!(count.text.as_deref(), Some("1"));
    let (_, alpha) = rt.presented("team-section-count-Working").unwrap();
    assert!((alpha - 0.7).abs() < 0.01);
    assert!((count.rect[2] - rune::text::advance("1", type_::ROSTER_COUNT).ceil()).abs() < 0.5, "drawn at the title's 12/600 mono: {} vs {} (10.5 mono {})",
        count.rect[2], rune::text::advance("1", type_::ROSTER_COUNT), rune::text::advance("1", type_::ROSTER_AGE));
    let age = info(&rt, "team-recent-open-m_old-age");
    assert_eq!(age.text.as_deref(), Some("3 weeks ago"));
    assert!((age.rect[2] - rune::text::advance("3 weeks ago", type_::ROSTER_AGE).ceil()).abs() < 0.5, "10.5 mono, no tracking");
}

/// App.tsx:8036-8052: what adding a team from an image did, in Electron's words.
#[test]
fn adding_a_team_from_an_image_says_who_came_and_what_came_with_them() {
    use locust_core::team_card::TeamCardImportResult;
    let r = |added: &[&str], skipped: &[&str], instructed: &[&str], routines: &[&str], left: &[&str]| TeamCardImportResult {
        added: added.iter().map(|v| v.to_string()).collect(), skipped: skipped.iter().map(|v| v.to_string()).collect(),
        instructed: instructed.iter().map(|v| v.to_string()).collect(), routines: routines.iter().map(|v| v.to_string()).collect(),
        routines_left: left.iter().map(|v| v.to_string()).collect(), skipped_why: vec![],
    };
    assert_eq!(team_notice_words(&r(&[], &[], &[], &[], &[])), None, "nothing to say (8036)");
    assert_eq!(team_notice_words(&r(&["Wren", "Pip"], &[], &[], &[], &[])).as_deref(), Some("Added Wren, Pip from the team card."));
    assert_eq!(team_notice_words(&r(&[], &["Zed"], &[], &[], &[])).as_deref(),
        Some("No one was added. Zed could not be added: the card's details for them did not read."));
    let full = TeamCardImportResult { skipped_why: vec!["Too many teammates".into()], ..r(&[], &["Zed"], &[], &[], &[]) };
    assert_eq!(team_notice_words(&full).as_deref(), Some("No one was added. Zed could not be added: Too many teammates."));
    assert_eq!(team_notice_words(&r(&["Wren"], &[], &["Wren"], &["Triage"], &["Deploy"])).as_deref(),
        Some("Added Wren from the team card. Wren came with instructions: read them in Edit teammate first. Triage came too, paused: it runs only when you start it, read-only. Not brought: Deploy."));
    assert_eq!(team_notice_words(&r(&["Wren"], &[], &[], &["A", "B"], &[])).as_deref(),
        Some("Added Wren from the team card. 2 routines came too, paused: A, B. They run only when you start them, read-only."));
}

/// Screens.tsx:928: the notice is a status line between the header and the cards, centred, mono 11px on a 1.7 line,
/// secondary (shell.css:5767-5774, 12430-12433, 22364-22366); a new Add team from image clears it (App.tsx:8028).
#[test]
fn the_team_notice_sits_between_the_header_and_the_cards_and_a_new_try_clears_it() {
    let mut s = state();
    s.people_panel.team_notice = Some("Added Wren from the team card.".into());
    let mut rt = draw(s, 1200.0);
    let notice = info(&rt, "team-notice");
    assert_eq!(notice.role, "status");
    assert_eq!(notice.text.as_deref(), Some("Added Wren from the team card."));
    assert_eq!(notice.text_color, Some(look().c("text-secondary")));
    let header = info(&rt, "team-header").rect;
    let scroll = info(&rt, "people-scroll").rect;
    assert!((notice.rect[1] - header[1] - header[3] - 6.0).abs() < 0.5, "6px under the header");
    assert!(scroll[1] >= notice.rect[1] + notice.rect[3] - 0.5, "the cards scroll under it");
    assert!((notice.rect[3] - 11.0 * 1.7).abs() < 0.5, "one 1.7 line");
    let words = rune::text::advance("Added Wren from the team card.", type_::TEAM_NOTICE);
    let centre = notice.rect[0] + notice.rect[2] / 2.0;
    assert!((centre - (header[0] + header[2] / 2.0)).abs() < 1.0 && notice.rect[2] >= words, "centred across the page");
    // Add team from image's press clears it before the picker opens.
    rt.state.people_panel.team_notice = Some("Old words".into());
    for _ in 0..2 { rt.frame(0.0); }
    press(&mut rt, "team-import-image");
    assert!(rt.state.people_panel.team_notice.is_none());
}

#[test]
fn the_route_and_the_stat_value_keep_the_bodys_line_height() {
    // Neither `.lc-rostercard__route` (shell.css:26075-26079) nor `.lc-rostercard__stat dd` (16806-16812, 26096-26099)
    // sets a line-height, so both inherit the body's `--lc-leading-prose` (shell.css:29, tokens.css:556: 1.55).
    assert!(CSS.contains("line-height: var(--lc-leading-prose);"));
    for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
        let mut s = state();
        conversation(&mut s, "m_old", "tm_wren", "2026-11-04T12:00:00Z");
        let mut rt = draw(s, 1200.0);
        rt.set_font_smoothing(smoothing);
        rt.frame(0.0);
        let line = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("{words} drawn")).rect[3];
        assert!((line("3 weeks ago") - 14.0 * 1.55).abs() < 0.5, "Last run's line: {}", line("3 weeks ago"));
        let route = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains(" / ")))
            .expect("the route line").rect[3];
        assert!((route - 12.5 * 1.55).abs() < 0.5, "the route's line: {route}");
        // `.lc-rostercard__recentlabel` keeps it too; its padding sits around the word, not inside its line.
        let label = info(&rt, "team-recent-label").rect;
        assert!((label[3] - 12.0 * 1.55).abs() < 0.5, "Recent's line: {label:?}");
        let runs = info(&rt, "team-runs-tm_wren").rect;
        assert!((label[0] - runs[0] - 8.0).abs() < 0.5, "Recent sits 8px in from the card's content edge: {label:?} vs {runs:?}");
    }
}

// Screens.tsx:837: the Recent row's dot is a bare `.lc-dot`, with no words of its own.
#[test]
fn a_recent_rows_dot_says_nothing_of_its_own() {
    let mut s = state();
    conversation(&mut s, "m_old", "tm_wren", "2026-11-04T12:00:00Z");
    let rt = draw(s, 1200.0);
    let dot = info(&rt, "team-recent-m_old");
    assert!(dot.label.is_none() && dot.role != "status", "{:?} {:?}", dot.role, dot.label);
}

#[test]
fn waiting_and_finished_roster_cards_draw_a_tint_over_the_raised_card() {
    let mut s = state();
    approval(&mut s, "m_waiting", "tm_wren", Kind::FileChange, "Read a file", "");
    // Home reads the wait and its owner once for every place that shows it (home_panel::teammate_status).
    s.home.waiting_for.insert("m_waiting".into(), "Read a file".into());
    s.people_panel.team["missionOwners"]["m_waiting"] = "tm_wren".into();
    s.home.teammates_unseen.insert("tm_other".into());
    let mut rt = draw(s, 947.0);
    for _ in 0..40 { rt.frame(0.05); } // the cards fade in
    let l = look();
    for (id, token) in [("tm_wren", "amber-tint"), ("tm_other", "green-tint")] {
        let card = info(&rt, &format!("team-card-{id}"));
        assert_eq!(card.fill, l.c("bg-raised"));
        let wash = rt.instances.iter().find(|quad| quad.params[1] == rune::render::KIND_GRADIENT
            && quad.rect.iter().zip(card.rect).all(|(a, b)| (a - b).abs() < 0.75)).unwrap_or_else(|| panic!("{id}: no wash over {:?}: {:?}",
                card.rect, rt.instances.iter().filter(|quad| quad.params[1] == rune::render::KIND_GRADIENT).map(|quad| quad.rect).collect::<Vec<_>>()));
        assert!((wash.fill[3] - l.c(token).a).abs() < 0.01);
        assert_eq!(wash.fill, wash.uv);
    }
}

#[test]
fn a_shared_team_import_draws_its_receipt_at_947_with_the_sidebar() {
    let dir = crate::tests::TempDir::new();
    let source = locust_core::store::Store::new(dir.0.join("source"), dir.0.join("electron")).unwrap();
    source.save_json("teammates.json", &state().people_panel.team).unwrap();
    let png = locust_core::team_card::export_team_card(&source, None, None, &[]).unwrap();
    let path = dir.0.join("team.png");
    std::fs::write(&path, png).unwrap();

    let mut s = State::default();
    s.browser.initialized = true;
    s.data = Some(locust_core::store::Store::new(dir.0.join("destination"), dir.0.join("electron")).unwrap());
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (947.0, 780.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    press(&mut rt, "team-import-image");
    rt.resolve_file_dialog(Some(path)).unwrap();
    rt.frame(0.0);
    rt.update(|s,_|wait_for_team_import_test(s));
    rt.settle_all();
    rt.frame(0.0);
    let notice = info(&rt, "team-notice");
    let header = info(&rt, "team-header");
    // App.tsx:8040 and Screens.tsx:928 mount the receipt across the Team pane.
    assert_eq!(notice.text.as_deref(), Some("Added Wren, Otto from the team card."));
    assert!(notice.rect[0] >= header.rect[0] - 0.25);
    assert!(notice.rect[0] + notice.rect[2] <= header.rect[0] + header.rect[2] + 0.25);
}

fn job218_import_fixture() -> (crate::tests::TempDir,store::Store,PathBuf,Box<Runtime<State>>) {
    let dir=crate::tests::TempDir::new();
    let source=store::Store::new(dir.0.join("source"),dir.0.join("electron")).unwrap();
    source.save_json("teammates.json",&state().people_panel.team).unwrap();
    let path=dir.0.join("team.png");
    std::fs::write(&path,locust_core::team_card::export_team_card(&source,None,None,&[]).unwrap()).unwrap();
    let dest=store::Store::new(dir.0.join("destination"),dir.0.join("electron")).unwrap();
    let mut s=state();
    s.data=Some(dest.clone());
    s.people_panel.team["teammates"][0]["name"]=json!("Held");
    s.people_panel.team["teammates"][0]["createdAt"]=json!("2026-11-01T00:00:00Z");
    s.people_panel.team["teammates"].as_array_mut().unwrap().truncate(1);
    s.teammates.truncate(1);
    s.teammates[0].name="Held".into();
    dest.save_json("teammates.json",&s.people_panel.team).unwrap();
    let fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(947.0,780.0),Env::new(true,1.0),fonts));
    for _ in 0..8 {rt.frame(0.05);}
    (dir,dest,path,rt)
}
fn job218_import_poll(rt:&mut Runtime<State>,woke:&std::sync::mpsc::Receiver<()>) {
    let until=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx|crate::poll_data(s,0.0,tx));
        rt.frame(0.05);
        if !team_import_busy(&rt.state){break;}
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the team's import answers by wake");
    }
    for _ in 0..8 {rt.frame(0.05);}
}
/// App.tsx:7962–7990: asking the host for a picture and its new roster is
/// asynchronous. A held import neither freezes the search field nor lets a
/// second press start another file chooser.
#[test]
fn job218_p191_the_real_team_import_stays_responsive_and_one_accept_lands_by_wake() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let window=std::thread::current().id();
    rt.state.people_panel.import_hold=Some(Box::new(move||{
        let worker=std::thread::current().id();
        entered.send(worker).unwrap();
        if worker!=window {held.recv_timeout(Duration::from_secs(30)).expect("release accepted import");}
    }));
    press(&mut rt,"team-import-image");
    assert!(rt.file_dialog().is_some());
    // Even a captured press cannot ask a second picker while one is showing.
    rt.update(|s,tx|import_team_from_image(s,tx));
    rt.resolve_file_dialog(Some(path)).unwrap();
    rt.frame(0.05);
    assert_ne!(began.recv_timeout(Duration::from_secs(30)).unwrap(),window);
    assert!(rt.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some("team-import-image")).unwrap().1.is_disabled());
    press(&mut rt,"team-import-image");
    rt.update(|s,tx|import_team_from_image(s,tx));
    assert!(rt.file_dialog().is_none());
    assert_eq!(people::team(&dest).unwrap()["teammates"].as_array().unwrap().len(),1);
    assert!(rt.find("team-edit-tm_wren").is_some(),"the held roster stays drawn");
    // The narrow Team fixture has no sidebar search. Its real Edit
    // control and name input remain available while the PNG job waits.
    press(&mut rt,"team-edit-tm_wren");
    rt.update(|s,_| wait_for_form_test(s));
    for _ in 0..8 {rt.frame(0.05);}
    press(&mut rt,"person-field-0");
    rt.paste("draft words");
    rt.frame(0.05);
    assert!(info(&rt,"person-field-0").focused);
    assert!(rt.state.people_panel.fields[0].text.contains("draft words"));
    press(&mut rt,"team-dialog-close");
    for _ in 0..8 {rt.frame(0.05);}
    assert!(rt.find("team-edit-tm_wren").is_some());
    release.send(()).unwrap();
    job218_import_poll(&mut rt,&woke);
    assert_eq!(info(&rt,"team-notice").text.as_deref(),Some("Added Wren, Otto from the team card."));
    assert_eq!(people::team(&dest).unwrap()["teammates"].as_array().unwrap().len(),3);
    assert_eq!(rt.state.teammates.len(),3);
    assert!(rt.find("team-edit-tm_wren").is_some());
    assert!(!rt.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some("team-import-image")).unwrap().1.is_disabled());
}
#[test]
fn job218_p191_a_picker_for_another_profile_and_a_cancel_never_import() {
    let (dir,dest,path,mut rt)=job218_import_fixture();
    let other=store::Store::new(dir.0.join("other"),dir.0.join("other-electron")).unwrap();
    let before=people::team(&dest).unwrap();
    let empty=people::team(&other).unwrap();
    press(&mut rt,"team-import-image");
    rt.resolve_file_dialog(None).unwrap();rt.frame(0.05);
    assert!(!rt.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some("team-import-image")).unwrap().1.is_disabled());
    press(&mut rt,"team-import-image");
    rt.update(|s,_|s.data=Some(other.clone()));
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    assert!(!team_import_busy(&rt.state));
    assert_eq!(people::team(&dest).unwrap(),before);
    assert_eq!(people::team(&other).unwrap(),empty);
}
#[test]
fn a_picture_chosen_after_the_project_changed_says_no_one_was_added() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    let before=people::team(&dest).unwrap();
    press(&mut rt,"team-import-image");
    rt.update(|s,_|s.home.folder_path=Some("/tmp/another-project".into()));
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    assert_eq!(people::team(&dest).unwrap(),before);
    assert!(rt.state.people_panel.team_notice.as_deref().is_some_and(|words|words.contains("no one was added")));
}
#[test]
fn job218_p191_an_accepted_import_answers_only_its_profile_not_a_new_one() {
    let (dir,dest,path,mut rt)=job218_import_fixture();
    let other=store::Store::new(dir.0.join("other"),dir.0.join("other-electron")).unwrap();
    let empty=json!({"schemaVersion":1,"teammates":[],"missionOwners":{},"settings":{}});
    let other_team=other.root().join("teammates.json");
    assert!(!other_team.exists(),"the new profile has never been read");
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.people_panel.import_hold=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&mut rt,"team-import-image");
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_| {
        s.data=Some(other.clone());
        s.people_panel.team_notice=Some("Other profile".into());
        s.people_panel.team=empty.clone();
        s.teammates.clear();
    });
    release.send(()).unwrap();
    job218_import_poll(&mut rt,&woke);
    assert_eq!(info(&rt,"team-notice").text.as_deref(),Some("Other profile"));
    assert!(rt.state.teammates.is_empty());
    assert!(!other_team.exists(),"a stale import receipt must not even seed the new profile");
    assert_eq!(rt.state.people_panel.team,empty);
    assert_eq!(people::team(&dest).unwrap()["teammates"].as_array().unwrap().len(),3);
}
#[test]
fn job218_p191_an_unreadable_post_import_roster_keeps_its_last_known_cards() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.people_panel.import_read_hold=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&mut rt,"team-import-image");
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    std::fs::write(dest.root().join("teammates.json"),b"{bad roster").unwrap();
    release.send(()).unwrap();
    job218_import_poll(&mut rt,&woke);
    assert_eq!(info(&rt,"team-notice").text.as_deref(),Some("Added Wren, Otto from the team card."));
    assert!(rt.find("team-edit-tm_wren").is_some(),"an unreadable roster is not an empty roster");
    assert_eq!(rt.state.teammates[0].name,"Held");
}

#[test]
fn job218_p191_a_superseded_roster_is_read_again_without_importing_twice() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.people_panel.import_after_read_hold=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&mut rt,"team-import-image");
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    let mut renamed=people::team(&dest).unwrap();
    renamed["teammates"][0]["name"]=json!("Renamed");
    dest.save_json("teammates.json",&renamed).unwrap();
    rt.update(|s,_| {
        s.people_panel.team_revision=s.people_panel.team_revision.wrapping_add(1);
        s.people_panel.team["teammates"][0]["name"]=json!("Renamed");
        s.teammates[0].name="Renamed".into();
    });
    release.send(()).unwrap();
    job218_import_poll(&mut rt,&woke);
    assert_eq!(rt.state.teammates.len(),3,"one import and one fresh roster");
    assert_eq!(rt.state.teammates[0].name,"Renamed");
    assert_eq!(people::team(&dest).unwrap(),renamed,"refresh never imports a second time");
    assert!(texts(&rt).iter().any(|text|text=="Renamed"));
}
#[test]
fn job218_p191_a_home_import_does_not_take_a_later_visit_back_to_team() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    let mut empty=people::team(&dest).unwrap();
    empty["teammates"]=json!([]);
    dest.save_json("teammates.json",&empty).unwrap();
    rt.update(|s,_| {
        s.teammates.clear();s.people_panel.team=empty;
        crate::scenes::seed_picture_agents(s);
        crate::pages::show(s,crate::pages::Page::Home);
    });
    for _ in 0..12{rt.frame(0.05);}
    // The Home button can be below the fold, so put it in view by the
    // same wheel path as the older Home export/import drive.
    let mut dy=120.0; let mut last_y=f32::MAX; let mut clicked=false;
    for _ in 0..40 {
        let (x,y)=rt.find("home-team-from-image").expect("the offered Home import");
        if rt.element_at(x,y).is_some_and(|hit| hit.key()==Some("home-team-from-image")||hit.path().contains("/home-team-from-image")) {
            rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);clicked=true;break;
        }
        if y>=last_y {dy=-dy;}last_y=y;
        let (hx,hy)=rt.find("home-cover").map_or((x,360.0),|(hx,hy)|(hx,hy+40.0));
        rt.wheel(hx,hy,dy);rt.frame(0.3);
    }
    assert!(clicked && rt.file_dialog().is_some());
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    let (entered,began)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.people_panel.import_hold=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{
        crate::pages::show(s,crate::pages::Page::Team);
        crate::pages::show(s,crate::pages::Page::Home);
    });
    rt.frame(0.05);
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Home));
    let tree=rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_,n)|n.label()==Some("Team from an image")&&n.is_disabled()),"one import at a time: the button says so");
    release.send(()).unwrap();
    job218_import_poll(&mut rt,&woke);
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Home),"an older Home press cannot take over a newer visit");
    assert_eq!(rt.state.teammates.len(),2);
    assert_eq!(rt.state.people_panel.team_notice.as_deref(),Some("Added Wren, Otto from the team card."));
}

#[test]
fn job218_p191_a_refused_image_keeps_the_cards_and_says_why() {
    let (_dir,dest,path,mut rt)=job218_import_fixture();
    std::fs::write(&path,b"not a picture").unwrap();
    let before=people::team(&dest).unwrap();
    let (wake,woke)=std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    rt.state.home.first_launch_done=false;
    press(&mut rt,"team-import-image");
    rt.resolve_file_dialog(Some(path)).unwrap();rt.frame(0.05);
    job218_import_poll(&mut rt,&woke);
    assert_eq!(info(&rt,"team-notice").text.as_deref(),Some("That image is not a Locust team card: it carries no team."));
    assert!(rt.find("team-edit-tm_wren").is_some());
    assert_eq!(people::team(&dest).unwrap(),before);
    assert!(!rt.state.home.first_launch_done,"a refused import does not finish first launch");
}

//! The conversation header's `⋯`, drawn in the whole window: Verbose or Normal first, Send feedback with what was
//! said, Delete conversation only once nothing runs.
use super::*;
use rune::{Env, Runtime};

/// On the heap: a test here opens up to four windows, and in a debug build each one handed back by value keeps another whole
/// copy of the window's state on the test's 2 MB stack (Linux ran out, 24 Dec).
fn window(running: bool) -> Box<Runtime<State>> {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "ask".into(), account: None, busy: running };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    if running {
        s.opening_teammate = Some("tm".into());
    }
    let items = vec![
        ledger::Item::User("Check the migration.".into()),
        ledger::Item::Assistant { item_id: "a1".into(), text: "The migration is fine.".into(), r#final: true },
    ];
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("mission_1".into()), turns: Vec::new() },
        items,
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: "mission_1".into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = Box::new(Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0)));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..5 {
        rt.frame(0.05);
    }
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen: {:?}", rt.elements().iter().filter_map(|e| e.key.clone()).collect::<Vec<_>>()));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..5 {
        rt.frame(0.05);
    }
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    rt.state.row_menu.as_ref().map(|m| m.items.iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
}

#[test]
fn the_headers_more_menu_switches_verbose_and_normal() {
    let mut rt = window(false);
    press(&mut rt, "thread-header-more");
    // A Claude Code conversation with a turn: Ask on the side follows Verbose, as App.tsx `headerActions` adds it.
    assert_eq!(labels(&rt), vec!["Verbose", "Ask on the side", "Send feedback", "Delete conversation"]);
    assert_eq!(rt.state.row_menu.as_ref().unwrap().target, "mission_1");
    press(&mut rt, "row-menu-item-verbose");
    assert!(rt.state.row_menu.is_none());
    assert!(rt.state.settings_panel.settings.verbose(), "Verbose was chosen");
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt)[0], "Normal");
    press(&mut rt, "row-menu-item-normal");
    assert!(!rt.state.settings_panel.settings.verbose());
}

#[test]
fn send_feedback_carries_what_was_said_in_this_conversation() {
    let mut rt = window(false);
    press(&mut rt, "thread-header-more");
    press(&mut rt, "row-menu-item-send-feedback");
    assert!(rt.state.feedback_dialog.open);
    let said = rt.state.feedback_dialog.conversation.clone().unwrap_or_default();
    assert!(said.contains("You: Check the migration."), "{said}");
    assert!(said.contains("Codec: The migration is fine."), "{said}");
}

/// The report reads a turn's every message, as Electron's feedback.ts does through `turnText`, not only its last.
#[test]
fn send_feedback_carries_everything_said_in_a_turn_not_only_its_last_message() {
    let mut rt = window(false);
    let pane = rt.state.ledger.as_mut().unwrap();
    pane.items.insert(1, ledger::Item::Assistant { item_id: "a0".into(), text: "I will read the migration first.".into(), r#final: true });
    pane.items.insert(2, ledger::Item::Assistant { item_id: "blank".into(), text: "   ".into(), r#final: true });
    let said = conversation_for_report(&rt.state).unwrap();
    let (first, last) = (said.find("I will read the migration first.").expect(&said), said.find("The migration is fine.").expect(&said));
    assert!(first < last, "{said}");
    assert!(!said.contains("first.\n\n\n"), "a blank message adds no blank paragraph: {said:?}");
}

#[test]
fn delete_conversation_is_offered_only_once_nothing_runs() {
    let mut rt = window(true);
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Ask on the side", "Send feedback"]);
}

// ---- Save conversation as routine (Electron `renderer/src/savable-conversations.test.ts`, the header's half) --------

/// A finished conversation of the person's: "Check the migration." typed, its turn ended as `phase`.
fn finished(phase: &str, typed: &str) -> Box<Runtime<State>> {
    let mut rt = window(false);
    {
        let s = &mut rt.state;
        s.routines.read_saved = |_| None;
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.turn_metas[0].prompt = typed.into();
        pane.snapshot.tip = "mission_1".into();
        pane.snapshot.failed = phase == "failed";
        pane.snapshot.interrupted = phase == "interrupted";
        pane.snapshot.running = phase == "running";
        s.ledger_summaries.insert("mission_1".into(), ledger::Summary { mission_id: "mission_1".into(), cancelled: phase == "cancelled", failed: phase == "failed", ..Default::default() });
    }
    for _ in 0..5 {
        rt.frame(0.05);
    }
    rt
}

#[test]
fn a_long_thread_builds_header_actions_only_when_opened() {
    // Electron App.tsx:7760–7766,8878–8882,8931–8932,10501–10519 at c29efbfd1.
    // The menu must still offer the same actions; unlike Electron, Native does not compute these while drawing.
    let mut rt = finished("completed", "Check the migration.");
    ROUTINE_METADATA_CLONES.with(|n| n.set(0));
    rt.update(|s, _| {
        let turns = &mut s.ledger.as_mut().unwrap().snapshot.turn_metas;
        turns.splice(..0, (1..300).map(|i| ledger::Metadata {
            mission_id: format!("older_{i}"),
            ..Default::default()
        }));
    });
    rt.frame(0.05);
    assert!(rt.find("thread-header-more").is_some(), "More stays visible");
    assert!(rt.state.row_menu.is_none());
    assert_eq!(ROUTINE_METADATA_CLONES.with(|n| n.get()), 0, "drawing More must not clone any turn metadata");
    press(&mut rt, "thread-header-more");
    assert_eq!(ROUTINE_METADATA_CLONES.with(|n| n.get()), 300, "only opening More should build the routine draft");
    assert_eq!(labels(&rt), ["Verbose", "Ask on the side", "Save conversation as routine", "Send feedback", "Delete conversation"]);
    let menu = rt.state.row_menu.as_ref().expect("More opened");
    assert_eq!(menu.target, "mission_1");
    assert_eq!(menu.items[2].action, "header:save-routine");
}

#[test]
fn save_as_routine_is_there_on_a_finished_conversation_with_turns_of_yours_in_it() {
    // case: is there on a finished conversation with turns of yours in it
    let mut rt = finished("completed", "Check the migration.");
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Ask on the side", "Save conversation as routine", "Send feedback", "Delete conversation"]);
    // Pressed, the editor opens on its draft over this conversation (App.tsx:6852-6885, :11688-11742): the words the
    // person typed, for its teammate.
    rt.state.routines.read_saved = |tip| {
        assert_eq!(tip, "mission_1");
        Some(locust_core::routine_draft::Saved {
            turns: 1,
            draft: Some(locust_core::routine_draft::RoutineDraft { name: "Check the migration.".into(), steps: vec!["Check the migration.".into()], learned_from: vec!["mission_1".into()], truncated: false }),
            chain: vec!["mission_1".into()],
            route: None,
        })
    };
    let before = crate::page_shown(&rt.state);
    press(&mut rt, "row-menu-item-save-conversation-as-routine");
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(crate::page_shown(&rt.state), before, "the conversation stays on screen");
    assert!(rt.find("dialog-scrim-routines").is_some(), "the editor opened in the app's dialog");
    assert!(rt.find("routine-editor").is_some());
    assert_eq!(rt.state.routines.steps.iter().map(|f| f.text.clone()).collect::<Vec<_>>(), ["Check the migration."]);
    assert_eq!(rt.state.routines.fields[0].text, "Check the migration.");
    assert_eq!(rt.state.routines.entry["teammateId"], "tm", "the conversation's own teammate runs it");
}

#[test]
fn save_as_routine_is_absent_while_the_run_is_going() {
    // case: is absent while the run is going
    let mut rt = finished("running", "Check the migration.");
    press(&mut rt, "thread-header-more");
    assert!(!labels(&rt).contains(&"Save conversation as routine".to_owned()), "{:?}", labels(&rt));
    // Nor while a turn the window started is still running.
    let mut rt = finished("completed", "Check the migration.");
    rt.state.opening_teammate = Some("tm".into());
    rt.state.teammates[0].busy = true;
    assert!(save_as_routine_id(&rt.state).is_none());
}

#[test]
fn save_as_routine_is_absent_on_a_run_that_failed_or_was_cancelled() {
    // case: is absent on a run that failed, was cancelled or was interrupted
    for phase in ["failed", "cancelled", "interrupted", "running"] {
        let mut rt = finished(phase, "Check the migration.");
        press(&mut rt, "thread-header-more");
        assert!(!labels(&rt).contains(&"Save conversation as routine".to_owned()), "{phase}: {:?}", labels(&rt));
    }
}

#[test]
fn save_as_routine_is_absent_when_nothing_in_the_conversation_was_typed_by_the_person() {
    // case: is absent when nothing in the conversation was typed by the person
    let mut rt = finished("completed", "   ");
    press(&mut rt, "thread-header-more");
    assert!(!labels(&rt).contains(&"Save conversation as routine".to_owned()), "{:?}", labels(&rt));
    // A turn the host started (a relayed reply) is not the person's words either.
    let mut rt = finished("completed", "Check the migration.");
    rt.state.ledger.as_mut().unwrap().snapshot.turn_metas[0].started_by_kind = Some("relay".into());
    assert!(save_as_routine_id(&rt.state).is_none());
}

#[test]
fn is_absent_on_a_conversation_whose_first_receipt_has_not_landed() {
    // case: is absent on a conversation whose first receipt has not landed
    let mut rt = finished("completed", "Check the migration.");
    rt.state.ledger.as_mut().unwrap().snapshot.turn_metas[0].mission_id = "pending:3".into();
    press(&mut rt, "thread-header-more");
    assert!(!labels(&rt).contains(&"Save conversation as routine".to_owned()));
    assert!(locust_core::routine_draft::savable_mission_id(None, Some("completed"), false, true).is_none());
}

// ---- Ask for a review (Electron `ask-for-a-review-is-one-row.test.ts` & `review-pair.test.ts`, in the window) --------

fn teammate(id: &str, name: &str, runtime: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: name.into(),
        role: "Custom".into(),
        model: None,
        runtime: Some(runtime.into()),
        folder: None,
        runs_in: "ask".into(),
        account: None,
        busy: false,
    }
}

fn window_with_team(author_runtime: &str, others: Vec<Teammate>, running: bool) -> Box<Runtime<State>> {
    let mut rt = window(running);
    {
        let s = &mut rt.state;
        s.teammates[0].runtime = Some(author_runtime.into());
        if let Some(pane) = s.ledger.as_mut() {
            pane.header.runtime = Some(author_runtime.into());
            pane.snapshot.turn_metas[0].runtime = author_runtime.into();
        }
        for mate in others {
            s.conversations.insert(mate.id.clone(), Default::default());
            s.teammates.push(mate);
        }
    }
    for _ in 0..5 {
        rt.frame(0.05);
    }
    rt
}

#[test]
fn ask_for_a_review_folds_reviewers_and_pair_on_two_different_agents_into_one_row() {
    // case: folds several reviewers and the pair into one row that opens beside it
    // case: picks two agents that differ from each other and from the author
    let mut rt = window_with_team(
        "codex",
        vec![
            teammate("ash", "Ash", "codex"),
            teammate("yurt", "Yurt", "codex"),
            teammate("booty", "Booty", "claude"),
            teammate("vale", "Vale", "opencode"),
        ],
        false,
    );
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Open in terminal (Codex)", "Ask on the side", "Ask for a review", "Send feedback", "Delete conversation"]);
    let review = rt.state.row_menu.as_ref().unwrap().items[3].clone();
    assert_eq!(review.label, "Ask for a review");
    assert_eq!(review.action, "");
    let sub = review.submenu.expect("submenu with reviewers and pair");
    let sub_labels: Vec<&str> = sub.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        sub_labels,
        vec!["Ash", "Yurt", "Booty", "Vale", "Booty (Claude Code) and Vale (OpenCode)"]
    );
    assert!(!sub[0].divider_above);
    assert!(sub[4].divider_above, "the pair sits below a hairline");
    assert_eq!(sub[2].action, "header:review:booty");
    assert_eq!(sub[4].action, "header:review-pair:booty:vale");
    // Pressing the folded row opens its submenu beside it in the window.
    press(&mut rt, "row-menu-item-ask-for-a-review");
    assert!(rt.find("row-menu-sub-ask-for-a-review").is_some(), "the reviewers open beside the row");
    assert!(rt.find("row-menu-sub-item-booty-claude-code-and-vale-opencode").is_some());
}

#[test]
fn review_pair_uses_the_authors_agent_for_one_when_the_team_has_nothing_else() {
    // case: uses the author's agent for one of them when the team has nothing else
    let mut rt = window_with_team(
        "codex",
        vec![teammate("ash", "Ash", "codex"), teammate("booty", "Booty", "claude")],
        false,
    );
    press(&mut rt, "thread-header-more");
    let review = rt.state.row_menu.as_ref().unwrap().items[3].clone();
    assert_eq!(review.label, "Ask for a review");
    let sub = review.submenu.expect("submenu");
    assert_eq!(
        sub.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        vec!["Ash", "Booty", "Ash (Codex) and Booty (Claude Code)"]
    );
    assert!(sub[2].divider_above);
    assert_eq!(sub[2].action, "header:review-pair:ash:booty");
}

#[test]
fn lone_reviewer_is_one_row_same_agent_has_no_pair_and_running_offers_no_review() {
    // case: keeps a lone reviewer one row that says who, and offers nothing with nobody to ask
    // case: offers no pair when every reviewer is on the same agent
    let mut rt = window_with_team("codex", vec![teammate("casper", "Casper", "claude")], false);
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Open in terminal (Codex)", "Ask on the side", "Ask Casper for a review", "Send feedback", "Delete conversation"]);
    let lone = &rt.state.row_menu.as_ref().unwrap().items[3];
    assert_eq!(lone.submenu, None);
    assert_eq!(lone.action, "header:review:casper");

    // Two reviewers on the same agent: folded row, no pair below a hairline.
    let mut rt = window_with_team(
        "codex",
        vec![teammate("ash", "Ash", "claude"), teammate("booty", "Booty", "claude")],
        false,
    );
    press(&mut rt, "thread-header-more");
    let review = rt.state.row_menu.as_ref().unwrap().items[3].clone();
    assert_eq!(review.label, "Ask for a review");
    let sub = review.submenu.expect("submenu");
    assert_eq!(sub.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), vec!["Ash", "Booty"]);
    assert!(sub.iter().all(|i| !i.divider_above));

    // Nobody to ask (only the author): absent.
    let mut rt = window_with_team("codex", vec![], false);
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Open in terminal (Codex)", "Ask on the side", "Send feedback", "Delete conversation"]);

    // While the turn is running: absent even with reviewers on the team.
    let mut rt = window_with_team(
        "codex",
        vec![teammate("booty", "Booty", "claude"), teammate("vale", "Vale", "opencode")],
        true,
    );
    press(&mut rt, "thread-header-more");
    assert_eq!(labels(&rt), vec!["Verbose", "Ask on the side", "Send feedback"]);
}

// Lane check 23 Nov: the author's agent is the one the newest turn ran on (`run.data?.runtime ?? run.runtime`), not the
// header's: a conversation moved from Codex to Claude Code pairs reviewers away from Claude Code.
#[test]
fn review_pair_avoids_the_agent_the_newest_turn_ran_on_not_the_headers() {
    let mut rt = window_with_team(
        "claude",
        vec![teammate("ash", "Ash", "codex"), teammate("booty", "Booty", "claude"), teammate("vale", "Vale", "opencode")],
        false,
    );
    if let Some(pane) = rt.state.ledger.as_mut() {
        pane.header.runtime = Some("codex".into());
    }
    for _ in 0..3 {
        rt.frame(0.05);
    }
    press(&mut rt, "thread-header-more");
    let review = rt.state.row_menu.as_ref().unwrap().items[3].clone();
    let pair = review.submenu.expect("submenu").into_iter().find(|i| i.divider_above).expect("a pair");
    assert_eq!(pair.action, "header:review-pair:ash:vale", "{}", pair.label);
}

// App.tsx:10419-10450 and shell.css:15856-15874 at 3f8b2e0b2: More actions and the folder button draw as
// .lc-headicon (30x30, radius-control, 15px glyph in --lc-text-muted at rest), with aria-label and title "More actions".
#[test]
fn header_more_and_folder_buttons_match_electron_headicon_in_dark_and_light() {
    for dark in [true, false] {
        let mut s = window(false).state;
        s.appearance = Some(dark);
        s.home.folder_path = Some("/tmp/shop".into());
        let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(dark, 1.0));
        for _ in 0..5 {
            rt.frame(0.05);
        }
        let l = crate::look::controls::Look::new(dark);
        let elements = rt.elements();
        for (key, want_label, want_help) in [
            ("thread-header-more", "More actions", "More actions"),
            ("thread-header-folder", "Open shop in the file manager", "Open the folder: /tmp/shop"),
        ] {
            let idx = elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            let btn = &elements[idx];
            assert_eq!(btn.role, "button", "{key}");
            assert_eq!(btn.label.as_deref(), Some(want_label), "{key}");
            assert_eq!(btn.help.as_deref(), Some(want_help), "{key}");
            assert!((btn.rect[2] - 30.0).abs() < 0.5 && (btn.rect[3] - 30.0).abs() < 0.5, "{key}: {:?}", btn.rect);
            assert!((btn.radius - l.t.px("radius-control")).abs() < 0.5, "{key}: radius {}", btn.radius);
            let icon = elements.iter().find(|e| !e.exiting && e.parent == Some(idx))
                .unwrap_or_else(|| panic!("missing icon child for {key}"));
            assert!((icon.rect[2] - 15.0).abs() < 0.5 && (icon.rect[3] - 15.0).abs() < 0.5, "{key} icon: {:?}", icon.rect);
            assert_eq!(icon.text_color, Some(l.c("text-muted")), "{key} icon must rest in text-muted (shell.css:15866)");
        }
    }
}

// case: App.tsx:10504–10507 — the More button takes its title and accessible name from the conversation header.
#[test]
fn conversation_more_uses_electrons_title_word_for_word() {
    const APP: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
    let (_, more) = APP.split_once("aria-label=\"More actions\"").expect("Electron's conversation More button");
    let source = more.split("</button>").next().unwrap();
    let (_, title) = source.split_once("title=\"").expect("the same button's title");
    let title = title.split('"').next().unwrap();

    let rt = window(false);
    let drawn = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("thread-header-more"))
        .expect("the conversation header draws its More button");
    assert_eq!(drawn.label.as_deref(), Some("More actions"));
    assert_eq!(drawn.help.as_deref(), Some(title));
}

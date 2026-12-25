//! routines.test.ts, "saving a conversation as a routine" and draftName, one Rust test per case.
use super::*;

fn turn(id: &str, prompt: &str, follows: Option<&str>, started_by: Option<&str>) -> Metadata {
    Metadata {
        mission_id: id.into(),
        prompt: prompt.into(),
        runtime: "cursor".into(),
        model: "composer-2.5".into(),
        parent: follows.map(str::to_owned),
        continues_reason: follows.map(|_| "follow-up".to_owned()),
        started_by_kind: started_by.map(str::to_owned),
        ..Default::default()
    }
}
fn index(missions: &[Metadata]) -> HashMap<String, Metadata> {
    missions.iter().map(|m| (m.mission_id.clone(), m.clone())).collect()
}
/// Every turn completed, unless named otherwise.
fn phases(of: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |id| Some(of.iter().find(|(m, _)| *m == id).map_or("completed", |(_, p)| *p).to_owned())
}

#[test]
fn is_named_after_what_the_person_typed_not_the_attachment_line() {
    let missions = [turn("m1", &crate::attachments::with_attachments("Summarise the notes.", &["notes.md".to_owned()]), None, None)];
    let draft = routine_draft(&missions[0], &index(&missions), phases(&[])).unwrap();
    assert_eq!(draft.name, "Summarise the notes.");
    // The step keeps its file, so a replay reads it again.
    assert!(draft.steps[0].contains("notes.md"));
}

#[test]
fn takes_the_words_a_person_typed_on_each_turn_in_order_with_where_each_came_from() {
    let missions = [
        turn("m1", "Read status.ts and summarise it.", None, None),
        turn("m2", "Now list every file, one per line.", Some("m1"), None),
        turn("m3", "Say done.", Some("m2"), None),
    ];
    let draft = routine_draft(&missions[2], &index(&missions), phases(&[])).unwrap();
    assert_eq!(draft.steps, ["Read status.ts and summarise it.", "Now list every file, one per line.", "Say done."]);
    assert_eq!(draft.learned_from, ["m1", "m2", "m3"]);
    assert_eq!(draft.name, "Read status.ts and summarise it.");
    assert!(!draft.truncated);
}

#[test]
fn drops_turns_the_host_wrote_whatever_started_them() {
    let missions = [
        turn("m1", "Read status.ts.", None, None),
        turn("m2", "Booty (Custom) replied to you; it is quoted below...", Some("m1"), Some("relay")),
        turn("m3", "Pick this back up from its last checkpoint...", Some("m2"), Some("resume")),
        turn("m4", "List every file.", Some("m3"), None),
    ];
    let draft = routine_draft(&missions[3], &index(&missions), phases(&[])).unwrap();
    assert_eq!(draft.steps, ["Read status.ts.", "List every file."]);
    assert_eq!(draft.learned_from, ["m1", "m4"]);
}

#[test]
fn leaves_out_a_turn_the_person_stopped_and_keeps_the_ones_that_worked() {
    let missions = [
        turn("m1", "Read status.ts.", None, None),
        turn("m2", "Delete everything in dist.", Some("m1"), None),
        turn("m3", "List every file.", Some("m2"), None),
    ];
    let draft = routine_draft(&missions[2], &index(&missions), phases(&[("m2", "cancelled")])).unwrap();
    assert_eq!(draft.steps, ["Read status.ts.", "List every file."]);
}

#[test]
fn still_offers_a_conversation_whose_every_turn_failed_less_the_ones_stopped() {
    let missions = [turn("m1", "Summarise the report.", None, None), turn("m2", "Not this one.", Some("m1"), None)];
    let draft = routine_draft(&missions[1], &index(&missions), phases(&[("m1", "failed"), ("m2", "cancelled")])).unwrap();
    assert_eq!(draft.steps, ["Summarise the report."]);
}

#[test]
fn has_nothing_to_save_when_a_person_typed_nothing_in_it() {
    let relayed = turn("m1", "Wren asked you to...", None, Some("relay"));
    assert_eq!(routine_draft(&relayed, &index(std::slice::from_ref(&relayed)), phases(&[])), None);
    let empty = turn("m1", "   ", None, None);
    assert_eq!(routine_draft(&empty, &index(std::slice::from_ref(&empty)), phases(&[])), None);
}

#[test]
fn cuts_a_long_conversation_at_the_limit_and_says_it_was_cut() {
    let missions: Vec<Metadata> = (1..=MAX_ROUTINE_STEPS + 3)
        .map(|i| {
            let follows = (i > 1).then(|| format!("m{}", i - 1));
            turn(&format!("m{i}"), &format!("step {i}"), follows.as_deref(), None)
        })
        .collect();
    let draft = routine_draft(missions.last().unwrap(), &index(&missions), phases(&[])).unwrap();
    assert_eq!(draft.steps.len(), MAX_ROUTINE_STEPS);
    assert_eq!(draft.steps.last().unwrap(), &format!("step {MAX_ROUTINE_STEPS}"));
    assert_eq!(draft.learned_from.len(), MAX_ROUTINE_STEPS);
    assert!(draft.truncated);
}

#[test]
fn names_itself_from_the_first_step_on_a_word_boundary_without_pretending_to_be_short() {
    assert_eq!(draft_name("  Read   status.ts\nand summarise  "), "Read status.ts and summarise");
    let long = draft_name("Read every file in this workspace and write a summary of what the project is for");
    assert!(long.ends_with("..."));
    assert!(long.chars().count() <= 63);
    assert!(!long.contains("  "));
    // Cut on the last space past the 24th character, never mid-word.
    assert_eq!(long, "Read every file in this workspace and write a summary of...");
}

// ---- cases the breaks asked for -----------------------------------------------------------------------------------

#[test]
fn where_some_turns_worked_only_those_are_kept() {
    let missions = [turn("m1", "Try the flaky thing.", None, None), turn("m2", "Summarise the report.", Some("m1"), None)];
    let draft = routine_draft(&missions[1], &index(&missions), phases(&[("m1", "failed")])).unwrap();
    assert_eq!(draft.steps, ["Summarise the report."]);
    assert_eq!(draft.learned_from, ["m2"]);
}

#[test]
fn a_name_with_no_space_late_enough_is_cut_where_it_reaches_the_limit() {
    let long = format!("Read {}", "x".repeat(70));
    assert_eq!(draft_name(&long), format!("Read {}...", "x".repeat(55)));
}

#[test]
fn a_turn_carried_to_another_agent_gives_the_words_the_person_typed_not_the_briefing() {
    let first = turn("m1", "Read status.ts.", None, None);
    let mut carried = turn("m2", &format!("You are continuing a conversation another agent started...{}List every file.", crate::conversation_turns::INSTRUCTION_SECTION), Some("m1"), None);
    carried.continues_reason = Some("route-switch".into());
    let missions = [first, carried];
    let draft = routine_draft(&missions[1], &index(&missions), phases(&[])).unwrap();
    assert_eq!(draft.steps.last().map(String::as_str), Some("List every file."));
    assert!(!draft.steps.iter().any(|s| s.contains("You are continuing")));
}

// ---- the shelf's finished conversations (savableConversations.ts) -------------------------------------------------

fn row(id: &str, state: &str, updated: &str) -> crate::engine::ConversationRow {
    crate::engine::ConversationRow {
        id: id.into(),
        teammate: "Wren".into(),
        title: id.into(),
        started_by: "the person".into(),
        state: state.into(),
        updated: updated.into(),
    }
}

#[test]
fn the_shelf_offers_finished_conversations_only_newest_first_and_four_at_most() {
    let rows = [
        row("old", "completed", "2026-09-10T01:00:00.000Z"),
        row("running", "running", "2026-09-10T09:00:00.000Z"),
        row("stopped", "cancelled", "2026-09-10T08:00:00.000Z"),
        row("failed", "failed", "2026-09-10T07:00:00.000Z"),
        row("new", "completed", "2026-09-10T06:00:00.000Z"),
        row("no-time", "completed", ""),
        row("mid", "completed", "2026-09-10T03:00:00.000Z"),
        row("mid2", "completed", "2026-09-10T02:00:00.000Z"),
    ];
    let ids: Vec<_> = savable_conversations(&rows, SAVABLE_SHOWN).iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["new", "mid", "mid2", "old"]);
    // A row with no time sorts last rather than going missing.
    let all: Vec<_> = savable_conversations(&rows, 10).iter().map(|r| r.id.as_str()).collect();
    assert_eq!(all, ["new", "mid", "mid2", "old", "no-time"]);
    assert!(savable_conversations(&rows, 0).is_empty());
}

#[test]
fn turns_are_counted_in_words_a_person_says() {
    assert_eq!(turns_label(4), "4 turns");
    assert_eq!(turns_label(1), "1 turn");
    assert_eq!(turns_label(0), "1 turn");
}

#[test]
fn a_conversation_is_read_back_from_its_newest_turn_through_each_parent() {
    let missions = [
        turn("m1", "Read status.ts.", None, None),
        turn("m2", "Delete dist.", Some("m1"), None),
        turn("m3", "List every file.", Some("m2"), None),
    ];
    let reads = std::cell::RefCell::new(Vec::new());
    let saved = saved_from("m3", |id| {
        reads.borrow_mut().push(id.to_owned());
        let phase = if id == "m2" { "cancelled" } else { "completed" };
        missions.iter().find(|m| m.mission_id == id).map(|m| (m.clone(), phase.to_owned()))
    })
    .unwrap();
    assert_eq!(saved.turns, 3);
    assert_eq!(saved.chain, ["m3", "m2", "m1"]);
    assert_eq!(saved.draft.unwrap().steps, ["Read status.ts.", "List every file."]);
    assert_eq!(*reads.borrow(), ["m3", "m2", "m1"]);
}

#[test]
fn a_parent_that_loops_back_or_cannot_be_read_ends_the_walk() {
    let looped = [turn("m1", "One.", Some("m2"), None), turn("m2", "Two.", Some("m1"), None)];
    let saved = saved_from("m2", |id| looped.iter().find(|m| m.mission_id == id).map(|m| (m.clone(), "completed".to_owned()))).unwrap();
    assert!(saved.draft.is_some());
    // A missing parent: what was read still counts.
    let orphan = turn("m5", "Five.", Some("gone"), None);
    let saved = saved_from("m5", |id| (id == "m5").then(|| (orphan.clone(), "completed".to_owned()))).unwrap();
    assert_eq!(saved.draft.unwrap().steps, ["Five."]);
    assert_eq!(saved_from("nothing", |_| None), None);
}

// routine-draft.ts: the routine offered runs as the conversation's newest turn did; a record that names no mode is Ask.
#[test]
fn a_saved_conversation_offers_its_newest_turns_own_mode_and_ask_when_none_is_named() {
    for (mode, offered) in [(Some("auto"), "auto"), (Some("plan"), "plan"), (None, "ask")] {
        let mut newest = turn("m2", "Two.", Some("m1"), None);
        newest.mode = mode.map(str::to_owned);
        let mut first = turn("m1", "One.", None, None);
        first.mode = Some("accept-edits".into());
        let missions = [first, newest];
        let saved = saved_from("m2", |id| missions.iter().find(|m| m.mission_id == id).map(|m| (m.clone(), "completed".to_owned()))).unwrap();
        assert_eq!(saved.route.unwrap(), serde_json::json!({"runtime": "cursor", "model": "composer-2.5", "mode": offered}));
    }
}

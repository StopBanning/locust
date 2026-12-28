//! A long conversation in the sidebar (the dot's job 203 C, 23 Dec 2026): every one of its turns followed its parents
//! back to the first, so 300 turns cost 44,850 look-ups on every build of the list, 20 ms on its own.
use super::*;

fn turn(s: &mut State, id: &str, parent: Option<&str>, minute: usize) {
    let at = format!("2026-12-23T{:02}:{:02}:00.000Z", minute / 60, minute % 60);
    s.recent.insert(0, ConversationRow {
        id: id.into(), title: format!("Asked in {id}"), teammate: String::new(), started_by: "native".into(),
        state: "completed".into(), updated: at.clone(),
    });
    s.ledger_summaries.insert(id.into(), locust_core::ledger::Summary {
        mission_id: id.into(), parent: parent.map(Into::into), created_at: at.clone(), updated: at, ..Default::default()
    });
}

fn followed(s: &State) -> (Vec<SidebarMission>, usize) {
    PARENTS_FOLLOWED.with(|n| n.set(0));
    let rows = build_recent_missions(s);
    (rows, PARENTS_FOLLOWED.with(|n| n.get()))
}

#[test]
fn a_long_conversation_is_one_row_and_each_of_its_turns_is_followed_once() {
    let mut s = State::default();
    for at in 0..300usize {
        let parent = at.checked_sub(1).map(|before| format!("m_{before}"));
        turn(&mut s, &format!("m_{at}"), parent.as_deref(), at);
    }
    // Two more turns from the middle, and a conversation of its own.
    turn(&mut s, "m_branch", Some("m_150"), 301);
    turn(&mut s, "m_branch_2", Some("m_branch"), 302);
    turn(&mut s, "m_alone", None, 303);
    let (rows, looked) = followed(&s);
    assert_eq!(looked, 303, "one look-up a turn");
    assert_eq!(rows.iter().map(|r| (r.root_id.as_deref(), r.member_ids.len())).collect::<Vec<_>>(),
        [(Some("m_alone"), 1), (Some("m_0"), 302)]);
    assert_eq!(rows[1].title, "Asked in m_0");
    assert_eq!(rows[1].mission_id, "m_branch_2", "the newest turn nothing continues");
}

#[test]
fn records_that_continue_each_other_in_a_circle_are_still_one_row_whichever_is_read_first() {
    for newest in ["m_a", "m_b", "m_c", "m_leads_in"] {
        let mut s = State::default();
        turn(&mut s, "m_a", Some("m_c"), 1);
        turn(&mut s, "m_b", Some("m_a"), 2);
        turn(&mut s, "m_c", Some("m_b"), 3);
        turn(&mut s, "m_leads_in", Some("m_b"), 0);
        turn(&mut s, "m_itself", Some("m_itself"), 5);
        let at = s.recent.iter().position(|r| r.id == newest).unwrap();
        let row = s.recent.remove(at);
        s.recent.insert(0, row);
        let (rows, looked) = followed(&s);
        assert_eq!(looked, 5);
        let mut found: Vec<_> = rows.iter().map(|r| (r.root_id.clone().unwrap(), r.member_ids.len())).collect();
        found.sort();
        assert_eq!(found, [("m_a".to_owned(), 4), ("m_itself".to_owned(), 1)], "{newest} first: the oldest of the circle, never the branch into it");
    }
}

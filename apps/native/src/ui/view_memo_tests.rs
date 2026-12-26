//! The sidebar's conversation list is built once per build of the window, and never kept past it.
use crate::sidebar::RECENT_BUILDS;
use crate::{ConversationRow, State, Teammate};

const AT: &str = "2026-11-27T05:00:00.000Z";

fn listed(s: &mut State, id: &str, state: &str) {
    s.recent.push(ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Wren".into(),
        started_by: "native".into(), state: state.into(), updated: AT.into() });
}

fn window(rows: usize) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    for n in 0..rows {
        listed(&mut s, &format!("m_{n}"), if n == 0 { "running" } else { "completed" });
    }
    s
}

fn builds() -> usize {
    RECENT_BUILDS.with(|n| n.get())
}

// case: one build of the window, with a turn running, builds the sidebar's list once however many parts ask for it
#[test]
fn one_build_of_the_window_builds_the_sidebar_list_once() {
    let mut rt = rune::Runtime::new(window(40), crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let (before, commits) = (builds(), rt.stats.commits);
    rt.update(|s, _| s.chip_hover = !s.chip_hover);
    rt.frame(0.05);
    let (during, rebuilt) = (builds() - before, usize::try_from(rt.stats.commits - commits).expect("a frame count fits a usize"));
    assert!(rebuilt > 0, "the update rebuilt the window");
    assert_eq!(during, rebuilt, "{rebuilt} builds of the window built the sidebar's list {during} times");
}

// case: outside a build every ask builds the list again, so a handler never reads one made before it changed the state
#[test]
fn outside_a_build_the_list_is_made_from_the_state_as_it_is() {
    let mut s = window(3);
    let before = builds();
    assert_eq!(crate::sidebar::recent_missions(&s).len(), 3);
    listed(&mut s, "m_new", "completed");
    assert_eq!(crate::sidebar::recent_missions(&s).len(), 4, "a row listed after the last ask is in the next");
    assert_eq!(builds() - before, 2);
}

// case: a value kept during a build is gone once the build returns
#[test]
fn a_kept_list_is_dropped_when_its_build_returns() {
    let mut s = window(3);
    {
        let _open = s.view_memo.open();
        assert_eq!(crate::sidebar::recent_missions(&s).len(), 3);
        let before = builds();
        assert_eq!(crate::sidebar::recent_missions(&s).len(), 3);
        assert_eq!(builds() - before, 0, "asked again in the same build, it is not built again");
    }
    listed(&mut s, "m_new", "completed");
    assert_eq!(crate::sidebar::recent_missions(&s).len(), 4, "the next ask sees the row listed since");
}

// case: once its build returns the memo is closed, not only emptied: two asks after it, either side of a change, each
// see the state as it is then
#[test]
fn after_its_build_two_asks_either_side_of_a_change_each_see_it() {
    let mut s = window(3);
    {
        let _open = s.view_memo.open();
        assert_eq!(crate::sidebar::recent_missions(&s).len(), 3);
    }
    assert_eq!(crate::sidebar::recent_missions(&s).len(), 3);
    listed(&mut s, "m_new", "completed");
    assert_eq!(crate::sidebar::recent_missions(&s).len(), 4, "an ask after the build keeps nothing for the next");
}

// case: the poll asks the last build whether a drawn row shimmers, so a poll builds no list of its own
#[test]
fn the_poll_takes_the_shimmer_from_the_last_build() {
    let mut rt = rune::Runtime::new(window(40), crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(rt.state.view_memo.shimmer(), Some(true), "the build saw the running row");
    let before = builds();
    for _ in 0..50 {
        assert!(crate::sidebar::shimmering_as_built(&rt.state), "a drawn running row shimmers");
    }
    assert_eq!(builds() - before, 0, "50 polls built the sidebar's list {} times", builds() - before);
    // Once the row is done, the next build says so.
    rt.update(|s, _| s.recent[0].state = "completed".into());
    rt.frame(0.05);
    assert_eq!(rt.state.view_memo.shimmer(), Some(false));
    assert!(!crate::sidebar::shimmering_as_built(&rt.state));
}

// case: before any build the poll asks the list itself
#[test]
fn before_any_build_the_poll_asks_the_list() {
    let s = window(3);
    assert_eq!(s.view_memo.shimmer(), None);
    assert!(crate::sidebar::shimmering_as_built(&s));
}

// case: the teammates file is read once per build, and every time outside one
#[test]
fn the_teammates_file_is_read_once_per_build() {
    let s = window(1);
    let reads = std::cell::Cell::new(0);
    let read = || {
        reads.set(reads.get() + 1);
        Some(serde_json::json!({"teammates": []}))
    };
    assert!(s.view_memo.team(read).is_some());
    assert!(s.view_memo.team(read).is_some());
    assert_eq!(reads.get(), 2, "outside a build each ask reads the file");
    {
        let _open = s.view_memo.open();
        assert!(s.view_memo.team(read).is_some());
        assert!(s.view_memo.team(read).is_some());
        assert_eq!(reads.get(), 3, "inside a build the second ask reads nothing");
    }
    assert!(s.view_memo.team(read).is_some());
    assert_eq!(reads.get(), 4, "the build's copy is gone once it returns");
}

/// Perf pass step 2 (11 Dec): the teammates file is read again only when it changed on disk, and a change is always
/// seen by the next build (the stale-row test every new cache gets).
#[test]
fn the_teammates_file_is_read_again_only_when_it_changes_and_a_change_is_seen() {
    use super::TEAM_FILE_READS;
    let (_dir, store) = crate::org::tests::temp_store();
    let roster = |own: bool| {
        let mut row = serde_json::json!({"teammateId": "tm_wren"});
        if own {
            row["worktree"] = serde_json::json!(true);
        }
        store.save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [row]})).unwrap();
    };
    let own = |s: &State| super::team(s).is_some_and(|team| team["teammates"][0]["worktree"] == true);
    roster(false);
    let mut s = window(1);
    s.data = Some(store.clone());
    let reads = || TEAM_FILE_READS.with(std::cell::Cell::get);
    let start = reads();
    for _ in 0..3 {
        let _build = s.view_memo.open();
        assert!(!own(&s));
    }
    assert_eq!(reads() - start, 1, "three builds of an unchanged file read it once");
    roster(true);
    {
        let _build = s.view_memo.open();
        assert!(own(&s), "the build after the file changed sees the change");
    }
    assert_eq!(reads() - start, 2);
}

#[test]
fn the_recorded_cloud_turns_are_read_once_a_build_and_again_by_the_next() {
    let s = State::default();
    let reads = std::cell::Cell::new(0);
    let read = || { reads.set(reads.get() + 1); Some(Default::default()) };
    for build in 1..=2 {
        let _open = s.view_memo.open();
        for _turn in 0..3 { assert!(s.view_memo.cloud_turns(read).is_some()); }
        assert_eq!(reads.get(), build, "one look for every turn of a build");
    }
    s.view_memo.cloud_turns(read);
    assert_eq!(reads.get(), 3, "nothing outside a build is told a kept answer");
}

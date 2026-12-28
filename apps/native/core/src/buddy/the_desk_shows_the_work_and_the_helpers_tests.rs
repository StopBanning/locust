use super::super::board::{Board, BuddyState, Change, Key, Source};
use super::super::claude_events::changes_from_hook;
use super::*;
use serde_json::json;

const SHOW_MS: u64 = 6_000;

/// A board that hears hooks as the running buddy does.
#[derive(Default)]
struct Heard(Board);

impl Heard {
    fn hook(&mut self, session: &str, event: &str, extra: Value, now: u64) {
        let mut body = json!({ "session_id": session, "cwd": "/w", "hook_event_name": event });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        for change in changes_from_hook(&body, None) {
            self.0.apply(change, now);
        }
        self.0.at_desk(&Key { source: Source::ClaudeCode, id: session.to_owned() }, &body, now);
    }
    fn mood(&self, now: u64) -> BuddyState {
        self.0.mood(now, SHOW_MS)
    }
    fn screen(&self, now: u64) -> Option<Screen> {
        self.0.screen(self.mood(now), now, SHOW_MS).map(|(screen, _)| screen)
    }
    fn helpers(&self) -> Vec<(&str, bool, bool)> {
        self.0.helpers().into_iter().map(|h| (h.name.as_str(), h.asks, h.done_ms.is_some())).collect()
    }
}

fn tool(name: &str, id: &str) -> Value {
    json!({ "tool_name": name, "tool_use_id": id, "tool_input": {} })
}

fn by(agent: &str, name: &str, id: &str) -> Value {
    json!({ "tool_name": name, "tool_use_id": id, "tool_input": {}, "agent_id": agent, "agent_type": "general-purpose" })
}

fn running(ids: &[&str]) -> Value {
    let tasks: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "type": "subagent", "status": "running", "agent_type": "general-purpose" })).collect();
    json!({ "background_tasks": tasks })
}

#[test]
fn the_screen_follows_the_tool_and_goes_back_to_thinking() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    assert_eq!(b.screen(10), Some(Screen::Thinking));
    b.hook("a", "PreToolUse", tool("Bash", "1"), 100);
    assert_eq!(b.screen(60_000), Some(Screen::Command), "for as long as it runs");
    b.hook("a", "PostToolUse", tool("Bash", "1"), 60_000);
    assert_eq!(b.screen(60_100), Some(Screen::Command), "a moment longer, or quick ones would only flash by");
    assert_eq!(b.screen(60_000 + LINGERS_MS), Some(Screen::Thinking));
}

#[test]
fn with_two_tools_at_once_the_one_still_running_shows() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    b.hook("a", "PreToolUse", tool("Bash", "slow"), 100);
    b.hook("a", "PreToolUse", tool("Read", "quick"), 110);
    assert_eq!(b.screen(120), Some(Screen::Read));
    b.hook("a", "PostToolUse", tool("Read", "quick"), 130);
    assert_eq!(b.screen(9_000), Some(Screen::Command));
}

#[test]
fn a_tool_is_known_by_its_name() {
    let known = [
        ("Edit", Screen::Edit), ("Write", Screen::Edit), ("Grep", Screen::Read), ("WebSearch", Screen::Web), ("mcp__claufari__navigate", Screen::Web),
        ("mcp__claude-in-chrome__computer", Screen::Web), ("mcp__govee__set_lights", Screen::Tool), ("Agent", Screen::Team), ("SomethingNew", Screen::Tool),
    ];
    for (name, screen) in known {
        assert_eq!(screen_for(name), screen, "{name}");
    }
}

/// The order and the fields are those of a real run of Claude Code 2.1.351 with two subagents (27 Dec).
#[test]
fn helpers_come_get_their_names_and_go_as_claude_code_says() {
    let mut b = Heard::default();
    let sent = |id: &str, what: &str| json!({ "tool_name": "Agent", "tool_use_id": what, "tool_input": { "subagent_type": "general-purpose" },
        "tool_response": { "isAsync": true, "status": "async_launched", "agentId": id, "description": what } });
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    b.hook("a", "PreToolUse", tool("Agent", "Read a.txt file"), 10);
    b.hook("a", "SubagentStart", json!({ "agent_id": "one", "agent_type": "general-purpose" }), 20);
    assert_eq!(b.helpers(), [("general-purpose", false, false)]);
    b.hook("a", "PostToolUse", sent("one", "Read a.txt file"), 30);
    // The second is named before it starts.
    b.hook("a", "PostToolUse", sent("two", "Wait, then read"), 40);
    b.hook("a", "SubagentStart", json!({ "agent_id": "two", "agent_type": "general-purpose" }), 50);
    b.hook("a", "PreToolUse", by("one", "Read", "r"), 60);
    assert_eq!(b.helpers(), [("Read a.txt file", false, false), ("Wait, then read", false, false)]);
    let mut stop = running(&["one", "two"]);
    stop.as_object_mut().unwrap().extend(json!({ "agent_id": "one", "agent_type": "general-purpose" }).as_object().unwrap().clone());
    b.hook("a", "SubagentStop", stop, 100);
    assert_eq!(b.helpers(), [("Read a.txt file", false, true), ("Wait, then read", false, false)], "Claude Code still lists the one that is stopping");
    b.hook("a", "Stop", running(&["two"]), 200);
    b.0.prune(100 + LEAVES_MS);
    assert_eq!(b.helpers(), [("Wait, then read", false, false)]);
    assert_eq!(b.screen(100_000), Some(Screen::Team), "the turn is over and its helper is still at it");
    b.hook("a", "SubagentStop", json!({ "agent_id": "two" }), 100_000);
    b.0.prune(100_000 + LEAVES_MS);
    assert_eq!((b.helpers().len(), b.screen(110_000)), (0, None), "the desk is clear");
}

#[test]
fn a_missed_event_is_put_right_when_the_turn_ends() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    // Older lines in Claude Code's settings send neither SubagentStart nor SubagentStop.
    b.hook("a", "PreToolUse", by("one", "Read", "r"), 10);
    b.hook("a", "PreToolUse", by("two", "Bash", "s"), 20);
    assert_eq!(b.helpers().len(), 2, "a helper that does something is there");
    b.hook("a", "Stop", running(&["two", "three"]), 30);
    b.0.prune(30 + LEAVES_MS);
    let ids: Vec<&str> = b.0.helpers().iter().map(|h| h.id.as_str()).collect();
    assert_eq!(ids, ["two", "three"]);
}

#[test]
fn a_late_event_does_not_bring_a_helper_back_but_being_sent_again_does() {
    let mut b = Heard::default();
    b.hook("a", "SubagentStart", json!({ "agent_id": "one" }), 0);
    b.hook("a", "SubagentStop", json!({ "agent_id": "one" }), 10);
    b.hook("a", "PostToolUse", by("one", "Read", "r"), 11);
    assert_eq!(b.helpers(), [("", false, true)]);
    b.0.prune(10 + LEAVES_MS);
    b.hook("a", "PostToolUse", by("one", "Read", "r"), 5_000);
    assert!(b.helpers().is_empty());
    b.hook("a", "SubagentStart", json!({ "agent_id": "one" }), 6_000);
    assert_eq!(b.helpers(), [("", false, false)]);
}

#[test]
fn a_helper_that_waits_for_a_yes_is_the_one_that_asks() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    for (id, at) in [("one", 1), ("two", 2)] {
        b.hook("a", "SubagentStart", json!({ "agent_id": id, "agent_type": id }), at);
    }
    b.hook("a", "PermissionRequest", by("two", "Bash", "s"), 10);
    assert_eq!(b.helpers(), [("two", true, false), ("one", false, false)], "it comes first, so it is never one of those left out");
    assert_eq!(b.screen(11), Some(Screen::Asking));
    b.hook("a", "PostToolUse", by("two", "Bash", "s"), 500);
    assert!(b.helpers().iter().all(|(_, asks, _)| !asks));
}

#[test]
fn a_hand_goes_down_as_soon_as_the_ask_is_answered() {
    // The yes itself is no event of the helper's: what it asked for may run for minutes before one comes.
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    b.hook("a", "PermissionRequest", by("one", "Bash", "s"), 10);
    b.hook("a", "PreToolUse", tool("Read", "r"), 20);
    assert_eq!(b.helpers(), [("general-purpose", true, false)], "another tool starting is not an answer");
    b.0.apply(Change::Answered { key: Key { source: Source::ClaudeCode, id: "a".into() }, ask: None }, 30);
    assert_eq!((b.helpers(), b.mood(31)), (vec![("general-purpose", false, false)], BuddyState::Working));
}

#[test]
fn a_helper_that_goes_on_after_esc_is_seen_again() {
    let start = || {
        let mut b = Heard::default();
        b.hook("a", "UserPromptSubmit", json!({}), 0);
        b.hook("a", "SubagentStart", json!({ "agent_id": "one" }), 10);
        b.hook("a", "Interrupt", json!({}), 1_000);
        b.0.prune(1_000 + LEAVES_MS);
        // What was cut off ends late; that alone is no sign of life.
        b.hook("a", "PostToolUseFailure", by("one", "Bash", "s"), 4_000);
        assert!(b.helpers().is_empty());
        b
    };
    let mut b = start();
    b.hook("a", "PreToolUse", by("one", "Read", "r"), 5_000);
    assert_eq!(b.helpers().len(), 1, "it starts something");
    let mut b = start();
    b.hook("a", "Stop", running(&["one"]), 5_000);
    assert_eq!(b.helpers().len(), 1, "Claude Code lists it as running");
    // Control: one said to be done stays away.
    b.hook("a", "SubagentStop", json!({ "agent_id": "one" }), 6_000);
    b.0.prune(6_000 + LEAVES_MS);
    b.hook("a", "PreToolUse", by("one", "Read", "r2"), 9_000);
    assert!(b.helpers().is_empty());
}

#[test]
fn a_helpers_own_tools_never_reach_the_big_screen() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    b.hook("a", "PreToolUse", by("one", "WebFetch", "w"), 10);
    assert_eq!(b.screen(20), Some(Screen::Thinking));
}

#[test]
fn esc_ends_the_turn_at_once() {
    let mut b = Heard::default();
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    b.hook("a", "PreToolUse", tool("Bash", "1"), 10);
    b.hook("a", "SubagentStart", json!({ "agent_id": "one" }), 20);
    b.hook("a", "Interrupt", json!({}), 1_000);
    assert_eq!(b.mood(1_001), BuddyState::Idle);
    b.0.prune(1_000 + LEAVES_MS);
    assert_eq!((b.screen(3_000), b.helpers().len()), (None, 0));
    b.hook("a", "PostToolUseFailure", tool("Bash", "1"), 3_000);
    assert_eq!(b.mood(3_001), BuddyState::Idle, "the tool that was cut off does not wake it");
    b.hook("a", "UserPromptSubmit", json!({}), 4_000);
    assert_eq!(b.mood(4_001), BuddyState::Working);
}

#[test]
fn a_finished_chat_no_longer_hides_the_work_in_another() {
    let mut b = Heard::default();
    b.hook("busy", "UserPromptSubmit", json!({}), 0);
    b.hook("busy", "PreToolUse", tool("Edit", "1"), 10);
    b.hook("short", "UserPromptSubmit", json!({}), 20);
    b.hook("short", "Stop", json!({}), 1_000);
    assert_eq!((b.mood(1_001), b.screen(1_001)), (BuddyState::Ready, Some(Screen::Done)), "first it is happy about it");
    assert_eq!((b.mood(1_000 + SHOW_MS), b.screen(1_000 + SHOW_MS)), (BuddyState::Working, Some(Screen::Edit)));
    b.hook("busy", "Stop", json!({}), 20_000);
    assert_eq!(b.screen(20_001), Some(Screen::Done));
    assert_eq!((b.mood(30_000), b.screen(30_000)), (BuddyState::Ready, None), "nothing going on, no desk");
}

#[test]
fn packing_the_conversation_shows_even_between_turns() {
    let mut b = Heard::default();
    b.hook("a", "SessionStart", json!({}), 0);
    assert_eq!(b.screen(1), None);
    b.hook("a", "PreCompact", json!({ "trigger": "manual" }), 10);
    assert_eq!(b.screen(11), Some(Screen::Packing));
    b.hook("a", "PostCompact", json!({ "trigger": "manual" }), 20);
    assert_eq!(b.screen(21), None);
}

#[test]
fn a_session_never_holds_more_than_its_most() {
    let mut b = Heard::default();
    for n in 0..200 {
        b.hook("a", "SubagentStart", json!({ "agent_id": format!("h{n}") }), n);
    }
    assert_eq!(b.helpers().len(), MOST);
}

#[test]
fn the_list_says_how_many_helpers_a_chat_has_at_work() {
    let mut b = Heard::default();
    let row = |b: &Heard| super::super::words::row_state(b.0.rows()[0]);
    b.hook("a", "UserPromptSubmit", json!({}), 0);
    assert_eq!(row(&b), "working");
    b.hook("a", "SubagentStart", json!({ "agent_id": "one" }), 10);
    assert_eq!(row(&b), "working · 1 helper at work");
    b.hook("a", "SubagentStart", json!({ "agent_id": "two" }), 20);
    b.hook("a", "Stop", running(&["one", "two"]), 30);
    assert_eq!(row(&b), "finished · 2 helpers at work");
    b.hook("a", "SubagentStop", json!({ "agent_id": "one" }), 40);
    b.hook("a", "SubagentStop", json!({ "agent_id": "two" }), 50);
    assert_eq!(row(&b), "finished");
}

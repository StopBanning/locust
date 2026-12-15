use super::*;

fn entry(sequence: u64, text: &str, operation: &str, final_: bool) -> Value {
    serde_json::json!({"recordType":"mission.event", "event":{
        "type":"message.delta", "sequence":sequence,
        "payload":{"itemId":"reply", "text":text, "operation":operation, "final":final_}
    }})
}

// Electron: apps/desktop/src/shared/messageFragments.ts:65-88,93-104.
#[test]
fn streamed_reply_visits_each_fragment_once() {
    let mut transcript = Transcript::default();
    FRAGMENT_VISITS.with(|count| count.set(0));
    for n in 1..=1000 {
        transcript.apply(vec![entry(n, "x", "append", n == 1000)]);
    }
    assert_eq!(FRAGMENT_VISITS.with(|count| count.get()), 1000, "incremental fragment visits");
    let mut events = transcript.events_in_view();
    let held = events.next().unwrap();
    assert_eq!(held["sequence"], 1);
    assert_eq!(held["payload"]["text"], "x".repeat(1000));
    assert_eq!(held["payload"]["operation"], "replace");
    assert_eq!(held["payload"]["final"], true);
    assert_eq!(transcript.message_end["reply"], 1000);
    assert_eq!(events.next(), None);
}

// Electron: apps/desktop/src/shared/messageFragments.ts:93-104,129-165.
#[test]
fn streamed_reply_keeps_sequence_replacement_and_restated_boundary() {
    let mut transcript = Transcript::default();
    for (seq, text, op, done) in [
        (10, "old", "append", false),
        (30, "✦", "append", false),
        (20, "new", "replace", false),
        (40, "new✦", "append", false),
        (50, "two", "append", false),
        (60, " parts", "append", true),
    ] {
        transcript.apply(vec![entry(seq, text, op, done)]);
    }
    let events: Vec<_> = transcript.events_in_view().collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["sequence"], 10);
    assert_eq!(events[0]["payload"]["text"], "new✦");
    assert_eq!(events[0]["payload"]["final"], true);
    assert_eq!(events[1]["sequence"], 50);
    assert_eq!(events[1]["payload"]["itemId"], "reply#2");
    assert_eq!(events[1]["payload"]["text"], "two parts");
    assert_eq!(events[1]["payload"]["final"], true);
}

// Electron: apps/desktop/src/shared/messageFragments.ts:65-88,93-104.
// A duplicate is invisible on arrival, but the old ordered replay uses its source on the next arrival.
#[test]
fn duplicate_fragment_is_not_drawn_twice_and_next_real_fragment_rejoins_it() {
    let mut transcript = Transcript::default();
    for (sequence, text) in [(1, "one"), (2, " two"), (2, " new"), (3, " last")] {
        transcript.apply(vec![entry(sequence, text, "append", false)]);
        if text == " new" {
            assert_eq!(transcript.events[&1]["payload"]["text"], "one two");
        }
    }
    assert_eq!(transcript.events[&1]["payload"]["text"], "one new last");
    assert_eq!(transcript.message_end["reply"], 3);
}

// Electron: apps/desktop/src/shared/messageFragments.ts:65-77; once an event falls out of the
// visible window the next arrival starts fresh, not with words from the forgotten reply.
#[test]
fn evicting_a_reply_does_not_resurrect_its_fragments() {
    let mut transcript = Transcript::default();
    let reply_at = OPENING_EVENTS as u64 + 1;
    for sequence in 1..=(EVENT_WINDOW as u64 + 1) {
        let event = if sequence == reply_at {
            entry(sequence, "forgotten", "append", false)["event"].clone()
        } else {
            serde_json::json!({"type":"notice", "sequence":sequence})
        };
        transcript.hold(sequence, &event);
    }
    let next = EVENT_WINDOW as u64 + 2;
    transcript.hold(next, &entry(next, "fresh", "append", false)["event"]);
    assert_eq!(transcript.events[&next]["payload"]["text"], "fresh");
    assert!(!transcript.events.contains_key(&reply_at));
}

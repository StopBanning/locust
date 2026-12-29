//! What counts as "only more words of the arriving reply": the window keeps its finished rows on this answer alone, so
//! anything else, however small, has to be told apart from it.
use super::*;

fn running() -> Snapshot {
    Snapshot {
        items: vec![
            Item::User("A question".into()),
            Item::Assistant { item_id: "done".into(), text: "A finished piece.".into(), r#final: true },
            Item::Assistant { item_id: "now".into(), text: "The answer".into(), r#final: false },
        ],
        tip: "tip".into(),
        running: true,
        tip_receipt: Some(TipReceiptFacts { events: 4, truncated: false, cost: None }),
        ..Snapshot::default()
    }
}

fn words(next: &mut Snapshot, more: &str) {
    let Some(Item::Assistant { text, .. }) = next.items.last_mut() else { unreachable!() };
    text.push_str(more);
}

/// Whether `change`, beside a few more words, still counts as words alone.
fn with(change: impl FnOnce(&mut Snapshot)) -> bool {
    let was = running();
    let mut next = was.clone();
    words(&mut next, " goes on");
    change(&mut next);
    was.only_words_arrived(&was.items, &next)
}

#[test]
fn more_words_and_their_receipt_are_only_words() {
    assert!(with(|_| {}));
    assert!(with(|next| next.tip_receipt = Some(TipReceiptFacts { events: 9, truncated: true, cost: None })));
}

#[test]
fn any_other_fact_beside_the_words_is_more_than_words() {
    let changes: Vec<(&str, fn(&mut Snapshot))> = vec![
        ("started_label", |s| s.started_label = Some("Today".into())),
        ("started_at", |s| s.started_at = "2026-01-01T00:00:00Z".into()),
        ("started_label_minute", |s| s.started_label_minute = 7),
        ("recovery_checkpoint_label", |s| s.recovery_checkpoint_label = Some("Today".into())),
        ("peer_link_index", |s| s.peer_link_index = Some(HashMap::new())),
        ("turn_metas", |s| s.turn_metas.push(Metadata::default())),
        ("turn_edits", |s| { s.turn_edits.insert("tip".into(), None); }),
        ("cost", |s| s.cost = Some(Default::default())),
        ("tip", |s| s.tip = "another".into()),
        ("tip_decision", |s| s.tip_decision = Some(None)),
        ("running", |s| s.running = false),
        ("failed", |s| s.failed = true),
        ("host_card", |s| s.host_card = Some("It stopped".into())),
        ("interrupted", |s| s.interrupted = true),
        ("never_started", |s| s.never_started = true),
        ("busy_note", |s| s.busy_note = Some("Busy".into())),
        ("busy_continue", |s| s.busy_continue = true),
        ("next_model", |s| s.next_model = true),
        ("next_model_down", |s| s.next_model_down = true),
        ("sign_in", |s| s.sign_in = true),
        ("damaged", |s| s.damaged = true),
        ("a message above", |s| s.items[0] = Item::User("Another question".into())),
        ("one more item", |s| s.items.push(Item::User("And this".into()))),
        ("one item fewer", |s| { s.items.remove(0); }),
    ];
    for (what, change) in changes { assert!(!with(change), "{what}"); }
}

#[test]
fn a_reply_that_ends_starts_showing_or_is_replaced_is_more_than_words() {
    let last = |text: &str, id: &str, done: bool| Item::Assistant { item_id: id.into(), text: text.into(), r#final: done };
    let between = |before: Item, after: Item| {
        let (mut was, mut next) = (running(), running());
        *was.items.last_mut().unwrap() = before;
        *next.items.last_mut().unwrap() = after;
        was.only_words_arrived(&was.items, &next)
    };
    assert!(between(last("The", "now", false), last("The answer", "now", false)));
    assert!(!between(last("The", "now", false), last("The answer", "now", true)), "it ended");
    assert!(!between(last("", "now", false), last("The answer", "now", false)), "its first words");
    assert!(!between(last(" \n", "now", false), last(" \nThe", "now", false)), "its first words after a blank line");
    assert!(!between(last("The", "now", false), last("Something else", "now", false)), "other words in its place");
    assert!(!between(last("The", "now", false), last("The answer", "next", false)), "another reply");
    assert!(!between(last("The", "now", false), last("The", "now", false)), "nothing arrived");
}

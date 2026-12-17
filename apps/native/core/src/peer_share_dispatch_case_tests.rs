use crate::{people, relay::RelayedMessage, store::Store, workroom::Workroom};
use serde_json::json;

const BODY: &str = "Watch the to= attribute.";

struct Temp(std::path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dispatch(reply: &str) -> Vec<RelayedMessage> {
    let root = Temp(std::env::temp_dir().join(format!("locust-peer-dispatch-{}", crate::native::uuid_v4().unwrap())));
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({
        "schemaVersion": 1,
        "teammates": [
            {"teammateId": "tm_sender", "name": "Sender"},
            {"teammateId": "tm_gem", "name": "Gem"},
            {"teammateId": "tm_wren", "name": "Wren", "roleTitle": "Code & Migrations"},
            {"teammateId": "tm_prime", "name": "Gem (2) Prime"}
        ]
    })).unwrap();
    let (posted, relayed, warnings) = people::share_reply_for_relay(&store, "tm_sender", "mission_share", reply, None);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(posted, Workroom::for_store(&store).read().messages);
    assert_eq!(posted.len(), relayed.len());
    for (message, relay) in posted.iter().zip(&relayed) {
        assert_eq!(message.message_id, relay.message_id);
        assert_eq!(message.from.teammate_id, "tm_sender");
        assert_eq!(message.from_mission, "mission_share");
    }
    relayed
}

fn expect(attributes: &str, recipient: &str, urgent: bool) {
    let shares = dispatch(&format!("<locust-share {attributes}>{BODY}</locust-share>"));
    assert_eq!(shares.len(), 1);
    let sent = &shares[0];
    assert_eq!((sent.to_teammate_id.as_str(), sent.text.as_str(), sent.urgent, sent.defer, sent.wants_answer),
               (recipient, BODY, urgent, false, false));
}

// apps/desktop/src/shared/peer-share.test.ts:15
// case: reads the ordinary, correctly written one
#[test]
fn reads_the_ordinary_correctly_written_share_through_dispatch() {
    expect(r#"to="Gem""#, "tm_gem", false);
}

// apps/desktop/src/shared/peer-share.test.ts:21
// case: accepts single quotes
#[test]
fn accepts_single_quoted_recipient_through_dispatch() {
    expect("to='Gem'", "tm_gem", false);
}

// apps/desktop/src/shared/peer-share.test.ts:29
// case: accepts the roster line as it is printed, role and all
#[test]
fn accepts_the_printed_roster_line_with_its_role_through_dispatch() {
    expect(r#"to="Gem (Custom)""#, "tm_gem", false);
    expect("to='Wren (Code & Migrations)'", "tm_wren", false);
}

// apps/desktop/src/shared/peer-share.test.ts:41
// case: keeps a name that merely contains brackets in the middle
#[test]
fn keeps_brackets_inside_the_selected_recipients_name() {
    expect(r#"to="Gem (2) Prime""#, "tm_prime", false);
}

// apps/desktop/src/shared/peer-share.test.ts:46
// case: still drops a block with no recipient or no body
#[test]
fn does_not_post_an_empty_recipient_or_body() {
    assert!(dispatch(r#"<locust-share to="">hello</locust-share>"#).is_empty());
    assert!(dispatch(r#"<locust-share to="Gem"></locust-share>"#).is_empty());
}

// apps/desktop/src/shared/peer-share.test.ts:58
// case: is read, in either attribute order
#[test]
fn dispatch_carries_urgency_in_either_attribute_order() {
    expect(r#"to="Gem" when="now""#, "tm_gem", true);
    expect("when='now' to='Gem'", "tm_gem", true);
}

// apps/desktop/src/shared/peer-share.test.ts:66
// case: is only that one word, so reaching for emphasis is not an interruption
#[test]
fn dispatch_does_not_treat_emphasis_as_an_interruption() {
    for when in ["soon", "urgent", "asap", "immediately", ""] {
        expect(&format!(r#"to="Gem" when="{when}""#), "tm_gem", false);
    }
}

// apps/desktop/src/shared/peer-share.test.ts:73
// case: needs a recipient like any other block
#[test]
fn dispatch_needs_a_recipient_even_for_an_urgent_share() {
    assert!(dispatch(&format!(r#"<locust-share when="now">{BODY}</locust-share>"#)).is_empty());
}

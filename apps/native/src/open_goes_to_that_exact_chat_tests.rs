use super::*;
use std::path::PathBuf;

const ID: &str = "884a2dd6-383d-4d23-9d05-4c30230c4893";
const CHAT: &str = "local_8665f5cc-2f22-423b-b5bb-75d205ad5ffc";

fn sessions(files: &[(&str, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("locust-buddy-chats-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    for (name, text) in files {
        let path = root.join("acct").join("org").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

#[test]
fn a_claude_code_session_opens_the_claude_apps_chat_it_runs_in() {
    let root = sessions(&[
        (&format!("{CHAT}.json"), format!(r#"{{"sessionId":"{CHAT}","cliSessionId":"{ID}","title":"Code Buddy"}}"#)),
        // Another chat that only mentions the id in its text is not it.
        ("local_11111111-2222-3333-4444-555555555555.json", format!(r#"{{"cliSessionId":"aaaaaaaa-0000-0000-0000-000000000000","lastTurnReport":"see {ID}"}}"#)),
    ]);
    assert_eq!(chat_link_in(&root, ID), Some(format!("claude://claude.ai/epitaxy/{CHAT}")));
    // A resumed session is known by the id it last answered as too.
    let resumed = sessions(&[(&format!("{CHAT}.json"), format!(r#"{{"cliSessionId":"old","lastAssistantCliSessionId":"{ID}"}}"#))]);
    assert_eq!(chat_link_in(&resumed, ID), Some(format!("claude://claude.ai/epitaxy/{CHAT}")));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&resumed);
}

#[test]
fn no_chat_or_an_odd_id_gives_no_link_and_open_brings_the_app_forward_as_before() {
    let root = sessions(&[(&format!("{CHAT}.json"), format!(r#"{{"cliSessionId":"{ID}"}}"#))]);
    // A session run in a terminal has no chat.
    assert_eq!(chat_link_in(&root, "99999999-9999-9999-9999-999999999999"), None);
    // An id that is not a plain id is never put into a search or a link.
    for odd in ["", "../x", "\"cliSessionId\"", "884a2dd6 383d", &format!("{ID}\"}}")] {
        assert_eq!(chat_link_in(&root, odd), None, "{odd:?}");
    }
    // A file not named like a chat is not one.
    let misnamed = sessions(&[("notes.json", format!(r#"{{"cliSessionId":"{ID}"}}"#))]);
    assert_eq!(chat_link_in(&misnamed, ID), None);
    assert_eq!(chat_link_in(&root.join("missing"), ID), None);
    // Control: the right id finds it.
    assert!(chat_link_in(&root, ID).is_some());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&misnamed);
}

#[test]
fn the_list_calls_a_session_by_its_claude_app_chat_title() {
    const OTHER: &str = "aaaaaaaa-0000-0000-0000-000000000000";
    const TERMINAL: &str = "bbbbbbbb-0000-0000-0000-000000000000";
    let root = sessions(&[
        (&format!("{CHAT}.json"), format!(r#"{{"cliSessionId":"{ID}","title":"  Buddy port  "}}"#)),
        ("local_11111111-2222-3333-4444-555555555555.json", format!(r#"{{"cliSessionId":"old","lastAssistantCliSessionId":"{OTHER}","title":"Rocky voice"}}"#)),
        // A chat file that names the id only in its text is not that session's.
        ("local_22222222-2222-3333-4444-555555555555.json", format!(r#"{{"cliSessionId":"zzz","title":"Wrong","note":"{TERMINAL}"}}"#)),
    ]);
    let titles = chat_titles_in(&root, &[ID.to_owned(), OTHER.to_owned(), TERMINAL.to_owned(), "../x".to_owned()]);
    assert_eq!(titles.get(ID).map(String::as_str), Some("Buddy port"), "trimmed");
    assert_eq!(titles.get(OTHER).map(String::as_str), Some("Rocky voice"), "a resumed chat is known by its last id");
    assert!(!titles.contains_key(TERMINAL) && titles.len() == 2, "a terminal session, or an odd id, has no title");
    let _ = std::fs::remove_dir_all(&root);
}

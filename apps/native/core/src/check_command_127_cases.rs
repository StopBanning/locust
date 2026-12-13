use super::*;
use serde_json::json;

// apps/desktop/src/main/a-check-command-is-one-line.test.ts:7
// case: is kept as the person typed it, trimmed
#[test]
fn workspace_check_command_is_kept_as_typed_and_trimmed_when_loaded() {
    let full = "é".repeat(500);
    let prefs = parse_settings(&json!({"checkCommands":{"ws_shell":"  npm test -- --run  ", "ws_unicode":full}}));
    assert_eq!(prefs.check_commands.get("ws_shell").map(String::as_str), Some("npm test -- --run"), "the loaded command is exactly as typed, trimmed");
    assert_eq!(prefs.check_commands.get("ws_unicode"), Some(&full), "the limit is 500 UTF-16 units, not 500 bytes");
}

// apps/desktop/src/main/a-check-command-is-one-line.test.ts:11
// case: is nothing when empty, too long, not text, or more than one line
#[test]
fn workspace_never_loads_empty_nontext_overlong_or_multiline_check_commands() {
    for value in [json!(""), json!("   "), json!("x".repeat(501)), json!(42), json!("npm\ntest"), json!("npm\0test")] {
        let prefs = parse_settings(&json!({"checkCommands": {"ws_bad": value, "ws_good": "keep me"}}));
        assert_eq!(prefs.check_commands, BTreeMap::from([("ws_good".to_owned(), "keep me".to_owned())]), "loaded settings reject the invalid command {value}");
    }
}

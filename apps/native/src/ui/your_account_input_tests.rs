use super::*;
use locust_core::your_account::{AccountAsk, AccountAsking, ElsewhereCopies, SignedInAccount};
use rune::{Env, Runtime};

const SAMPLE_RECOVERY: &str = "EXAMPLE-RECOVERY-CODE";
const SAMPLE_ASKING: &str = "SAMPLE-COMPARISON";
const SAMPLE_APPROVAL: &str = "OTHER-COMPARISON";

fn account() -> Runtime<State> {
    let mut s = State::default();
    s.settings_panel.account.status = YourAccountStatus {
        signed_in: Some(SignedInAccount { login: "example".into() }),
        elsewhere: Some(ElsewhereCopies { computers: 1, at: "2026-12-07T10:00:00Z".into() }),
        asking: Some(AccountAsking { match_code: SAMPLE_ASKING.into(), since: "2026-12-07T10:00:00Z".into(), approvals: Vec::new() }),
        asks: vec![AccountAsk { name: "Another computer".into(), room: "example-room".into(), match_code: SAMPLE_APPROVAL.into() }],
        ..Default::default()
    };
    s.settings_panel.account.code = Some(SAMPLE_RECOVERY.into());
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| section_at(s, &Palette::new(true), 1796637600000),
        (1000.0, 1200.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

// case: YourAccountSettings.tsx:120 — a literal single-line recovery input, no submit on Return.
#[test]
fn recovery_code_paste_and_return_keep_the_same_single_line() {
    let mut rt = account();
    assert_eq!(element(&rt, "account-code-input").label.as_deref(), Some("Recovery code"));
    let tree = rt.accessibility_tree();
    let field = tree.nodes.iter().find_map(|(_, field)|
        (field.author_id() == Some("account-code-input")).then_some(field)).expect("Recovery code input");
    assert_eq!(field.role(), rune::accesskit::Role::TextInput, "the recovery code is a single-line text field");
    click(&mut rt, "account-code-input");
    rt.paste("SAMPLE-\r\nRECOVERY\n");
    rt.frame(0.0);
    assert_eq!(rt.state.settings_panel.account.recovery_input.text, "SAMPLE- RECOVERY", "Chromium flattens CRLF to a space and drops a trailing newline");
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    assert_eq!(rt.state.settings_panel.account.recovery_input.text, "SAMPLE- RECOVERY");
    assert_eq!(rt.state.settings_panel.account.bringing, None, "Return does not begin a restore");
    assert_eq!(rt.state.settings_panel.account.failure, None, "Return does not call the host");
}

// case: YourAccountSettings.tsx:120 — while restoring, the input is disabled and does not take a paste.
#[test]
fn a_computer_already_being_brought_here_cannot_edit_the_recovery_code() {
    let mut rt = account();
    rt.update(|s, _| {
        s.settings_panel.account.bringing = Some("Example computer".into());
        s.settings_panel.account.recovery_input.replace_text("KEEP-THIS");
    });
    rt.frame(0.0);
    assert!(!element(&rt, "account-code-input").focusable);
    click(&mut rt, "account-code-input");
    rt.paste("NO-CHANGE");
    rt.frame(0.0);
    assert_eq!(rt.state.settings_panel.account.recovery_input.text, "KEEP-THIS");
}

// case: YourAccountSettings.tsx:108–110,137,158; shell.css:25424 — clicking or dragging any code selects only all of it.
#[test]
fn its_recovery_and_both_comparison_codes_select_as_whole_labels() {
    let mut rt = account();
    for (key, words) in [
        ("account-recovery-code", SAMPLE_RECOVERY),
        ("account-asking-match", SAMPLE_ASKING),
        ("account-approval-match-example-room", SAMPLE_APPROVAL),
    ] {
        let rect = element(&rt, key).rect;
        let (x, y) = (rect[0] + 12.0, rect[1] + rect[3] * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        let (path, range) = rt.text_selection().unwrap_or_else(|| panic!("no selection of {key} after click"));
        assert_eq!(path.rsplit('/').next(), Some(key), "only the code that was clicked");
        assert_eq!(range, 0..words.len(), "click selects the whole code");
        rt.pointer_down(x, y);
        rt.pointer_move(x + 10.0, y);
        rt.pointer_up(x + 10.0, y);
        rt.frame(0.0);
        let (path, range) = rt.text_selection().unwrap_or_else(|| panic!("no selection of {key} after drag"));
        assert_eq!(path.rsplit('/').next(), Some(key), "only the code that was dragged");
        assert_eq!(range, 0..words.len(), "a partial drag selects the whole code");
    }
}

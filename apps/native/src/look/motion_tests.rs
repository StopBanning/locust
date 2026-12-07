//! The named motion times that copy an Electron token hold its value, so a renamed constant cannot drift from it.

#[test]
fn the_account_control_hover_is_electrons_hover_token() {
    // case: tokens.css:586 `--lc-motion-hover: 140ms`, the transition time of `.lc-agentaccounts__add` (shell.css) that
    // agent_accounts_card.rs eases its hover with.
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let token_ms: f32 = l.t.raw("motion-hover").trim_end_matches("ms").parse().expect("--lc-motion-hover is in ms");
        assert_eq!(super::ACCOUNT_CONTROL_HOVER_SECONDS, super::seconds_from_millis(token_ms));
    }
}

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

#[test]
fn the_palette_height_eases_on_electrons_ease_out_token() {
    // case: tokens.css:770 `--lc-ease-out: cubic-bezier(0.22, 0.8, 0.24, 1)`, the curve `.lc-palette` rises in on
    // (shell.css:13293, `lcDialogIn`) and that command_palette.rs eases its height change with.
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let token = l.t.raw("ease-out");
        let inside = token.trim().strip_prefix("cubic-bezier(").and_then(|s| s.strip_suffix(')')).expect("--lc-ease-out is a cubic-bezier");
        let p: Vec<f32> = inside.split(',').map(|n| n.trim().parse().expect("a number")).collect();
        assert_eq!(p.len(), 4, "{token}");
        assert_eq!(super::COMMAND_PALETTE_HEIGHT_EASE, rune::Easing::cubic(p[0], p[1], p[2], p[3]));
    }
}

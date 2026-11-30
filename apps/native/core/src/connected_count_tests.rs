//! Electron `renderer/src/status.ts` `connectedRuntimeCount` (and FirstLaunch.tsx's per-row `connected`, the same
//! question): `runtimeIsUsable(runtime) && integrationOf(runtime.id) !== 'planned'`, with `runtimeIsUsable` being
//! `runtime.ready && runtime.status === 'ready'`. Home's "N ready", its marks and the sidebar's foot all read this.
//! The cases are status.test.ts's, over its `runtime()` default: installed, signed in, ready, status ready.
use super::*;

fn runtime(id: &str) -> Found {
    Found {
        id: id.into(),
        display_name: id.into(),
        installed: true,
        version: Some("0.151.0-alpha.7.2".into()),
        auth: Auth::Authenticated,
        ready: true,
        status: Probe::Ready,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }
}

fn with(id: &str, ready: bool, status: Probe, installed: bool) -> Found {
    Found { ready, status, installed, ..runtime(id) }
}

// case: counts only usable runtimes as connected
#[test]
fn counts_only_usable_runtimes_as_connected() {
    let found = [
        runtime("codex"),
        with("claude", false, Probe::AuthRequired, true),
        with("omniroute", false, Probe::Missing, false),
    ];
    assert_eq!(connected_count(&found), 1);
}

// case: does not count a runtime this build cannot actually run
#[test]
fn does_not_count_a_runtime_this_build_cannot_actually_run() {
    assert_eq!(connected_count(&[runtime("codex"), runtime("gemini")]), 1);
    assert!(!connected(&runtime("gemini")), "Gemini probes ready from its version and is planned");
}

// case: counts a runtime whose adapter is finished but unofficial
#[test]
fn counts_a_runtime_whose_adapter_is_finished_but_unofficial() {
    assert_eq!(connected_count(&[runtime("antigravity")]), 1);
}

/// Electron has no case for these; they measure the rule its code decides. `runtimeIsUsable` wants both the probe's
/// `ready` and its status `ready`; `integrationOf` reads RUNTIME_INTEGRATION, where Apple's on-device model is live
/// (since 0.878), Kilo preview, Gemini and OmniRoute planned, and an id it does not know planned.
#[test]
fn counts_what_runtime_integration_lets_run_and_only_when_both_ready_words_agree() {
    for id in ["codex", "claude", "cursor", "opencode", "copilot", "muse", "apple", "kilo", "antigravity"] {
        assert!(connected(&runtime(id)), "{id} counts when usable");
    }
    for id in ["gemini", "omniroute", "a-runtime-not-written-yet"] {
        assert!(!connected(&runtime(id)), "{id} is planned and never counts");
    }
    assert!(!connected(&with("codex", true, Probe::Offline, true)), "ready but not status ready");
    assert!(!connected(&with("codex", false, Probe::Ready, true)), "status ready but not ready");
}

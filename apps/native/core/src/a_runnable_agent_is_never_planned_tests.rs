//! Electron main's `shared/a-runnable-agent-is-never-planned.test.ts` (3dd0bca, 0.881): every runtime the host can run a
//! turn on has its own integration row, never the planned default. Apple Intelligence shipped with no row and read as
//! planned. Here the runtimes are the organization policy's list (org_policy.rs, organization-policy.ts:7) less
//! OmniRoute and your own agents, kept to those the host reads (`can_start_routine`, hostReadsEventsOf).
use super::*;

// case: gives every runtime the host runs a row of its own, never the planned default
#[test]
fn gives_every_runtime_the_host_runs_a_row_of_its_own_never_the_planned_default() {
    let runnable: Vec<&str> = crate::org_policy::POLICY_RUNTIME_IDS
        .into_iter()
        .filter(|id| *id != "omniroute" && *id != "acp" && crate::routine_runner::can_start_routine(id))
        .collect();
    assert!(runnable.contains(&"apple"), "{runnable:?}");
    for id in runnable {
        assert_ne!(integration_of(id), Integration::Planned, "{id}");
    }
}

// case: lists Apple Intelligence as live
#[test]
fn lists_apple_intelligence_as_live() {
    assert_eq!(integration_of("apple"), Integration::Live);
    // So a ready Apple Intelligence counts among the ready agents, as every screen that asks the row reads it.
    let apple = Found {
        id: "apple".into(),
        display_name: "Apple Intelligence".into(),
        installed: true,
        version: None,
        auth: Auth::NotApplicable,
        ready: true,
        status: Probe::Ready,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    };
    assert!(connected(&apple));
}

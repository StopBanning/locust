//! "Your own agent"'s own modes in the window (round 34 Track A piece 1, row 50): the Permission mode menu over the mode
//! chip (Electron's Composer.tsx:2538 `lc-menu` "Permission mode", opened by the boxed chip at Composer.tsx:2606-2626)
//! lists the modes the agent offered in its own `session/new` (`modes.availableModes`, `{id, name, description}`), each
//! with its name and its own description (Composer.tsx:2558-2566 `lc-menu__name` / `lc-menu__desc`) and a check on the
//! chosen one (Composer.tsx:2568). A pick is kept for the next turn, which sets it with `session/set_mode`
//! (core native.rs `with_agent_mode(chosen_for("acp"))`), and the chip then says the chosen mode, as Electron's chip
//! says the mode in force (Composer.tsx:2624).
use super::*;
use rune::{Env, Runtime};

/// What the agent offered at its last session, as its own `session/new` answer says it (the same stand-in agent as
/// core native/acp_own_modes_tests.rs).
fn offered() -> Vec<locust_core::runtime::acp_modes::AgentMode> {
    locust_core::runtime::acp_modes::offered(&serde_json::json!({"modes": {"currentModeId": "code", "availableModes": [
        {"id": "code", "name": "Code", "description": "Writes and runs what the task needs"},
        {"id": "architect", "name": "Plan first", "description": "Plans the change and edits nothing"}
    ]}}))
}

/// The modes and the choice live in one store for the whole process: put it back however the test ends, so no later
/// ACP test runs in a mode its agent never offered (the round 32 leak the Locust chat found).
struct Forget;
impl Drop for Forget {
    fn drop(&mut self) {
        locust_core::runtime::acp_modes::remember_offered("acp", &[]);
        let _ = locust_core::runtime::acp_modes::choose_for("acp", None);
    }
}

fn window(runtime: &str) -> Runtime<State> {
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/test/policy.json".into(),
        present: false,
        policy: Default::default(),
        error: None,
    }));
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "own".into(),
        name: "Own".into(),
        role: "Custom".into(),
        model: None,
        runtime: Some(runtime.into()),
        folder: None,
        runs_in: "approve-each".into(),
        account: None,
        busy: false,
    });
    s.conversations.insert("own".into(), Default::default());
    let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        rt.frame(0.05);
    }
}

fn open_menu(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        s.draft.focused = false;
        s.mode_menu = true;
    });
    settle(rt);
    assert!(rt.find("mode-menu").is_some(), "the mode menu is open");
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

/// Whether a menu row carries the check (Composer.tsx:2568): the row holds its words, and the check beside them when chosen.
fn checked(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    let row = all.iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"));
    all.iter().filter(|e| e.parent == Some(row)).count() == 2
}

fn chip_label(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("mode-chip")).and_then(|e| e.label).unwrap_or_default()
}

#[test]
fn the_mode_menu_lists_your_own_agents_modes_in_its_own_words_and_a_pick_is_kept_for_its_next_turn() {
    locust_core::runtime::acp_modes::own_store_for_this_thread();
    let _forget = Forget;
    locust_core::runtime::acp_modes::remember_offered("acp", &offered());
    let mut rt = window("acp");
    open_menu(&mut rt);
    let words = texts(&rt);
    for said in ["Code", "Writes and runs what the task needs", "Plan first", "Plans the change and edits nothing"] {
        assert!(words.iter().any(|w| w == said), "{said:?} in {words:?}");
    }
    // In place of Locust's own five: the agent's modes are what it can be run in.
    assert!(rt.find("mode-approve-each").is_none() && rt.find("mode-ask").is_none(), "{words:?}");
    let rows: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitemradio").filter_map(|e| e.key).collect();
    assert_eq!(rows, ["mode-own-code", "mode-own-architect"]);
    press(&mut rt, "mode-own-architect");
    assert_eq!(locust_core::runtime::acp_modes::chosen_for("acp").as_deref(), Some("architect"), "kept for session/set_mode");
    assert!(!rt.state.mode_menu, "choosing closes the menu");
    assert_eq!(rt.state.composer_mode, None, "Locust's own mode is left as it was");
    assert_eq!(chip_label(&rt), "Mode: Plan first", "the chip says the chosen mode");
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|w| w == "Plan first"), "the chip shows the chosen mode's name: {:?}", texts(&rt));
    // Opened again, the check is on the chosen one.
    open_menu(&mut rt);
    assert_eq!((checked(&rt, "mode-own-architect"), checked(&rt, "mode-own-code")), (true, false), "the check is on the chosen mode");
}

#[test]
fn a_digit_picks_your_own_agents_mode_by_its_row() {
    locust_core::runtime::acp_modes::own_store_for_this_thread();
    let _forget = Forget;
    locust_core::runtime::acp_modes::remember_offered("acp", &offered());
    let mut rt = window("acp");
    open_menu(&mut rt);
    rt.key(KeyEvent { key: Key::Text("2".into()), mods: Default::default() });
    settle(&mut rt);
    assert_eq!(locust_core::runtime::acp_modes::chosen_for("acp").as_deref(), Some("architect"), "2 is the second row");
    assert!(!rt.state.mode_menu, "choosing closes the menu");
    assert_eq!(rt.state.composer_mode, None, "no Locust mode was picked by the digit");
}

#[test]
fn an_agent_that_offered_no_modes_or_another_runtime_keeps_locusts_own_menu() {
    locust_core::runtime::acp_modes::own_store_for_this_thread();
    let _forget = Forget;
    locust_core::runtime::acp_modes::remember_offered("acp", &offered());
    // Codex never offers its own modes here: its menu is Locust's five.
    let mut rt = window("codex");
    open_menu(&mut rt);
    assert!(rt.find("mode-ask").is_some() && rt.find("mode-own-code").is_none());
    // Your own agent before it has offered any: Locust's own menu, Approve each.
    locust_core::runtime::acp_modes::remember_offered("acp", &[]);
    let mut rt = window("acp");
    open_menu(&mut rt);
    assert!(rt.find("mode-approve-each").is_some() && rt.find("mode-own-code").is_none());
}

#[test]
fn job258_f2003_a_withdrawn_mode_needs_an_explicit_new_menu_choice() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    press(&mut rt, "mode-own-architect");
    modes::remember_offered("acp", &list[..1]);
    open_menu(&mut rt);
    assert!(modes::chosen_for_launch("acp").is_err(), "an ordinary second Send would refuse");
    assert!(rt.find("mode-own-architect").is_none(), "an absent mode is not offered");
    assert_eq!(chip_label(&rt), "Mode: Choose a mode again");
    assert!(texts(&rt).iter().any(|line| line == modes::WITHDRAWN_MODE));
    press(&mut rt, "mode-own-code");
    assert_eq!(modes::chosen_for_launch("acp").unwrap().as_deref(), Some("code"));

    modes::remember_offered("acp", &list);
    open_menu(&mut rt);
    press(&mut rt, "mode-own-architect");
    modes::remember_offered("acp", &[]);
    open_menu(&mut rt);
    assert!(modes::chosen_for_launch("acp").is_err());
    assert!(rt.find("mode-own-default").is_some(), "only a deliberate default press releases the absent choice");
    press(&mut rt, "mode-own-default");
    assert_eq!(modes::chosen_for_launch("acp"), Ok(None));
    assert!(!rt.state.mode_menu);
    // The stale default press is refused if the agent has offered modes
    // since the draw. A keyboard pick is also a deliberate choice.
    modes::remember_offered("acp", &list);
    open_menu(&mut rt);
    press(&mut rt, "mode-own-architect");
    modes::remember_offered("acp", &[]);
    open_menu(&mut rt);
    modes::remember_offered("acp", &list[..1]);
    press(&mut rt, "mode-own-default");
    assert!(modes::chosen_for_launch("acp").is_err(), "the old default button cannot clear the new offering");
    modes::remember_offered("acp", &[]);
    open_menu(&mut rt);
    rt.key(KeyEvent { key: Key::Text("1".into()), mods: Default::default() });
    settle(&mut rt);
    assert_eq!(modes::chosen_for_launch("acp"), Ok(None));
    assert!(!rt.state.mode_menu);
}

#[test]
fn job258_f2003_reclassified_mode_has_no_check_until_deliberately_chosen() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    press(&mut rt, "mode-own-architect");
    let mut changed = list.clone();
    changed[1].name = "Writes files".into();
    modes::remember_offered("acp", &changed);
    open_menu(&mut rt);
    assert_eq!(chip_label(&rt), "Mode: Choose a mode again");
    assert!(!checked(&rt, "mode-own-architect"), "new writing semantics are not checked as chosen");
    assert!(modes::chosen_for_launch("acp").is_err());
    press(&mut rt, "mode-own-architect");
    assert_eq!(modes::chosen_for_launch("acp").unwrap().as_deref(), Some("architect"));
    assert_eq!(chip_label(&rt), "Mode: Writes files");
}


// Refresh comes between a rendered menu and the very next key event: no
// frame, no reopening and no draw of the newly saved rows in between.
fn stale_digit(rt: &mut Runtime<State>, digit: &str) {
    rt.key(KeyEvent { key: Key::Text(digit.into()), mods: Default::default() });
    settle(rt);
}

#[test]
fn job258_f2003_digit_keeps_the_drawn_identity_through_a_reorder() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let mut list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    let drawn: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitemradio")
        .filter_map(|e| e.key).collect();
    assert_eq!(drawn, ["mode-own-code", "mode-own-architect"]);
    list.reverse();
    modes::remember_offered("acp", &list);
    stale_digit(&mut rt, "2");
    assert_eq!(modes::chosen_for("acp").as_deref(), Some("architect"),
        "2 was the read-only architect on screen, not the writing mode now second in the file");
    assert!(!rt.state.mode_menu);
}

#[test]
fn job258_f2003_digit_refuses_the_drawn_mode_if_its_meaning_changes() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let mut list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    assert!(texts(&rt).iter().any(|line| line == "Plan first"));
    list[1].name = "Writes files".into();
    modes::remember_offered("acp", &list);
    stale_digit(&mut rt, "2");
    assert_eq!(modes::chosen_for("acp"), None, "the old read-only row grants no writing choice");
    assert!(rt.state.mode_menu, "refusal keeps the menu open");
    assert_eq!(rt.state.status, "The agent's mode could not be saved. Choose an offered mode again.");
}

#[test]
fn job258_f2003_digit_does_not_select_a_new_row_if_drawn_mode_was_withdrawn() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    assert!(rt.find("mode-own-architect").is_some());
    let mut changed = list.clone();
    changed[1].id = "other".into();
    changed[1].name = "Write all".into();
    modes::remember_offered("acp", &changed);
    stale_digit(&mut rt, "2");
    assert_eq!(modes::chosen_for("acp"), None);
    assert!(rt.state.mode_menu);
    assert_eq!(rt.state.status, "The agent's mode could not be saved. Choose an offered mode again.");
}

#[test]
fn job258_f2003_digit_on_a_drawn_default_cannot_choose_a_newly_offered_mode() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = window("acp");
    open_menu(&mut rt);
    press(&mut rt, "mode-own-architect");
    modes::remember_offered("acp", &[]);
    open_menu(&mut rt);
    assert!(rt.find("mode-own-default").is_some());
    modes::remember_offered("acp", &list[..1]);
    stale_digit(&mut rt, "1");
    assert_eq!(modes::chosen_for("acp").as_deref(), Some("architect"));
    assert!(modes::chosen_for_launch("acp").is_err(), "the withdrawn choice remains refused");
    assert!(rt.state.mode_menu);
}

#[test]
fn job258_f2003_digit_on_a_builtin_row_refuses_when_agent_offers_its_own_modes() {
    use locust_core::runtime::acp_modes as modes;
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let mut rt = window("acp");
    open_menu(&mut rt);
    assert!(rt.find("mode-approve-each").is_some());
    modes::remember_offered("acp", &offered());
    stale_digit(&mut rt, "1");
    assert_eq!(modes::chosen_for("acp"), None);
    assert_eq!(rt.state.composer_mode, None);
    assert!(rt.state.mode_menu);
}

#[test]
fn job258_f2003_digit_counts_drawn_rows_not_a_new_policy_list() {
    use locust_core::org_policy::{PolicyState, use_policy_on_this_thread};
    let mut rt = window("claude");
    open_menu(&mut rt);
    assert!(rt.find("mode-accept-edits").is_some());
    use_policy_on_this_thread(Some(PolicyState {
        path: "/test/policy.json".into(), present: true,
        policy: serde_json::json!({"highestMode":"plan"}).as_object().unwrap().clone(), error: None,
    }));
    stale_digit(&mut rt, "2");
    assert_eq!(rt.state.composer_mode, None, "a removed Edit row must not pick Plan in its place");
    assert!(rt.state.mode_menu);
}

// The offered mode's visible tick and spoken selection have the same owner.
// A reclassified offer or an offer which went away is not the saved selection.
#[test]
fn job259_a01_own_modes_speak_the_tick_and_the_absent_choice() {
    use locust_core::runtime::acp_modes as modes;
    use rune::accesskit::{Role, Toggled};
    modes::own_store_for_this_thread();
    let _forget = Forget;
    let list = offered();
    modes::remember_offered("acp", &list);
    let mut rt = Box::new(window("acp"));
    let check = |rt: &Runtime<State>, key: &str, want| {
        let tree = rt.accessibility_tree();
        let (_, row) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(key))
            .unwrap_or_else(|| panic!("The real mode {key} is not exposed"));
        assert_eq!(row.role(), Role::MenuItemRadio);
        assert_eq!(row.toggled(), Some(want), "the spoken state of {key}");
    };
    press(&mut rt, "mode-chip");
    check(&rt, "mode-own-code", Toggled::False);
    check(&rt, "mode-own-architect", Toggled::False);
    press(&mut rt, "mode-own-architect");
    press(&mut rt, "mode-chip");
    check(&rt, "mode-own-code", Toggled::False);
    check(&rt, "mode-own-architect", Toggled::True);
    let mut changed = list.clone();
    changed[1].name = "Writes files".into();
    press(&mut rt, "mode-chip");
    assert!(!rt.state.mode_menu);
    modes::remember_offered("acp", &changed);
    press(&mut rt, "mode-chip");
    check(&rt, "mode-own-architect", Toggled::False);
    assert!(!checked(&rt, "mode-own-architect"));
    press(&mut rt, "mode-chip");
    assert!(!rt.state.mode_menu);
    modes::remember_offered("acp", &[]);
    press(&mut rt, "mode-chip");
    check(&rt, "mode-own-default", Toggled::False);
    assert!(rt.state.mode_menu && rt.state.flight.is_none());
}

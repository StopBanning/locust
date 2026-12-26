use super::*;

fn managed_settings(s: &State, _: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(true))
}

fn managed_thread(s: &State, _: &mut Cx<State>) -> El {
    crate::thread_view(s, &Palette::new(true))
}

fn settings_page(id: crate::settings_pages::SettingsPageId) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(id);
    s.settings_panel.phone = Some(locust_core::phone_host::PhoneSettings { enabled: true, ..Default::default() });
    let mut rt = Runtime::new(s, managed_settings, (1000.0, 1600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn find(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

#[test]
fn broken_policy_alert_has_its_own_path_and_alert_role() {
    // apps/desktop/src/renderer/src/managed-controls-say-who-set-them.test.tsx:31–35
    // case: shows a broken policy as an alert with its path
    let _guard = PolicyGuard;
    let mut policy = sample_policy();
    let error = "Fix /admin/Locust/policy.json. Nothing starts.";
    policy.error = Some(error.to_owned());
    use_policy(Some(policy));
    let rt = settings_page(crate::settings_pages::SettingsPageId::App);
    let alert = find(&rt, "org-policy-alert");
    assert_eq!(alert.role, "alert", "broken policy is an alert");
    assert_eq!(alert.text.as_deref(), Some(error));
}

#[test]
fn job233_policy_error_is_a_workroom_alert_outside_settings() {
    // App.tsx:9518 and organizationPolicy.tsx:11–14: the visible workroom,
    // not just the Settings page, receives the policy error.
    let _guard = PolicyGuard;
    let mut policy = sample_policy();
    let error = "Fix the policy file. Nothing starts.";
    policy.error = Some(error.to_owned());
    use_policy(Some(policy.clone()));
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = Box::new(Runtime::new(s, crate::view, (1240.0, 860.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    let alert = find(&rt, "workroom-policy-alert");
    let panes = find(&rt, "app-panes");
    assert_eq!(alert.role, "alert");
    assert_eq!(alert.text.as_deref(), Some(error));
    assert!(alert.rect[0] >= panes.rect[0] && alert.rect[0] + alert.rect[2] <= panes.rect[0] + panes.rect[2] + 1.0);
    assert!(alert.rect[1] + alert.rect[3] <= panes.rect[1] + 1.0, "the notice must be above the workroom");
    policy.error = None;
    use_policy(Some(policy));
    rt.frame(1.0);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("workroom-policy-alert") && !e.exiting));
    assert!(find(&rt, "app-panes").rect[1] < panes.rect[1]);
}

#[test]
fn managed_phone_and_other_apps_are_visible_off_unfocusable_and_attributed() {
    // apps/desktop/src/renderer/src/managed-controls-say-who-set-them.test.tsx:37–41
    // case: leaves the phone and other-app switches visible, off, disabled and attributed
    let _guard = PolicyGuard;
    use_policy(Some(sample_policy()));
    let rt = settings_page(crate::settings_pages::SettingsPageId::App);
    let look = crate::look::controls::Look::new(true);
    let nodes = rt.elements();
    for (key, name) in [("phone-switch", "Use Locust from your phone"), ("door-switch", "Let your other AI apps use Locust")] {
        let switch = find(&rt, key);
        assert_eq!(switch.label.as_deref(), Some(name));
        assert_eq!(switch.role, "switch");
        assert!(!crate::look::controls::switch_track_is_on(&nodes, &switch, &look), "{key} must show the off state");
        assert!(!switch.focusable, "{key} is disabled despite a prior phone pairing");
    }
    assert_eq!(find(&rt, "phone-managed").text.as_deref(), Some("Set by your organization"));
    assert!(texts(&rt).iter().filter(|words| words.as_str() == "Set by your organization").count() >= 2);
}

fn composer_state() -> State {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_1".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("codex".into()),
        model: Some("safe".into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    s
}

#[test]
fn managed_picker_only_offers_the_allowed_named_model() {
    // apps/desktop/src/renderer/src/managed-controls-say-who-set-them.test.tsx:43–49
    // case: filters the picker including account-default fallbacks
    let _guard = PolicyGuard;
    use_policy(Some(sample_policy()));
    let mut s = composer_state();
    s.models.insert("tm_1".into(), vec![
        engine::Models { runtime: "codex".into(), model: None, effort: None, teammate: None, models: vec![
            engine::Model { id: "safe".into(), name: "Allowed model".into(), efforts: vec![] },
            engine::Model { id: "blocked".into(), name: "Blocked model".into(), efforts: vec![] },
            engine::Model { id: "account-default".into(), name: "Account default".into(), efforts: vec![] },
        ]},
        engine::Models { runtime: "claude".into(), model: None, effort: None, teammate: None, models: vec![
            engine::Model { id: "account-default".into(), name: "Claude account default".into(), efforts: vec![] },
        ]},
    ]);
    s.model_menu = Some("tm_1".into());
    let mut rt = Runtime::new(s, managed_thread, (1080.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words = texts(&rt).join(" | ");
    assert!(words.contains("Allowed model"), "model permitted by the policy is visible");
    for forbidden in ["Blocked model", "Account default", "account-default", "Claude account default", "Claude · your account"] {
        assert!(!words.contains(forbidden), "unexpected {forbidden}: {words}");
    }
}

#[test]
fn managed_monthly_limit_is_prefilled_and_accepts_a_lower_personal_amount() {
    // apps/desktop/src/renderer/src/managed-controls-say-who-set-them.test.tsx:51–57
    // case: shows the maximum monthly limit while allowing a lower personal amount
    let _guard = PolicyGuard;
    use_policy(Some(sample_policy()));
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    crate::people_panel::edit(&mut s, None);
    assert_eq!(s.people_panel.limit.text, "10.00", "new managed teammate starts with the effective limit value");
    fn view(s: &State, _: &mut Cx<State>) -> El {
        col().w_full().child(crate::people_panel::edit_form(s, &Palette::new(true)))
    }
    let mut rt = Runtime::new(s, view, (1000.0, 1700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words = texts(&rt);
    assert!(words.iter().any(|t| t == "Set by your organization"));
    assert!(words.iter().any(|t| t == "Maximum 10.00 USD. You can set a lower amount."), "limit note is shown");
    assert!(!words.iter().any(|t| t == "No limit"));
    assert!(find(&rt, "team-monthly-limit").focusable);
    rt.update(|s, _| s.people_panel.limit.replace_text("5.00".to_owned()));
    rt.frame(0.016);
    assert_eq!(rt.state.people_panel.limit.text, "5.00");
    assert!(find(&rt, "team-monthly-limit").focusable);
}

#[test]
fn managed_mode_ceiling_limits_menu_slash_cycle_and_general_switch() {
    // apps/desktop/src/renderer/src/managed-controls-say-who-set-them.test.tsx:59–66
    // case: applies the ceiling to the mode menu, slash commands and the keyboard cycle
    let _guard = PolicyGuard;
    use_policy(Some(sample_policy()));
    let mut s = composer_state();
    s.mode_menu = true;
    let mut rt = Runtime::new(s, managed_thread, (1080.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("mode-plan").is_some());
    for blocked in ["mode-auto", "mode-accept-edits", "mode-approve-each"] {
        assert!(rt.find(blocked).is_none(), "{blocked} is above the Plan ceiling");
    }
    rt.update(|s, _| {
        s.draft.replace_text("/plan".to_owned());
        assert!(crate::slash_choices_now(s).iter().any(|c| matches!(c.action, composer::SlashAction::Mode("plan"))), "the permitted Plan slash choice is available");
        s.draft.replace_text("/auto".to_owned());
        assert!(!crate::slash_choices_now(s).iter().any(|c| matches!(c.action, composer::SlashAction::Mode("auto"))), "slash menu omits Auto above the ceiling");
        crate::cycle_mode(s);
        assert_eq!(crate::composer_mode_for(s, crate::page_shown(s)), Some("plan"), "cycle skips modes above the organization ceiling");
        crate::cycle_mode(s);
        assert_eq!(crate::composer_mode_for(s, crate::page_shown(s)), Some("ask"));
    });
    let managed_auto = settings_page(crate::settings_pages::SettingsPageId::Teammates);
    assert!(!find(&managed_auto, "settings-auto-mode").focusable);
}

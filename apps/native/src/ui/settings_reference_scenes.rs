//! Private, made-up states for scripts/electron-refs.mjs --settings-sections.
//! Each scene draws the live native section. None starts a provider, phone, or command.
use super::*;
use crate::settings_pages::SettingsPageId;
use locust_core::{approval_rules as rules, phone_anywhere::PhoneAnywhereSettings, voice_typing};

pub(super) fn general(s: &mut State) {
    settings_panel::scene(s);
    s.settings_panel.page = Some(SettingsPageId::App);
    s.settings_panel.voice.platform = Some("darwin");
    voice_settings::seed_talk_reference(s);
    s.settings_panel.voice.settings = Some(voice_typing::Settings {
        mode: voice_typing::Mode::OpenAi,
        has_key: true,
        openai_consent: false,
    });
    s.settings_panel.phone = Some(locust_core::phone_host::PhoneSettings {
        enabled: false,
        url: None,
        addresses: vec![],
        message: None,
    });
    s.phone_anywhere = Some(PhoneAnywhereSettings {
        enabled: false,
        connected: false,
        code: None,
        devices: vec![],
        github_login: None,
        message: None,
        night_approvals: false,
    });
    s.settings_panel.account.status = locust_core::your_account::YourAccountStatus {
        signed_in: Some(locust_core::your_account::SignedInAccount { login: "sample".into() }),
        has_key: true,
        ..Default::default()
    };
    s.remote_mcp = Some(locust_core::remote_mcp::RemoteMcpState {
        enabled: false,
        address: None,
        apps: vec![],
        pending_removals: vec![], asking: vec![],
        message: None,
    });
    s.settings_panel.door = Some(locust_core::door::State {
        settings: Default::default(),
        claude_command: None,
        codex_config: None,
        openclaw_command: None,
        message: None,
    });
    s.scout.state = Some(locust_core::scout::types::ScoutState {
        settings: locust_core::scout::types::ScoutSettings { on: true, ..Default::default() },
        cards: vec![],
        look_ids: vec![],
        last_look_at: None,
        model_said: None,
        today: None,
        notes: vec![],
    });
}

pub(super) fn agents(s: &mut State) {
    agents_section::scene(s);
    s.remote_control = Some(locust_core::remote_control::RemoteControlState {
        stdout: "synthetic output".into(),
        stderr: "synthetic error".into(),
        ..Default::default()
    });
}

pub(super) fn approvals(s: &mut State) {
    settings_panel::scene(s);
    s.settings_panel.page = Some(SettingsPageId::Teammates);
    s.people_panel.rules = vec![rules::ApprovalRule {
        rule_id: "sample-rule".into(),
        effect: rules::RuleEffect::Allow,
        kind: rules::RuleKind::Command,
        pattern: "git status".into(),
        teammate_id: None,
        folder: None,
        created_at: "2026-11-08T21:00:00Z".into(),
        uses: Some(2),
        last_used_at: None,
    }];
}

pub(super) fn models(s: &mut State) {
    settings_panel::scene(s);
    s.settings_panel.page = Some(SettingsPageId::Models);
    s.own_models.models = vec![locust_core::own_models::PublicOwnModel {
        own_id: "sample-model".into(),
        name: "Acme Chat".into(),
        base_url: "https://example.invalid/v1".into(),
        model: "sample-model".into(),
        has_key: false,
        chat_only: false,
        created_at: "2026-11-08T21:00:00Z".into(),
    }];
    own_models_card::seed_testing_reference(s, "sample-model");
}

pub(super) fn command(s: &mut State) {
    composer_base_scene(s, false);
    terminal_panel::seed_command_scene(s);
}

#[cfg(test)]
#[path = "settings_section_render_tests.rs"]
mod settings_section_render_tests;

#[cfg(test)]
#[path = "settings_job78_evidence.rs"]
mod settings_job78_evidence;

/// The Project folder page with no own copies yet: Screens.tsx:2191–2208 against electron-refs' `worktrees:list` stub.
pub(super) fn workspace(s: &mut State) {
    settings_panel::scene(s);
    s.settings_panel.page = Some(SettingsPageId::Workspace);
    s.home.folder_path = Some("/projects/shop".into());
    let mut copies = crate::own_copies::OwnCopies::default();
    copies.folder = "/projects/shop".into();
    s.settings_panel.own_copies = Some(copies);
}

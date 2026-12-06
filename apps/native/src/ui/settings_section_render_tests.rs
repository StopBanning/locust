//! Offscreen, synthetic Settings evidence. The entry uses the production Settings page and section mounts.
use super::*;
use crate::settings_pages::SettingsPageId;
use std::path::PathBuf;

const PNG: &str = "LOCUST_JOB76_SETTINGS_PNG";
const CHILD: &str = "LOCUST_JOB76_SETTINGS_CHILD";
const PART: &str = "LOCUST_JOB76_SETTINGS_PART";
const THEME: &str = "LOCUST_JOB76_SETTINGS_THEME";

#[test]
fn settings_sections_render_fixture() {
    let Some(path) = std::env::var_os(PNG).map(PathBuf::from) else { return };
    if std::env::var_os(CHILD).is_none() {
        // The existing Accounts scene owns a whole-process fixture handle. It gets its own process.
        let test = concat!(module_path!(), "::settings_sections_render_fixture");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        assert!(result.status.success() && path.is_file(), "{}\n{}",
            String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        return;
    }
    let part = std::env::var(PART).unwrap();
    let theme = std::env::var(THEME).unwrap();
    let mut s = State::default();
    let root = std::env::temp_dir().join("native-fixture").join(&part).join(&theme);
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    s.data = Some(store.clone());
    let (page, crop) = match part.as_str() {
        "accounts" => {
            crate::agent_accounts_card::scene(&mut s);
            s.agent_accounts.accounts.retain(|account| account.agent.as_str() == "claude");
            s.agent_accounts.accounts.push(locust_core::agent_accounts::Account {
                id: "account_cccccccccccccccccccccccccccccccc".into(),
                name: "Personal".into(), agent: locust_core::agent_accounts::Agent::Claude,
                state: locust_core::agent_accounts::AccountState::Failed,
            });
            s.usage_readings.clear();
            (SettingsPageId::Runtimes, "accounts-claude".to_owned())
        }
        "acp" => {
            use locust_core::acp_agents::ACP_AGENTS_FILE;
            let value = serde_json::json!({ "agents": [{
                "id": "acp_goose", "name": "Goose", "commandLine": "goose acp",
                "answer": { "agentName": "goose", "version": "1.2.3" }
            }] });
            std::fs::write(store.root().join(ACP_AGENTS_FILE), value.to_string()).unwrap();
            crate::pages::show(&mut s, crate::pages::Page::Settings);
            s.settings_panel.page = Some(SettingsPageId::Runtimes);
            crate::settings_panel::own_agents_section::poll(&mut s);
            (SettingsPageId::Runtimes, "acp-agents".to_owned())
        }
        "mcp" => {
            s.settings_panel.door = Some(locust_core::door::State {
                settings: locust_core::door::Settings {
                    enabled: true, own_mode: true, editor_seen: true, conversations: true,
                    ..Default::default()
                },
                claude_command: Some("claude mcp add locust /fixture/locust".into()),
                codex_config: Some("[mcp_servers.locust]\ncommand = \"/fixture/locust\"".into()),
                openclaw_command: Some("openclaw mcp list".into()), message: None,
            });
            s.claude_app.connection = Some(locust_core::claude_app::Connection::Added { stale: false, restart: true });
            s.settings_panel.folds.toggle(crate::settings_panel::BY_HAND_KEY);
            (SettingsPageId::App, "door-local-box".to_owned())
        }
        "chat" => {
            use locust_core::chat_apps::{ChatAppBot, ChatAppLink, ChatAppSettings};
            s.chat_apps.telegram = ChatAppSettings {
                bot: Some(ChatAppBot {
                    username: "fixture_bot".into(), name: "Fixture".into(), invite: None, team: None, open: None,
                }),
                connected: true,
                link: Some(ChatAppLink { url: "https://t.me/fixture_bot?start=fixture".into(), until: "2099-11-08T16:24:00.000Z".into() }),
                ..Default::default()
            };
            (SettingsPageId::App, "chat-apps-box".to_owned())
        }
        _ => panic!("not a Settings fixture: {part}"),
    };
    s.demo = true;
    s.browser.initialized = true;
    s.appearance = Some(theme == "dark");
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(page);
    s.settings_panel.voice.platform = Some("linux");
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Settings evidence", (976.0, 3800.0), State::default,
            |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())))
    };
    let app = rune::App::new(spec).init(move || s).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let args = ["--snap", path.to_str().unwrap(), "--crop", &crop, "--theme", &theme, "--at", "0", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

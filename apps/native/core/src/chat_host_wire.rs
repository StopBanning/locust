//! Private engine-socket spelling for the linked-chat Settings calls. Never format an input
//! request for diagnostics: it may hold a credential. A reply is the public Settings view only.
use super::ChatChange;
use crate::chat_apps::{ChatAppBot, ChatAppChat, ChatAppCode, ChatAppId, ChatAppLink, ChatAppSettings, SlackTokens};
use crate::chat_link::TokenInput;
use serde_json::{Value, json};

pub(super) const UNSUPPORTED: &str = "This engine does not support chat apps yet. Restart Locust to update its engine.";

pub(crate) fn request(app: ChatAppId, change: ChatChange) -> Value {
    let mut request = json!({"op":"chat-app", "app":app.as_str()});
    request["action"] = json!(match change {
        ChatChange::Read => "settings",
        ChatChange::Token(input) => {
            request["input"] = match input {
                TokenInput::Single(token) => json!(token),
                TokenInput::Slack(tokens) => json!({"bot":tokens.bot,"app":tokens.app}),
                TokenInput::Invalid => Value::Null,
            };
            "set-token"
        }
        ChatChange::Pair => "pair",
        ChatChange::Remove => "remove",
        ChatChange::Alerts(on) => {
            request["on"] = json!(on);
            "alerts"
        }
    });
    request
}

pub(crate) fn decode(v: &Value) -> Result<(ChatAppId, ChatChange), String> {
    let invalid = || "The engine could not read that chat app request.".to_owned();
    let app = v["app"].as_str().and_then(ChatAppId::parse).ok_or_else(invalid)?;
    let change = match v["action"].as_str() {
        Some("settings") => ChatChange::Read,
        Some("set-token") => ChatChange::Token(if app == ChatAppId::Slack {
            match (v["input"]["bot"].as_str(), v["input"]["app"].as_str()) {
                (Some(bot), Some(app)) => TokenInput::Slack(SlackTokens { bot: bot.into(), app: app.into() }),
                _ => TokenInput::Invalid,
            }
        } else {
            v["input"].as_str().map(|s| TokenInput::Single(s.into())).unwrap_or(TokenInput::Invalid)
        }),
        Some("pair") => ChatChange::Pair,
        Some("remove") => ChatChange::Remove,
        Some("alerts") => ChatChange::Alerts(v["on"].as_bool().ok_or_else(invalid)?),
        _ => return Err(invalid()),
    };
    Ok((app, change))
}

pub(crate) fn settings_json(s: ChatAppSettings) -> Value {
    json!({
        "bot":s.bot.map(|b| json!({"username":b.username,"name":b.name,"invite":b.invite,"team":b.team,"open":b.open})),
        "chat":s.chat.map(|c| json!({"name":c.name,"username":c.username,"pairedAt":c.paired_at})),
        "link":s.link.map(|l| json!({"url":l.url,"until":l.until})),
        "code":s.code.map(|c| json!({"code":c.code,"until":c.until})),
        "connected":s.connected,
        "message":s.message,
        "alerts":s.alerts,
    })
}

pub(crate) fn settings_from(v: &Value) -> Result<ChatAppSettings, String> {
    let invalid = || "The engine returned unreadable chat app settings.".to_owned();
    let text = |v: &Value, field: &str| v[field].as_str().map(str::to_owned);
    let needed = |v: &Value, field: &str| text(v, field).ok_or_else(invalid);
    let bot = if v["bot"].is_null() { None } else {
        let b = &v["bot"];
        Some(ChatAppBot { username: needed(b,"username")?, name: needed(b,"name")?,
            invite:text(b,"invite"),team:text(b,"team"),open:text(b,"open") })
    };
    let chat = if v["chat"].is_null() { None } else {
        let c = &v["chat"];
        Some(ChatAppChat { name:needed(c,"name")?, username:text(c,"username"), paired_at:needed(c,"pairedAt")? })
    };
    let link = if v["link"].is_null() { None } else {
        Some(ChatAppLink { url:needed(&v["link"],"url")?, until:needed(&v["link"],"until")? })
    };
    let code = if v["code"].is_null() { None } else {
        Some(ChatAppCode { code:needed(&v["code"],"code")?, until:needed(&v["code"],"until")? })
    };
    Ok(ChatAppSettings { bot, chat, link, code, connected:v["connected"].as_bool().ok_or_else(invalid)?,
        message:text(v,"message"),alerts:v["alerts"].as_bool() })
}

//! What a paired browser may ask about calls and Talk (shared/desk-calls.ts:225,242,244,256; main/index.ts:4891-4985):
//! the calls kept with a conversation, the voice they speak in, a greeting already kept for one, and whether Talk is
//! ready on this computer. A call itself is only ever placed in the window: starting one stays refused there.
use super::*;
use locust_core::{call_log, desk_host::{DeskHandler, DeskValue}, runtime::codex_voice, store::Store, talk_shortcut, voice_call_rules, voice_preview};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{Arc, Mutex}};

/// What only the window knows of `available()` (voice-call.ts:231-239), as it last stood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Talk {
    /// This computer can carry a call at all.
    pub(crate) carries: bool,
    pub(crate) folder: bool,
    /// None while the agents are still being looked for.
    pub(crate) codex: Option<bool>,
}
pub(super) type Shared = Arc<Mutex<Option<Talk>>>;

pub(super) const CHANNELS: [&str; 6] =
    ["calls:list", "calls:save", "talk-shortcut:read", "voice-call:available", "voice-call:voices", "voice-preview:saved"];
/// voice-call.ts DEFAULT_CHATGPT_VOICE: Codex's own choice when the person has not made one.
const DEFAULT_VOICE: &str = "cove";

/// Kept for the browser each time the window looks at its data.
pub(super) fn publish(s: &State, shared: &Shared) {
    *shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::voice_panel::talk_facts(s));
}

pub(super) fn register(handlers: &mut HashMap<String, DeskHandler>, store: Store, desk: crate::desk_reads::Shared, talk: Shared) {
    for channel in CHANNELS {
        let (store, desk, talk) = (store.clone(), desk.clone(), talk.clone());
        handlers.insert(channel.to_owned(), Arc::new(move |_, args| {
            if channel == "calls:save" {
                // The profile is checked first, then the outcome goes to this very request: a view that changed since is
                // no refusal of a finished write.
                crate::desk_reads::in_scope(&desk, &store, |_, _, _, _| Ok(()), channel)?;
                let kept = matches!(args, [DeskValue::Json(call), ..] if call_log::save(&store, call).is_ok());
                return Ok(DeskValue::Json(json!(kept)));
            }
            crate::desk_reads::in_scope(&desk, &store, |_, _, _, _| read(channel, &store, args, &talk), channel)
        }));
    }
}

fn read(channel: &str, store: &Store, args: &[DeskValue], talk: &Shared) -> Result<DeskValue, String> {
    let first = match args.first() { Some(DeskValue::Json(value)) => value, _ => &Value::Null };
    Ok(match channel {
        "calls:list" => {
            // call-log.ts `list`: more than a thousand, or one that is no id, is no question.
            let ids: Option<Vec<&str>> = first.as_array().filter(|ids| ids.len() <= 1_000)
                .and_then(|ids| ids.iter().map(Value::as_str).collect());
            DeskValue::Json(json!(ids.map(|ids| call_log::list(store, &ids)).unwrap_or_default()))
        }
        "voice-call:voices" => DeskValue::Json(json!(talk_shortcut::chosen_voice(store).unwrap_or_else(|| DEFAULT_VOICE.into()))),
        "voice-preview:saved" => first.as_str().filter(|voice| voice_call_rules::is_voice(voice))
            .and_then(|voice| voice_preview::saved_for_desktop(store, voice)).map_or(DeskValue::Undefined, DeskValue::Bytes),
        "talk-shortcut:read" => {
            let status = talk_shortcut::status_with_no_keys_taken(store);
            let mut said = json!({ "working": status.working });
            if let Some(keys) = status.keys { said["keys"] = json!(keys); }
            if let Some(why) = status.why { said["why"] = json!(why); }
            DeskValue::Json(said)
        }
        _ => {
            let talk = talk.lock().unwrap_or_else(|e| e.into_inner()).ok_or(NOT_READ)?;
            DeskValue::Json(match refusal(talk, codex_voice::call_policy_refusal(false))? {
                None => json!({ "available": true }),
                Some(why) => json!({ "available": false, "why": why }),
            })
        }
    })
}

const NOT_READ: &str = "Locust on your computer has not read that yet.";

/// index.ts:4892 and voice-call.ts:231-239, in their order. Codex not looked for yet is not known, never "not ready".
fn refusal(talk: Talk, managed: Option<String>) -> Result<Option<String>, String> {
    if !talk.carries { return Ok(Some("Voice calls are on Windows and Mac for now.".into())); }
    if managed.is_some() { return Ok(managed); }
    if !talk.folder { return Ok(Some("Pick a folder first.".into())); }
    match talk.codex {
        None => Err(NOT_READ.into()),
        Some(false) => Ok(Some(codex_voice::MISSING_CODEX.into())),
        Some(true) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whether_talk_is_ready_is_answered_in_electrons_order_and_never_guessed() {
        let all = Talk { carries: true, folder: true, codex: Some(true) };
        let managed = || Some("Your organization turned calls off.".to_owned());
        assert_eq!(refusal(all, None), Ok(None));
        assert_eq!(refusal(Talk { codex: Some(false), ..all }, None), Ok(Some(codex_voice::MISSING_CODEX.into())));
        assert_eq!(refusal(Talk { codex: None, ..all }, None), Err(NOT_READ.into()));
        assert_eq!(refusal(Talk { folder: false, codex: None, ..all }, None), Ok(Some("Pick a folder first.".into())));
        assert_eq!(refusal(Talk { folder: false, ..all }, managed()), Ok(managed()));
        assert_eq!(refusal(Talk { carries: false, ..all }, managed()), Ok(Some("Voice calls are on Windows and Mac for now.".into())));
    }
}

//! What a failure card says (Electron `missionView.ts` `failureMessage`).
//!
//! The host's sentence names only the shape of a failure ("Codex invocation did not complete successfully"); two
//! runs that failed for different reasons read on screen as the same shrug. So the card adds the runtime's own last
//! word: the last line of its stderr that says something, colour codes taken off, a structured log line said as its
//! error. A provider's JSON is said as a sentence ([`crate::provider_error`]); capacity exhaustion is said in English
//! with the runtime's words kept for someone reporting it upstream; a limit the message already names in plain words
//! is not said twice; and a runtime that could not save its own settings file is told apart from the person's project.

use crate::invariants::regex;
use crate::provider_error::provider_error_sentence;

/// Capacity exhaustion, in whatever words a runtime uses for it.
const EXHAUSTION: &[&str] = &[
    r"(?i)\bresource_exhausted\b",
    r"(?i)\binsufficient_quota\b",
    r"(?i)\bquota (?:exceeded|exhausted)\b",
    r"(?i)\brate[_ -]?limit(?:ed| exceeded)?\b",
    r"(?i)\btoo many requests\b",
    r"(?i)\bhttp\s*429\b",
];

/// A failure that already names its limit in plain words, needing no runtime line after it (0.823).
const LIMIT_ALREADY_SAID: &str = r"(?i)\b(?:plan|quota) is used up\b|\bquota reached\b|\busage limit (?:has been |was )?reached\b";

/// The runtime's own settings file, as each CLI names it on disk.
const RUNTIME_CONFIG_FILES: &[&str] = &["cli-config.json", "config.json", "settings.json", "auth.json"];

fn is_exhaustion(text: &str) -> bool {
    EXHAUSTION.iter().any(|p| regex(p).is_match(text))
}

/// The provider's own trouble, which waiting out does help (missionView.ts `PROVIDER_BUSY_PATTERNS`, 0.511). Narrower
/// than carry-on's list ([`crate::carry_on::provider_failed_first`]): no sign-in, no network, no throttle.
const PROVIDER_BUSY: &[&str] = &[
    r"(?i)\bat capacity\b",
    r"(?i)\boverloaded\b",
    r"(?i)\btemporarily unavailable\b",
    r"(?i)\bservice unavailable\b",
    r"(?i)\bhttp\s*(?:502|503|504|529)\b",
    r"(?i)\binternal server error\b",
    r"(?i)\bstream disconnected before completion\b",
];

/// The card's words over Continue (Thread.tsx `onContinueAfterBusy`).
pub const BUSY_CONTINUE_SENTENCE: &str =
    "The model's servers were busy: not your account, and nothing you did. What it finished is kept; Continue picks up where it stopped.";

/// What Continue sends into the same conversation (App.tsx `continueOffer`).
pub const CONTINUE_PROMPT: &str = "Continue from where you stopped.";

/// failedOnItsLimit: the runtime's last word says the model gave up on its limit (a free model's rate limit, a quota).
pub fn failed_on_its_limit(stderr: Option<&str>) -> bool {
    last_stderr_line(stderr).is_some_and(|line| is_exhaustion(&message_of_log_line(&line)))
}

/// failedOnProviderSide: a run the provider dropped (busy, overloaded, disconnected, a 5xx), read from the host's
/// message and the runtime's last stderr line; never a limit of the person's own, a sign-in, or anything else.
pub fn failed_on_provider_side(message: Option<&str>, stderr: Option<&str>) -> bool {
    let said = [message.unwrap_or("").to_owned(), message_of_log_line(&last_stderr_line(stderr).unwrap_or_default())];
    if said.iter().any(|text| is_exhaustion(text)) {
        return false;
    }
    said.iter().any(|text| PROVIDER_BUSY.iter().any(|p| regex(p).is_match(text)))
}

/// The run.failed payload form of [`failed_on_provider_side`].
pub fn payload_failed_on_provider_side(payload: &serde_json::Value) -> bool {
    failed_on_provider_side(payload["message"].as_str(), payload["process"]["stderr"].as_str())
}

/// The turn's record ended failed: its last `run.failed`, when nothing started, completed or was cancelled after it.
/// Never while it runs (App.tsx: `shown.phase !== 'failed'`).
fn ended_failed<'a>(events: impl IntoIterator<Item = &'a serde_json::Value>, running: bool) -> Option<&'a serde_json::Value> {
    if running {
        return None;
    }
    let mut last: Option<&serde_json::Value> = None;
    for e in events {
        if matches!(e["type"].as_str(), Some("run.failed" | "run.completed" | "run.cancelled" | "run.started")) {
            last = Some(e);
        }
    }
    last.filter(|e| e["type"] == "run.failed").map(|e| &e["payload"])
}

/// continueOffer: the turn's record ended failed, and its last failure was the provider's side. Not while it runs.
pub fn offers_continue<'a>(events: impl IntoIterator<Item = &'a serde_json::Value>, running: bool) -> bool {
    ended_failed(events, running).is_some_and(payload_failed_on_provider_side)
}

/// missionView.ts `UNAVAILABLE_PATTERN` (0.711): OpenCode's free-model provider is down, or OpenCode's own service
/// refused the free model outright ("Invalid credential" on free models).
const MODEL_UNAVAILABLE: &str = r"(?i)\b(?:model|endpoint) is unavailable\b|\brefused the free model\b";

/// missionView.ts `modelUnavailable`: a free model whose provider is down or refused by OpenCode's own service.
pub fn model_unavailable(message: Option<&str>) -> bool {
    message.is_some_and(|m| regex(MODEL_UNAVAILABLE).is_match(m))
}

/// limitOffer's reading: the turn ended failed on its model's limit (the runtime's last word) or on a down free model
/// (`model_unavailable`). Which model comes next is the window's to say (`route_rows::next_free_model`).
pub fn offers_next_model<'a>(events: impl IntoIterator<Item = &'a serde_json::Value>, running: bool) -> bool {
    ended_failed(events, running).is_some_and(|payload| {
        failed_on_its_limit(payload["process"]["stderr"].as_str())
            || model_unavailable(payload["message"].as_str())
    })
}

/// Whether the next-model offer is because the model's provider is down (`why: 'down'` in Thread.tsx `limitModel`).
pub fn offers_next_model_down<'a>(events: impl IntoIterator<Item = &'a serde_json::Value>, running: bool) -> bool {
    ended_failed(events, running).is_some_and(|payload| model_unavailable(payload["message"].as_str()))
}

/// signInOffer's reading: the turn ended failed because its runtime is signed out (`kind: authentication-failed`).
pub fn offers_sign_in<'a>(events: impl IntoIterator<Item = &'a serde_json::Value>, running: bool) -> bool {
    ended_failed(events, running).is_some_and(|payload| payload["kind"] == "authentication-failed")
}

/// The words over the failure card's Sign in (Thread.tsx `signInRuntime`).
pub fn signed_out_sentence(runtime: &str) -> String {
    format!("{} is signed out. Sign in again, then send your message.", crate::carry_on::display_name(runtime))
}

/// The same for a turn that ran on an account the person added, by the name they gave it.
pub fn signed_out_account_sentence(runtime: &str, account: &str) -> String {
    format!("{} is signed out of \u{201c}{account}\u{201d}. Sign in again, then send your message.", crate::carry_on::display_name(runtime))
}

/// Once that sign-in is done; `name` is the agent, or the account.
pub fn signed_in_again_sentence(name: &str) -> String {
    format!("{name} is signed in. Your message can go back in the chat box, to send again.")
}

/// The words over the failure card's next model (Thread.tsx `limitModel`, why `limit`).
pub const AT_ITS_LIMIT_SENTENCE: &str = "This model is at its limit. Switching puts your message back in the chat box, to send there.";

/// The words over the failure card's next model when its provider is down (Thread.tsx `limitModel`, why `down`).
pub const MODEL_DOWN_SENTENCE: &str =
    "This model\u{2019}s provider is down for now. Switching puts your message back in the chat box, to send there.";

/// A runtime that could not rename over its OWN settings file (on Windows, while another run of it had it open).
fn is_locked_runtime_config(said: &str) -> bool {
    said.to_lowercase().contains("rename")
        && (regex(r"(?i)\bEPERM\b").is_match(said) || regex(r"(?i)\boperation not permitted\b").is_match(said))
        && RUNTIME_CONFIG_FILES.iter().any(|name| said.contains(name))
}

/// The last line of stderr that says something, terminal colour codes taken off.
pub fn last_stderr_line(stderr: Option<&str>) -> Option<String> {
    let plain = regex("\x1b\\[[0-9;?]*[ -/]*[@-~]").replace_all(stderr?, "");
    plain.split('\n').map(str::trim).filter(|line| !line.is_empty()).last().map(str::to_owned)
}

/// A structured log line (`level=ERROR ... message="..." error.error="..."`), said as its error, else its message;
/// anything that is not such a line is kept as it is.
pub fn message_of_log_line(line: &str) -> String {
    if !regex(r"\blevel=[A-Z]+\b").is_match(line) || !regex(r#"\b[a-zA-Z.]+=""#).is_match(line) {
        return line.to_owned();
    }
    let quoted = |key: &str| -> Option<String> {
        let at = line.find(&format!("{key}=\""))?;
        let mut text = String::new();
        let mut chars = line[at + key.len() + 2..].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some(next) => text.push(next),
                    None => text.push('\\'),
                },
                '"' => return Some(text.trim().to_owned()),
                _ => text.push(c),
            }
        }
        Some(text.trim().to_owned())
    };
    quoted("error.error").or_else(|| quoted("error")).or_else(|| quoted("message")).unwrap_or_else(|| line.to_owned())
}

/// Two messages that say the same thing, allowing for the trim and the trailing period one channel adds.
pub fn same_sentence(a: &str, b: &str) -> bool {
    let norm = |text: &str| regex(r"\.\s*$").replace(text.trim(), "").to_lowercase();
    let (left, right) = (norm(a), norm(b));
    !left.is_empty() && (left == right || left.contains(&right) || right.contains(&left))
}

/// The runtime's display name for a transport or startup sentence.
pub fn runtime_display_name(runtime: &str) -> &str {
    match runtime {
        "codex" => "Codex CLI",
        "claude" => "Claude Code",
        "cursor" => "Cursor Agent",
        "opencode" => "OpenCode",
        "copilot" => "Copilot CLI",
        "antigravity" => "Antigravity",
        "muse" => "Muse Code",
        "kilo" => "Kilo",
        "apple" => "Apple Intelligence",
        _ => runtime,
    }
}

fn is_enoent(said: &str) -> bool {
    said.contains("(ENOENT)")
        || said.contains("os error 2)")
        || said.contains("No such file or directory")
        || said.contains("cannot find the file")
}

fn is_eacces(said: &str) -> bool {
    said.contains("(EACCES)")
        || said.contains("(EPERM)")
        || said.contains("os error 13)")
        || said.contains("os error 1)")
        || said.contains("Permission denied")
        || said.contains("Operation not permitted")
}

/// Words that are only ever about the program itself not starting, or going: the whole message, never a part of one. An
/// agent's own "write /x: Permission denied (os error 13)" is about its work, and says what to do about it.
fn is_raw_transport_error(said: &str) -> bool {
    let said = said.trim();
    let bare = |said: &str| !said.contains([':', '\n']) && (is_enoent(said) || is_eacces(said));
    said == "stream closed" || said.starts_with("Runtime process failed to start") || bare(said)
}

/// What went wrong with the runtime's process, in its own name (Electron `codex-mission.ts` `transportSentence`).
pub fn transport_sentence(runtime: &str, cwd: Option<&str>, why: &str) -> String {
    let name = runtime_display_name(runtime);
    if !why.contains("failed to start") && !is_enoent(why) && !is_eacces(why) {
        return format!("{name} stopped unexpectedly, before it said it had finished.");
    }
    if let Some(dir) = cwd.filter(|d| !d.is_empty())
        && !std::path::Path::new(dir).exists()
    {
        return format!("{name} could not start: the folder it works in, {dir}, is not there any more.");
    }
    if is_enoent(why) {
        return format!(
            "{name} could not be started: its program was not found. It may have been moved or uninstalled; Settings can install it again."
        );
    }
    if is_eacces(why) {
        return format!("{name} could not be started: this computer did not allow its program to run.");
    }
    format!("{name} could not be started.")
}

/// The failure card's words: the host's message, and the runtime's own last word when it adds something.
pub fn failure_message(message: &str, stderr: Option<&str>, runtime: Option<&str>) -> String {
    failure_message_in_cwd(message, stderr, runtime, None)
}

/// Like [`failure_message`], with the conversation's working folder so a missing folder is named first.
pub fn failure_message_in_cwd(
    message: &str,
    stderr: Option<&str>,
    runtime: Option<&str>,
    cwd: Option<&str>,
) -> String {
    if let Some(rt) = runtime
        && is_raw_transport_error(message)
    {
        return transport_sentence(rt, cwd, message);
    }
    let readable = provider_error_sentence(message, runtime);
    if readable != message {
        return readable;
    }
    let Some(line) = last_stderr_line(stderr) else {
        return message.to_owned();
    };
    let said = message_of_log_line(&line);
    let readable_stderr = provider_error_sentence(&said, runtime);
    if readable_stderr != said {
        return readable_stderr;
    }
    if same_sentence(message, &said) {
        return message.to_owned();
    }
    if is_exhaustion(&said) {
        // Already said in plain words (Muse Code's plan used up, Antigravity's quota reached): the runtime's line
        // would only repeat it behind "out of capacity", request id and raw JSON included. The record keeps them.
        if regex(LIMIT_ALREADY_SAID).is_match(message) {
            return message.to_owned();
        }
        return format!("{message} The runtime reported that it is out of capacity right now \u{2014} its own limit, not this machine's: {said}");
    }
    if is_locked_runtime_config(&said) {
        return format!(
            "{message} It could not save its own settings file, which another run of the same runtime had open \u{2014} that file is the runtime's own, in your home folder, and nothing in this workspace was denied to it. Starting the run again usually works."
        );
    }
    format!("{message} The runtime's own last word was: {said}")
}

#[cfg(test)]
#[path = "failure_words_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "busy_continue_tests.rs"]
mod busy_continue_tests;

#[cfg(test)]
#[path = "model_unavailable_tests.rs"]
mod model_unavailable_tests;

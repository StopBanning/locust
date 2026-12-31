//! Telegram Bot API transport and ChatApp (Electron `main/telegram.ts`, 0.831): long-polling `getUpdates`,
//! `sendMessage` with HTML and plain-text fallback, inline keyboards, and token verification via `getMe`/`getWebhookInfo`.

use crate::chat_apps::{ChatAppBot, ChatAppCode, ChatAppId, ChatAppLink};
use crate::chat_http::{HttpClient, HttpRequest, HttpResponse};
use crate::chat_link::{
    ChatApp, ChatBot, ChatCommand, ChatEvents, ChatIncoming, ChatLink, ChatLinkOptions, ChatPress, ChatSendExtra,
    ChatTransport, ChatWords, ParsedCommand, TokenInput, create_chat_link, random_base64url,
};
use crate::chat_sleep::{Retry, SAMPLE_EVERY, SleepCheck, SleepGap, TELEGRAM_GRACE};
use crate::chat_telegram_fmt::{
    TELEGRAM_MESSAGE_MAX, answer_messages, is_telegram_token, parsed_command, plain_of, telegram_escape, telegram_whole,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const TELEGRAM_FILE: &str = "telegram.json";
pub const TELEGRAM_API: &str = "https://api.telegram.org";

#[derive(Clone)]
pub struct TelegramOptions {
    pub http: Arc<dyn HttpClient>,
    pub api: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub poll_seconds: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct TelegramError {
    pub code: u16,
    pub description: String,
    pub retry_after: Option<u64>,
}

fn telegram_call(
    opts: &TelegramOptions,
    token: &str,
    method: &str,
    body: Value,
    timeout_secs: u64,
) -> Result<Value, TelegramError> {
    telegram_response(opts.http.send(telegram_request(opts, token, method, body, timeout_secs)))
}

fn telegram_request(opts: &TelegramOptions, token: &str, method: &str, body: Value, timeout_secs: u64) -> HttpRequest {
    let base = opts.api.as_ref().map(|f| f()).unwrap_or_else(|| TELEGRAM_API.to_owned());
    let base = base.trim_end_matches('/');
    HttpRequest {
        method: "POST".into(),
        url: format!("{base}/bot{token}/{method}"),
        headers: vec![("content-type".into(), "application/json".into())],
        body: Some(body.to_string().into_bytes()),
        timeout_secs,
    }
}

fn telegram_response(response: Result<HttpResponse, String>) -> Result<Value, TelegramError> {
    let resp = response.map_err(|_| TelegramError {
        code: 0,
        description: "Telegram could not be reached.".into(),
        retry_after: None,
    })?;
    let data: Option<Value> = serde_json::from_slice(&resp.body).ok();
    if let Some(ref v) = data {
        if v["ok"] == true {
            return Ok(v["result"].clone());
        }
        let code = v["error_code"].as_u64().map(|n| n as u16).unwrap_or(resp.status);
        let desc = v["description"]
            .as_str()
            .map(|s| s.chars().take(300).collect())
            .unwrap_or_else(|| format!("Telegram answered {}.", resp.status));
        let retry_after = v["parameters"]["retry_after"].as_u64();
        return Err(TelegramError { code, description: desc, retry_after });
    }
    Err(TelegramError {
        code: resp.status,
        description: format!("Telegram answered {}.", resp.status),
        retry_after: None,
    })
}

fn name_of(user: &Value) -> String {
    let first = user["first_name"].as_str().filter(|s| !s.is_empty());
    let last = user["last_name"].as_str().filter(|s| !s.is_empty());
    let parts: Vec<&str> = [first, last].into_iter().flatten().collect();
    if parts.is_empty() { "Your chat".into() } else { parts.join(" ") }
}

fn incoming_of(msg: &Value) -> ChatIncoming {
    let from_obj = &msg["from"];
    let from = from_obj["id"]
        .as_i64()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let msg_id = msg["message_id"]
        .as_i64()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let place = msg["chat"]["id"]
        .as_i64()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let date = msg["date"].as_u64().unwrap_or_else(|| {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    });
    ChatIncoming {
        from,
        bot: from_obj["is_bot"] == true,
        place,
        direct: msg["chat"]["type"].as_str() == Some("private"),
        id: msg_id.clone(),
        text: msg["text"].as_str().map(str::to_owned),
        sent_at: date * 1000,
        reply_to: msg["reply_to_message"]["message_id"].as_i64().map(|n| n.to_string()),
        answer_to: Some(msg_id),
        name: Some(name_of(from_obj)),
        username: from_obj["username"].as_str().map(str::to_owned),
        command: None,
        respond: None,
    }
}

fn is_parse_error(desc: &str) -> bool {
    let lower = desc.to_lowercase();
    lower.contains("entit") || lower.contains("tag") || lower.contains("parse")
}

/// How long new messages wait after the disk refused to keep the place in the chat.
const PLACE_UNSAVED_MS: u64 = 5_000;

#[derive(Default)]
struct PollAttempt {
    result: Mutex<PollResult>,
    wake: Condvar,
}

#[derive(Default)]
struct PollResult {
    interrupted: bool,
    response: Option<Result<HttpResponse, String>>,
}

impl PollAttempt {
    fn interrupt(&self) {
        crate::invariants::lock(&self.result).interrupted = true;
        self.wake.notify_all();
    }

    #[cfg(any(target_os = "macos", test))]
    fn finish(&self, response: Result<HttpResponse, String>) {
        crate::invariants::lock(&self.result).response = Some(response);
        self.wake.notify_all();
    }

    #[cfg(any(target_os = "macos", test))]
    fn wait(&self, until_interrupted: bool) -> Option<Result<HttpResponse, String>> {
        let state = crate::invariants::lock(&self.result);
        let mut state = self.wake.wait_while(state, |state| {
            state.response.is_none() && !(until_interrupted && state.interrupted)
        }).unwrap_or_else(|e| e.into_inner());
        state.response.take()
    }
}

#[derive(Default)]
struct PollState {
    active: Option<Arc<PollAttempt>>,
    retry: Option<Retry>,
    waking_until: Option<Instant>,
}

// Only getUpdates needs to be cancelled. Keep the shared HTTP client for all
// other requests, including answers, whose delivery could be unknown.
#[cfg(target_os = "macos")]
mod mac_poll {
    use super::*;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_foundation::{
        NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL,
        NSURLResponse, NSURLSession, NSURLSessionConfiguration,
    };

    pub(super) fn session() -> Retained<NSURLSession> {
        let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        NSURLSession::sessionWithConfiguration(&config)
    }

    pub(super) fn send(session: &NSURLSession, req: HttpRequest, poll: &Arc<PollAttempt>) -> Result<HttpResponse, String> {
        let url = NSURL::URLWithString(&NSString::from_str(&req.url)).ok_or("invalid poll URL")?;
        let request = NSMutableURLRequest::requestWithURL(&url);
        request.setHTTPMethod(&NSString::from_str(&req.method));
        request.setTimeoutInterval(req.timeout_secs as f64);
        for (key, value) in req.headers {
            request.setValue_forHTTPHeaderField(Some(&NSString::from_str(&value)), &NSString::from_str(&key));
        }
        if let Some(body) = req.body {
            request.setHTTPBody(Some(&NSData::with_bytes(&body)));
        }

        let completion = poll.clone();
        let block = RcBlock::new(move |data: *mut NSData, resp: *mut NSURLResponse, err: *mut NSError| {
            let answer = if !err.is_null() || resp.is_null() {
                Err("Telegram poll ended without a response".into())
            } else {
                let status = unsafe { &*resp }.downcast_ref::<NSHTTPURLResponse>().map_or(0, |r| r.statusCode() as u16);
                let body = if data.is_null() { Vec::new() } else { unsafe { &*data }.to_vec() };
                Ok(HttpResponse { status, headers: Vec::new(), body })
            };
            completion.finish(answer);
        });
        if crate::invariants::lock(&poll.result).interrupted {
            return Err("Telegram poll was interrupted".into());
        }
        let task = unsafe { session.dataTaskWithRequest_completionHandler(&request, &block) };
        task.resume();
        if let Some(answer) = poll.wait(true) {
            return answer;
        }
        task.cancel();
        // Do not start a replacement while the old request is still active.
        let _ = poll.wait(false);
        Err("Telegram poll was interrupted".into())
    }
}

struct TelegramTransport {
    token: String,
    options: TelegramOptions,
    events: Arc<dyn ChatEvents>,
    stop_flag: Arc<AtomicBool>,
    poll_state: Mutex<PollState>,
    stop_wake: Condvar,
    sleep: Mutex<SleepCheck>,
    #[cfg(test)]
    wait_wakes: std::sync::atomic::AtomicUsize,
}

impl TelegramTransport {
    fn start(token: String, options: TelegramOptions, events: Arc<dyn ChatEvents>, native_poll: bool) -> Arc<Self> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let transport = Arc::new(Self {
            token,
            options,
            events,
            stop_flag,
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            #[cfg(test)]
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        });
        let watch = transport.clone();
        std::thread::spawn(move || {
            let mut state = crate::invariants::lock(&watch.poll_state);
            while !watch.stop_flag.load(Ordering::SeqCst) {
                state = watch.stop_wake.wait_timeout(state, SAMPLE_EVERY).unwrap_or_else(|e| e.into_inner()).0;
                drop(state);
                watch.check_for_sleep();
                state = crate::invariants::lock(&watch.poll_state);
            }
        });
        let t = transport.clone();
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            if native_poll {
                let session = mac_poll::session();
                t.poll_loop(|request, poll| mac_poll::send(&session, request, poll));
                session.finishTasksAndInvalidate();
                return;
            }
            let _ = native_poll;
            t.poll_loop(|request, _| t.options.http.send(request));
        });
        transport
    }

    fn check_for_sleep(&self) {
        let gap = crate::invariants::lock(&self.sleep).slept();
        if let Some(gap) = gap {
            self.after_sleep(Instant::now(), gap);
        }
    }

    fn after_sleep(&self, now: Instant, gap: SleepGap) {
        if !self.events.may_reconnect() {
            return;
        }
        {
            let mut state = crate::invariants::lock(&self.poll_state);
            if self.stop_flag.load(Ordering::SeqCst) {
                return;
            }
            let at = now + TELEGRAM_GRACE;
            state.waking_until = Some(at);
            if let Some(retry) = &mut state.retry {
                retry.after_sleep(at);
            }
            if let Some(poll) = &state.active {
                poll.interrupt();
            }
        }
        self.events.reconnecting(gap);
        self.stop_wake.notify_all();
    }

    fn next_poll(&self) -> Option<(Arc<PollAttempt>, bool)> {
        let mut state = crate::invariants::lock(&self.poll_state);
        loop {
            #[cfg(test)]
            self.wait_wakes.fetch_add(1, Ordering::Relaxed);
            if self.stop_flag.load(Ordering::SeqCst) {
                return None;
            }
            let next = state.retry.as_ref().map(|retry| retry.at).max(state.waking_until);
            let left = next.map_or(Duration::ZERO, |at| at.saturating_duration_since(Instant::now()));
            if left.is_zero() {
                state.retry = None;
                let poll = Arc::new(PollAttempt::default());
                state.active = Some(poll.clone());
                return Some((poll, state.waking_until.is_some()));
            }
            state = self.stop_wake.wait_timeout(state, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn back_off(&self, ms: u64, service_wait: bool) {
        let mut state = crate::invariants::lock(&self.poll_state);
        state.retry = Some(Retry { at: Instant::now() + Duration::from_millis(ms), service_wait });
    }

    fn poll_loop(&self, send: impl Fn(HttpRequest, &Arc<PollAttempt>) -> Result<HttpResponse, String>) {
        let poll_seconds = self.options.poll_seconds.unwrap_or(25);
        let mut backoff_ms = 2_000u64;
        let mut first = true;

        while let Some((poll, waking)) = self.next_poll() {
            if !self.events.may_reconnect() { break; }
            let step = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut body = json!({
                    "timeout": if first || waking { 0 } else { poll_seconds },
                    "allowed_updates": ["message", "callback_query"],
                });
                let offset = self.events.offset();
                if let Some(offset) = offset {
                    body["offset"] = json!(offset);
                }
                let request = telegram_request(&self.options, &self.token, "getUpdates", body, poll_seconds + 20);
                let reply = telegram_response(send(request, &poll));
                self.check_for_sleep();
                let mut state = crate::invariants::lock(&self.poll_state);
                let interrupted = crate::invariants::lock(&poll.result).interrupted;
                state.active = None;
                if interrupted && !matches!(&reply, Err(err) if err.code == 401 || err.code == 404) {
                    return false;
                }
                if reply.is_ok() {
                    state.waking_until = None;
                }
                drop(state);
                match reply {
                    Ok(updates_val) => {
                        if self.stop_flag.load(Ordering::SeqCst) {
                            return true;
                        }
                        first = false;
                        self.events.connected();
                        backoff_ms = 2_000;
                        if let Some(updates) = updates_val.as_array() {
                            let id_of = |update: &Value| {
                                update["update_id"].as_i64().filter(|id| offset.is_none_or(|offset| *id >= offset))
                            };
                            // Electron moves its place past the whole batch first. Here it moves with each one, as it is
                            // handed over: closing Locust halfway leaves the rest to be read again, and what may have
                            // started a turn never is.
                            let mut updates: Vec<(i64, &Value)> = updates.iter().filter_map(|one| Some((id_of(one)?, one))).collect();
                            updates.sort_by_key(|(id, _)| *id);
                            updates.dedup_by_key(|(id, _)| *id);
                            {
                                for (id, one) in updates {
                                    if self.stop_flag.load(Ordering::SeqCst) {
                                        return true;
                                    }
                                    let next = id.saturating_add(1);
                                    // A panic handling one update costs only that update, and never stops later ones.
                                    let handed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        if one["message"].is_object() {
                                            self.events.message_at(incoming_of(&one["message"]), next)
                                        } else if one["callback_query"].is_object() {
                                            let q = &one["callback_query"];
                                            let qid = q["id"].as_str().unwrap_or("").to_owned();
                                            let opts = self.options.clone();
                                            let tok = self.token.clone();
                                            self.events.press_at(ChatPress {
                                                from: q["from"]["id"].as_i64().map(|n| n.to_string()).unwrap_or_default(),
                                                place: q["message"]["chat"]["id"].as_i64().map(|n| n.to_string()).unwrap_or_default(),
                                                message: q["message"]["message_id"].as_i64().map(|n| n.to_string()).unwrap_or_default(),
                                                data: q["data"].as_str().unwrap_or("").to_owned(),
                                                answer: Arc::new(move |text| {
                                                    let mut b = json!({"callback_query_id": qid});
                                                    if let Some(t) = text {
                                                        b["text"] = json!(t);
                                                    }
                                                    let _ = telegram_call(&opts, &tok, "answerCallbackQuery", b, 10);
                                                }),
                                            }, next)
                                        } else {
                                            true
                                        }
                                    }));
                                    if self.stop_flag.load(Ordering::SeqCst) {
                                        return true;
                                    }
                                    if matches!(handed, Ok(false)) {
                                        // It and the rest are asked for again, once the disk takes the place after it.
                                        self.events.trouble("Locust could not save to this computer's disk, so new Telegram messages wait. Check that the disk is not full. Locust keeps trying.", false);
                                        self.back_off(PLACE_UNSAVED_MS, false);
                                        return false;
                                    }
                                    if self.events.offset().is_none_or(|at| at < next) {
                                        self.events.set_offset(next);
                                    }
                                }
                            }
                        }
                        false
                    }
                    Err(err) => {
                        if self.stop_flag.load(Ordering::SeqCst) {
                            return true;
                        }
                        if err.code == 401 || err.code == 404 {
                            self.stop();
                            self.events.trouble(
                                "Telegram no longer takes this bot\u{2019}s token. Paste a new one from @BotFather.",
                                true,
                            );
                            return true;
                        }
                        let msg = if err.code == 409 {
                            "Another program is reading this bot\u{2019}s messages. Give Locust a bot of its own, made with @BotFather."
                        } else {
                            "Telegram could not be reached. Locust keeps trying."
                        };
                        if err.code != 0 || crate::invariants::lock(&self.poll_state).waking_until.is_none() {
                            self.events.trouble(msg, false);
                        }
                        let wait_ms = if err.code == 409 { 30_000 } else { backoff_ms };
                        self.back_off(wait_ms, err.code == 409);
                        backoff_ms = (backoff_ms * 2).min(60_000);
                        false
                    }
                }
            }));
            crate::invariants::lock(&self.poll_state).active = None;
            match step {
                Ok(true) => break,
                Ok(false) => {}
                Err(_) => {
                    self.back_off(backoff_ms, false);
                    backoff_ms = (backoff_ms * 2).min(60_000);
                }
            }
        }
        self.stop();
    }
}

impl ChatTransport for TelegramTransport {
    fn check_wake(self: Arc<Self>) {
        self.check_for_sleep();
    }

    fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let poll = crate::invariants::lock(&self.poll_state).active.take();
        if let Some(poll) = poll {
            poll.interrupt();
        }
        self.stop_wake.notify_all();
    }

    fn send(&self, place: &str, html: &str, extra: &ChatSendExtra) -> Option<String> {
        let chat_id: i64 = place.parse().ok()?;
        let mut body = json!({
            "chat_id": chat_id,
            "link_preview_options": { "is_disabled": true },
        });
        if let Some(ref answer_to) = extra.answer_to {
            if !extra.continued {
                if let Ok(mid) = answer_to.parse::<i64>() {
                    body["reply_parameters"] = json!({
                        "message_id": mid,
                        "allow_sending_without_reply": true,
                    });
                }
            }
        }
        if !extra.buttons.is_empty() {
            let keyboard: Vec<Vec<Value>> = extra
                .buttons
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|b| json!({ "text": b.label, "callback_data": b.data }))
                        .collect()
                })
                .collect();
            body["reply_markup"] = json!({ "inline_keyboard": keyboard });
        }

        for attempt in 0..2 {
            let mut req_body = body.clone();
            req_body["text"] = json!(html);
            req_body["parse_mode"] = json!("HTML");
            match telegram_call(&self.options, &self.token, "sendMessage", req_body, 15) {
                Ok(res) => return res["message_id"].as_i64().map(|n| n.to_string()),
                Err(err) => {
                    if err.code == 400 && is_parse_error(&err.description) {
                        let mut plain_body = body.clone();
                        plain_body["text"] = json!(plain_of(html));
                        return telegram_call(&self.options, &self.token, "sendMessage", plain_body, 15)
                            .ok()
                            .and_then(|res| res["message_id"].as_i64().map(|n| n.to_string()));
                    }
                    if err.code == 429 && attempt == 0 {
                        let secs = err.retry_after.unwrap_or(3).min(30);
                        std::thread::sleep(Duration::from_secs(secs));
                        continue;
                    }
                    if err.code == 403 {
                        self.events.problem(
                            "The chat blocked the bot, so Locust\u{2019}s messages do not reach it. Unblock it in Telegram.",
                        );
                    }
                    self.events.note(&format!("a message was not sent: {}", err.description));
                    return None;
                }
            }
        }
        None
    }

    fn edit(&self, place: &str, message_id: &str, html: &str) {
        let (Ok(chat_id), Ok(mid)) = (place.parse::<i64>(), message_id.parse::<i64>()) else {
            return;
        };
        let mut body = json!({
            "chat_id": chat_id,
            "message_id": mid,
            "link_preview_options": { "is_disabled": true },
            "reply_markup": { "inline_keyboard": [] },
            "text": html,
            "parse_mode": "HTML",
        });
        if let Err(err) = telegram_call(&self.options, &self.token, "editMessageText", body.clone(), 15) {
            if err.code == 400 && is_parse_error(&err.description) {
                body.as_object_mut().unwrap().remove("parse_mode");
                body["text"] = json!(plain_of(html));
                let _ = telegram_call(&self.options, &self.token, "editMessageText", body, 15);
            }
        }
    }

    fn typing(&self, place: &str) {
        if let Ok(chat_id) = place.parse::<i64>() {
            let _ = telegram_call(
                &self.options,
                &self.token,
                "sendChatAction",
                json!({"chat_id": chat_id, "action": "typing"}),
                10,
            );
        }
    }

    fn has_typing(&self) -> bool {
        true
    }

    fn typing_ms(&self) -> Option<u64> {
        Some(4_500)
    }

    fn commands(&self, list: &[ChatCommand]) -> Result<(), String> {
        let cmds: Vec<Value> = list
            .iter()
            .map(|c| json!({ "command": c.command, "description": c.description }))
            .collect();
        telegram_call(&self.options, &self.token, "setMyCommands", json!({ "commands": cmds }), 15)
            .map(|_| ())
            .map_err(|e| e.description)
    }
}

pub struct TelegramApp {
    native_poll: bool,
    options: TelegramOptions,
    words: ChatWords,
}

impl TelegramApp {
    pub fn new(options: TelegramOptions) -> Arc<Self> {
        Self::with_poll(options, false)
    }

    fn with_poll(options: TelegramOptions, native_poll: bool) -> Arc<Self> {
        Arc::new(Self {
            native_poll,
            options,
            words: ChatWords {
                address: |cmd, _| format!("/{cmd}"),
                own: |cmd| format!("/{cmd}"),
                who_line: |cmd, name, role| format!("/{cmd} {}, {}", telegram_escape(name), telegram_escape(role)),
                carry_on: "Reply to an answer to carry on that conversation.",
                reply_to_card_or_own: "Or reply to this message with an answer of your own.",
                reply_to_card_only: "Reply to this message with your answer.",
                wrong_code: "That link does not pair this chat any more. Make a new one in Locust: Settings > General > Chat apps.",
                help_more: None,
                no_token: "Paste a bot\u{2019}s token first.",
                unreadable: "The bot\u{2019}s token could not be read on this computer. Paste it again.",
            },
        })
    }
}

impl ChatApp for TelegramApp {
    fn id(&self) -> ChatAppId {
        ChatAppId::Telegram
    }
    fn file(&self) -> &'static str {
        TELEGRAM_FILE
    }
    fn escape(&self, text: &str) -> String {
        telegram_escape(text)
    }
    fn bold(&self, text: &str) -> String {
        format!("<b>{}</b>", telegram_escape(text))
    }
    fn italic(&self, text: &str) -> String {
        format!("<i>{}</i>", telegram_escape(text))
    }
    fn answer_parts(&self, name: &str, markdown: &str) -> Vec<String> {
        answer_messages(name, markdown, TELEGRAM_MESSAGE_MAX)
    }
    fn whole(&self, text: &str, room: usize) -> String {
        telegram_whole(text, room)
    }
    fn card_max(&self) -> usize {
        TELEGRAM_MESSAGE_MAX
    }
    fn parse(&self, text: &str, bot: &ChatBot) -> Option<ParsedCommand> {
        parsed_command(text, &bot.username)
    }
    fn code_in(&self, text: &str, bot: &ChatBot) -> Option<String> {
        let cmd = parsed_command(text, &bot.username)?;
        if cmd.command == "start" && !cmd.rest.is_empty() {
            Some(cmd.rest)
        } else {
            None
        }
    }
    fn fresh_code(&self) -> Result<String, String> {
        random_base64url(12)
    }
    fn pairing(&self, bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>) {
        (
            Some(ChatAppLink {
                url: format!("https://t.me/{}?start={code}", bot.username),
                until: until.to_owned(),
            }),
            None,
        )
    }
    fn shown(&self, bot: &ChatBot) -> ChatAppBot {
        ChatAppBot {
            username: bot.username.clone(),
            name: bot.name.clone(),
            invite: None,
            team: None,
            open: None,
        }
    }
    fn shape(&self, given: &TokenInput) -> Result<String, String> {
        let candidate = match given {
            TokenInput::Single(s) => s.trim(),
            _ => "",
        };
        if is_telegram_token(candidate) {
            Ok(candidate.to_owned())
        } else {
            Err("That is not a bot\u{2019}s token. @BotFather gives one like 123456789:AAH\u{2026}, on a line of its own: copy all of it.".into())
        }
    }
    fn verify(&self, secret: &str) -> Result<ChatBot, String> {
        let map_err = |err: TelegramError| -> String {
            if err.code == 401 || err.code == 404 {
                "Telegram does not know that token. Copy it again from @BotFather.".into()
            } else {
                "Telegram could not be reached. Check the connection, then try again.".into()
            }
        };
        let bot = telegram_call(&self.options, secret, "getMe", json!({}), 15).map_err(map_err)?;
        let hook = telegram_call(&self.options, secret, "getWebhookInfo", json!({}), 15).map_err(map_err)?;
        if hook["url"].as_str().is_some_and(|u| !u.is_empty()) {
            return Err("This bot sends its messages to another program already. Make a new bot for Locust with @BotFather.".into());
        }
        Ok(ChatBot {
            id: bot["id"].as_i64().map(|n| n.to_string()).unwrap_or_default(),
            username: bot["username"].as_str().unwrap_or("").to_owned(),
            name: bot["first_name"].as_str().unwrap_or("").to_owned(),
            extra: BTreeMap::new(),
        })
    }
    fn keeps(&self, secret: &str) -> bool {
        is_telegram_token(secret)
    }
    fn connect(&self, secret: &str, _bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport> {
        TelegramTransport::start(secret.to_owned(), self.options.clone(), events, self.native_poll)
    }
    fn words(&self) -> &ChatWords {
        &self.words
    }
}

pub fn create_telegram_link(tg_options: TelegramOptions, link_options: ChatLinkOptions) -> Arc<ChatLink> {
    create_chat_link(TelegramApp::new(tg_options), link_options)
}

pub(crate) fn create_native_telegram_link(options: TelegramOptions, link_options: ChatLinkOptions) -> Arc<ChatLink> {
    create_chat_link(TelegramApp::with_poll(options, true), link_options)
}

#[cfg(test)]
#[path = "chat_telegram_tests.rs"]
mod parity_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_http::HttpResponse;
    use crate::chat_link::{ChatMission, ChatStart, ChatTeammate};
    use crate::own_models::SecretBox;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;
    use std::sync::Mutex;

    struct FakeSecretBox;
    impl SecretBox for FakeSecretBox {
        fn available(&self) -> bool { true }
        fn seal(&self, text: &str) -> Result<String, String> {
            let hex: String = text.bytes().map(|b| format!("{:02x}", b ^ 0x5a)).collect();
            Ok(format!("sealed:{hex}"))
        }
        fn open(&self, sealed: &str) -> Result<String, String> {
            let hex = sealed.strip_prefix("sealed:").ok_or("bad")?;
            let mut out = Vec::new();
            for i in (0..hex.len()).step_by(2) {
                out.push(u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "hex")? ^ 0x5a);
            }
            String::from_utf8(out).map_err(|_| "utf8".into())
        }
    }

    struct FakeTelegramHttp {
        token: String,
        webhook: Option<String>,
        updates: Mutex<VecDeque<Value>>,
        sent: Mutex<Vec<Value>>,
        next_msg_id: AtomicU64,
        next_update_id: std::sync::atomic::AtomicI64,
    }

    impl FakeTelegramHttp {
        fn new(webhook: Option<&str>) -> Arc<Self> {
            Arc::new(Self {
                token: "123456789:AAHfakefakefakefakefakefakefakefake1".into(),
                webhook: webhook.map(str::to_owned),
                updates: Mutex::new(VecDeque::new()),
                sent: Mutex::new(Vec::new()),
                next_msg_id: AtomicU64::new(500),
                next_update_id: std::sync::atomic::AtomicI64::new(1),
            })
        }

        fn push_message(&self, from_id: i64, chat_id: i64, text: &str) {
            let mut q = self.updates.lock().unwrap();
            let uid = self.next_update_id.fetch_add(1, Ordering::SeqCst);
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            q.push_back(json!({
                "update_id": uid,
                "message": {
                    "message_id": uid * 10,
                    "from": { "id": from_id, "is_bot": false, "first_name": "Colin", "username": "colin" },
                    "chat": { "id": chat_id, "type": "private" },
                    "date": now,
                    "text": text,
                }
            }));
        }
    }

    impl HttpClient for FakeTelegramHttp {
        fn send(&self, req: HttpRequest) -> Result<HttpResponse, String> {
            let expected_prefix = format!("http://127.0.0.1:1/bot{}/", self.token);
            let Some(method) = req.url.strip_prefix(&expected_prefix) else {
                return Ok(HttpResponse {
                    status: 401,
                    headers: vec![],
                    body: json!({"ok": false, "error_code": 401, "description": "Unauthorized"}).to_string().into_bytes(),
                });
            };
            let body: Value = req.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(json!({}));
            let resp_val = match method {
                "getMe" => json!({"ok": true, "result": {"id": 123456789, "username": "locust_test_bot", "first_name": "Locust"}}),
                "getWebhookInfo" => json!({"ok": true, "result": {"url": self.webhook.as_deref().unwrap_or("")}}),
                "getUpdates" => {
                    let mut q = self.updates.lock().unwrap();
                    let batch: Vec<Value> = q.drain(..).collect();
                    if batch.is_empty() {
                        drop(q);
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    json!({"ok": true, "result": batch})
                }
                "sendMessage" => {
                    self.sent.lock().unwrap().push(body);
                    let mid = self.next_msg_id.fetch_add(1, Ordering::SeqCst);
                    json!({"ok": true, "result": {"message_id": mid}})
                }
                "setMyCommands" | "sendChatAction" | "editMessageText" | "answerCallbackQuery" => json!({"ok": true, "result": true}),
                _ => json!({"ok": false, "error_code": 404, "description": "Not Found"}),
            };
            Ok(HttpResponse { status: 200, headers: vec![], body: resp_val.to_string().into_bytes() })
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let p = std::env::temp_dir().join(format!("locust-tg-{label}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::create_dir_all(&p);
        p
    }

    #[test]
    fn refuses_bad_tokens_and_bots_with_an_existing_webhook() {
        let dir = temp_dir("webhook");
        let http = FakeTelegramHttp::new(Some("https://other.example/hook"));
        let link = create_telegram_link(
            TelegramOptions { http: http.clone(), api: Some(Arc::new(|| "http://127.0.0.1:1".into())), poll_seconds: Some(1) },
            ChatLinkOptions {
                directory: dir.clone(),
                secrets: Arc::new(FakeSecretBox),
                refusal: Arc::new(|| None),
                computer: Arc::new(|| "DESK-PC".into()),
                team: Arc::new(|| vec![]),
                start: Arc::new(|_, _, _| ChatStart::Err { message: "nope".into() }),
                read: Arc::new(|_| None),
                live: Arc::new(|_| false),
                carried: Arc::new(|_| false),
                waiting: Arc::new(|| vec![]),
                decide: Arc::new(|_| false),
                changed: None,
                note: None,
                now: None,
                typing_ms: Some(100),
            },
        );
        let bad_shape = link.set_token(TokenInput::Single("not-a-token".into()));
        assert!(bad_shape.message.unwrap().contains("@BotFather"));
        let has_hook = link.set_token(TokenInput::Single(http.token.clone()));
        assert!(has_hook.message.unwrap().contains("another program already"));
        link.dispose();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pairs_routes_command_to_ada_and_sends_answer_back() {
        let dir = temp_dir("e2e");
        let http = FakeTelegramHttp::new(None);
        let missions: Arc<Mutex<std::collections::HashMap<String, ChatMission>>> = Arc::new(Mutex::new(Default::default()));
        let started = Arc::new(AtomicBool::new(false));
        let started_cb = started.clone();
        let link = create_telegram_link(
            TelegramOptions { http: http.clone(), api: Some(Arc::new(|| "http://127.0.0.1:1".into())), poll_seconds: Some(1) },
            ChatLinkOptions {
                directory: dir.clone(),
                secrets: Arc::new(FakeSecretBox),
                refusal: Arc::new(|| None),
                computer: Arc::new(|| "DESK-PC".into()),
                team: Arc::new(|| vec![ChatTeammate { teammate_id: "mate_ada".into(), name: "Ada".into(), role: "Research".into() }]),
                start: Arc::new(move |_, _, _| {
                    started_cb.store(true, Ordering::SeqCst);
                    ChatStart::Ok { mission_id: "m_1".into() }
                }),
                read: {
                    let ms = missions.clone();
                    Arc::new(move |id| ms.lock().unwrap().get(id).cloned())
                },
                live: Arc::new(|_| false),
                carried: Arc::new(|_| false),
                waiting: Arc::new(|| vec![]),
                decide: Arc::new(|_| false),
                changed: None,
                note: None,
                now: None,
                typing_ms: Some(100),
            },
        );
        let s = link.set_token(TokenInput::Single(http.token.clone()));
        let code = s.link.unwrap().url.split("start=").nth(1).unwrap().to_owned();
        http.push_message(77, 77, &format!("/start {code}"));
        for _ in 0..50 {
            if !http.sent.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(http.sent.lock().unwrap()[0]["text"].as_str().unwrap().contains("Paired with Locust"));

        for _ in 0..50 {
            if link.settings().chat.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        http.push_message(77, 77, "/ada check tests");
        for _ in 0..100 {
            if started.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(started.load(Ordering::SeqCst), "turn was not started");
        // `started` is set inside the start itself; this turn ends once that start is recorded (chat_link_tests.rs has
        // the end that comes sooner).
        for _ in 0..100 {
            if !link.is_opening() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!link.is_opening(), "the start was not recorded");
        missions.lock().unwrap().insert("m_1".into(), ChatMission {
            mission_id: "m_1".into(),
            phase: "completed".into(),
            events: vec![json!({"type": "message.delta", "payload": {"itemId": "x", "operation": "append", "text": "All green.", "final": true}})],
            started_by_kind: None,
            continues_from_mission_id: None,
            host_failure_message: None,
        });
        link.on_run_ended("m_1");
        let sent = http.sent.lock().unwrap();
        assert!(sent.iter().any(|m| m["text"].as_str().unwrap_or("").contains("All green.")));
        link.dispose();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn telegram_for_shape_case() -> Arc<TelegramApp> {
        TelegramApp::new(TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: None })
    }

    // apps/desktop/src/shared/an-answer-reads-right-in-telegram.test.ts:115
    // case: 123456789:AAHfakefakefakefakefakefakefakefake1
    #[test]
    fn telegram_bot_shape_keeps_the_full_value() {
        assert_eq!(telegram_for_shape_case().keeps("123456789:AAHfakefakefakefakefakefakefakefake1"), true, "telegram bot shape keeps the full value");
    }

    // apps/desktop/src/shared/an-answer-reads-right-in-telegram.test.ts:116
    // case: 123456789:short
    #[test]
    fn telegram_bot_shape_refuses_a_short_secret() {
        assert_eq!(telegram_for_shape_case().keeps("123456789:short"), false, "telegram bot shape refuses a short secret");
    }

    // apps/desktop/src/shared/an-answer-reads-right-in-telegram.test.ts:117
    // case:  123456789:AAHfakefakefakefakefakefakefakefake1
    #[test]
    fn telegram_bot_shape_refuses_leading_space() {
        assert_eq!(telegram_for_shape_case().keeps(" 123456789:AAHfakefakefakefakefakefakefakefake1"), false, "telegram bot shape refuses leading space");
    }

    // apps/desktop/src/shared/an-answer-reads-right-in-telegram.test.ts:118
    // case: [key-shaped text]
    #[test]
    fn sk_ant_123456789012345678901234567890_is_not_a_telegram_bot() {
        assert_eq!(telegram_for_shape_case().keeps(&format!("sk-ant-{}", "1234567890".repeat(3))), false, "telegram bot shape refuses another service key");
    }

    #[test]
    fn telegram_backoff_wait_does_not_poll_and_stops_immediately() {
        use std::sync::mpsc;

        struct NoopEvents;
        impl ChatEvents for NoopEvents {
            fn connected(&self) {}
            fn trouble(&self, _: &str, _: bool) {}
            fn problem(&self, _: &str) {}
            fn note(&self, _: &str) {}
            fn message(&self, _: ChatIncoming) {}
            fn press(&self, _: ChatPress) {}
            fn offset(&self) -> Option<i64> { None }
            fn set_offset(&self, _: i64) {}
        }

        let transport = Arc::new(TelegramTransport {
            token: "123:abc".into(),
            options: TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: None },
            events: Arc::new(NoopEvents),
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        });

        let (done_tx, done_rx) = mpsc::channel();
        let t_bg = transport.clone();
        let h = std::thread::spawn(move || {
            t_bg.back_off(30_000, false);
            let stopped = t_bg.next_poll().is_none();
            let _ = done_tx.send(stopped);
        });
        assert!(done_rx.recv_timeout(Duration::from_millis(350)).is_err(), "backoff wait must not finish early");
        let wakes = transport.wait_wakes.load(Ordering::Relaxed);
        assert!(wakes >= 1, "telegram backoff wait must have begun before checking wake-ups");
        assert!(wakes <= 2, "telegram backoff wait woke {wakes} times in 350 ms instead of sleeping");

        transport.stop();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(2)),
            Ok(true),
            "stop() must end a 30 s Telegram backoff wait immediately"
        );
        h.join().unwrap();
    }
    #[test]
    fn wake_replaces_a_long_poll_at_the_same_offset_and_keeps_a_refused_link_stopped() {
        struct Events {
            offset: Mutex<i64>,
            messages: std::sync::mpsc::Sender<String>,
            problems: std::sync::mpsc::Sender<bool>,
        }

        impl ChatEvents for Events {
            fn message(&self, message: ChatIncoming) { self.messages.send(message.text.unwrap()).unwrap(); }
            fn press(&self, _: ChatPress) {}
            fn connected(&self) {}
            fn trouble(&self, _: &str, stop: bool) { self.problems.send(stop).unwrap(); }
            fn problem(&self, _: &str) {}
            fn note(&self, _: &str) {}
            fn offset(&self) -> Option<i64> { Some(*crate::invariants::lock(&self.offset)) }
            fn set_offset(&self, offset: i64) { *crate::invariants::lock(&self.offset) = offset; }
        }

        let (messages, received) = std::sync::mpsc::channel();
        let (problems, reported) = std::sync::mpsc::channel();
        let events = Arc::new(Events { offset: Mutex::new(42), messages, problems });
        let transport = Arc::new(TelegramTransport {
            token: "fixture".into(),
            options: TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: Some(25) },
            events,
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        });
        let (requests, asked) = std::sync::mpsc::channel();
        let worker = {
            let transport = transport.clone();
            std::thread::spawn(move || {
                transport.poll_loop(|request, poll| {
                    let body: Value = serde_json::from_slice(&request.body.unwrap()).unwrap();
                    requests.send((body, poll.clone())).unwrap();
                    poll.wait(true).unwrap_or_else(|| Err("interrupted".into()))
                });
            })
        };
        let next = || asked.recv_timeout(Duration::from_secs(3)).unwrap();
        let ok = |result| Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: json!({"ok":true,"result":result}).to_string().into_bytes(),
        });
        let (initial, poll) = next();
        assert_eq!(initial["offset"], 42);
        poll.finish(ok(json!([])));
        let (long, _) = next();
        assert_eq!(long["timeout"], 25);
        transport.after_sleep(Instant::now(), crate::chat_sleep::test_gap());
        let (replacement, poll) = next();
        assert_eq!(replacement["offset"], 42);
        assert_eq!(replacement["timeout"], 0);
        assert!(reported.try_recv().is_err());

        poll.finish(ok(json!([{"update_id":42, "message":{
            "message_id":7,"from":{"id":1},"chat":{"id":1,"type":"private"},"date":1,"text":"while asleep"
        }}])));
        assert_eq!(received.recv_timeout(Duration::from_secs(2)).unwrap(), "while asleep");
        let (following, poll) = next();
        assert_eq!(following["offset"], 43);
        poll.finish(Ok(HttpResponse { status: 401, headers: vec![], body: vec![] }));
        worker.join().unwrap();
        assert!(reported.recv_timeout(Duration::from_secs(2)).unwrap());
        transport.after_sleep(Instant::now(), crate::chat_sleep::test_gap());
        assert!(transport.next_poll().is_none());
        assert!(received.try_recv().is_err());
    }

    /// Nothing after an update whose place could not be saved is handed over either: the service is asked for them again.
    #[test]
    fn a_place_that_cannot_be_saved_stops_the_batch() {
        struct Events {
            transport: Mutex<Option<Arc<TelegramTransport>>>,
            heard: Mutex<Vec<String>>,
        }
        impl ChatEvents for Events {
            fn message(&self, _: ChatIncoming) {}
            fn press(&self, _: ChatPress) {}
            fn message_at(&self, message: ChatIncoming, _: i64) -> bool {
                crate::invariants::lock(&self.heard).push(message.text.unwrap());
                false
            }
            fn connected(&self) {}
            fn trouble(&self, message: &str, stop: bool) {
                assert!(message.contains("new Telegram messages wait") && !stop, "{message}");
                crate::invariants::lock(&self.transport).take().unwrap().stop();
            }
            fn problem(&self, _: &str) {}
            fn note(&self, _: &str) {}
            fn offset(&self) -> Option<i64> { Some(42) }
            fn set_offset(&self, offset: i64) { panic!("moved past what waits, to {offset}"); }
        }
        let events = Arc::new(Events { transport: Mutex::new(None), heard: Mutex::new(Vec::new()) });
        let transport = Arc::new(TelegramTransport {
            token: "fixture".into(),
            options: TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: Some(25) },
            events: events.clone(),
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        });
        *crate::invariants::lock(&events.transport) = Some(transport.clone());
        let one = |id: i64, text: &str| json!({"update_id": id, "message": {
            "message_id": id, "from": {"id": 1}, "chat": {"id": 1, "type": "private"}, "date": 1, "text": text
        }});
        let batch = json!([one(42, "first"), one(43, "second")]);
        transport.poll_loop(|_, _| Ok(HttpResponse {
            status: 200, headers: vec![], body: json!({"ok": true, "result": batch}).to_string().into_bytes(),
        }));
        assert_eq!(*crate::invariants::lock(&events.heard), ["first"]);
    }

    /// Each update's place is saved as it is handed over: one Locust closed before reading is read again next time.
    #[test]
    fn closing_halfway_through_a_batch_leaves_the_rest_to_be_read_again() {
        struct Events {
            transport: Mutex<Option<Arc<TelegramTransport>>>,
            offset: Mutex<i64>,
            heard: Mutex<Vec<(String, i64)>>,
        }
        impl ChatEvents for Events {
            fn message(&self, message: ChatIncoming) {
                let at = *crate::invariants::lock(&self.offset);
                crate::invariants::lock(&self.heard).push((message.text.unwrap(), at));
                if at == 44 {
                    crate::invariants::lock(&self.transport).take().unwrap().stop();
                }
            }
            fn press(&self, _: ChatPress) {}
            fn connected(&self) {}
            fn trouble(&self, _: &str, _: bool) {}
            fn problem(&self, _: &str) {}
            fn note(&self, _: &str) {}
            fn offset(&self) -> Option<i64> { Some(*crate::invariants::lock(&self.offset)) }
            fn set_offset(&self, offset: i64) { *crate::invariants::lock(&self.offset) = offset; }
        }
        let events = Arc::new(Events { transport: Mutex::new(None), offset: Mutex::new(42), heard: Mutex::new(Vec::new()) });
        let transport = Arc::new(TelegramTransport {
            token: "fixture".into(),
            options: TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: Some(25) },
            events: events.clone(),
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        });
        *crate::invariants::lock(&events.transport) = Some(transport.clone());
        let one = |id: i64, text: &str| json!({"update_id": id, "message": {
            "message_id": id, "from": {"id": 1}, "chat": {"id": 1, "type": "private"}, "date": 1, "text": text
        }});
        // Out of order and one of them twice, as a service may send them.
        let batch = json!([one(43, "second"), one(42, "first"), one(43, "second"), one(44, "third")]);
        transport.poll_loop(|_, _| Ok(HttpResponse {
            status: 200, headers: vec![], body: json!({"ok": true, "result": batch}).to_string().into_bytes(),
        }));
        assert_eq!(*crate::invariants::lock(&events.heard), [("first".to_owned(), 43), ("second".to_owned(), 44)]);
        assert_eq!(events.offset(), Some(44), "the third is read again when Locust opens");
    }

    // Observe the actual transport's handover boundary, including its saved
    // offset and terminal refusal. The transport runs its real poll_loop with
    // a synchronous fake response; no network or provider account.
    struct PollWitness {
        offset: std::sync::atomic::AtomicI64,
        heard: Mutex<Vec<String>>,
        problems: Mutex<Vec<(String, bool)>>,
        polls: AtomicU64,
        offset_writes: Mutex<Vec<i64>>,
        requested_offsets: Mutex<Vec<Value>>,
        interrupted_on_refusal: AtomicBool,
    }
    impl PollWitness {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                offset: std::sync::atomic::AtomicI64::new(42),
                heard: Mutex::new(Vec::new()),
                problems: Mutex::new(Vec::new()),
                polls: AtomicU64::new(0),
                offset_writes: Mutex::new(Vec::new()),
                requested_offsets: Mutex::new(Vec::new()),
                interrupted_on_refusal: AtomicBool::new(false),
            })
        }
    }
    impl ChatEvents for PollWitness {
        fn message(&self, message: ChatIncoming) {
            self.heard.lock().unwrap().push(message.text.unwrap());
        }
        fn press(&self, _: ChatPress) {}
        fn connected(&self) {}
        fn trouble(&self, words: &str, stopped: bool) {
            self.problems.lock().unwrap().push((words.to_owned(), stopped));
        }
        fn problem(&self, _: &str) {}
        fn note(&self, _: &str) {}
        fn offset(&self) -> Option<i64> { Some(self.offset.load(Ordering::SeqCst)) }
        fn set_offset(&self, at: i64) {
            self.offset_writes.lock().unwrap().push(at);
            self.offset.store(at, Ordering::SeqCst);
        }
    }
    fn witness_transport(events: Arc<PollWitness>) -> TelegramTransport {
        TelegramTransport {
            token: "fixture".into(),
            options: TelegramOptions { http: FakeTelegramHttp::new(None), api: None, poll_seconds: Some(25) },
            events,
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_state: Mutex::new(PollState::default()),
            stop_wake: Condvar::new(),
            sleep: Mutex::new(SleepCheck::start()),
            wait_wakes: std::sync::atomic::AtomicUsize::new(0),
        }
    }
    fn fixture_update(id: i64, text: &str) -> Value {
        json!({"update_id":id,"message":{"message_id":id,"from":{"id":1},
            "chat":{"id":1,"type":"private"},"date":1,"text":text}})
    }
    fn update_reply(updates: Value) -> HttpResponse {
        HttpResponse { status:200, headers:vec![], body:json!({"ok":true,"result":updates}).to_string().into_bytes() }
    }

    // M22: deliver a definite provider refusal while the original poll is being
    // interrupted by the real sleep handler. A mutant may try just one extra
    // poll, which the fake explicitly closes; neither path can hang.
    #[test]
    fn a_definite_token_refusal_received_while_interrupting_stops_the_link() {
        for code in [401,404] {
            let events = PollWitness::new();
            let transport = witness_transport(events.clone());
            transport.poll_loop(|_, poll| {
                let n = events.polls.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    // The previous wake grace has already elapsed by the time
                    // this held HTTP response is delivered; no timed sleep.
                    transport.after_sleep(Instant::now() - TELEGRAM_GRACE, crate::chat_sleep::test_gap());
                    events.interrupted_on_refusal.store(crate::invariants::lock(&poll.result).interrupted, Ordering::SeqCst);
                    Ok(HttpResponse { status:code, headers:vec![], body:vec![] })
                } else {
                    transport.stop();
                    Err("end of fixture".into())
                }
            });
            assert!(events.interrupted_on_refusal.load(Ordering::SeqCst));
            assert_eq!(events.problems.lock().unwrap().as_slice(), &[(
                "Telegram no longer takes this bot’s token. Paste a new one from @BotFather.".to_owned(), true)],
                "a certain refusal still reaches the person when the poll was interrupted");
            assert_eq!(events.polls.load(Ordering::SeqCst),1);
            assert!(transport.next_poll().is_none());
        }
    }

    // M23: the provider repeats an update older than the offset this transport
    // actually asked for, alongside a new update. Only the new one may be
    // handed to the application. The application's in-memory duplicate list
    // is not a durable offset and is intentionally not substituted here.
    #[test]
    fn a_batch_returned_after_reopening_cannot_hand_over_an_update_before_its_saved_offset() {
        let events = PollWitness::new();
        let transport = witness_transport(events.clone());
        transport.poll_loop(|req, _| {
            let body: Value = serde_json::from_slice(&req.body.unwrap()).unwrap();
            if events.polls.fetch_add(1, Ordering::SeqCst)==0 {
                events.requested_offsets.lock().unwrap().push(body["offset"].clone());
                Ok(update_reply(json!([fixture_update(41,"already read"),fixture_update(42,"new message")])))
            } else {
                transport.stop();
                Err("end of fixture".into())
            }
        });
        assert_eq!(events.requested_offsets.lock().unwrap().as_slice(), &[json!(42)]);
        assert_eq!(events.heard.lock().unwrap().as_slice(), &["new message".to_owned()],
            "an update older than the saved place is never handed over again");
        assert_eq!(events.offset(),Some(43));
    }

    // M24 conditional: only use this test if its exact original mutant survives.
    // The real adapter persists the offset during handover. Do not manufacture
    // a second advancing transport: only one current Telegram transport writes
    // the offset. This witness instead measures the reachable redundant save.
    // chat_link.rs:664-675 calls persist_snapshot even if the value was equal.
    #[test]
    fn a_receive_offset_already_saved_during_handover_is_not_written_twice() {
        let events = PollWitness::new();
        let transport = witness_transport(events.clone());
        transport.poll_loop(|req, _| {
            let body: Value = serde_json::from_slice(&req.body.unwrap()).unwrap();
            if events.polls.fetch_add(1, Ordering::SeqCst)==0 {
                events.requested_offsets.lock().unwrap().push(body["offset"].clone());
                Ok(update_reply(json!([fixture_update(42,"one message")])))
            } else {
                transport.stop();
                Err("end of fixture".into())
            }
        });
        assert_eq!(events.heard.lock().unwrap().as_slice(), &["one message".to_owned()]);
        assert_eq!(events.offset(),Some(43));
        assert_eq!(events.offset_writes.lock().unwrap().as_slice(), &[43], "the already recorded receive offset requires no second save");
    }

    // M25 conditional: the real scheduler's service backoff must survive a
    // sleep. Hold a future service deadline and an elapsed wake grace. The
    // next_poll's own wait_wakes counter is the positive receipt of its decision;
    // the same mutex rules out observing it halfway through that decision.
    #[test]
    fn waking_does_not_start_another_poll_before_the_services_own_backoff() {
        let events = PollWitness::new();
        let transport = Arc::new(witness_transport(events.clone()));
        transport.back_off(60_000,true);
        transport.after_sleep(Instant::now() - TELEGRAM_GRACE, crate::chat_sleep::test_gap());
        let worker = {
            let transport = transport.clone();
            std::thread::spawn(move || transport.poll_loop(|_, _| {
                events.polls.fetch_add(1, Ordering::SeqCst);
                transport.stop();
                Err("end of fixture".into())
            }))
        };
        let until = Instant::now()+Duration::from_secs(5);
        while transport.wait_wakes.load(Ordering::Relaxed)==0 && Instant::now()<until {
            std::thread::yield_now();
        }
        let (looked, held, active) = {
            let state=crate::invariants::lock(&transport.poll_state);
            (transport.wait_wakes.load(Ordering::Relaxed)>0,
                state.retry.as_ref().is_some_and(|r|r.service_wait),
                state.active.is_some())
        };
        transport.stop();
        worker.join().unwrap();
        assert!(looked,"the real poll worker reached its scheduler");
        assert!(held && !active,"the service-requested backoff, not the wake grace, decides the next poll");
    }
}

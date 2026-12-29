//! Settings › General › "Chat apps" (Electron `ChatAppsSettings.tsx`, `ChatAppRow.tsx`, `TelegramSettings.tsx`,
//! 0.831-0.832): Discord, Slack, and Telegram rows, each walking from token setup to pairing and alerts.

use super::*;
use locust_core::chat_apps::{ChatAppId, ChatAppSettings, SlackTokens, spaced_code};
use locust_core::chat_discord_fmt::DISCORD_DEVELOPER_PORTAL;
use locust_core::chat_host::{self, ChatChange};
use locust_core::chat_link::TokenInput;
use locust_core::chat_slack_fmt::slack_manifest_link;

/// TelegramSettings.tsx: the code a phone's camera reads to open the bot and pair, before a chat is paired and after.
const TELEGRAM_QR_PAIR: &str = "A code for your phone\u{2019}s camera. It opens your bot in Telegram to pair your chat.";
// shell.css:25733 (58ch). Chromium’s 12px Figtree line resolves this to 446.125 CSS px.
const CHAT_NOTE_CAP: f32 = 446.125;

// ChatAppRow.tsx:17,25: a failed call leaves the previous settings in place.
const READ_FAILED: &str = "This setting could not be read. It is unchanged.";
/// A lost answer may still have changed it, so nothing is claimed (Electron says "It is unchanged").
const CHANGE_FAILED: &str = "This setting may not have been changed. Check what it says now.";
const APPS: [ChatAppId; 3] = [ChatAppId::Discord, ChatAppId::Slack, ChatAppId::Telegram];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    Connect,
    Pair,
    Remove,
    Alerts(bool),
}

#[cfg(test)]
type FakeChange = fn(Change, ChatAppId) -> Option<ChatAppSettings>;

const TELEGRAM_QR_PAIR_AGAIN: &str = "A code for your phone\u{2019}s camera. It pairs another Telegram chat in place of this one.";

#[derive(Default)]
pub(super) struct ChatAppsState {
    pub discord: ChatAppSettings,
    pub slack: ChatAppSettings,
    pub telegram: ChatAppSettings,
    pub discord_open: bool,
    pub slack_open: bool,
    pub telegram_open: bool,
    pub discord_token: TextEdit,
    pub slack_bot_token: TextEdit,
    pub slack_app_token: TextEdit,
    pub telegram_token: TextEdit,
    copied: HashMap<ChatAppId, std::time::Instant>,
    press_generation: u64,
    /// The chat host's change count this section last read at.
    seen_changes: u64,
    read_revision: u64,
    read_again: bool,
    reading: Option<ChatReading>,
    /// Apps this mount already asked a first pairing link for (ChatAppRow.tsx:33-37 `asked`).
    asked_link: std::collections::HashSet<ChatAppId>,
    /// When a code that had run out was last asked for again, in milliseconds.
    asked_again: HashMap<ChatAppId, i64>,
    /// Set up, and its token refused: its row takes a new one.
    mending: std::collections::HashSet<ChatAppId>,
    #[cfg(test)]
    opened_for_test: Vec<String>,
    pub busy: bool,
    // TelegramSettings.tsx:20 and useChatApp: each row owns its in-flight change.
    changing: HashMap<ChatAppId, (u64, Latest<Option<ChatAppSettings>>)>,
    #[cfg(test)]
    work_for_test: Option<(ChatAppId, std::sync::Arc<dyn Fn(Change) -> Option<ChatAppSettings> + Send + Sync>)>,
    pub managed: bool,
    failures: HashMap<ChatAppId, &'static str>,
    #[cfg(test)]
    read_for_test: Option<std::sync::Arc<dyn Fn(ChatAppId) -> Option<ChatAppSettings> + Send + Sync>>,
    #[cfg(test)]
    change_for_test: Option<FakeChange>,
    // Tests can exercise dispatch without creating, reading or printing any credential.
    #[cfg(test)]
    has_input_for_test: bool,
    #[cfg(test)]
    remove_for_test: Option<fn(ChatAppId) -> ChatAppSettings>,
}

impl ChatAppsState {
    pub fn settings_for(&self, app: ChatAppId) -> &ChatAppSettings {
        match app {
            ChatAppId::Discord => &self.discord,
            ChatAppId::Slack => &self.slack,
            ChatAppId::Telegram => &self.telegram,
        }
    }

    pub fn set_settings(&mut self, app: ChatAppId, next: ChatAppSettings) {
        self.read_revision=self.read_revision.wrapping_add(1);
        let old = self.settings_for(app);
        let another_bot = old.bot.is_some() && old.bot != next.bot;
        if target_of(old) != target_of(&next) || old.link != next.link || old.code != next.code {
            self.copied.remove(&app);
        }
        if another_bot {
            // What was typed was for the bot that stood here.
            match app {
                ChatAppId::Discord => self.discord_open = false,
                ChatAppId::Slack => self.slack_open = false,
                ChatAppId::Telegram => self.telegram_open = false,
            }
            self.forget_typed(app);
        }
        // A token that was turned down too says something else: the box stays until one is taken.
        if token_refused(&next) { self.mending.insert(app); } else if another_bot || next.message.is_none() { self.mending.remove(&app); }
        match app {
            ChatAppId::Discord => self.discord = next,
            ChatAppId::Slack => self.slack = next,
            ChatAppId::Telegram => self.telegram = next,
        }
    }

    fn forget_typed(&mut self, app: ChatAppId) {
        match app {
            ChatAppId::Discord => self.discord_token = TextEdit::default(),
            ChatAppId::Slack => { self.slack_bot_token = TextEdit::default(); self.slack_app_token = TextEdit::default(); }
            ChatAppId::Telegram => self.telegram_token = TextEdit::default(),
        }
    }

    // Unmount also invalidates closures left in the old frame.
    pub(super) fn clear_copied(&mut self) {
        self.press_generation = self.press_generation.wrapping_add(1);
        self.copied.clear();
        self.asked_link.clear();
        self.asked_again.clear();
    }

    pub fn is_open(&self, app: ChatAppId) -> bool {
        match app {
            ChatAppId::Discord => self.discord_open,
            ChatAppId::Slack => self.slack_open,
            ChatAppId::Telegram => self.telegram_open,
        }
    }

    pub fn toggle_open(&mut self, app: ChatAppId) {
        match app {
            ChatAppId::Discord => self.discord_open = !self.discord_open,
            ChatAppId::Slack => self.slack_open = !self.slack_open,
            ChatAppId::Telegram => self.telegram_open = !self.telegram_open,
        }
    }
}

type ChatReadAnswer=Vec<(ChatAppId,Result<ChatAppSettings,&'static str>)>;
struct ChatReading {
    generation:u64,
    revision:u64,
    profile:Option<std::path::PathBuf>,
    job:Latest<ChatReadAnswer>,
}

/// ChatAppRow.tsx:11–29 requests the host without making the UI wait.
/// This is one read owner for all three apps; an additional refresh is
/// coalesced until it finishes. The old row remains drawn meanwhile.
pub(super) fn reload(s:&mut State){
    s.chat_apps.managed=chat_host::managed_refusal().is_some();
    if s.chat_apps.reading.is_some(){s.chat_apps.read_again=true;return;}
    let job=s.settings_panel.agents_job.sibling();
    #[cfg(test)]
    let fake=s.chat_apps.read_for_test.clone();
    job.request((),move|()|APPS.into_iter().map(|app|{
        #[cfg(test)]
        let answer=fake.as_ref().map_or_else(||Some(chat_host::settings(app)),|read|read(app)).ok_or(READ_FAILED);
        #[cfg(not(test))]
        let answer=chat_host::request(app,ChatChange::Read).map_err(|why|if why==chat_host::UNSUPPORTED{chat_host::UNSUPPORTED}else{READ_FAILED});
        (app,answer)
    }).collect());
    s.chat_apps.reading=Some(ChatReading{generation:s.chat_apps.press_generation,revision:s.chat_apps.read_revision,
        profile:s.data.as_ref().map(|store|store.root().to_path_buf()),job});
}

fn finish_read(s:&mut State)->bool{
    let Some(reading)=s.chat_apps.reading.as_ref() else{return false};
    if reading.job.is_pending(){return false;}
    let reading=s.chat_apps.reading.take().unwrap();
    let again=std::mem::take(&mut s.chat_apps.read_again);
    let same=reading.generation==s.chat_apps.press_generation && reading.profile.as_deref()==s.data.as_ref().map(|store|store.root());
    let current=same && reading.revision==s.chat_apps.read_revision && !again;
    if current{
        let answers=reading.job.take().unwrap_or_else(||APPS.into_iter().map(|app|(app,Err(READ_FAILED))).collect());
        for (app,answer) in answers{
            match answer{
                Ok(settings)=>{
                    if s.chat_apps.failures.get(&app)==Some(&READ_FAILED)||s.chat_apps.failures.get(&app)==Some(&chat_host::UNSUPPORTED){s.chat_apps.failures.remove(&app);}
                    s.chat_apps.set_settings(app,settings);
                }
                // What was said about a change that got no answer is not replaced by the read after it.
                Err(why)=>if why!=READ_FAILED||s.chat_apps.failures.get(&app)!=Some(&CHANGE_FAILED){s.chat_apps.failures.insert(app,why);},
            }
        }
    }
    if !current && crate::settings_panel::app_section_mounted(s){reload(s);}
    true
}

#[cfg(test)]
fn finish_read_test(s:&mut State){
    let end=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while s.chat_apps.reading.is_some(){
        finish_read(s);
        assert!(std::time::Instant::now()<end,"chat read did not finish");
        std::thread::yield_now();
    }
}

fn busy_for(s: &State, app: ChatAppId) -> bool {
    s.chat_apps.busy || s.chat_apps.changing.contains_key(&app)
}

fn editable(s: &State, app: ChatAppId) -> bool {
    !busy_for(s, app) && !s.chat_apps.managed
        && s.chat_apps.failures.get(&app) != Some(&chat_host::UNSUPPORTED)
}

fn has_input(s: &State, app: ChatAppId) -> bool {
    #[cfg(test)]
    if s.chat_apps.has_input_for_test {
        return true;
    }
    let entered = |field: &TextEdit| !field.text.trim().is_empty();
    match app {
        ChatAppId::Discord => entered(&s.chat_apps.discord_token),
        ChatAppId::Slack => entered(&s.chat_apps.slack_bot_token) && entered(&s.chat_apps.slack_app_token),
        ChatAppId::Telegram => entered(&s.chat_apps.telegram_token),
    }
}

/// Call the host only after the current control context was checked, and never on the window's own thread: it asks
/// the app's servers. Leave the displayed app alone on failure.
fn change_settings(s: &mut State, app: ChatAppId, change: Change) {
    if !editable(s, app) {
        return;
    }
    s.chat_apps.read_revision=s.chat_apps.read_revision.wrapping_add(1);
    s.chat_apps.failures.remove(&app);
    #[cfg(not(test))]
    {
        let current = s.chat_apps.settings_for(app).clone();
        let input = if change == Change::Connect { Some(take_input(s, app)) } else { None };
        start_change(s, app, move || run_change(app, change, current, input));
    }
    #[cfg(test)]
    change_settings_test(s, app, change);
}

/// A test's own answer: held on a worker as the real one is, or at once.
#[cfg(test)]
fn change_settings_test(s: &mut State, app: ChatAppId, change: Change) {
    if let Some((held, work)) = s.chat_apps.work_for_test.clone()
        && held == app
    {
        start_change(s, app, move || work(change));
        return;
    }
    let answer = if let Some(fake) = s.chat_apps.change_for_test {
        fake(change, app)
    } else if change == Change::Remove {
        s.chat_apps.remove_for_test.map(|remove| remove(app)).or_else(|| execute_change(s, app, change))
    } else {
        execute_change(s, app, change)
    };
    if let Some(next) = answer {
        s.chat_apps.set_settings(app, next);
    } else {
        s.chat_apps.failures.insert(app, CHANGE_FAILED);
        // A pairing is asked for by the section itself too, and has its own next try (`follow`).
        if change != Change::Pair { reload(s); }
    }
}

fn start_change(s: &mut State, app: ChatAppId, work: impl FnOnce() -> Option<ChatAppSettings> + Send + 'static) {
    // This already has the live window's waker (main.rs window setup). Pending remains set until
    // poll takes the result, so two presses from the same painted frame cannot dispatch twice.
    let job = s.settings_panel.agents_job.sibling();
    job.request((), move |()| work());
    s.chat_apps.changing.insert(app, (s.chat_apps.press_generation, job));
}

#[cfg(not(test))]
fn run_change(app: ChatAppId, change: Change, drawn: ChatAppSettings, input: Option<TokenInput>) -> Option<ChatAppSettings> {
    // The native host remains the authority if policy changed after the Settings snapshot was read.
    run_change_with(app, change, drawn, input, chat_host::managed_refusal().is_none())
}

/// `run_change` once the host has answered whether a change is allowed now.
fn run_change_with(app: ChatAppId, change: Change, drawn: ChatAppSettings, input: Option<TokenInput>, allowed: bool) -> Option<ChatAppSettings> {
    if !allowed { return None; }
    // The owner may have heard a pairing or changed policy after the press, while queued.
    let current = chat_host::request(app, ChatChange::Read).ok()?;
    if target_of(&current) != target_of(&drawn)
        || matches!(change, Change::Pair) && (current.link != drawn.link || current.code != drawn.code)
        || matches!(change, Change::Alerts(_)) && current.alerts != drawn.alerts
    {
        return Some(current);
    }
    chat_host::request(app, match change {
        Change::Connect => ChatChange::Token(input?),
        Change::Pair => ChatChange::Pair,
        Change::Remove => ChatChange::Remove,
        Change::Alerts(on) => ChatChange::Alerts(on),
    }).ok()
}

fn finish_changes(s: &mut State) -> bool {
    let mut finished = false;
    for app in APPS {
        if s.chat_apps.changing.get(&app).is_none_or(|(_, job)| job.is_pending()) {
            continue;
        }
        let Some((generation, job)) = s.chat_apps.changing.remove(&app) else { continue };
        finished = true;
        let outcome = job.take();
        if generation != s.chat_apps.press_generation || s.chat_apps.managed {
            // Left and opened again meanwhile: what the row was read as may be from before this change.
            if crate::settings_panel::app_section_mounted(s) { reload(s); }
            continue;
        }
        if let Some(next) = outcome.flatten() {
            s.chat_apps.set_settings(app, next);
        } else {
            s.chat_apps.failures.insert(app, CHANGE_FAILED);
            reload(s);
        }
    }
    finished
}

/// What was typed for `app`, taken out of its fields: Electron clears the password inputs after submission even when
/// the host refuses.
fn take_input(s: &mut State, app: ChatAppId) -> TokenInput {
    let take = |value: &mut TextEdit| {
        let mut submitted = std::mem::take(value);
        std::mem::take(&mut submitted.text)
    };
    let a = &mut s.chat_apps;
    match app {
        ChatAppId::Discord => TokenInput::Single(take(&mut a.discord_token)),
        ChatAppId::Slack => TokenInput::Slack(SlackTokens {
            bot: take(&mut a.slack_bot_token),
            app: take(&mut a.slack_app_token),
        }),
        ChatAppId::Telegram => TokenInput::Single(take(&mut a.telegram_token)),
    }
}

/// A test's change that names no answer of its own: asked of the test host at once.
#[cfg(test)]
fn execute_change(s: &mut State, app: ChatAppId, change: Change) -> Option<ChatAppSettings> {
    let allowed = || chat_host::managed_refusal().is_none();
    let request = match change {
        Change::Connect => {
            let input = take_input(s, app);
            return if allowed() { chat_host::request(app, ChatChange::Token(input)).ok() } else { None };
        }
        Change::Pair if allowed() => ChatChange::Pair,
        Change::Remove if allowed() => ChatChange::Remove,
        Change::Alerts(on) if allowed() => ChatChange::Alerts(on),
        _ => return None,
    };
    chat_host::request(app, request).ok()
}

pub(super) fn chat_status(state: &ChatAppSettings) -> String {
    if state.bot.is_none() {
        return "Off".into();
    }
    match &state.chat {
        None => {
            if state.connected {
                "Not paired yet".into()
            } else {
                "Connecting\u{2026}".into()
            }
        }
        Some(chat) => {
            if state.connected {
                format!("On \u{00b7} {}", chat.name)
            } else {
                format!("On \u{00b7} {} \u{00b7} not connected now", chat.name)
            }
        }
    }
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    // ChatAppsSettings.tsx:176–190; shell.css:25722–25754. The label and note remain under a policy.
    let head = text("Chat apps").key("chat-apps-heading").role("heading").level(2)
        .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-primary"));
    let note = if s.chat_apps.managed {
        "Set by your organization"
    } else {
        "Write to your teammates from Discord, Slack or Telegram, get their answers there, and answer their approval cards, while Locust is open on this computer."
    };
    // .lc-settings__lede/.lc-settings__note: 12px/1.42, at most 58ch.
    let note = text(note).key("chat-apps-lede").font(type_::LABEL.lh(12.0 * 1.42))
        .color(l.c("text-secondary")).max_w(CHAT_NOTE_CAP).wrap();
    let line = col().key("chat-apps-heading-line").w_full().min_h(24.0).gap(1.0).child(head).child(note);
    let box_ = col().key("chat-apps-section").w_full().child(line);
    if s.chat_apps.managed {
        box_
    } else {
        box_.child(chat_rows(s, p, &l).mt(l.t.px("space-3")))
    }
}

/// ChatAppsSettings.tsx:193 and Screens.tsx:3526–3538 put this disclosure after the list, in the same box.
pub(super) fn section_with_more(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    col().w_full().child(section(s, p)).child(chat_more(s, &l))
}

fn chat_more(s: &State, l: &crate::look::controls::Look) -> El {
    const FOLD: &str = "chat-apps";
    const KEY: &str = "how-it-works-chat-apps";
    let open = s.settings_panel.folds.is_open(FOLD);
    let generation = s.chat_apps.press_generation;
    // shell.css:12440–12469,13126–13130,13155–13158,25770–25778: the summary sits flush left.
    // The more-specific line-section selector gives 2px at the top. There is no extra bottom padding.
    let ink = l.c("text-muted");
    let hover = l.c("text-secondary");
    let marker_motion = rune::Curve::tween(crate::look::motion::CHAT_APPS_MORE_DISCLOSURE_SECONDS, rune::Easing::EASE);
    let summary = row().key(KEY).role("button").label("How it works").expanded(open).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).hover_group().center_y().gap(6.0)
        .child(text("›").key("chat-apps-more-marker").font(type_::LABEL).color(ink).group_color(hover)
            .w(10.0).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
            .rotate_motion(marker_motion).a11y_hidden())
        .child(text("How it works").key("chat-apps-more-words").font(type_::LABEL).color(ink).group_color(hover))
        .on_press(move |s: &mut State| {
            let mounted = crate::pages::is(s, crate::pages::Page::Settings)
                && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::App);
            if mounted && s.chat_apps.press_generation == generation && s.settings_panel.folds.is_open(FOLD) == open {
                s.settings_panel.folds.toggle(FOLD);
            }
        });
    // The inline-flex summary sits on a normal description-size line. A zero-width space
    // provides this line's inherited strut without drawing or saying extra words.
    let summary_line = row().key("chat-apps-more-line").items_baseline()
        .child(text("\u{200b}").font(type_::BODY).w(0.0).a11y_hidden()).child(summary);
    let mut fold = col().key("chat-apps-more").items_start().w_full().mt(2.0).child(summary_line);
    if open {
        let paragraphs = crate::how_it_works::words(FOLD).iter().map(|words| {
            text(*words).font(type_::BODY).color(ink).wrap().pretty_lines().transition(rune::Transition::none())
        });
        // Electron's details content simply appears; only the marker has a transition (shell.css:12454–12469).
        fold = fold.child(col().key("how-it-works-chat-apps-text").w_full().transition(rune::Transition::none())
            .mt(l.t.px("space-3")).gap(l.t.px("space-3")).children(paragraphs));
    }
    fold
}

// ChatAppsSettings.tsx:185–189 and shell.css:24655.
fn chat_rows(s: &State, p: &Palette, l: &crate::look::controls::Look) -> El {
    col().key("chat-apps-list").role("list").label("Chat apps").w_full()
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).pt(1.0)
        .child(app_row(s, p, l, ChatAppId::Discord))
        .child(app_row(s, p, l, ChatAppId::Slack))
        .child(app_row(s, p, l, ChatAppId::Telegram))
}

fn btn(l: &crate::look::controls::Look, label: &str, disabled: bool) -> El {
    // shell.css:686–696: 12px on either side of the label, inside the 1px border.
    crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, disabled)
        .px(l.t.px("space-5") + 1.0)
}

/// Whether a set-up app stopped on something only a new token, or its app's own page, puts right.
fn token_refused(state: &ChatAppSettings) -> bool {
    state.bot.is_some() && state.message.as_deref().is_some_and(|said|
        ["takes this bot\u{2019}s token", "takes the app\u{2019}s tokens", "then paste its tokens", "Socket Mode is off", "could not be read on this computer"].iter().any(|words| said.contains(words)))
}

/// Whether the steps for a token stand in `app`'s row: it is being set up, or the one it has was refused.
fn takes_a_token(s: &State, app: ChatAppId) -> bool {
    s.chat_apps.is_open(app) && (s.chat_apps.settings_for(app).bot.is_none() || wants_a_new_token(s, app))
}

/// The token a set-up app has was refused, and no other has been taken since.
fn wants_a_new_token(s: &State, app: ChatAppId) -> bool {
    let state = s.chat_apps.settings_for(app);
    state.bot.is_some() && (token_refused(state) || s.chat_apps.mending.contains(&app))
}

// shell.css:24656–24662: 6px vertical padding, no side inset, 4px between the head and its body.
fn app_row(s: &State, p: &Palette, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    let state = s.chat_apps.settings_for(app);
    let set = state.bot.is_some();
    let open = s.chat_apps.is_open(app);
    let id = app.as_str();
    let mut head = row().key(format!("chat-app-head-{id}")).w_full().center_y().flex_wrap().gaps(l.t.px("space-3"), l.t.px("space-4"))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(app.display_name().to_owned()).key(format!("chat-app-name-{id}"))
                .font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-primary")))
            .child(text(chat_status(state)).key(format!("chat-app-state-{id}"))
                .font(l.ty.body.lh(l.ty.body.size * 1.55)).color(l.c("text-muted")).wrap()));
    if !set {
        let generation = s.chat_apps.press_generation;
        head = head.child(
            btn(l, if open { "Hide" } else { "Set up" }, false)
                .key(format!("chat-app-toggle-{id}")).expanded(open)
                .on_press(move |s: &mut State| {
                    if !s.chat_apps.managed && s.chat_apps.press_generation == generation
                        && s.chat_apps.settings_for(app).bot.is_none() && s.chat_apps.is_open(app) == open
                    {
                        s.chat_apps.toggle_open(app);
                    }
                }),
        );
    }
    let mut card = col().key(format!("chat-app-{id}")).role("listitem").w_full().gap(l.t.px("space-2"))
        .py(l.t.px("space-3")).pb(l.t.px("space-3") + 1.0).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(head);
    if let Some(msg) = &state.message {
        card = card.child(chat_note(p, msg.clone()).key(format!("chat-app-message-{id}")).role("status"));
    }
    if let Some(failure) = s.chat_apps.failures.get(&app) {
        card = card.child(chat_note(p, *failure).key(format!("chat-app-failure-{id}")).role("status"));
    }
    if wants_a_new_token(s, app) {
        // Its message says to paste a new token: the box for it is here, and the pairing stays.
        let generation = s.chat_apps.press_generation;
        card = card.child(btn(l, if open { "Hide" } else { "Paste a new token" }, false)
            .key(format!("chat-app-new-token-{id}")).self_start().expanded(open)
            .on_press(move |s: &mut State| {
                if s.chat_apps.press_generation == generation && s.chat_apps.is_open(app) == open && wants_a_new_token(s, app) {
                    s.chat_apps.toggle_open(app);
                }
            }));
        if open { card = card.child(token_steps(s, p, l, app)); }
    }
    if set || open {
        card = card.child(col().key(format!("chat-app-body-{id}")).w_full().gap(l.t.px("space-2"))
            .child(app_body(s, p, l, app, state)));
    }
    card
}

// ChatAppRow.tsx:113–117. Keep the raw code for Copy; the grouped digits are only for reading.
fn pairing_code(s: &State, l: &crate::look::controls::Look, app: ChatAppId, code: &str) -> El {
    let label = if app == ChatAppId::Slack { "The code to send the Locust app" } else { "The code to send the bot" };
    // shell.css:24670–24671: 22px tabular mono, .12em tracking, 4×10 padding and an 8px radius.
    let digits = rune::TextStyle { size: crate::look::type_::CHAT_PAIRING_CODE_PX, ..l.ty.mono }.lh(crate::look::type_::CHAT_PAIRING_CODE_PX * 1.55).tracking(crate::look::type_::CHAT_PAIRING_CODE_PX * 0.12).features("tnum");
    row().key(format!("chat-app-code-{}", app.as_str())).center_y().flex_wrap().gap(l.t.px("space-3"))
        .child(col().key(format!("chat-app-digits-{}", app.as_str())).px(11.0).py(5.0).radius(crate::look::shape::CHAT_APPS_SECTION_PAIRING_CODE_CHAT_APP_DIGITS)
            .fill(l.c("bg-field")).border(1.0, l.c("border-hairline")).label(label)
            .child(text(spaced_code(code)).key(format!("chat-app-code-text-{}", app.as_str())).font(digits).color(l.c("text-primary")).selectable(true)))
        .child(copy_button(s, l, app, false))
}

const ASK_AGAIN_MS: i64 = 30_000;
const COPIED_FOR: std::time::Duration = crate::look::motion::CHAT_PAIR_COPY_RECEIPT_HOLD;

/// While the App section is mounted, each row follows its app (ChatAppRow.tsx:11-45): it reads again when the host
/// reports a change, asks once per mount for a pairing link when a bot with no chat has none, and asks for a fresh
/// one when it runs out, no sooner than a second from now.
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let completed = finish_changes(s) | finish_read(s);
    if !crate::settings_panel::app_section_mounted(s) {
        return completed;
    }
    let (changed, wait) = follow(s, chat_host::changes(), chrono::Utc::now().timestamp_millis());
    // The engine's existing bundled reader and the local owner's changed callback
    // both wake this section on a new revision. Only the pairing expiry needs a deadline.
    if let Some(wait) = wait { tx.wake_after(wait); }
    changed || completed
}


/// `poll` at a given change count and time: whether anything was read or asked, and how long until the next
/// pairing runs out.
fn follow(s: &mut State, changes: u64, now_ms: i64) -> (bool, Option<std::time::Duration>) {
    let mut changed = false;
    if changes != s.chat_apps.seen_changes {
        s.chat_apps.seen_changes = changes;
        reload(s);
        changed = true;
    }
    // An automatic re-pair is a mutation; do not ask it from a stale row
    // while the current host reading is still under way.
    if s.chat_apps.reading.is_some(){return (changed,None);}
    let mut next: Option<std::time::Duration> = None;
    for app in APPS {
        let state = s.chat_apps.settings_for(app);
        if state.bot.is_none() || state.chat.is_some() || !editable(s, app) {
            continue;
        }
        let until = state.code.as_ref().map(|c| c.until.clone()).or_else(|| state.link.as_ref().map(|l| l.until.clone()));
        match until {
            None => {
                if s.chat_apps.asked_link.insert(app) {
                    change_settings(s, app, Change::Pair);
                    changed = true;
                }
            }
            Some(until) => {
                let ends = chrono::DateTime::parse_from_rfc3339(&until).map(|t| t.timestamp_millis()).unwrap_or(now_ms);
                let left = std::time::Duration::from_millis((ends - now_ms).max(1_000) as u64);
                if ends <= now_ms {
                    // One that could not be renewed is asked for again in half a minute, not on every poll.
                    let since = s.chat_apps.asked_again.get(&app).map_or(ASK_AGAIN_MS, |at| now_ms.saturating_sub(*at).max(0));
                    let wait = if since >= ASK_AGAIN_MS {
                        s.chat_apps.asked_again.insert(app, now_ms);
                        change_settings(s, app, Change::Pair);
                        changed = true;
                        ASK_AGAIN_MS
                    } else {
                        ASK_AGAIN_MS - since
                    };
                    let wait = std::time::Duration::from_millis(wait as u64);
                    next = Some(next.map_or(wait, |n| n.min(wait)));
                } else {
                    next = Some(next.map_or(left, |n| n.min(left)));
                }
            }
        }
    }
    (changed, next)
}

/// The 2,500 ms "Copied" label ends on its own (ChatAppRow.tsx:107-115): drop each expired deadline, say whether a
/// label changed so the window draws again, and wake for the next one still running.
pub(crate) fn poll_copy(s: &mut State, tx: &mut Tx) -> bool {
    let now = std::time::Instant::now();
    let before = s.chat_apps.copied.len();
    s.chat_apps.copied.retain(|_, until| *until > now);
    if let Some(next) = s.chat_apps.copied.values().min() {
        tx.wake_after(next.saturating_duration_since(now));
    }
    s.chat_apps.copied.len() != before
}

#[derive(Clone, PartialEq, Eq)]
enum PublicTarget {
    Invite(String),
    Bot(String),
    PairLink(locust_core::chat_apps::ChatAppLink),
    PairCode(locust_core::chat_apps::ChatAppCode),
}

impl PublicTarget {
    fn still_current(&self, s: &State, app: ChatAppId, target: &PairTarget) -> bool {
        let state = s.chat_apps.settings_for(app);
        !s.chat_apps.managed && target_of(state) == *target && match self {
            Self::Invite(url) => state.chat.is_none()
                && state.bot.as_ref().and_then(|b| b.invite.as_ref()) == Some(url),
            Self::Bot(url) => state.chat.is_none()
                && state.bot.as_ref().and_then(|b| b.open.as_ref()) == Some(url),
            Self::PairLink(link) => state.link.as_ref() == Some(link),
            Self::PairCode(code) => state.code.as_ref() == Some(code),
        }
    }

    fn payload(&self) -> &str {
        match self {
            Self::Invite(url) | Self::Bot(url) => url,
            Self::PairLink(link) => &link.url,
            Self::PairCode(code) => &code.code,
        }
    }
}

fn copy_button(s: &State, l: &crate::look::controls::Look, app: ChatAppId, link: bool) -> El {
    let current = s.chat_apps.settings_for(app);
    let target = target_of(current);
    let generation = s.chat_apps.press_generation;
    let value = if link {
        current.link.clone().map(PublicTarget::PairLink)
    } else {
        current.code.clone().map(PublicTarget::PairCode)
    };
    let copied = s.chat_apps.copied.get(&app).is_some_and(|until| std::time::Instant::now() < *until);
    boxed(l, if copied { "Copied" } else if link { "Copy the link" } else { "Copy the code" })
        .key(format!("chat-app-copy-{}", app.as_str()))
        .on_press_tx(move |s: &mut State, tx| {
            if s.chat_apps.press_generation != generation { return; }
            let Some(value) = value.clone().filter(|v| v.still_current(s, app, &target)) else { return };
            let target = target.clone();
            let payload = value.payload().to_owned();
            tx.copy_with_status(payload, move |s: &mut State, written, tx| {
                if s.chat_apps.press_generation == generation && value.still_current(s, app, &target)
                    && written
                {
                    s.chat_apps.copied.insert(app, std::time::Instant::now() + COPIED_FOR);
                    tx.wake_after(COPIED_FOR);
                }
            });
        })
}

// ChatAppsSettings.tsx:79,145 and TelegramSettings.tsx:61 use the
// same boxed control as PhoneSettings.tsx (shell.css:9095–9156).
fn boxed(l: &crate::look::controls::Look, label: &str) -> El {
    crate::phone_section::phone_boxed(l,label,false)
}

/// Public account identity only; no credential or pairing code is captured by a control.
type PairTarget = (
    Option<locust_core::chat_apps::ChatAppBot>,
    Option<locust_core::chat_apps::ChatAppChat>,
);

fn target_of(state: &ChatAppSettings) -> PairTarget {
    (state.bot.clone(), state.chat.clone())
}

fn remove_button(s: &State, l: &crate::look::controls::Look, app: ChatAppId, label: &str) -> El {
    let button = btn(l, label, busy_for(s, app)).key(format!("chat-app-remove-{}", app.as_str()));
    if busy_for(s, app) {
        return button;
    }
    let target = target_of(s.chat_apps.settings_for(app));
    let generation = s.chat_apps.press_generation;
    button.on_press(move |s: &mut State| {
        if !editable(s, app) || s.chat_apps.press_generation != generation
            || target.0.is_none() || target_of(s.chat_apps.settings_for(app)) != target
        {
            return;
        }
        change_settings(s, app, Change::Remove);
    })
}

fn connect(s: &mut State, app: ChatAppId) {
    if editable(s, app) && takes_a_token(s, app) && has_input(s, app)
    {
        change_settings(s, app, Change::Connect);
    }
}

fn connect_button(s: &State, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    let generation = s.chat_apps.press_generation;
    btn(l, "Connect", !editable(s, app) || !has_input(s, app))
        .key(format!("chat-app-connect-{}", app.as_str()))
        .on_press(move |s: &mut State| {
            if s.chat_apps.press_generation == generation { connect(s, app); }
        })
}

fn pairing_action(s: &State, l: &crate::look::controls::Look, app: ChatAppId, word: &str, boxed_style: bool) -> El {
    let current = s.chat_apps.settings_for(app);
    let target = target_of(current);
    let pairing = (current.code.clone(), current.link.clone());
    let generation = s.chat_apps.press_generation;
    let disabled = !editable(s, app);
    let control = if boxed_style {
        // ChatAppsSettings.tsx:76,134 and TelegramSettings.tsx make unpaired renewal a boxed control.
        crate::phone_section::phone_boxed(l, word, disabled)
    } else {
        btn(l, word, disabled)
    };
    control.key(format!("chat-app-pair-{}", app.as_str())).on_press(move |s: &mut State| {
        let current = s.chat_apps.settings_for(app);
        if editable(s, app) && s.chat_apps.press_generation == generation && target.0.is_some() && target_of(current) == target
            && current.code == pairing.0 && current.link == pairing.1
        {
            change_settings(s, app, Change::Pair);
        }
    })
}

fn app_body(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
) -> El {
    match (&state.bot, &state.chat) {
        (None, _) => token_steps(s, p, l, app),
        (Some(bot), None) => pairing_steps(s, p, l, app, state, bot),
        (Some(bot), Some(chat)) => paired_steps(s, p, l, app, state, bot, chat),
    }
}

fn open_url(s: &mut State, url: &str) {
    if cfg!(test) || !url.starts_with("https://") {
        return;
    }
    crate::desktop_open_ui::external(s, url.to_owned(), |_, _| {});
}

fn launch(s: &mut State, url: &str) {
    #[cfg(test)]
    s.chat_apps.opened_for_test.push(url.to_owned());
    open_url(s, url);
}

fn setup_link(s: &State, l: &crate::look::controls::Look, label: &str, app: ChatAppId, url: String) -> El {
    let generation = s.chat_apps.press_generation;
    boxed(l, label).on_press(move |s: &mut State| {
        if !s.chat_apps.managed && s.chat_apps.press_generation == generation
            && takes_a_token(s, app)
        {
            launch(s, &url);
        }
    })
}

fn remote_link(s: &State, l: &crate::look::controls::Look, label: &str, app: ChatAppId, url: PublicTarget) -> El {
    let target = target_of(s.chat_apps.settings_for(app));
    let generation = s.chat_apps.press_generation;
    boxed(l, label).on_press(move |s: &mut State| {
        if s.chat_apps.press_generation == generation && url.still_current(s, app, &target) {
            launch(s, url.payload());
        }
    })
}

fn token_form(app: ChatAppId) -> El {
    // shell.css:24668–24669: max-width 460px, wrapping with 8px gaps.
    row().key(format!("chat-app-token-form-{}", app.as_str())).w_full().max_w(460.0)
        .flex_wrap().gap(8.0).center_y()
}

fn chat_note(p: &Palette, words: impl Into<String>) -> El {
    text(words.into()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap()
}

fn token_steps(s: &State, p: &Palette, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    let mut body = col().w_full().gap(8.0).items_start();
    let submit = (app, s.chat_apps.press_generation);
    // One that is set up already keeps its app and its pairing: only the token is new.
    let again = s.chat_apps.settings_for(app).bot.is_some();
    match app {
        ChatAppId::Discord => {
            body = body
                .child(text(if again { "1. In Discord\u{2019}s Developer Portal, open this bot\u{2019}s application." } else { "1. In Discord\u{2019}s Developer Portal, press New Application, name it (Locust will do), and press Create." }.to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(setup_link(s, l, "Open the Developer Portal", app, DISCORD_DEVELOPER_PORTAL.to_owned()))
                .child(text("2. On its Bot page, press Reset Token (Discord may ask for your password) and copy the token. Paste it here. It is kept encrypted on this computer and sent only to Discord.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    token_form(app)
                        .child(token_input(&s.chat_apps.discord_token, l, !editable(s, app), "MTI\u{2026}", "chat-discord-token", "Your bot\u{2019}s token from Discord", |s| &mut s.chat_apps.discord_token, submit))
                        .child(connect_button(s, l, ChatAppId::Discord)),
                );
        }
        ChatAppId::Slack => {
            let link = if again { locust_core::chat_slack_fmt::SLACK_APPS_PAGE.to_owned() } else { slack_manifest_link() };
            body = body
                .child(text(if again { "1. Open this app in Slack\u{2019}s list of your apps." } else { "1. Make the app in Slack. This opens Slack with everything filled in: pick your workspace, press Next, then Create." }.to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(setup_link(s, l, if again { "Open your Slack apps" } else { "Create the app in Slack" }, app, link))
                .child(text("2. In the app\u{2019}s settings, open Install App, install it to your workspace, and press Allow. Copy the Bot User OAuth Token and paste it here.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(token_form(app).key("chat-app-token-form-slack-bot")
                    .child(token_input(&s.chat_apps.slack_bot_token, l, !editable(s, app), "xoxb-\u{2026}", "chat-slack-bot-token", "The bot\u{2019}s token from Slack", |s| &mut s.chat_apps.slack_bot_token, submit)))
                .child(text("3. Then open Basic Information. Under App-Level Tokens, press Generate Token and Scopes, add the scope connections:write, and press Generate. Paste that token here. Both are kept encrypted on this computer and sent only to Slack.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    token_form(app)
                        .child(token_input(&s.chat_apps.slack_app_token, l, !editable(s, app), "xapp-\u{2026}", "chat-slack-app-token", "The app\u{2019}s own token from Slack", |s| &mut s.chat_apps.slack_app_token, submit))
                        .child(connect_button(s, l, ChatAppId::Slack)),
                );
        }
        ChatAppId::Telegram => {
            body = body
                .child(text(if again { "1. In Telegram, open @BotFather, send /token and pick this bot. BotFather answers with its token." } else { "1. In Telegram, open @BotFather and send /newbot. Give your bot any name; BotFather answers with its token." }.to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(setup_link(s, l, "Open BotFather", app, "https://t.me/BotFather".into()))
                .child(text("2. Paste the token here. It is kept encrypted on this computer and sent only to Telegram.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    token_form(app)
                        .child(token_input(&s.chat_apps.telegram_token, l, !editable(s, app), "123456789:AAH\u{2026}", "chat-telegram-token", "Your bot\u{2019}s token from BotFather", |s| &mut s.chat_apps.telegram_token, submit))
                        .child(connect_button(s, l, ChatAppId::Telegram)),
                );
        }
    }
    body
}

fn token_input(
    edit: &TextEdit,
    l: &crate::look::controls::Look,
    disabled: bool,
    placeholder: &str,
    key: &str,
    label: &str,
    pick: fn(&mut State) -> &mut TextEdit,
    submit: (ChatAppId, u64),
) -> El {
    // ChatAppsSettings.tsx:63,124,133; TelegramSettings.tsx:39; shell.css:10821–10862,24669.
    let field = text_input(edit, l.ty.control.mono())
        .key(key)
        .single_line()
        .secure()
        .disabled(disabled)
        .label(label)
        .placeholder(placeholder, l.c("text-muted"))
        .grow(1.0).flex_basis(220.0).min_w(0.0)
        .h(34.0).px(11.0)
        .radius(l.t.px("radius-button"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card")).border_layout()
        .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
        .focus_within_glow(3.0, l.c("focus-glow"))
        .color(l.c("text-primary"));
    // A disabled but bound Rune input still participates in focus. None of
    // these token inputs is editable while its own work is pending.
    if disabled {
        return field;
    }
    field.on_edit(pick)
        .on_submit(move |s: &mut State, _| {
            if s.chat_apps.press_generation == submit.1 { connect(s, submit.0); }
        })
}

// TelegramSettings.tsx:47–63,80–85; PhoneSettings.tsx:9–28; shell.css:24637–24640,24663.
fn telegram_qr(url: &str, label: &str) -> Option<El> {
    let code = locust_core::qr::qr_code(url)?;
    let square = 176.0 / (code.size + 8) as f32;
    let mut rows = col().key("phone-code").role("img").label(label.to_owned())
        .w(176.0).h(176.0).shrink_weight(0.0).radius(crate::look::shape::CHAT_APPS_SECTION_TELEGRAM_QR_PHONE_CODE).clip_rounded(crate::look::shape::CHAT_APPS_SECTION_TELEGRAM_QR_PHONE_CODE)
        .fill(Color::WHITE).padding(4.0 * square);
    for r in 0..code.size {
        let mut line = row().h(square);
        let mut c = 0;
        while c < code.size {
            let dark = code.is_dark(r, c);
            let start = c;
            while c < code.size && code.is_dark(r, c) == dark { c += 1; }
            let run = row().w((c - start) as f32 * square).h(square);
            line = line.child(if dark { run.fill(Color::BLACK) } else { run });
        }
        rows = rows.child(line);
    }
    Some(rows)
}

fn telegram_pair(qr: Option<El>, side: El) -> El {
    let mut pair = row().key("chat-telegram-pair").w_full().flex_wrap().items_start().gap(16.0);
    if let Some(qr) = qr { pair = pair.child(qr); }
    pair.child(side.key("chat-telegram-pair-side").grow(1.0).flex_basis(220.0).min_w(0.0))
}

fn pairing_steps(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
    bot: &locust_core::chat_apps::ChatAppBot,
) -> El {
    let mut body = col().w_full().gap(8.0).items_start();
    match app {
        ChatAppId::Discord => {
            let status_line = if state.connected {
                format!("Connected to {}. It reads only its direct messages.", bot.username)
            } else {
                "Connecting to Discord\u{2026}".into()
            };
            body = body
                .child(chat_note(p, status_line).role("status"))
                .child(text("3. Add the bot to a server of yours. If you have none, make one first: in Discord, the + under your servers, then Create My Own.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref invite) = bot.invite {
                body = body.child(remote_link(s, l, "Add the bot to a server", app, PublicTarget::Invite(invite.clone())));
            }
            body = body.child(text("4. In that server, click the bot in the members list and send it this code in a message. It pairs your account, once, within ten minutes.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref code) = state.code {
                body = body.child(pairing_code(s, l, ChatAppId::Discord, &code.code));
            } else {
                body = body.child(pairing_action(s, l, ChatAppId::Discord, "Make a pairing code", true));
            }
            let mut btns = row().flex_wrap().gap(8.0);
            if let Some(ref open) = bot.open {
                btns = btns.child(remote_link(s, l, "Open the bot in Discord", app, PublicTarget::Bot(open.clone())));
            }
            btns = btns.child(remove_button(s, l, ChatAppId::Discord, "Remove the bot"));
            body = body.child(btns);
        }
        ChatAppId::Slack => {
            let where_team = bot.team.as_deref().unwrap_or("your workspace");
            let status_line = if state.connected {
                format!("Connected to the Locust app in {where_team}.")
            } else {
                "Connecting to Slack\u{2026}".into()
            };
            body = body
                .child(chat_note(p, status_line).role("status"))
                .child(text("4. In Slack, open Locust under Apps in the sidebar, or search for it, and send it this code. It pairs your account, once, within ten minutes.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref code) = state.code {
                body = body.child(pairing_code(s, l, ChatAppId::Slack, &code.code));
            } else {
                body = body.child(pairing_action(s, l, ChatAppId::Slack, "Make a pairing code", true));
            }
            let mut btns = row().flex_wrap().gap(8.0);
            if let Some(ref open) = bot.open {
                btns = btns.child(remote_link(s, l, "Open Locust in Slack", app, PublicTarget::Bot(open.clone())));
            }
            btns = btns.child(remove_button(s, l, ChatAppId::Slack, "Remove the app"));
            body = body.child(btns);
        }
        ChatAppId::Telegram => {
            let status_line = if state.connected {
                format!("Reading @{}\u{2019}s messages.", bot.username)
            } else {
                "Connecting to Telegram\u{2026}".into()
            };
            let mut side = col().gap(8.0).items_start().child(chat_note(p, status_line).role("status"));
            let qr = if let Some(link) = &state.link {
                side = side.child(chat_note(p, "3. Scan the code with your phone, or open the link here, and press Start. It pairs one chat, once, within ten minutes."))
                    .child(row().flex_wrap().gap(8.0)
                        .child(remote_link(s, l, "Open in Telegram", app, PublicTarget::PairLink(link.clone())))
                        .child(copy_button(s, l, app, true)));
                telegram_qr(&link.url, TELEGRAM_QR_PAIR)
            } else {
                side = side.child(pairing_action(s, l, app, "Make a pairing link", true));
                None
            };
            // The QR and its side are direct children of the pairing row. The row is itself the body
            // child (TelegramSettings.tsx:47–63, shell.css:24662–24663), with no phone-section top margin.
            return telegram_pair(qr, side.child(remove_button(s, l, app, "Remove the bot")));
        }
    }
    body
}

fn paired_steps(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
    bot: &locust_core::chat_apps::ChatAppBot,
    chat: &locust_core::chat_apps::ChatAppChat,
) -> El {
    let who = match &chat.username {
        Some(u) => format!("{} (@{u})", chat.name),
        None => chat.name.clone(),
    };
    let paired_label = match app {
        ChatAppId::Discord => format!("Paired with {}", bot.username),
        ChatAppId::Slack => format!("Paired in {}", bot.team.as_deref().unwrap_or("your workspace")),
        ChatAppId::Telegram => format!("Paired with @{}", bot.username),
    };
    let paired_state = if state.connected {
        paired_label
    } else {
        format!("{paired_label} \u{00b7} not connected now")
    };
    let another_label = if app == ChatAppId::Telegram { "Pair another chat" } else { "Pair another account" };

    // ChatAppsSettings.tsx:22–34; shell.css:24643–24647,24663. A zero-margin list with its own rules.
    let devices = col().w_full().role("list").label(if app == ChatAppId::Telegram { "Your Telegram chat" } else { "The paired account" })
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).pt(1.0)
        .child(row().key(format!("chat-app-paired-{}", app.as_str())).role("listitem").w_full().center_y().flex_wrap()
            .gaps(l.t.px("space-3"), l.t.px("space-4")).py(l.t.px("space-3"))
            .pb(l.t.px("space-3") + 1.0).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(who).font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-primary")).wrap())
                .child(text(paired_state).font(l.ty.body.lh(l.ty.body.size * 1.55)).color(l.c("text-muted")).wrap()))
            .child(pairing_action(s, l, app, another_label, false))
            .child(remove_button(s, l, app, "Remove")));
    let mut body = col().w_full().gap(l.t.px("space-2")).child(devices);

    if let Some(ref code) = state.code {
        let target = if app == ChatAppId::Slack { "the Locust app" } else { "the bot" };
        body = body.child(col().w_full().gap(8.0)
            .child(text(format!("Send this code to {target} from the account that should take {}’s place, within ten minutes.", chat.name))
                .font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
            .child(pairing_code(s, l, app, &code.code)));
    } else if let Some(ref link) = state.link {
        let side = col().gap(8.0).items_start()
            .child(chat_note(p, format!("The chat that presses Start with this link takes the place of {}’s, within ten minutes.", chat.name)))
            .child(remote_link(s, l, "Open in Telegram", app, PublicTarget::PairLink(link.clone())));
        body = body.child(telegram_pair(telegram_qr(&link.url, TELEGRAM_QR_PAIR_AGAIN), side));
    }

    let note = match app {
        ChatAppId::Discord => "In your messages with the bot, type / to pick a teammate, or write a name and a colon: \u{201c}Ada: check the build\u{201d}. Discord\u{2019}s servers can read what you and your teammates write there. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.".to_owned(),
        ChatAppId::Slack => "In Slack, write to the Locust app with a teammate\u{2019}s name and a colon: \u{201c}Ada: check the build\u{201d}. Reply in an answer\u{2019}s thread to carry on that conversation. Slack\u{2019}s servers can read what you and your teammates write there. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.".to_owned(),
        ChatAppId::Telegram => format!("In Telegram, write /name and a message to @{}. Telegram\u{2019}s servers can read what you and your teammates write there: a bot\u{2019}s chat is not end-to-end encrypted. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.", bot.username),
    };
    body = body.child(chat_note(p, note));

    let alerts_on = state.alerts == Some(true);
    let label = format!("Tell me in {} when something needs me", app.display_name());
    let mut switch = crate::look::controls::switch(l, alerts_on, &label, busy_for(s, app))
        .key(format!("chat-app-alerts-{}", app.as_str()));
    if !busy_for(s, app) {
        let target = target_of(state);
        let generation = s.chat_apps.press_generation;
        switch = switch.on_press(move |s: &mut State| {
            let current = s.chat_apps.settings_for(app);
            if !editable(s, app) || s.chat_apps.press_generation != generation
                || target_of(current) != target || (current.alerts == Some(true)) != alerts_on
            {
                return;
            }
            change_settings(s, app, Change::Alerts(!alerts_on));
        });
    }
    body = body.child(
        row().w_full().center_y().gap(24.0).mt(l.t.px("space-2")).pt(l.t.px("space-3") + 1.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text("Tell me here when something needs me").role("heading").level(3)
                    .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(p.text))
                .child(chat_note(p, format!("While you are away from this window, the cards that wait on you come here with Allow once and Deny, and so do Scout’s urgent finds and a teammate that hits its limit, by your phone’s rules: merged, a few a day, held in quiet hours. {}’s servers can read who is asking, what the card asks to do and the first line of its file or command, with anything shaped like a key taken out.", app.display_name()))))
            .child(switch),
    );
    body
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    s.demo = true;
    s.appearance = Some(true);
    crate::pages::show(s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.chat_apps.discord = ChatAppSettings {
        connected: true,
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "Locust#4242".into(),
            name: "Locust".into(),
            invite: Some("https://discord.com/oauth2/authorize?client_id=1".into()),
            team: None,
            open: Some("https://discord.com/users/1".into()),
        }),
        code: Some(locust_core::chat_apps::ChatAppCode {
            code: "47291836".into(),
            until: "2026-11-18T04:00:00Z".into(),
        }),
        ..Default::default()
    };
    s.chat_apps.slack = ChatAppSettings {
        connected: true,
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "locust".into(),
            name: "locust".into(),
            invite: None,
            team: Some("Tides".into()),
            open: None,
        }),
        chat: Some(locust_core::chat_apps::ChatAppChat {
            name: "Sam".into(),
            username: Some("sam_here".into()),
            paired_at: "2026-11-17T00:00:00Z".into(),
        }),
        alerts: Some(true),
        ..Default::default()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::chat_apps::{ChatAppBot, ChatAppChat, ChatAppCode, ChatAppLink};

    // ChatAppsSettings.tsx:79,145 and TelegramSettings.tsx:61, common
    // boxed disabled paint per shell.css:9149–9156. No connector calls.
    #[test]
    fn job233_f_chat_pair_actions_share_boxed_disabled_paint() {
        for busy in [false,true] {
            let mut s=State::default();
            let settings=ChatAppSettings {connected:true,bot:Some(ChatAppBot { username:"sample".into(),name:"Sample".into(),invite:None,team:None,open:None }), ..Default::default()};
            s.chat_apps.discord=settings.clone();s.chat_apps.slack=settings.clone();s.chat_apps.telegram=settings;
            s.chat_apps.discord_open=true;s.chat_apps.slack_open=true;s.chat_apps.telegram_open=true;s.chat_apps.busy=busy;
            let mut rt=Box::new(rune::Runtime::new(s,|s,_|section(s,&Palette::new(true)),(1000.0,2400.0),rune::Env::new(true,1.0)));
            rt.frame(0.0);rt.settle_all();rt.frame(0.0);
            let els=rt.elements();let l=crate::look::controls::Look::new(true);
            for app in ["discord","slack","telegram"] {
                let key=format!("chat-app-pair-{app}"); let b=els.iter().find(|e|e.key.as_deref()==Some(&key)).unwrap();
                let words=els.iter().find(|e|e.path.starts_with(&b.path)&&e.text.as_deref().is_some_and(|t|t.starts_with("Make a pairing"))).unwrap();
                assert_eq!(b.focusable,!busy);assert_eq!(b.opacity,1.0);
                assert_eq!(b.border,l.c(if busy {"border-hairline"}else{"border-control"}));
                assert_eq!(words.text_color,Some(l.c(if busy {"text-muted"}else{"text-secondary"})));
            }
        }
    }

    #[test]
    fn chat_status_matches_electron_words() {
        assert_eq!(chat_status(&ChatAppSettings::default()), "Off");
        let bot = ChatAppBot { username: "Locust#4242".into(), name: "Locust".into(), invite: None, team: None, open: None };
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), connected: false, ..Default::default() }),
            "Connecting\u{2026}"
        );
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), connected: true, ..Default::default() }),
            "Not paired yet"
        );
        let chat = ChatAppChat { name: "Sam".into(), username: Some("sam_here".into()), paired_at: "2026-11-17T00:00:00Z".into() };
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), chat: Some(chat.clone()), connected: true, ..Default::default() }),
            "On \u{00b7} Sam"
        );
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot), chat: Some(chat), connected: false, ..Default::default() }),
            "On \u{00b7} Sam \u{00b7} not connected now"
        );
    }

    #[test]
    fn builds_section_in_discord_slack_telegram_order_and_all_states() {
        let mut s = State::default();
        s.chat_apps.discord = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "Locust#4242".into(), name: "Locust".into(), invite: Some("https://discord.com".into()), team: None, open: None }),
            code: Some(ChatAppCode { code: "47291836".into(), until: "2026-11-17T01:00:00Z".into() }),
            ..Default::default()
        };
        s.chat_apps.slack = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "locust".into(), name: "locust".into(), invite: None, team: Some("Tides".into()), open: None }),
            chat: Some(ChatAppChat { name: "Sam".into(), username: Some("sam".into()), paired_at: "2026-11-17T00:00:00Z".into() }),
            alerts: Some(true),
            ..Default::default()
        };
        s.chat_apps.telegram = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "tides_bot".into(), name: "Tides".into(), invite: None, team: None, open: None }),
            link: Some(ChatAppLink { url: "https://t.me/tides_bot?start=abc".into(), until: "2026-11-17T01:00:00Z".into() }),
            ..Default::default()
        };
        let p = Palette::new(true);
        let _el = section(&s, &p);
    }
}

#[cfg(test)]
#[path = "chat_apps_steps_tests.rs"]
mod steps_tests;

#[cfg(test)]
#[path = "chat_apps_qr_tests.rs"]
mod qr_tests;

#[cfg(test)]
#[path = "chat_app_row_port_tests.rs"]
mod chat_app_row_port_tests;

#[cfg(test)]
#[path = "chat_apps_section_port_tests.rs"]
mod chat_apps_section_port_tests;

#[cfg(test)]
#[path = "chat_apps_checked_tests.rs"]
mod checked_tests;

#[cfg(test)]
#[path = "chat_apps_exact_actions_tests.rs"]
mod exact_actions_tests;

#[cfg(test)]
#[path = "chat_apps_follow_tests.rs"]
mod follow_tests;

#[cfg(test)]
#[path = "chat_apps_layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "telegram_pending_tests.rs"]
mod telegram_pending_tests;

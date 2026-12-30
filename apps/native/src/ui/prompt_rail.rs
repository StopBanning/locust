//! A slim strip of your own messages, stuck to the thread's right edge.
//! Port of `apps/desktop/src/renderer/src/promptRail.ts` and
//! `apps/desktop/src/renderer/src/components/PromptRail.tsx`.

use super::*;
use std::time::Duration;

/// How many of your own messages a conversation needs before the rail appears.
pub(super) const PROMPT_RAIL_MIN: usize = 4;

/// Clear points the strip needs to the right of the words, so it never sits on them.
pub(super) const PROMPT_RAIL_ROOM: f32 = 18.0;

/// Said on the hover, and the keys `prompt_rail_step` accepts.
pub(super) const PROMPT_RAIL_KEYS: &str = "Ctrl+Alt+Up and Ctrl+Alt+Down";

const HOVER_LIMIT: usize = 72;
const HIT_FLASH_MS: u64 = crate::look::motion::PROMPT_RAIL_HIT_FLASH_MS;

/// shell.css:728–735: the thread keeps the scrollbar gutter on both edges.
const THREAD_SCROLLBAR_GUTTER: f32 = 10.0;
/// shell.css:779–780: track right edge inside the scroller's content box.
const TRACK_EDGE: f32 = 2.0;
const TRACK_WIDTH: f32 = 14.0;

fn strip_heading_prefix(s: &str) -> &str {
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &s[hashes..];
        if rest.starts_with(char::is_whitespace) {
            return rest.trim_start();
        }
    }
    s
}

fn strip_markdown_links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(mid) = after_open.find("](") {
            let label = &after_open[..mid];
            let after_mid = &after_open[mid + 2..];
            if let Some(close) = after_mid.find(')') {
                out.push_str(label);
                rest = &after_mid[close + 1..];
                continue;
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

/// The first line of a message, as the hover should read it.
pub(super) fn prompt_rail_line(text: &str) -> String {
    #[cfg(test)]
    LABEL_BUILDS.set(LABEL_BUILDS.get() + 1);
    let raw = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let no_heading = strip_heading_prefix(raw);
    let no_links = strip_markdown_links(no_heading);
    let stripped: String = no_links
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '~'))
        .collect();
    let plain = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= HOVER_LIMIT {
        return plain;
    }
    let prefix: String = plain.chars().take(HOVER_LIMIT - 1).collect();
    format!("{}…", prefix.trim_end())
}

pub(super) fn prompt_rail_scrollable(scroll_height: f32, client_height: f32) -> bool {
    scroll_height > client_height + 1.0
}

/// Space between the words and the scrollbar. The strip lives here, or not at all.
pub(super) fn prompt_rail_room(
    thread_right: f32,
    scrollbar: f32,
    padding_right: f32,
    column_right: f32,
) -> f32 {
    thread_right - scrollbar - padding_right - column_right
}

#[cfg(test)]
pub(super) fn prompt_rail_shows(
    messages: usize,
    scrollable: bool,
    compare: bool,
    room: f32,
) -> bool {
    messages >= PROMPT_RAIL_MIN && scrollable && !compare && room >= PROMPT_RAIL_ROOM
}

#[cfg(test)]
thread_local! {
    static LABEL_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where a mark sits on the strip: 0 at the top of the thread, 1 at the bottom.
pub(super) fn prompt_mark_place(message_top: f32, thread_height: f32) -> f32 {
    if thread_height <= 0.0 {
        return 0.0;
    }
    (message_top / thread_height).clamp(0.0, 1.0)
}

/// The message whose top is nearest the top of the view. A tie keeps the earlier one.
pub(super) fn current_prompt_mark(tops: &[f32], view_top: f32) -> usize {
    let mut best = 0;
    let mut distance = f32::INFINITY;
    for (index, &top) in tops.iter().enumerate() {
        let next = (top - view_top).abs();
        if next < distance {
            best = index;
            distance = next;
        }
    }
    best
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct RailKey {
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    pub shift: bool,
    pub key: Key,
}

impl From<&KeyEvent> for RailKey {
    fn from(event: &KeyEvent) -> Self {
        Self {
            ctrl: event.mods.ctrl,
            alt: event.mods.alt,
            meta: event.mods.cmd,
            shift: event.mods.shift,
            key: event.key.clone(),
        }
    }
}

/// Ctrl+Alt+Up / Ctrl+Alt+Down move among your own messages.
/// Alt+Up and Alt+Down stay the conversation step; they do not match here.
pub(super) fn prompt_rail_step(event: &RailKey) -> Option<i32> {
    if !event.ctrl || !event.alt || event.meta || event.shift {
        return None;
    }
    match event.key {
        Key::Up => Some(-1),
        Key::Down => Some(1),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RailMotion {
    pub scroll_smooth: bool,
    pub highlight: bool,
}

/// Reduced motion jumps and does not flash the line. Otherwise the jump eases, and the line is marked.
pub(super) fn prompt_rail_motion(reduced: bool) -> RailMotion {
    if reduced {
        RailMotion {
            scroll_smooth: false,
            highlight: false,
        }
    } else {
        RailMotion {
            scroll_smooth: true,
            highlight: true,
        }
    }
}

#[derive(Default)]
pub(super) struct PromptRailState {
    pub viewport_rect: [f32; 4],
    pub column_rect: [f32; 4],
    pub(super) live_plan_rect: Option<(String, [f32; 4])>,
    pub tops: Vec<f32>,
    pub current: usize,
    pub hovered: Option<usize>,
    pub hit_key: Option<String>,
    pub hit_until: Option<f64>,
}

impl PromptRailState {
    pub fn reset(&mut self) {
        self.tops.clear();
        self.live_plan_rect = None;
        self.current = 0;
        self.hovered = None;
        self.hit_key = None;
        self.hit_until = None;
    }

    pub fn set_top(&mut self, index: usize, top: f32) -> bool {
        if self.tops.len() <= index {
            self.tops.resize(index + 1, 0.0);
        }
        let prev = self.tops[index];
        self.tops[index] = top;
        (prev - top).abs() > 0.5
    }

}

/// PromptRail.tsx:25–39: only the painted hit owns a deadline. The next
/// data poll anchors a fresh press to the window clock, even after an idle
/// window has been asleep. A superseded deadline wakes at most once.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !crate::pages::is(s, crate::pages::Page::Conversation) {
        let changed = s.prompt_rail.hit_key.take().is_some();
        s.prompt_rail.hit_until = None;
        return changed;
    }
    if s.prompt_rail.hit_key.is_none() { return false; }
    match s.prompt_rail.hit_until {
        None => {
            let hold = Duration::from_millis(HIT_FLASH_MS);
            s.prompt_rail.hit_until = Some(now + hold.as_secs_f64());
            tx.wake_after(hold);
            false
        }
        Some(at) if now >= at - 1e-6 => {
            s.prompt_rail.hit_key = None;
            s.prompt_rail.hit_until = None;
            true
        }
        Some(_) => false,
    }
}

pub(super) fn shown_now(s: &State, user_count: usize) -> bool {
    user_count >= PROMPT_RAIL_MIN && room_to_show(s)
}

fn room_to_show(s: &State) -> bool {
    let client_h = s.prompt_rail.viewport_rect[3];
    let scroll_h = s.prompt_rail.column_rect[3];
    if client_h < 1.0 || !prompt_rail_scrollable(scroll_h, client_h) {
        return false;
    }
    let thread_right = s.prompt_rail.viewport_rect[0] + s.prompt_rail.viewport_rect[2];
    let tokens = crate::look::tokens(true);
    // Rune puts the CSS thread's padding inside the column, so compare
    // the edge of its words, not the edge of that painted padding.
    let column_right = s.prompt_rail.column_rect[0] + s.prompt_rail.column_rect[2] - tokens.px("space-7");
    let room = prompt_rail_room(thread_right, THREAD_SCROLLBAR_GUTTER,
        tokens.px("space-6") - THREAD_SCROLLBAR_GUTTER, column_right);
    room >= PROMPT_RAIL_ROOM
}

pub(super) fn jump(s: &mut State, index: usize, bubble_key: &str, tx: &mut Tx) {
    // A rail jump may target a turn outside the initial drawing budget.
    // Reveal it before Rune resolves the key against the next layout.
    let conversation = crate::messages::conversation_history_key(s);
    s.earlier_turn_budgets.insert(conversation, usize::MAX);
    s.prompt_rail.hovered = None;
    s.prompt_rail.current = index;
    s.thread_away = false;
    let motion = prompt_rail_motion(s.reduced_motion.get());
    if motion.highlight {
        s.prompt_rail.hit_key = Some(bubble_key.to_owned());
        s.prompt_rail.hit_until = None;
        tx.wake_after(Duration::ZERO);
    } else {
        s.prompt_rail.hit_key = None;
        s.prompt_rail.hit_until = None;
    }
    let target = format!("{bubble_key}-person-bubble");
    if motion.scroll_smooth {
        tx.scroll_key_to_smooth(target, 0.0);
    } else {
        tx.scroll_key_to(target, 0.0);
    }
}

fn menu_is_open(s: &State) -> bool {
    s.org_menu_id.is_some()
        || s.model_menu.is_some()
        || s.mode_menu
        // PromptRail.tsx:42-46 counts every open `role="menu"`: Compare's "Direct or compare" is one (Composer.tsx:2428).
        || s.compare.mode_menu
        || s.reference_menu
        || s.plus_menu
        || s.palette_open
}

pub(super) fn handle_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(step) = prompt_rail_step(&RailKey::from(event)) else {
        return false;
    };
    if menu_is_open(s) || tx.navigation_menu_visible() {
        return false;
    }
    let Some((_, conversation)) = selected_conversation(s) else {
        return false;
    };
    let conv_key = s
        .ledger
        .as_ref()
        .and_then(|p| p.conversation.conversation_id.as_deref())
        .unwrap_or("preview")
        .to_owned();
    let user_keys: Vec<String> = if let Some(pane) = &s.ledger {
        pane.items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                matches!(item, ledger::Item::User(_))
                    .then(|| format!("{conv_key}/ledger-item-{i}"))
            })
            .collect()
    } else {
        conversation
            .turns
            .iter()
            .enumerate()
            .filter_map(|(i, (who, _))| {
                (who == "You").then(|| format!("{conv_key}/ledger-item-{i}"))
            })
            .collect()
    };
    if !shown_now(s, user_keys.len()) {
        return false;
    }
    let count = user_keys.len();
    let next = (s.prompt_rail.current as i32 + step).clamp(0, count as i32 - 1) as usize;
    jump(s, next, &user_keys[next], tx);
    true
}

pub(super) fn view(s: &State, items: &[ledger::Item], p: &Palette) -> Option<El> {
    if !room_to_show(s) {
        return None;
    }
    let users = items.iter().enumerate().filter_map(|(i, item)| match item {
        ledger::Item::User(body) => Some((i, body)),
        _ => None,
    });
    let count = users.clone().count();
    if count < PROMPT_RAIL_MIN {
        return None;
    }
    let conv_key = s
        .ledger
        .as_ref()
        .and_then(|p| p.conversation.conversation_id.as_deref())
        .unwrap_or("preview");
    let l = crate::look::controls::Look::of(p);
    let client_h = s.prompt_rail.viewport_rect[3];
    let scroll_h = s.prompt_rail.column_rect[3];
    // shell.css:728,764–782: the zero-height nav sticks inside the
    // thread's top padding; its track starts one more space-7 down.
    let inset = l.t.px("space-7");
    let top_inset = 2.0 * inset;
    let right_inset = l.t.px("space-6") + TRACK_EDGE;
    let track_h = (client_h - 2.0 * inset).max(0.0);
    let current = s.prompt_rail.current.min(count - 1);
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let keys_hint = crate::keyboard_shortcuts::keys_on(PROMPT_RAIL_KEYS, platform, true);

    let mut track = el().key("prompt-rail-track").w(TRACK_WIDTH).h(track_h);
    // A transparent track still owns presence for everything painted inside it.
    if s.reduced_motion.get() {
        track = track.transition(rune::Transition::none());
    }
    for (index, (item_index, body)) in users.enumerate() {
        let key_owned = format!("{conv_key}/ledger-item-{item_index}");
        let line = prompt_rail_line(body);
        let top = s.prompt_rail.tops.get(index).copied().unwrap_or(0.0);
        // PromptRail.tsx:100,116 and shell.css:785–790: rounded positions,
        // with each mark centred on its percentage rather than clamped
        // inside the track.
        let place = (prompt_mark_place(top.round(), scroll_h) * 10_000.0).round() / 10_000.0;
        let y = place * track_h - TRACK_WIDTH / 2.0;
        let active = index == current || s.prompt_rail.hovered == Some(index);
        let dot_size = if active { 8.0 } else { 6.0 };
        let dot_color = l.c(if active { "text-primary" } else { "text-muted" });
        let mut dot = el().size(dot_size, dot_size).radius(crate::look::shape::disc_radius(dot_size)).fill(dot_color);
        if s.reduced_motion.get() {
            dot = dot.transition(rune::Transition::none());
        }
        let mut mark = el()
            .key(format!("prompt-rail-mark-{index}"))
            .pin(Some(0.0), Some(y), None, None)
            .size(TRACK_WIDTH, TRACK_WIDTH)
            .radius(crate::look::shape::PROMPT_RAIL_MARK)
            .center()
            .role("button").focusable(true)
            .label(line.clone())
            .child(dot)
            .on_hover_change(move |s: &mut State, over, _| {
                if over {
                    s.prompt_rail.hovered = Some(index);
                } else if s.prompt_rail.hovered == Some(index) {
                    s.prompt_rail.hovered = None;
                }
            })
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                jump(s, index, &key_owned, tx);
            });
        // Electron's rail marks have no entrance transition (shell.css:785–821).
        // Keep the ordinary entrance, but do not inherit Rune's reduced
        // presence fade for these later-mounted navigation controls.
        if s.reduced_motion.get() {
            mark = mark.transition(rune::Transition::none());
        }
        if s.prompt_rail.hovered == Some(index) {
            mark = mark.child(crate::window_glass::frosted_surface(
                s,
                p.dark,
                col()
                    .key("prompt-rail-tip")
                    .anchored_fit(
                        format!("prompt-rail-mark-{index}"),
                        rune::Side::Left,
                        Align::Center,
                        8.0,
                    )
                    .max_w(240.0)
                    .py(6.0)
                    .px(10.0)
                    .gap(2.0)
                    .radius(l.t.px("radius-card"))
                    .fill(l.c("bg-raised"))
                    .border(1.0, l.c("border-card"))
                    .child(
                        text(line.clone())
                            .font(l.ty.body)
                            .color(l.c("text-primary"))
                            .truncate(),
                    )
                    .child(
                        text(keys_hint.clone())
                            .font(l.ty.body)
                            .color(l.c("text-muted")),
                    ),
            ));
        }
        track = track.child(mark);
    }

    let rail = el().key("prompt-rail")
        .pin(None, Some(top_inset), Some(right_inset), None)
        .w(TRACK_WIDTH)
        .label("Your messages")
        .child(track);
    // shell.css:764–783: the measured rail appears there, without a fade.
    Some(if s.reduced_motion.get() {
        rail.transition(rune::Transition::none())
    } else {
        rail
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_rail_builds_no_labels() {
        let mut state = State::default();
        let items = vec![ledger::Item::User("# Read [this](notes.md)".repeat(40)); 100];
        let palette = Palette::new(true);
        LABEL_BUILDS.set(0);
        assert!(view(&state, &items, &palette).is_none());
        state.prompt_rail.viewport_rect = [0.0, 0.0, 1000.0, 400.0];
        state.prompt_rail.column_rect = [0.0, 0.0, 1000.0, 800.0];
        assert!(view(&state, &items, &palette).is_none());
        state.prompt_rail.column_rect[2] = 900.0;
        assert!(view(&state, &items[..3], &palette).is_none());
        assert_eq!(LABEL_BUILDS.get(), 0);
        assert!(view(&state, &items[..4], &palette).is_some());
        assert_eq!(LABEL_BUILDS.get(), 4);
    }

    fn key(ctrl: bool, alt: bool, meta: bool, shift: bool, k: Key) -> RailKey {
        RailKey {
            ctrl,
            alt,
            meta,
            shift,
            key: k,
        }
    }

    // PromptRail.tsx:42-46: an open menu (role="menu" or "listbox") keeps the rail's keys. Compare's "Direct or compare"
    // menu is one (Composer.tsx:2428).
    #[test]
    fn the_chat_mode_menu_keeps_the_rails_keys() {
        let mut s = State::default();
        assert!(!menu_is_open(&s));
        s.compare.mode_menu = true;
        assert!(menu_is_open(&s));
    }

    // PromptRail.tsx:185-187: while a menu is open the rail's keys are the menu's, here the chat mode menu over the box.
    #[test]
    fn the_rails_keys_wait_while_the_chat_mode_menu_is_open() {
        let mut s = State::default();
        crate::scenes::thread_busy_164_scene::dark(&mut s);
        let mut rt = Box::new(rune::Runtime::with_text(
            s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
        ));
        for _ in 0..6 { rt.frame(0.016); }
        assert!(rt.find("prompt-rail").is_some(), "the scene draws the rail");
        let down = || KeyEvent { key: Key::Down, mods: rune::Mods { ctrl: true, alt: true, ..Default::default() } };
        rt.update(|s, _| s.compare.mode_menu = true);
        rt.update(move |s, tx| assert!(!handle_key(s, &down(), tx), "the open menu keeps the keys"));
        rt.update(|s, _| s.compare.mode_menu = false);
        rt.update(move |s, tx| assert!(handle_key(s, &down(), tx), "with it closed the rail takes them"));
    }

    // apps/desktop/src/renderer/src/a-long-conversation-has-a-rail-of-your-messages.test.tsx:35
    // case: gives a rail to four of your messages when the thread scrolls, and withholds it otherwise
    #[test]
    fn gives_rail_to_four_messages_when_scrollable_and_room_suffices() {
        // Electron's values (promptRail.ts): its own test reads them back symbolically, so pin them here.
        assert_eq!((PROMPT_RAIL_MIN, PROMPT_RAIL_ROOM), (4, 18.0));
        assert!(prompt_rail_shows(PROMPT_RAIL_MIN, true, false, PROMPT_RAIL_ROOM));
        assert!(!prompt_rail_shows(PROMPT_RAIL_MIN - 1, true, false, PROMPT_RAIL_ROOM));
        assert!(!prompt_rail_shows(PROMPT_RAIL_MIN, false, false, PROMPT_RAIL_ROOM));
        assert!(!prompt_rail_shows(PROMPT_RAIL_MIN, true, true, PROMPT_RAIL_ROOM));
        assert!(!prompt_rail_shows(PROMPT_RAIL_MIN, true, false, PROMPT_RAIL_ROOM - 1.0));
        assert!(prompt_rail_scrollable(800.0, 400.0));
        assert!(!prompt_rail_scrollable(400.0, 400.0));
        assert!(!prompt_rail_scrollable(401.0, 400.0));
        assert_eq!(prompt_rail_room(1000.0, 12.0, 6.0, 900.0), 82.0);
    }

    // apps/desktop/src/renderer/src/a-long-conversation-has-a-rail-of-your-messages.test.tsx:51
    // case: keeps the marks in the order you sent them, and the current one is the message nearest the top
    #[test]
    fn keeps_marks_in_order_and_current_is_nearest_top() {
        let tops = [0.0, 400.0, 900.0, 1500.0];
        let places: Vec<f32> = tops.iter().map(|&t| prompt_mark_place(t, 2000.0)).collect();
        assert_eq!(places, vec![0.0, 0.2, 0.45, 0.75]);
        assert_eq!(current_prompt_mark(&tops, 0.0), 0);
        assert_eq!(current_prompt_mark(&tops, 420.0), 1);
        assert_eq!(current_prompt_mark(&tops, 2000.0), 3);
        // Equidistant: the earlier message stays current.
        assert_eq!(current_prompt_mark(&[0.0, 100.0], 50.0), 0);
    }

    // apps/desktop/src/renderer/src/a-long-conversation-has-a-rail-of-your-messages.test.tsx:61
    // case: jumps with Ctrl+Alt+Up and Ctrl+Alt+Down, which the other shortcuts do not use
    #[test]
    fn jumps_with_ctrl_alt_up_and_down_only() {
        assert_eq!(prompt_rail_step(&key(true, true, false, false, Key::Down)), Some(1));
        assert_eq!(prompt_rail_step(&key(true, true, false, false, Key::Up)), Some(-1));
        // Alt+Up / Alt+Down move between conversations, and only when Ctrl is not held.
        assert_eq!(prompt_rail_step(&key(false, true, false, false, Key::Up)), None);
        assert_eq!(prompt_rail_step(&key(false, true, false, false, Key::Down)), None);
        // Talk is Ctrl+Alt+Space. Find is Ctrl+F. Pointing is Ctrl+Shift+C. Terminal is Ctrl+`.
        assert_eq!(prompt_rail_step(&key(true, true, false, false, Key::Text(" ".into()))), None);
        assert_eq!(prompt_rail_step(&key(true, false, false, true, Key::Text("c".into()))), None);
        assert_eq!(prompt_rail_step(&key(true, false, false, false, Key::Text("f".into()))), None);
        assert_eq!(prompt_rail_step(&key(true, false, false, false, Key::Text("`".into()))), None);
        assert_eq!(
            prompt_rail_motion(true),
            RailMotion {
                scroll_smooth: false,
                highlight: false
            }
        );
        assert_eq!(
            prompt_rail_motion(false),
            RailMotion {
                scroll_smooth: true,
                highlight: true
            }
        );
        assert_eq!(PROMPT_RAIL_KEYS, "Ctrl+Alt+Up and Ctrl+Alt+Down");
        // Mac says Option for Alt while keeping Control where Ctrl is listened for alone.
        assert_eq!(
            crate::keyboard_shortcuts::keys_on(PROMPT_RAIL_KEYS, "darwin", true),
            "Ctrl+Option+Up and Ctrl+Option+Down"
        );
    }

    // apps/desktop/src/renderer/src/a-long-conversation-has-a-rail-of-your-messages.test.tsx:85
    // case: takes the hover line from that message
    #[test]
    fn takes_hover_line_from_message() {
        assert_eq!(
            prompt_rail_line("Where does the prompt rail sit?\nThe rest is underneath."),
            "Where does the prompt rail sit?"
        );
        assert_eq!(
            prompt_rail_line("**How far apart** are the marks?"),
            "How far apart are the marks?"
        );
        assert_eq!(
            prompt_rail_line("  \nWhat does a hover say?"),
            "What does a hover say?"
        );
        assert_eq!(
            prompt_rail_line("[the notes](notes.md) are the point"),
            "the notes are the point"
        );
        let long = "Where does a click land when the first line keeps going well past what a hover should show";
        let shortened = prompt_rail_line(long);
        assert!(shortened.ends_with('…'));
        assert!(shortened.chars().count() <= 72);

        // Electron's Thread fixture: five actual native rail marks, labelled by the person's words.
        let mut state = State::default();
        state.prompt_rail.viewport_rect = [0.0, 0.0, 1000.0, 400.0];
        state.prompt_rail.column_rect = [0.0, 0.0, 900.0, 800.0];
        let mut rt = rune::Runtime::new(state, |s, _| {
            let items = [
                "Where does the prompt rail sit?", "How far apart are the marks?",
                "Which mark is the current one?", "What does a hover say?",
                "Does the rail stay off the words?",
            ].map(|words| ledger::Item::User(words.into()));
            view(s, &items, &Palette::new(true)).unwrap()
        }, (1100.0, 600.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        for (i, words) in [
            "Where does the prompt rail sit?", "How far apart are the marks?",
            "Which mark is the current one?", "What does a hover say?",
            "Does the rail stay off the words?",
        ].iter().enumerate() {
            let key = format!("prompt-rail-mark-{i}");
            assert!(rt.find(&key).is_some());
            let elements = rt.elements();
            let mark = elements.iter().find(|e| e.key.as_deref() == Some(key.as_str())).unwrap();
            assert_eq!(mark.label.as_deref(), Some(*words));
        }
        assert!(rt.find("prompt-rail-mark-5").is_none());
    }
}

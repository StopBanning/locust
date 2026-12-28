//! The buddy is left open for days, so nothing a day brings may end it: whatever Claude Code sends, in any order, at any
//! time, with a hand on the pet or not. A panic here is the app closing by itself.
use super::*;
use locust_core::buddy::settings::Corner;
use serde_json::json;

const T0: u64 = 1_800_000_000_000;

/// The same numbers for the same seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.roll(all.len() as u64) as usize]
    }
}

const EVENTS: [&str; 17] = [
    "SessionStart", "SessionEnd", "UserPromptSubmit", "PreToolUse", "PreToolUse", "PreToolUse", "PostToolUse", "PostToolUse", "PostToolUseFailure",
    "PermissionRequest", "PermissionDenied", "Notification", "Stop", "StopFailure", "Interrupt", "SubagentStart", "SubagentStop",
];
const TOOLS: [&str; 12] = ["Bash", "Edit", "Read", "WebFetch", "Agent", "Task", "AskUserQuestion", "ExitPlanMode", "mcp__chrome__click", "mcp__x__y", "", "\u{1f47b}\u{e9}"];
const WORDS: [&str; 6] = ["", "npm test", "caf\u{e9} \u{1f980}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} na\u{ef}ve", "line one\nline two\n\n\nline five", "\u{202e}right to left \u{5d0}\u{5d1}", "a-very-long-word-with-no-break-in-it-a-very-long-word-with-no-break-in-it-a-very-long-word-with-no-break-in-it-a-very-long-word"];

fn hook(dice: &mut Dice) -> Value {
    let event = if dice.roll(20) == 0 { dice.of(&["PreCompact", "PostCompact", "Nonsense"]) } else { dice.of(&EVENTS) };
    let words = dice.of(&WORDS);
    let mut body = json!({
        "hook_event_name": event, "session_id": format!("s{}", dice.roll(4)), "cwd": dice.of(&["/w/now-coding", "/", "", "/w/caf\u{e9}"]),
        "tool_name": dice.of(&TOOLS), "tool_use_id": format!("t{}", dice.roll(6)), "prompt": words, "message": words, "last_assistant_message": words,
        "notification_type": dice.of(&["permission_prompt", "idle_prompt", ""]),
        "tool_input": { "command": words, "file_path": words, "description": words, "plan": words, "subagent_type": "Explore",
            "questions": [{ "question": words, "header": words, "multiSelect": dice.roll(2) == 0,
                "options": (0..dice.roll(6)).map(|n| json!({ "label": format!("{words}{n}"), "description": words })).collect::<Vec<_>>() }] },
        "tool_response": { "status": dice.of(&["async_launched", "completed"]), "agentId": format!("h{}", dice.roll(80)), "description": words },
    });
    let fields = body.as_object_mut().unwrap();
    if dice.roll(3) == 0 {
        fields.insert("agent_id".into(), json!(format!("h{}", dice.roll(80))));
        fields.insert("agent_type".into(), json!(words));
    }
    if dice.roll(2) == 0 {
        let tasks: Vec<_> = (0..dice.roll(4)).map(|_| json!({ "id": format!("h{}", dice.roll(80)), "type": "subagent", "status": "running", "agent_type": words })).collect();
        fields.insert("background_tasks".into(), json!(tasks));
    }
    // Any field may be missing.
    if dice.roll(6) == 0 {
        let gone = fields.keys().nth(dice.roll(fields.len() as u64) as usize).cloned().unwrap();
        fields.remove(&gone);
    }
    body
}

/// A pet from the library, drawn from its sheet.
const INSTALLED: &str = "installed";

fn installed() -> PetSheet {
    let images = ImageCache::new(Arc::new(|| {}));
    let cells = (0..11).flat_map(|row| (0..24).map(move |column| (row, column))).map(|at| (at, images.rgba(4, 4, vec![200; 64]))).collect();
    PetSheet::Ready { cells, rows: 11, tweens: 3 }
}

/// 28 Dec: the buddy closed by itself, twice in one night. A helper that is done shrinks to nothing, and an installed
/// pet's picture could not be fitted into a box less than a pixel wide.
#[test]
fn an_installed_pets_helper_shrinks_away_to_nothing() {
    use locust_core::buddy::desk::LEAVES_MS;
    let mut s = State::new(BuddySettings::default());
    s.sheet = installed();
    let hear = |s: &mut State, event: &str, now: u64| {
        let body = json!({ "session_id": "a", "cwd": "/w", "hook_event_name": event, "agent_id": "h", "agent_type": "Explore" });
        on_event(s, body, None, &Moment { now_ms: now, minute_of_day: 720, front_app: None, owner_app: None });
    };
    on_event(&mut s, json!({ "session_id": "a", "cwd": "/w", "hook_event_name": "UserPromptSubmit" }), None, &Moment { now_ms: T0, minute_of_day: 720, front_app: None, owner_app: None });
    hear(&mut s, "SubagentStart", T0);
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), (400.0, 300.0), rune::Env::new(true, 1.0));
    let mut tx = Tx::default();
    let gone = T0 + 10_000;
    let mut smallest = f32::MAX;
    for now in (T0..T0 + 300).chain(gone..gone + LEAVES_MS + 100) {
        if now == gone {
            hear(&mut rt.state, "SubagentStop", now);
        }
        poll_at(&mut rt.state, now, (now - T0) as f64 / 1_000.0, &mut tx);
        if let Some(mini) = rt.state.desk_now().and_then(|desk| desk.minis.first().map(|mini| mini.size)) {
            smallest = smallest.min(mini);
        }
        rt.update(|_, _| {});
        rt.frame(0.001);
    }
    assert!(smallest < 0.02, "it was drawn less than a pixel wide: {smallest}");
}

/// One night of `steps` moments with one buddy.
fn night(seed: u64, pet: Option<&str>, ascii: bool, steps: u32) {
    let mut dice = Dice(seed);
    let settings = BuddySettings { pet: pet.map(|id| (crate::buddy_pixel::SOURCE.to_owned(), id.to_owned())), ascii, ..BuddySettings::default() };
    let mut s = State::new(settings);
    pet_changed(&mut s, None);
    if pet == Some(INSTALLED) {
        s.sheet = installed();
    }
    let mut tx = Tx::default();
    // Room for the clock to be put back.
    let mut now = T0 + 86_400_000;
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), (400.0, 600.0), rune::Env::new(true, 2.0));
    let mut waits = Vec::new();
    for _ in 0..steps {
        // Mostly a frame or a moment; now and then hours; and the Mac's clock is put right, back or forth.
        now = match dice.roll(200) {
            0 => now + dice.roll(9 * 3_600_000),
            1 => now - dice.roll(5_000),
            2..60 => now + dice.roll(4_000),
            _ => now + 33,
        };
        let s = &mut rt.state;
        match dice.roll(12) {
            0..5 => {
                let body = hook(&mut dice);
                let at = Moment { now_ms: now, minute_of_day: dice.roll(1_440) as u16, front_app: None, owner_app: None };
                let answer = (dice.roll(2) == 0).then(|| {
                    let (answer, reply) = Answer::channel();
                    waits.push(reply);
                    answer
                });
                on_event_held(s, body, None, &at, answer);
            }
            5 => pet_clicked_at(s, now),
            6 if s.drag.is_none() => pet_drag_began(s, (20.0, 20.0), (dice.roll(3_000) as f32 - 1_500.0, dice.roll(1_000) as f32)),
            6 => pet_drag_ended(s, dice.roll(2) == 0, None),
            7 if s.drag.is_some() => pet_drag_moved(s, (dice.roll(3_000) as f32 - 1_500.0, dice.roll(1_000) as f32)),
            7 => bubble_pressed(s),
            8 => {
                if let Some(key) = s.holds.first().map(|held| held.key.clone()) {
                    answer_pressed(s, &key, Choice::Allow);
                }
            }
            9 => {
                s.settings.corner = dice.of(&[Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft]);
                s.settings.desk = dice.roll(4) != 0;
                s.note_reduced_motion(dice.roll(5) == 0);
            }
            _ => {}
        }
        poll_at(s, now, (now - T0) as f64 / 1_000.0, &mut tx);
        if let Some(at) = next_wake_ms(s, now) {
            assert!(at >= now, "wakes in the past: {at} at {now}");
        }
        let _ = dot_menu_named(&s.board, &s.settings, None, &s.hooks, &s.chat_titles, &s.pets);
        let size = overlay_size(s);
        assert!(size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0, "{size:?}");
        let _ = placement_for(s, size);
        rt.set_viewport(size, 2.0);
        rt.update(|_, _| {});
        rt.frame(0.033);
        waits.truncate(50);
    }
}

fn nights(pet: Option<&str>, ascii: bool) {
    for seed in 1..=4 {
        night(seed * 7_919, pet, ascii, 1_500);
    }
}

#[test]
fn the_furry_ghost_does() {
    nights(None, false);
}

#[test]
fn a_pixel_buddy_does() {
    nights(Some("crab"), false);
}

#[test]
fn an_installed_pet_does() {
    nights(Some(INSTALLED), false);
}

#[test]
fn one_in_characters_does() {
    nights(None, true);
}

#[test]
fn every_buddy_does() {
    for choice in crate::buddy_pixel::choices() {
        for ascii in [false, true] {
            night(31, Some(&choice.id), ascii, 300);
        }
    }
}

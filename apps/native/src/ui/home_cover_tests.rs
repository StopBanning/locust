//! Home drawing its cover to the column and fitting itself to the pane, headless at the window sizes the Electron tests
//! name: `the-home-screen-is-the-cover.test.tsx`, `the-cover-grows-into-spare-height.test.tsx` (the drawn cases),
//! `home-fits-one-screen.test.tsx`, and the drawn half of `home-fits-two-rows-of-teammates` and
//! `home-holds-still-when-tight-spacing-shrinks-it`. The pure rules are in core/src/home_cover_tests.rs and
//! core/src/cover_script_tests.rs. Measured on the drawn frame; no window is opened.
use super::*;
use locust_core::agents::{Auth, Found, Probe};
use locust_core::home_cover::{cover_place, COVER_MACHINE, COVER_MAX_GROW, COVER_MIN_GROW, COVER_WIDTH};

fn ready_agent(id: &str, name: &str) -> Found {
    Found { id: id.into(), display_name: name.into(), installed: true, version: Some("1.0.0".into()), auth: Auth::Authenticated, ready: true,
        status: Probe::Ready, unsupported_note: None, through_cli: false, checking: false }
}

fn agents() -> Vec<Found> {
    vec![ready_agent("codex", "Codex CLI"), ready_agent("claude", "Claude Code")]
}

/// Home drawn at a window, and given frames enough for its measure to settle.
fn drawn(s: State, size: (f32, f32)) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), size, rune::Env::new(true, 1.0));
    // Long frames: the measure settles in a few, and Rune's springs carry a size change over a few hundred ms.
    for _ in 0..16 {
        rt.frame(0.25);
    }
    rt
}

fn rect(rt: &rune::Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"))
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5 && inner[1] >= outer[1] - 0.5 && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5 && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

fn cast() -> Vec<CoverDrawn> {
    DRAWN_COVER.with(|d| d.borrow().clone())
}

/// A first run with the agents answered: the cover is on.
fn on() -> State {
    let mut s = State::default();
    s.settings_panel.agents = Some(agents());
    s
}

// --- the-home-screen-is-the-cover.test.tsx: what the home screen draws

#[test]
fn has_the_lockup_and_under_it_the_claim_both_on_the_machines_glass() {
    let rt = drawn(on(), (1215.0, 1600.0));
    let glass = rect(&rt, "home-cover-glass");
    let lockup = rect(&rt, "home-cover-lockup");
    let claim = rect(&rt, "home-cover-line");
    assert!(inside(glass, lockup) && inside(glass, claim), "glass {glass:?}, lockup {lockup:?}, claim {claim:?}");
    assert!(lockup[1] + lockup[3] <= claim[1] + 0.5, "the claim is under the lockup: {lockup:?} {claim:?}");
    let all = rt.elements();
    let line = all.iter().find(|e| e.key.as_deref() == Some("home-cover-line")).and_then(|e| e.text.clone());
    assert_eq!(line.as_deref(), Some(COVER_CLAIM.to_uppercase().as_str()));
    // Under the tube's scanlines, like the boot screen's: the scan layer covers the glass and is drawn after the lockup.
    let scan = rect(&rt, "home-cover-scan");
    assert!(inside(scan, lockup) && inside(scan, claim), "scan {scan:?}");
    let at = |key: &str| all.iter().position(|e| e.key.as_deref() == Some(key)).unwrap();
    assert!(at("home-cover-scan") > at("home-cover-lockup") && at("home-cover-scan") > at("home-cover-line"));
}

#[test]
fn has_the_three_teammates_on_the_machine_in_the_cover_order_a_ghost_prompt_a_locust() {
    let rt = drawn(on(), (1215.0, 1600.0));
    let drawn = cast();
    assert_eq!(drawn.iter().map(|d| d.key).collect::<Vec<_>>(), ["wren", "atlas", "sable"]);
    assert_eq!(drawn.iter().map(|d| d.bot).collect::<Vec<_>>(), ["ghost", "prompt", "critter"]);
    assert_eq!(drawn.iter().map(|d| d.state).collect::<Vec<_>>(), ["default", "default", "sleeping"]);
    // Each in its own part from the first frame: thinking, typing, asleep.
    assert_eq!(drawn.iter().map(|d| d.beat).collect::<Vec<_>>(), ["thinking", "typing", "asleep"]);
    // They stand on the machine's top edge, left to right.
    let machine = rect(&rt, "home-cover-machine");
    let k = cover_place(760.0, rt.state.home.fit.grow.unwrap_or(1.0)).drawn as f32;
    let mut last_x = f32::MIN;
    for key in ["wren", "atlas", "sable"] {
        let face = rect(&rt, &format!("home-cover-face-{key}"));
        assert!((face[1] + face[3] - machine[1]).abs() <= 18.0 * k + 1.0, "{key} {face:?} on {machine:?}");
        assert!(face[0] > last_x);
        last_x = face[0];
    }
}

#[test]
fn has_a_white_ghost_that_floats_and_clawd_asleep_0_583_the_hopper_was_jagged_in_plush() {
    let rt = drawn(on(), (1215.0, 1600.0));
    let drawn = cast();
    let ghost = drawn.iter().find(|d| d.bot == "ghost").unwrap();
    assert_eq!((ghost.hue, ghost.floating), (None, true));
    let sleeper = drawn.iter().find(|d| d.zzz).unwrap();
    assert_eq!((sleeper.bot, sleeper.hue), ("critter", Some("clay")));
    // The float is the renderer's own loop on the ghost, so it costs no view.
    let looping = |rt: &rune::Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("home-cover-bot-wren")) && e.loop_phase.is_some());
    assert!(looping(&rt), "the ghost floats once the cover is on");
    // Nothing floats before the agents have answered.
    let before = drawn_before();
    assert!(!looping(&before));
    assert!(cast().iter().all(|d| !d.floating));
}

fn drawn_before() -> rune::Runtime<State> {
    drawn(State::default(), (1215.0, 1600.0))
}

#[test]
fn wakes_the_teammates_with_the_lockup_still_and_unmarked_until_the_runtimes_answer() {
    let before = drawn_before();
    let still = cast();
    assert_eq!(still.iter().map(|d| d.state).collect::<Vec<_>>(), ["still", "still", "still"]);
    assert_eq!(still.iter().map(|d| d.beat).collect::<Vec<_>>(), ["still", "still", "still"]);
    assert!(before.find("home-cover-zzz").is_none());
    // Then the thinker and the worker play and the sleeper sleeps, its z's drifting: all three unmarked, no presence
    // dot and no waiting ring on a character (0.610).
    let after = drawn(on(), (1215.0, 1600.0));
    assert!(after.find("home-cover-zzz").is_some());
    let shown = cast();
    assert!(shown.iter().all(|d| d.state != "still"));
    let marks = after.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("presence") || k.contains("ring"))).count();
    assert_eq!(marks, 0);
    // The worker waits on you only in its waiting beat, not from the first frame.
    assert_ne!(shown[1].tone, locust_core::bot_spec::Phosphor::Amber);
}

#[test]
fn places_each_bot_on_the_cover_grid_at_the_starting_scale_in_whole_pixels() {
    // Grown to no room at all (a pane just tall enough), the ghost is 68 across at (213, -7) on the 760 card, as
    // Electron's server-rendered cover is at the starting scale.
    let mut s = on();
    s.home.fit.grow = Some(1.0);
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1215.0, 1600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let card = rect(&rt, "home-cover");
    let ghost = rect(&rt, "home-cover-face-wren");
    assert_eq!(card[2], 760.0);
    assert_eq!((ghost[0] - card[0], ghost[1] - card[1], ghost[2], ghost[3]), (213.0, -7.0, 68.0, 68.0));
    for e in rt.elements() {
        if e.key.as_deref().is_some_and(|k| k.starts_with("home-cover-face-")) {
            let on_card = [e.rect[0] - card[0], e.rect[1] - card[1], e.rect[2], e.rect[3]];
            assert!(on_card.iter().all(|v| (v - v.round()).abs() < 0.01), "{:?} {on_card:?}", e.key);
        }
    }
}

#[test]
fn is_decorative_apart_from_its_words_no_bot_answers_to_a_name() {
    let rt = drawn(on(), (1215.0, 1600.0));
    let bots: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("home-cover-bot-"))).collect();
    assert_eq!(bots.len(), 3);
    assert!(bots.iter().all(|b| b.label.is_none()));
    let tree = rt.accessibility_json().to_string();
    assert!(!tree.contains("home-cover-bot-"), "a bot reached the accessibility tree");
    assert!(tree.contains("Locust. "), "the words are named");
}

fn mates(s: &mut State, list: &[(&str, &str, bool)]) {
    crate::team_scene(s);
    s.teammates.truncate(list.len());
    let mut owners = serde_json::Map::new();
    for (mate, (id, name, busy)) in s.teammates.iter_mut().zip(list) {
        mate.id = (*id).into();
        mate.name = (*name).into();
        mate.busy = *busy;
        mate.runtime = Some("codex".into());
        owners.insert(format!("m_{id}"), serde_json::json!(id));
    }
    s.people_panel.team = serde_json::json!({ "missionOwners": owners });
}

fn glass_line(rt: &rune::Runtime<State>) -> String {
    rt.elements().iter().find(|e| e.key.as_deref() == Some("home-cover-line")).and_then(|e| e.text.clone()).unwrap()
}

#[test]
fn says_who_is_working_in_place_of_the_claim_and_the_claim_when_nothing_runs() {
    let mut s = on();
    mates(&mut s, &[("tm_codex", "Codex", true), ("tm_casper", "Casper", true)]);
    s.home.waiting_for.insert("m_tm_casper".into(), "A decision".into());
    let working = drawn(s, (1215.0, 1600.0));
    assert_eq!(glass_line(&working), "CASPER WAITING ON YOU · CODEX WORKING");
    assert!(!crate::scout_cards::tests::collect_rt_text(&working).contains(&COVER_CLAIM.to_uppercase()));
    let mut s = on();
    mates(&mut s, &[("tm_codex", "Codex", false)]);
    assert_eq!(glass_line(&drawn(s, (1215.0, 1600.0))), COVER_CLAIM.to_uppercase());
}

#[test]
fn the_parts_move_on_with_the_clock_and_hold_still_with_reduced_motion() {
    let mut s = on();
    s.home.cover_clock = locust_core::cover_script::CoverClock::at(6.6);
    let _rt = drawn(s, (1215.0, 1600.0));
    assert_eq!(cast()[1].beat, "done", "6.6 s in, the worker has finished");
    assert_eq!(cast()[1].tone, locust_core::bot_spec::Phosphor::Green);
    let mut s = on();
    s.home.cover_clock = locust_core::cover_script::CoverClock::at(6.6);
    s.reduced_motion.set(true);
    let _rt = drawn(s, (1215.0, 1600.0));
    assert_eq!(cast()[1].beat, "typing", "reduced motion holds each at its first beat");
}

#[test]
fn the_parts_clock_runs_once_the_cover_is_on_and_not_before() {
    let on_home = |mut s: State| {
        crate::pages::show(&mut s, crate::pages::Page::Home);
        drawn(s, (1215.0, 1600.0))
    };
    let before = on_home(State::default());
    assert_eq!(before.state.home.cover_clock.elapsed(cover_now() + 60.0), 0.0, "no clock before the agents answer");
    let after = on_home(on());
    let now = cover_now();
    assert!(after.state.home.cover_clock.elapsed(now + 1.0) > after.state.home.cover_clock.elapsed(now), "the clock runs");
}

// --- the-cover-grows-into-spare-height.test.tsx: the grown drawing, as Home measures its room

fn machine_on_card(rt: &rune::Runtime<State>) -> ([f32; 4], [f32; 4]) {
    (rect(rt, "home-cover-machine"), rect(rt, "home-cover"))
}

#[test]
fn stays_centred_on_its_card_at_its_own_size_and_grown() {
    let mut grows = Vec::new();
    for height in [900.0, 1100.0, 1300.0, 2400.0] {
        let rt = drawn(on(), (1215.0, height));
        let (m, card) = machine_on_card(&rt);
        let left = m[0] - card[0];
        assert!((left - (card[2] - m[2]) / 2.0).abs() <= 1.0, "at {height}: machine {m:?} on {card:?}");
        grows.push(rt.state.home.fit.grow.unwrap());
    }
    assert!(grows.windows(2).all(|w| w[1] >= w[0]), "a taller window grows it more: {grows:?}");
    assert_eq!(*grows.last().unwrap(), COVER_MAX_GROW, "{grows:?}");
}

/// A Home with six teammates, which is taller than its pane at the heights below.
fn crowded() -> State {
    let mut s = on();
    crate::team_scene(&mut s);
    let more: Vec<_> = s.teammates.iter().cloned().map(|mut m| {
        m.id = format!("{}-2", m.id);
        m.name = format!("{} Two", m.name);
        m
    }).collect();
    s.teammates.extend(more);
    s
}

#[test]
fn draws_smaller_when_the_page_gives_less_than_it_needs_and_no_smaller_than_the_floor() {
    let own = cover_place(760.0, 1.0).machine.width as f32;
    let rt = drawn(crowded(), (1215.0, 500.0));
    let (m, card) = machine_on_card(&rt);
    assert!(rt.state.home.fit.grow.unwrap() < 1.0, "{:?}", rt.state.home.fit);
    assert_eq!(m[2], (own as f64 * COVER_MIN_GROW).round() as f32, "the floor: {m:?}");
    assert!(((m[0] - card[0]) - (card[2] - m[2]) / 2.0).abs() <= 1.0);
}

#[test]
fn the_cover_takes_the_spare_height_and_leaves_only_the_air() {
    // Grown, the page is the pane less the air kept above the cover (cover_room_for), plus the 10% the measure counts
    // the cover over what Home draws (COVER_HOME_SCALE). A measure that read the cover as one of the other sections
    // would leave its whole footprint again as empty space.
    let mut checked = 0;
    for height in (700..=1800).step_by(20) {
        let mut s = on();
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let rt = drawn(s, (1215.0, height as f32));
        let fit = rt.state.home.fit;
        let grow = fit.grow.unwrap();
        if grow <= 1.0 || grow >= COVER_MAX_GROW || fit.tight {
            continue;
        }
        let (pane, column) = (fit.pane_height.unwrap(), fit.column.unwrap().0);
        let (pad, _) = locust_core::home_cover::home_spacing(false);
        let air = 48.0_f64.max((pane - 2.0 * pad) * 0.1);
        let base = (locust_core::home_cover::COVER_HEIGHT + locust_core::home_cover::COVER_REACH) * locust_core::home_cover::cover_scale(760.0);
        let left = pane - column;
        assert!(left >= air - 2.0 && left <= air + 0.1 * base * grow + 4.0, "at {height}: {left:.0} left, air {air:.0}, grow {grow}");
        checked += 1;
    }
    assert!(checked >= 2, "only {checked} heights grew without reaching the cap");
}

#[test]
fn keeps_clear_of_the_card_edges_at_its_largest() {
    let rt = drawn(on(), (1215.0, 2400.0));
    let (m, card) = machine_on_card(&rt);
    assert!(m[0] > card[0] && m[0] + m[2] < card[0] + card[2], "machine {m:?} on {card:?}");
    assert!(f64::from(m[2]) > COVER_MACHINE.width * (760.0 / COVER_WIDTH));
}

// --- home-fits-one-screen.test.tsx (0.799): cover, accounts, team, starters

fn top_of(rt: &rune::Runtime<State>, hit: impl Fn(&rune::ElementInfo) -> bool) -> Option<f32> {
    rt.elements().iter().find(|e| hit(e)).map(|e| e.rect[1])
}

#[test]
fn puts_the_accounts_between_the_cover_and_the_team_and_the_starters_after_the_team() {
    let mut s = on();
    crate::team_scene(&mut s);
    // home-fits-one-screen.test.tsx:27–43 renders actual Home with ready agents, not a Conversation state.
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let rt = drawn(s, (1215.0, 4000.0));
    let cover = rect(&rt, "home-cover")[1];
    let accounts = rect(&rt, "home-agents")[1];
    let team = top_of(&rt, |e| e.text.as_deref() == Some(crate::starters::YOUR_TEAM)).expect("the team");
    let starters = rt.elements().iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("starter-"))).map(|e| e.rect[1]).expect("the starters");
    assert!(cover < accounts && accounts < team && team < starters, "cover {cover}, accounts {accounts}, team {team}, starters {starters}");
}

#[test]
fn keeps_the_order_it_had_before_there_is_a_team_what_to_add_first_the_accounts_after() {
    let rt = drawn(on(), (1215.0, 4000.0));
    let cover = rect(&rt, "home-cover")[1];
    let accounts = rect(&rt, "home-agents")[1];
    let templates = top_of(&rt, |e| e.text.as_deref() == Some(crate::starters::START_WITH_A_TEAM)).expect("the templates");
    assert!(cover < templates && templates < accounts, "cover {cover}, templates {templates}, accounts {accounts}");
}

fn watching_scout(looking: bool, last_look: Option<&str>) -> State {
    use locust_core::scout::types::{ScoutSettings, ScoutState};
    let mut s = on();
    crate::team_scene(&mut s);
    for mate in &mut s.teammates {
        if mate.id == "scout" {
            mate.role = "Keeps watch".into();
        }
    }
    s.scout.now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-10-19T08:00:00.000Z").unwrap().timestamp_millis());
    s.scout.looking = looking;
    s.scout.state = Some(ScoutState {
        settings: ScoutSettings { on: true, teammate_id: Some("scout".into()), ..ScoutSettings::default() },
        cards: Vec::new(),
        look_ids: Vec::new(),
        last_look_at: last_look.map(str::to_owned),
        model_said: None,
        today: None,
        notes: Vec::new(),
    });
    s
}

fn description(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key {
            return Some(node);
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key).and_then(|n| n["description"].as_str().map(str::to_owned))
}

#[test]
fn draws_scouts_quiet_watch_on_its_own_card_with_look_now_as_the_eye_there() {
    let rt = drawn(watching_scout(false, Some("2026-10-19T07:59:00.000Z")), (1215.0, 4000.0));
    let card = rect(&rt, "home-card-scout");
    let line = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Looked 1 min ago · all clear")).expect("the watch line");
    assert!(inside(card, line.rect), "on Scout's own card: {card:?} {:?}", line.rect);
    let eye = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("scout-look-now")).expect("the eye");
    assert_eq!(eye.label.as_deref(), Some("Scout: look now"));
    // Its role is still its card's hover; the other cards are as they were.
    assert_eq!(description(&rt, "home-card-watch").as_deref(), Some("Keeps watch"));
    let shown = crate::scout_cards::tests::collect_rt_text(&rt);
    assert!(shown.contains("Code & Migrations"), "{shown}");
    assert!(!shown.contains("Scout keeps watch") && !shown.contains("Scout is watching"), "{shown}");
}

#[test]
fn says_looking_while_a_look_is_out_and_a_first_look_on_its_way_before_any() {
    let looking = drawn(watching_scout(true, Some("2026-10-19T07:59:00.000Z")), (1215.0, 4000.0));
    assert!(crate::scout_cards::tests::collect_rt_text(&looking).contains("Looking…"));
    let first = drawn(watching_scout(false, None), (1215.0, 4000.0));
    assert!(crate::scout_cards::tests::collect_rt_text(&first).contains("First look on its way"));
}

// --- home-fits-two-rows-of-teammates / home-holds-still-when-tight-spacing-shrinks-it, drawn: Home decides from its
// own measure, tightens when short, and holds still.

/// Every frame's decision at a window, after the first few frames' measure.
fn decisions(s: State, size: (f32, f32), frames: usize) -> Vec<(bool, f64)> {
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), size, rune::Env::new(true, 1.0));
    (0..frames).map(|_| {
        rt.frame(0.1);
        (rt.state.home.fit.tight, rt.state.home.fit.grow.unwrap_or(f64::NAN))
    }).collect()
}

#[test]
fn a_short_home_tightens_its_spacing_and_draws_the_cover_at_its_floor() {
    let rt = drawn(crowded(), (1209.0, 500.0));
    assert!(rt.state.home.fit.tight, "{:?}", rt.state.home.fit);
    let pane = rect(&rt, "home-pane");
    let card = rect(&rt, "home-cover");
    // The tight spacing is drawn: the column starts 12 below the pane's top, not 32 (its sections come first).
    let top = rect(&rt, "home-sections")[1];
    assert!((top - pane[1] - 12.0).abs() <= 1.0, "pane {pane:?}, sections at {top}");
    assert!(card[3] > 0.0);
    let roomy = drawn(on(), (1209.0, 2400.0));
    assert!(!roomy.state.home.fit.tight, "room to spare stays loose");
}

#[test]
fn home_holds_still_at_every_height_once_it_has_measured() {
    for height in (420..=1500).step_by(40) {
        for s in [crowded(), on()] {
            let seen = decisions(s, (1209.0, height as f32), 16);
            let settled = &seen[6..];
            assert!(settled.windows(2).all(|w| w[0] == w[1]), "at {height} it flicked: {seen:?}");
        }
    }
}

/// Home inside the whole window, beside the sidebar and under the title bar, as a person sees it.
fn in_window(mut s: State, size: (f32, f32)) -> rune::Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = rune::Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    for _ in 0..16 {
        rt.frame(0.25);
    }
    rt
}

#[test]
fn in_the_window_a_home_with_room_grows_its_cover_and_stays_loose() {
    // In the window the scroll pane stretches its content to its own height; Home measures its sections, not that.
    let rt = in_window(on(), (1215.0, 1400.0));
    let fit = rt.state.home.fit;
    let (pane, column) = (fit.pane_height.expect("measured the pane"), fit.column.expect("measured the column").0);
    assert!(column < pane - 20.0, "the page's own height, not the pane's: {column} in {pane}");
    assert!(!fit.tight && fit.grow.unwrap() > 1.0, "{fit:?}");
    // And a crowded Home in a short window still tightens there, and scrolls in the window rather than past it.
    // HomeCover.tsx:182-186: the floor is `min(COVER_MIN_GROW, smallest / footprint)`, so a column wider than the
    // narrowest one has a floor under COVER_MIN_GROW (0.85 held only at the narrowest column).
    let short = in_window(crowded(), (1215.0, 700.0)).state.home.fit;
    let footprint = (locust_core::home_cover::COVER_HEIGHT + locust_core::home_cover::COVER_REACH) * locust_core::home_cover::cover_scale(short.card_width.expect("measured the card"));
    assert!(short.tight && short.grow == Some(locust_core::home_cover::cover_floor(footprint)), "{short:?}");
}

// Colin, 2 Dec: the claim was missing from the Rust cover. At the 10.5px floor it is wider than any glass Home draws,
// so the honest 24px rule hid it at every size; it is now set at its floor size, its spacing taken in.
#[test]
fn the_claim_shows_on_the_glass_at_every_window_inside_a_clean_margin() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let draw_claim = |width| {
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut s = on();
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let mut rt = rune::Runtime::with_text(s, |s, _| home_view(s, &Palette::new(true)),
            (width, 900.0), rune::Env::new(true, 1.0), fonts);
        for _ in 0..16 {
            rt.frame(0.25);
        }
        rt
    };
    // HomeCover.tsx:598–612 measures the actual available glass, not a viewport
    // breakpoint. With the shipped face the claim fits at 700pt, so measure the
    // hidden state on a truly smaller pane as well as the original 700pt pane.
    let narrow = draw_claim(480.0);
    let line = narrow.elements().into_iter().find(|e| e.key.as_deref() == Some("home-cover-line")).expect("still measured");
    assert!(line.text_color.is_some_and(|c| c.a == 0.0), "steps aside on a glass too narrow for it: {:?}", line.text_color);
    for w in [700.0f32, 800.0, 900.0, 1000.0, 1205.0, 1400.0] {
        let rt = draw_claim(w);
        let glass = rect(&rt, "home-cover-glass");
        let line = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("home-cover-line")).expect("the claim");
        let claim = line.rect;
        assert!(line.text_color.is_some_and(|c| c.a > 0.5), "the claim is shown at {w}: {:?}", line.text_color);
        let k = cover_place(rt.state.home.fit.card_width.unwrap_or(0.0), rt.state.home.fit.grow.unwrap_or(1.0)).drawn as f32;
        let inset = locust_core::home_cover::CLAIM_INSET as f32 * k - 1.0;
        assert!(claim[0] >= glass[0] + inset && claim[0] + claim[2] <= glass[0] + glass[2] - inset,
            "inside the glass with {inset} each side at {w}: glass {glass:?}, claim {claim:?}");
    }
}

// Colin, 2 Dec: the cover's bots looked redrawn (fuzzy outline and tufts under Plush); Electron draws them in the same
// material as every other face (Bot.tsx: "one material from the sidebar to the cover").
#[test]
fn the_cover_bots_stand_on_their_lit_bodies_in_the_plush_when_it_is_on() {
    for plush in [false, true] {
        COVER_LIT_BODIES.with(|d| d.borrow_mut().clear());
        COVER_FACE_SHAPES.with(|d| d.borrow_mut().clear());
        let mut s = on();
        s.settings_panel.settings.plush = plush;
        let rt = drawn(s, (1205.0, 900.0));
        // Each bot is the lit body's picture with the face over it, not one vector canvas.
        let all = rt.elements();
        for key in ["wren", "atlas", "sable"] {
            let at = all.iter().position(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&format!("home-cover-bot-{key}-")))).expect("the bot");
            let layers = all.iter().filter(|e| e.parent == Some(at)).count();
            assert_eq!(layers, 2, "{key}: its lit body and its face over it");
        }
        let drawn = COVER_LIT_BODIES.with(|d| d.borrow().clone());
        for key in ["wren", "atlas", "sable"] {
            assert!(drawn.contains(&(key, plush)), "{key} on a lit body, plush {plush}: {drawn:?}");
        }
        // Over the lit body only the face is drawn: the vector bot (draw_bot_shape) would paint a second body on top.
        let faces = COVER_FACE_SHAPES.with(|d| d.borrow().clone());
        for key in ["wren", "atlas", "sable"] {
            assert!(faces.contains(&(key, true)), "{key} draws its face shape alone: {faces:?}");
        }
    }
}

// Existing four pure Electron cases remain in core/src/home_cover_tests.rs.
// This is the measured outcome named at home-fits-two-rows-of-teammates.test.ts:8–20,28–30,
// through FirstLaunch.tsx:646–657,868–877,958–987 and shell.css:6503–6524,23992–24011.
// case: then fits: tight spacing saves enough with the cover at its floor
#[test]
fn at_1209_by_782_two_rows_and_the_folded_home_fit_above_the_real_composer() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = crowded();
            s.browser.initialized = true;
            s.appearance = Some(dark);
            s.scene_live_now_ms = Some(1_700_000_000_000);
            s.home.folder_path = Some("/fixture/Locust".into());
            s.recent.push(locust_core::engine::ConversationRow {
                id: "mission_1".into(), teammate: s.teammates[0].id.clone(), title: "Previous conversation".into(),
                started_by: "the person".into(), state: "completed".into(), updated: "2026-12-01T10:00:00Z".into(),
            });
            for mate in &mut s.teammates { mate.busy = false; }
            crate::pages::show(&mut s, crate::pages::Page::Home);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let ids: Vec<_> = s.teammates.iter().map(|m| m.id.clone()).collect();
            let mut rt = rune::Runtime::with_text(s, crate::view, (1209.0, 782.0), rune::Env::new(dark, 1.0), fonts);
            for _ in 0..16 { rt.frame(0.25); }

            assert!(rt.state.home.short_window.get(), "the whole app window meets Electron's 860px query");
            let pane = rect(&rt, "home-pane");
            let sections = rect(&rt, "home-sections");
            let cover = rect(&rt, "home-cover");
            let unscaled = cover_place(rt.state.home.fit.card_width.unwrap(), rt.state.home.fit.grow.unwrap());
            assert!((f64::from(cover[3]) - 0.86 * unscaled.height).abs() <= 1.0, "the CSS cover fit returns layout height");
            let bottom = |r: [f32; 4]| r[1] + r[3];
            let head = rect(&rt, "home-starters-head");
            let list = rect(&rt, "home-starters");
            assert!((list[1] - bottom(head) - 4.0).abs() <= 0.5, "the starter heading and list share one section's 4px gap");
            let cards: Vec<_> = ids.iter().map(|id| rect(&rt, &format!("home-card-{id}"))).collect();
            assert!(cards.iter().all(|r| r[3] < 70.0), "short-height cards lose padding, not the role and model: {cards:?}");
            assert!(bottom(sections) <= bottom(pane) + 0.5, "Home sections fit: {sections:?} in {pane:?}");
            assert!(cards.iter().all(|c| inside(pane, *c)), "all six cards fit: {cards:?} in {pane:?}");
            assert!(cards[0..3].iter().all(|c| (c[1] - cards[0][1]).abs() <= 0.5));
            assert!(cards[3..6].iter().all(|c| (c[1] - cards[3][1]).abs() <= 0.5));
            assert!(cards[3][1] > cards[0][1] && (cards[0][0] - cards[3][0]).abs() <= 0.5);
            assert!(rt.find("home-card-role-codec").is_some() && rt.find("home-card-model-codec").is_some());
            assert!(rt.find("home-agents-folded").is_some(), "ready accounts fold to one line");
            assert!(rt.find("home-intro").is_none() && rt.find("home-folder-strip").is_none(), "returning Home keeps both absent");
            assert!(bottom(list) <= bottom(pane) + 0.5, "every starter fits above the composer");
            assert!(bottom(pane) <= rect(&rt, "composer-box")[1] + 0.5);
            // No scroll can move the already fully visible page.
            rt.wheel(pane[0] + pane[2] / 2.0, pane[1] + pane[3] / 2.0, 140.0);
            for _ in 0..12 { rt.frame(0.25); }
            assert_eq!(rect(&rt, "home-sections"), sections, "the fitted page has no scroll range");
        }
    }
}

// Electron af9822642 HomeCover.tsx:228–235,512–571; Bot.tsx:2212–2229,2259–2267,2316–2322,2384–2388.
// shell.css:5161–5165,5183–5249 positions the paint and holds the three z's under reduced motion.
// case: Home’s three ready bots keep their own faces and their sleeper’s settled pose
#[test]
fn the_mounted_home_cast_matches_terminal_faces_and_a_settled_sleeper() {
    for (terminal_faces, screens) in [(false, [false, true, false]), (true, [true; 3])] {
        let mut s = on();
        s.settings_panel.settings.terminal_faces = terminal_faces;
        s.reduced_motion.set(true);
        let mut window = drawn(s, (1215.0, 1600.0));
        let cast = cast();
        assert_eq!(
            cast.iter().map(|bot| (bot.key, bot.bot, bot.hue)).collect::<Vec<_>>(),
            [("wren", "ghost", None), ("atlas", "prompt", Some("blue")), ("sable", "critter", Some("clay"))],
            "the mounted Home cover has its three named, coloured bots"
        );
        for bot in &cast {
            let prefix = format!("home-cover-bot-{}-", bot.key);
            assert!(window.elements().iter().any(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&prefix))
                && !e.exiting && e.rect[2] > 0.0 && e.rect[3] > 0.0), "Home draws {} at a positive size", bot.key);
        }
        assert_eq!(cast.iter().map(|bot| bot.screen).collect::<Vec<_>>(), screens,
            "Prompt’s built-in screen stays; only the ghost and critter follow Terminal faces");
        assert_eq!(cast.iter().map(|bot| bot.eyes.is_some()).collect::<Vec<_>>(), screens,
            "code glyphs only on the screens");
        let sleeper = &cast[2];
        assert_eq!((sleeper.state, sleeper.beat, sleeper.zzz), ("sleeping", "asleep", true));
        assert_eq!((sleeper.pose.yaw, sleeper.pose.pitch, sleeper.pose.roll), (0.0, 0.0, 0.0),
            "the reduced-motion sleeper is drawn square-on at rest");
        assert_eq!(sleeper.pose.w, [0.0, 0.0, 1.0], "it is still a sleeping pose, not a default face");
        let zs = |window: &rune::Runtime<State>| window.elements().into_iter()
            .filter(|e| ["home-cover-z-0", "home-cover-z-1", "home-cover-z-2"]
                .iter().any(|key| e.key.as_deref() == Some(*key)) && !e.exiting)
            .filter_map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(zs(&window), ["z", "z", "z"], "the sleeper draws all three z’s");
        window.state.home.cover_sleeper.awake = true;
        window.invalidate();
        window.frame(0.0);
        assert!(zs(&window).is_empty(), "an awake critter has no sleeping z’s");
    }
}

// case: HomeCover.tsx:49–50,127,276,435–453,511–528; shell.css:23978–23985,7339–7354.
#[test]
fn mounted_home_gives_the_cover_cast_and_cards_their_electron_sizes() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const COVER: &str = include_str!("../../../desktop/src/renderer/src/components/HomeCover.tsx");
    let number = |src: &str, before: &str| {
        let rest = src.split_once(before).unwrap().1;
        rest.split(|c: char| !(c.is_ascii_digit() || c == '.')).next().unwrap().parse::<f64>().unwrap()
    };
    let face = number(COVER, "const FACE = ");
    let width = number(COVER, "COVER_WIDTH = ");
    let height = number(COVER, "COVER_HEIGHT = ");
    let home_scale = number(COVER, "COVER_HOME_SCALE = ");
    let short_fit = number(CSS, "--lc-cover-fit: ");
    let min_card = number(CSS.split_once("\n.lc-hometeam__card {").unwrap().1, "min-height: ");
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for short in [false, true] {
        let mut s = State::default();
        super::home_reference_scene(&mut s);
        s.browser.initialized = true;
        s.scene_live_now_ms = Some(1_700_000_000_000);
        if !short {
            // HomeTeam.tsx:154: without a fixed route there are two text rows,
            // so the CSS min-height actually binds, unlike a three-line card.
            s.teammates.retain(|mate| mate.id == "codec");
            s.teammates[0].runtime = None;
            s.teammates[0].model = None;
            s.selected = 0;
        }
        let window = if short { (1209.0, 782.0) } else { (1209.0, 1040.0) };
        let mut rt = rune::Runtime::new(s, crate::view, window, rune::Env::new(true, 1.0));
        for _ in 0..16 { rt.frame(0.25); }
        let [_, _, w, h] = rect(&rt, "home-cover");
        let round = |x: f64| (x * 1000.0).round() / 1000.0;
        let scale = round(f64::from(w.round()) / width);
        let grown = round(scale * rt.state.home.fit.grow.unwrap() * home_scale);
        let fit = if short { short_fit } else { 1.0 };
        assert!((f64::from(h) - height * grown * fit).abs() <= 1.0,
            "the mounted cover uses Electron’s own canvas and short-window scale");
        for key in ["wren", "atlas", "sable"] {
            let box_ = rect(&rt, &format!("home-cover-face-{key}"));
            // HomeCover rounds the local face size, then the CSS short-window rule transforms it.
            let expect = ((face * grown).round() * fit) as f32;
            // Rune reports layout on a 1/64-point grid.
            assert!(box_[2..].iter().all(|side| (side - expect).abs() <= 1.0 / 64.0),
                "{key}: {:?}, Electron's face square is {expect}", &box_[2..]);
        }
        let card = rect(&rt, "home-card-codec");
        if !short {
            assert!((f64::from(card[3]) - min_card).abs() <= 0.5, "roomy Home keeps Electron’s card height: {card:?}");
        }
    }
}

// Electron 3f8b2e0b2 HomeCover.tsx:227–235,541–560,564–569 and
// Bot.tsx:2212–2229,2251–2253,2272–2279,2335–2345: optional screens off
// leaves the rig's own eyes in its contrasting face ink, not a dark visor.
#[test]
fn the_cover_draws_bare_ghost_eyes_and_closed_critter_arcs_with_terminal_faces_off() {
    let bot = |shape: &rune::Shape, ink: Color, mark: &str| {
        let source = format!("{shape:?}");
        assert!(!source.contains(&format!("{:?}", rune::color::hex("#0e121ae8").unwrap())),
            "no dark visor on a bare face");
        // Rune's paint list is opaque; use the performed operations,
        // not the setting or the rig's screen flag as a proxy for paint.
        let needle = format!("color: {ink:?}");
        source.split(mark).skip(1).filter_map(|op| {
            let (points, style) = op.split_once("]], ").unwrap();
            if !style.split_once('}').unwrap().0.contains(needle.trim_end_matches('}')) { return None; }
            let xy: Vec<_> = points.split("], [").map(|point| {
                let (x, y) = point.trim_matches(['[', ']']).split_once(", ").unwrap();
                (x.parse::<f32>().unwrap(), y.parse::<f32>().unwrap())
            }).collect();
            let span = |at: fn(&(f32, f32)) -> f32| xy.iter().map(at).fold(f32::NEG_INFINITY, f32::max)
                - xy.iter().map(at).fold(f32::INFINITY, f32::min);
            let first = xy.first().unwrap().1;
            let last = xy.last().unwrap().1;
            let middle = xy[xy.len()/2].1;
            (xy.len() > 2).then_some((span(|p| p.0), span(|p| p.1), first + last - 2.0 * middle))
        }).collect::<Vec<_>>()
    };
    for dark in [true, false] {
        let mut s = on();
        s.appearance = Some(dark);
        s.settings_panel.settings.terminal_faces = false;
        s.reduced_motion.set(true);
        let mut rt = Box::new(rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(s.appearance.unwrap())),
            (1215.0, 900.0), rune::Env::new(dark, 1.0)));
        for _ in 0..16 { rt.frame(0.25); }
        let off = cast();
        let ghost = &off[0];
        let prompt = &off[1];
        let sleeper = &off[2];
        assert_eq!([ghost.key, prompt.key, sleeper.key], ["wren", "atlas", "sable"]);
        let ink = |one: &CoverDrawn| {
            use locust_core::bot_spec::{auto_ink, body_color_of, hue_hex};
            let body = body_color_of(one.bot, hue_hex(one.hue.unwrap_or(""), !dark));
            crate::look::bots::color_from_css(auto_ink(&body), 1.0)
        };
        let eyes = bot(&ghost.face_paint, ink(ghost), "Fill { points: [");
        assert_eq!(eyes.len(), 2, "the ghost paints two exposed rig pupils");
        assert!(eyes.iter().all(|&(wide, tall, _)| tall > wide * 1.1), "open, so taller than wide: {eyes:?}");
        let arcs = bot(&sleeper.face_paint, ink(sleeper), "Stroke { points: [");
        assert_eq!(arcs.len(), 2, "the sleeper paints two closed rig eyes");
        for (width, _, sag) in arcs {
            assert!(width > 1.0 && sag < -0.1, "each sleeper lid paints a short closed arc: {width}, {sag}");
        }
        assert!(sleeper.zzz && rt.find("home-cover-z-0").is_some(), "the cast still shows the sleeper's z's");
        rt.state.settings_panel.settings.terminal_faces = true;
        rt.invalidate();
        for _ in 0..4 { rt.frame(0.25); }
        let on = cast();
        assert_ne!(on[0].face_paint, ghost.face_paint);
        assert_eq!(on[1].face_paint, prompt.face_paint, "Prompt's built-in screen still paints when Terminal faces are off");
        assert_ne!(on[2].face_paint, sleeper.face_paint);
    }
}

// ScoutCards.tsx:210–218 and :239–246: both versions of the last-look
// receipt change once a minute, without input, and stop on navigation.
#[test]
fn job209_a_quiet_scouts_last_look_ticks_on_home_and_stops_when_home_leaves() {
    struct ResetWall;
    impl Drop for ResetWall {
        fn drop(&mut self) { LABEL_WALL_BASE.with(|clock| clock.set(None)); }
    }
    let _reset = ResetWall;
    let base = chrono::Utc::now().timestamp_millis();
    LABEL_WALL_BASE.with(|clock| clock.set(Some(base as f64 / 1000.0)));
    let last = chrono::DateTime::from_timestamp_millis(base - 60_000).unwrap().to_rfc3339();
    for named in [true, false] {
        let mut s = watching_scout(false, Some(&last));
        s.scout.now_ms = None;
        if !named { s.scout.state.as_mut().unwrap().settings.teammate_id = None; }
        for mate in &mut s.teammates { mate.busy = false; }
        s.window_focused = false;
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let mut rt = rune::Runtime::new(s, crate::view, (1219.0, 1400.0), rune::Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.poll = Some(crate::poll);
        for _ in 0..8 { rt.frame(0.0); }
        let key = if named { "home-card-watch" } else { "scout-watching-receipt" };
        let shown = |rt: &rune::Runtime<State>| rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone()).expect("the real receipt");
        let phrase = |minute| if named { format!("Looked {minute} min ago · all clear") } else { format!("looked {minute} min ago · nothing needs you") };
        assert_eq!(shown(&rt), phrase(1));
        let wake = rt.wake_deadline().expect("a quiet Home has a last-look timer");
        assert!((wake - 60.0).abs() < 0.001, "one minute: {wake}");
        rt.frame(59.999);
        assert_eq!(shown(&rt), phrase(1), "no early redraw of the last look");
        rt.frame(0.002);
        assert_eq!(shown(&rt), phrase(2), "the actual last-look receipt changed with no input");
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Board));
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.find(key).is_none(), "Home's receipt is no longer mounted");
        rt.frame(60.0); // a previous one-shot may still wake once
        assert_eq!(rt.wake_deadline(), None, "the unmounted receipt asks for no further minute wakes");
    }
}

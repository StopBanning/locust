//! HomeCover.tsx's cast, through the native Home view and its discovery update.
use super::*;
use rune::{Env, Runtime};

const HOME: &str = include_str!("../../../desktop/src/renderer/src/components/HomeCover.tsx");
const BOT: &str = include_str!("../../../desktop/src/renderer/src/components/Bot.tsx");
const SCRIPT: &str = include_str!("../../../desktop/src/renderer/src/coverScript.ts");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SHAPES: &str = include_str!("../../../desktop/src/renderer/src/locustBots.ts");

fn draw(ready: bool, terminal_faces: bool, focused: bool) -> Runtime<State> {
    let mut s = State::default();
    s.settings_panel.agents = ready.then(Vec::new);
    s.settings_panel.settings.terminal_faces = terminal_faces;
    s.window_focused = focused;
    Runtime::new(
        s,
        |s, _| home_view(s, &Palette::new(true)),
        (1215.0, 1600.0),
        Env::new(true, 1.0),
    )
}

fn cast() -> Vec<CoverDrawn> {
    DRAWN_COVER.with(|drawn| drawn.borrow().clone())
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    line.split([',', '{', '}'])
        .find_map(|part| part.trim().strip_prefix(&format!("{name}: ")))
        .unwrap()
        .trim_matches('\'')
}

fn number_after(source: &str, start: &str) -> f32 {
    source
        .split_once(start)
        .unwrap()
        .1
        .split(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

// case: has the three teammates on the machine, in the cover order: a ghost, Prompt, a Locust
#[test]
fn the_three_cover_bots_follow_electrons_cast_and_canvas() {
    let mut rt = draw(true, true, false);
    rt.frame(0.0);
    let source = HOME
        .split_once("export const COVER_CAST:")
        .unwrap()
        .1
        .split("\n]")
        .next()
        .unwrap();
    let members = source
        .lines()
        .filter(|line| line.trim_start().starts_with("{ key:"))
        .collect::<Vec<_>>();
    let bots = cast();
    assert_eq!(bots.len(), members.len());
    let ([left, top, _, _], _) = rt.presented("home-cover").unwrap();
    let canvas = number_after(HOME, "export const COVER_WIDTH = ");
    let scale = (number_after(HOME, "const FIRST_SCALE = ") / canvas * 1000.0).round() / 1000.0;
    let drawn =
        (scale * number_after(HOME, "export const COVER_HOME_SCALE = ") * 1000.0).round() / 1000.0;
    let origin = ((scale - drawn) * canvas / 2.0).round();
    let size = (number_after(HOME, "const FACE = ") * drawn).round();
    for (bot, member) in bots.iter().zip(members) {
        assert_eq!(
            (bot.key, bot.bot, bot.state),
            (
                field(member, "key"),
                field(member, "type"),
                field(member, "state")
            )
        );
        assert_eq!(
            bot.hue,
            member.contains("hue:").then(|| field(member, "hue"))
        );
        let x: f32 = field(member, "x").parse().unwrap();
        let y: f32 = field(member, "y").parse().unwrap();
        let ([bx, by, w, h], _) = rt
            .presented(&format!("home-cover-face-{}", bot.key))
            .unwrap();
        assert_eq!(
            [bx - left, by - top, w, h],
            [
                origin + (x * drawn).round(),
                (y * drawn).round(),
                size,
                size
            ]
        );
    }
}

// case: wakes the teammates with the lockup: still and unmarked until the runtimes answer
#[test]
fn discovery_can_finish_while_the_ghosts_float_is_paused() {
    let mut rt = draw(false, true, false);
    rt.frame(0.0);
    rt.update(|s, _| s.settings_panel.agents = Some(Vec::new()));
    for _ in 0..8 {
        rt.frame(0.1);
    }
    assert!(HOME.contains("ready && mate.floats === true"));
    let elements = rt.elements();
    let index = elements
        .iter()
        .position(|e| e.key.as_deref() == Some("home-cover-bot-wren-thinking"))
        .unwrap();
    assert_eq!(
        elements[index].opacity, 1.0,
        "paused float must leave its newly mounted ghost visible"
    );
    let layers = elements
        .iter()
        .filter(|e| e.parent == Some(index))
        .collect::<Vec<_>>();
    assert_eq!(layers.len(), 2);
    assert!(
        layers.iter().all(|e| e.opacity == 1.0),
        "both ghost layers must be visible"
    );
}

// case: Bot.tsx chooses a built-in screen or follows Terminal faces for a requested screen
#[test]
fn terminal_faces_changes_the_cover_glyphs_but_prompt_always_has_its_screen() {
    assert!(HOME.contains("\n                  screen\n"));
    assert!(
        BOT.contains("outlineOf(type).screen || (terminal && (screenChoice ?? screenSuits(type)))")
    );
    let prompt = SHAPES
        .split_once("  prompt: grown({")
        .unwrap()
        .1
        .split_once("\n  },")
        .unwrap()
        .0;
    assert!(prompt.contains("screen: true"));
    for enabled in [true, false] {
        let mut rt = draw(true, enabled, true);
        rt.frame(0.0);
        for bot in cast() {
            let screen = enabled || bot.bot == "prompt";
            assert_eq!(
                (bot.screen, bot.eyes.is_some()),
                (screen, screen),
                "{}",
                bot.key
            );
        }
    }
}

// case: Bot.tsx starts its rig in the selected state with the cast member's seed
#[test]
fn the_sleeping_cover_bot_starts_in_its_rigs_initial_pose() {
    use locust_core::bot_rig::{BotAvatarSim, BotAvatarState};
    let formula = HOME
        .split_once("seed={")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    let (seed, spacing) = formula.split_once(" + index * ").unwrap();
    let (seed, spacing): (f64, f64) = (seed.parse().unwrap(), spacing.parse().unwrap());
    assert!(BOT.contains("new BotAvatarSim(seed, state)"));
    let mut rt = draw(true, true, false);
    rt.frame(0.0);
    let bots = cast();
    for (index, bot) in bots.iter().enumerate() {
        let sim = BotAvatarSim::new(
            seed + spacing * index as f64,
            BotAvatarState::from_str(bot.state),
        );
        assert_eq!(bot.pose, sim.pose, "{}", bot.key);
    }
}

// case: has a white ghost that floats, and Claw'd asleep (0.583: the Hopper was jagged in Plush)
#[test]
fn the_sleeping_critter_has_closed_screen_eyes_and_three_zs() {
    let mut rt = draw(true, true, false);
    rt.frame(0.0);
    let bot = cast()
        .into_iter()
        .find(|bot| bot.zzz)
        .expect("the sleeping bot");
    let sleeping = SCRIPT
        .lines()
        .find(|line| line.starts_with("export const SLEEPING:"))
        .unwrap();
    let glyphs = sleeping
        .split_once("eyes: [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0
        .split(", ")
        .map(|s| s.trim_matches('\'').to_owned())
        .collect::<Vec<_>>();
    assert_eq!(bot.eyes.unwrap().as_slice(), glyphs);
    let word = HOME
        .split_once("<i>")
        .unwrap()
        .1
        .split_once("</i>")
        .unwrap()
        .0;
    assert!(SHELL.contains(".lc-cover__zzz i {"));
    let actual = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("home-cover-z-") && !k.ends_with("-glow"))
        })
        .filter_map(|e| e.text)
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        vec![word; HOME.matches(&format!("<i>{word}</i>")).count()]
    );
}

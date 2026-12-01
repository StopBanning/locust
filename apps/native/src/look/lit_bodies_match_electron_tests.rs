//! The lit bodies (bot-avatars' plastic and plush) against Electron's.

use super::BotDrawSpec;
use super::bot_body::{BodyFrame, draw_bot_body};
use crate::look::bot_stage::BotSnapshot;
use locust_core::bot_spec::{BotFace, Phosphor};

fn snap(plush: bool) -> BotSnapshot {
    BotSnapshot {
        pose: locust_core::bot_rig::rest_pose(locust_core::bot_rig::BotAvatarState::Default),
        eyes: None,
        tone: Phosphor::Cyan,
        flash: None,
        flash_progress: 1.0,
        power_on: None,
        shut: 0.0,
        lag_x: 0.0,
        lag_y: 0.0,
        hop: false,
        blinking: false,
        screen: false,
        plush,
        s_seconds: 0.0,
        hovered: false,
    }
}

fn body(shape: &str, hue: &str, size: f32, plush: bool) -> BodyFrame {
    let snap = snap(plush);
    draw_bot_body(
        &BotDrawSpec {
            shape,
            face: BotFace::Eyes,
            hue,
            size,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap,
        },
        2.0,
    )
}

/// Writes lit bodies over the window's dark ground to `LIT_BODY_DUMP` (a folder), to look at beside Electron's.
#[test]
#[ignore = "a picture to look at, not a check"]
fn dump_lit_bodies() {
    let Ok(dir) = std::env::var("LIT_BODY_DUMP") else {
        return;
    };
    let cells =
        std::env::var("LIT_BODY_CELLS").unwrap_or_else(|_| "ghost:pearl:160:plush".to_owned());
    for cell in cells.split(',') {
        let parts: Vec<&str> = cell.split(':').collect();
        let (shape, hue, size, plush) = (
            parts[0],
            parts[1],
            parts[2].parse::<f32>().expect("size"),
            parts[3] == "plush",
        );
        let started = std::time::Instant::now();
        let frame = body(shape, hue, size, plush);
        let first = started.elapsed();
        let again = std::time::Instant::now();
        let _ = body(shape, hue, size, plush);
        eprintln!(
            "{shape} {hue} {size} plush={plush}: {:?} lit and drawn in {first:?}, drawn again (warp only) in {:?}",
            frame,
            again.elapsed()
        );
        let mut rgba = Vec::with_capacity(frame.rgba.len());
        for p in frame.rgba.chunks(4) {
            let a = f32::from(p[3]) / 255.0;
            let bg: [u8; 3] = [0x12, 0x13, 0x16];
            for c in 0..3 {
                rgba.push((f32::from(p[c]) * a + f32::from(bg[c]) * (1.0 - a)).round() as u8);
            }
            rgba.push(255);
        }
        let name = format!(
            "{shape}-{hue}-{size}-{}",
            if plush { "plush" } else { "plastic" }
        );
        rune::render::write_png(
            &std::path::Path::new(&dir).join(format!("{name}.png")),
            frame.side,
            frame.side,
            &rgba,
        )
        .expect("write");
        rune::render::write_png(
            &std::path::Path::new(&dir).join(format!("{name}-raw.png")),
            frame.side,
            frame.side,
            &frame.rgba,
        )
        .expect("write");
    }
}

/// The plush pearl ghost with its screen face, laid out as a window would (`lit_bot`), rendered headless by Rune to
/// `LIT_GHOST_SNAP` (a PNG path) at scale 2: the port's half of the Electron | Rust side-by-side.
#[test]
#[ignore = "a picture to look at, not a check"]
fn snap_the_plush_ghost_with_its_screen_face() {
    let Ok(path) = std::env::var("LIT_GHOST_SNAP") else {
        return;
    };
    // `LIT_GHOST_CELL` ("shape:hue:size:plush|plastic"): another bot, framed as Electron's canvas frames it.
    let cell = std::env::var("LIT_GHOST_CELL").unwrap_or_else(|_| "ghost:pearl:160:plush".to_owned());
    let parts: Vec<&str> = cell.split(':').collect();
    let size: f32 = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(160.0);
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let cell = std::env::var("LIT_GHOST_CELL").unwrap_or_else(|_| "ghost:pearl:160:plush".to_owned());
        let parts: Vec<&str> = cell.split(':').collect();
        let shape: &'static str = Box::leak(parts[0].to_owned().into_boxed_str());
        let hue: &'static str = Box::leak(parts[1].to_owned().into_boxed_str());
        let size: f32 = parts[2].parse().expect("a size");
        let plush = parts[3] == "plush";
        let mut snap = super::still_snapshot(true, plush);
        // `LIT_GHOST_EYES` ("o,o"): another pair of glyphs on its screen.
        if let Ok(eyes) = std::env::var("LIT_GHOST_EYES")
            && let Some((left, right)) = eyes.split_once(',')
        {
            snap.eyes = Some([left.to_owned(), right.to_owned()]);
        }
        let spec = BotDrawSpec {
            shape,
            face: BotFace::Eyes,
            hue,
            size,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap,
        };
        let face = rune::canvas(super::draw_bot_face_shape(&spec)).size(size, size);
        let body = super::bot_body::static_bot_body(shape, hue, size, plush, false, 2.0);
        rune::el()
            .size(size * 1.5, size * 1.5)
            .fill(rune::color::hex("#121316").expect("a colour"))
            .child(super::bot_body::lit_bot(&body, face, size).absolute(size * 0.25, size * 0.25))
    }
    let app = rune::App::new(rune::tooling::AppSpec::new(
        "lit ghost",
        (size * 1.5, size * 1.5),
        || (),
        view,
    ));
    rune::tooling::headless(
        app,
        rune::tooling::Args::parse_from(vec![
            "lit-ghost".to_owned(),
            "--snap".to_owned(),
            path,
            "--scale".to_owned(),
            "2".to_owned(),
        ]),
    );
}

/// The cost of a moving face at 160 points: each step draws its face (`draw_bot_face_shape`) and warps its lit body to
/// the new pose (`draw_bot_body`), as `BotStage::poll` does. Prints the mean over 120 steps; `cargo test --release`.
#[test]
#[ignore = "a timing to read, not a check"]
fn time_a_moving_face_at_160_points() {
    for (shape, hue, plush) in [("ghost", "pearl", true), ("droid", "indigo", false)] {
        let mut snap = super::still_snapshot(true, plush);
        macro_rules! spec {
            ($snap:expr) => {
                BotDrawSpec {
                    shape,
                    face: BotFace::Eyes,
                    hue,
                    size: 160.0,
                    light_theme: false,
                    presence: None,
                    ring: false,
                    snap: $snap,
                }
            };
        }
        let _ = super::bot_body::draw_bot_body(&spec!(&snap), 2.0);
        let (mut face, mut body) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for step in 0..120 {
            snap.pose.x = (f64::from(step) * 0.2).sin() * 3.0;
            snap.pose.breath = (f64::from(step) * 0.1).sin();
            let at = std::time::Instant::now();
            std::hint::black_box(super::draw_bot_face_shape(&spec!(&snap)));
            face += at.elapsed();
            let at = std::time::Instant::now();
            std::hint::black_box(super::bot_body::draw_bot_body(&spec!(&snap), 2.0));
            body += at.elapsed();
        }
        println!("{shape} {hue} plush={plush}: face {:?} + body warp {:?} a step", face / 120, body / 120);
    }
}

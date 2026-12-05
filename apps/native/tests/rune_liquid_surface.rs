//! A Rune control uses the filtered mask as its only paint. No Rune unit-test build needed.
use rune::text::pixel_compare::Image;
use rune::{App, Color, LiquidMove, Shadow, col, el};
use std::path::Path;

fn view(mode: &u8, _: &mut rune::Cx<u8>) -> rune::El {
    let mask = el().size(16.0, 20.0).radius(4.0).fill(Color::WHITE).absolute(32.0, 26.0);
    let mask = if *mode == 0 { mask } else {
        mask.liquid_move(LiquidMove { springiness: 0.85, wobble: 0.2, stretch: 0.6, blur: 3.0, contrast: 20.0 })
    };
    let mask = if *mode == 2 {
        mask.box_shadow(Shadow { y: 1.0, blur: 3.0, color: Color::BLACK.alpha(0.45), ..Default::default() })
    } else { mask };
    col().w_full().h_full().fill(rune::color::hex("#606060").unwrap()).child(mask)
}

fn snap(out: &Path, mode: u8) {
    let app = App::new(rune::tooling::AppSpec::new("Goo filter", (80.0, 72.0), || 0, view))
        .init(move || mode).srgb_blend(true);
    let args = ["--snap", out.to_str().unwrap(), "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

#[test]
fn a_liquid_mask_has_an_alpha_edge_and_casts_its_own_shadow() {
    if let (Ok(dir), Ok(mode)) = (std::env::var("RUNE_LIQUID_DIR"), std::env::var("RUNE_LIQUID_MODE")) {
        snap(&Path::new(&dir).join(format!("{mode}.png")), mode.parse().unwrap());
        return;
    }
    let dir = std::env::temp_dir().join(format!("rune-liquid-mask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let views: Vec<_> = (0..3).map(|mode| {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_liquid_mask_has_an_alpha_edge_and_casts_its_own_shadow"])
            .env("RUNE_LIQUID_DIR", &dir).env("RUNE_LIQUID_MODE", mode.to_string()).output().unwrap();
        assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stderr));
        Image::read_png(&dir.join(format!("{mode}.png"))).unwrap()
    }).collect();
    let sample = |mode: usize, x: u32, y: u32| views[mode].rgb[((y * views[mode].width + x) * 3) as usize];
    assert_eq!(sample(1, 40, 35), 255, "alpha contrast keeps the solid middle");
    assert_eq!(sample(0, 31, 35), 96, "outside the unfiltered source rectangle");
    assert!(sample(1, 31, 35) > 130 && sample(1, 31, 35) < 250, "a liquid edge is neither hard nor blurred away");
    assert!(sample(2, 30, 35) < sample(1, 30, 35) - 4, "the filtered surface casts a shadow beyond its edge");
    assert_eq!(sample(2, 12, 8), 96, "the passes leave the distant backdrop alone");
    std::fs::remove_dir_all(&dir).unwrap();
}

//! The shader must vary paint inside one glyph; an opaque glyph tint cannot pass this.
use rune::text::pixel_compare::Image;
use rune::{col, text, App, Color, TextStyle};
use std::path::Path;

const FACE: TextStyle = TextStyle::new(60.0, 500.0);
const WORD: Color = Color { r: 0.21586, g: 0.21586, b: 0.21586, a: 1.0 };
const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };

fn render(mode: &u8, _: &mut rune::Cx<u8>) -> rune::El {
    let text = text("M").key("wide").w(100.0).font(FACE);
    let text = match mode {
        1 => text.color(WORD),
        2 => text.color(WORD).text_gradient_band(0.22, 0.24, RED, true),
        3 => text.color(WORD).text_gradient_band(0.22, 0.24, RED, false),
        _ => text.color(Color::WHITE),
    };
    col().w_full().h_full().padding(12.0).fill(Color::BLACK).child(text)
}

fn snap(path: &Path, mode: u8) {
    let spec = rune::tooling::AppSpec { fonts: &[include_bytes!("../assets/fonts/Figtree-Variable.ttf")],
        families: ("Figtree", "Figtree"), ..rune::tooling::AppSpec::new("Glyph band", (130.0, 110.0), || 0, render) };
    let app = App::new(spec).init(move || mode).srgb_blend(true).font_smoothing(rune::FontSmoothing::Off);
    let args = ["--snap", path.to_str().unwrap(), "--theme", "dark", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

#[test]
fn the_gradient_is_clipped_and_varies_within_one_letter() {
    if let (Ok(dir), Ok(mode)) = (std::env::var("LOCUST_GLYPH_BAND_DIR"), std::env::var("LOCUST_GLYPH_BAND_MODE")) {
        snap(&Path::new(&dir).join(format!("{mode}.png")), mode.parse().unwrap());
        return;
    }
    let dir = std::env::temp_dir().join(format!("locust-glyph-band-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let images: Vec<_> = (0..4).map(|mode| {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_gradient_is_clipped_and_varies_within_one_letter"])
            .env("LOCUST_GLYPH_BAND_DIR", &dir).env("LOCUST_GLYPH_BAND_MODE", mode.to_string())
            .output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        Image::read_png(&dir.join(format!("{mode}.png"))).unwrap()
    }).collect();
    let [mask, plain, over, fill] = images.as_slice() else { unreachable!() };
    let mut on = Vec::new();
    let mut checked = 0;
    for (i, coverage) in mask.rgb.chunks_exact(3).enumerate() {
        let x = (i % mask.width as usize) as f32 + 0.5;
        let strength = (1.0 - ((x - 34.0) / 24.0).abs()).max(0.0);
        // FontSmoothing::Off uses different antialias coverage exponents for light and
        // dark ink. The plain word measures the mask in the exact ink the band clips to.
        let a = f32::from(plain.rgb[i * 3]) / 128.0;
        for k in 0..3 {
            let idx = i * 3 + k;
            let paint = if k == 0 { 255.0 } else { 0.0 };
            let prior = f32::from(plain.rgb[idx]);
            let expected_over = prior * (1.0 - strength * a) + paint * strength * a;
            let expected_fill = prior * (1.0 - strength) + paint * strength * a;
            assert!((f32::from(over.rgb[idx]) - expected_over).abs() <= 3.0, "overlay pixel {i} channel {k}: {} vs {expected_over}", over.rgb[idx]);
            assert!((f32::from(fill.rgb[idx]) - expected_fill).abs() <= 3.0, "fill pixel {i} channel {k}: {} vs {expected_fill}", fill.rgb[idx]);
            if coverage[0] == 0 { assert_eq!(over.rgb[idx], plain.rgb[idx]); }
        }
        if a > 0.99 && strength > 0.2 {
            checked += 1;
            on.push(over.rgb[i * 3]);
        }
    }
    assert!(checked > 25, "test must see enough of the single letter");
    assert!(on.iter().max().unwrap() - on.iter().min().unwrap() > 25, "one letter must contain more than one tint");
    std::fs::remove_dir_all(&dir).unwrap();
}

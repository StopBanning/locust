//! Picture tests: a screen approved by eye keeps its look (notes/PICTURES.md).
//!
//! Each locked scene is rendered in-process the way `locust-native --scene NAME --snap out.png` renders it
//! (`crate::picture_render`), at a fixed time and scale, and compared with its approved picture in `pictures/NAME.png`.
//! A test never writes a reference: a person who has looked at the render approves it with
//! `scripts/picture-lock.sh NAME`. On a failure the new render and a diff image land beside the reference as
//! `NAME.new.png` and `NAME.diff.png` (ignored by git), and the message names the scene and the changed share.

use std::path::{Path, PathBuf};

use rune::text::pixel_compare::Image;

use super::*;

/// The scenes whose look is locked, as `--scene` names them (notes/PICTURES.md says why these, and which were left out).
pub(crate) const LOCKED: &[(&str, fn(&mut State))] = &[
    ("settings", settings_panel::scene),
    ("settings-light", settings_panel::light_scene),
    ("people", people_scene),
    ("people-light", people_light_scene),
    ("thread-rich", thread_rich_scene),
    ("thread-rich-light", thread_rich_light_scene),
    ("empty", empty_scene),
    ("empty-light", empty_light_scene),
    ("context-menu", context_menu_scene),
    ("context-menu-light", context_menu_light_scene),
    ("reply-links", reply_links_scene),
    ("reply-links-light", reply_links_light_scene),
];

/// Whole scenes deliberately not in LOCKED, as distinct from UNLOCKED element masks below.
const UNLOCKED_SCENES: &[(&str, &str)] = &[
    ("context-menu-compact", "Rust-only: the Electron context menu has no Auto-compact dropdown"),
];

/// The render: one second in (past the opening fades; frame 0 is still loading and differs run to run), at 1x so the
/// references stay compact. scripts/picture-lock.sh passes the same two (a test holds it to them).
pub(crate) const AT: &str = "1";
pub(crate) const SCALE: &str = "1";

/// Elements left out of the comparison, by key, each with why. The rectangle is read from each render's own element
/// tree, so it follows the element if the layout moves it; everything else on the screen is compared.
///
/// The sidebar's working title is compared: every locked scene is built on the team fixture, whose Argon is working, so
/// its first Recent row shimmers, and the band once ran on the wall clock, so where it stood in a snap depended on how
/// fast the machine drew the frames before it (up to ~500 pixels moved by up to 134 levels, 26 Nov). It now stands
/// where the window's own clock puts it (`working_shimmer::title`, at poll's `now`), the same in every snap at AT.
///
/// The Settings header's meta line ("Locust 0.883.0 · local only") is the other: it names the version, which every
/// release bumps, and a debug build (the tests) adds " · development build" that the release binary approved
/// pictures are drawn with never shows (`cfg!(debug_assertions)` in settings_panel.rs). The element grows across the
/// header, so its rectangle is the strip right of "Settings" up to Close.
pub(crate) const UNLOCKED: &[(&str, &str)] = &[
    ("settings-meta", "the version, and \" · development build\" in a debug build"),
];

/// THE TOLERANCE. A pixel counts as changed when any of its red, green or blue moves by more than CHANNEL_TOLERANCE
/// (of 255); a scene fails when more than MAX_CHANGED_SHARE of its compared pixels changed.
/// Why these two: anti-aliasing noise (a glyph edge rasterised a hair differently by another GPU or driver) moves an
/// edge pixel by a few levels, so 8 levels lets it through, while any real recolour of an element moves every pixel
/// it covers by more. The share then lets a few hundred stray pixels through (0.02% is ~190 of 1215x800) but not a
/// moved, recoloured or missing element: the smallest of those, one short label, already covers several hundred.
pub(crate) const CHANNEL_TOLERANCE: u8 = 8;
pub(crate) const MAX_CHANGED_SHARE: f64 = 0.0002;
/// The most of a picture the UNLOCKED elements may cover (the settings meta strip is ~1.6%).
pub(crate) const MAX_UNLOCKED_SHARE: f64 = 0.025;

/// How one render differs from its reference.
#[derive(Debug)]
pub(crate) struct Difference {
    pub changed: usize,
    /// The pixels compared: all of them but the unlocked rectangles.
    pub total: usize,
    /// Left, top, right, bottom (inclusive) of the changed pixels; None when none changed.
    pub bounds: Option<[u32; 4]>,
    /// Which pixels changed, row by row.
    pub mask: Vec<bool>,
}

impl Difference {
    pub fn share(&self) -> f64 {
        if self.total == 0 { 0.0 } else { self.changed as f64 / self.total as f64 }
    }
    pub fn passes(&self) -> bool {
        self.share() <= MAX_CHANGED_SHARE
    }
}

/// Pixel by pixel under the tolerance above, skipping the pixels inside `skip` (left, top, right, bottom, exclusive
/// of right and bottom). Different sizes are an error, never a pass.
pub(crate) fn compare(reference: &Image, render: &Image, skip: &[[u32; 4]]) -> Result<Difference, String> {
    if (reference.width, reference.height) != (render.width, render.height) {
        return Err(format!(
            "size changed: reference {}x{}, render {}x{}",
            reference.width, reference.height, render.width, render.height
        ));
    }
    let width = reference.width;
    let skipped = |i: usize| {
        let (x, y) = ((i as u32) % width, (i as u32) / width);
        skip.iter().any(|[l, t, r, b]| x >= *l && x < *r && y >= *t && y < *b)
    };
    let mut bounds: Option<[u32; 4]> = None;
    let mut total = 0;
    let mask: Vec<bool> = reference
        .rgb
        .chunks_exact(3)
        .zip(render.rgb.chunks_exact(3))
        .enumerate()
        .map(|(i, (a, b))| {
            if skipped(i) {
                return false;
            }
            total += 1;
            a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE)
        })
        .collect();
    for (i, _) in mask.iter().enumerate().filter(|(_, changed)| **changed) {
        let (x, y) = ((i as u32) % width, (i as u32) / width);
        bounds = Some(match bounds {
            None => [x, y, x, y],
            Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x), b.max(y)],
        });
    }
    Ok(Difference { changed: mask.iter().filter(|c| **c).count(), total, bounds, mask })
}

/// How many pixels the unlocked elements took out of the comparison, when that is more than MAX_UNLOCKED_SHARE: they
/// are one header strip, never a hole the size of a panel.
pub(crate) fn left_out_too_much(difference: &Difference) -> Option<usize> {
    let left_out = difference.mask.len() - difference.total;
    (left_out as f64 > MAX_UNLOCKED_SHARE * difference.mask.len() as f64).then_some(left_out)
}

/// The reference dimmed to a third, with every changed pixel in magenta: where to look.
pub(crate) fn diff_image(reference: &Image, difference: &Difference) -> Vec<u8> {
    reference
        .rgb
        .chunks_exact(3)
        .zip(&difference.mask)
        .flat_map(|(p, changed)| if *changed { [255, 0, 255, 255] } else { [p[0] / 3, p[1] / 3, p[2] / 3, 255] })
        .collect()
}

pub(crate) fn pictures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("pictures")
}

/// The device-pixel rectangles of the elements keyed `keys` in a `--tree` dump, rounded outward.
pub(crate) fn rects_of(tree: &serde_json::Value, keys: &[&str], scale: f32) -> Vec<[u32; 4]> {
    fn walk(e: &serde_json::Value, keys: &[&str], scale: f32, out: &mut Vec<[u32; 4]>) {
        if let (Some(key), Some([x, y, w, h])) = (e["key"].as_str(), e["rect"].as_array().map(|r| r.as_slice()))
            && keys.contains(&key)
        {
            let [x, y, w, h] = [x, y, w, h].map(|v| v.as_f64().unwrap_or(0.0) as f32 * scale);
            out.push([x.floor().max(0.0) as u32, y.floor().max(0.0) as u32, (x + w).ceil() as u32, (y + h).ceil() as u32]);
        }
        for child in e["children"].as_array().into_iter().flatten().chain(e["elements"].as_array().into_iter().flatten()) {
            walk(child, keys, scale, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, keys, scale, &mut out);
    out
}

/// One render read back: the picture, the unlocked rectangles, and the time it was taken at (the `--tree` dump's `t`).
struct Rendered {
    image: Image,
    skip: Vec<[u32; 4]>,
    at: Option<f64>,
    /// The render's element tree (`--tree`).
    tree: serde_json::Value,
}

/// Renders `scene` as `--snap` does, at the locked time.
fn render(scene: &str) -> Rendered {
    render_at(scene, AT)
}

/// Renders `scene` as `--snap` does at `at` seconds, into scratch files, and reads them back.
fn render_at(scene: &str, at: &str) -> Rendered {
    // Its own files: tests that render the same scene run at once under `cargo test` (one process, many threads).
    static RENDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("locust-picture-{}-{n}-{scene}", std::process::id()));
    let (out, tree) = (base.with_extension("png"), base.with_extension("json"));
    let args = ["--scene", scene, "--snap", &out.to_string_lossy(), "--tree", &tree.to_string_lossy(), "--at", at, "--scale", SCALE];
    crate::picture_render(LOCKED, args.iter().map(|a| a.to_string()).collect());
    let image = Image::read_png(&out).unwrap_or_else(|e| panic!("{scene}: the render was not written: {e}"));
    let tree: serde_json::Value = serde_json::from_slice(&std::fs::read(&tree).unwrap_or_default()).unwrap_or_default();
    let keys: Vec<&str> = UNLOCKED.iter().map(|(key, _)| *key).collect();
    let skip = rects_of(&tree, &keys, SCALE.parse().unwrap_or(1.0));
    let at = tree["t"].as_f64();
    let _ = (std::fs::remove_file(&out), std::fs::remove_file(base.with_extension("json")));
    Rendered { image, skip, at, tree }
}

/// Err when a render was not taken at AT. The pixels cannot say so themselves: every locked scene is settled by
/// frame 0 but for the title bar's working dot, which pulses on the frame clock, and that 6x6 dot (with thread-rich's
/// own pulse, 96 pixels at most) is under MAX_CHANGED_SHARE. A render at 0 passed every picture test (27 Nov).
fn taken_at_the_locked_time(rendered: &Rendered) -> Result<(), String> {
    let locked: f64 = AT.parse().expect("AT is a number of seconds");
    match rendered.at {
        Some(t) if (t - locked).abs() < 1e-6 => Ok(()),
        t => Err(format!("rendered at {t:?} s, not at the locked {AT} s the approved pictures are drawn at")),
    }
}

/// The picture test for one locked scene against the approved pictures in `dir`: Err says what changed, after writing
/// the new render (and, when the sizes match, the diff image) beside the reference.
fn check(scene: &str, dir: &Path) -> Result<(), String> {
    check_at(scene, dir, AT)
}

/// `check`, with the render taken at `at` seconds: anything but AT fails before the pixels are compared.
fn check_at(scene: &str, dir: &Path, at: &str) -> Result<(), String> {
    let (reference_path, new_path, diff_path) =
        (dir.join(format!("{scene}.png")), dir.join(format!("{scene}.new.png")), dir.join(format!("{scene}.diff.png")));
    let _ = (std::fs::remove_file(&new_path), std::fs::remove_file(&diff_path));
    let rendered = render_at(scene, at);
    taken_at_the_locked_time(&rendered).map_err(|e| format!("{scene}: {e}"))?;
    let Rendered { image: now, skip, .. } = rendered;
    let write_new = || {
        let rgba: Vec<u8> = now.rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        rune::render::write_png(&new_path, now.width, now.height, &rgba).expect("write the new render");
    };
    let reference = match Image::read_png(&reference_path) {
        Ok(image) => image,
        Err(e) => {
            write_new();
            return Err(format!(
                "{scene}: no approved picture ({e}); look at {} and approve it with scripts/picture-lock.sh {scene}",
                new_path.display()
            ));
        }
    };
    let difference = compare(&reference, &now, &skip).map_err(|e| {
        write_new();
        format!("{scene}: {e}; the new render is {}", new_path.display())
    })?;
    if let Some(left_out) = left_out_too_much(&difference) {
        return Err(format!(
            "{scene}: {left_out} pixels were left out of the comparison (UNLOCKED: {skip:?}); at most {:.1}% may be",
            MAX_UNLOCKED_SHARE * 100.0
        ));
    }
    if difference.passes() {
        return Ok(());
    }
    write_new();
    let diff = diff_image(&reference, &difference);
    rune::render::write_png(&diff_path, reference.width, reference.height, &diff).expect("write the diff image");
    Err(format!(
        "{scene}: the look changed: {:.3}% of pixels ({} of {}) moved by more than {CHANNEL_TOLERANCE} levels \
         (allowed {:.3}%), within {:?}. New render {}, changed pixels in magenta in {}. If the change was asked for, \
         look at it and approve it with scripts/picture-lock.sh {scene}.",
        difference.share() * 100.0,
        difference.changed,
        difference.total,
        MAX_CHANGED_SHARE * 100.0,
        difference.bounds,
        new_path.display(),
        diff_path.display(),
    ))
}

fn holds(scene: &str) {
    if let Err(failure) = check(scene, &pictures_dir()) {
        panic!("{failure}");
    }
}

#[test]
fn the_settings_screen_keeps_its_approved_look() {
    holds("settings");
}

#[test]
fn the_light_settings_screen_keeps_its_approved_look() {
    holds("settings-light");
}

#[test]
fn the_people_screen_keeps_its_approved_look() {
    holds("people");
}

#[test]
fn the_light_people_screen_keeps_its_approved_look() {
    holds("people-light");
}

#[test]
fn a_rich_thread_keeps_its_approved_look() {
    // The live row's "3s" reads the window's clock: pinned, so a slow render never draws "4s".
    crate::messages::TEST_NOW_MS.with(|now| now.set(Some(1_796_000_000_000)));
    holds("thread-rich");
}

#[test]
fn the_headless_tree_reports_the_labelled_faces_drawn_border() {
    // Drive the same tree export the parity compare uses, not an invented JSON ring.
    let rendered = render("empty");
    let elements = rendered.tree["elements"].as_array().unwrap();
    let face = |key: &str| elements.iter().find(|e| e["key"] == key).unwrap();
    let chosen = face("teammate-codec");
    assert_eq!(chosen["label"], "Codec — open their conversation");
    assert_eq!(chosen["borderWidth"], 1.0);
    assert_eq!(chosen["border"], crate::look::controls::Look::new(true).c("focus-edge").hex());
    assert_eq!(face("teammate-scout")["border"], "#00000000");
}

#[test]
fn a_light_rich_thread_keeps_its_approved_look() {
    // The live row's "3s" reads the window's clock: pinned, so a slow render never draws "4s".
    crate::messages::TEST_NOW_MS.with(|now| now.set(Some(1_796_000_000_000)));
    holds("thread-rich-light");
}

#[test]
fn the_context_menu_keeps_its_approved_look() {
    holds("context-menu");
}

#[test]
fn the_light_context_menu_keeps_its_approved_look() {
    holds("context-menu-light");
}

#[path = "ui/context_menu_picture_tests.rs"]
mod context_menu_picture_tests;

#[test]
fn a_reply_with_links_keeps_its_approved_look() {
    holds("reply-links");
}

#[test]
fn a_light_reply_with_links_keeps_its_approved_look() {
    holds("reply-links-light");
}

#[test]
fn the_empty_window_keeps_its_approved_look() {
    holds("empty");
}

#[test]
fn the_light_empty_window_keeps_its_approved_look() {
    holds("empty-light");
}

// ---- The harness itself ----

fn flat(width: u32, height: u32, rgb: [u8; 3]) -> Image {
    Image { width, height, rgb: rgb.iter().copied().cycle().take((width * height * 3) as usize).collect() }
}

fn paint(image: &mut Image, [left, top, right, bottom]: [u32; 4], rgb: [u8; 3]) {
    for y in top..bottom {
        for x in left..right {
            let i = ((y * image.width + x) * 3) as usize;
            image.rgb[i..i + 3].copy_from_slice(&rgb);
        }
    }
}

#[test]
fn every_locked_scene_has_a_test_and_an_approved_picture() {
    let source = include_str!("picture_tests.rs");
    for (scene, _) in LOCKED {
        assert!(source.contains(&format!("holds(\"{scene}\")")), "{scene} is locked but no test holds it");
        assert!(pictures_dir().join(format!("{scene}.png")).is_file(), "{scene} has no approved picture");
    }
}

#[test]
fn the_same_picture_passes() {
    let mut a = flat(200, 100, [20, 22, 28]);
    paint(&mut a, [10, 10, 60, 30], [230, 230, 235]);
    let d = compare(&a, &a, &[]).unwrap();
    assert_eq!((d.changed, d.bounds), (0, None));
    assert!(d.passes());
}

#[test]
fn anti_aliasing_noise_passes() {
    // Every edge pixel of a label a few levels off, and a few stray pixels further off: what another rasteriser gives.
    let a = flat(400, 300, [20, 22, 28]);
    let mut b = flat(400, 300, [20, 22, 28]);
    paint(&mut b, [0, 0, 400, 300], [26, 28, 34]);
    for x in 0..20 {
        paint(&mut b, [x * 7, 5, x * 7 + 1, 6], [90, 90, 90]);
    }
    let d = compare(&a, &b, &[]).unwrap();
    assert_eq!(d.changed, 20, "a shift of 6 levels is noise; only the 20 strays count");
    assert!(d.passes(), "20 of 120000 pixels is within {MAX_CHANGED_SHARE}: {d:?}");
}

#[test]
fn a_recoloured_label_fails() {
    // A 60x10 label at 1x, its text one shade lighter (16 levels): a changed colour token.
    let mut a = flat(1215, 800, [20, 22, 28]);
    paint(&mut a, [100, 100, 160, 110], [150, 150, 160]);
    let mut b = flat(1215, 800, [20, 22, 28]);
    paint(&mut b, [100, 100, 160, 110], [166, 166, 176]);
    let d = compare(&a, &b, &[]).unwrap();
    assert_eq!(d.changed, 600);
    assert_eq!(d.bounds, Some([100, 100, 159, 109]));
    assert!(!d.passes(), "a recoloured label must fail: {d:?}");
}

#[test]
fn a_moved_element_fails() {
    // A 40x12 chip moved down 3 px.
    let mut a = flat(1215, 800, [20, 22, 28]);
    paint(&mut a, [500, 300, 540, 312], [90, 120, 220]);
    let mut b = flat(1215, 800, [20, 22, 28]);
    paint(&mut b, [500, 303, 540, 315], [90, 120, 220]);
    let d = compare(&a, &b, &[]).unwrap();
    assert_eq!(d.changed, 240, "three rows uncovered, three rows covered");
    assert!(!d.passes(), "a moved chip must fail: {d:?}");
}

#[test]
fn a_missing_element_fails() {
    let mut a = flat(1215, 800, [20, 22, 28]);
    paint(&mut a, [900, 40, 930, 56], [240, 240, 240]);
    let b = flat(1215, 800, [20, 22, 28]);
    let d = compare(&a, &b, &[]).unwrap();
    assert!(!d.passes(), "a removed 30x16 button must fail: {d:?}");
}

#[test]
fn a_render_of_another_size_fails() {
    let error = compare(&flat(10, 10, [0, 0, 0]), &flat(10, 11, [0, 0, 0]), &[]).unwrap_err();
    assert!(error.contains("size changed"), "{error}");
}

#[test]
fn the_diff_image_marks_the_changed_pixels_in_magenta() {
    let a = flat(4, 1, [30, 60, 90]);
    let mut b = flat(4, 1, [30, 60, 90]);
    paint(&mut b, [2, 0, 3, 1], [200, 60, 90]);
    let d = compare(&a, &b, &[]).unwrap();
    assert_eq!(diff_image(&a, &d), [10, 20, 30, 255, 10, 20, 30, 255, 255, 0, 255, 255, 10, 20, 30, 255]);
}

/// A scratch folder of approved pictures for the failure-path tests, removed afterwards.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("locust-pictures-{}-{name}", std::process::id())); // one per test
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_changed_screen_fails_naming_the_scene_and_share_and_leaves_the_render_and_a_diff() {
    // The empty window held to the settings screen's picture: a real render, a real difference.
    let dir = scratch("changed");
    std::fs::copy(pictures_dir().join("settings.png"), dir.join("empty.png")).unwrap();
    let failure = check("empty", &dir).expect_err("the empty window is not the settings screen");
    assert!(failure.starts_with("empty: the look changed: "), "{failure}");
    assert!(failure.contains("% of pixels"), "{failure}");
    let new = Image::read_png(&dir.join("empty.new.png")).expect("the new render is left beside the reference");
    let diff = Image::read_png(&dir.join("empty.diff.png")).expect("the diff image is left beside the reference");
    assert_eq!((new.width, new.height, diff.width, diff.height), (1215, 800, 1215, 800));
    assert!(diff.rgb.chunks_exact(3).any(|p| p == [255, 0, 255]), "the diff marks changed pixels in magenta");
    let reference = std::fs::read(dir.join("empty.png")).unwrap();
    assert_eq!(reference, std::fs::read(pictures_dir().join("settings.png")).unwrap(), "a test never rewrites a reference");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scene_with_no_approved_picture_fails_and_leaves_its_render() {
    let dir = scratch("missing");
    let failure = check("empty", &dir).expect_err("nothing approved yet");
    assert!(failure.contains("empty: no approved picture"), "{failure}");
    assert!(failure.contains("scripts/picture-lock.sh empty"), "{failure}");
    assert!(dir.join("empty.new.png").is_file());
    assert!(!dir.join("empty.png").exists(), "a test never approves a picture itself");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unlocked_rectangle_is_left_out_and_nothing_beside_it() {
    let a = flat(100, 100, [20, 22, 28]);
    let mut b = flat(100, 100, [20, 22, 28]);
    paint(&mut b, [10, 10, 30, 20], [200, 200, 200]);
    let d = compare(&a, &b, &[[10, 10, 30, 20]]).unwrap();
    assert_eq!((d.changed, d.total), (0, 10_000 - 200), "the change inside is not counted, nor are its pixels");
    paint(&mut b, [30, 10, 31, 20], [200, 200, 200]);
    let d = compare(&a, &b, &[[10, 10, 30, 20]]).unwrap();
    assert_eq!((d.changed, d.bounds), (10, Some([30, 10, 30, 19])), "the column just right of it is compared");
}

/// The changed pixels of `difference` inside `[left, top, right, bottom)` of a picture `width` wide.
fn changed_inside(difference: &Difference, width: u32, [left, top, right, bottom]: [u32; 4]) -> usize {
    (top..bottom).flat_map(|y| (left..right).map(move |x| (y * width + x) as usize)).filter(|&i| difference.mask[i]).count()
}

/// The working row's band runs on the window's clock, not the wall clock, so its title is compared like the rest of the
/// screen: two renders at the locked time draw it alike, pixel for pixel.
#[test]
fn the_working_title_is_compared_and_two_renders_draw_its_band_alike() {
    let (first, again) = (render("empty"), render("empty"));
    assert!(first.skip.is_empty(), "nothing on this screen is left out of the comparison: {:?}", first.skip);
    let title = rects_of(&first.tree, &["conversation-title-sample-2"], SCALE.parse().unwrap_or(1.0));
    assert_eq!(title.len(), 1, "the working row's title is drawn: {title:?}");
    let same = compare(&first.image, &again.image, &[]).unwrap();
    assert_eq!(changed_inside(&same, first.image.width, title[0]), 0, "two renders at {AT} s draw the band in the same place");
}

/// The running thread with the person's motion setting as the scene left it: the window's own view reads it from the
/// system each build (main.rs `view`), which a headless render cannot set, so this draws the thread itself.
fn thread_only(s: &State, _: &mut Cx<State>) -> El {
    thread_view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn ledger_live_still_scene(s: &mut State) {
    ledger_live_scene(s);
    s.reduced_motion.set(true);
}

const LIVE_WORD_SCENES: &[(&str, fn(&mut State))] = &[("live", ledger_live_scene), ("live-still", ledger_live_still_scene)];

/// The window's own poll (which sets `frame_clock`), then a change, so the view is built again every frame as a shown
/// window's is while the sweep is drawn (main.rs `poll`, `live_sweeping`): a scene is a demo, and a demo's poll returns
/// before that rule.
fn poll_every_frame(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    poll(s, now, tx);
    true
}

/// The live word's pixels in `scene` drawn `--snap` style at `at` seconds, with the window's own poll setting its clock.
fn live_word_at(scene: &str, at: &str) -> (Image, [u32; 4]) {
    let base = std::env::temp_dir().join(format!("locust-live-word-{}-{scene}-{at}", std::process::id()));
    let (out, tree) = (base.with_extension("png"), base.with_extension("json"));
    let args = ["--scene", scene, "--snap", &out.to_string_lossy(), "--tree", &tree.to_string_lossy(), "--at", at, "--scale", SCALE];
    let app = App::new(AppSpec {
        setup: Some(setup),
        poll: Some(poll_every_frame),
        scenes: LIVE_WORD_SCENES,
        fonts: look::FONTS,
        families: look::families_for(&locust_core::workspace_settings::startup_code_font(None)),
        ..AppSpec::new("Locust", (1215.0, 800.0), State::default, thread_only)
    });
    rune::tooling::headless(main_window_look(app), rune::tooling::Args::parse_from(args.iter().map(|a| a.to_string()).collect::<Vec<_>>()));
    let image = Image::read_png(&out).unwrap_or_else(|e| panic!("{scene} at {at}: the render was not written: {e}"));
    let tree: serde_json::Value = serde_json::from_slice(&std::fs::read(&tree).unwrap_or_default()).unwrap_or_default();
    let _ = (std::fs::remove_file(&out), std::fs::remove_file(base.with_extension("json")));
    assert_eq!(tree["t"].as_f64(), at.parse().ok(), "{scene}: drawn at {at} s");
    let label = rects_of(&tree, &["live-step-label"], SCALE.parse().unwrap_or(1.0));
    assert_eq!(label.len(), 1, "{scene}: the live word is drawn: {label:?}");
    (image, label[0])
}

/// The live word's highlight stands where the window's clock puts it (`working_shimmer::live_word` at the thread's
/// `frame_clock`, harden-1): two moments of one pass paint the word differently, and for a person who asked for less
/// motion they paint it alike. 0.8 s and 1.2 s are both inside the third of the 2 s pass when the band is over the word.
#[test]
fn the_live_word_sweeps_on_the_windows_clock_and_stands_still_under_less_motion() {
    for (scene, moves) in [("live", true), ("live-still", false)] {
        let (early, rect) = live_word_at(scene, "0.8");
        let (late, rect_late) = live_word_at(scene, "1.2");
        assert_eq!(rect, rect_late, "{scene}: the word stays where it is");
        let changed = changed_inside(&compare(&early, &late, &[]).unwrap(), early.width, rect);
        if moves {
            assert!(changed > 20, "{scene}: the band moved across the word between 0.8 s and 1.2 s ({changed} pixels in {rect:?})");
        } else {
            assert_eq!(changed, 0, "{scene}: under less motion the word stands still ({rect:?})");
        }
    }
}

#[test]
fn a_tree_rectangle_is_rounded_outward_into_device_pixels() {
    let tree = serde_json::json!({"elements": [{"key": "a", "rect": [48.0, 319.88, 136.0, 17.5], "children": [
        {"key": "b", "rect": [1.5, 2.5, 3.25, 4.0]}]}]});
    assert_eq!(rects_of(&tree, &["a"], 1.0), [[48, 319, 184, 338]]);
    // At 2x: 3 to 9.5 across, 5 to 13 down; the half pixel on the right is taken in.
    assert_eq!(rects_of(&tree, &["b"], 2.0), [[3, 5, 10, 13]]);
    assert!(rects_of(&tree, &["c"], 1.0).is_empty());
}

#[test]
fn leaving_out_more_than_a_row_fails() {
    let a = flat(100, 100, [20, 22, 28]);
    let rows = compare(&a, &a, &[[0, 0, 100, 2]]).unwrap();
    assert_eq!(left_out_too_much(&rows), None, "two rows of 100 are 2%: allowed");
    let panel = compare(&a, &a, &[[0, 0, 50, 50]]).unwrap();
    assert_eq!(left_out_too_much(&panel), Some(2500), "a quarter of the picture is not");
}

#[test]
fn the_settings_header_leaves_out_only_its_meta_line() {
    let skip = render("settings").skip;
    assert_eq!(skip.len(), 1, "the meta line alone; the working title is compared: {skip:?}");
    let meta = skip.iter().find(|[_, top, _, _]| *top < 100).expect("the meta line is in the header");
    // One line of the meta's own type (13px UI at shell.css:25967-25972, on Locust's leading), rounded out to whole
    // pixels at both edges: a fractional top makes it one row taller, never two.
    let one_line = crate::look::type_::SCREEN_META.line_height.ceil() as u32 + 1;
    assert!(meta[0] > 248 && meta[3] - meta[1] <= one_line, "right of the sidebar, one line high ({one_line}): {meta:?}");
}


#[test]
fn a_render_is_taken_at_the_locked_time_and_one_at_zero_fails() {
    let locked = render("empty");
    assert_eq!(taken_at_the_locked_time(&locked), Ok(()), "the picture tests render at AT");
    let early = render_at("empty", "0");
    let failure = taken_at_the_locked_time(&early).expect_err("a render at 0 is not the approved time");
    assert!(failure.contains("rendered at Some(0.0) s, not at the locked 1 s"), "{failure}");
    // Compare two actual renders from this renderer to isolate the animation from static raster differences
    // against the approved PNG. Leave out only the sidebar title for this dot-specific control.
    let scale = SCALE.parse().unwrap_or(1.0);
    let mut skip = early.skip.clone();
    skip.extend(rects_of(&early.tree, &["conversation-title-sample-2"], scale));
    let motion = compare(&locked.image, &early.image, &skip).unwrap();
    let dots = rects_of(&early.tree, &["titlebar-working-dot"], scale);
    let [dot] = dots.as_slice() else { panic!("expected one title-bar working dot: {dots:?}") };
    assert!(motion.changed > 0, "the working dot pulses on the frame clock");
    assert_eq!(
        changed_inside(&motion, early.image.width, *dot), motion.changed,
        "only the working dot changes: bounds {:?}, dot {dot:?}", motion.bounds,
    );
    // The approved picture would still accept frame zero's pixels, which is why time itself is held.
    let reference = Image::read_png(&pictures_dir().join("empty.png")).unwrap();
    let pixels = compare(&reference, &early.image, &skip).unwrap();
    // Keep the approved-image location check on macOS as well. Linux's comparison above
    // isolates timing from differences between rasterizers, not from motion outside the dot.
    #[cfg(target_os = "macos")]
    {
        let [left, top, right, bottom] = pixels.bounds.expect("the working dot pulses on the frame clock, so 0 differs");
        assert!(left >= 1120 && right <= 1135 && top >= 10 && bottom <= 25,
            "only the dot moves: {:?}, {} pixels", pixels.bounds, pixels.changed);
    }
    assert!(pixels.passes(), "the zero frame is under the unchanged share: {:?}", pixels.bounds);
    // So the picture test itself fails on it, before comparing a pixel.
    let dir = scratch("early");
    std::fs::copy(pictures_dir().join("empty.png"), dir.join("empty.png")).unwrap();
    let failure = check_at("empty", &dir, "0").expect_err("a render at 0 fails the picture test");
    assert!(failure.starts_with("empty: rendered at Some(0.0) s"), "{failure}");
    assert_eq!(check_at("empty", &dir, AT), Ok(()), "and the same check at AT passes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The body of `fn NAME` in main.rs, up to its closing brace at the start of a line.
fn main_rs_fn(name: &str) -> &'static str {
    let source = include_str!("main.rs");
    let start = source.find(&format!("fn {name}")).unwrap_or_else(|| panic!("main.rs has no fn {name}"));
    let body = &source[start..];
    &body[..body.find("\n}\n").expect("the fn ends")]
}

#[test]
fn the_app_window_and_the_picture_render_take_their_look_from_one_place() {
    // main()'s window and picture_render's both go through main_window_look: glass, smoothing and frame in one place,
    // so what the picture tests lock is what the app opens with. main() builds its window through main_window_app
    // (fix-116 moved the builder there so a test can drive its link hook), exactly once.
    assert_eq!(main_rs_fn("main()").matches("main_window_app(").count(), 1, "main() builds its window with main_window_app");
    for name in ["main_window_app", "picture_render"] {
        assert_eq!(
            main_rs_fn(name).matches("main_window_look(App::new(AppSpec {").count(),
            1,
            "{name} builds its App inside main_window_look"
        );
    }
    let look = main_rs_fn("main_window_look");
    for part in ["window_glass::window_options(", ".font_smoothing(crate::look::type_::SMOOTHING)", ".chrome(WINDOW_CHROME)"] {
        assert!(look.contains(part), "main_window_look sets {part}");
    }
}

/// A copy of what scripts/picture-lock.sh reads, in a scratch tree, with a stand-in for the isolated runner that
/// records its arguments and writes the --snap file: the real pictures/ is never touched.
fn lock_tree(name: &str) -> PathBuf {
    let root = scratch(name);
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in ["scripts", "src", "pictures"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::fs::copy(here.join("scripts/picture-lock.sh"), root.join("scripts/picture-lock.sh")).unwrap();
    std::fs::copy(here.join("src/picture_tests.rs"), root.join("src/picture_tests.rs")).unwrap();
    std::fs::write(
        root.join("scripts/isolated-test-runner.py"),
        "import sys, pathlib\nargs = sys.argv[1:]\npathlib.Path('runner-args').open('a').write(' '.join(args) + '\\n')\n\
         pathlib.Path(args[args.index('--snap') + 1]).write_bytes(b'png')\n",
    )
    .unwrap();
    root
}

fn lock(root: &Path, scenes: &[&str]) -> std::process::Output {
    std::process::Command::new("sh")
        .arg(root.join("scripts/picture-lock.sh"))
        .args(scenes)
        .env("LOCUST_NATIVE_BIN", "/bin/sh")
        .output()
        .expect("run picture-lock.sh")
}

#[test]
fn the_lock_script_renders_locked_scenes_at_the_tests_time_and_scale_through_the_isolated_runner() {
    let root = lock_tree("lock");
    std::fs::write(root.join("pictures/people.new.png"), b"left by a failing test").unwrap();
    std::fs::write(root.join("pictures/people.diff.png"), b"left by a failing test").unwrap();
    let out = lock(&root, &["settings", "people"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let runs = std::fs::read_to_string(root.join("runner-args")).expect("the isolated runner drew them");
    let runs: Vec<&str> = runs.lines().collect();
    assert_eq!(runs.len(), 2, "{runs:?}");
    for (run, scene) in runs.iter().zip(["settings", "people"]) {
        let picture = root.join(format!("pictures/{scene}.png"));
        assert_eq!(
            *run,
            format!("/bin/sh --scene {scene} --snap {} --at {AT} --scale {SCALE}", picture.display()),
            "the approved picture is drawn as the test draws it"
        );
        assert!(picture.is_file());
    }
    assert!(!root.join("pictures/people.new.png").exists() && !root.join("pictures/people.diff.png").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_lock_script_refuses_a_scene_the_tests_do_not_lock_and_writes_nothing() {
    let root = lock_tree("refuse");
    // An UNLOCKED key, a prefix of a locked name, an unknown name; and a good one beside a bad one.
    for scenes in [&["settings-meta"][..], &["context-menu-compact"], &["sett"], &["nope"], &["empty", "nope"]] {
        let out = lock(&root, scenes);
        assert_eq!(out.status.code(), Some(2), "{scenes:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("is not a locked scene"), "{scenes:?}");
    }
    assert!(!root.join("runner-args").exists(), "nothing was rendered");
    assert_eq!(std::fs::read_dir(root.join("pictures")).unwrap().count(), 0, "nothing was approved");
    let _ = std::fs::remove_dir_all(&root);
}

/* ---------------------------------------------------------------- Electron's references (notes/PICTURES.md, "The element compare") */

fn electron_refs_script() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/electron-refs.mjs")).expect("electron-refs.mjs")
}

/// The names electron-refs.mjs's `SCENES` map draws: its entries, one per line, two spaces in, up to the map's close.
fn electron_scene_names(script: &str) -> Vec<String> {
    let start = script.find("\nconst SCENES = {").expect("a SCENES map in electron-refs.mjs");
    let body = &script[start..start + script[start..].find("\n}\n").expect("the SCENES map closes")];
    body.lines()
        .filter_map(|line| line.strip_prefix("  ").filter(|l| !l.starts_with(' ')))
        .filter_map(|line| line.split_once(": {").map(|(name, _)| name.trim_matches('\'').to_owned()))
        .collect()
}

#[test]
fn every_electron_reference_has_a_scene_in_the_committed_script() {
    // Four references (thread-command, thread-failed, thread-plan, thread-stop) were once drawn by a copy of the script
    // that was never committed, so nobody could rebuild them. Every reference names its scene in the script.
    let names = electron_scene_names(&electron_refs_script());
    assert!(names.len() >= 15, "{names:?}");
    let pictures: Vec<String> = std::fs::read_dir(pictures_dir().join("electron"))
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".png").map(str::to_owned))
        .collect();
    assert!(pictures.len() >= 15, "{pictures:?}");
    let orphans: Vec<&String> = pictures.iter().filter(|p| !names.contains(p)).collect();
    assert!(orphans.is_empty(), "pictures/electron has references no SCENES entry can rebuild: {orphans:?}");
    for orphan in ["thread-command", "thread-failed", "thread-plan", "thread-stop"] {
        assert!(names.iter().any(|n| n == orphan), "{orphan}");
    }
    // The reader itself: an entry left out of the map, or a picture with no entry, is seen.
    let without = electron_refs_script().replace("  'thread-plan': {", "  // 'thread-plan': {");
    assert!(!electron_scene_names(&without).iter().any(|n| n == "thread-plan"));
}

#[test]
fn every_electron_render_is_drawn_from_the_one_referee() {
    let script = electron_refs_script();
    let compare = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/parity-compare.mjs")).unwrap();
    let referee = |text: &str| -> String {
        let at = text.find("REFEREE = '").expect("a REFEREE") + "REFEREE = '".len();
        text[at..at + 40].to_owned()
    };
    assert_eq!(referee(&script), "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f");
    assert_eq!(referee(&compare), referee(&script), "the compare checks dumps against the same referee");
    // Drawn from an archive of the referee (or a checkout proven to be at it), never from this checkout's apps/desktop.
    assert!(script.contains("['archive', REFEREE, 'apps/desktop'"), "the archive is the referee's");
    assert!(script.contains("const REPO = referee ? resolve(referee) : join(work, 'referee')"), "no path draws this checkout's apps/desktop");
    assert!(script.contains(") !== REFEREE) {"), "a --referee checkout is held to the commit");
    // No other commit is named anywhere a render could be drawn from.
    let commits = script.split(|c: char| !c.is_ascii_hexdigit()).filter(|w| w.len() >= 9 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()));
    for commit in commits {
        assert!(referee(&script).starts_with(commit), "electron-refs.mjs names another commit: {commit}");
    }
}

#[test]
fn every_locked_name_draws_the_same_scene_through_the_headless_table() {
    // picture-lock.sh pins pictures/NAME.png through `--scene NAME` (crate::SCENES); the tests render LOCKED's function.
    // If the two disagree, a re-pin approves one scene while its test holds another.
    for (name, locked) in LOCKED {
        let headless = crate::SCENES.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} has no --scene"));
        assert!(std::ptr::fn_addr_eq(headless.1, *locked), "--scene {name} draws a different scene than its picture test locks");
    }
}

/// `scene` drawn at the locked time after `script` (rune's script: pointer moves, clicks, keys), as `--snap` does.
fn render_after(scene: &str, script: &str) -> Image {
    let base = std::env::temp_dir().join(format!("locust-picture-{}-scripted-{scene}", std::process::id()));
    let (out, steps) = (base.with_extension("png"), base.with_extension("script.json"));
    std::fs::write(&steps, script).unwrap();
    let args = ["--scene", scene, "--script", &steps.to_string_lossy(), "--snap", &out.to_string_lossy(), "--at", AT, "--scale", SCALE];
    crate::picture_render(LOCKED, args.iter().map(|a| a.to_string()).collect());
    let image = Image::read_png(&out).unwrap_or_else(|e| panic!("{scene}: the render was not written: {e}"));
    let _ = (std::fs::remove_file(&out), std::fs::remove_file(&steps));
    image
}

// case: shell.css:16497 `.lc-link:hover` — under the pointer a reply link keeps its ink and its underline goes from 45%
// to the full ink (COLIN-ASKS row 37). The pointer rests on "design notes" (a Markdown paragraph) and on "window notes"
// (a paragraph with inline maths, drawn by reply_actions::wire_inline_links); the pixels that change are the
// underline's, and they are the reply's text colour, never green; at rest they are the ink at 45% over the page.
#[test]
fn a_reply_link_under_the_pointer_draws_its_underline_in_the_full_ink() {
    let rest = render_after("reply-links", r#"[{"t":0.2,"type":"move","x":40,"y":600}]"#);
    let measured = render("reply-links");
    // shell.css:17152–17157 preserves the written blank line before the
    // inline-math paragraph. Track each real text row instead of moving
    // the probe to another set of coordinates when the paragraph moves.
    for name in ["design notes", "window notes"] {
        let link = measured.tree["elements"].as_array().unwrap().iter()
            .find(|item| item["role"] == "link" && item["text"] == format!("{name} (example.com)"))
            .unwrap_or_else(|| panic!("no positioned link for {name}"));
        let rect = link["rect"].as_array().unwrap();
        let left = rect[0].as_f64().unwrap();
        let top = rect[1].as_f64().unwrap();
        let width = rect[2].as_f64().unwrap();
        let height = rect[3].as_f64().unwrap();
        let (x, y) = (left + width / 2.0, top + height / 2.0);
        let xs = left.floor() as u32..(left + width).ceil() as u32;
        let ys = top.floor() as u32..(top + height + 4.0).ceil() as u32;
        let hover = render_after("reply-links", &format!(r#"[{{"t":0.2,"type":"move","x":{x},"y":{y}}}]"#));
        let px = |img: &Image, x: u32, y: u32| {
            let i = ((y * img.width + x) * 3) as usize;
            [img.rgb[i] as i32, img.rgb[i + 1] as i32, img.rgb[i + 2] as i32]
        };
        let ink = [0xf2, 0xef, 0xe9];
        let (mut most, mut at) = (0, (0, 0));
        for y in ys.clone() {
            for x in xs.clone() {
                let (a, b) = (px(&rest, x, y), px(&hover, x, y));
                let d = (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap();
                if d > most {
                    (most, at) = (d, (x, y));
                }
            }
        }
        assert!(most > 40, "{name}: nothing under the link changed with the pointer on it (largest change {most})");
        let seen = px(&hover, at.0, at.1);
        assert!(
            (0..3).all(|c| (seen[c] - ink[c]).abs() <= 40),
            "{name}: the link under the pointer changed to {seen:?} at {at:?}, not the reply's ink {ink:?}"
        );
        let page = px(&rest, at.0, at.1 + 4);
        let blend: Vec<i32> = (0..3).map(|c| page[c] + (ink[c] - page[c]) * 45 / 100).collect();
        let resting = px(&rest, at.0, at.1);
        assert!(
            (0..3).all(|c| (resting[c] - blend[c]).abs() <= 24),
            "{name}: the resting underline is {resting:?} at {at:?}, not the ink at 45% over the page ({blend:?})"
        );
    }
}

// case: App.tsx:10439–10442, BrowserToggle.tsx:21–28 and shell.css:15856–15878 —
// Activity and Browser use the same muted rest and primary hover ink.
#[test]
fn activity_and_browser_paint_electrons_rest_and_hover_ink() {
    const CSS: &str = include_str!("../../desktop/src/renderer/src/shell.css");
    let ink = |selector: &str| {
        let rule = CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap();
        rule.lines().find_map(|line| line.trim().strip_prefix("color: var(--lc-"))
            .unwrap().trim_end_matches(");")
    };
    let rest = ink(".lc-headicon");
    let hover = ink(".lc-headicon:hover:not(:disabled)");
    let rgb = |dark, name| {
        let color = crate::look::tokens(dark).color(name).hex();
        let hex = color.trim_start_matches('#');
        std::array::from_fn::<u8, 3, _>(|i| u8::from_str_radix(&hex[i*2..i*2+2], 16).unwrap())
    };
    let distance = |image: &Image, rect: [u32; 4], target: [u8; 3]| {
        let [x, y, right, bottom] = rect;
        (y..bottom).flat_map(|yy| (x..right).map(move |xx| (yy * image.width + xx) as usize * 3))
            .map(|i| (0..3).map(|c| image.rgb[i+c].abs_diff(target[c])).max().unwrap()).min().unwrap()
    };
    for (dark, scene) in [(true, "thread-rich"), (false, "thread-rich-light")] {
        let resting = render(scene);
        for key in ["inspector-open", "browser-toggle"] {
            let [rect] = rects_of(&resting.tree, &[key], 1.0)[..] else { panic!("{key} missing or duplicated") };
            let [x, y, right, bottom] = rect;
            let at = format!(r#"[{{"t":0.25,"type":"move","x":{},"y":{}}}]"#, (x + right) / 2, (y + bottom) / 2);
            let pointed = render_after(scene, &at);
            let (muted, primary) = (rgb(dark, rest), rgb(dark, hover));
            assert!(distance(&resting.image, rect, muted) < 20, "{key} rest lacks Electron's muted ink ({scene})");
            assert!(distance(&resting.image, rect, primary) >= 20, "{key} rests in bright ink ({scene})");
            assert!(distance(&pointed, rect, primary) < 20, "{key} hover lacks Electron's primary ink ({scene})");
        }
    }
}

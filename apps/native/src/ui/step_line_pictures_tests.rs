//! The small pictures at the right end of a closed step line (Colin, 24 Dec 2026, from Claude's own rows;
//! docs/KNOWN-DIFFERENCES.md). Electron shows a step's pictures only once the step is open.

use super::*;
use super::tests::{state_in_folder, tool};
use std::time::{Duration, Instant};

const RED: [u8; 4] = [220, 20, 20, 255];
const BLUE: [u8; 4] = [20, 20, 220, 255];
type Window = Box<rune::Runtime<State>>;

thread_local! {
    /// The run of steps the window draws: its state is the app's own, so every press lands as it does there.
    static ITEMS: std::cell::RefCell<Vec<ledger::Item>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn picture(dir: &Path, name: &str, w: u32, h: u32, top: [u8; 4], rest: [u8; 4]) {
    ::image::RgbaImage::from_fn(w, h, |_, y| ::image::Rgba(if y < h / 4 { top } else { rest })).save(dir.join(name)).unwrap();
}
fn window(s: State, items: Vec<ledger::Item>) -> Window {
    ITEMS.set(items);
    let mut rt = Box::new(rune::Runtime::new(
        s,
        |s, _| ITEMS.with_borrow(|items| activity_group(items, &Palette::new(true), s, "conv")),
        (700.0, 700.0),
        rune::Env::new(true, 1.0),
    ));
    rt.frame(0.0);
    rt
}
fn small(rt: &Window) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("step-picture:"))).collect()
}
fn names(rt: &Window) -> Vec<String> {
    small(rt).iter().map(|e| e.key.as_deref().unwrap().trim_start_matches("step-picture:").to_owned()).collect()
}
fn older(rt: &Window) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("step-pictures-more/"))).and_then(|e| e.text)
}
fn whole(rt: &Window) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("picture:"))).count()
}
/// The kept preview of one picture: its size in pixels, and the pixels.
fn kept(s: &State, path: &str) -> rune::Image {
    match small_picture(s, None, path) { Small::Drawn(image) => image, _ => panic!("{path} has no preview") }
}

#[test]
fn a_closed_step_line_ends_in_its_newest_three_pictures_and_counts_the_older_ones() {
    let (s, dir) = state_in_folder();
    let items: Vec<_> = (0..5).map(|n| {
        picture(&dir.0, &format!("shot{n}.png"), 60, 40, RED, BLUE);
        tool(&format!("t{n}"), "Read", &format!("shot{n}.png"))
    }).collect();
    let rt = window(s, items);
    assert_eq!(names(&rt), ["shot2.png", "shot3.png", "shot4.png"], "the newest three, oldest first");
    assert_eq!(older(&rt).as_deref(), Some("+2"));
    assert_eq!(whole(&rt), 0, "the whole pictures wait for the step to open");
    let drawn = small(&rt);
    assert_eq!((drawn[0].role, drawn[0].label.as_deref(), drawn[0].focusable), ("button", Some("Open shot2.png"), true));
    // At the right end of the same line, clear of the words, one height, with an edge of their own.
    let line = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("step-line/conv/group/t0")).expect("the line");
    let words = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("fold/conv/group/t0")).expect("the disclosure");
    let group = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conv/group/t0")).expect("the group");
    assert!(line.rect[2] > 600.0 && (line.rect[2] - group.rect[2]).abs() < 0.5, "the line takes the whole column: {:?}", line.rect);
    let last = drawn[2].rect;
    assert!((last[0] + last[2] - line.rect[0] - line.rect[2]).abs() < 0.5, "{last:?} in {:?}", line.rect);
    assert!(words.rect[0] + words.rect[2] < drawn[0].rect[0]);
    for e in &drawn {
        assert!((e.rect[2] - 35.0).abs() < 0.5 && (e.rect[3] - SMALL_HEIGHT - 2.0).abs() < 0.5, "a 3:2 picture's preview in its frame: {:?}", e.rect);
        assert_eq!(e.border_width, 1.0);
        assert_eq!(e.border, crate::look::tokens(true).color("border-card"));
        assert!((e.rect[1] + e.rect[3] / 2.0 - words.rect[1] - words.rect[3] / 2.0).abs() <= 1.0, "centred on the words");
    }
}

#[test]
fn three_pictures_need_no_count_and_one_read_twice_stands_once_where_it_was_last_read() {
    let (s, dir) = state_in_folder();
    for name in ["a.png", "b.png", "c.png"] { picture(&dir.0, name, 60, 40, RED, BLUE); }
    let rt = window(s, vec![tool("t0", "Read", "a.png"), tool("t1", "Read", "b.png"), tool("t2", "Read", "c.png"), tool("t3", "Read", "a.png")]);
    assert_eq!(names(&rt), ["b.png", "c.png", "a.png"]);
    assert_eq!(older(&rt), None);
}

#[test]
fn a_picture_that_cannot_be_shown_takes_no_place_on_the_line() {
    let (s, dir) = state_in_folder();
    std::fs::write(dir.0.join("broken.png"), b"not a picture").unwrap();
    let rt = window(s, vec![tool("t0", "Read", "chart.png"), tool("t1", "Read", "../outside.png"), tool("t2", "Read", "missing.png"),
        tool("t3", "Read", "broken.png"), tool("t4", "Read", "notes.md"), tool("t5", "Grep", "after.png")]);
    assert_eq!(names(&rt), ["chart.png"]);
    assert_eq!(older(&rt), None, "nothing older is promised");
    let (s, _dir) = state_in_folder();
    let rt = window(s, vec![tool("t0", "Read", "missing.png"), tool("t1", "Bash", "ls")]);
    assert!(small(&rt).is_empty());
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("step-pictures/"))), "no empty strip");
}

#[test]
fn opening_the_step_swaps_the_previews_for_the_whole_pictures_and_keeps_the_keyboard_where_it_was() {
    let (s, _dir) = state_in_folder();
    let mut rt = window(s, vec![tool("t1", "Read", "chart.png")]);
    let focused = |rt: &Window| rt.elements().iter().any(|e| e.key.as_deref() == Some("fold/conv/group/t1") && e.focused);
    rt.key(rune::Key::Tab.into());
    rt.frame(0.0);
    assert!(focused(&rt), "the line comes before its pictures");
    rt.key(rune::Key::Enter.into());
    for _ in 0..25 { rt.frame(0.016); }
    assert_eq!((whole(&rt), small(&rt).len()), (1, 0));
    assert!(focused(&rt));
    rt.key(rune::Key::Enter.into());
    for _ in 0..40 { rt.frame(0.016); }
    assert_eq!((whole(&rt), small(&rt).len()), (0, 1));
    assert!(focused(&rt));
}

#[test]
fn pressing_a_preview_opens_that_picture_and_leaves_the_step_closed() {
    let (s, _dir) = state_in_folder();
    let mut rt = window(s, vec![tool("t1", "Read", "chart.png"), tool("t2", "Read", "after.png")]);
    let (x, y) = rt.find("step-picture:after.png").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..25 { rt.frame(0.016); }
    let (target, body) = rt.state.file_view.clone().expect("the viewer opened");
    assert_eq!((target.path.as_str(), body), ("after.png", Ok(String::new())));
    assert_eq!((whole(&rt), small(&rt).len()), (0, 2));
}

// A Retina screenshot is 24 MB decoded: a long conversation keeps only what its lines draw.
#[test]
fn only_the_shrunk_pixels_are_kept_whatever_the_pictures_own_size() {
    let (s, dir) = state_in_folder();
    picture(&dir.0, "wide.png", 1600, 400, RED, BLUE);
    picture(&dir.0, "tall.png", 200, 1600, RED, BLUE);
    picture(&dir.0, "plain.png", 600, 400, RED, BLUE);
    let height = (SMALL_HEIGHT * SMALL_SCALE) as u32;
    for (name, width) in [("wide.png", SMALL_WIDTHS.1), ("tall.png", SMALL_WIDTHS.0), ("plain.png", 33.0)] {
        assert_eq!(kept(&s, name).size(), Some([(width * SMALL_SCALE) as u32, height]), "{name}");
    }
    // A tall page shows its top; a wide strip its middle, all of its height.
    let (w, h, pixels) = read_small(&dir.0.join("tall.png")).unwrap();
    assert!(pixels.chunks_exact(4).all(|p| p == RED), "the top quarter of a tall page");
    assert_eq!(pixels.len(), (w * h * 4) as usize);
    let (w, h, pixels) = read_small(&dir.0.join("wide.png")).unwrap();
    assert_eq!(pixels[..4], RED);
    assert_eq!(pixels[((h - 1) * w * 4) as usize..][..4], BLUE);
    let mut strip = ::image::RgbaImage::from_pixel(1600, 100, ::image::Rgba(BLUE));
    for x in 700..900 { for y in 0..100 { strip.put_pixel(x, y, ::image::Rgba(RED)); } }
    strip.save(dir.0.join("strip.png")).unwrap();
    assert!(read_small(&dir.0.join("strip.png")).unwrap().2.chunks_exact(4).all(|p| p == RED), "the middle of a wide strip");
}

// A phone's photo is stored on its side with a mark that says how to turn it: its preview stands as the photo does.
#[test]
fn a_photo_with_a_turn_mark_is_drawn_upright() {
    let (_s, dir) = state_in_folder();
    let mut sideways = Vec::new();
    ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut sideways, 95)
        .encode_image(&::image::RgbImage::from_fn(160, 80, |x, _| ::image::Rgb(if x < 80 { [220, 20, 20] } else { [20, 20, 220] })))
        .unwrap();
    // The EXIF block goes right after the start marker: one entry, orientation 6 (turn a quarter clockwise).
    let tiff = [b"II*\0".as_slice(), &8u32.to_le_bytes(), &1u16.to_le_bytes(), &0x0112u16.to_le_bytes(), &3u16.to_le_bytes(),
        &1u32.to_le_bytes(), &6u32.to_le_bytes(), &0u32.to_le_bytes()].concat();
    let exif = [b"Exif\0\0".as_slice(), &tiff].concat();
    let block = [&[0xFF, 0xE1], ((exif.len() + 2) as u16).to_be_bytes().as_slice(), &exif].concat();
    let photo = dir.0.join("photo.jpg");
    std::fs::write(&photo, [&sideways[..2], &block, &sideways[2..]].concat()).unwrap();
    let (w, h, pixels) = read_small(&photo).unwrap();
    assert_eq!((w, h), ((SMALL_WIDTHS.0 * SMALL_SCALE) as u32, (SMALL_HEIGHT * SMALL_SCALE) as u32), "tall, as the photo is");
    let (top, foot) = (&pixels[..3], &pixels[((h - 1) * w * 4) as usize..][..3]);
    assert!(top[0] > 150 && top[2] < 90, "the photo's red end is at the top: {top:?}");
    assert!(foot[2] > 150 && foot[0] < 90, "and its blue end at the foot: {foot:?}");
}

#[test]
fn a_live_window_reads_two_at_a_time_off_its_own_thread_and_ends_with_all_three() {
    let (mut s, dir) = state_in_folder();
    let (wake, woken) = std::sync::mpsc::channel();
    set_waker(&s, std::sync::Arc::new(move || { let _ = wake.send(()); }));
    s.browser.initialized = true;
    s.picture_checks.live_capture = true;
    let items: Vec<_> = (0..5).map(|n| {
        picture(&dir.0, &format!("shot{n}.png"), 60, 40, RED, BLUE);
        tool(&format!("t{n}"), "Read", &format!("shot{n}.png"))
    }).collect();
    crate::workspace_image::take_disk_checks();
    let mut rt = window(s, items);
    assert_eq!(rt.state.picture_checks.small_reads.borrow().len(), SMALL_READERS);
    assert!(small(&rt).is_empty(), "nothing is claimed before it is read");
    let until = Instant::now() + Duration::from_secs(30);
    while names(&rt) != ["shot2.png", "shot3.png", "shot4.png"] {
        assert!(rt.state.picture_checks.small_reads.borrow().len() <= SMALL_READERS);
        assert!(!names(&rt).iter().any(|n| n == "shot0.png" || n == "shot1.png"), "an older one never stands in for one still coming");
        assert!(Instant::now() < until, "{:?}", names(&rt));
        rt.update_if(|s, _| poll_changed(s, 1.0));
        rt.frame(0.0);
        let _ = woken.recv_timeout(Duration::from_millis(50));
    }
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "the window's own thread read nothing");
}

#[test]
fn a_picture_still_being_read_keeps_its_place_from_an_older_one() {
    let (mut s, dir) = state_in_folder();
    s.browser.initialized = true;
    s.picture_checks.live_capture = true;
    let items: Vec<_> = (0..5).map(|n| {
        picture(&dir.0, &format!("shot{n}.png"), 60, 40, RED, BLUE);
        tool(&format!("t{n}"), "Read", &format!("shot{n}.png"))
    }).collect();
    // The newest picture's read is held until the test lets go.
    let folder = PathBuf::from(crate::activity_drawers::foot_workspace(&s).expect("the folder"));
    scope(&s, &folder);
    let (go, held) = std::sync::mpsc::channel::<()>();
    let job = s.picture_checks.scan.sibling();
    job.request((), move |()| { let _ = held.recv(); None });
    s.picture_checks.small_reads.borrow_mut().insert((None, small_key(&folder, "shot4.png")), job);
    let mut rt = window(s, items);
    let until = Instant::now() + Duration::from_secs(30);
    while names(&rt) != ["shot2.png", "shot3.png"] {
        assert!(!names(&rt).iter().any(|n| n == "shot0.png" || n == "shot1.png"), "an older one stands in: {:?}", names(&rt));
        assert!(Instant::now() < until, "{:?}", names(&rt));
        rt.update_if(|s, _| poll_changed(s, 1.0));
        rt.frame(0.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(older(&rt).as_deref(), Some("+2"), "the one still coming is not counted as older");
    drop(go);
}

#[test]
fn a_picture_written_again_gets_a_new_preview_even_when_the_first_read_caught_it_half_written() {
    let (mut s, dir) = state_in_folder();
    s.browser.initialized = true;
    picture(&dir.0, "shot.png", 60, 40, RED, RED);
    std::fs::write(dir.0.join("half.png"), &std::fs::read(dir.0.join("shot.png")).unwrap()[..40]).unwrap();
    let mut rt = window(s, vec![tool("t1", "Read", "half.png"), tool("t2", "Read", "shot.png")]);
    assert_eq!(names(&rt), ["shot.png"]);
    picture(&dir.0, "shot.png", 40, 80, BLUE, BLUE);
    picture(&dir.0, "half.png", 60, 40, BLUE, BLUE);
    let until = Instant::now() + Duration::from_secs(30);
    let mut now = 1.0;
    while names(&rt).len() < 2 || (small(&rt)[1].rect[2] - SMALL_WIDTHS.0 - 2.0).abs() > 0.5 {
        assert!(Instant::now() < until, "{:?} {:?}", names(&rt), small(&rt).iter().map(|e| e.rect).collect::<Vec<_>>());
        rt.update_if(|s, _| poll_changed(s, now));
        rt.frame(0.1); // the previews slide to their new places
        now += 1.0;
        std::thread::yield_now();
    }
    assert_eq!(names(&rt), ["half.png", "shot.png"]);
    let (half, shot) = (small(&rt)[0].rect, small(&rt)[1].rect);
    assert!(half[0] + half[2] < shot[0], "side by side: {half:?} {shot:?}");
}

// a-cloud-turn-says-where-it-ran.test.tsx: a file that is on the cloud computer is offered from nowhere here, even when
// this folder holds one of the same name.
#[test]
fn a_cloud_turns_step_line_shows_no_picture_from_this_computer_until_its_change_is_home() {
    for (outcome, here) in [("there", false), ("working", false), ("home", true)] {
        let (mut s, dir) = state_in_folder();
        let store = locust_core::store::Store::with_codex(dir.0.join("native"), dir.0.join("electron"), vec![]).unwrap();
        std::fs::create_dir_all(store.electron()).unwrap();
        std::fs::write(store.electron().join("cloud-turns.json"), serde_json::json!({
            "tasks": {"t_ab12cd34ef56": {"taskId": "t_ab12cd34ef56", "codespace": "locust-hearth-x7q9", "repo": "acme/hearth", "branch": "main"}},
            "turns": {"mission_1": {"missionId": "mission_1", "taskId": "t_ab12cd34ef56", "state": outcome}},
        }).to_string()).unwrap();
        s.data = Some(store);
        ITEMS.set(vec![tool("t1", "Read", "chart.png")]);
        let mut rt: Window = Box::new(rune::Runtime::new(
            s,
            |s, _| ITEMS.with_borrow(|items| crate::activity_drawers::activity_group_for_thread(items, &Palette::new(true), s, "conv",
                locust_core::steps_fold::GroupPosition::Ordinary, Some("mission_1"))),
            (700.0, 700.0),
            rune::Env::new(true, 1.0),
        ));
        rt.frame(0.0);
        assert_eq!(names(&rt), if here { vec!["chart.png"] } else { vec![] }, "{outcome}");
    }
}

//! `a-thread-shows-local-pictures.test.tsx`, drawn: a step's pictures and a reply's local pictures.

use super::*;

/// A 4x2 red PNG, made by hand here, never a real screenshot.
const TINY_PNG: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 6, 0, 0, 0, 127, 168, 125, 99, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 56, 161, 161, 241, 31, 25, 51, 160, 11, 0, 0, 25, 213, 16, 185, 253, 47, 204, 55, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

fn tiny_png() -> Vec<u8> {
    TINY_PNG.to_vec()
}

pub(super) struct Folder(pub(super) std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn state_in_folder() -> (State, Folder) {
    let dir = std::env::temp_dir().join(format!("locust-pictures-{}", crate::composer::new_queue_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("chart.png"), tiny_png()).unwrap();
    std::fs::write(dir.join("after.png"), tiny_png()).unwrap();
    std::fs::write(dir.join("notes.md"), "words").unwrap();
    let mut s = State::default();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    s.teammates = vec![Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(dir.to_string_lossy().into_owned()),
    }];
    s.selected = 0;
    s.conversations.insert("tm_codec".into(), Conversation::default());
    (s, Folder(dir))
}

pub(super) fn tool(id: &str, name: &str, summary: &str) -> ledger::Item {
    ledger::Item::Tool {
        name: name.into(),
        status: ledger::Status::Done,
        summary: summary.into(),
        detail: Box::new(ledger::ToolDetail { id: id.into(), finished: true, ..Default::default() }),
    }
}

fn pictures_drawn(items: &[ledger::Item], s: State) -> (Vec<String>, String) {
    let mut rt = rune::Runtime::new(
        (s, items.to_vec()),
        |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
        (700.0, 700.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    let pictures = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picture:"))).map(|e| e.label.clone().unwrap_or_default()).collect();
    let words = elements.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    (pictures, words)
}

// ActivityCard.tsx:550–555,1018: thumbnails are children of the open disclosure, never the folded line.
#[test]
fn a_step_that_read_a_picture_keeps_its_line_while_folded() {
    let (s, _dir) = state_in_folder();
    let (pictures, words) = pictures_drawn(&[tool("t1", "Read", "chart.png"), tool("t2", "Bash", "ls")], s);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert!(words.contains("Read a file, listed a folder"), "{words}");
}

#[test]
fn two_pictures_show_in_their_expanded_rows() {
    let (mut s, _dir) = state_in_folder();
    s.activity_open.insert("conv/group/t1".into(), true);
    let (pictures, _) = pictures_drawn(&[tool("t1", "Read", "chart.png"), tool("t2", "view_file", "after.png")], s);
    assert_eq!(pictures, ["Open chart.png", "Open after.png"]);
}

#[test]
fn a_picture_that_may_not_be_drawn_leaves_the_step_as_it_was() {
    let (mut s, _dir) = state_in_folder();
    s.activity_open.insert("conv/group/t1".into(), true);
    let (pictures, _) = pictures_drawn(
        &[tool("t1", "Read", "../outside.png"), tool("t2", "Read", "missing.png"), tool("t3", "Read", "notes.md"), tool("t4", "Grep", "chart.png")],
        s,
    );
    assert!(pictures.is_empty(), "{pictures:?}");
}

#[test]
fn a_picture_is_held_to_320_points_and_never_enlarged_or_cropped() {
    // shell.css:23404: the cap is the available column, not an independent fixed width.
    let column = 700.0;
    assert_eq!(fitted([4, 2], column, PICTURE_MAX_HEIGHT), (4.0, 2.0), "never enlarged");
    assert_eq!(fitted([1000, 2000], column, PICTURE_MAX_HEIGHT), (160.0, 320.0), "a tall screenshot keeps its shape");
    assert_eq!(fitted([2400, 1200], column, PICTURE_MAX_HEIGHT), (640.0, 320.0), "height binds before width");
}

#[test]
fn a_step_has_no_separate_six_picture_cap() {
    // ActivityCard.tsx:1016–1024: every shown eligible row gets its own picture.
    let (mut s, dir) = state_in_folder();
    let items: Vec<ledger::Item> = (0..8)
        .map(|n| {
            std::fs::write(dir.0.join(format!("shot{n}.png")), tiny_png()).unwrap();
            tool(&format!("t{n}"), "Read", &format!("shot{n}.png"))
        })
        .collect();
    s.activity_open.insert("conv/group/t0".into(), true);
    let (pictures, _) = pictures_drawn(&items, s);
    assert_eq!(pictures.len(), items.len());
}

fn reply_drawn(body: &str, s: State) -> (Vec<String>, String) {
    let body = body.to_owned();
    let mut rt = rune::Runtime::new(
        (s, body),
        |(s, body), _| crate::reply_actions::reply_markdown_for_tests(s, body, &Palette::new(true)),
        (700.0, 700.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    let pictures = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picture:"))).map(|e| e.label.clone().unwrap_or_default()).collect();
    let words = elements.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    (pictures, words)
}

#[test]
fn a_replys_local_picture_is_drawn_with_its_alt_text_as_the_caption() {
    let (s, _dir) = state_in_folder();
    let (pictures, words) = reply_drawn("The result:\n\n![Revenue chart](chart.png)\n", s);
    assert_eq!(pictures, ["Open chart.png"]);
    assert!(words.contains("Revenue chart"), "{words}");
    assert!(!words.contains("!["), "{words}");
}

#[test]
fn a_reply_draws_no_outside_network_svg_or_missing_picture() {
    for src in ["../private.png", "https://example.com/graph.png", "x.svg", "missing.png"] {
        let (s, _dir) = state_in_folder();
        let (pictures, _) = reply_drawn(&format!("Before\n\n![chart]({src})\n\nafter."), s);
        assert!(pictures.is_empty(), "{src}: {pictures:?}");
    }
}

#[test]
fn a_picture_written_as_code_stays_its_words() {
    let (s, _dir) = state_in_folder();
    let (pictures, words) = reply_drawn("`![literal](chart.png)`", s);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert!(words.contains("![literal](chart.png)"), "{words}");
}

/// Mount the real reply before inspecting its picture strip and inline labels.
fn link_strip_window(body: &str, s: State, live: bool) -> rune::Runtime<(State, String, bool)> {
    let body = body.to_owned();
    let mut rt = rune::Runtime::new(
        (s, body, live),
        |(s, body, live), _| {
            if *live {
                crate::reply_actions::live_reply_markdown_for_tests(s, body, &Palette::new(true))
            } else {
                crate::reply_actions::reply_markdown_for_tests(s, body, &Palette::new(true))
            }
        },
        (700.0, 700.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn link_strip_drawn(body: &str, s: State, live: bool) -> (Vec<String>, Vec<(String, Option<String>)>, String) {
    inspect_link_strip(&link_strip_window(body, s, live))
}

fn inspect_link_strip(rt: &rune::Runtime<(State, String, bool)>) -> (Vec<String>, Vec<(String, Option<String>)>, String) {
    let elements = rt.elements();
    let pictures = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("/link-picture:"))).map(|e| e.label.clone().unwrap_or_default()).collect();
    let links = elements.iter().filter(|e| e.role == "link").map(|e| (e.key.clone().unwrap_or_default(), e.help.clone())).collect();
    let words = elements.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    (pictures, links, words)
}

/// Electron's PictureLinkLabel is a span, not a primary link (ThreadItems.tsx:633–639).
/// Drive a real pointer across the mounted text so the span itself has to say where it goes.
fn passive_picture_label<S: 'static>(rt: &mut rune::Runtime<S>, text: &str, href: &str) {
    let all = rt.elements();
    assert!(!all.iter().any(|e| e.role == "link" && e.key.as_deref() == Some(href)),
        "a file picture is not a primary link");
    let line = all.iter().find(|e| e.text.as_deref().is_some_and(|words| words.contains(text)))
        .expect("the written label stays in the reply");
    let [x, y, w, h] = line.rect;
    for offset in (2..w.ceil().min(720.0) as i32).step_by(5) {
        rt.pointer_move(x + offset as f32, y + h / 2.0);
        rt.frame(0.0);
        for _ in 0..25 { rt.frame(0.05); }
        if let Some((words, _)) = rt.help_tooltip() && words == href { return; }
    }
    panic!("no passive label says its exact path: {href}");
}

#[test]
fn a_file_url_picture_link_inside_the_folder_shows_under_the_reply_with_its_words_as_caption() {
    // case: draws a file-URL picture inside the folder as a thumbnail, keeping the link and using its words as the caption
    let (s, dir) = state_in_folder();
    let href = format!("file://{}", dir.0.join("chart.png").to_string_lossy());
    let body = format!("Lineup: [lineup-2.png]({href})");
    let mut reply = link_strip_window(&body, s, false);
    let (pictures, links, words) = inspect_link_strip(&reply);
    assert_eq!(pictures, ["Open lineup-2.png"]);
    // The link stays in the words, and the caption repeats them under the picture.
    assert!(words.contains("Lineup: lineup-2.png"), "{words}");
    assert!(words.lines().any(|line| line == "lineup-2.png"), "{words}");
    // a-reply-shows-the-pictures-it-links.test.tsx:61–70 keeps the caption, an inline
    // lc-linklabel, and title=href. replyPictures.ts:100–103 keeps the path even when shown.
    assert!(links.is_empty(), "the thumbnail opens, not the inline label");
    passive_picture_label(&mut reply, "Lineup: lineup-2.png", &href);
    // And in the thread itself, where a teammate's reply is drawn (messages.rs, Thread.tsx:338).
    let (mut s, _other) = state_in_folder();
    s.teammates[0].folder = Some(dir.0.to_string_lossy().into_owned());
    let items = vec![ledger::Item::Assistant { item_id: "a1".into(), text: format!("Lineup: [lineup-2.png]({href})"), r#final: true }];
    let mut rt = rune::Runtime::new((s, items), |(s, items), _| message_column(items, "Codec", &Palette::new(true), s), (800.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let shown: Vec<String> = rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("/link-picture:"))).map(|e| e.label.clone().unwrap_or_default()).collect();
    assert_eq!(shown, ["Open lineup-2.png"]);
}

#[test]
fn a_picture_link_outside_the_folder_keeps_the_link_and_says_why() {
    // case: keeps only the link for a picture outside the folders, and says why on hover
    let (s, _dir) = state_in_folder();
    let (pictures, links, _) = link_strip_drawn("See [secret](../private-1-dec.png).", s, false);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert_eq!(links, [("../private-1-dec.png".to_owned(), Some("../private-1-dec.png\n\nPicture not shown: Outside the workspace.".to_owned()))]);
}

#[test]
fn a_missing_picture_link_keeps_the_link_with_the_reason() {
    // case: keeps the link with the reason for a missing file
    let (s, _dir) = state_in_folder();
    let (pictures, links, _) = link_strip_drawn("[gone.png](rounds/gone.png)", s, false);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert_eq!(links[0].1.as_deref(), Some("rounds/gone.png\n\nPicture not shown: No such file."));
}

#[test]
fn a_link_that_is_not_a_local_picture_is_unchanged() {
    // case: leaves a link that is not a local picture exactly as it was
    let (s, _dir) = state_in_folder();
    let asked = s.link_pictures.clone();
    let (pictures, links, _) = link_strip_drawn("Read [the notes](notes.md) and [the chart](https://example.com/chart.png).", s, false);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked for a link that is not a local picture");
    assert_eq!(links, [("notes.md".to_owned(), None), ("https://example.com/chart.png".to_owned(), Some("example.com".to_owned()))]);
}

#[test]
fn a_reply_still_arriving_reads_and_draws_no_linked_picture() {
    // case: asks for nothing while the reply is still arriving, and draws the strip once it is final
    let (s, _dir) = state_in_folder();
    let asked = s.link_pictures.clone();
    let (pictures, _, _) = link_strip_drawn("Lineup: [chart](chart.png)\n\nMore words coming", s, true);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked while the words are arriving");
    let (s, _dir) = state_in_folder();
    let (pictures, _, _) = link_strip_drawn("Lineup: [chart](chart.png)\n\nMore words coming", s, false);
    assert_eq!(pictures, ["Open chart"]);
}

#[test]
fn a_file_url_image_span_draws_by_its_path() {
    // case: draws a file-URL image span by its path, so the host is never handed a URL
    let (s, dir) = state_in_folder();
    let (pictures, _) = reply_drawn(&format!("![Revenue chart](file://{})", dir.0.join("chart.png").to_string_lossy()), s);
    // ThreadItems.tsx:294 normalizes the URL before ThreadImage.tsx:11 uses it as the action and title.
    assert_eq!(pictures, [format!("Open {}", dir.0.join("chart.png").display())]);
}

/// The same reply drawn where Electron gives `AgentText` no `pictures` (a document, a file, a cloud answer): through
/// `reply_with_copy`, as activity_drawers.rs and claude_cloud_panel.rs draw it.
fn drawn_elsewhere(body: &str, s: State, passive_href: &str) -> (Vec<String>, Vec<(String, Option<String>)>) {
    let body = body.to_owned();
    let mut rt = rune::Runtime::new((s, body), |(s, body), _| crate::reply_actions::reply_with_copy(s, body, false, false, &Palette::new(true)), (700.0, 700.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let pictures = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("/link-picture:"))).map(|e| e.label.clone().unwrap_or_default()).collect();
    let links = elements.iter().filter(|e| e.role == "link").map(|e| (e.key.clone().unwrap_or_default(), e.help.clone())).collect();
    passive_picture_label(&mut rt, "lineup-2.png", passive_href);
    (pictures, links)
}

// a-reply-shows-the-pictures-it-links.test.tsx:105-110 on Electron main (3dd0bca): only Thread.tsx:338 passes
// `pictures`; ActivityCard, CloudTasks, DocPreview and FileViewer draw the same words with no strip and ask nothing.
#[test]
fn only_a_teammate_reply_has_a_strip_the_same_words_elsewhere_ask_for_nothing() {
    // case: only a teammate reply has a strip: the same words elsewhere ask for nothing
    let (s, dir) = state_in_folder();
    let href = format!("file://{}", dir.0.join("chart.png").to_string_lossy());
    let asked = s.link_pictures.clone();
    let (pictures, links) = drawn_elsewhere(&format!("[lineup-2.png]({href}) and [gone](rounds/gone.png)"), s, &href);
    assert!(pictures.is_empty(), "{pictures:?}");
    // replyPictures.ts:100–103: the passive absolute label still titles its destination,
    // but nothing says "Picture not shown" when the host was never asked.
    assert_eq!(links, [("rounds/gone.png".to_owned(), None)], "no primary action for the absolute label and no refusal to report");
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked outside a teammate's reply");
    // The same words in the thread do.
    let (s, dir) = state_in_folder();
    let href = format!("file://{}", dir.0.join("chart.png").to_string_lossy());
    let (pictures, _, _) = link_strip_drawn(&format!("[lineup-2.png]({href})"), s, false);
    assert_eq!(pictures, ["Open lineup-2.png"]);
}

// a-reply-shows-the-pictures-it-links.test.tsx:112-133 on Electron main (3dd0bca). Native asks the workspace reader
// (workspace_image.rs) for each local picture link and nothing else: a web link, or a web picture span, is never asked
// for. An answer is kept by the folder it was asked in, so one that comes back for the conversation the reply was
// drawn in before is never drawn for another.
#[test]
fn reads_through_the_host_reader_only_never_the_network_and_drops_a_late_answer() {
    // case: reads through the host reader only, never the network, and drops a late answer
    let (s, dir) = state_in_folder();
    std::fs::create_dir_all(dir.0.join("rounds")).unwrap();
    std::fs::copy(dir.0.join("chart.png"), dir.0.join("rounds/a.png")).unwrap();
    let asked = s.link_pictures.clone();
    let body = "[a](rounds/a.png) [gone](rounds/gone.png) [web](https://example.com/w.png) ![x](https://example.com/x.png)";
    let (pictures, links, _) = link_strip_drawn(body, s, false);
    assert_eq!(pictures, ["Open a"]);
    let mut paths: Vec<(std::path::PathBuf, String)> = asked.lock().unwrap().keys().cloned().collect();
    paths.sort();
    assert_eq!(paths, [(dir.0.clone(), "rounds/a.png".to_owned()), (dir.0.clone(), "rounds/gone.png".to_owned())]);
    assert!(links.iter().any(|(key, help)| key == "rounds/gone.png" && help.as_deref() == Some("rounds/gone.png\n\nPicture not shown: No such file.")), "{links:?}");
    // The conversation now works in another folder that has no rounds/a.png: the answer kept for the first is not drawn.
    let (mut s, other) = state_in_folder();
    s.link_pictures = asked.clone();
    let (pictures, links, _) = link_strip_drawn("[a](rounds/a.png)", s, false);
    assert!(pictures.is_empty(), "{pictures:?}");
    assert_eq!(links, [("rounds/a.png".to_owned(), Some("rounds/a.png\n\nPicture not shown: No such file.".to_owned()))]);
    assert!(asked.lock().unwrap().contains_key(&(other.0.clone(), "rounds/a.png".to_owned())));
}

#[test]
fn a_second_build_of_a_hundred_step_pictures_does_no_workspace_disk_work() {
    let (mut s, dir) = state_in_folder();
    let items: Vec<_> = (0..100).map(|n| {
        let path = format!("step-{n}.png");
        std::fs::write(dir.0.join(&path), tiny_png()).unwrap();
        s.activity_open.insert(format!("conv-{n}/group/picture-tool-{n}"), true);
        tool(&format!("picture-tool-{n}"), "Read", &path)
    }).collect();
    let mut rt = rune::Runtime::new(
        (s, items),
        |(s, items), _| col().children(items.iter().enumerate().map(|(n,item)| {
            activity_group(std::slice::from_ref(item), &Palette::new(true), s, &format!("conv-{n}"))
        })),
        (700.0, 16000.0), rune::Env::new(true, 1.0),
    );
    let picture_count = |rt: &rune::Runtime<(State, Vec<ledger::Item>)>| {
        rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picture:"))).count()
    };
    crate::workspace_image::take_disk_checks();
    rt.frame(0.0);
    assert_eq!(picture_count(&rt), 100);
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "the first resolution must not check disk on the window");
    assert!(rt.state.0.picture_checks.worker_checks.get() >= 100, "the worker really checked each picture");
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(picture_count(&rt), 100);
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "a redraw reread picture paths");
}

#[test]
fn a_picture_changed_on_disk_gets_a_new_decode_after_the_data_poll() {
    let (mut s, dir) = state_in_folder();
    s.browser.initialized = true;
    s.activity_open.insert("conv/group/picture".into(), true);
    let path = dir.0.join("chart.png");
    let mut rt = rune::Runtime::new(
        s, |s, _| activity_group(&[tool("picture", "Read", "chart.png")], &Palette::new(true), s, "conv"),
        (700.0,700.0), rune::Env::new(true,1.0),
    );
    rt.frame(0.0);
    let mut before = None;
    rt.update(|s,_| before = thread_picture(s, "chart.png"));
    let before = before.unwrap();
    assert_eq!(before.size(), Some([4,2]));
    rt.update_if(|s,_| poll_changed(s, 1.0));
    wait_for_scan(&rt.state);
    crate::workspace_image::take_disk_checks();
    rt.update_if(|s,_| poll_changed(s, 1.25));
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "stamp polling is bounded separately from data polling");
    ::image::RgbaImage::from_pixel(17,8,::image::Rgba([255,0,0,255])).save(&path).unwrap();
    rt.update_if(|s,tx| crate::poll_data(s, 2.0, tx));
    wait_for_scan(&rt.state);
    rt.update_if(|s,tx| crate::poll_data(s, 2.0, tx));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("picture:chart.png")));
    let mut after = None;
    rt.update(|s,_| after = thread_picture(s, "chart.png"));
    assert_eq!(after.unwrap().size(), Some([17,8]), "the changed file needs a new decode while the old handle is live");
    assert_eq!(before.size(), Some([4,2]));
}

#[test]
fn a_picture_deleted_and_drawn_again_comes_back() {
    let (mut rt, dir, _woke) = picture_window();
    let chart = dir.0.join("chart.png");
    let look = |rt: &mut rune::Runtime<State>, now: f64| {
        rt.update_if(|s, _| poll_changed(s, now));
        wait_for_scan(&rt.state);
        rt.update_if(|s, _| poll_changed(s, now + 0.25));
        rt.frame(0.0);
    };
    std::fs::remove_file(&chart).unwrap();
    look(&mut rt, 1.0);
    assert!(thread_picture(&rt.state, "chart.png").is_none(), "the file is gone");
    std::fs::write(&chart, tiny_png()).unwrap();
    look(&mut rt, 3.0);
    assert!(thread_picture(&rt.state, "chart.png").is_some(), "drawn again, so back");
}

#[test]
fn a_reply_draws_a_picture_whose_name_has_a_space_or_a_bracket() {
    for (name, written) in [("my chart.png", "<my chart.png>"), ("chart(1).png", "chart(1).png")] {
        let (s, dir) = state_in_folder();
        std::fs::write(dir.0.join(name), tiny_png()).unwrap();
        let (pictures, _) = reply_drawn(&format!("Here:\n\n![Revenue]({written})\n"), s);
        assert_eq!(pictures, [format!("Open {name}")]);
    }
}

#[test]
fn a_links_place_in_angle_brackets_is_not_taken_for_a_tag() {
    let kept = |line: &str| crate::markdown_prep::keep_html_as_words(line);
    assert_eq!(kept("[Notes](<my notes.md>) for <model>"), "[Notes](<my notes.md>) for \\<model>");
    assert_eq!(kept("[Notes](</div> and on"), "[Notes](\\</div> and on");
}

/// An unchanged scan intentionally sends no wake. In these fixtures wait
/// for worker settlement rather than assume it finished in one frame.
fn wait_for_scan(s: &State) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.picture_checks.scan.is_pending() {
        assert!(std::time::Instant::now() < until, "the stamp reader did not finish");
        std::thread::yield_now();
    }
}

fn picture_window() -> (Box<rune::Runtime<State>>, Folder, std::sync::mpsc::Receiver<()>) {
    let (mut s, dir) = state_in_folder();
    let (wake, woke) = std::sync::mpsc::channel();
    // The real presentation setup wires the worker's wake. No startup,
    // discovery, browser host, or provider is needed for this thread.
    s.demo = true;
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    // Static fixture decoding is waited for by the existing image path.
    // Observe only the revision reader's wake, not another decode's wake
    // which could race the initial frame.
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    s.demo = false;
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    s.models.insert("tm_codec".into(), vec![]);
    s.reduced_motion.set(true);
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
    s.conversations.get_mut("tm_codec").unwrap().turns = vec![
        ("You".into(), "Draw a chart".into()),
        ("Codec".into(), "![Chart](chart.png)".into()),
    ];
    s.conversations.get_mut("tm_codec").unwrap().conversation_id = Some("m_chart".into());
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)),
        (1000.0, 900.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    assert!(drawn_picture(&rt));
    while woke.try_recv().is_ok() {}
    (rt, dir, woke)
}

fn drawn_picture(rt: &rune::Runtime<State>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("picture:chart.png"))
}

// The existing data poll's cadence is not a second reader. With no
// pictures, not even an empty background request is queued.
#[test]
fn job216_an_empty_picture_scope_starts_no_stamp_read() {
    let mut s = State::default();
    s.picture_checks.held_read = Some(Box::new(|_| panic!("no picture was requested")));
    assert!(!poll_changed(&mut s, 1.0));
    assert!(s.picture_checks.held_read.is_some(), "an empty scope needs no worker");
    assert!(!s.picture_checks.scan.is_pending());
}

// An unchanged list needs no data wake, and the same second cannot
// queue a new read. A sentinel on the same slot observes completion
// after the worker has issued any possible wake, without sleeping.
#[test]
fn job216_an_unchanged_picture_neither_wakes_nor_rechecks_before_its_old_deadline() {
    use std::sync::mpsc;
    let (mut rt, _dir, woke) = picture_window();
    let (called, calls) = mpsc::channel();
    rt.update(move |s,_| s.picture_checks.held_read = Some(Box::new(move |path| {
        called.send(()).unwrap();
        crate::workspace_image::checked_picture_stamp(path)
    })));
    rt.update_if(|s,_| poll_changed(s, 1.0));
    calls.recv_timeout(Duration::from_secs(30)).expect("one due check");
    wait_for_scan(&rt.state);
    let (sentinel, finished) = mpsc::channel();
    rt.state.picture_checks.scan.request_opt((), move |()| {
        sentinel.send(()).unwrap();
        None
    });
    finished.recv_timeout(Duration::from_secs(30)).expect("the previous scan and its wake are finished");
    wait_for_scan(&rt.state);
    assert!(woke.try_recv().is_err(), "unchanged metadata needs no window wake");
    rt.update(|s,_| s.picture_checks.held_read = Some(Box::new(|_| panic!("a second scan was started early"))));
    rt.update_if(|s,_| poll_changed(s, 1.25));
    assert!(rt.state.picture_checks.held_read.is_some(), "the old one-second cadence is preserved");
    assert!(drawn_picture(&rt));
}

// AttachedImage.tsx:7–13,50–54: the host reads out of the renderer.
// Keep Native's extra revision polling asynchronous too: while one stat
// is held the image and real message box draw; the answer wakes the window.
#[test]
fn job216_a_held_picture_revision_does_not_block_the_composer_and_wakes_its_thread() {
    use std::sync::mpsc;
    let (mut rt, dir, woke) = picture_window();
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let window = std::thread::current().id();
    rt.update(move |s,_| s.picture_checks.held_read = Some(Box::new(move |path| {
        let worker = std::thread::current().id();
        started.send(worker).unwrap();
        // A regression that makes the stat synchronous fails, not hangs.
        if worker == window { return Err(std::io::ErrorKind::Interrupted.into()); }
        held.recv_timeout(Duration::from_secs(30)).expect("release the held stat");
        crate::workspace_image::checked_picture_stamp(path)
    })));
    ::image::RgbaImage::from_pixel(17,8,::image::Rgba([255,0,0,255])).save(dir.0.join("chart.png")).unwrap();
    rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
    assert!(rt.state.picture_checks.held_read.is_none(), "the actual data poll asked its revision reader");
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("revision scan starts"), window,
        "the actual data poll cannot stat on the window thread");
    rt.frame(0.0);
    assert!(drawn_picture(&rt), "a known picture remains while its metadata is unknown");
    let (x,y) = rt.find("composer").expect("the real composer");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.key(rune::Key::Text("Still typing".into()).into());
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text, "Still typing");
    // Even after the cadence has elapsed, do not queue a duplicate while
    // the same worker is held: a second request may overwrite its answer.
    rt.update(|s,_| s.picture_checks.held_read = Some(Box::new(|_| panic!("a duplicate scan ran"))));
    rt.update_if(|s,tx| crate::poll_data(s, 2.25, tx));
    assert!(rt.state.picture_checks.held_read.is_some(), "the held request was not replaced");
    rt.update(|s,_| s.picture_checks.held_read = None);
    // No picture wake from a previous frame can satisfy the witness.
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    // This particular worker was explicitly held until after the asking
    // look. Its completion must supply a data wake.
    woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the held stamp answer wakes the window");
    loop {
        // Land an answer which finished in the look itself as well as one
        // which finishes just after it. No new input or timer is needed.
        rt.update_if(|s,tx| crate::poll_data(s, 1.5, tx));
        rt.frame(0.0);
        if thread_picture(&rt.state, "chart.png").and_then(|image| image.size()) == Some([17,8]) { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the changed picture wakes the window");
    }
    assert!(drawn_picture(&rt));
    assert_eq!(rt.state.draft.text, "Still typing");
}

// Isolate the exact presentation hook: unlike a normal conversation look,
// this fixture starts no other jobs capable of supplying a mistaken wake.
#[test]
fn job216_presentation_installs_a_waker_on_the_actual_picture_reader() {
    let mut s = State::default();
    s.demo = true;
    let (wake, woke) = std::sync::mpsc::channel();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    while woke.try_recv().is_ok() {}
    let (release, held) = std::sync::mpsc::channel();
    let (sent, entered) = std::sync::mpsc::channel();
    s.picture_checks.scan.request((), move |()| {
        sent.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        Vec::new()
    });
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(s.picture_checks.scan.is_pending());
    assert!(woke.try_recv().is_err(), "a held reader has not answered");
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the picture reader itself wakes presentation");
    assert_eq!(s.picture_checks.scan.take(), Some(Vec::new()));
}

// A read refusal is not a disk deletion. Both a held stat and a returned
// PermissionDenied leave the last known image on screen.
#[test]
fn job216_unknown_picture_revision_is_not_an_empty_picture_answer() {
    let (mut rt, dir, _woke) = picture_window();
    std::fs::remove_file(dir.0.join("chart.png")).unwrap();
    rt.update(|s,_| s.picture_checks.held_read = Some(Box::new(|_| Err(std::io::ErrorKind::PermissionDenied.into()))));
    rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
    wait_for_scan(&rt.state);
    rt.update_if(|s,tx| crate::poll_data(s, 1.25, tx));
    rt.frame(0.0);
    assert!(drawn_picture(&rt), "unknown metadata cannot act like a definite missing file");
    assert_eq!(thread_picture(&rt.state, "chart.png").unwrap().size(), Some([4,2]));
}

// AttachedImage.tsx:13 cancels the previous mount's receipt. Here two
// conversations can have an identical picture path, so a matching stamp
// alone is not sufficient evidence a late answer is for today's view.
#[test]
fn job216_the_old_picture_scan_cannot_take_the_new_threads_image_away() {
    use std::sync::mpsc;
    let (mut rt, dir, _woke) = picture_window();
    let (started, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    rt.update(move |s,_| s.picture_checks.held_read = Some(Box::new(move |_| {
        started.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        let _ = finished.send(());
        Ok(None)
    })));
    rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
    entered.recv_timeout(Duration::from_secs(30)).expect("old thread's stat is held");
    // Deliver the actual conversation identity change to the painted thread.
    // Scope changes on draw and a fresh mount reads its own same-named image.
    rt.update(|s,_| s.conversations.get_mut("tm_codec").unwrap().conversation_id = Some("m_new_chart".into()));
    rt.frame(0.0);
    assert!(drawn_picture(&rt));
    std::fs::remove_file(dir.0.join("chart.png")).unwrap();
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(30)).expect("the old worker returned");
    wait_for_scan(&rt.state);
    rt.update_if(|s,tx| crate::poll_data(s, 1.25, tx));
    rt.frame(0.0);
    assert!(drawn_picture(&rt), "the old receipt did not invalidate the new mount");
}

#[test]
fn a_second_build_of_a_hundred_linked_pictures_does_no_workspace_disk_work() {
    let (s, dir) = state_in_folder();
    // Electron renderer/src/replyPictures.ts:31,39 caps each reply at twelve, not the entire thread.
    let bodies: Vec<String> = (0..10).map(|reply| {
        (reply*10..reply*10+10).map(|n| {
            let path = format!("link-{n}.png");
            std::fs::write(dir.0.join(&path), tiny_png()).unwrap();
            format!("[{n}]({path}) ")
        }).collect()
    }).collect();
    let mut rt = rune::Runtime::new(
        (s,bodies),
        |(s,bodies),_| col().children(bodies.iter().enumerate().map(|(n, body)| {
            reply_link_strip(&format!("reply-{n}"), &link_pictures(s,body), &Palette::new(true)).unwrap()
        })),
        (700.0,16000.0), rune::Env::new(true,1.0),
    );
    let picture_count = |rt: &rune::Runtime<(State, Vec<String>)>| {
        rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("/link-picture:"))).count()
    };
    crate::workspace_image::take_disk_checks();
    rt.frame(0.0);
    assert_eq!(picture_count(&rt), 100);
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "the first resolution must not check disk on the window");
    assert!(rt.state.0.picture_checks.worker_checks.get() >= 100, "the worker really checked each picture");
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(picture_count(&rt), 100);
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "a redraw reread linked picture paths");
}

#[test]
fn switching_conversations_releases_picture_caches_and_reopening_shows_the_picture() {
    // Electron AttachedImage.tsx:7–14,37–52: an image belongs to its mounted thread, not a global cache.
    use serde_json::json;

    let (mut s, dir) = state_in_folder();
    std::fs::write(dir.0.join("linked.png"), tiny_png()).unwrap();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let ledgers = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledgers).unwrap();
    let _host = native::hooks::install(store.clone(), None);
    store.save_json("teammates.json", &json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId": "tm_codec", "name": "Codec", "folder": dir.0}],
        "missionOwners": {"m_pictures_a": "tm_codec", "m_pictures_b": "tm_codec"},
        "settings": {},
    })).unwrap();
    for (id, prompt, reply) in [
        ("m_pictures_a", "First picture thread", "![First chart](chart.png)\n\n[Linked chart](linked.png)"),
        ("m_pictures_b", "Second picture thread", "![Other chart](after.png)"),
    ] {
        let time = "2026-10-02T09:00:00.000Z";
        let rows = [
            json!({"schemaVersion":27, "recordType":"mission.created", "ledgerSequence":1,
                "occurredAt":time, "metadata":{"missionId":id, "runId":id, "prompt":prompt,
                "runtime":"codex", "workspaceId":"native", "createdAt":time}}),
            json!({"schemaVersion":27, "recordType":"mission.event", "ledgerSequence":2,
                "occurredAt":time, "event":{"id":format!("{id}:1"), "missionId":id, "runId":id,
                "sequence":1, "occurredAt":time, "sourceAdapter":"codex", "type":"message.delta",
                "payload":{"itemId":"reply", "operation":"append", "text":reply, "final":true}}}),
            json!({"schemaVersion":27, "recordType":"mission.event", "ledgerSequence":3,
                "occurredAt":time, "event":{"id":format!("{id}:2"), "missionId":id, "runId":id,
                "sequence":2, "occurredAt":time, "sourceAdapter":"codex", "type":"run.completed",
                "payload":{}}}),
        ];
        let mut file = std::fs::File::create(ledgers.join(format!("{id}.jsonl"))).unwrap();
        for row in rows {
            use std::io::Write;
            writeln!(file, "{row}").unwrap();
        }
    }

    s.engine = Some(native::Kind::Native);
    s.data = Some(store);
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    crate::refresh_recent(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, (1100.0, 780.0), rune::Env::new(true, 1.0));
    let mut now = 0.0;
    let mut wait_for = |rt: &mut rune::Runtime<State>, what: &str, done: &dyn Fn(&State) -> bool| {
        for _ in 0..600 {
            rt.update(|s, tx| { crate::poll(s, now, tx); });
            rt.frame(0.05);
            now += 0.05;
            if done(&rt.state) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the window did not finish {what}: {}", rt.state.status);
    };
    wait_for(&mut rt, "listing both conversations", &|s| {
        ["m_pictures_a", "m_pictures_b"].iter().all(|id| s.recent.iter().any(|row| row.id == *id))
    });
    let mut open = |rt: &mut rune::Runtime<State>, id: &str| {
        for _ in 0..24 {
            rt.frame(0.05);
        }
        let (x, y) = rt.find(&format!("recent-{id}")).unwrap_or_else(|| panic!("no row for {id}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        wait_for(rt, id, &|s| s.ledger.as_ref().is_some_and(|pane| {
            pane.conversation.conversation_id.as_deref() == Some(id) && !pane.loading
        }));
        for _ in 0..24 {
            rt.frame(0.05);
        }
    };
    let key = |path: &str| (dir.0.clone(), path.to_owned());
    let shown = |rt: &rune::Runtime<State>, label: &str| {
        rt.elements().iter().any(|e| e.label.as_deref() == Some(label))
    };

    open(&mut rt, "m_pictures_a");
    assert!(shown(&rt, "Open chart.png"), "the first reply's embedded picture is drawn");
    assert!(shown(&rt, "Open Linked chart"), "the first reply's linked picture is drawn");
    assert!(rt.state.thread_pictures.borrow().get(&key("chart.png")).is_some_and(Option::is_some));
    assert!(matches!(rt.state.link_pictures.lock().unwrap().get(&key("linked.png")), Some(Some(Ok(_)))));
    for path in ["chart.png", "linked.png"] {
        assert!(rt.state.picture_checks.stamps.lock().unwrap().contains_key(&key(path)));
    }

    // Both rows are owned by the same teammate in the same folder: only the conversation changes.
    open(&mut rt, "m_pictures_b");
    assert!(shown(&rt, "Open after.png"), "the second conversation has drawn its own picture");
    let old = [key("chart.png"), key("linked.png")];
    assert_eq!(
        (
            old.iter().any(|key| rt.state.thread_pictures.borrow().contains_key(key)),
            old.iter().any(|key| rt.state.link_pictures.lock().unwrap().contains_key(key)),
            old.iter().any(|key| rt.state.picture_checks.stamps.lock().unwrap().contains_key(key)),
        ),
        (false, false, false),
        "the old conversation must leave thread_pictures, link_pictures and picture_checks.stamps",
    );

    open(&mut rt, "m_pictures_a");
    assert!(shown(&rt, "Open chart.png"), "reopening draws the original embedded picture again");
    assert!(shown(&rt, "Open Linked chart"), "reopening draws the original linked picture again");
}

/// A live first draw with the actual presentation waker. The older
/// deterministic capture fixtures still wait for workers in a single frame.
fn live_first_picture(body: &str, before: impl FnOnce() + Send + 'static)
    -> (Box<rune::Runtime<State>>, Folder, std::sync::mpsc::Receiver<()>)
{
    let (mut s, dir) = state_in_folder();
    let (wake, woke) = std::sync::mpsc::channel();
    s.demo = true;
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    s.demo = false;
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    s.models.insert("tm_codec".into(), vec![]);
    s.reduced_motion.set(true);
    crate::pages::show_without_draft(&mut s, crate::pages::Page::Conversation);
    s.conversations.get_mut("tm_codec").unwrap().turns = vec![
        ("You".into(), "Draw a chart".into()), ("Codec".into(), body.into()),
    ];
    s.conversations.get_mut("tm_codec").unwrap().conversation_id = Some("m_chart".into());
    s.picture_checks.live_capture = true;
    *s.picture_checks.first_before.get_mut() = Some(Box::new(before));
    (Box::new(rune::Runtime::new(s, |s,_| crate::thread_view::thread_view(s, &Palette::new(true)),
        (1000.0, 900.0), rune::Env::new(true, 1.0))), dir, woke)
}

fn wait_live_picture(rt: &mut rune::Runtime<State>, wake: &std::sync::mpsc::Receiver<()>, done: impl Fn(&rune::Runtime<State>) -> bool) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
        rt.frame(0.0);
        if done(rt) { break; }
        wake.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the picture's own worker wakes the live window");
    }
}

// App.tsx:2313 awaits the host read; ThreadItems.tsx:289 mounts
// its picture. First resolution, not just a later stat, must be off-window.
#[test]
fn job217_a_first_thread_picture_waits_on_its_worker_while_the_message_box_accepts_a_key() {
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let asking = std::thread::current().id();
    let (mut rt, dir, wake) = live_first_picture("![Chart](chart.png)", move || {
        let thread = std::thread::current().id();
        entered.send(thread).unwrap();
        if thread != asking { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
    });
    crate::workspace_image::take_disk_checks();
    rt.frame(0.0);
    assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), asking);
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "first draw did no file work");
    assert!(!drawn_picture(&rt), "the unresolved picture is not painted as known");
    let (x,y) = rt.find("composer").expect("the live composer");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.key(rune::Key::Text("Still typing".into()).into());
    rt.update(|s,_| *s.picture_checks.first_before.get_mut() = Some(Box::new(|| panic!("a second first read ran"))));
    rt.frame(0.0);
    assert!(rt.state.picture_checks.first_before.borrow().is_some(), "a held picture is not requested twice");
    rt.update(|s,_| { s.picture_checks.first_before.get_mut().take(); });
    assert_eq!(rt.state.draft.text, "Still typing");
    while wake.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    let key = (dir.0.clone(), "chart.png".into());
    loop {
        rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
        if rt.state.thread_pictures.borrow().contains_key(&key) { break; }
        // Do not build a frame here, which could itself consume the
        // reader's completed answer and mask a missing poll call site.
        wake.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the real data poll takes the first picture");
    }
    wait_live_picture(&mut rt, &wake, drawn_picture);
    assert_eq!(rt.state.draft.text, "Still typing");
    assert_eq!(crate::workspace_image::take_disk_checks(), 0, "the answering poll did no file work");
}

// A linked image refusal also needs its own wake, without a decoder.
// Reply links still say why (ThreadItems.tsx:289 and App.tsx:2313).
#[test]
fn job217_a_link_picture_refusal_wakes_the_same_reply_without_a_decoder() {
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let asking = std::thread::current().id();
    let (mut rt, _dir, wake) = live_first_picture("[missing chart](missing.png)", move || {
        let thread = std::thread::current().id();
        entered.send(thread).unwrap();
        if thread != asking { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
    });
    rt.frame(0.0);
    assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), asking);
    let refused = |rt: &rune::Runtime<State>| rt.elements().iter().any(|e|
        e.help.as_deref().is_some_and(|help| help.contains("Picture not shown: No such file.")));
    assert!(!refused(&rt));
    while wake.try_recv().is_ok() {}
    release.send(()).unwrap();
    wait_live_picture(&mut rt, &wake, refused);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains("/link-picture:"))));
}

// The old first response cannot become the new conversation's
// picture, even when both records name a path inside the same folder.
#[test]
fn job217_a_held_first_picture_is_retired_when_the_conversation_changes() {
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let (returning, returned) = std::sync::mpsc::channel();
    let (mut rt, dir, wake) = live_first_picture("![Old](chart.png)", move || {
        entered.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap(); returning.send(()).unwrap();
    });
    rt.frame(0.0);
    starts.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_| {
        let c = s.conversations.get_mut("tm_codec").unwrap();
        c.conversation_id = Some("m_other".into());
        c.turns = vec![("You".into(), "Different".into()), ("Codec".into(), "![New](after.png)".into())];
    });
    rt.frame(0.0);
    let old_key = (PictureKind::Direct, (dir.0.clone(), "chart.png".into()));
    assert!(!rt.state.picture_checks.first.borrow().contains_key(&old_key),
        "the actual old reader is retired while it is still held");
    let newer = |rt: &rune::Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("picture:after.png"));
    wait_live_picture(&mut rt, &wake, newer);
    release.send(()).unwrap();
    returned.recv_timeout(Duration::from_secs(30)).unwrap();
    // Retirement dropped the old slot while it was held. A late return
    // has nowhere to publish even if the next poll runs while it finishes.
    rt.update_if(|s,tx| crate::poll_data(s, 1.25, tx));
    rt.frame(0.0);
    let key = (dir.0.clone(), "chart.png".into());
    assert!(!rt.state.thread_pictures.borrow().contains_key(&key));
    assert!(!rt.state.picture_checks.stamps.lock().unwrap().contains_key(&key));
    assert!(newer(&rt));
}

// Isolate the setup hook and the actual first request (no unrelated
// decoder nor another worker has a chance to masquerade as this wake).
#[test]
fn job217_the_initial_picture_reader_has_its_own_presentation_wake() {
    let (mut s, _dir) = state_in_folder();
    s.demo = true;
    let (waker, wakes) = std::sync::mpsc::channel();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = waker.send(()); }), false);
    let (start, started) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    hold_first_for_test(&mut s, move || {
        start.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap();
    });
    while wakes.try_recv().is_ok() {}
    assert!(matches!(link_picture(&s, "missing.png"), LinkPicture::Decoding));
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(wakes.try_recv().is_err());
    release.send(()).unwrap();
    wakes.recv_timeout(Duration::from_secs(30)).expect("a refused initial picture must wake the window itself");
    assert!(poll_changed(&mut s, 1.0), "the real presentation poll lands the refused answer");
    assert!(matches!(link_picture(&s, "missing.png"), LinkPicture::Refused("No such file.")));
}

// A cache decoder's completion must register a changed presentation on
// the data wake; otherwise the window can remain on the waiting frame.
#[test]
fn job217_a_decode_receipt_changes_the_presentation_without_a_second_read() {
    let (s, dir) = state_in_folder();
    let cache = s.image_cache.as_ref().unwrap();
    let image = cache.file(dir.0.join("chart.png"), PICTURE_MAX_HEIGHT, 2.0);
    image.wait().unwrap();
    s.picture_checks.decoding.borrow_mut().push((PictureKind::Direct, (dir.0.clone(), "chart.png".into()), image));
    assert!(poll_first(&s));
    assert!(!poll_first(&s), "a decoder's wake is consumed only once");
}

//! Electron's `renderer/src/a-pdf-is-a-card.test.tsx` (0.714), through the window: a PDF going with the next message is
//! a card in the composer (`thread_view`), and a PDF opened in the viewer (`reply_actions::open_file`, `viewer_on`) is
//! its pages. Electron draws the card in the sent message, from the copy Locust made in `.locust/attachments`; the
//! window sends a file's own path and draws the card where the file is attached.
use super::*;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Temp {
    let dir = std::env::temp_dir().join(format!("locust-pdf-card-{name}-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    Temp(dir)
}

/// A PDF of `pages` pages (200 x 200, a word on each), its cross-reference table counted.
fn pdf_of(pages: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {pages} >>", kids.join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for i in 0..pages {
        let content = format!("BT /F1 24 Tf 50 100 Td (Page {}) Tj ET", i + 1);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + 2 * i
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len() + 1));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{body}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for at in offsets {
        out.push_str(&format!("{at:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

fn texts(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn keys(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).collect()
}

/// The composer with `attached` going with the next message, drawn through the conversation view.
fn composer_with(attached: Vec<String>) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.attached = attached;
    let mut rt = rune::Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(false)), (1200.0, 1000.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

/// A conversation whose folder is `folder`, with `path` opened in the viewer as the app opens it.
fn viewer_on_file(folder: &std::path::Path, path: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm".into(),
        name: "Wren".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(folder.to_string_lossy().into_owned()),
    });
    s.conversations.insert("tm".into(), Default::default());
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    crate::reply_actions::open_file(&mut s, crate::reply_actions::FileTarget { path: path.into(), start: 1, end: 1 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s, _| crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap(),
        (1200.0, 3000.0),
        rune::Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn pages_drawn(rt: &rune::Runtime<State>) -> usize {
    keys(rt).iter().filter(|k| k.starts_with("pdf-pages/page-")).count()
}

// case: is its name and its page count, never the path it was copied to
#[test]
fn is_its_name_and_its_page_count_never_the_path_it_was_copied_to() {
    let dir = temp("name");
    std::fs::create_dir_all(dir.0.join(".locust/attachments")).unwrap();
    // Before its pages can be counted it says only what it knows.
    let unread = dir.0.join(".locust/attachments/Homework 5.pdf");
    std::fs::write(&unread, b"not a pdf yet").unwrap();
    let path = unread.to_string_lossy().into_owned();
    let rt = composer_with(vec![path.clone()]);
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Homework 5.pdf"), "{said:?}");
    assert!(!said.iter().any(|t| t.contains(".locust/attachments")), "{said:?}");
    assert!(keys(&rt).contains(&format!("pdf-card/{path}/page")), "{:?}", keys(&rt));
    assert_eq!(said.iter().filter(|t| *t == "PDF").count(), 2, "the page's mark and the line under its name: {said:?}");
    // A PDF it can read is counted.
    if cfg!(target_os = "macos") {
        let read = dir.0.join(".locust/attachments/Report.pdf");
        std::fs::write(&read, pdf_of(3)).unwrap();
        let rt = composer_with(vec![read.to_string_lossy().into_owned()]);
        let said = texts(&rt);
        assert!(said.iter().any(|t| t == "Report.pdf") && said.iter().any(|t| t == "PDF · 3 pages"), "{said:?}");
    }
    // Any other file is still its name.
    let rt = composer_with(vec!["/work/notes.md".into()]);
    assert!(texts(&rt).iter().any(|t| t == "notes.md") && !keys(&rt).iter().any(|k| k.starts_with("pdf-card/")));
}

// case: says how many pages, in one word or two
#[test]
fn says_how_many_pages_in_one_word_or_two() {
    assert_eq!(pdf_meta(None), "PDF");
    assert_eq!(pdf_meta(Some(1)), "PDF · 1 page");
    assert_eq!(pdf_meta(Some(12)), "PDF · 12 pages");
    assert!(crate::pdf::is_pdf_path("notes/Report.PDF"));
    assert!(!crate::pdf::is_pdf_path("notes/report.pdf.txt"));
}

// case: a page each, numbered, and the pages it did not draw said rather than left out
#[test]
fn a_page_each_numbered_and_the_pages_it_did_not_draw_said_rather_than_left_out() {
    // Electron's numbers: two pictures of a forty-page book.
    let dir = temp("book");
    keep(
        &dir.0,
        "Book.pdf",
        crate::pdf::ReadablePdf {
            pdf: "Book.pdf".into(),
            text: None,
            pictures: vec!["Book.pdf-pages/page-01.png".into(), "Book.pdf-pages/page-02.png".into()],
            pages: 40,
        },
    );
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some(dir.0.to_string_lossy().into_owned()) });
    s.conversations.insert("tm".into(), Default::default());
    let mut rt = rune::Runtime::new(s, |s, _| pages(s, "Book.pdf", &Palette::new(false)).unwrap(), (800.0, 2000.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert_eq!(pages_drawn(&rt), 2);
    let said = texts(&rt);
    for words in ["1 of 40", "2 of 40", "Locust drew the first 2 of its 40 pages. Show it in the file manager to read the rest in your PDF app."] {
        assert!(said.iter().any(|t| t == words), "{words}: {said:?}");
    }
    // Opened as the app opens it: the pages Locust drew, numbered, and the rest said.
    if cfg!(target_os = "macos") {
        std::fs::write(dir.0.join("Long.pdf"), pdf_of(crate::pdf::MAX_PICTURES + 1)).unwrap();
        let rt = viewer_on_file(&dir.0, "Long.pdf");
        assert_eq!(pages_drawn(&rt), crate::pdf::MAX_PICTURES, "{:?}", texts(&rt));
        let said = texts(&rt);
        assert!(!said.iter().any(|t| t == "31 of 31") && said.iter().any(|t| t == "30 of 31"), "{said:?}");
        assert!(said.iter().any(|t| t.starts_with("Locust drew the first 30 of its 31 pages.")), "{said:?}");
    }
}

// case: a PDF drawn whole says nothing more
#[test]
fn a_pdf_drawn_whole_says_nothing_more() {
    assert_eq!(more_said(1, 1), None);
    if cfg!(target_os = "macos") {
        let dir = temp("sheet");
        std::fs::write(dir.0.join("Sheet.pdf"), pdf_of(1)).unwrap();
        let rt = viewer_on_file(&dir.0, "Sheet.pdf");
        assert_eq!(pages_drawn(&rt), 1, "{:?}", texts(&rt));
        assert!(texts(&rt).iter().any(|t| t == "1 of 1"), "{:?}", texts(&rt));
        assert!(!keys(&rt).iter().any(|k| k == "pdf-pages/more"), "{:?}", keys(&rt));
        // Shown as its page, not as its words.
        assert!(!texts(&rt).iter().any(|t| t.contains("Page 1")), "{:?}", texts(&rt));
    }
}

/// Electron's `readAttachedPdfs` (main/index.ts, 0.713): a PDF is opened for the agent the moment it is attached, in the
/// folder the turn will run in -- the teammate's own, not the one Locust has open -- so Send finds it read rather than
/// reading it a second time (`pdf_arrives_readable_tests`: "Send waits for the reading the attach button started").
#[cfg(target_os = "macos")]
#[test]
fn a_pdf_attached_in_the_composer_starts_being_opened_in_the_folder_the_turn_runs_in() {
    let own = temp("attach-own");
    let open = temp("attach-open");
    let pdf = own.0.join("Homework 5.pdf");
    std::fs::write(&pdf, pdf_of(2)).unwrap();
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm".into(),
        name: "Wren".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(own.0.to_string_lossy().into_owned()),
    });
    s.home.folder_path = Some(open.0.to_string_lossy().into_owned());
    crate::composer_wiring::attach_dropped_paths(&mut s, &[pdf.clone()]);
    assert_eq!(s.attached, [pdf.to_string_lossy().into_owned()]);
    // Electron's layout: `<folder>/.locust/attachments/<name>.txt`, and the pictures with what was read kept beside them.
    let kept = own.0.join(".locust/attachments/Homework 5.pdf-pages/locust-reading.json");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !kept.is_file() {
        assert!(std::time::Instant::now() < deadline, "the attached PDF was never opened");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(own.0.join(".locust/attachments/Homework 5.pdf.txt").is_file());
    assert!(own.0.join(".locust/attachments/Homework 5.pdf-pages/page-02.png").is_file());
    assert!(!open.0.join(".locust").exists(), "nothing is written in a folder the turn does not run in");
}

fn has_ax_word(node: &serde_json::Value, name: &str) -> bool {
    node["name"] == name || node["children"].as_array()
        .is_some_and(|children| children.iter().any(|child| has_ax_word(child, name)))
}

// case: PdfTile.tsx:34–43; Thread.tsx:1517–1534 — the art is silent, the sent tile still says its basename and PDF.
#[test]
fn a_waiting_sent_tile_does_not_announce_its_decorative_pdf_badge() {
    for dark in [true, false] {
        let mut rt = rune::Runtime::new(State::default(), |s, cx| {
            crate::messages::sent_files_row(s, &["missing/job106-waiting.pdf".into()], "job106", &Palette::new(cx.system_dark()))
        }, (1215.0, 800.0), rune::Env::new(dark, 1.0));
        rt.frame(0.0);
        assert_eq!(texts(&rt).iter().filter(|word| *word == "PDF").count(), 2, "the waiting page still has its painted badge and metadata");
        let ax = rt.accessibility_json();
        assert!(has_ax_word(&ax, "job106-waiting.pdf"), "the basename remains in the spoken tile");
        fn count(node: &serde_json::Value) -> usize {
            usize::from(node["name"] == "PDF") + node["children"].as_array()
                .map_or(0, |children| children.iter().map(count).sum::<usize>())
        }
        assert_eq!(count(&ax), 1, "the waiting badge must not repeat the PDF metadata");
    }
}

// case: FileViewer.tsx:350–352; PdfPages.tsx:41–54 — a successful read with zero pictures uses the PDF receipt, not file text.
#[test]
fn a_successful_pdf_read_with_zero_pictures_still_draws_the_page_receipt() {
    let folder = temp("zero-drawn");
    let path = "Three.pdf";
    let words = "text fallback only";
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.teammates[s.selected].folder = Some(folder.0.to_string_lossy().into_owned());
    s.file_view = Some((crate::reply_actions::FileTarget { path: path.into(), start: 1, end: 1 }, Ok(words.into())));
    let mut rt = rune::Runtime::new(s,
        |s, _| crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap(),
        (1215.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(texts(&rt).iter().any(|line| line.contains(words)), "without a successful PDF read, the text fallback stays available");

    keep(&folder.0, path, crate::pdf::ReadablePdf { pdf: path.into(), text: None, pictures: vec![], pages: 3 });
    rt.update(|_, _| {});
    rt.frame(0.016);
    assert!(keys(&rt).iter().any(|key| key == "pdf-pages/more"), "the file viewer mounted the PDF receipt");
    assert_eq!(pages_drawn(&rt), 0, "no blank pages are invented");
    let actual = texts(&rt);
    assert!(actual.iter().any(|line| line == "Locust drew the first 0 of its 3 pages. Show it in the file manager to read the rest in your PDF app."));
    assert!(!actual.iter().any(|line| line.contains(words)), "a successful PDF read is no longer shown as text");
}

fn job182_a34_px(selector: &str, property: &str) -> f32 {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    css.split_once(selector).unwrap().1.split_once('}').unwrap().0
        .split_once(property).unwrap().1.split_once("px").unwrap().0.trim().parse().unwrap()
}

fn job182_a34_near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.35, "drawn {a} vs Electron {b}");
}

// case: FileViewer.tsx:337,350–352; PdfPages.tsx:39–55; shell.css:21192–21197,24497–24540.
// Feed the existing decoder response; exercise the real workroom FileViewer with a ready and a waiting page.
#[test]
fn job182_a34_ready_and_waiting_pdf_figures_fill_the_inset_with_electron_spacing() {
    let dir = temp("job182");
    let path = "Montage.pdf";
    // 4 by 2, deterministic replacement for one decoded PDF page. The second is still waiting.
    const FOUR_BY_TWO: &[u8] = &[137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,4,0,0,0,2,8,6,0,0,0,127,168,125,99,0,0,0,18,73,68,65,84,120,156,99,56,161,161,241,31,25,51,160,11,0,0,25,213,16,185,253,47,204,55,0,0,0,0,73,69,78,68,174,66,96,130];
    std::fs::write(dir.0.join("page-ready.png"), FOUR_BY_TWO).unwrap();
    keep(&dir.0, path, crate::pdf::ReadablePdf {
        pdf: path.into(), text: None, pictures: vec!["page-ready.png".into(), "page-waiting.png".into()], pages: 3,
    });
    for dark in [true, false] {
        let mut s = State::default();
        crate::scenes::thread_rich_scene(&mut s);
        s.appearance = Some(dark);
        s.browser.initialized = true;
        s.ledger.as_mut().unwrap().header.folder = Some(dir.0.to_string_lossy().into_owned());
        s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
        crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
            path: path.into(), start: 1, end: 1,
        }, Ok("the background read".into()), Some(&dir.0));
        let mut rt = rune::Runtime::with_text(s, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
        for _ in 0..6 { rt.frame(0.016); }
        let rows = rt.elements();
        let at = |key: &str| rows.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no mounted {key}"));
        let ready = at("pdf-raster/0");
        let waiting = at("pdf-raster/1");
        let numbers = [at("pdf-number/0"), at("pdf-number/1")];
        let more = at("pdf-pages/more");
        let pane = at("file-reader");
        let top = at("file-reader/head").rect;
        let stack = at("pdf-pages");
        let figures = [at("pdf-pages/page-1"), at("pdf-pages/page-2")];
        let l = crate::look::tokens(dark);
        assert_eq!(ready.label.as_deref(), Some("Montage.pdf, page 1"));
        assert_eq!(waiting.label.as_deref(), Some("Page 2, being drawn"));
        let stack_gap = job182_a34_px(".lc-pdfpages {", "gap:");
        let caption_gap = job182_a34_px(".lc-pdfpages__page {", "gap:");
        let image_rule = ".lc-pdfpages__page img,\n.lc-pdfpages__waiting {";
        let radius = job182_a34_px(image_rule, "border-radius:");
        let cap = job182_a34_px(image_rule, "max-width:");
        let rules = include_str!("../../../desktop/src/renderer/src/shell.css");
        let waiting_rule = rules.split_once(".lc-pdfpages__waiting {\n  aspect-ratio: ").unwrap().1.split_once(';').unwrap().0;
        let (w, h) = waiting_rule.split_once('/').unwrap();
        let ratio: f32 = h.trim().parse::<f32>().unwrap() / w.trim().parse::<f32>().unwrap();
        let inset = l.px("space-5");
        let fitted = (pane.rect[2] - pane.border_width - inset * 2.0).min(cap);
        for (n, tile) in [ready, waiting].into_iter().enumerate() {
            job182_a34_near(tile.rect[2], fitted);
            job182_a34_near(tile.rect[0] + tile.rect[2] / 2.0, stack.rect[0] + stack.rect[2] / 2.0);
            job182_a34_near(tile.radius, radius);
            job182_a34_near(numbers[n].rect[1] - tile.rect[1] - tile.rect[3], caption_gap);
            assert_eq!(numbers[n].text_color, Some(l.color("text-muted")));
            assert_eq!(numbers[n].text.as_deref(), Some(if n == 0 { "1 of 3" } else { "2 of 3" }));
            let pose = rt.presented_pose(tile.key.as_deref().unwrap()).unwrap();
            let shadow = l.shadows("shadow-pending");
            assert!(pose.shadows().ends_with(&shadow));
            assert_eq!(pose.shadows()[0].color, l.color("border-strong"));
        }
        assert_eq!(waiting.fill, l.color("bg-control"));
        assert!(more.text.as_deref().is_some_and(|t| t.starts_with("Locust drew the first 2 of its 3 pages.")));
        job182_a34_near(ready.rect[3], ready.rect[2] / 2.0);
        job182_a34_near(waiting.rect[3], waiting.rect[2] * ratio);
        job182_a34_near(ready.rect[1], top[1] + top[3] + inset * 2.0);
        job182_a34_near(figures[1].rect[1] - figures[0].rect[1] - figures[0].rect[3], stack_gap);
        job182_a34_near(more.rect[1] - figures[1].rect[1] - figures[1].rect[3], stack_gap);
    }
}

// FileViewer.tsx:337,350–352 keeps the chosen reader mounted; a failed local
// disk action must not reset where the person is reading that PDF.
#[test]
fn a_refused_file_save_keeps_the_open_pdf_at_its_scroll_position() {
    let dir = temp("scroll-refusal");
    let path = "Book.pdf";
    keep(&dir.0, path, crate::pdf::ReadablePdf {
        pdf: path.into(), text: None,
        pictures: (0..6).map(|i| format!("waiting-{i}.png")).collect(), pages: 6,
    });
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.browser.initialized = true;
    s.reduced_motion.set(true);
    s.ledger.as_mut().unwrap().header.folder = Some(dir.0.to_string_lossy().into_owned());
    crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
        path: path.into(), start: 1, end: 1,
    }, Ok("the cached PDF".into()), Some(&dir.0));
    let mut rt = rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0));
    for _ in 0..6 { rt.frame(0.016); }
    let measure = |rt: &rune::Runtime<State>| {
        let all = rt.elements();
        let stack = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("pdf-pages")).unwrap();
        let viewport = &all[stack.parent.unwrap()];
        (stack.rect[1] - viewport.rect[1], viewport.rect)
    };
    let (top, [x,y,w,h]) = measure(&rt);
    rt.wheel(x + w / 2.0, y + h / 2.0, -230.0);
    rt.settle_all();
    rt.frame(0.016);
    let (scrolled, _) = measure(&rt);
    assert!(scrolled < top - 20.0, "fixture actually scrolled: {scrolled} vs {top}");
    // The earlier read is still drawn, but there is no file on disk. Save's
    // actual press is refused before any file dialog or write can take place.
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.waiting.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let (x,y) = rt.find("file-reader/save").unwrap();
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("Save refusal wakes");
    rt.update_if(crate::handed_files::poll_copies);
    rt.settle_all();
    rt.frame(0.016);
    assert!(texts(&rt).iter().any(|t| t == "Locust could not reach that file. Nothing was changed."));
    assert!((measure(&rt).0 - scrolled).abs() < 1.0, "the refusal is a sibling, not a replacement for the reader");
}

// FileViewer.tsx:350–352, PdfPages.tsx:39–55: a page remains in its
// waiting frame while the host reads the picture from the viewer's own
// folder. The draw must not resolve that local PNG on the window thread.
#[test]
fn job217_the_first_pdf_page_waits_for_its_own_folder_picture_worker() {
    let dir = temp("job217");
    ::image::RgbaImage::from_pixel(4, 2, ::image::Rgba([32, 123, 200, 255])).save(dir.0.join("page.png")).unwrap();
    keep(&dir.0, "Report.pdf", crate::pdf::ReadablePdf {
        pdf: "Report.pdf".into(), text: None, pictures: vec!["page.png".into()], pages: 1,
    });
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.ledger.as_mut().unwrap().header.folder = Some(dir.0.to_string_lossy().into_owned());
    let (wake, woke) = std::sync::mpsc::channel();
    let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
    s.image_cache = Some(Arc::new(rune::ImageCache::new(waker.clone())));
    crate::step_pictures::set_waker(&s, waker);
    let caller = std::thread::current().id();
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    crate::step_pictures::hold_first_for_test(&mut s, move || {
        let thread = std::thread::current().id(); entered.send(thread).unwrap();
        if thread != caller { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
    });
    crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
        path: "Report.pdf".into(), start: 1, end: 1,
    }, Ok("the recorded words".into()), Some(&dir.0));
    let mut rt = Box::new(rune::Runtime::new(s,
        |s,_| crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap(),
        (1200.0, 1000.0), rune::Env::new(false, 1.0)));
    rt.frame(0.0);
    assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), caller);
    let says = |rt: &rune::Runtime<State>, word: &str| rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some(word));
    assert!(says(&rt, "Page 1, being drawn"));
    assert_eq!(pages_drawn(&rt), 1);
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,_| crate::step_pictures::poll_changed(s, 1.0));
        rt.frame(0.0);
        if says(&rt, "Report.pdf, page 1") { break; }
        woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the PDF page worker wakes the window");
    }
    assert_eq!(pages_drawn(&rt), 1);
}

fn made_png(width: u32, height: u32, color: [u8;4]) -> Vec<u8> {
    let image = ::image::RgbaImage::from_pixel(width, height, ::image::Rgba(color));
    let mut bytes = std::io::Cursor::new(Vec::new());
    ::image::DynamicImage::ImageRgba8(image).write_to(&mut bytes, ::image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn install_owned_pdf(folder: &Path, path: &str, png: Vec<u8>, page_count: usize) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some(folder.to_string_lossy().into_owned()) });
    s.conversations.insert("tm".into(), Default::default());
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    // The parsed PDF is the file worker's answer (PdfKit isn't required to produce test pixels).
    let readable = crate::pdf::ReadablePdf { pdf: path.into(), text: None, pictures: vec!["mutable-page.png".into()], pages: page_count };
    let (words, viewer) = read_pdf_viewer_with(folder, path, path, s.image_cache.as_deref(), || Ok((readable,
        crate::pdf::PdfReading { pages: page_count, text: vec!["Read this".into()], pictures: vec![png] }))).unwrap();
    crate::reply_actions::install_read_document(&mut s, crate::reply_actions::FileTarget { path: path.into(), start: 1, end: 1 }, folder,
        Ok(crate::reply_actions::ReadDocument::Pdf(words, viewer)));
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| row().w_full().h_full().children(crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[])), (1200.0, 1000.0), rune::Env::new(false, 1.0)));
    rt.frame(0.0);
    rt
}

#[test]
fn job226_two_open_viewers_own_their_pdf_rasters_even_after_same_path_is_replaced() {
    let dir = temp("two-owners");
    let path = "same.pdf";
    std::fs::write(dir.0.join(path), b"first PDF").unwrap();
    let mut a = install_owned_pdf(&dir.0, path, made_png(4, 2, [32,123,200,255]), 1);
    let image_id = |s: &State| {
        let Some(crate::reply_actions::ViewerDocument::Pdf(pdf)) = s.file_document.as_ref() else { panic!("the viewer owns its PDF") };
        pdf.picture(s, 0, &dir.0).expect("its own ready image").id()
    };
    let first = image_id(&a.state);
    assert!(texts(&a).iter().any(|t| t == "1 of 1"));
    // The shared attachment path need not even exist; a second viewer receives another revision.
    std::fs::write(dir.0.join(path), b"replaced PDF with two pages").unwrap();
    let b = install_owned_pdf(&dir.0, path, made_png(2, 4, [240,32,64,255]), 2);
    assert_ne!(image_id(&b.state), first);
    assert!(texts(&b).iter().any(|t| t == "1 of 2"));
    a.frame(0.016);
    assert_eq!(image_id(&a.state), first);
    assert!(texts(&a).iter().any(|t| t == "1 of 1"));
    assert!(a.elements().iter().any(|e| !e.exiting && e.role == "image" && e.label.as_deref() == Some("same.pdf, page 1")));
    assert!(a.state.thread_pictures.borrow().is_empty(), "viewer rasters never become conversation lifetime entries");
    // The actual close control releases the full decoded reading, leaving only the bounded card metadata.
    let (x,y) = a.find("file-reader/close").expect("viewer close");
    a.pointer_down(x,y); a.pointer_up(x,y); a.frame(0.016);
    assert!(a.state.file_document.is_none() && a.state.file_view.is_none());
    let key = (Some(dir.0.to_string_lossy().into_owned()), path.into());
    assert_eq!(kept_for_card(&key, source_stamp(key.0.as_deref(), path).unwrap().as_ref()).unwrap().pages, Some(2));
}

#[test]
fn job226_pdf_memo_bounds_rows_and_bytes_without_destroying_the_open_reading() {
    let dir = temp("pdf-budget");
    let make = |path: &str, pages| prepare_read(&dir.0,path,crate::pdf::ReadablePdf { pdf:path.into(),text:None,pictures:vec!["page.png".into()],pages });
    let a=(dir.0.clone(),"a.pdf".into());
    let b=(dir.0.clone(),"b.pdf".into());
    let c=(dir.0.clone(),"c.pdf".into());
    let first=make("a.pdf", 1);
    let mut cache=PdfMemo::default();
    cache.keep(a.clone(),first.clone(),2,usize::MAX);
    cache.keep(b.clone(),make("b.pdf",2),2,usize::MAX);
    cache.keep(c.clone(),make("c.pdf",3),2,usize::MAX);
    assert_eq!(cache.rows.len(),2);
    assert!(!cache.rows.contains_key(&a));
    assert_eq!(first.reading.pages,1, "open reader's Arc survives memo eviction");
    let max=memo_charge(&a,&first);
    let mut cache=PdfMemo::default();
    cache.keep(a.clone(),first.clone(),9,max);
    cache.keep(b.clone(),make("b.pdf",2),9,max);
    assert_eq!(cache.rows.len(),1);
    assert!(cache.rows.contains_key(&b));
    assert_eq!(cache.bytes,max);
    let big=make(&"x".repeat(4096),3);
    cache.keep(c.clone(),big,9,max);
    assert!(cache.rows.contains_key(&b) && !cache.rows.contains_key(&c));
    // Replace below both limits, charging exactly the new complete metadata once.
    let replacement=make("replacement.pdf",8);
    let charged=memo_charge(&b,&replacement);
    cache.keep(b.clone(),replacement,9,usize::MAX);
    assert_eq!(cache.rows.len(),1);
    assert_eq!(cache.order.len(),1);
    assert_eq!(cache.bytes,charged);
}

#[test]
fn job226_changed_pdf_source_during_read_cannot_publish_stale_card_as_new() {
    let dir = temp("changed-source");
    let path="changed.pdf";
    std::fs::write(dir.0.join(path),b"old source").unwrap();
    let (_,viewer)=read_pdf_viewer_with(&dir.0,path,path,None,|| {
        // The PDF worker received old bytes while the local file was replaced.
        std::fs::write(dir.0.join(path),b"new source with a different length").unwrap();
        Ok((crate::pdf::ReadablePdf { pdf:path.into(),text:None,pictures:vec!["old.png".into()],pages:1 },crate::pdf::PdfReading { pages:1,text:vec![],pictures:vec![] }))
    }).unwrap();
    keep_view_reading(&dir.0,path,&viewer);
    let key=(Some(dir.0.to_string_lossy().into_owned()),path.into());
    let new_stamp=source_stamp(key.0.as_deref(),path).unwrap().unwrap();
    assert!(kept_for_card(&key,Some(&new_stamp)).is_none());
    assert_eq!(viewer.total,1, "the already read viewer remains known");
}

#[test]
fn job226_pdf_owner_limits_the_raster_count_and_compressed_input() {
    let dir = temp("owner-raster-limit");
    let png = made_png(1,1,[0,0,0,255]);
    let limit = crate::pdf::MAX_PICTURES;
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let mut pictures=vec![png; limit+1];
    pictures[0] = vec![0; locust_core::image_files::MAX_PREVIEW_BYTES as usize + 1];
    let viewer = viewer_reading(&dir.0,"scope.pdf",
        crate::pdf::ReadablePdf { pdf:"scope.pdf".into(),text:None,pictures:vec!["page.png".into();limit+1],pages:limit+1 },
        crate::pdf::PdfReading { pages:limit+1,text:vec![],pictures }, Some(&cache));
    let images=viewer.images.as_ref().unwrap();
    assert_eq!(images.len(),limit);
    assert!(images[0].is_none(), "oversized compressed picture was never admitted to decoder");
    assert!(images[1].is_some());
    assert_eq!(viewer.memo.reading.pictures.len(),limit);
    assert_eq!(viewer.total,limit+1);
}

#[test]
fn job226_viewer_paths_are_not_thread_pictures_and_close_releases_them() {
    let dir = temp("viewer-path-owner");
    let path = "Scope.pdf";
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.ledger.as_mut().unwrap().header.folder = Some(dir.0.to_string_lossy().into_owned());
    let png = made_png(4,2,[32,123,200,255]);
    std::fs::write(dir.0.join("page.png"), &png).unwrap();
    // The file worker finished before the window had its image cache. Its page
    // paths are known nevertheless; an unknown image cache isn't a zero-page PDF.
    let (words,viewer)=read_pdf_viewer_with(&dir.0,path,path,None,|| {
        Ok((crate::pdf::ReadablePdf { pdf:path.into(),text:None,pictures:vec!["page.png".into()],pages:1 },
            crate::pdf::PdfReading { pages:1,text:vec!["words".into()],pictures:vec![png] }))
    }).unwrap();
    crate::reply_actions::install_read_document(&mut s,crate::reply_actions::FileTarget { path:path.into(),start:1,end:1 },&dir.0,
        Ok(crate::reply_actions::ReadDocument::Pdf(words,viewer)));
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| row().w_full().h_full().children(crate::reply_actions::viewer_on(s,&Palette::new(false),"darwin",&[])),(1200.,1000.),rune::Env::new(false,1.)));
    rt.frame(0.0);
    let actual = |rt: &rune::Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some("Scope.pdf, page 1"));
    assert!(actual(&rt));
    assert!(rt.state.thread_pictures.borrow().is_empty());
    rt.update(|s,_| {
        // Start the conversation's own picture scope, then retire it with a different visit.
        let _ = crate::step_pictures::thread_picture(s,"page.png");
        s.page_visit += 1;
        let _ = crate::step_pictures::poll_changed(s, 1.0);
    });
    rt.frame(0.016);
    assert!(actual(&rt));
    assert!(rt.state.thread_pictures.borrow().is_empty());
    assert_eq!(crate::step_pictures::viewer_handles_for_test(&rt.state),1);
    let (x,y)=rt.find("file-reader/close").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert_eq!(crate::step_pictures::viewer_handles_for_test(&rt.state),0);
}

#[test]
fn job226_landed_pdf_decode_is_seen_by_the_existing_picture_poll() {
    let dir = temp("pdf-ready-wake");
    let mut rt=install_owned_pdf(&dir.0,"Ready.pdf",made_png(4,2,[32,123,200,255]),1);
    assert!(rt.elements().iter().any(|e|!e.exiting && e.label.as_deref()==Some("Ready.pdf, page 1")));
    // Headless draw held the decoder; the existing live poll must notice exactly this landed page.
    assert!(crate::step_pictures::poll_changed(&mut rt.state,1.0));
    assert!(!crate::step_pictures::poll_changed(&mut rt.state,1.0));
}

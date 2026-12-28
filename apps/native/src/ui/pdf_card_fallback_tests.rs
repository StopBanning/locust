use super::*;

#[test]
fn a_pdf_card_shows_a_kept_first_page_but_falls_back_when_it_cannot_be_read() {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let folder = Temp(std::env::temp_dir().join(format!("pdf-card-fallback-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    // Keep the painted composer fixture, but run the real (not demo) data poll.
    s.demo = false;
    s.teammates[s.selected].folder = Some(folder.0.to_string_lossy().into_owned());
    s.browser.initialized = true;
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    s.attached = vec!["Homework 5.pdf".into(), "Unreadable.pdf".into()];
    let homework = folder.0.join("Homework 5.pdf");
    let unreadable = folder.0.join("Unreadable.pdf");
    std::fs::write(&homework, b"original source").unwrap();
    std::fs::write(&unreadable, b"source with no picture").unwrap();
    let png = "page-01.png";
    image::RgbaImage::from_pixel(22, 28, image::Rgba([32, 123, 200, 255])).save(folder.0.join(png)).unwrap();
    keep(&folder.0, "Homework 5.pdf", crate::pdf::ReadablePdf {
        pdf: "Homework 5.pdf".into(), text: None, pictures: vec![png.into()], pages: 2,
    });
    keep(&folder.0, "Unreadable.pdf", crate::pdf::ReadablePdf {
        pdf: "Unreadable.pdf".into(), text: None, pictures: vec!["bad.png".into()], pages: 1,
    });
    let mut rt = rune::Runtime::new(
        s, |s, _| crate::thread_view::thread_view(s, &Palette::new(false)),
        (1200.0, 1000.0), rune::Env::new(false, 1.0),
    );
    rt.frame(0.0);
    let words: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(rt.find("pdf-card-thumbnail").is_some(), "the cached first page replaces the badge");
    assert!(words.iter().any(|t| t == "PDF · 2 pages"));
    assert!(words.iter().any(|t| t == "PDF · 1 page"));
    assert_eq!(words.iter().filter(|t| t.as_str() == "PDF").count(), 1, "only the missing picture keeps its badge");
    assert!(!words.iter().any(|t| t.contains("page-01.png") || t.contains("bad.png")));

    // Different size even on file systems with coarse timestamps; a newly
    // replaced file may no longer be a readable PDF at all.
    std::fs::write(&homework, b"replacement is not a readable PDF").unwrap();
    std::fs::remove_file(&unreadable).unwrap();
    rt.update_if(|s, tx| crate::poll_data(s, 2.0, tx));
    rt.frame(0.016);
    let words: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(rt.find("pdf-card-thumbnail").is_none(), "replaced source must not show its former first page");
    assert!(!words.iter().any(|t| t.starts_with("PDF ·")), "{words:?}");
    assert_eq!(words.iter().filter(|t| t.as_str() == "PDF").count(), 4, "two PDF marks and two generic PDF meta labels");
}

#[test]
fn pdf_attachments_do_not_check_files_on_redraw_but_notice_replacements_on_poll() {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let folder = Temp(std::env::temp_dir().join(format!("pdf-poll-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    // Keep the painted composer fixture, but run the real (not demo) data poll.
    s.demo = false;
    s.browser.initialized = true;
    s.teammates[s.selected].folder = Some(folder.0.to_string_lossy().into_owned());
    s.attached = vec!["First.pdf".into(), "Second.pdf".into()];
    let keep_reading = |path: &str, pages: usize| {
        std::fs::write(folder.0.join(path), b"initial source").unwrap();
        keep(&folder.0, path, crate::pdf::ReadablePdf {
            pdf: path.into(), text: None, pictures: vec![], pages,
        });
    };
    keep_reading("First.pdf", 2);
    keep_reading("Second.pdf", 3);
    keep_reading("New.pdf", 4);
    FILE_CHECKS.with(|n| n.set(0));
    let mut rt = rune::Runtime::new(
        s, |s, _| crate::thread_view::thread_view(s, &Palette::new(false)),
        (1200.0, 1000.0), rune::Env::new(false, 1.0),
    );
    let has = |rt: &rune::Runtime<State>, word: &str| {
        rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(word))
    };
    rt.frame(0.0);
    assert!(has(&rt, "PDF · 2 pages") && has(&rt, "PDF · 3 pages"));
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "first paint did not check sources on the window");
    assert!(rt.state.pdf_cards.worker_checks.get() > 0, "both sources were first checked by their workers");
    rt.update(|_, _| {});
    rt.frame(0.016);
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "PDF redraw checked the file system");
    rt.update(|s, _| s.attached = vec!["First.pdf".into(), "Second.pdf".into(), "New.pdf".into()]);
    rt.frame(0.032);
    assert!(has(&rt, "PDF · 4 pages"), "new attachment must get its own reading");
    std::fs::write(folder.0.join("First.pdf"), b"replacement, not a readable PDF").unwrap();
    rt.update(|_, _| {});
    rt.frame(0.048);
    assert!(has(&rt, "PDF · 2 pages"), "paint is not the data poll");
    rt.update_if(|s, tx| crate::poll_data(s, 2.0, tx));
    rt.frame(0.064);
    assert!(!has(&rt, "PDF · 2 pages"), "the data poll must drop a replaced source");
    assert!(has(&rt, "PDF · 3 pages") && has(&rt, "PDF · 4 pages"), "unmodified attachments remain");
    FILE_CHECKS.with(|n| n.set(0));
    rt.update(|s,_| *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(|_| panic!("a premature card check ran"))));
    rt.update_if(|s, tx| crate::poll_data(s, 2.25, tx));
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "PDF stamp checks must not follow every data wake");
    assert!(rt.state.pdf_cards.read_stamp.borrow().is_some(), "no premature background check either");
    rt.update(|s,_| { s.pdf_cards.read_stamp.get_mut().take(); });
    rt.update_if(|s, tx| {
        crate::pages::show(s, crate::pages::Page::Settings);
        crate::poll_data(s, 3.25, tx)
    });
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "a hidden thread's PDF files are not polled");
}

struct LivePdfFolder(std::path::PathBuf);
impl Drop for LivePdfFolder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn live_pdf_window(
    before: impl FnOnce(&CardKey) -> std::io::Result<Option<SourceStamp>> + Send + 'static,
) -> (Box<rune::Runtime<State>>, LivePdfFolder, std::sync::mpsc::Receiver<()>) {
    let folder = LivePdfFolder(std::env::temp_dir().join(format!("pdf-live-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("Report.pdf"), b"known source").unwrap();
    keep(&folder.0, "Report.pdf", crate::pdf::ReadablePdf {
        pdf: "Report.pdf".into(), text: None, pictures: vec![], pages: 2,
    });
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.teammates[s.selected].folder = Some(folder.0.to_string_lossy().into_owned());
    s.browser.initialized = true;
    s.attached = vec!["Report.pdf".into()];
    let (wake, woke) = std::sync::mpsc::channel();
    s.demo = true;
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    s.demo = false;
    s.attached = vec!["Report.pdf".into()];
    s.pdf_cards.live_capture = true;
    *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(before));
    s.settings_panel.agents = Some(vec![]);
    let rt = Box::new(rune::Runtime::new(s, |s,_| crate::thread_view::thread_view(s, &Palette::new(false)),
        (1200.0, 1000.0), rune::Env::new(false, 1.0)));
    (rt, folder, woke)
}

fn pdf_says(rt: &rune::Runtime<State>, text: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

fn wait_pdf(rt: &mut rune::Runtime<State>, wake: &std::sync::mpsc::Receiver<()>, now: f64, text: &str) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| crate::poll_data(s, now, tx));
        if rt.state.pdf_cards.files.borrow().values().any(|slot|
            slot.known.as_ref().is_some_and(|file| pdf_meta(file.reading.pages) == text)) { break; }
        // Do not build a frame before this receipt is present: paint's
        // own first capture could mask a missing data-poll call site.
        wake.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the card reader wakes the window");
    }
    rt.frame(0.0);
    assert!(pdf_says(rt, text));
}

fn wait_pdf_jobs(rt: &rune::Runtime<State>) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.pdf_cards.files.borrow().values().any(|slot| slot.job.is_pending()) {
        assert!(std::time::Instant::now() < until, "the card read did not finish");
        std::thread::yield_now();
    }
}

// PdfTile.tsx:22–26 awaits the host's page count. Both the first
// attachment read and its existing revision check stay off-window.
#[test]
fn job217_a_first_and_replacement_pdf_read_keep_the_composer_responsive() {
    let caller = std::thread::current().id();
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let (mut rt, dir, wake) = live_pdf_window(move |key| {
        let thread = std::thread::current().id();
        entered.send(thread).unwrap();
        if thread != caller { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
        source_stamp(key.0.as_deref(), &key.1)
    });
    FILE_CHECKS.with(|n| n.set(0));
    rt.frame(0.0);
    assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), caller);
    assert!(pdf_says(&rt, "PDF") && !pdf_says(&rt, "PDF · 2 pages"));
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0);
    let (x,y) = rt.find("composer").expect("the real message box");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.key(rune::Key::Text("Still typing".into()).into());
    rt.update(|s,_| *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(|_| panic!("duplicate initial read"))));
    rt.frame(0.0);
    rt.update_if(|s,tx| crate::poll_data(s, 1.0, tx));
    assert!(rt.state.pdf_cards.read_stamp.borrow().is_some(), "the held first read is also the poll's reader");
    rt.update(|s,_| { s.pdf_cards.read_stamp.get_mut().take(); });
    assert_eq!(rt.state.draft.text, "Still typing");
    while wake.try_recv().is_ok() {}
    release.send(()).unwrap();
    wait_pdf(&mut rt, &wake, 1.0, "PDF · 2 pages");

    std::fs::write(dir.0.join("Report.pdf"), b"a different, still known source").unwrap();
    keep(&dir.0, "Report.pdf", crate::pdf::ReadablePdf {
        pdf: "Report.pdf".into(), text: None, pictures: vec![], pages: 3,
    });
    // The fixture itself saved a new remembered receipt, including its
    // path/stamp. Measure the real poll, not the fixture's preparation.
    assert!(FILE_CHECKS.with(|n| n.replace(0)) > 0, "the fixture wrote its replacement receipt");
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.update(move |s,_| *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(move |key| {
        let thread = std::thread::current().id(); entered.send(thread).unwrap();
        if thread != caller { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
        source_stamp(key.0.as_deref(), &key.1)
    })));
    rt.update_if(|s,tx| crate::poll_data(s, 2.0, tx));
    assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), caller);
    rt.frame(0.0);
    assert!(pdf_says(&rt, "PDF · 2 pages"), "last known count remains while its replacement is unknown");
    assert_eq!(rt.state.draft.text, "Still typing");
    while wake.try_recv().is_ok() {}
    release.send(()).unwrap();
    wait_pdf(&mut rt, &wake, 2.0, "PDF · 3 pages");
    assert!(!pdf_says(&rt, "PDF · 2 pages"));
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "the poll did no file work");
}

// Unknown does not become the generic PDF badge or an empty count.
#[test]
fn job217_a_pdf_refusal_keeps_the_last_drawn_count() {
    let (mut rt, _dir, wake) = live_pdf_window(|key| source_stamp(key.0.as_deref(), &key.1));
    rt.frame(0.0);
    wait_pdf(&mut rt, &wake, 0.0, "PDF · 2 pages");
    // The first data look may already have started the old cadence's
    // unchanged check. Observe it finish before asking the next one.
    wait_pdf_jobs(&rt);
    let (entered, starts) = std::sync::mpsc::channel();
    rt.update(move |s,_| *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(move |_| {
        entered.send(()).unwrap(); Err(std::io::ErrorKind::PermissionDenied.into())
    })));
    rt.update_if(|s,tx| crate::poll_data(s, 2.0, tx));
    starts.recv_timeout(Duration::from_secs(30)).unwrap();
    wait_pdf_jobs(&rt);
    rt.update_if(|s,tx| crate::poll_data(s, 2.1, tx));
    rt.frame(0.0);
    assert!(pdf_says(&rt, "PDF · 2 pages"));
}

// Switching the conversation/folder retires a held card read. A
// completed old receipt cannot repaint the new attachment's count.
#[test]
fn job217_a_held_pdf_card_read_is_retired_with_its_conversation() {
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let (mut rt, _dir, wake) = live_pdf_window(move |key| {
        let stamp = source_stamp(key.0.as_deref(), &key.1);
        entered.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap(); stamp
    });
    rt.frame(0.0);
    starts.recv_timeout(Duration::from_secs(30)).unwrap();
    let old = rt.state.pdf_cards.scope.borrow().clone();
    rt.update(|s,_| { s.page_visit += 1; s.attached.clear(); });
    rt.update_if(|s,tx| crate::poll_data(s, 2.0, tx));
    rt.frame(0.0);
    assert!(rt.state.pdf_cards.files.borrow().is_empty(), "the old read's slot is retired while held");
    assert!(!pdf_says(&rt, "Report.pdf"));
    release.send(()).unwrap();
    rt.update_if(|s,tx| crate::poll_data(s, 2.1, tx));
    rt.frame(0.0);
    assert!(!pdf_says(&rt, "PDF · 2 pages"));
    assert_eq!(*rt.state.pdf_cards.scope.borrow(), old, "no new card was requested");
    drop(wake);
}

// With only the card reader started, the setup waker must be inherited
// by its first request. This avoids a mistaken wake from other panels.
#[test]
fn job217_the_first_pdf_card_reader_has_its_own_presentation_wake() {
    let folder = LivePdfFolder(std::env::temp_dir().join(format!("pdf-wake-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("Report.pdf"), b"known source").unwrap();
    keep(&folder.0, "Report.pdf", crate::pdf::ReadablePdf { pdf: "Report.pdf".into(), text: None, pictures: vec![], pages: 2 });
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.teammates[s.selected].folder = Some(folder.0.to_string_lossy().into_owned());
    s.demo = true;
    let (wake, woke) = std::sync::mpsc::channel();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    s.pdf_cards.live_capture = true;
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(move |key| {
        entered.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap(); source_stamp(key.0.as_deref(), &key.1)
    }));
    while woke.try_recv().is_ok() {}
    assert_eq!(card_reading(&s, "Report.pdf").pages, None);
    starts.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(woke.try_recv().is_err());
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the PDF card worker itself wakes the window");
    assert_eq!(card_reading(&s, "Report.pdf").pages, Some(2));
}

// The paint path, not just poll, retires old card requests. Reopening
// the same named attachment in a new page scope asks for its own file.
#[test]
fn job217_a_new_pdf_draw_scope_asks_while_the_old_card_read_is_held() {
    let (entered, starts) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let (mut rt, dir, wake) = live_pdf_window(move |key| {
        entered.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap();
        source_stamp(key.0.as_deref(), &key.1)
    });
    rt.frame(0.0);
    starts.recv_timeout(Duration::from_secs(30)).unwrap();
    std::fs::write(dir.0.join("Report.pdf"), b"new known source in the next visit").unwrap();
    keep(&dir.0, "Report.pdf", crate::pdf::ReadablePdf {
        pdf: "Report.pdf".into(), text: None, pictures: vec![], pages: 4,
    });
    let (entered, starts) = std::sync::mpsc::channel();
    rt.update(move |s,_| {
        s.page_visit += 1;
        *s.pdf_cards.read_stamp.get_mut() = Some(Box::new(move |key| {
            entered.send(()).unwrap(); source_stamp(key.0.as_deref(), &key.1)
        }));
    });
    rt.frame(0.0);
    starts.recv_timeout(Duration::from_secs(30)).expect("the new picture's worker does not wait for the retired page");
    wait_pdf(&mut rt, &wake, 1.0, "PDF · 4 pages");
    release.send(()).unwrap();
    rt.frame(0.0);
    assert!(pdf_says(&rt, "PDF · 4 pages"));
}

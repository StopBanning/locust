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
    assert!(FILE_CHECKS.with(|n| n.replace(0)) > 0, "both sources were first checked");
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
    rt.update_if(|s, tx| crate::poll_data(s, 2.25, tx));
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "PDF stamp checks must not follow every data wake");
    rt.update_if(|s, tx| {
        crate::pages::show(s, crate::pages::Page::Settings);
        crate::poll_data(s, 3.25, tx)
    });
    assert_eq!(FILE_CHECKS.with(|n| n.replace(0)), 0, "a hidden thread's PDF files are not polled");
}

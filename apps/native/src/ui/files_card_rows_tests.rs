//! The "Edited N files" card as Electron draws it (Colin's asks 45 and 40, 6 Dec), over scenes.rs `thread_files_turn`.
//! Electron at 3f8b2e0b2 is the spec: ActivityCard.tsx (files variant) and shell.css.
use super::*;
use rune::{ElementInfo, FontSmoothing, Runtime};

fn draw(s: State) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(FontSmoothing::Off);
    let mut rt = Runtime::with_text(s,
        |s, _| crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (740.0, 1500.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.02);
    rt
}

fn scene(seen: bool) -> State {
    let mut s = State::default();
    crate::scenes::thread_files_turn(&mut s, seen);
    s
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn said(rt: &Runtime<State>, words: &str) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("{words:?} on the card"))
}

fn button(rt: &Runtime<State>, label: &str) -> Option<ElementInfo> {
    shown(rt).into_iter().find(|e| e.role == "button" && e.label.as_deref() == Some(label))
}

fn press(rt: &mut Runtime<State>, e: &ElementInfo) {
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.04);
    rt.frame(0.20);
}

// Electron 3f8b2e0b2: missionView.ts:3441–3447 preserves the explicit empty command as the name,
// :512–527 passes it through, and :599–602,625–632 keeps the first row per raw path. The card
// draws the resulting rows in order (ActivityCard.tsx:410,566); the first tool is its display fallback.
#[test]
fn the_card_lists_its_rows_in_the_order_the_turn_made_them() {
    let rt = draw(scene(false));
    assert!(button(&rt, "Edited 4 files").is_some(), "the two empty commands contribute just one row");
    let tops: Vec<f32> = ["edit_file", "receipt.ts", "plan.md", "rows.ts"].iter().map(|w| said(&rt, w).rect[1]).collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
    assert!(!shown(&rt).iter().any(|e| e.text.as_deref() == Some("write_file")),
        "the later unnamed call doesn't get a row by virtue of its display fallback");
}

// Electron missionView.ts:3441–3447 preserves the empty target; :2402–2409 and :2475–2477
// count only reported names in this sentence. ActivityCard.tsx:505,511–514 mounts the words
// and then the counts. The later receipt still keeps its unnamed row (:599–632).
#[test]
fn the_window_steps_caption_does_not_count_unnamed_calls_as_files() {
    for dark in [true, false] {
        let mut state = scene(false);
        state.appearance = Some(dark);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(FontSmoothing::Off);
        let mut rt = Runtime::with_text(state, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt.frame(0.05);
        let fold = said(&rt, "Edited 2 files, created a file");
        assert!(fold.key.as_deref().is_some_and(|key| key.starts_with("fold-words/")));
        let counts = shown(&rt).into_iter().find(|e| e.key.as_deref().is_some_and(|key| key.starts_with("fold-counts/")))
            .expect("the step still has counts");
        let gap = counts.rect[0] - (fold.rect[0] + fold.rect[2]);
        let style = crate::look::tokens(dark);
        assert!((gap - style.px("space-3")).abs() < 0.02, "shell.css:2018–2022: the counts follow the actual word box by one gap");
        let marks: Vec<_> = shown(&rt).into_iter().filter(|e| e.path.starts_with(&format!("{}/", counts.path)))
            .filter_map(|e| e.text).collect();
        assert_eq!(marks, ["+4", "−2"]);
        assert!(button(&rt, "Edited 4 files").is_some(), "the receipt counts its display rows, not the step's names");
    }
}

// ActivityCard.tsx:609-646: every counted file row has Open, Copy and Show at its right edge whatever the folder; only a
// turn whose files are elsewhere (FilesElsewhere, a cloud turn) withholds them. This window knows no folder for it.
#[test]
fn every_counted_file_has_open_copy_and_show_at_its_right_edge_without_a_known_folder() {
    let rt = draw(scene(false));
    for (name, path) in [("receipt.ts", "src/receipt.ts"), ("plan.md", "notes/plan.md"), ("rows.ts", "src/rows.ts")] {
        let row = said(&rt, name);
        let labels = [format!("Open {path}"), format!("Copy {path}"), format!("Show {path} in the file manager")];
        let found: Vec<ElementInfo> = labels.iter().map(|l| button(&rt, l).unwrap_or_else(|| panic!("{l} on its row"))).collect();
        for b in &found {
            assert_eq!([b.rect[2], b.rect[3]], [26.0, 26.0], "shell.css:2168-2184, 26 by 26");
            assert!(b.rect[1] <= row.rect[1] + row.rect[3] && row.rect[1] <= b.rect[1] + b.rect[3], "{name}: on the row's line");
            assert!(b.rect[0] > row.rect[0]);
        }
        assert!(found[0].rect[0] < found[1].rect[0] && found[1].rect[0] < found[2].rect[0], "Open, Copy, Show in that order");
    }
}

// ActivityCard.tsx:65–69 gives the exact refusal; CopyButton.tsx:26–50 puts it on
// the button and says “Not copied”, not a second note occupying the card's last row.
#[test]
fn a_press_on_a_file_locust_cannot_reach_says_so_in_words() {
    let mut rt = draw(scene(false));
    let copy = button(&rt, "Copy src/receipt.ts").expect("Copy on the row");
    press(&mut rt, &copy);
    let copy = button(&rt, "Copy src/receipt.ts").expect("the row still offers Copy");
    assert_eq!(copy.help.as_deref(), Some("Locust could not reach that file."));
    assert!(shown(&rt).iter().any(|e| e.text.as_deref() == Some("Not copied") && e.path.starts_with(&format!("{}/", copy.path))), "the refusal stays on the button");
    assert!(!shown(&rt).iter().any(|e| e.text.as_deref() == Some("Locust could not reach that file.")), "no separate card-footer note for a failed copy");
}

// Electron ActivityCard.tsx:930–943 shows the tool fallback for an unnamed row;
// missionView.ts:599–632 deduplicates on the empty name, not that fallback.
#[test]
fn a_call_that_named_no_file_reads_its_name_once() {
    let rt = draw(scene(false));
    let els = shown(&rt);
    assert_eq!(els.iter().filter(|e| e.text.as_deref() == Some("edit_file")).count(), 1);
    assert!(!els.iter().any(|e| e.text.as_deref() == Some("write_file") || e.text.as_deref() == Some("Edit")),
        "the first unnamed tool is displayed once, without another name or alias");
}

fn card(rt: &Runtime<State>) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/turn-foot"))).expect("the files card")
}

// ActivityCard.tsx:492,521 and shell.css:1891–1895,1958–1972: the
// card and its own clickable head are two separately bordered boxes.
#[test]
fn finished_files_card_keeps_the_inner_button_border_and_inset() {
    let l = crate::look::controls::Look::new(true);
    for seen in [false, true] {
        let rt = draw(scene(seen));
        let outer = card(&rt);
        let label = if seen { "Edited 4 files · 1 more changed in the folder" } else { "Edited 4 files" };
        let head = button(&rt, label).unwrap();
        assert_eq!(outer.border_width, 1.0);
        assert_eq!(head.border_width, outer.border_width);
        assert_eq!(head.border, l.c("border-card"));
        assert_eq!(head.radius, l.t.px("radius-card"));
        assert_eq!(head.rect[0] - outer.rect[0], outer.border_width);
        let words = said(&rt, label);
        // The diff icon and the padding are both inside the button's border.
        let gap = l.t.px("space-5");
        assert_eq!(words.rect[0] - head.rect[0], head.border_width + gap + 14.0 + gap);
    }
}

// ActivityCard.tsx:511–514,534–537 and LineCounts.tsx:11–19: the
// whitespace node does not fill either flex gap. shell.css:2073–2077
// uses space-3 for steps; :1978–1982 uses space-4 for activity totals.
#[test]
fn steps_and_finished_file_counts_take_their_own_flex_gaps() {
    let rt = draw(scene(false));
    let l = crate::look::controls::Look::new(true);
    let els = shown(&rt);
    for (prefix, token) in [("fold-counts/", "space-3"), ("/files/totals", "space-4")] {
        let parent = els.iter().find(|e| e.key.as_deref().is_some_and(|k|
            if prefix.ends_with('/') { k.starts_with(prefix) } else { k.ends_with(prefix) }
        )).expect("one counted fold");
        let mark = |word| els.iter().find(|e| e.path.starts_with(&format!("{}/", parent.path))
            && e.text.as_deref() == Some(word)).unwrap();
        let plus = mark("+4");
        let minus = mark("−2");
        let gap = minus.rect[0] - plus.rect[0] - plus.rect[2];
        assert!((gap - l.t.px(token)).abs() < 0.02, "{prefix}: {gap} vs {token}");
    }
}

// ActivityCard.tsx:950–970 keeps the empty path's flex slot before the
// tool. Mono status uses shell.css:2332–2337, result :2352–2359.
#[test]
fn the_unnamed_edit_keeps_one_empty_slot_before_the_tool_tag() {
    let rt = draw(scene(false));
    let l = crate::look::controls::Look::new(true);
    let gap = l.t.px("space-5");
    let outer = card(&rt);
    let status = said(&rt, "edit_file");
    let reason = said(&rt, "Claude Code did not report the change");
    assert_eq!(status.rect[0] - outer.rect[0], outer.border_width + 14.0 + gap * 3.0);
    assert!((reason.rect[0] - (status.rect[0] + status.rect[2] + gap)).abs() < 0.02);
    assert!((status.rect[3] - l.t.px("text-mono-label") * type_::LEADING).abs() < 0.02);
}

// ask 40: ActivityCard.tsx:906-943 draws the host's row as `.lc-filerow` like every other, and shell.css:2127-2140 pads
// each `.lc-filerow` `var(--lc-space-4) var(--lc-space-5)` (tokens.css:576-577: 8px 12px). It is the card's last row, so
// its words end 8px above the card's bottom edge, not on it.
#[test]
fn the_seen_on_disk_row_is_inset_from_the_cards_bottom_edge_like_the_other_rows() {
    let rt = draw(scene(true));
    let words = said(&rt, "changed · seen on disk");
    let card = card(&rt);
    let (bottom, edge) = (words.rect[1] + words.rect[3], card.rect[1] + card.rect[3]);
    assert!(edge - bottom >= 8.0, "words end at {bottom}, the card at {edge}");
    assert!(words.rect[0] - card.rect[0] >= 12.0, "{:?} in {:?}", words.rect, card.rect);
}

// ActivityCard.tsx:916-917: the host's row names the file by its name (`fileName`), in `.lc-filerow__name`, after its
// FileTypeIcon, as the counted rows do (:566-580). A .bin and a .md both take a 14px icon (shell.css:2293-2296 svg,
// :2322-2326 `is-plain`; a lettered badge is 16, :2264-2271), so their names start at the same x.
#[test]
fn the_seen_row_names_its_file_where_the_counted_rows_name_theirs() {
    let rt = draw(scene(true));
    let name = said(&rt, "totals.bin");
    assert_eq!(name.rect[0], said(&rt, "plan.md").rect[0], "the names line up");
    assert!(!shown(&rt).iter().any(|e| e.text.as_deref() == Some("fixtures/totals.bin")), "a name, not the path");
}

// ActivityCard.tsx:922-942: Open (`lc-filerow__view`) and Show (`lc-filerow__reveal`) at the row's right edge, 26 by 26
// (shell.css:2168-2184), and no Copy: the host's row has no text it read.
#[test]
fn the_seen_row_has_open_and_show_at_its_right_edge_and_no_copy() {
    let rt = draw(scene(true));
    let words = said(&rt, "changed · seen on disk");
    let open = button(&rt, "Open fixtures/totals.bin").expect("Open on the seen row");
    let show = button(&rt, "Show fixtures/totals.bin in the file manager").expect("Show on the seen row");
    for b in [&open, &show] {
        assert_eq!([b.rect[2], b.rect[3]], [26.0, 26.0]);
        assert!(b.rect[1] <= words.rect[1] + words.rect[3] && words.rect[1] <= b.rect[1] + b.rect[3], "on the row's line");
        assert!(b.rect[0] > words.rect[0] + words.rect[2]);
    }
    assert!(open.rect[0] < show.rect[0], "Open, then Show");
    assert!(button(&rt, "Copy fixtures/totals.bin").is_none());
}

// ActivityCard.tsx:67: as on the counted rows, a file this window cannot reach is refused in words.
#[test]
fn open_on_a_seen_file_locust_cannot_reach_says_so_in_words() {
    let mut rt = draw(scene(true));
    let open = button(&rt, "Open fixtures/totals.bin").expect("Open on the seen row");
    press(&mut rt, &open);
    assert!(shown(&rt).iter().any(|e| e.text.as_deref() == Some("Locust could not reach that file.")));
}

// Invisible to the suite: run alone with LOCUST_FILES_CARD_REVIEW=<folder> to write unpinned pictures
// and layout records, dark and light, at the paired Electron viewport.
#[test]
fn render_files_card_for_review() {
    let Some(path) = std::env::var_os("LOCUST_FILES_CARD_REVIEW") else { return };
    let dir = std::path::PathBuf::from(path);
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("thread-files", crate::scenes::thread_files_scene),
        ("thread-files-light", crate::scenes::thread_files_light_scene),
        ("thread-files-seen", crate::scenes::thread_files_seen_scene),
        ("thread-files-seen-light", crate::scenes::thread_files_seen_light_scene),
    ];
    let name = std::env::var("LOCUST_FILES_CARD_SCENE").unwrap_or_else(|_| "thread-files".into());
    crate::picture_render(SCENES, vec!["--scene".into(), name.clone(),
        "--snap".into(), dir.join(format!("{name}.png")).to_string_lossy().into_owned(),
        "--tree".into(), dir.join(format!("{name}.tree.json")).to_string_lossy().into_owned(),
        "--at".into(), "2".into(), "--scale".into(), "1".into(), "--size".into(), "1219x800".into()]);
}

struct FileFixture(std::path::PathBuf);
impl FileFixture {
    fn mounted() -> (Self, Runtime<State>) {
        let root = std::env::temp_dir().join(format!("locust-files-foot-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        let saved = Self(root.canonicalize().unwrap());
        std::fs::write(saved.0.join("src/receipt.ts"), "export const receipt = 420;\n").unwrap();
        let mut s = scene(false);
        s.teammates[0].folder = Some(saved.0.to_string_lossy().into_owned());
        s.ledger.as_mut().unwrap().header.folder = s.teammates[0].folder.clone();
        (saved, draw(s))
    }
}
impl Drop for FileFixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

// Electron ActivityCard.tsx:609–646, CopyButton.tsx:26–50.
#[test]
fn counted_file_copy_reads_the_whole_file_and_acknowledges_its_own_button() {
    let (_saved, mut rt) = FileFixture::mounted();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let one = button(&rt, "Copy src/receipt.ts").expect("Copy on the counted row");
    press(&mut rt, &one);
    for _ in 0..10 { rt.frame(0.016); }
    assert_eq!(board.text().map(|v| v.to_string()).as_deref(), Some("export const receipt = 420;\n"), "copies the file on disk, not the changed lines");
    let copied = button(&rt, "Copied src/receipt.ts").expect("the completed Copy receipt belongs to the file it read");
    assert_eq!(copied.key, one.key);
    assert_eq!(copied.help.as_deref(), Some("Copied"));
    assert!(button(&rt, "Copy src/rows.ts").is_some(), "another counted file is not marked copied");
    assert!(shown(&rt).iter().any(|e| e.text.as_deref() == Some("Copied") && e.path.starts_with(&format!("{}/", copied.path))));
}

// Electron ActivityCard.tsx:609–622,636–646. Show uses the already-present test-only
// file manager recorder in reveal_finished_file; it does not open any external app.
#[test]
fn counted_file_open_and_show_use_the_same_workspace_file_as_copy() {
    let (saved, mut rt) = FileFixture::mounted();
    let open = button(&rt, "Open src/receipt.ts").expect("Open on the counted row");
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    let (target, file) = rt.state.file_view.as_ref().expect("Open mounts the adjacent file view");
    assert_eq!(target.path, "src/receipt.ts");
    assert_eq!(file.as_deref(), Ok("export const receipt = 420;\n"));
    let show = button(&rt, "Show src/receipt.ts in the file manager").expect("Show on the counted row");
    press(&mut rt, &show);
    assert_eq!(rt.state.handed_file_refusal.as_ref().map(|(_, path)| std::path::Path::new(path)), Some(saved.0.join("src/receipt.ts").as_path()),
        "the test-only reveal recorder got the canonical file");
}

// Electron missionView.ts:4177, Thread.tsx:687, ActivityCard.tsx:991–1012.
#[test]
fn the_unreported_files_use_the_recorded_runtime_and_a_stopped_row_explains_itself() {
    let mut s = scene(false);
    let pane = s.ledger.as_mut().unwrap();
    for item in &mut pane.items {
        if let ledger::Item::Tool { detail, name, status, .. } = item {
            detail.reported_by = "codex".into();
            // missionView.ts:625–632 holds the first of the two empty keys.
            if name == "edit_file" {
                *status = ledger::Status::Running;
            }
        }
    }
    pane.items.insert(2, ledger::Item::Tool {
        name: "Write".into(),
        summary: "notes/unknown.md".into(),
        status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail { reported_by: "codex".into(), ..Default::default() }),
    });
    pane.snapshot.items = pane.items.clone();
    let rt = draw(s);
    let runtime = said(&rt, "Codex CLI did not report the change");
    let first_row = said(&rt, "edit_file");
    assert!(runtime.rect[0] > first_row.rect[0]);
    let centre = |e: &ElementInfo| e.rect[1] + e.rect[3] / 2.0;
    assert!((centre(&said(&rt, "not confirmed")) - centre(&first_row)).abs() < 0.02,
        "the retained unnamed row still explains its unsettled state on the same flex line");
    assert!(!shown(&rt).iter().any(|e| e.text.as_deref() == Some("Claude Code did not report the change")), "not the teammate’s current Claude route");
    assert_eq!(said(&rt, "not confirmed").help.as_deref(),
        Some("Codex CLI started this change and never said it finished. The file may still have changed."));
}

// ActivityCard.tsx:570,917,966: the three finished-files row kinds share the file menu.
// The fallback name of a pathless tool is not a file, and must still do nothing.
#[test]
fn job206_finished_files_open_the_menu_on_each_actual_path_not_on_a_tool_name() {
    let mut s = scene(true);
    let pane = s.ledger.as_mut().unwrap();
    pane.items.insert(2, ledger::Item::Tool {
        name: "Write".into(), summary: "notes/unknown.md".into(),
        status: ledger::Status::Done, detail: Box::new(ledger::ToolDetail::default()),
    });
    pane.snapshot.items = pane.items.clone();
    let mut rt = Runtime::new(s, |s, _| {
        let p = Palette::new(true);
        col().w_full().h_full().child(crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "", &p, s))
            .children(crate::context_menu::view(s, &p, (740.0, 1500.0), None))
    }, (740.0, 1500.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.02);
    for (shown_name, expected_name) in [
        ("receipt.ts", "receipt.ts"),
        ("totals.bin", "totals.bin"),
        ("notes/unknown.md", "unknown.md"),
    ] {
        let node = said(&rt, shown_name);
        let [x, y, w, h] = node.rect;
        rt.secondary_down(x + w / 2.0, y + h / 2.0);
        rt.secondary_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.04);
        let menu = rt.state.row_menu.as_ref().expect("secondary press opens the actual file menu");
        assert_eq!(menu.title, expected_name);
        let copy = shown(&rt).into_iter().find(|e| e.role == "menuitem" && e.label.as_deref() == Some("Copy file name"))
            .expect("the shared menu really draws Copy file name");
        let board = rune::clipboard::memory();
        rt.use_clipboard(&board);
        press(&mut rt, &copy);
        for _ in 0..8 { rt.frame(0.016); }
        assert_eq!(board.text().map(|v| v.to_string()).as_deref(), Some(expected_name));
    }
    let tool = said(&rt, "edit_file");
    let [x, y, w, h] = tool.rect;
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.04);
    assert!(rt.state.row_menu.is_none(), "a pathless tool is not offered as a file");
}

/// ActivityCard.tsx:609–646; shell.css:2127–2140,2168–2184; Thread.tsx:668–688.
#[test]
fn job232_file_card_rows_and_trace_have_named_controls_and_measured_space() {
    let rt = draw(scene(false));
    let els = shown(&rt);
    let foot = card(&rt);
    let names = ["receipt.ts", "plan.md", "rows.ts"].map(|word| said(&rt, word));
    for pair in names.windows(2) {
        let gap = pair[1].rect[1] - pair[0].rect[1] - pair[0].rect[3];
        assert!(gap >= 8.0, "file names have distinct rows: {gap} points");
    }
    for e in els.iter().filter(|e| e.role == "button" && e.path.starts_with(&format!("{}/", foot.path))) {
        assert!(e.label.as_deref().is_some_and(|name| !name.is_empty()) || e.text.as_deref().is_some_and(|name| !name.is_empty()),
            "file card button has no accessible name: {:?}", e.key);
    }
    let duration = els.iter().find(|e| e.key.as_deref().is_some_and(|key| key.contains("/trace-words/") && key.ends_with("/time/words")))
        .or_else(|| els.iter().find(|e| e.key.as_deref().is_some_and(|key| key.contains("/trace-words/"))))
        .expect("trace time");
    assert!((duration.rect[0] - foot.rect[0]).abs() < 0.6, "trace and files share their left edge");
    let copy = els.iter().find(|e| e.key.as_deref().is_some_and(|key| key.contains("/trace-copy/"))).expect("copy at trace's end");
    assert_eq!(copy.label.as_deref(), Some("Copy this reply"));
}

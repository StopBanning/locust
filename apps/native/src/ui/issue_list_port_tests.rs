//! Start from an issue's list (IssueList.tsx) against Electron at main 3f8b2e0b2: `.lc-issuelist` and its search,
//! rows, title, meta and notes (shell.css:24923-24982 at 3f8b2e0b2, the same text in this tree's shell.css, so the
//! tests read it), and the pointer that makes a row the chosen one. Electron's own cases for the list
//! (choosing-an-issue-sends-nothing.test.tsx) are credited in window_drive_tests.rs and home_panel.rs.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};
use std::path::Path;
use std::time::Duration;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule naming `selector` that sets `prop`.
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&crate::look::tokens(true).raw(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

/// A CSS shorthand of one to four lengths as top, right, bottom, left.
fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        3 => [v[0], v[1], v[2], v[1]],
        _ => [v[0], v[1], v[2], v[3]],
    }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn line(value: &str) -> (f32, Color) {
    let mut parts = value.split_whitespace();
    let w = length(parts.next().unwrap());
    assert_eq!(parts.next(), Some("solid"));
    (w, colour(parts.next().unwrap()))
}

fn same(a: Color, b: Color, what: &str) {
    let d = [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(d < 1e-4, "{what}: {a:?} against Electron's {b:?}");
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

fn issue(number: u64, title: &str, labels: &[&str]) -> ListedIssue {
    ListedIssue {
        number,
        title: title.into(),
        url: format!("https://github.com/acme/hearth/issues/{number}"),
        author: Some("dana".into()),
        created_at: "2026-10-12T09:00:00Z".into(),
        labels: labels.iter().map(|l| (*l).to_owned()).collect(),
    }
}

type List = Runtime<State>;

/// The list open over the box of a conversation in /tmp/hearth, as `/issues` opens it, holding `issues`.
fn list_of(issues: Vec<ListedIssue>, smoothing: rune::FontSmoothing) -> List {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.ledger.as_mut().unwrap().header.folder = Some("/tmp/hearth".into());
    s.ledger.as_mut().unwrap().conversation.conversation_id = Some("conv-a".into());
    let at = target(&s).expect("a folder and a draft");
    s.issues.open = true;
    s.issues.picker_target = Some(at);
    s.issues.issues = issues;
    let mut rt = Runtime::with_text(
        s,
        |s, _| col().w(640.0).child(view_at(s, &Palette::new(true), 1_792_402_200_000).unwrap_or_else(col)),
        (640.0, 900.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    settle(&mut rt);
    rt
}

fn settle(rt: &mut List) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn keyed(rt: &List, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

/// Electron's `words` at 13.5 in Figtree (the first `mono` bytes in the code face), in `ink`, as `smoothing` draws it.
fn painted_as(words: &str, mono: usize, ink: Color, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), mono, ink),
        |(words, mono, ink): &(String, usize, Color), _| {
            let size = length(&css(".lc-issuelist__title", "font-size"));
            let style = rune::TextStyle { size, ..crate::look::controls::Look::new(true).ty.body };
            let spans = if *mono > 0 { vec![rune::Span::new(0, *mono).mono()] } else { Vec::new() };
            row().child(text(words.clone()).key("probe").font(style).color(*ink).spans(spans).no_wrap())
        },
        (900.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    glyphs_over(&probe.instances, r)
}

fn drawn_as(rt: &List, key: &str, mono: usize, ink: Color, smoothing: rune::FontSmoothing) {
    let e = keyed(rt, key);
    let words = e.text.clone().unwrap_or_else(|| panic!("{key} has no words"));
    let drawn = glyphs_over(&rt.instances, e.rect);
    let electron = painted_as(&words, mono, ink, smoothing);
    let alike = drawn.len() == electron.len() && drawn.iter().zip(&electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01));
    assert!(alike, "{key} ({smoothing:?}): painted {drawn:?} against Electron's {electron:?}");
    same(e.text_color.expect("an ink"), ink, &format!("{key}'s ink"));
}

/// `.lc-issuelist` (shell.css:24923-24933): a column 4 apart, padded 6, on `--lc-bg-raised-2` in the card edge with the
/// card radius, 4 in from either side and 6 above the box; `.lc-issuelist__search` (:24934-24944) padded 4/6 in the
/// control edge with its radius, on the field fill.
#[test]
fn the_list_is_a_raised_card_padded_6_and_its_search_a_field_padded_4_6_in_the_control_edge() {
    let gap = length(&css(".lc-issuelist", "gap"));
    let [_, margin_x, margin_bottom, _] = sides(&css(".lc-issuelist", "margin"));
    let pad = length(&css(".lc-issuelist", "padding"));
    let fill = colour(&css(".lc-issuelist", "background"));
    let (edge_w, edge) = line(&css(".lc-issuelist", "border"));
    let radius = length(&css(".lc-issuelist", "border-radius"));
    let [search_py, search_px, ..] = sides(&css(".lc-issuelist__search", "padding"));
    let (search_edge_w, search_edge) = line(&css(".lc-issuelist__search", "border"));
    let search_radius = length(&css(".lc-issuelist__search", "border-radius"));
    let search_fill = colour(&css(".lc-issuelist__search", "background"));
    let rt = list_of(vec![issue(5, "Crashes on start", &["bug"])], rune::FontSmoothing::default());
    let frame = keyed(&rt, "issue-list");
    same(frame.fill, fill, "the card's fill");
    same(frame.border, edge, "the card's edge");
    near(frame.border_width, edge_w, "the edge's width");
    near(frame.radius, radius, "the card's corners");
    near(frame.rect[0], margin_x, "4 in from the left");
    near(640.0 - (frame.rect[0] + frame.rect[2]), margin_x, "4 in from the right");
    let outer = keyed(&rt, "issue-list-place");
    near(outer.rect[1] + outer.rect[3] - (frame.rect[1] + frame.rect[3]), margin_bottom, "6 above the box");
    let search = keyed(&rt, "issue-search");
    near(search.rect[0] - frame.rect[0], edge_w + pad, "padded 6");
    near(search.rect[1] - frame.rect[1], edge_w + pad, "padded 6 above");
    same(search.fill, search_fill, "the field fill");
    same(search.border, search_edge, "the control edge");
    near(search.border_width, search_edge_w, "the control edge's width");
    near(search.radius, search_radius, "the field's corners");
    let rows = keyed(&rt, "issue-rows");
    near(rows.rect[1] - (search.rect[1] + search.rect[3]), gap, "4 apart");
    // The words sit inside the edge and the padding (`box-sizing: border-box`).
    let caret_room = search.rect[3] - 2.0 * (search_py + search_edge_w);
    let face = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    near(caret_room, face.line_height, "one line of the body's text inside 4/6");
    // Typed words start inside the edge and the 6 beside it.
    let mut rt = rt;
    rt.update(|s, _| s.issues.query.replace_text("Crash"));
    settle(&mut rt);
    let search = keyed(&rt, "issue-search");
    let typed = glyphs_over(&rt.instances, search.rect);
    let alone = painted_as("Crash", 0, colour(&css(".lc-issuelist__search", "color")), rune::FontSmoothing::default());
    assert_eq!(typed.len(), alone.len(), "the typed words: {typed:?}");
    near(typed[0][0] - alone[0][0], search_edge_w + search_px, "the words 6 in from the edge");
}

/// `.lc-issuelist__row` (:24954-24969): padded 4/6, 4 between title and meta, the control radius; `.is-active` on the
/// hover wash. `.lc-issuelist__title` (:24970-24972) 13.5 primary with `#N` in the code face (`.lc-mono`, :54-56) in
/// the same ink, wrapping; `.lc-issuelist__meta` (:24973-24976) 13.5 muted.
#[test]
fn a_row_is_padded_4_6_with_its_title_13_5_primary_its_number_in_the_code_face_and_its_meta_muted() {
    let [py, px, ..] = sides(&css(".lc-issuelist__row", "padding"));
    let row_gap = length(&css(".lc-issuelist__row", "gap"));
    let row_radius = length(&css(".lc-issuelist__row", "border-radius"));
    let active = colour(&css(".lc-issuelist__row.is-active", "background"));
    let ink = colour(&css(".lc-issuelist__row", "color"));
    let muted = colour(&css(".lc-issuelist__meta", "color"));
    assert_eq!(css(".lc-issuelist__title", "font-size"), "var(--lc-text-body)");
    assert_eq!(css(".lc-issuelist__meta", "font-size"), "var(--lc-text-body)");
    for smoothing in SMOOTHINGS {
        let rt = list_of(vec![issue(5, "Crashes on start", &["bug"]), issue(7, "Settings forget the theme", &[])], smoothing);
        let first = keyed(&rt, "issue-5");
        let title = keyed(&rt, "issue-5-title");
        let meta = keyed(&rt, "issue-5-meta");
        near(title.rect[0] - first.rect[0], px, "padded 6 across");
        near(title.rect[1] - first.rect[1], py, "padded 4 down");
        near(meta.rect[1] - (title.rect[1] + title.rect[3]), row_gap, "4 between title and meta");
        near(first.rect[1] + first.rect[3] - (meta.rect[1] + meta.rect[3]), py, "padded 4 under");
        near(first.radius, row_radius, "the control radius");
        same(first.fill, active, "the chosen row on the hover wash");
        assert!(keyed(&rt, "issue-7").fill.a < 1e-4, "the others on nothing");
        drawn_as(&rt, "issue-5-title", "#5".len(), ink, smoothing);
        drawn_as(&rt, "issue-5-meta", 0, muted, smoothing);
        assert_eq!(meta.text.as_deref().map(|m| m.starts_with("dana · ") && m.ends_with(" · bug")), Some(true), "{:?}", meta.text);
    }
    // A long title wraps rather than being cut.
    let long = "Crashes on start when the folder holds a symlink that points back at its own parent directory, and again after the window is restored from the dock";
    let rt = list_of(vec![issue(5, long, &[])], rune::FontSmoothing::default());
    let title = keyed(&rt, "issue-5-title");
    let face = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    assert!(title.rect[3] > face.line_height * 1.5, "wraps onto a second line: {:?}", title.rect);
    assert_eq!(title.text.as_deref(), Some(format!("#5 {long}").as_str()));
}

/// `.lc-issuelist__empty` (:24978-24982): the folder's empty list, a search that matches nothing and the could-not-read
/// note are 13.5 muted.
#[test]
fn the_empty_list_and_its_notes_read_13_5_muted() {
    let muted = colour(&css(".lc-issuelist__empty", "color"));
    assert_eq!(css(".lc-issuelist__empty", "font-size"), "var(--lc-text-body)");
    for smoothing in SMOOTHINGS {
        let rt = list_of(Vec::new(), smoothing);
        assert_eq!(keyed(&rt, "issue-empty").text.as_deref(), Some("No open issues."));
        drawn_as(&rt, "issue-empty", 0, muted, smoothing);
        let mut rt = list_of(vec![issue(5, "Crashes on start", &[])], smoothing);
        rt.update(|s, _| {
            s.issues.query.replace_text("nothing like it");
            s.issues.empty = Some("That issue could not be read. The box is unchanged.".into());
        });
        settle(&mut rt);
        assert_eq!(keyed(&rt, "issue-empty").text.as_deref(), Some("No issue matches that."));
        drawn_as(&rt, "issue-empty", 0, muted, smoothing);
        drawn_as(&rt, "issue-empty-note", 0, muted, smoothing);
    }
}

/// `.lc-issuelist { max-height: 280px }` with `.lc-issuelist__rows { overflow: auto }` (:24932, :24949-24953): a long
/// list stops at 280 and its rows scroll under the search, which stays.
#[test]
fn a_long_list_stops_at_280_and_its_rows_scroll_under_the_search() {
    let max = length(&css(".lc-issuelist", "max-height"));
    assert_eq!(css(".lc-issuelist__rows", "overflow"), "auto");
    let issues: Vec<ListedIssue> = (1..=20).map(|n| issue(n, &format!("Issue number {n}"), &["bug"])).collect();
    let mut rt = list_of(issues, rune::FontSmoothing::default());
    let frame = keyed(&rt, "issue-list");
    near(frame.rect[3], max, "the list's height");
    let rows = keyed(&rt, "issue-rows");
    assert!(rows.rect[1] + rows.rect[3] <= frame.rect[1] + frame.rect[3] + 0.5, "the rows stay inside the card");
    let last = keyed(&rt, "issue-20");
    assert!(last.visible[3] <= 0.0, "the last row waits below: {:?}", last.visible);
    rt.update(|_, tx| tx.scroll_to_instant("issue-rows", 0.0, 10_000.0));
    settle(&mut rt);
    assert!(keyed(&rt, "issue-20").visible[3] > 0.0, "and scrolls into view");
    assert!(keyed(&rt, "issue-search").visible[3] > 0.0, "the search stays");
    // A short list is its own height.
    let rt = list_of(vec![issue(5, "Crashes on start", &[])], rune::FontSmoothing::default());
    assert!(keyed(&rt, "issue-list").rect[3] < max);
}

/// IssueList.tsx `onMouseEnter={() => setAt(index)}`: the pointer over a row makes it the chosen one, so Enter takes it.
/// A row drawn before the search changed points at its own issue when the pointer reaches it, never at whatever now
/// stands at its old place.
#[test]
fn the_pointer_over_a_row_makes_it_the_chosen_one_even_after_the_search_moved_the_rows() {
    let rt0 = list_of(vec![issue(5, "Crashes on start", &[]), issue(7, "Settings forget the theme", &[]), issue(9, "Theme flickers", &[])], rune::FontSmoothing::default());
    let mut rt = rt0;
    let r = keyed(&rt, "issue-9").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    assert_eq!(active_at(&rt.state), 2, "the row under the pointer is chosen");
    same(keyed(&rt, "issue-9").fill, colour(&css(".lc-issuelist__row.is-active", "background")), "on the hover wash");
    assert!(keyed(&rt, "issue-5").fill.a < 1e-4);
    // The search leaves #7 and #9; the pointer then reaches the row drawn as #7, in the second place.
    rt.pointer_move(0.0, 890.0);
    settle(&mut rt);
    let r = keyed(&rt, "issue-7").rect;
    rt.update(|s, _| s.issues.query.replace_text("theme"));
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    let shown_now: Vec<u64> = shown(&rt.state).iter().map(|i| i.number).collect();
    assert_eq!(shown_now, [7, 9]);
    assert_eq!(shown_now[active_at(&rt.state).min(1)], 7, "the pointer chose #7, the row it reached");
}

/// IssueList.tsx `onClick={() => onChoose(issue.number)}`: a press reads the issue it names, and a press on a list that
/// closed before the next frame reads nothing.
#[test]
fn a_press_reads_the_issue_its_row_names_and_nothing_once_the_list_closed() {
    let fixture = || {
        let mut rt = list_of(vec![issue(5, "Crashes on start", &[])], rune::FontSmoothing::default());
        let (wake, answer) = std::sync::mpsc::channel();
        rt.update(move |s, _| {
            s.issues.gh = Some(Arc::new(|_args: &[&str], _at: &Path| {
                Ok(serde_json::json!({"title": "Crashes on start", "url": "https://github.com/acme/hearth/issues/5", "body": "It dies.", "labels": [], "comments": []}).to_string())
            }));
            s.issues_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        });
        (rt, answer)
    };
    let (mut rt, _) = fixture();
    let r = keyed(&rt, "issue-5").rect;
    rt.update(|s, _| s.issues.open = false);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.issues_job.is_pending(), "a closed list queues no read");
    assert!(rt.state.issues_job.take().is_none(), "a closed list reads nothing");
    let (mut rt, answer) = fixture();
    let r = keyed(&rt, "issue-5").rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    answer.recv_timeout(Duration::from_secs(4)).expect("the read did not finish");
    assert!(matches!(rt.state.issues_job.take(), Some(Answer::Opened(..))), "the press reads #5");
    assert_eq!(keyed(&rt, "issue-5").role, "option");
}

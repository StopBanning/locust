//! A new file in the fold (DocPreview.tsx) against Electron at main 3f8b2e0b2: its band `.lc-docpreview`
//! (shell.css:2401-2409 at 3f8b2e0b2), the page `.lc-docpreview__page` (:2411-2422), the foot, its Open pill and its
//! switch (:2424-2478), the table's inset `.lc-docpreview__table` (:21409-21411) and SheetView's compact note
//! (SheetView.tsx). These rules are the same text in this tree's shell.css (`git diff 3f8b2e0b2` touches none of
//! them), so the tests read it. Electron's own cases for a new document are credited in activity_drawers.rs; these
//! measure what DocPreview.tsx and its stylesheet decide, through the fold as the window draws it.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};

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

/// A CSS `padding` shorthand as top, right, bottom, left.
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

/// `1px solid var(--lc-border-hairline)`'s width and colour.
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

/// Both ways glyphs are rasterised (`On` is macOS's default, `Off` the default elsewhere).
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

const GUIDE: &str = "diff --git a/brand-guide.md b/brand-guide.md\nnew file mode 100644\n--- /dev/null\n+++ b/brand-guide.md\n@@ -0,0 +1,5 @@\n+# Small Bakery Brand Guide\n+\n+## Colour Palette\n+\n+- **Crust** `#6B4226` for headlines";

/// A new Markdown file of `n` paragraphs, long enough past a dozen to run past the page's height.
fn long_guide(n: usize) -> String {
    let mut lines = vec!["# Small Bakery Brand Guide".to_owned()];
    for k in 0..n {
        lines.push(String::new());
        lines.push(format!("Paragraph {k}: warm, plain and proud, the way the bakery speaks to the street every morning."));
    }
    let mut patch = format!("--- /dev/null\n+++ b/brand-guide.md\n@@ -0,0 +1,{} @@", lines.len());
    for l in &lines {
        patch.push_str("\n+");
        patch.push_str(l);
    }
    patch
}

const BUDGET: &str = "--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,3 @@\n+Category,Budgeted\n+Rent,\"1,400\"\n+Food,500";

fn written(path: &str, patch: &str) -> ledger::Item {
    let (a, d) = locust_core::changes::parse(patch).iter().fold((0, 0), |(a, d), f| {
        let c = f.counts();
        (a + c.0, d + c.1)
    });
    ledger::Item::Tool {
        name: "write".into(),
        summary: path.into(),
        status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail {
            id: "t1".into(),
            finished: true,
            exit_code: Some(0),
            patch: Some(locust_core::activity_entries::Patch { text: patch.into(), added: a, removed: d, truncated: false }),
            ..Default::default()
        }),
    }
}

type Fold = Runtime<State>;

thread_local! {
    /// The fold's record (a window is drawn by a plain function, so its items wait here).
    static ITEMS: std::cell::RefCell<Vec<ledger::Item>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The fold open with its one file open (Electron's `openByDefault`), in a conversation with a folder when `folder`.
fn fold(item: ledger::Item, folder: bool, smoothing: rune::FontSmoothing) -> Fold {
    let mut s = State::default();
    s.activity_open.insert("conv/group/t1".into(), true);
    s.activity_open.insert("conv/t1/file/0".into(), true);
    if folder {
        s.teammates.push(crate::Teammate { id: "tm".into(), name: "Iris".into(), role: "Custom".into(), model: None, runtime: Some("opencode".into()), folder: Some("C:/work".into()), runs_in: "ask".into(), account: None, busy: false });
        s.conversations.insert("tm".into(), Default::default());
    }
    ITEMS.with(|items| *items.borrow_mut() = vec![item]);
    let mut rt = Runtime::with_text(s, |s, _| ITEMS.with(|items| activity_group(&items.borrow(), &Palette::new(true), s, "conv")), (700.0, 1400.0), Env::new(true, 1.0), fonts(smoothing));
    // The page reads its own height once laid out (Electron's `useLayoutEffect`), so the view runs again.
    settle(&mut rt);
    rt
}

/// Frames enough for what was pressed to land and for anything new to finish coming in.
fn settle(rt: &mut Fold) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

const KEY: &str = "conv/t1/file/0";

fn keyed(rt: &Fold, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn keyed_opt(rt: &Fold, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn said(rt: &Fold, words: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn size_of(rt: &Fold, e: &ElementInfo) -> f32 {
    size_of_opt(rt, e).unwrap_or_else(|| panic!("{:?} is not in the tree", e.text))
}

fn size_of_opt(rt: &Fold, e: &ElementInfo) -> Option<f32> {
    let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    tree.iter().find(|n| n["p"] == e.path).and_then(|node| node["s"].as_f64()).map(|s| s as f32)
}

fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        // Only what shows: a glyph its clip leaves out (the cut page's hidden lines run on under the foot) paints nothing.
        .filter(|i| i.rect[1] < i.clip[3] && i.rect[1] + i.rect[3] > i.clip[1] && i.rect[0] < i.clip[2] && i.rect[0] + i.rect[2] > i.clip[0])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

/// Electron's `words` painted in `style` and `ink` from `at` across the window, rasterised as `smoothing` has it.
fn painted_as(words: &str, style: rune::TextStyle, ink: Color, at: f32, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), style, ink, at),
        |(words, style, ink, at): &(String, rune::TextStyle, Color, f32), _| {
            row().pl(*at).child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap())
        },
        (900.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    glyphs_over(&probe.instances, r)
}

/// An IEEE half-precision float from its 16 bits (a clip's fade widths are packed so, `render::pack_fade`).
fn f16_bits(bits: u32) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((bits >> 10) & 0x1f) as i32;
    let frac = (bits & 0x3ff) as f32;
    sign * if exp == 0 { frac / 1024.0 * 2f32.powi(-14) } else { (1.0 + frac / 1024.0) * 2f32.powi(exp - 15) }
}

fn same_glyphs(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01))
}

/// `--lc-text-description` as the foot sets it (`.lc-docpreview__foot { font-size }`), at Figtree 400, in `ink`.
fn foot_words_alike(rt: &Fold, e: &ElementInfo, ink: Color, smoothing: rune::FontSmoothing) {
    let size = length(&css(".lc-docpreview__foot", "font-size"));
    // A button's words are its label to the accessibility tree; their size is in the glyphs.
    if let Some(drawn) = size_of_opt(rt, e) {
        near(drawn, size, &format!("{:?}'s size", e.text));
    }
    let style = rune::TextStyle { size, ..crate::look::controls::Look::new(true).ty.body };
    let drawn = glyphs_over(&rt.instances, e.rect);
    let electron = painted_as(e.text.as_deref().unwrap(), style, ink, e.rect[0], smoothing);
    assert!(same_glyphs(&drawn, &electron), "{:?} ({smoothing:?}): painted {drawn:?} against Electron's {electron:?}", e.text);
}

fn click(rt: &mut Fold, e: &ElementInfo) {
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
}

// `.lc-docpreview` (shell.css:2401-2405): a band across the card between two hairlines, on `--lc-bg-raised`;
// `.lc-docpreview.is-change` (:2407-2409): the same lines with no fill.
#[test]
fn a_new_document_sits_in_a_band_between_two_hairlines_on_the_raised_fill_and_its_change_drops_the_fill() {
    let (top_w, top_c) = line(&css(".lc-docpreview", "border-top"));
    let (bottom_w, bottom_c) = line(&css(".lc-docpreview", "border-bottom"));
    let raised = colour(&css(".lc-docpreview", "background"));
    assert_eq!(css(".lc-docpreview.is-change", "background"), "transparent");
    let rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    let band = keyed(&rt, &format!("{KEY}/docpreview"));
    same(band.fill, raised, "the band's fill");
    same(band.border, top_c, "the band's lines");
    same(top_c, bottom_c, "Electron's two lines");
    near(band.border_width, top_w.max(bottom_w), "the line");
    // Lines above and below only: the page starts at the band's left edge, a line down from its top, and the foot
    // ends a line above its bottom.
    let page = keyed(&rt, &format!("{KEY}/doc-page"));
    near(page.rect[0], band.rect[0], "no line at the left");
    near(page.rect[1], band.rect[1] + top_w, "the line above");
    let foot = keyed(&rt, &format!("{KEY}/foot"));
    near(foot.rect[0] + foot.rect[2], band.rect[0] + band.rect[2], "no line at the right");
    near(foot.rect[1] + foot.rect[3], band.rect[1] + band.rect[3] - bottom_w, "the line below");
    // Its change: the band keeps its lines and sits on nothing.
    let mut rt = rt;
    let switch = said(&rt, "Show the change").expect("Show the change");
    click(&mut rt, &switch);
    settle(&mut rt);
    let band = keyed(&rt, &format!("{KEY}/docpreview"));
    assert!(band.fill.a < 1e-4, "the change sits on no fill: {:?}", band.fill);
    same(band.border, top_c, "the change keeps its lines");
}

// `.lc-docpreview__page` (shell.css:2411-2417): at most 340 high, padded 12/16/6, the rest hidden; `.is-clipped`
// (:2419-2422) when cut (DocPreview.tsx `scrollHeight > clientHeight + 1`), and then the foot says "The rest is in the
// file." (DocPreview.tsx:142-144).
#[test]
fn a_long_document_is_cut_at_340_padded_12_16_6_and_the_foot_says_the_rest_is_in_the_file() {
    let max = length(&css(".lc-docpreview__page", "max-height"));
    assert_eq!(css(".lc-docpreview__page", "overflow"), "hidden");
    let [top, right, bottom, left] = sides(&css(".lc-docpreview__page", "padding"));
    assert_eq!(css(".lc-docpreview__page.is-clipped", "mask-image"), "linear-gradient(to bottom, #000 72%, transparent)");
    assert!((DOC_PAGE_WHOLE - 0.72).abs() < 1e-6, "the mask is whole to 72%");
    for smoothing in SMOOTHINGS {
        let rt = fold(written("C:/work/brand-guide.md", &long_guide(30)), true, smoothing);
        let page = keyed(&rt, &format!("{KEY}/doc-page/is-clipped"));
        near(page.rect[3], max, "the cut page's height");
        let words = keyed(&rt, &format!("{KEY}/written"));
        near(words.rect[0] - page.rect[0], left, "the page's left padding");
        near(page.rect[0] + page.rect[2] - (words.rect[0] + words.rect[2]), right, "the page's right padding");
        near(words.rect[1] - page.rect[1], top, "the page's top padding");
        assert!(words.rect[3] + top + bottom > max + 1.0, "the written page runs past the cut");
        // What runs past the page is hidden: the last paragraph is laid out below the cut, and none of it shows.
        let last = said(&rt, "Paragraph 29: warm, plain and proud, the way the bakery speaks to the street every morning.").expect("the last paragraph");
        assert!(last.visible[3] <= 0.0, "the rest is hidden: {:?}", last.visible);
        // `.is-clipped`'s mask: the page's words fade linearly over its last 28%, to nothing at its foot.
        let first = said(&rt, "Paragraph 0: warm, plain and proud, the way the bakery speaks to the street every morning.").expect("the first paragraph");
        let glyph = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_GLYPH && i.rect[1] >= first.rect[1] && i.rect[1] < first.rect[1] + first.rect[3]).expect("its glyphs");
        let bottom = f16_bits(glyph.fade[1] >> 16);
        near(-bottom, max * (1.0 - 0.72), "the fade's height (linear)");
        assert!(bottom < 0.0, "a linear ramp, as a CSS gradient mask is");
        let note = said(&rt, "The rest is in the file.").expect("the foot says so");
        foot_words_alike(&rt, &note, colour(&css(".lc-docpreview__note", "color")), smoothing);
        assert!(note.rect[1] >= page.rect[1] + page.rect[3], "in the foot, under the page");
    }
    // A short one is whole: not cut, and no note.
    let rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    let page = keyed(&rt, &format!("{KEY}/doc-page"));
    let words = keyed(&rt, &format!("{KEY}/written"));
    near(page.rect[3], words.rect[3] + top + bottom, "a short page is its own height");
    assert!(page.rect[3] < max);
    assert!(said(&rt, "The rest is in the file.").is_none());
    assert!(keyed_opt(&rt, &format!("{KEY}/doc-page/is-clipped")).is_none());
}

// `.lc-docpreview__page` (shell.css:2415-2416): the prose face at `--lc-text-prose`, the reply's own reading voice.
#[test]
fn a_new_documents_page_reads_in_the_prose_face_at_the_prose_size() {
    assert_eq!(css(".lc-docpreview__page", "font-family"), "var(--lc-font-prose)");
    assert_eq!(css(".lc-docpreview__page", "font-size"), "var(--lc-text-prose)");
    let prose = crate::look::reading_size::px("standard");
    let patch = "--- /dev/null\n+++ b/notes.md\n@@ -0,0 +1,1 @@\n+Warm and plain.";
    for smoothing in SMOOTHINGS {
        let rt = fold(written("C:/work/notes.md", patch), true, smoothing);
        let words = said(&rt, "Warm and plain.").expect("the paragraph");
        near(size_of(&rt, &words), prose, "the page's size");
        let style = crate::look::type_::prose(&State::default().settings_panel.settings.reply_size);
        let electron = painted_as("Warm and plain.", style, words.text_color.unwrap(), words.rect[0], smoothing);
        assert!(same_glyphs(&glyphs_over(&rt.instances, words.rect), &electron), "the prose face ({smoothing:?})");
    }
}

// `.lc-docpreview__foot` (shell.css:2424-2431): a row 8 apart, padded 4/12/6, in 13 muted.
// `.lc-docpreview__open` (:2433-2447): 26 high, padded 0/8, a control-edged pill on the control fill, primary words
// after a 12 file glyph (DocPreview.tsx:137-140), 6 apart. `.lc-docpreview__switch` (:2464-2472): pushed right.
#[test]
fn the_foot_holds_the_open_pill_and_the_switch_pushed_right_padded_4_12_6() {
    let [pt, pr, pb, pl] = sides(&css(".lc-docpreview__foot", "padding"));
    let gap = length(&css(".lc-docpreview__foot", "gap"));
    let pill_h = length(&css(".lc-docpreview__open", "height"));
    let [_, pill_px, _, _] = sides(&css(".lc-docpreview__open", "padding"));
    let pill_gap = length(&css(".lc-docpreview__open", "gap"));
    let (edge_w, edge) = line(&css(".lc-docpreview__open", "border"));
    assert_eq!(css(".lc-docpreview__open", "border-radius"), "999px");
    assert_eq!(css(".lc-docpreview__switch", "margin-left"), "auto");
    for smoothing in SMOOTHINGS {
        let rt = fold(written("C:/work/brand-guide.md", &long_guide(30)), true, smoothing);
        let foot = keyed(&rt, &format!("{KEY}/foot"));
        let pill = keyed(&rt, &format!("{KEY}/open"));
        near(pill.rect[0] - foot.rect[0], pl, "the foot's left padding");
        near(pill.rect[1] - foot.rect[1], pt, "the foot's top padding (the pill is its tallest)");
        near(foot.rect[1] + foot.rect[3] - (pill.rect[1] + pill.rect[3]), pb, "the foot's bottom padding");
        near(pill.rect[3], pill_h, "the pill's height");
        assert!(pill.radius >= pill_h / 2.0, "a pill: {}", pill.radius);
        same(pill.fill, colour(&css(".lc-docpreview__open", "background")), "the pill's fill");
        same(pill.border, edge, "the pill's edge");
        near(pill.border_width, edge_w, "the pill's edge width");
        let icon = keyed(&rt, &format!("{KEY}/open-icon"));
        near(icon.rect[2], 12.0, "the file glyph (DocPreview.tsx `size={12}`)");
        near(icon.rect[0] - pill.rect[0], pill_px + edge_w, "the pill's padding");
        let words = keyed(&rt, &format!("{KEY}/open-words"));
        near(words.rect[0] - (icon.rect[0] + icon.rect[2]), pill_gap, "glyph to words");
        near(pill.rect[0] + pill.rect[2] - (words.rect[0] + words.rect[2]), pill_px + edge_w, "the pill's right padding");
        foot_words_alike(&rt, &words, colour(&css(".lc-docpreview__open", "color")), smoothing);
        let note = said(&rt, "The rest is in the file.").unwrap();
        near(note.rect[0] - (pill.rect[0] + pill.rect[2]), gap, "pill to note");
        let switch = keyed(&rt, &format!("{KEY}/switch"));
        near(foot.rect[0] + foot.rect[2] - (switch.rect[0] + switch.rect[2]), pr, "the switch at the right, inside the padding");
        assert!(switch.rect[0] > note.rect[0] + note.rect[2] + gap + 1.0, "pushed right, not after the note");
        same(switch.fill, Color::TRANSPARENT, "the switch is bare");
        foot_words_alike(&rt, &switch, colour(&css(".lc-docpreview__switch", "color")), smoothing);
    }
}

// `.lc-docpreview__open:hover` (shell.css:2449-2452): the hover edge on the hover wash.
// `.lc-docpreview__switch:hover` (:2474-2478): secondary, underlined.
#[test]
fn under_the_pointer_the_pill_takes_the_hover_edge_and_the_switch_turns_secondary() {
    let mut rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    let switch = keyed(&rt, &format!("{KEY}/switch"));
    rt.pointer_move(switch.rect[0] + switch.rect[2] / 2.0, switch.rect[1] + switch.rect[3] / 2.0);
    for _ in 0..3 {
        rt.frame(0.1);
    }
    let switch = keyed(&rt, &format!("{KEY}/switch"));
    same(switch.text_color.unwrap(), colour(&css(".lc-docpreview__switch:hover", "color")), "the switch under the pointer");
    assert_eq!(css(".lc-docpreview__switch:hover", "text-decoration"), "underline");
    let pill = keyed(&rt, &format!("{KEY}/open"));
    rt.pointer_move(pill.rect[0] + pill.rect[2] / 2.0, pill.rect[1] + pill.rect[3] / 2.0);
    for _ in 0..20 {
        rt.frame(0.1);
    }
    let pill = keyed(&rt, &format!("{KEY}/open"));
    let switch = keyed(&rt, &format!("{KEY}/switch"));
    same(switch.text_color.unwrap(), colour(&css(".lc-docpreview__switch", "color")), "the switch at rest again");
    assert!(pill.hover > 0.99, "the pill is hovered: {}", pill.hover);
    same(pill.border, colour(&css(".lc-docpreview__open:hover", "border-color")), "the pill's hover edge");
}

// DocPreview.tsx:122-124, 146-148: "Show the change" sets the change (`setAsChange(true)`) and "Show it as a document"
// sets the page back (`setAsChange(false)`). A press is a setting, not a flip: pressed again after the state has
// changed, before the next frame draws the other button, it lands where the first did.
#[test]
fn show_the_change_and_show_it_as_a_document_set_the_view_even_pressed_twice_before_the_next_frame() {
    let mut rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    let switch = said(&rt, "Show the change").expect("Show the change");
    click(&mut rt, &switch);
    click(&mut rt, &switch);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.activity_open.get(&format!("{KEY}/as-change")), Some(&true), "a second press before the next frame keeps the change");
    settle(&mut rt);
    assert!(said(&rt, "@@ -0,0 +1,5 @@").is_some(), "the diff is drawn");
    let back = said(&rt, "Show it as a document").expect("Show it as a document");
    click(&mut rt, &back);
    click(&mut rt, &back);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.activity_open.get(&format!("{KEY}/as-change")), Some(&false), "and back, however often it is pressed");
    settle(&mut rt);
    assert!(keyed_opt(&rt, &format!("{KEY}/doc-page")).is_some(), "the page again");
}

// DocPreview.tsx:136-141: Open <name> opens the whole file in the viewer beside the conversation (`onOpen`).
#[test]
fn open_opens_the_whole_file_in_the_viewer() {
    let mut rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    assert!(rt.state.file_view.is_none());
    let open = keyed(&rt, &format!("{KEY}/open"));
    assert_eq!(open.label.as_deref(), Some("Open brand-guide.md"));
    click(&mut rt, &open);
    rt.frame(1.0 / 60.0);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    let (target, _) = rt.state.file_view.as_ref().expect("the viewer opens");
    assert_eq!(target.path, "brand-guide.md", "the file the change wrote");
}

// DocPreview.tsx:125-149: a new CSV is a compact SheetView inset by `.lc-docpreview__table` (shell.css:21409-21411,
// padded 8/12/4), with the same foot as a document: Open, and Show the change, which shows its diff.
#[test]
fn a_new_csv_is_inset_8_12_4_in_the_band_with_open_and_show_the_change_in_its_foot() {
    let [top, _, bottom, left] = sides(&css(".lc-docpreview__table", "padding"));
    let mut rt = fold(written("C:/work/budget.csv", BUDGET), true, rune::FontSmoothing::default());
    let band = keyed(&rt, &format!("{KEY}/docpreview"));
    assert_eq!(band.role, "region");
    assert_eq!(band.label.as_deref(), Some("budget.csv, as written"));
    let table = keyed(&rt, "activity-sheet-preview");
    let inset = rt.elements()[table.parent.unwrap()].clone();
    near(inset.rect[1], band.rect[1] + 1.0, "the inset starts under the line");
    near(table.rect[0] - inset.rect[0], left, "the table's left inset");
    near(table.rect[1] - inset.rect[1], top, "the table's top inset");
    let foot = keyed(&rt, &format!("{KEY}/foot"));
    near(foot.rect[1] - (table.rect[1] + table.rect[3]), bottom, "the table's bottom inset");
    assert_eq!(keyed(&rt, &format!("{KEY}/open")).label.as_deref(), Some("Open budget.csv"));
    let switch = said(&rt, "Show the change").expect("the table's own switch");
    click(&mut rt, &switch);
    settle(&mut rt);
    assert!(rt.find("activity-sheet-preview").is_none(), "its change instead");
    assert!(said(&rt, "Show it as a document").is_some());
}

// SheetView.tsx `compact`: past its eight rows, what it did not draw is "in the file" (not "not shown here").
#[test]
fn a_long_csv_says_the_rows_it_did_not_draw_are_in_the_file() {
    let mut patch = "--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,11 @@\n+Category,Budgeted".to_owned();
    for k in 0..10 {
        patch.push_str(&format!("\n+Item {k},{k}"));
    }
    let rt = fold(written("C:/work/budget.csv", &patch), true, rune::FontSmoothing::default());
    let note = keyed(&rt, "activity-sheet-preview/note");
    assert_eq!(note.text.as_deref(), Some("3 more rows in the file."));
    same(note.text_color.unwrap(), colour(&css(".lc-sheet__note", "color")), "the note's ink");
    near(size_of(&rt, &note), length(&css(".lc-sheet__note", "font-size")), "the note's size");
}

// DocPreview.tsx:114-116, 122-128: a new web page's change comes back with "Show it as a document", the same switch as
// a document's, and its foot offers Open but no note.
#[test]
fn a_new_pages_change_comes_back_with_show_it_as_a_document() {
    let page = "--- /dev/null\n+++ b/index.html\n@@ -0,0 +1,1 @@\n+<h1>Hello</h1>";
    let mut rt = fold(written("C:/work/index.html", page), true, rune::FontSmoothing::default());
    assert!(keyed_opt(&rt, &format!("{KEY}/page")).is_some(), "the page");
    assert_eq!(keyed(&rt, &format!("{KEY}/open")).label.as_deref(), Some("Open index.html"));
    assert!(keyed_opt(&rt, &format!("{KEY}/note")).is_none());
    // `.lc-docpreview__framewait` (shell.css:21260-21265): where the page would run, padded 12, 13 muted.
    let wait = keyed(&rt, &format!("{KEY}/framewait"));
    let holder = keyed(&rt, &format!("{KEY}/page"));
    near(wait.rect[0] - holder.rect[0], length(&css(".lc-docpreview__framewait", "padding")), "the wait's padding");
    same(wait.text_color.unwrap(), colour(&css(".lc-docpreview__framewait", "color")), "the wait's ink");
    near(size_of(&rt, &wait), length(&css(".lc-docpreview__framewait", "font-size")), "the wait's size");
    let switch = said(&rt, "Show the change").expect("Show the change");
    click(&mut rt, &switch);
    settle(&mut rt);
    assert!(said(&rt, "Show it as a document").is_some(), "Electron's words for the way back");
    assert!(said(&rt, "Show it as a page").is_none());
}


// case: SheetView.tsx:35–63,80–89; shell.css:21278–21354. The compact preview has
// a ruled scroll frame and intrinsic column widths, with the hidden count below the grid.
#[test]
fn the_compact_csv_has_a_ruled_intrinsic_grid_and_its_note_is_outside_the_scroll_frame() {
    let mut patch = "--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,11 @@\n+Category,Budgeted".to_owned();
    for k in 0..10 {
        patch.push_str(&format!("\n+Rent for the bakery and the corner shop {k},{k}"));
    }
    for smoothing in SMOOTHINGS {
        let rt = fold(written("C:/work/budget.csv", &patch), true, smoothing);
        let frame = keyed(&rt, "activity-sheet-preview/scroll");
        let corner = keyed(&rt, "activity-sheet-preview/corner");
        let note = keyed(&rt, "activity-sheet-preview/note");
        let first = keyed(&rt, "sheet-text/0");
        let second = keyed(&rt, "sheet-text/1");
        let (edge, ink) = line(&css(".lc-sheet__scroll", "border"));
        near(frame.border_width, edge, "the compact scroll frame's border");
        same(frame.border, ink, "the scroll frame's ink");
        near(frame.radius, length(&css(".lc-sheet__scroll", "border-radius")), "the scroll frame's corners");
        near(corner.rect[2], length(&css(".lc-sheet__corner", "min-width")), "the corner column");
        assert!(first.rect[2] > second.rect[2] + 50.0, "the longer words widen only their own column");
        assert!(first.rect[2] <= length(&css(".lc-sheet__cell", "max-width")) + 0.6, "the long cell stays capped");
        near(first.border_width, edge, "the cell is ruled");
        near(note.rect[1] - frame.rect[1] - frame.rect[3], length(&css(".lc-sheet", "gap")), "the note below the frame");
        assert_eq!(note.text.as_deref(), Some("3 more rows in the file."));
    }
}

// case: DocPreview.tsx:129–132. AgentText paints a document, not a turn's copy affordance.
#[test]
fn markdown_document_preview_does_not_put_a_reply_copy_inside_its_page() {
    let rt = fold(written("C:/work/brand-guide.md", GUIDE), true, rune::FontSmoothing::default());
    let words = keyed(&rt, &format!("{KEY}/written"));
    let tree = rt.elements();
    assert!(tree.iter().any(|e| e.path.starts_with(&format!("{}/", words.path))
        && e.text.as_deref() == Some("Small Bakery Brand Guide")), "the markdown page is present");
    assert!(!tree.iter().any(|e| e.path.starts_with(&format!("{}/", words.path))
        && e.key.as_deref().is_some_and(|key| key.starts_with("reply-copy/"))), "the document is not a reply to copy");
}

// case: SheetView.tsx:54 — a cell longer than 24 characters (JavaScript's UTF-16 length) carries its whole text as its
// title, for the part `.lc-sheet__cell`'s ellipsis cuts; one of 24 or fewer has none.
#[test]
fn a_sheet_cell_past_24_characters_carries_its_whole_text_as_its_hover() {
    let long = "Rent for the corner shop!"; // 25
    let short = "Rent for the corner shop"; // 24
    assert_eq!((long.encode_utf16().count(), short.encode_utf16().count()), (25, 24));
    let patch = format!("--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,2 @@\n+{long},{short}\n+a,b");
    let rt = fold(written("C:/work/budget.csv", &patch), true, rune::FontSmoothing::default());
    let first = keyed(&rt, "sheet-text/0");
    assert_eq!(first.text.as_deref(), Some(long));
    assert_eq!(first.help.as_deref(), Some(long), "the long cell's hover");
    let second = keyed(&rt, "sheet-text/1");
    assert_eq!(second.text.as_deref(), Some(short));
    assert_eq!(second.help, None, "a cell of 24 has no hover");
}

//! Made-up text in the plain parts of rune: selecting it (from code, by dragging, by double
//! click), wrapping it, scrolling it, pressing links in it and editing it, with the kinds of text
//! that broke the markdown reader built on rune (bare links before images, long runs of the same
//! mark, very deep quotes, words that are nothing but would-be links, wide tables) and text that
//! is hard for any layout (joined emoji, many combining marks, right-to-left runs, line and
//! paragraph separators, control characters, words with no place to break).
//!
//! What every case must keep: no panic; a selection is always a whole piece of the text, cut at
//! character boundaries, and says the bytes it covers; glyphs stay inside the width they wrap to
//! (a word with no place to break included); a scroll never goes past either end; a link is
//! pressed where it is drawn; and an edit keeps the caret on a character boundary and undoes back
//! to the text it started from.
mod support;

use std::cell::RefCell;
use std::ops::Range;

use rune::{Cx, El, Env, Key, KeyEvent, Link, Mods, Runtime, ScrollSpec, Span, TextEdit, TextStyle, col, rich, text_input};
use support::{find, glyphs, tick, wait};

/// A small fixed random sequence, so a failure names its case and repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize { if n == 0 { 0 } else { (self.next() % n as u64) as usize } }
    fn unit(&mut self) -> f32 { (self.next() % 10_000) as f32 / 10_000.0 }
}

/// The made-up texts, each with a name for failures.
fn texts() -> Vec<(&'static str, String)> {
    let mut t: Vec<(&'static str, String)> = vec![
        ("empty", String::new()),
        ("one space", " ".into()),
        ("only line ends", "\n\n\n".into()),
        ("bare link before an image", "see https://a.b ![](x) and ![](y)https://c.d".into()),
        ("link then closing marks", format!("https://x.y/{}", ")".repeat(600))),
        ("deep quotes", format!("{}deep", "> ".repeat(120))),
        ("deep list", format!("{}item", "- ".repeat(120))),
        ("open stars", "*".repeat(900)),
        ("would-be links in one word", "a.b/".repeat(300)),
        ("hash and wide letters", "#中#中#中 ".repeat(40)),
        ("brackets before a colon", "[a]: b ]: [c]: ".repeat(30)),
        ("wide table row", format!("|{}", "a|".repeat(200))),
        ("backticks", "`a` b ".repeat(120)),
        ("joined emoji", "👩\u{200d}👩\u{200d}👧\u{200d}👦 🇺🇸🇯🇵 👍🏽 ❤\u{fe0f} ".repeat(12)),
        ("combining marks", format!("e{} next", "\u{301}\u{302}\u{303}".repeat(40))),
        ("right to left", "مرحبا بالعالم 123 hello שלום עולם (x) ".repeat(6)),
        ("crlf and tabs", "a\r\nb\r\n\tc\t\td\r\n\r\n".repeat(8)),
        ("separators", "one\u{2028}two\u{2029}three\u{85}four\u{b}five\u{c}six".into()),
        ("control characters", "a\u{0}b\u{1}c\u{7}d\u{1b}[31me\u{7f}f".into()),
        ("zero widths", "a\u{200b}b\u{200c}c\u{200d}d\u{feff}e\u{ad}f\u{2060}g".repeat(20)),
        ("no place to break", "x".repeat(1500)),
        ("thai", "สวัสดีครับยินดีต้อนรับสู่โลกของเรา".repeat(10)),
        ("chinese", "这是一个很长的句子没有空格".repeat(30)),
        ("mixed lines", "short\nx\n\n a much longer line of words that goes on and on and on \n end".into()),
    ];
    // Lines of every length from one to many, and spaces at both ends.
    t.push(("ragged", (1..40).map(|n| "w".repeat(n)).collect::<Vec<_>>().join(" ")));
    t.push(("spaces round", format!("   {}   ", "word ".repeat(30))));
    t
}

const WIDTHS: [f32; 5] = [1.0, 9.0, 41.0, 133.0, 380.0];

struct S {
    text: String,
    width: f32,
    links: Vec<Range<usize>>,
    opened: Vec<String>,
    field: TextEdit,
    with_field: bool,
    /// Break inside a word too long for a line (`overflow-wrap: anywhere`), as a field and a
    /// reply's paragraphs do.
    anywhere: bool,
    /// Styled spans: each picks bold, mono, a size, a colour, a background or an underline by
    /// its number.
    spans: Vec<Range<usize>>,
}

thread_local! {
    /// The selection's line boxes as the view last read them.
    static BOXES: RefCell<Vec<[f32; 4]>> = const { RefCell::new(Vec::new()) };
}

fn style() -> TextStyle { TextStyle::new(14.0, 400.0).lh(20.0) }

fn view(s: &S, cx: &mut Cx<S>) -> El {
    BOXES.with_borrow_mut(|b| *b = cx.selection_rects());
    let spans = s.spans.iter().enumerate().map(|(i, r)| {
        let sp = Span::new(r.start, r.end);
        match i % 6 {
            0 => sp.bold(),
            1 => Span { mono: true, ..sp },
            2 => Span { size: Some(30.0), ..sp },
            3 => Span { color: Some(rune::Color::WHITE), italic: true, ..sp },
            4 => Span { bg: Some(rune::Color::WHITE.alpha(0.2)), bg_pad: 2.0, ..sp },
            _ => Span { underline: Some(rune::Color::WHITE), tracking: Some(3.0), ..sp },
        }
    }).collect::<Vec<_>>();
    let mut t = rich(s.text.clone(), spans).key("t").font(style()).w(s.width).selectable(true)
        .on_link(|s: &mut S, id, _| s.opened.push(id.to_owned()));
    if s.anywhere {
        t = t.wrap_anywhere();
    }
    for (i, r) in s.links.iter().enumerate() {
        t = t.link(Link::new(r.clone(), format!("link{i}")));
    }
    let mut root = col().w_full().h_full().padding(10.0)
        .child(col().key("pane").w(420.0).h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(t));
    if s.with_field {
        root = root.child(text_input(&s.field, style()).key("field").w(s.width).on_edit(|s: &mut S| &mut s.field));
    }
    root
}

fn runtime(text: &str, width: f32) -> Runtime<S> {
    let s = S { text: text.to_owned(), width, links: Vec::new(), opened: Vec::new(), field: TextEdit::new(""), with_field: false, anywhere: false, spans: Vec::new() };
    let mut rt = Runtime::new(s, view, (500.0, 400.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

/// The nearest character boundary at or below `i`.
fn floor(t: &str, mut i: usize) -> usize {
    i = i.min(t.len());
    while !t.is_char_boundary(i) { i -= 1; }
    i
}

/// Whatever is selected is one whole piece of `t` that says the bytes it covers.
fn check_selection(rt: &Runtime<S>, t: &str, what: &str) {
    let Some(sel) = rt.selection() else { return };
    for piece in sel.texts() {
        let r = piece.range();
        assert!(r.start <= r.end && r.end <= t.len(), "{what}: range {r:?} of {} bytes", t.len());
        assert!(t.is_char_boundary(r.start) && t.is_char_boundary(r.end), "{what}: {r:?} cuts a character");
        assert_eq!(piece.text(), &t[r.clone()], "{what}: the text of {r:?}");
        assert_eq!(piece.len(), t.len(), "{what}: the whole text's length");
    }
    if let Some(s) = rt.selected_text() {
        assert!(t.contains(s.as_str()), "{what}: selected {s:?} is not in the text");
    }
    BOXES.with_borrow(|b| for r in b {
        assert!(r.iter().all(|v| v.is_finite()) && r[2] >= 0.0 && r[3] >= 0.0, "{what}: selection box {r:?}");
    });
}

#[test]
fn every_made_up_text_selects_whole_and_in_parts_from_code() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for (name, t) in texts() {
        for width in [9.0, 133.0] {
            let mut rt = runtime(&t, width);
            let what = format!("{name} at {width}");
            rt.update(|_, tx| tx.select_all_text("t"));
            tick(&mut rt);
            if !t.is_empty() {
                let sel = rt.selection().unwrap_or_else(|| panic!("{what}: select all selects"));
                assert_eq!(sel.texts().len(), 1, "{what}");
                assert_eq!(sel.texts()[0].range(), 0..t.len(), "{what}: all of it");
                assert!(sel.texts()[0].is_whole(), "{what}");
            }
            check_selection(&rt, &t, &what);
            for _ in 0..12 {
                let (a, b) = (rng.below(t.len() + 3), rng.below(t.len() + 3));
                rt.update(|_, tx| tx.select_text("t", a.min(b)..a.max(b)));
                tick(&mut rt);
                check_selection(&rt, &t, &format!("{what}, bytes {a}..{b}"));
                if let Some(sel) = rt.selection() {
                    let r = sel.texts()[0].range();
                    assert_eq!(r, floor(&t, a.min(b))..floor(&t, a.max(b)).max(floor(&t, a.min(b))), "{what}: {a}..{b} clamped");
                }
            }
        }
    }
}

/// Points over the text: its glyphs, its corners and just outside it.
fn points(rt: &Runtime<S>, rng: &mut Rng, n: usize) -> Vec<(f32, f32)> {
    let e = find(rt, "t");
    let g = glyphs(rt, "t");
    let [x, y, w, h] = e.rect;
    let mut out = vec![(x - 3.0, y - 3.0), (x + w + 3.0, y + h + 3.0), (x + 0.5, y + 0.5), (x + w - 0.5, y + h - 0.5)];
    for _ in 0..n {
        if !g.is_empty() && rng.below(3) > 0 {
            out.push(g[rng.below(g.len())]);
        } else {
            out.push((x - 20.0 + (w + 40.0) * rng.unit(), y - 20.0 + (h.min(300.0) + 40.0) * rng.unit()));
        }
    }
    out
}

#[test]
fn dragging_and_double_clicking_over_made_up_text_selects_a_piece_of_it() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for (name, t) in texts() {
        for width in [9.0, 133.0] {
            let mut rt = runtime(&t, width);
            let pts = points(&rt, &mut rng, 10);
            for (i, w) in pts.windows(2).enumerate() {
                let what = format!("{name} at {width}, drag {i} {:?} to {:?}", w[0], w[1]);
                support::drag(&mut rt, w[0], w[1]);
                check_selection(&rt, &t, &what);
                wait(&mut rt);
                support::click(&mut rt, w[1]);
                support::click(&mut rt, w[1]);
                check_selection(&rt, &t, &format!("{what}, double click"));
                support::click(&mut rt, w[1]);
                check_selection(&rt, &t, &format!("{what}, triple click"));
                wait(&mut rt);
                // The keyboard moves the selection's ends.
                for _ in 0..3 {
                    let key = [Key::Left, Key::Right, Key::Up, Key::Down, Key::Home, Key::End][rng.below(6)].clone();
                    let mods = Mods { shift: true, alt: rng.below(2) == 0, cmd: rng.below(4) == 0, ..Mods::default() };
                    press(&mut rt, key.clone(), mods);
                    check_selection(&rt, &t, &format!("{what}, then {key:?} {mods:?}"));
                }
            }
            // The text changes under a live selection: to half of itself, then to nothing.
            rt.update(|_, tx| tx.select_all_text("t"));
            tick(&mut rt);
            let half = t[..floor(&t, t.len() / 2)].to_owned();
            for next in [half, String::new(), t.clone()] {
                rt.state.text = next.clone();
                rt.invalidate();
                wait(&mut rt);
                check_selection(&rt, &next, &format!("{name} at {width}, changed to {} bytes", next.len()));
            }
        }
    }
}

#[test]
fn made_up_text_wraps_inside_its_width() {
    for (name, t) in texts() {
        for width in WIDTHS {
            let mut rt = runtime(&t, width);
            rt.state.anywhere = true;
            rt.invalidate();
            wait(&mut rt);
            let e = find(&rt, "t");
            let what = format!("{name} at {width}");
            assert!(e.rect.iter().all(|v| v.is_finite()), "{what}: {:?}", e.rect);
            assert!((e.rect[2] - width).abs() < 0.5, "{what}: the text is as wide as it was given, {:?}", e.rect);
            // A glyph's centre sits inside the width; one glyph wider than the whole width may
            // overhang by up to its own width, on the right or (right to left) on the left: a
            // letter and its marks drawn as boxes where a font lacks them are one such glyph.
            let slack = if width < 30.0 { 24.0 } else { 0.5 };
            for (x, y) in glyphs_any(&rt) {
                assert!(x >= e.rect[0] - slack && x <= e.rect[0] + width + slack, "{what}: a glyph at {x} outside {:?}", e.rect);
                // And the text is as tall as its lines: no line is drawn below its own box.
                // (Marks stacked on a letter may reach a little above its line.)
                assert!(y >= e.rect[1] - 10.0 && y <= e.rect[1] + e.rect[3], "{what}: a glyph at {x}, {y} below {:?}", e.rect);
            }
        }
    }
}

/// Centres (points) of every glyph drawn, wherever it is.
fn glyphs_any(rt: &Runtime<S>) -> Vec<(f32, f32)> {
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .map(|i| ((i.rect[0] + i.rect[2] / 2.0) / 2.0, (i.rect[1] + i.rect[3] / 2.0) / 2.0)).collect()
}

#[test]
fn scrolling_made_up_text_stays_between_its_ends() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for (name, t) in texts() {
        for width in [9.0, 133.0] {
            let mut rt = runtime(&t, width);
            let pane = find(&rt, "pane");
            let content = find(&rt, "t").rect[3];
            let most = (content - pane.rect[3]).max(0.0);
            for i in 0..16 {
                let dy = match rng.below(4) { 0 => 1e9, 1 => -1e9, 2 => f32::MAX, _ => (rng.unit() - 0.5) * 4000.0 };
                rt.wheel(pane.rect[0] + 50.0, pane.rect[1] + 50.0, dy);
                wait(&mut rt);
                let e = find(&rt, "t");
                let what = format!("{name} at {width}, wheel {i} by {dy}");
                assert!(e.rect.iter().all(|v| v.is_finite()), "{what}: {:?}", e.rect);
                let off = pane.rect[1] - e.rect[1];
                assert!(off >= -0.5 && off <= most + 0.5, "{what}: scrolled {off} of 0..{most}");
            }
        }
    }
}

#[test]
fn links_in_made_up_text_are_pressed_where_they_are_drawn() {
    let mut rng = Rng(0xdead_beef_cafe_f00d);
    let mut presses = 0;
    for (name, t) in texts() {
        if t.is_empty() { continue; }
        for width in [41.0, 380.0] {
            let mut rt = runtime(&t, width);
            let mut links = Vec::new();
            // Two short links near the top, two of any length anywhere.
            for k in 0..4 {
                let a = floor(&t, rng.below(if k < 2 { t.len().min(120) } else { t.len() }));
                let b = floor(&t, if k < 2 { a + 2 + rng.below(7) } else { rng.below(t.len() + 1) });
                links.push(a.min(b)..a.max(b));
            }
            // Links that overlap or are empty must not break anything either.
            links.push(0..t.len());
            rt.state.links = links.clone();
            // The same ranges styled: all of it bold, the long links mono, large, underlined and
            // tracked, the short ones coloured and on a background.
            rt.state.spans = [4, 3, 2, 0, 1, 3].map(|i| links[i].clone()).to_vec();
            rt.state.anywhere = true;
            rt.invalidate();
            wait(&mut rt);
            let whole = find(&rt, "t");
            for (i, _) in links.iter().enumerate() {
                let what = format!("{name} at {width}, link {i} {:?}", links[i]);
                let Some(l) = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("link{i}"))) else { continue };
                assert!(l.rect.iter().all(|v| v.is_finite()), "{what}: {:?}", l.rect);
                // A link reaches no further than the text and its ink: a letter wider than the
                // whole line (a joined emoji drawn as its parts where a font lacks it) may
                // overhang, and a space at the end of a wrapped line hangs past the width, as in
                // a browser (up to 9 points for the large span's space).
                let [left, right] = ink(&rt, whole.rect);
                let hang = 0.5 + 9.0 * words_spaces(&t[links[i].clone()]) as f32;
                assert!(l.rect[1] >= whole.rect[1] - 0.5 && l.rect[1] + l.rect[3] <= whole.rect[1] + whole.rect[3] + 0.5,
                    "{what}: {:?} inside {:?}", l.rect, whole.rect);
                if l.visible[3] >= l.rect[3] - 0.5 {
                    assert!(l.rect[0] >= left - 0.5 && l.rect[0] + l.rect[2] <= right + hang,
                        "{what}: {:?} inside {:?}, ink {left}..{right}", l.rect, whole.rect);
                }
                // A link in sight on one line, of letters, digits and marks written left to
                // right, is pressed at its middle.
                let words = &t[links[i].clone()];
                let plain = words.chars().all(|c| (c.is_alphanumeric() || c.is_ascii_punctuation()) && !('\u{590}'..'\u{900}').contains(&c));
                if l.rect[3] <= 21.0 && words.len() >= 2 && plain && l.visible[3] >= l.rect[3] - 0.5 {
                    let before = rt.state.opened.len();
                    support::click(&mut rt, support::centre(&l));
                    wait(&mut rt);
                    let opened = rt.state.opened[before..].to_vec();
                    let overlapping: Vec<String> = links.iter().enumerate()
                        .filter(|(_, r)| r.start < links[i].end && links[i].start < r.end).map(|(j, _)| format!("link{j}")).collect();
                    assert!(opened.len() == 1 && overlapping.contains(&opened[0]), "{what}: pressed {:?}, opened {opened:?}", l.rect);
                    presses += 1;
                }
            }
        }
    }
    assert!(presses >= 10, "only {presses} links were pressed");
}

/// The left and right ends of the text's box and of every glyph drawn, whichever reach further.
fn ink(rt: &Runtime<S>, rect: [f32; 4]) -> [f32; 2] {
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .fold([rect[0], rect[0] + rect[2]], |[l, r], i| [l.min(i.rect[0] / 2.0), r.max((i.rect[0] + i.rect[2]) / 2.0)])
}

/// The longest run of spaces in `t`: spaces at the end of a wrapped line hang past the width,
/// as in a browser, and a link over them reaches as far.
fn words_spaces(t: &str) -> usize {
    t.split(|c: char| c != ' ').map(str::len).max().unwrap_or(0)
}

fn press(rt: &mut Runtime<S>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    tick(rt);
}

#[test]
fn editing_made_up_text_keeps_the_caret_on_characters_and_undoes_back() {
    let mut rng = Rng(0x0bad_5eed_1234_4321);
    for ((name, t), width) in texts().into_iter().zip([9.0, 200.0].into_iter().cycle()) {
        let mut rt = runtime("", width);
        let mut field = TextEdit::new(t.clone());
        field.focused = true;
        rt.state.field = field;
        rt.state.with_field = true;
        rt.invalidate();
        tick(&mut rt);
        let mut log = Vec::new();
        for _ in 0..60 {
            let shift = rng.below(2) == 0;
            let alt = rng.below(4) == 0;
            let cmd = rng.below(6) == 0;
            let key = match rng.below(12) {
                0 => Key::Left, 1 => Key::Right, 2 => Key::Up, 3 => Key::Down, 4 => Key::Home, 5 => Key::End,
                6 => Key::Backspace, 7 => Key::Delete, 8 => Key::Enter,
                9 => Key::Text(["x", "é", "👍🏽", "\u{301}", "ש", " "][rng.below(6)].into()),
                _ => if shift { Key::Left } else { Key::Right },
            };
            let mods = Mods { shift, alt, cmd: cmd && !matches!(key, Key::Text(_) | Key::Backspace | Key::Delete | Key::Enter), ..Mods::default() };
            log.push(format!("{key:?}{}{}{}", if mods.shift { "+shift" } else { "" }, if mods.alt { "+alt" } else { "" }, if mods.cmd { "+cmd" } else { "" }));
            press(&mut rt, key, mods);
            let f = &rt.state.field;
            let (a, b) = f.range();
            let what = format!("{name}: after {}", log.join(" "));
            assert!(a <= b && b <= f.text.len(), "{what}: range {a}..{b} of {}", f.text.len());
            assert!(f.text.is_char_boundary(a) && f.text.is_char_boundary(b), "{what}: {a}..{b} cuts a character");
            let caret = find(&rt, "field").caret;
            assert!(caret.is_none_or(|c| c.iter().all(|v| v.is_finite())), "{what}: caret {caret:?}");
        }
        for _ in 0..200 {
            if rt.state.field.text == t { break; }
            press(&mut rt, Key::Command('z'), Mods { cmd: true, ..Mods::default() });
        }
        assert_eq!(rt.state.field.text, t, "{name}: undo brings the text back after {}", log.join(" "));
    }
}

#[test]
fn a_wheel_or_fling_that_is_not_a_number_leaves_the_scroll_where_it_was() {
    let t = "a line of words to scroll through ".repeat(60);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut rt = runtime(&t, 133.0);
        let pane = find(&rt, "pane");
        let (x, y) = (pane.rect[0] + 50.0, pane.rect[1] + 50.0);
        let top = |rt: &Runtime<S>| find(rt, "t").rect[1];
        rt.wheel(x, y, -300.0);
        wait(&mut rt);
        let start = top(&rt);
        assert!((start - (pane.rect[1] - 300.0)).abs() < 0.5, "a plain wheel scrolls: {start}");
        let tries: [(&str, fn(&mut Runtime<S>, f32, f32, f32)); 4] = [
            ("wheel", |rt, x, y, v| rt.wheel(x, y, v)),
            ("wheel_xy", |rt, x, y, v| rt.wheel_xy(x, y, v, v)),
            ("fling", |rt, x, y, v| rt.fling(x, y, v)),
            ("fling_xy", |rt, x, y, v| rt.fling_xy(x, y, v, v)),
        ];
        for (how, f) in tries {
            f(&mut rt, x, y, bad);
            for _ in 0..5 { wait(&mut rt); }
            let now = top(&rt);
            let most = find(&rt, "t").rect[3] - pane.rect[3];
            assert!(now.is_finite() && pane.rect[1] - now >= -0.5 && pane.rect[1] - now <= most + 0.5,
                "{how} by {bad}: the text's top is at {now}, scrolled 0..{most} from {}", pane.rect[1]);
            // The view still scrolls afterwards.
            let before = top(&rt);
            rt.wheel(x, y, if pane.rect[1] - before > 100.0 { 40.0 } else { -40.0 });
            wait(&mut rt);
            assert!((top(&rt) - before).abs() > 39.5, "{how} by {bad}: a wheel after it still scrolls, {before} then {}", top(&rt));
        }
    }
}

fn sideways(s: &S, _: &mut Cx<S>) -> El {
    col().w_full().h_full().padding(10.0)
        .child(rune::row().key("pane").w(200.0).h(100.0).scroll_x().child(rune::text(s.text.clone()).key("t").font(style()).w(2000.0)))
}

#[test]
fn a_sideways_wheel_by_a_value_that_is_not_a_number_leaves_the_scroll_where_it_was() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let s = S { text: "a long line ".repeat(40), width: 2000.0, links: Vec::new(), opened: Vec::new(), field: TextEdit::new(""),
            with_field: false, anywhere: false, spans: Vec::new() };
        let mut rt = Runtime::new(s, sideways, (500.0, 400.0), Env::new(true, 2.0));
        rt.frame(0.0);
        let pane = find(&rt, "pane");
        let (x, y) = (pane.rect[0] + 50.0, pane.rect[1] + 50.0);
        let left = |rt: &Runtime<S>| find(rt, "t").rect[0];
        // One gesture: a plain sideways delta picks the axis, then the bad one.
        rt.wheel_xy(x, y, -300.0, 0.0);
        rt.wheel_xy(x, y, bad, 0.0);
        wait(&mut rt);
        let now = left(&rt);
        assert!(now.is_finite() && pane.rect[0] - now >= -0.5 && pane.rect[0] - now <= 1800.5,
            "by {bad}: the text's left is at {now}, scrolled 0..1800 from {}", pane.rect[0]);
        let before = left(&rt);
        rt.wheel_xy(x, y, -40.0, 0.0);
        wait(&mut rt);
        assert!((left(&rt) - before).abs() > 39.5, "by {bad}: a wheel after it still scrolls, {before} then {}", left(&rt));
    }
}

/// The first delta of a trackpad gesture picks its axis. One that is not a number must not pick the wrong one.
#[test]
fn a_gesture_that_begins_with_a_value_that_is_not_a_number_still_scrolls_sideways() {
    use rune::{GesturePhase, WheelEvent};
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let s = S { text: "a long line ".repeat(40), width: 2000.0, links: Vec::new(), opened: Vec::new(), field: TextEdit::new(""),
            with_field: false, anywhere: false, spans: Vec::new() };
        let mut rt = Runtime::new(s, sideways, (500.0, 400.0), Env::new(true, 2.0));
        rt.frame(0.0);
        let pane = find(&rt, "pane");
        let (x, y) = (pane.rect[0] + 50.0, pane.rect[1] + 50.0);
        let before = find(&rt, "t").rect[0];
        rt.wheel_event(WheelEvent::new(bad, 0.0).at(x, y).phase(GesturePhase::Began));
        rt.wheel_event(WheelEvent::new(-40.0, 0.0).at(x, y));
        wait(&mut rt);
        let after = find(&rt, "t").rect[0];
        assert!((after - before).abs() > 39.5, "by {bad}: {before} then {after}");
    }
}

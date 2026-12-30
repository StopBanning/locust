#![cfg(feature = "markdown")]
//! The tail of a [`Markdown`] still streaming draws as what it's about to become: an open
//! emphasis never shows its markers, and a `| …` line never lays out as a paragraph before it's
//! a table.

use rune::motion_gate::{Run, check};
use rune::{Cx, El, Env, Runtime, col};
use rune_kit::{Kit, Markdown};

fn streaming(src: &String, _: &mut Cx<String>) -> El {
    col().w_full().child(Markdown::new(src.clone()).streaming(true).build(&Kit::neutral(true)))
}

fn texts(rt: &Runtime<String>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).filter(|t| !t.is_empty()).collect()
}

/// Streams `deltas` into a fresh runtime, calling `each` after every one lands.
fn stream(deltas: &[&str], mut each: impl FnMut(&str, &Runtime<String>)) {
    let mut rt = Runtime::new(String::new(), streaming, (480.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for d in deltas {
        rt.update(|s, _| s.push_str(d));
        rt.frame(1.0 / 60.0);
        let src = rt.state.clone();
        each(&src, &rt);
    }
}

#[test]
fn an_open_bold_never_shows_its_stars() {
    let deltas = ["…and *", "*", "Sett", "ings › Appear", "ance", "*", "*", "…"];
    let mut last = String::new();
    stream(&deltas, |src, rt| {
        let shown = texts(rt).join("\n");
        assert!(!shown.contains('*'), "{src:?} shows {shown:?}");
        assert!(shown.starts_with(&last), "{src:?}: {last:?} became {shown:?}");
        last = shown;
    });
    assert_eq!(last, "…and Settings › Appearance…");
}

#[test]
fn a_header_line_draws_nothing_until_it_is_a_table() {
    let deltas = ["| File", " |", " Change |\n", "|---|---|\n", "| a.rs | x |"];
    let mut width = None;
    stream(&deltas, |src, rt| {
        for e in rt.elements() {
            if e.text.as_deref() == Some("File") {
                assert!(e.path.contains("th"), "{src:?} draws `File` outside a table: {}", e.path);
            }
        }
        let table = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("b0")).map(|e| e.rect[2]);
        if let (Some(was), Some(now)) = (width, table) {
            assert_eq!(was, now, "{src:?} resized the table");
        }
        width = width.or(table);
    });
    assert!(width.is_some_and(|w| w < 300.0), "the table sizes to its cells, not the column: {width:?}");
}

/// Typed a character a frame, neither document swaps a word or jumps.
#[test]
fn a_stream_types_without_swaps_or_jumps() {
    for doc in ["Then open **Settings › Appearance** and pick *Dark*, or run `theme dark`.", "| File | Change |\n|---|---|\n| a.rs | x |\n"] {
        let mut r = Run::new(Runtime::new(String::new(), streaming, (480.0, 800.0), Env::new(true, 1.0)), 60.0);
        r.step();
        for ch in doc.chars() {
            r.act("type", |rt| rt.update(|s, _| s.push(ch)));
        }
        r.play(1.0);
        let found: Vec<String> = check(&r.rec).into_iter().filter(|f| f.kind == "text-swap" || f.kind.contains("jump")).map(|f| f.to_string()).collect();
        assert!(found.is_empty(), "{doc:?}:\n{}", found.join("\n"));
    }
}

#[test]
fn thousands_of_open_stars_stream_as_written() {
    // Every `*` opening a word in the paragraph still arriving was closed for the parse, so thousands of them nested as
    // many spans and each build took longer by the square of their number. Past 32 open, the tail draws as written.
    for n in [3_000, 20_000] {
        stream(&["*a ".repeat(n).as_str(), "*a"], |src, rt| {
            let stars: usize = texts(rt).iter().map(|t| t.matches('*').count()).sum();
            assert_eq!(stars, src.matches('*').count(), "the stars show as written");
        });
    }
    // A few open ones still draw as already styled.
    stream(&["*a **b ~~c"], |_, rt| assert_eq!(texts(rt), ["a b c"]));
}

/// Made-up replies: nested lists, tables in lists, footnotes, HTML, links with odd addresses, fences that never close,
/// very long lines, emoji and right-to-left text.
fn made_up_replies() -> Vec<String> {
    let long_word: String = "abcdefghij".repeat(120);
    let long_line: String = (0..150).map(|i| if i % 7 == 0 { format!("**w{i}** ") } else { format!("w{i} ") }).collect();
    vec![
        "Plan:\n\n1. First\n   - nested *one*\n     - deeper `code`\n       1) deepest\n          - [ ] task\n          - [x] done\n   - back\n2. Second\n\n   continued paragraph\nlazy line\n\n7. starts at seven\n8. eight\n\n- a\n+ b\n* c\n\n  - after a blank\n".to_owned(),
        "- item with a table:\n\n  | a | b |\n  |---|:-:|\n  | 1 | **2** |\n  | 3 |\n\n- next\n  > quoted | not a table\n  > | x |\n  > |---|\n  > | y |\n\n1. | c |\n   | - |\n   | d |\n".to_owned(),
        "A claim[^1] and another[^note].\n\n[^1]: The first footnote, with *style*.\n[^note]:\n    An indented footnote body.\n\nText after [^missing].\n".to_owned(),
        "Some <b>bold</b> and <i>slanted <u>words</i></u>.\n\n<details>\n<summary>More</summary>\n\nInside **markdown**.\n\n</details>\n\n<!-- a comment\nover lines -->\n\n<div class=\"x\"\nunclosed\n\n<br/> <img src=x onerror=y> &amp; &#x1F600; &nosuch;\n".to_owned(),
        "[spaces](<https://ex.com/a b>) [parens](https://ex.com/a_(b)_c) [script](javascript:alert(1)) <https://ex.com/?q=a&b=c>\n[idn](https://例え.jp/パス?x=1#frag) [empty]() [titled](https://ex.com \"a title\") www.ex.com/a) [[x]](y) [a\nb](https://ex.com/multi\nline) <mailto:a@b.c> https://ex.com/trailing.\n![alt *img*](https://ex.com/i.png \"t\") [ref][missing] `[not](a link)`\n".to_owned(),
        "Before\n\n```rust\nfn main() {\n    let s = \"unterminated;\n    /* open comment\n".to_owned(),
        "- list with fence\n  ```python\n  def f():\n      return '''multi\n  line\n".to_owned(),
        "````md\n```inner\nstill code\n```\n".to_owned(),
        "~~~ts\nconst a = `tpl ${b}\n".to_owned(),
        format!("{long_word}\n\n{long_line}\n\n| {long_word} | x |\n|---|---|\n| y | z |\n"),
        "Emoji 👩‍👩‍👧‍👦 family, flag 🇯🇵, thumbs 👍🏽, heart ❤️, **🔥hot**, _✨sparkle✨_, `🦀 code`.\n\n| 😀 | 🇺🇸🇬🇧 |\n|---|---|\n| 👨🏿‍💻 | ok |\n\n- [ ] 📦 ship\n- [x] ✅ done\n\n[🔗 link](https://ex.com/🦀)\n".to_owned(),
        "مرحبا **بالعالم** و *أهلاً* 123 بك.\n\nשלום `קוד` [רשימה](https://ex.com/שלום) עולם.\n\n- عنصر أول\n  - עברית מקוננת\n\n| عمود | טור |\n|---|---|\n| ١٢٣ | ד |\n\nשָׁלוֹם עִם נִקּוּד, हिन्दी संयोजन, and ‏mixed‎ marks.\n".to_owned(),
    ]
}

/// Every character boundary of `doc`, shortest first.
fn cuts(doc: &str) -> impl Iterator<Item = usize> + '_ {
    (1..=doc.len()).filter(|&i| doc.is_char_boundary(i))
}

/// Cut at every character boundary and fed in order, each made-up reply grows its cached parse from its last block to
/// exactly what parsing that text whole gives.
#[test]
fn made_up_replies_grow_their_parse_as_they_parse_whole() {
    for doc in made_up_replies() {
        for end in cuts(&doc) {
            let src = &doc[..end];
            assert_eq!(*rune_kit::markdown::parse_cached(src), rune_kit::markdown::parse(src), "{src:?}");
        }
    }
}

fn shown(state: &(String, bool), _: &mut Cx<(String, bool)>) -> El {
    col().w_full().child(Markdown::new(state.0.clone()).streaming(state.1).build(&Kit::neutral(true)))
}

/// What a runtime draws of each of `sources`, in that order.
fn drawn(sources: &[(String, bool)]) -> Vec<Vec<String>> {
    let mut rt = Runtime::new((String::new(), true), shown, (480.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    sources
        .iter()
        .map(|s| {
            rt.update(|state, _| *state = s.clone());
            rt.frame(1.0 / 60.0);
            rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).filter(|t| !t.is_empty()).collect()
        })
        .collect()
}

/// Streamed in a character a frame, each made-up reply draws at every step what the same text draws when it is
/// read fresh (on a thread of its own, longest first, so nothing there grows from an earlier string), and once it
/// is finished, exactly what the whole reply read at once draws.
#[test]
fn a_made_up_reply_streamed_ends_as_it_reads_whole() {
    for doc in made_up_replies() {
        // The long replies stream a few characters a frame.
        let step = if doc.len() > 900 { 7 } else { 1 };
        let mut ends: Vec<usize> = cuts(&doc).step_by(step).collect();
        if ends.last() != Some(&doc.len()) {
            ends.push(doc.len());
        }
        let mut streamed: Vec<(String, bool)> = ends.iter().map(|&e| (doc[..e].to_owned(), true)).collect();
        streamed.push((doc.clone(), false));
        let fresh: Vec<(String, bool)> = streamed.iter().rev().cloned().collect();
        let want = std::thread::spawn(move || {
            let mut d = drawn(&fresh);
            d.reverse();
            d
        })
        .join()
        .unwrap();
        let got = drawn(&streamed);
        for ((s, g), w) in streamed.iter().zip(&got).zip(&want) {
            assert_eq!(g, w, "{:?} (streaming {})", s.0, s.1);
        }
        let whole = std::thread::spawn({
            let doc = doc.clone();
            move || drawn(&[(doc, false)])
        })
        .join()
        .unwrap();
        assert_eq!(got.last(), whole.last(), "the finished reply draws as the whole reply read at once");
    }
}

/// A fence draws its finished lines in colour while it arrives: every byte of them keeps its colour once the whole
/// code is in, in the languages the built-in scanners know.
#[test]
fn code_coloured_line_by_line_keeps_its_colours_once_whole() {
    let long: String = "x".repeat(3000);
    let codes = [
        ("rust", format!("fn main() {{\n    let s = \"multi\nline 🦀 שלום\";\n    /* open\n    still comment */ let r = r#\"raw\n\"#;\n    let {long} = 1;\n}}\n")),
        ("python", "def f():\n    return '''multi\nline'''\n# مرحبا\nx = f\"{1 +\n2}\"\n".to_owned()),
        ("ts", "const a = `tpl ${b\n} more`;\n// 👩‍👩‍👧‍👦\nlet c = /re/g;\n".to_owned()),
        ("html", "<div class=\"a\nb\">\n<!-- comment\nends -->\n<script>let x = 1</script>\n".to_owned()),
        ("sql", "select 'a\nb' -- note\nfrom t /* x\ny */ where 1\n".to_owned()),
        ("sh", "cat <<EOF\n$HOME here\nEOF\necho \"a\nb\"\n".to_owned()),
        ("css", "a { color: red; /* c\n */ }\n@media (x) {\n}\n".to_owned()),
        ("yaml", "key: |\n  block\n  text\nother: [1,\n 2]\n".to_owned()),
        ("json", "{\"a\": \"b\\\nc\", \"d\": [1,\n2]}\n".to_owned()),
        ("go", "s := `raw\nstring`\n/* c\n*/ func f() {}\n".to_owned()),
        ("diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n".to_owned()),
    ];
    let paint = |lang: &str, code: &str| -> Vec<Option<rune_kit::syntax::Paint>> {
        let mut out = vec![None; code.len()];
        for (r, p) in rune_kit::syntax::builtin(Some(lang), code) {
            out[r].fill(Some(p));
        }
        out
    };
    for (lang, code) in &codes {
        let whole = paint(lang, code);
        for (at, _) in code.match_indices('\n') {
            let now = paint(lang, &code[..at]);
            assert_eq!(now, whole[..at], "{lang}: colours of {:?} change once the rest arrives", &code[..at]);
        }
    }
}

// A reference definition whose label holds an escaped bracket can change a link above it: a reply that grows into one
// parses as it reads whole.
#[test]
fn a_reference_label_with_an_escaped_bracket_parses_whole_as_the_reply_grows() {
    let whole = "Read [the guide][a\\]b] first.\n\nMore words here.\n\n[a\\]b]: https://example.test/guide\n";
    for cut in (1..=whole.len()).filter(|&c| whole.is_char_boundary(c)) {
        let src = &whole[..cut];
        assert_eq!(*rune_kit::markdown::parse_cached(src), rune_kit::markdown::parse(src), "{src:?}");
    }
}

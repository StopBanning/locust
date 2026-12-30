use super::canvas::{Canvas, Op, dist, smooth};
use super::*;

#[test]
fn clean_turns_markup_into_text() {
    assert_eq!(clean("a<br>b<br/>c<BR />d\\ne"), "a\nb\nc\nd\ne");
    assert_eq!(clean("#quot;hi#quot; &amp; &lt;3 &apos;ok&apos;"), "\"hi\" & <3 'ok'");
    assert_eq!(clean("`**md**`"), "**md**");
    assert_eq!(clean("# not an entity & also not"), "# not an entity & also not");
    assert_eq!(clean_quoted(" \"capuchin ≈ Cappuccino\" "), "capuchin ≈ Cappuccino");
}

#[test]
fn other_diagram_types_and_garbage_are_unsupported() {
    for src in ["", "zenuml\n  title Todo", "pie title Pets", "gantt\ntitle x", "erDiagram", "hello", "%% only a comment"] {
        assert!(!supported(src), "{src:?}");
    }
    let with_title = scene("---\ntitle: Hi\n---\ngraph TD\nA-->B", &DiagramStyle::neutral(true), None).unwrap();
    assert_eq!(with_title.title.as_deref(), Some("Hi"), "front matter title is preserved");
    assert!(supported("%%{\n  init: {'theme': 'dark'}\n}%%\nflowchart LR\nA-->B"), "multiline init directive is skipped");
    assert!(supported("stateDiagram-v2\n[*] --> Idle\nIdle --> [*]"));
    assert!(supported("classDiagram\nA <|-- B"));
    assert!(supported("flowchart TD\n  A[Runtime&lt;S&gt;] --> B[a; b]; B --> C"), "entities and bracketed `;` stay intact");
}

#[test]
fn node_style_keeps_contrast_in_dark_and_light_themes() {
    let pastel = parse_style_props("fill:#dcf5dc,stroke:#333");
    for dark in [true, false] {
        let style = DiagramStyle::neutral(dark);
        let (fill, _border, text) = pastel.resolve(&style);
        let diff = (fill.to_oklab()[0] - text.to_oklab()[0]).abs();
        assert!(diff > 0.45, "dark={dark} contrast {diff} between {fill:?} and {text:?}");
    }
    assert!(parse_color_spec("rgb(30, 60, 90)").is_some());
    assert!(parse_color_spec("lightgreen").is_some());
}

#[test]
fn dashes_cover_the_line_in_on_off_runs() {
    let mut c = Canvas::default();
    c.dashed(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], 1.0, Color::WHITE, 3.0, 1.0);
    let dashes: Vec<&Vec<[f32; 2]>> = c.ops.iter().map(|op| match op { Op::Stroke { points, .. } => points, Op::Fill(..) => unreachable!() }).collect();
    assert_eq!(dashes.len(), 5, "20 points of line in 4-point periods");
    assert_eq!(dashes[0].first(), Some(&[0.0, 0.0]));
    let corner = dashes[2];
    assert_eq!(corner.len(), 3, "a dash turns the corner: {corner:?}");
    assert!(dist(corner[0], [8.0, 0.0]) < 1e-4 && dist(corner[1], [10.0, 0.0]) < 1e-4 && dist(corner[2], [10.0, 1.0]) < 1e-4);
}

#[test]
fn smooth_passes_through_its_points() {
    let pts = [[0.0, 0.0], [20.0, 40.0], [0.0, 80.0]];
    let curve = smooth(&pts);
    assert_eq!(curve.first(), Some(&pts[0]));
    assert_eq!(curve.last(), Some(&pts[2]));
    assert!(curve.iter().any(|p| dist(*p, pts[1]) < 0.01));
}

fn hostile(src: &str, draws: bool) {
    let paint = DiagramStyle::neutral(true);
    let t = std::time::Instant::now();
    let scene = scene(src, &paint, None);
    let took = t.elapsed();
    assert_eq!(scene.is_some(), draws, "{}…", &src[..src.len().min(80)]);
    assert!(took.as_secs_f32() < 5.0, "{took:?} for {}…", &src[..src.len().min(80)]);
}

fn ids(prefix: &str, n: usize) -> String {
    (1..=n).map(|i| format!("{prefix}{i}")).collect::<Vec<_>>().join(" & ")
}

#[test]
fn deep_subgraphs_fall_back() {
    hostile(&format!("graph TD\n{}A\n{}", "subgraph s\n".repeat(5000), "end\n".repeat(5000)), false);
    hostile(&format!("graph TD\n{}A\n{}", "subgraph s\n".repeat(9), "end\n".repeat(9)), false);
    hostile(&format!("graph TD\n{}A\n{}", "subgraph s\n".repeat(8), "end\n".repeat(8)), true);
    hostile(&format!("graph TD\nA\n{}", "subgraph s\nend\n".repeat(5000)), false);
}

#[test]
fn a_huge_cross_product_falls_back_before_it_is_built() {
    hostile(&format!("graph TD\n{} --> {}", ids("A", 500), ids("B", 500)), false);
    hostile(&format!("graph TD\n{}", ids("A", 5000)), false);
    hostile(&format!("graph TD\n{} --> {}", ids("A", 10), ids("B", 10)), true);
}

#[test]
fn a_huge_dash_count_draws_at_the_longest_link() {
    let paint = DiagramStyle::neutral(true);
    hostile(&format!("graph TD\nA {}> B", "-".repeat(10_000)), true);
    hostile(&format!("graph TD\nA -{}-> B", ".".repeat(10_000)), true);
    let longest = scene(&format!("graph TD\nA {}> B", "-".repeat(10_000)), &paint, None).unwrap();
    let eight = scene(&format!("graph TD\nA {}> B", "-".repeat(9)), &paint, None).unwrap();
    assert_eq!(longest.size, eight.size);
}

#[test]
fn long_chords_over_a_chain_fall_back() {
    let chain: Vec<String> = (0..129).map(|i| format!("N{i} --> N{}", i + 1)).collect();
    let chords: Vec<String> = (0..140).map(|k| format!("N{} --> N{}", k % 10, 120 + k % 10)).collect();
    hostile(&format!("graph TD\n{}\n{}", chain.join("\n"), chords.join("\n")), false);
    let short: Vec<String> = (0..4).map(|k| format!("N{k} --> N{}", 30 + k)).collect();
    hostile(&format!("graph TD\n{}\n{}", chain[..40].join("\n"), short.join("\n")), true);
}

#[test]
fn the_biggest_allowed_charts_draw_in_bounded_time() {
    let mut lines = vec!["graph LR".to_owned()];
    for i in 0..130 {
        lines.push(format!("N{i} --> N{} & N{}", (i * 7 + 1) % 130, (i * 13 + 5) % 130));
    }
    let src = lines.join("\n");
    assert!(parse(&src).is_some());
    let paint = DiagramStyle::neutral(true);
    let t = std::time::Instant::now();
    let drawn = scene(&src, &paint, None).is_some();
    assert!(!drawn, "dense 260-edge random graph hits MAX_DUMMIES and falls back");
    assert!(t.elapsed().as_secs_f32() < 5.0, "{:?}", t.elapsed());
    let mut big = String::from("graph TD\nsubgraph left\n");
    for i in 0..59 {
        big.push_str(&format!("N{i} --> N{}\n", i + 1));
        if i == 30 {
            big.push_str("end\nsubgraph right\n");
        }
    }
    big.push_str("end\n");
    for k in 0..40 {
        big.push_str(&format!("N{} --> N{}\n", k % 20, k % 20 + 37));
    }
    let t = std::time::Instant::now();
    assert!(scene(&big, &paint, None).is_some());
    assert!(t.elapsed().as_secs_f32() < 5.0, "{:?}", t.elapsed());
    let mut nested = String::from("graph TD\n");
    for d in 0..8 {
        nested.push_str(&format!("subgraph s{d}\nA{d} --> B{d} --> C{d}\n"));
    }
    nested.push_str(&"end\n".repeat(8));
    nested.push_str("A0 --> C7\nC7 --> A0");
    hostile(&nested, true);
}

#[test]
fn repeated_create_is_skipped_without_recursing() {
    hostile(&format!("sequenceDiagram\n{}participant A\nA->>B: hi", "create ".repeat(100_000)), true);
    hostile("sequenceDiagram\ncreate loop x\nA->>B: hi\nend", true);
    hostile("sequenceDiagram\ncreate participant A\nA->>B: hi", true);
    hostile("sequenceDiagram\nA->>B: hi\ncreate actor C as Carol\nB->>C: hello", true);
}

#[test]
fn dashes_stop_on_huge_and_non_finite_lengths() {
    let ink = Color::BLACK;
    for end in [1e9, f32::INFINITY, f32::NAN] {
        let mut c = Canvas::default();
        c.dashed(&[[0.0, 0.0], [end, 0.0]], 1.0, ink, 4.0, 3.0);
        assert!(c.ops.len() <= 20_000);
    }
}

pub(crate) fn assert_prefixes_never_panic(src: &str, dark: bool) {
    let paint = DiagramStyle::neutral(dark);
    for (i, _) in src.char_indices() {
        let _ = scene(&src[..i], &paint, None);
    }
    assert!(scene(src, &paint, None).is_some());
}

/// Seven lanes with long names: wider than a 420-point column even at 60%.
const WIDE_SEQUENCE: &str = "sequenceDiagram\n  autonumber\n  participant B as Browser on a laptop\n  participant E as Edge cache in front\n  participant A as Auth service cluster\n  participant P as Payments API server\n  participant W as Billing worker pool\n  participant S as Search index shard\n  participant L as Long-running audit log\n  B->>E: a request arrives at the edge\n  E->>A: is this session token still valid?\n  A-->>E: yes, here is the account scope\n  E->>P: forward the call with its scope\n  P->>W: enqueue the invoice with the scope\n  W->>S: index the invoice\n  S-->>W: ok\n  W->>L: record the change\n  W-->>P: done\n  P-->>E: the response";

#[test]
fn min_scale_zero_fits_any_width() {
    let narrow = DiagramStyle { max_width: 420.0, ..DiagramStyle::neutral(true) };
    let room = super::canvas::room(&narrow);
    let floored = scene(WIDE_SEQUENCE, &narrow, None).expect("draws");
    assert!((floored.scale - 0.6).abs() < 1e-4 && floored.size[0] > room, "by default it stops at 60%: {} at {}", floored.size[0], floored.scale);
    let fits = scene(WIDE_SEQUENCE, &narrow.min_scale(0.0), None).expect("draws");
    assert!(fits.size[0] <= room + 2.01, "min_scale 0 fits the room {room}: {}", fits.size[0]);
    assert!(fits.scale < 0.6 && (fits.full[1] * fits.scale - fits.size[1]).abs() < 0.01, "it shrinks evenly: {}", fits.scale);
    let roomy = DiagramStyle { max_width: 4000.0, ..narrow }.min_scale(0.0);
    assert_eq!(scene(WIDE_SEQUENCE, &roomy, None).expect("draws").scale, 1.0, "never grows past full size");
}

#[test]
fn reason_names_the_original_line_after_front_matter_and_comments() {
    let src = "---\ntitle: Test\n---\n%% comment\ngraph TD\n  A -->> ??";
    assert_eq!(unreadable_reason(src).as_deref(), Some("Line 6: could not read ‘A --›› ??’"));
    assert!(unreadable_reason("graph TD\n  A -->> ??\n  A --> B").is_none());
    assert!(unreadable_reason("zenuml\n  title Todo").is_none());
}

#[test]
fn reason_excerpt_is_short_plain_and_keeps_the_source_outside_it() {
    let src = format!("flowchart TD\n  ?<-->{}\u{202e}extra marker", "🟦".repeat(40));
    let reason = unreadable_reason(&src).unwrap();
    assert!(reason.starts_with("Line 2: could not read ‘?‹--›"));
    assert!(reason.ends_with("…’"));
    assert!(reason.len() <= 160);
    assert!(!reason.contains(['<', '>', '\n', '\u{202e}']));
    assert!(!reason.contains("extra marker"));
}

#[test]
fn reason_explains_a_flowchart_limit_instead_of_blaming_a_statement() {
    let source = format!("graph TD\n{}", (0..=MAX_ITEMS).map(|i| format!("N{i}\n")).collect::<String>());
    assert_eq!(unreadable_reason(&source).as_deref(),
        Some("Line 402: the diagram is too big to draw here"));
}

#[test]
fn class_v2_uses_the_existing_class_renderer_and_not_another_layout() {
    let paint = DiagramStyle::neutral(false);
    let src = "classDiagram-v2\nA <|-- B";
    assert!(may_draw(src));
    assert!(matches!(parse(src).map(|p| p.diagram), Some(Diagram::Class(_))));
    assert!(render(src, &paint).is_some());
    // Electron's Mermaid has no ELK layout registered, so it lays `flowchart-elk` out with dagre,
    // as any flowchart; here too.
    assert!(may_draw("flowchart-elk LR\nA --> B"));
    assert!(matches!(parse("flowchart-elk LR\nA --> B").map(|p| p.diagram), Some(Diagram::Flowchart(_))));
    assert!(matches!(parse("swimlane-beta LR\nsubgraph Lane\nA --> B\nend").map(|p| p.diagram), Some(Diagram::Flowchart(_))));
}

#[test]
fn clean_looks_at_most_six_bytes_past_each_mark() {
    // A `#` or `&` with a wide letter after it lowercased the whole rest of the label to look for `<br>`, so a label
    // of 8,000 of them lowercased over a hundred million bytes. Each mark now looks at six bytes at most.
    let label = "#中&é<文".repeat(8000);
    LOWERED.with(|n| n.set(0));
    assert_eq!(clean(&label), label);
    let lowered = LOWERED.with(|n| n.get());
    assert!(lowered <= 6 * 3 * 8000, "{lowered} bytes lowercased");
    assert_eq!(clean("<BR>中 a<br/>é b<br />文"), "\n中 a\né b\n文");
}

#[test]
fn every_kind_refused_for_its_size_says_it_is_too_big() {
    // Each kind, `n` items long: the small one draws, the big one is refused for its size and says so,
    // naming a line of its source instead of "could not read the … diagram".
    let lines = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(|i| f(i) + "\n").collect::<String>();
    let kinds: Vec<(&str, Box<dyn Fn(usize) -> String>)> = vec![
        ("sequence", Box::new(move |n| format!("sequenceDiagram\n{}", lines(n, &|i| format!("A->>B: m{i}"))))),
        ("sequence frames", Box::new(move |n| format!("sequenceDiagram\nA->>B: hi\n{}", lines(n, &|_| "loop again".into())))),
        ("state", Box::new(move |n| format!("stateDiagram-v2\n{}", lines(n, &|i| format!("S{i} --> T{i}"))))),
        ("state nesting", Box::new(move |n| format!("stateDiagram-v2\nA --> B\n{}", lines(n, &|i| format!("state C{i} {{"))))),
        ("class", Box::new(move |n| format!("classDiagram\n{}", lines(n, &|i| format!("class C{i}"))))),
        ("er", Box::new(move |n| format!("erDiagram\n{}", lines(n, &|i| format!("E{i} ||--o{{ F{i} : has"))))),
        ("gantt", Box::new(move |n| format!("gantt\ndateFormat YYYY-MM-DD\n{}", lines(n, &|i| format!("t{i} : 2024-01-01, 1d"))))),
        ("pie", Box::new(move |n| format!("pie\n{}", lines(n, &|i| format!("\"s{i}\" : 1"))))),
        ("mindmap", Box::new(move |n| format!("mindmap\nroot\n{}", lines(n, &|i| format!("  c{i}"))))),
        ("mindmap depth", Box::new(move |n| format!("mindmap\nroot\n{}", lines(n, &|i| format!("{}c{i}", " ".repeat(i + 1)))))),
        ("timeline", Box::new(move |n| format!("timeline\n{}", lines(n, &|i| format!("{i} : e"))))),
        ("journey", Box::new(move |n| format!("journey\nsection S\n{}", lines(n, &|i| format!("t{i}: 5: Me"))))),
        ("git", Box::new(move |n| format!("gitGraph\n{}", lines(n, &|_| "commit".into())))),
        ("quadrant", Box::new(move |n| format!("quadrantChart\n{}", lines(n, &|i| format!("P{i}: [0.5, 0.5]"))))),
        ("xychart", Box::new(move |n| format!("xychart-beta\nbar [{}]\n", vec!["1"; n].join(", ")))),
        ("sankey", Box::new(move |n| format!("sankey-beta\n{}", lines(n, &|i| format!("a{i},b{i},1"))))),
        ("block", Box::new(move |n| format!("block-beta\n{}", lines(n, &|i| format!("b{i}"))))),
        ("block nesting", Box::new(move |n| format!("block-beta\nb\n{}", lines(n, &|i| format!("block:g{i}"))))),
        ("requirement", Box::new(move |n| format!("requirementDiagram\n{}", lines(n, &|i| format!("a{i} - satisfies -> b{i}"))))),
        ("c4", Box::new(move |n| format!("C4Context\n{}", lines(n, &|i| format!("Person(p{i}, \"P{i}\")"))))),
        ("c4 nesting", Box::new(move |n| format!("C4Context\nPerson(p, \"P\")\n{}", lines(n, &|i| format!("Boundary(b{i}, \"B\") {{"))))),
        ("radar", Box::new(move |n| format!("radar-beta\n{}", lines(n, &|i| format!("axis a{i}"))))),
        ("treemap", Box::new(move |n| format!("treemap-beta\n\"s\"\n{}", lines(n, &|i| format!("  \"l{i}\": 1"))))),
        ("architecture", Box::new(move |n| format!("architecture-beta\n{}", lines(n, &|i| format!("service s{i}(server)[S{i}]"))))),
        ("architecture nesting", Box::new(move |n| format!("architecture-beta\nservice s(server)\n{}", lines(n, &|i| if i == 0 { "group g0".to_string() } else { format!("group g{i} in g{}", i - 1) })))),
        ("treemap depth", Box::new(move |n| format!("treemap-beta\n{}", lines(n, &|i| format!("{}\"s{i}\"", " ".repeat(i)))))),
    ];
    for (kind, make) in &kinds {
        let (small, big) = if kind.ends_with("nesting") || kind.ends_with("depth") || kind.ends_with("frames") { (3, 12) } else { (20, 2 * MAX_ITEMS) };
        assert!(supported(&make(small)), "{kind}: {small} draw");
        let big = make(big);
        assert!(!supported(&big), "{kind}: too many to draw");
        let reason = unreadable_reason(&big).unwrap_or_default();
        let line: usize = reason.strip_prefix("Line ").and_then(|r| r.split(':').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
        assert!(reason.ends_with(": the diagram is too big to draw here") && (2..=big.lines().count()).contains(&line), "{kind}: {reason:?}");
    }
}

// Each limit holds at its own edge: the most a kind takes still draws, one more stays source. A limit one off either
// way draws what should stay source, or refuses what should draw.
#[test]
fn every_limit_holds_at_its_exact_edge() {
    let lines = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<Vec<_>>().join("\n");
    let edges: Vec<(&str, usize, Box<dyn Fn(usize) -> String>)> = vec![
        ("c4 items", MAX_ITEMS, Box::new(move |n| format!("C4Context\n{}", lines(n, &|i| format!("Person(p{i}, \"P{i}\")"))))),
        ("class members", MAX_ITEMS * 4, Box::new(move |n| format!("classDiagram\nclass A {{\n{}\n}}", lines(n, &|i| format!("+int m{i}"))))),
        ("er attributes", MAX_ITEMS * 4, Box::new(move |n| format!("erDiagram\nE {{\n{}\n}}", lines(n, &|i| format!("string a{i}"))))),
        (
            "architecture nesting",
            MAX_DEPTH,
            Box::new(move |n| format!("architecture-beta\nservice s(server)\n{}", lines(n, &|i| if i == 0 { "group g0".to_string() } else { format!("group g{i} in g{}", i - 1) }))),
        ),
        // A note weighs two items, and the budget is looked at before each statement: with one class, 200 notes.
        ("class notes", MAX_ITEMS / 2, Box::new(move |n| format!("classDiagram\nclass A\n{}", lines(n, &|i| format!("note \"n{i}\""))))),
    ];
    for (what, most, make) in &edges {
        assert!(supported(&make(*most)), "{what}: {most} draw");
        assert!(!supported(&make(*most + 1)), "{what}: {} stay source", most + 1);
    }
}

// A header this crate does not draw is never waited on as a diagram that may draw once more arrives.
#[test]
fn only_a_kind_this_crate_draws_may_draw_once_more_arrives() {
    assert!(may_draw(""));
    assert!(may_draw("%% a comment\n"));
    assert!(may_draw("flowchart LR\nA"));
    assert!(!may_draw("zenuml\n  A.b()"));
    assert!(!may_draw("not a diagram at all"));
}

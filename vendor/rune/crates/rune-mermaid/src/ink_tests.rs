use rune::{Color, LineCap};

use super::{flatten, over};
use crate::canvas::{Canvas, Op, dist, lerp};
use crate::{DiagramStyle, Hover, scene};

/// The colour Rune paints at `p` for `ops` over `surface`: every stroke segment is its own
/// capsule (or box, with butt caps) and blends on its own, as the renderer draws them.
fn painted(ops: &[Op], surface: Color, p: [f32; 2]) -> Color {
    ops.iter().fold(surface, |under, op| match op {
        Op::Fill(points, color) => (0..inside_count(points, p)).fold(under, |u, _| over(*color, u)),
        Op::Stroke { points, closed, width, cap, color } => {
            let mut segs: Vec<([f32; 2], [f32; 2])> = points.windows(2).map(|w| (w[0], w[1])).collect();
            if *closed && points.len() > 2 {
                segs.push((points[points.len() - 1], points[0]));
            }
            segs.iter().filter(|(a, b)| covers(*a, *b, *width, *cap, p)).fold(under, |u, _| over(*color, u))
        }
    })
}

fn inside_count(points: &[[f32; 2]], p: [f32; 2]) -> usize {
    let mut odd = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (a, c) = (points[i], points[j]);
        if (a[1] > p[1]) != (c[1] > p[1]) && p[0] < (c[0] - a[0]) * (p[1] - a[1]) / (c[1] - a[1]) + a[0] {
            odd = !odd;
        }
        j = i;
    }
    odd as usize
}

fn covers(a: [f32; 2], b: [f32; 2], width: f32, cap: LineCap, p: [f32; 2]) -> bool {
    let len = dist(a, b).max(1e-6);
    let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let t = (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
    let n = ((p[0] - a[0]) * -d[1] + (p[1] - a[1]) * d[0]).abs();
    match cap {
        LineCap::Butt => (0.0..=len).contains(&t) && n <= width / 2.0,
        LineCap::Round => dist(p, lerp(a, b, (t / len).clamp(0.0, 1.0))) <= width / 2.0,
    }
}

fn brighter(a: Color, b: Color) -> f32 {
    a.luminance() - b.luminance()
}

const FLOW: &str = "flowchart LR\n  R1[Retry at once] -->|fails| R2[Back off 1 s]\n  R2 -->|fails| Off[Offline]\n  R1 -->|ok| On[Online]";

#[test]
fn a_line_is_no_brighter_at_its_joints_under_its_head_or_round_a_corner() {
    let paint = DiagramStyle::neutral(true);
    let ops = scene(FLOW, &paint, None).expect("draws").ops;
    let at = |p| painted(&ops, paint.surface, p);
    let mut checked = 0;
    for op in &ops {
        let Op::Stroke { points, closed, .. } = op else { continue };
        let longest = points.windows(2).max_by(|a, b| dist(a[0], a[1]).total_cmp(&dist(b[0], b[1]))).expect("a segment");
        let body = at(lerp(longest[0], longest[1], 0.5));
        // Every joint, and an open line's ends, where it runs under its arrowhead.
        for &p in points.iter().skip(if *closed { 0 } else { 1 }) {
            let lift = brighter(at(p), body);
            assert!(lift < 0.002, "brighter by {lift} at {p:?} than along the stroke ({:?} vs {:?})", at(p), body);
            checked += 1;
        }
    }
    assert!(checked > 40, "edges and rounded node corners were checked: {checked}");
}

#[test]
fn every_diagram_draws_its_ink_opaque_over_an_opaque_surface() {
    let sources = [
        FLOW,
        "flowchart TD\n  subgraph S [Box]\n    A --> B\n  end\n  B -.-> C\n  C ==> A",
        "sequenceDiagram\n  participant A\n  participant B\n  A->>B: hi\n  B-->>A: back\n  A-)B: async\n  Note over A,B: note",
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : go\n  Busy --> [*]",
        "classDiagram\n  Animal <|-- Duck\n  Animal *-- Leg\n  Animal o-- Tail\n  class Animal {\n    +int age\n    +eat()\n  }",
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||--|{ LINE : contains",
        "journey\n  title Day\n  section Work\n    Code: 5: Me\n    Meet: 2: Me, You",
        "timeline\n  2024 : one\n  2025 : two : three",
        "gitGraph\n  commit\n  branch dev\n  commit\n  checkout main\n  merge dev",
    ];
    for dark in [true, false] {
        let paint = DiagramStyle::neutral(dark);
        assert_eq!(paint.surface.a, 1.0);
        for src in sources {
            let ops = scene(src, &paint, None).unwrap_or_else(|| panic!("draws {src:?}")).ops;
            for op in &ops {
                match op {
                    Op::Stroke { color, .. } => assert_eq!(color.a, 1.0, "a translucent stroke in {src:?}"),
                    Op::Fill(points, color) if points.len() == 3 => assert_eq!(color.a, 1.0, "a translucent arrowhead in {src:?}"),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn ink_takes_the_colour_of_the_fills_beneath_it() {
    let surface = Color { r: 0.02, g: 0.02, b: 0.02, a: 1.0 };
    let tint = Color::WHITE.alpha(0.1);
    let ink = Color::WHITE.alpha(0.5);
    let mut c = Canvas::default();
    c.fill(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], tint);
    c.stroke(vec![[10.0, 50.0], [90.0, 50.0]], false, 1.0, ink);
    c.stroke(vec![[110.0, 50.0], [190.0, 50.0]], false, 1.0, ink);
    c.fill(vec![[150.0, 40.0], [160.0, 50.0], [150.0, 60.0]], ink);
    flatten(&mut c.ops, &mut [], surface);
    let colors: Vec<Color> = c.ops.iter().map(|op| match op {
        Op::Fill(_, c) | Op::Stroke { color: c, .. } => *c,
    }).collect();
    assert_eq!(colors[0], tint, "an area keeps its alpha");
    assert_eq!(colors[1], over(ink, over(tint, surface)), "ink inside the tint");
    assert_eq!(colors[2], over(ink, surface), "ink on the surface");
    assert_eq!(colors[3], colors[2], "a head in the line's colour matches its line");
    // Half-white on this grey, blended in sRGB and stored as linear RGB.
    for channel in [colors[2].r, colors[2].g, colors[2].b] {
        assert!((channel - 0.290).abs() < 0.005, "ink on grey: {channel}");
    }
    assert!(colors[1].r > colors[2].r + 0.02, "white tint lightens the ink");
}

#[test]
fn hover_traces_light_in_opaque_ink_too() {
    let paint = DiagramStyle::neutral(true);
    let Some(crate::Parsed { diagram: crate::Diagram::Flowchart(f), .. }) = crate::parse(FLOW) else { panic!() };
    let mut c = crate::flowchart::draw_canvas(&f, &paint, Some((Hover::Edges, paint.text.alpha(0.9)))).expect("draws");
    flatten(&mut c.ops, &mut c.traces, paint.surface);
    let strokes = c.traces.iter().flat_map(|t| &t.ops).filter_map(|op| match op {
        Op::Stroke { color, .. } => Some(color.a),
        _ => None,
    });
    assert!(strokes.clone().count() >= 3);
    assert!(strokes.into_iter().all(|a| a == 1.0));
}

/// The colour each op takes, found the plain way: every fill drawn before it that holds its point, over the surface.
fn flattened_by_hand(ops: &[Op], surface: Color) -> Vec<Color> {
    let translucent = |c: Color| c.a > 0.0 && c.a < 1.0;
    let inks: Vec<Color> = ops.iter().filter_map(|op| match op {
        Op::Stroke { color, .. } if translucent(*color) => Some(*color),
        _ => None,
    }).collect();
    let point = |points: &[[f32; 2]], closed: bool| if closed {
        let n = points.len() as f32;
        let s = points.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        [s[0] / n, s[1] / n]
    } else if points.len() % 2 == 0 {
        lerp(points[points.len() / 2 - 1], points[points.len() / 2], 0.5)
    } else {
        points[points.len() / 2]
    };
    let under = |p: [f32; 2], at: usize, own: Option<&[[f32; 2]]>| ops[..at].iter().fold(surface, |u, op| match op {
        Op::Fill(points, c) if !inks.contains(c) && own != Some(&points[..]) && inside_count(points, p) == 1 => over(*c, u),
        _ => u,
    });
    ops.iter().enumerate().map(|(i, op)| match op {
        Op::Stroke { points, closed, color, .. } if translucent(*color) => over(*color, under(point(points, *closed), i, closed.then_some(&points[..]))),
        Op::Fill(points, color) if inks.contains(color) => over(*color, under(point(points, true), i, None)),
        Op::Fill(_, c) | Op::Stroke { color: c, .. } => *c,
    }).collect()
}

#[test]
fn a_line_looks_only_at_the_fills_near_it_for_its_colour() {
    // Hundreds of tints, cards, outlines, lines and heads scattered over a wide drawing take the same colours as
    // when each looked at every fill drawn before it.
    let surface = Color { r: 0.1, g: 0.12, b: 0.14, a: 1.0 };
    let (tint, card, ink) = (Color::WHITE.alpha(0.06), Color { r: 0.2, g: 0.3, b: 0.4, a: 0.9 }, Color::WHITE.alpha(0.42));
    let mut seed = 7u32;
    let mut next = move |n: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 * n
    };
    let mut c = Canvas::default();
    c.fill(vec![[-50.0, -50.0], [6000.0, -50.0], [6000.0, 900.0], [-50.0, 900.0]], tint);
    for _ in 0..400 {
        let (x, y, w, h) = (next(5800.0), next(800.0), 4.0 + next(300.0), 4.0 + next(120.0));
        let rect = vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        match next(4.0) as usize {
            0 => c.fill(rect, tint),
            1 => c.shape(rect, card, ink, 1.0),
            2 => c.stroke(vec![[x, y], [x + w / 2.0, y + h], [x + w, y + h / 3.0]], false, 1.0, ink),
            _ => c.fill(vec![[x, y], [x + 8.0, y + 4.0], [x, y + 8.0]], ink),
        }
    }
    c.stroke(vec![[f32::NAN, 0.0], [1.0, f32::NAN]], false, 1.0, ink);
    let want = flattened_by_hand(&c.ops, surface);
    super::AREA_CHECKS.with(|n| n.set(0));
    flatten(&mut c.ops, &mut [], surface);
    let checks = super::AREA_CHECKS.with(|n| n.get());
    let got: Vec<Color> = c.ops.iter().map(|op| match op {
        Op::Fill(_, c) | Op::Stroke { color: c, .. } => *c,
    }).collect();
    assert_eq!(got, want);
    // Each of some 500 lines and heads used to look at every one of some 300 fills drawn before it.
    assert!(checks < 20 * c.ops.len(), "{checks} fills looked at for {} ops", c.ops.len());

    // An erDiagram four times as long looks at about four times as many fills, not sixteen.
    let er = |n: usize| (0..n).fold(String::from("erDiagram\n"), |s, i| s + &format!("E{i} {{\n  string a{i}\n  int b{i}\n}}\nE{i} ||--o{{ E{} : has\n", i + 1));
    let count = |src: &str| {
        super::AREA_CHECKS.with(|n| n.set(0));
        assert!(scene(src, &DiagramStyle::neutral(true), None).is_some());
        super::AREA_CHECKS.with(|n| n.get())
    };
    let (short, long) = (count(&er(40)), count(&er(160)));
    assert!(long <= 6 * short, "{short} fills looked at for 40 entities, {long} for 160");
}

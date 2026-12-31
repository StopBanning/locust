use super::*;
use crate::canvas::Op;

fn radar(src: &str) -> Radar {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Radar(r)) => r,
        _ => panic!("not a radar chart: {src:?}"),
    }
}

/// Mermaid's documentation example (docs/syntax/radar.md).
const GRADES: &str = "---\ntitle: \"Grades\"\n---\nradar-beta\n  axis m[\"Math\"], s[\"Science\"], e[\"English\"]\n  axis h[\"History\"], g[\"Geography\"], a[\"Art\"]\n  curve a[\"Alice\"]{85, 90, 80, 70, 75, 90}\n  curve b[\"Bob\"]{70, 75, 85, 80, 90, 85}\n\n  max 100\n  min 0\n";

#[test]
fn reads_axes_curves_and_options_as_the_grammar_does() {
    let r = radar(GRADES);
    assert_eq!(r.axes.iter().map(|a| a.1.as_str()).collect::<Vec<_>>(), ["Math", "Science", "English", "History", "Geography", "Art"]);
    assert_eq!(r.curves[0], ("Alice".to_owned(), vec![85.0, 90.0, 80.0, 70.0, 75.0, 90.0]));
    assert_eq!((r.max, r.min, r.ticks, r.show_legend, r.polygon), (Some(100.0), 0.0, 5, true, false));
    assert_eq!(crate::parse(GRADES).unwrap().title.as_deref(), Some("Grades"));
    // Values by axis id are put in axis order; the braces may run over lines.
    let r = radar("radar-beta:\n  title Skills\n  axis x, y, z\n  curve c{\n    z: 3, x 1,\n    y: 2\n  }, d{4, 5, 6}\n  ticks 40, graticule polygon, showLegend false");
    assert_eq!(r.title.as_deref(), Some("Skills"));
    assert_eq!(r.axes[0], ("x".to_owned(), "x".to_owned()), "an axis with no label is labelled by its id");
    assert_eq!(r.curves, [("c".to_owned(), vec![1.0, 2.0, 3.0]), ("d".to_owned(), vec![4.0, 5.0, 6.0])]);
    assert_eq!((r.ticks, r.polygon, r.show_legend), (32, true, false), "ticks stop at db.ts MAX_TICKS");
    // A curve by axis id that leaves an axis out is an error in db.ts: nothing draws.
    assert!(crate::parse("radar-beta\naxis x, y\ncurve c{x: 1}").is_none());
    assert!(crate::parse("radar-beta\ncurve c{1, 2}").is_none(), "no axis, nothing to draw");
}

#[test]
fn a_statement_that_does_not_read_is_named_and_the_rest_draws() {
    let src = "radar-beta\naxis a, b, c\ncurve k{1, 2, 3}\ncurve broken{1, two}\nticks many";
    let r = radar(src);
    assert_eq!(r.curves.len(), 1);
    let r = radar("radar-beta\naxis a, b, c\naxis d, e nonsense\ncurve k{1, 2, 3}\ncurve ghost{3, 2, 1} nonsense");
    assert_eq!((r.axes.len(), r.curves.len()), (3, 1), "nothing of a statement that goes wrong at its end");
    assert!(crate::unreadable_reason("radar-beta\ncurve k{1}").is_some_and(|r| r.starts_with("Line 1:")), "nothing reads past the header");
    let big = format!("radar-beta\n{}", (0..=MAX_ITEMS).map(|i| format!("axis a{i}\n")).collect::<String>());
    assert_eq!(crate::unreadable_reason(&big).map(|r| r.ends_with("too big to draw here")), Some(true));
}

#[test]
fn draws_rings_axes_curves_and_a_legend() {
    let paint = DiagramStyle::neutral(false);
    let s = crate::scene(GRADES, &paint, None).unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["Math", "Art", "Alice", "Bob"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    let strokes = s.ops.iter().filter(|o| matches!(o, Op::Stroke { .. })).count();
    // Five rings, six axes, two curves and two legend boxes.
    assert_eq!(strokes, 5 + 6 + 2 + 2);
    // Math, at twelve o'clock, is above the centre and centred on it; English, lower right, starts right of it.
    let at = |t: &str| s.labels.iter().find(|l| l.text == t).unwrap();
    let (math, english, geo) = (at("Math"), at("English"), at("Geography"));
    assert!(math.at[1] + math.size[1] < english.at[1] && english.at[0] > math.at[0] + math.size[0] / 2.0);
    assert!(geo.at[0] + geo.size[0] < math.at[0] + math.size[0] / 2.0, "lower left reads leftwards");
    // A curve with the wrong number of values is listed but not drawn (renderer.ts drawCurves).
    let s = crate::scene("radar-beta\naxis a, b, c\ncurve k{1, 2, 3}\ncurve short{1, 2}\nticks 1\ngraticule polygon", &paint, None).unwrap();
    assert!(s.labels.iter().any(|l| l.text == "short"));
    assert_eq!(s.ops.iter().filter(|o| matches!(o, Op::Stroke { .. })).count(), 1 + 3 + 1 + 2);
    let ring = s.ops.iter().find_map(|o| match o { Op::Stroke { points, .. } => Some(points.len()), _ => None });
    assert_eq!(ring, Some(3), "a polygon ring has a corner per axis");
}

#[test]
fn every_value_sits_between_min_and_max_on_its_axis() {
    assert_eq!(relative(150.0, 0.0, 100.0), R, "clipped to the rim");
    assert_eq!(relative(-5.0, 0.0, 100.0), 0.0);
    assert_eq!(relative(50.0, 0.0, 100.0), R / 2.0);
    assert_eq!(relative(3.0, 3.0, 3.0), 0.0, "an empty range draws at the centre, not NaN");
    assert_eq!(relative(1e307, 0.0, 1e307), R, "a very large value is no infinity");
    assert_eq!(relative(0.0, -1.7e308, 1.7e308), R / 2.0);
    crate::tests::assert_prefixes_never_panic(GRADES, true);
}

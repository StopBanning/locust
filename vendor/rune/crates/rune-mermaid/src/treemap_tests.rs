use super::*;

fn treemap(src: &str) -> Treemap {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Treemap(t)) => t,
        _ => panic!("not a treemap: {src:?}"),
    }
}

/// Mermaid's documentation example (docs/syntax/treemap.md).
const BUDGET: &str = "treemap-beta\n\"Category A\"\n    \"Item A1\": 10\n    \"Item A2\": 20\n\"Category B\"\n    \"Item B1\": 15\n    \"Item B2\": 25\n";

#[test]
fn rows_nest_by_indentation_under_sections() {
    let t = treemap(BUDGET);
    assert_eq!(t.roots.len(), 2, "two roots are drawn: Mermaid's single-root check is a validator its renderer never runs");
    assert_eq!(t.roots[1].name, "Category B");
    assert_eq!(t.roots[1].children.iter().map(|c| (c.name.as_str(), c.value)).collect::<Vec<_>>(), [("Item B1", Some(15.0)), ("Item B2", Some(25.0))]);
    // Deeper and shallower again; a leaf holds nothing, so what follows it goes to its section.
    let t = treemap("treemap\ntitle Spend\n\"A\"\n  \"B\"\n      \"c\", 1,234.5\n    \"d\": 2 :::hot\n  'e': 3\nclassDef hot fill:#f00;\n\"F\"");
    assert_eq!(t.title.as_deref(), Some("Spend"));
    let a = &t.roots[0];
    assert_eq!((a.children.len(), a.children[0].children.len()), (2, 2));
    assert_eq!(a.children[0].children[0].value, Some(1234.5), "NUMBER2 is read with its commas dropped");
    assert!(a.children[0].children[1].style.fill.is_some(), "a class defined later still applies");
    assert_eq!(a.children[1].name, "e");
    assert_eq!(t.roots[1].name, "F");
    assert!(crate::parse("treemap-beta\nA: 1").is_none(), "names are quoted");
}

#[test]
fn squarified_boxes_have_the_area_of_their_values() {
    let paint = DiagramStyle::neutral(false);
    let t = treemap(BUDGET);
    let w = room(&paint).clamp(300.0, 1000.0);
    let root = laid(&t, w, (w * 0.4).round());
    // Largest first: B (40) before A (30), and B's 25 before its 15.
    assert_eq!(root.children[0].item.unwrap().name, "Category B");
    assert_eq!(root.children[0].children[0].item.unwrap().name, "Item B2");
    let area = |r: [f32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let (b1, b2) = (area(root.children[0].children[1].rect), area(root.children[0].children[0].rect));
    assert!((b2 / b1 - 25.0 / 15.0).abs() < 0.25, "{b1} {b2}");
    for s in &root.children {
        for l in &s.children {
            let [x0, y0, x1, y1] = l.rect;
            assert!(x0 >= s.rect[0] + PAD - 0.01 && x1 <= s.rect[2] - PAD + 0.01 && y0 >= s.rect[1] + HEADER + PAD - 0.01 && y1 <= s.rect[3] - PAD + 0.01, "a leaf sits inside its section's padding and under its header");
        }
    }
}

#[test]
fn draws_headers_with_totals_and_leaves_with_values() {
    let paint = DiagramStyle::neutral(true);
    let s = crate::scene(BUDGET, &paint, None).unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["Category A", "30", "Category B", "40", "Item A1", "10", "Item B2", "25"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    let header = s.labels.iter().find(|l| l.text == "Category B").unwrap();
    let leaf = s.labels.iter().find(|l| l.text == "Item B2").unwrap();
    assert!(leaf.font.size > header.font.size, "a leaf's name is as large as its box allows");
    assert_eq!(grouped(1234567.0), "1,234,567");
    assert_eq!(grouped(0.1 + 0.2), "0.3", "twelve significant digits, as d3-format");
    assert_eq!(grouped(1234.5), "1,234.5");
    let big = format!("treemap-beta\n{}", (0..=MAX_ITEMS).map(|i| format!("\"n{i}\": 1\n")).collect::<String>());
    assert_eq!(crate::unreadable_reason(&big).map(|r| r.ends_with("too big to draw here")), Some(true));
    crate::tests::assert_prefixes_never_panic(BUDGET, false);
}

use super::*;
use crate::canvas::Op;

const SOURCE: &str = "packet-beta\n0-3: \"Version\"\n+4: 'IHL'\n8-39: \"Data\"\n40: \"Flag\"\ntitle Protocol";

fn parsed(src: &str) -> Packet {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Packet(p)) => p,
        _ => panic!("not a packet: {src}"),
    }
}

#[test]
fn job239_packet_fields_crossing_a_row_keep_their_label_and_exact_bits() {
    let p = parsed(SOURCE);
    assert_eq!(p.blocks.iter().map(|b| (b.start,b.end,b.label.as_str())).collect::<Vec<_>>(), [
        (0,3,"Version"),(4,7,"IHL"),(8,31,"Data"),(32,39,"Data"),(40,40,"Flag"),
    ]);
    assert_eq!(p.title.as_deref(), Some("Protocol"));
    for header in ["packet", "packet-beta"] {
        let s = format!("{header}\n0: 'x'");
        assert!(crate::supported(&s));
        assert!(crate::render(&s, &DiagramStyle::neutral(true)).is_some());
        assert!(crate::may_draw(&s));
    }
}

// Pinned Mermaid 11.17.2 packet renderer.ts:14–33,43–90; styles.ts:5–15;
// config.schema.yaml:465–473 and db.ts:26–28. These are independent source
// measurements from the unscaled SVG coordinate system.
#[test]
fn job239_packet_scene_has_the_referee_blocks_numbers_and_bottom_title_in_both_themes() {
    for dark in [false,true] {
        let paint = DiagramStyle { // Solid, so finishing the drawing does not mix them with the card.
            node_border:rune::color::hex("#445566").unwrap(),line:rune::color::hex("#778899").unwrap(),
            max_width: 2000.0, ..DiagramStyle::neutral(dark) };
        let scene = crate::scene(SOURCE, &paint, None).unwrap();
        assert!(scene.title.is_none(), "the title is in the drawing, not above it");
        assert_eq!(scene.scale, 1.0);
        let fill = paint.node_fill;
        let rectangles = scene.ops.iter().filter_map(|op| match op {
            Op::Fill(points,c) if *c == fill => Some((points[0],points[2])),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(rectangles, [
            ([1.0,15.0],[124.0,47.0]),
            ([129.0,15.0],[252.0,47.0]),
            ([257.0,15.0],[1020.0,47.0]),
            ([1.0,62.0],[252.0,94.0]),
            ([257.0,62.0],[284.0,94.0]),
        ]);
        assert_eq!(scene.ops.iter().filter(|op| matches!(op, Op::Stroke { width, color, closed: true, .. } if *width==1.0 && *color==paint.node_border)).count(),5);
        let labels = scene.labels.iter().map(|l|l.text.as_str()).collect::<Vec<_>>();
        assert_eq!(labels, ["Version","0","3","IHL","4","7","Data","8","31","Data","32","39","Flag","40","Protocol"]);
        // Canvas adds its ordinary 1pt inset; compare in the same unscaled
        // coordinates relative to the first field's centre and label.
        let first = &scene.labels[0];
        let center = |l:&crate::canvas::Label| [l.at[0]+l.size[0]/2.0,l.at[1]+l.size[1]/2.0];
        let start = center(first);
        let second = center(&scene.labels[3]);
        let third = center(&scene.labels[9]);
        assert!((second[0]-start[0]-128.0).abs()<0.01 && (second[1]-start[1]).abs()<0.01);
        assert!((third[1]-start[1]-47.0).abs()<0.01);
        assert!((center(scene.labels.last().unwrap())[0]-start[0]-(513.0-62.5)).abs()<0.01);
        assert!((center(scene.labels.last().unwrap())[1]-start[1]-(117.5-31.0)).abs()<0.01);
        assert_eq!(first.font.size,12.0);
        assert_eq!(scene.labels[1].font.size,10.0);
        assert_eq!(scene.labels.last().unwrap().font.size,14.0);
        // Readable on either card: words in the text colour, bit numbers in the quieter one.
        assert!(scene.labels.iter().all(|l| l.color == if l.font.size==10.0 {paint.muted} else {paint.text}));
        let pic = crate::picture(SOURCE,&paint).unwrap();
        assert_eq!(pic.kind,"packet");
        assert!(pic.svg.contains("Version") && pic.svg.contains("Protocol"));
        assert!(pic.svg.contains(&fill.hex()) && pic.svg.contains(&paint.text.hex()));
        assert!(!pic.svg.contains("<script") && !pic.svg.contains("<foreignObject"));
    }
}

#[test]
fn job239_packet_wrong_source_is_not_silently_drawn_and_the_reason_is_bounded() {
    for invalid in [
        "packet\n1: \"gap\"",
        "packet\n0-3: \"first\"\n3-4: \"overlap\"",
        "packet\n0-3: \"first\"\n5-8: \"gap\"",
        "packet\n0-3: \"first\"\n4-2: \"backwards\"",
        "packet\n+0: \"zero\"",
        "packet\n0: \"unclosed",
        "packet\n0: unquoted",
    ] {
        assert!(!crate::supported(invalid), "{invalid}");
        assert!(crate::render(invalid,&DiagramStyle::neutral(false)).is_none());
        let why = crate::unreadable_reason(invalid).expect("known type says why");
        assert!(why.starts_with("Line ") && why.contains("could not read"), "{why}");
    }
    let unsupported_config = "---\nconfig:\n  packet:\n    bitsPerRow: 16\n---\npacket\n0: \"one\"";
    assert!(crate::render(unsupported_config,&DiagramStyle::neutral(true)).is_none());
    assert!(crate::unreadable_reason(unsupported_config).unwrap().starts_with("Line 2:"));
    let src = "packet\n0: \"<script>literal</script>\"\n1: 'it\\'s data'";
    let p=parsed(src);
    assert_eq!(p.blocks[0].label,"<script>literal</script>");
    assert_eq!(p.blocks[1].label,"it's data");
    let svg=crate::picture(src,&DiagramStyle::neutral(true)).unwrap().svg;
    assert!(!svg.contains("<script") && svg.contains("&lt;"));
}

#[test]
fn job239_packet_large_ranges_are_refused_before_expanding_and_boundary_is_bounded() {
    let big = format!("packet\n0-{}: \"huge\"", usize::MAX - 1);
    assert!(crate::render(&big,&DiagramStyle::neutral(true)).is_none());
    assert_eq!(crate::unreadable_reason(&big).as_deref(), Some("Line 2: the diagram is too big to draw here"));
    let at_limit = format!("packet\n+{}: \"Data\"", MAX_ITEMS*BITS_PER_ROW);
    assert_eq!(parsed(&at_limit).blocks.len(),MAX_ITEMS);
    let scene = crate::scene(&at_limit,&DiagramStyle::neutral(true),None).expect("largest admitted packet draws");
    assert_eq!(scene.labels.len(),MAX_ITEMS*3,"one word and the two inclusive bit numbers per row");
    assert_eq!(scene.labels.last().unwrap().text,(MAX_ITEMS*BITS_PER_ROW-1).to_string());
    assert!(scene.size.iter().all(|n|n.is_finite() && *n <= 20_000.0));
    let over = format!("packet\n+{}: \"Data\"", MAX_ITEMS*BITS_PER_ROW+1);
    assert_eq!(crate::unreadable_reason(&over).as_deref(),Some("Line 2: the diagram is too big to draw here"));
    let repeated = format!("packet\n+{}: \"{}\"", MAX_ITEMS*BITS_PER_ROW, "x".repeat(101));
    assert_eq!(crate::unreadable_reason(&repeated).as_deref(),Some("Line 2: the diagram is too big to draw here"));
}

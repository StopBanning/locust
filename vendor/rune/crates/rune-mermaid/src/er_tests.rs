use super::*;

fn er(src: &str) -> ErDiagram {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Er(d)) => d,
        _ => panic!("not an ER diagram: {src:?}"),
    }
}

fn ends(d: &ErDiagram, i: usize) -> (&str, Head, Line, Head, &str) {
    let e = &d.edges[i];
    (&d.entities[e.from].id, e.start, e.line, e.end, &d.entities[e.to].id)
}

#[test]
fn entities_attributes_and_crows_feet() {
    let d = er("erDiagram\n\
         CUSTOMER ||--o{ ORDER : places\n\
         ORDER ||--|{ LINE-ITEM : contains\n\
         CUSTOMER }|..|{ DELIVERY-ADDRESS : uses\n\
         PERSON |o--o| SEAT : \"sits in\"\n\
         CUSTOMER {\n\
           string name\n\
           string custNumber PK \"the key\"\n\
           list~string~ tags\n\
           int orderId FK, UK\n\
         }\n\
         p[\"A person\"] { string first }");
    assert_eq!(d.dir, Dir::Down);
    assert_eq!(ends(&d, 0), ("CUSTOMER", Head::OnlyOne, Line::Solid, Head::ZeroOrMore, "ORDER"));
    assert_eq!(ends(&d, 1), ("ORDER", Head::OnlyOne, Line::Solid, Head::OneOrMore, "LINE-ITEM"));
    assert_eq!(ends(&d, 2), ("CUSTOMER", Head::OneOrMore, Line::Dotted, Head::OneOrMore, "DELIVERY-ADDRESS"));
    assert_eq!(ends(&d, 3), ("PERSON", Head::ZeroOrOne, Line::Solid, Head::ZeroOrOne, "SEAT"));
    assert_eq!(d.edges[3].label.as_deref(), Some("sits in"));
    let c = d.entities.iter().find(|e| e.id == "CUSTOMER").unwrap();
    assert_eq!(c.attrs.len(), 4);
    assert_eq!(c.attrs[1], Attr { ty: "string".into(), name: "custNumber".into(), keys: "PK".into(), comment: "the key".into() });
    assert_eq!(c.attrs[2].ty, "list<string>");
    assert_eq!(c.attrs[3].keys, "FK, UK");
    let p = d.entities.iter().find(|e| e.id == "p").unwrap();
    assert_eq!((p.label.as_str(), p.attrs.len()), ("A person", 1));
}

#[test]
fn worded_cardinalities_and_direction() {
    let d = er("erDiagram\n\
         direction LR\n\
         CAR 1 to zero or more NAMED-DRIVER : allows\n\
         PERSON many(0) optionally to 1+ \"Club House\" : joins");
    assert_eq!(d.dir, Dir::Right);
    assert_eq!(ends(&d, 0), ("CAR", Head::OnlyOne, Line::Solid, Head::ZeroOrMore, "NAMED-DRIVER"));
    assert_eq!(ends(&d, 1), ("PERSON", Head::ZeroOrMore, Line::Dotted, Head::OneOrMore, "Club House"));
}

#[test]
fn bad_lines_and_blocks_are_skipped() {
    let d = er("erDiagram\n\
         A ||--o{ B : ok\n\
         this is not a relation\n\
         C ??--?? D : nope\n\
         E bad name {\n\
           string x\n\
         }\n\
         B {\n\
           string fine\n\
           not-an-attribute\n\
         }");
    assert_eq!(d.entities.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    assert_eq!(d.entities[1].attrs.len(), 1);
    assert!(crate::parse("erDiagram\n  nothing here at all").is_none());
}

#[test]
fn draws_tables_and_feet() {
    let paint = DiagramStyle::neutral(false);
    let s = crate::scene("erDiagram\nCUSTOMER ||--o{ ORDER : places\nCUSTOMER {\n string name PK\n}", &paint, None).unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["CUSTOMER", "ORDER", "places", "string", "name", "PK"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    use crate::canvas::Op;
    assert_eq!(s.ops.iter().filter(|op| matches!(op,
        Op::Stroke { closed: true, .. })).count(), 3, "two table outlines and the optionality ring");
    assert!(s.ops.iter().any(|op| matches!(op,
        Op::Stroke { points, closed: false, .. } if points.len() == 2
            && points[0][1] == points[1][1] && (points[0][0] - points[1][0]).abs() > 30.0)), "a divider under the table heading");
    assert_eq!(s.ops.iter().filter(|op| matches!(op,
        Op::Stroke { points, closed: false, .. } if points.len() == 2
            && (points[0][0] - points[1][0]).abs() > 1.0
            && (points[0][1] - points[1][1]).abs() > 1.0)).count(), 2, "two angled crow's-foot prongs");
    let budget = format!("erDiagram\n{}", (0..MAX_ITEMS).map(|i| format!("E{i} ||--o{{ F{i} : r")).collect::<Vec<_>>().join("\n"));
    assert!(crate::parse(&budget).is_none(), "past the bounds stays source");
}

// erDiagram.jison lexes each of the eight marks as its own token wherever it stands, and a relationship
// takes any cardinality on either side: `PERSON o{--|| HOUSE` (Mermaid's own documentation) is zero or
// more houses' worth of people to one house. Read as nothing, the line used to leave HOUSE out of the diagram.
#[test]
fn a_crows_foot_reads_on_either_side_of_the_line() {
    let d = er("erDiagram\n\
         PERSON o{--|| HOUSE : has\n\
         A |{..}| B\n\
         C o|--|o D : maybe");
    assert_eq!(ends(&d, 0), ("PERSON", Head::ZeroOrMore, Line::Solid, Head::OnlyOne, "HOUSE"));
    assert_eq!(d.edges[0].label.as_deref(), Some("has"));
    assert_eq!(ends(&d, 1), ("A", Head::OneOrMore, Line::Dotted, Head::OneOrMore, "B"));
    assert_eq!(ends(&d, 2), ("C", Head::ZeroOrOne, Line::Solid, Head::ZeroOrOne, "D"));
}

// Mermaid 11.17.2 groups entities in `subgraph … end` (its documentation's examples, with a quoted name, an id with a
// `[title]`, nesting, and relationships to a subgraph by its id). Read as entities, `end` and the subgraph names were
// drawn as boxes of their own and the titles were lost.
#[test]
fn subgraphs_frame_their_entities_and_take_relationships_by_their_id() {
    let d = er("erDiagram\n\
         subgraph title1\n\
           A1 ||--|| A2 : links\n\
         end\n\
         subgraph \"Customer Domain\"\n\
           subgraph id3 [title 3]\n\
             C1\n\
           end\n\
           B1 ||--|| B2 : links\n\
         end\n\
         title1 ||--|| \"Customer Domain\" : joins\n\
         id3 ||--|| A1 : also");
    let ids: Vec<&str> = d.entities.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["A1", "A2", "C1", "B1", "B2"], "no entity for a subgraph or its end");
    assert_eq!(d.edges.len(), 4);
    let s = crate::scene("erDiagram\nsubgraph \"Customer Domain\"\n CUSTOMER\nend\nsubgraph id1 [title 1]\n ORDER\nend\nCUSTOMER ||--o{ ORDER : places", &DiagramStyle::neutral(false), None).unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["Customer Domain", "title 1", "CUSTOMER", "ORDER", "places"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    assert!(!texts.contains(&"end") && !texts.contains(&"id1"), "{texts:?}");
}

#[test]
fn a_subgraph_takes_what_its_own_statements_name_and_a_relationship_stops_on_its_border() {
    let d = er("erDiagram\n\
         subgraph outer [Outer]\n\
           direction LR\n\
           subgraph inner\n\
             A\n\
           end\n\
           A ||--|| B : in\n\
         end\n\
         subgraph empty\n\
         end\n\
         outer ||--o{ C : out\n\
         inner ||--|| B : across\n\
         end");
    assert_eq!(d.dir, Dir::Down, "a subgraph's direction is its own");
    let titles: Vec<&str> = d.subgraphs.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["inner", "Outer"], "closed innermost first; the empty one frames nothing");
    assert_eq!(d.subgraphs[0].parent, Some(1));
    let cluster = |id: &str| d.entities.iter().find(|e| e.id == id).unwrap().cluster;
    // erDb.ts makeUniq: A stays in the subgraph that closed first.
    assert_eq!((cluster("A"), cluster("B"), cluster("C")), (Some(0), Some(1), None));
    assert_eq!(d.edges[1].on_cluster, [Some(1), None], "outer -> C leaves outer's border");
    assert_eq!(d.entities[d.edges[1].from].id, "B", "from the subgraph's last entity");
    assert_eq!(d.edges[2].on_cluster, [Some(0), None], "B is outside inner");
    let strokes = |from: &str| {
        let s = crate::scene(&format!("erDiagram\nsubgraph S\n A ||--|| B : r\nend\n{from} ||--|| C : s"), &DiagramStyle::neutral(false), None).unwrap();
        s.ops.iter().filter_map(|o| match o { crate::canvas::Op::Stroke { points, .. } => Some(points.clone()), _ => None }).collect::<Vec<_>>()
    };
    assert_ne!(strokes("S"), strokes("B"), "a line from the frame starts on its border, not at the last entity in it");
}

#[test]
fn a_wide_space_between_words_separates_them() {
    let d = er("erDiagram\nA 1 to 1\u{a0}B : has");
    assert_eq!(ends(&d, 0), ("A", Head::OnlyOne, Line::Solid, Head::OnlyOne, "B"));
}

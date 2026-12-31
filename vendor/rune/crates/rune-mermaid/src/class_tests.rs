use super::*;

fn cls(src: &str) -> ClassDiagram {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Class(c)) => c,
        _ => panic!("not a class diagram: {src:?}"),
    }
}

#[test]
fn classes_members_stereotypes_namespaces_and_relations() {
    let c = cls(
        "classDiagram\n\
         direction LR\n\
         namespace core {\n\
           class Runtime~S~ {\n\
             <<struct>>\n\
             +S state\n\
             +Scene motion\n\
             +frame(dt: f64)\n\
             +update(f)\n\
           }\n\
           class El {\n\
             +key(k)\n\
             +child(el)\n\
           }\n\
         }\n\
         Runtime \"1\" *-- \"*\" El : builds\n\
         Widget <|.. Button : implements\n\
         style Runtime fill:#dcf5dc",
    );
    assert_eq!(c.dir, Dir::Right);
    assert_eq!(c.namespaces.len(), 1);
    assert_eq!(c.namespaces[0].title, "core");
    let rt = c.classes.iter().find(|n| n.id == "Runtime").unwrap();
    assert_eq!(rt.label, "Runtime<S>");
    assert_eq!(rt.namespace, Some(0));
    assert_eq!(c.classes.iter().find(|n| n.id == "Widget").unwrap().namespace, None);
    assert_eq!(rt.stereo.as_deref(), Some("struct"));
    assert_eq!(rt.fields.len(), 2);
    assert_eq!(rt.methods.len(), 2);
    assert!(rt.style.fill.is_some());
    assert_eq!(c.edges.len(), 2);
    assert_eq!(c.edges[0].start, Head::DiamondFilled);
    assert_eq!(c.edges[1].start, Head::OpenTriangle);
    assert_eq!(c.edges[0].label.as_deref(), Some("1 · builds · *"));
    assert_eq!(c.edges[1].label.as_deref(), Some("implements"));
    let paint = DiagramStyle::neutral(true);
    assert!(draw(&c, &paint, None).is_some());
}

#[test]
fn only_sources_where_nothing_reads_are_rejected() {
    for src in ["classDiagram", "classDiagram\n}", "classDiagram\njust garbage words here"] {
        assert!(crate::parse(src).is_none(), "{src:?}");
    }
}

#[test]
fn a_statement_that_does_not_read_is_skipped_with_its_body() {
    let c = cls("classDiagram\nclass Open {\n  +x");
    assert_eq!(c.classes[0].fields, ["+x"], "an open class body closes at the end");
    let c = cls("classDiagram\njust garbage words here\nclass Bad<<x {\n  +y\n}\nA --> B");
    let ids: Vec<&str> = c.classes.iter().map(|k| k.id.as_str()).collect();
    assert_eq!((ids, c.edges.len()), (vec!["A", "B"], 1));
}

// classDiagram.jison bqstring: a name in backticks is one word. Its `--` was taken for the relation and the arrow was lost.
#[test]
fn a_name_in_backticks_may_hold_what_looks_like_a_relation() {
    let c = cls("classDiagram\n  class `Left -- Right`\n  class Target\n  `Left -- Right` --> Target\n  Target \"a ` b\" --> `Left -- Right`");
    let ids: Vec<&str> = c.classes.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(ids, ["Left -- Right", "Target"]);
    assert_eq!(c.edges.iter().map(|e| (e.from, e.to, e.end)).collect::<Vec<_>>(), [(0, 1, Head::Arrow), (1, 0, Head::Arrow)]);
}

#[test]
fn every_prefix_draws_or_falls_back_without_panicking() {
    crate::tests::assert_prefixes_never_panic(
        "classDiagram\n  class A {\n    +i32 x\n    +run()\n  }\n  A --> B : calls",
        false,
    );
}

// classDiagram.jison `note "text"` and `note for Class "text"`: classDb.ts draws each as a note, the second joined to
// its class by a dotted line (Mermaid's documentation). They were read and left out, so the words never showed.
#[test]
fn notes_are_drawn_beside_the_diagram_and_their_class() {
    let s = crate::scene(
        "classDiagram\n    note \"This is a general note\"\n    note for MyClass \"This is a note for a class\"\n    class MyClass{\n    }",
        &DiagramStyle::neutral(false),
        None,
    )
    .unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["This is a general note", "This is a note for a class", "MyClass"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    let strokes = |src: &str| {
        let s = crate::scene(src, &DiagramStyle::neutral(false), None).unwrap();
        s.ops.iter().filter(|o| matches!(o, crate::canvas::Op::Stroke { .. })).count()
    };
    let (alone, joined) = (strokes("classDiagram\n    note \"Words\"\n    class Mine"), strokes("classDiagram\n    note for Mine \"Words\"\n    class Mine"));
    assert!(joined > alone, "a dotted line joins a note to its class: {joined} strokes, {alone} without one");
}

#[test]
fn a_note_finds_its_class_wherever_the_class_is_declared() {
    let c = cls("classDiagram\n    note for Later \"before\"\n    note for Nobody \"alone\"\n    note \"general\"\n    class Later\n    note for Later unquoted");
    let notes: Vec<(&str, Option<&str>)> = c.notes.iter().map(|n| (n.text.as_str(), n.class.map(|i| c.classes[i].id.as_str()))).collect();
    assert_eq!(notes, [("before", Some("Later")), ("alone", None), ("general", None)], "an unquoted note does not read");
}

// classTypes.ts ClassMember: generics nest (common.ts parseGenericTypes pairs the outermost tildes first), a method's
// return type follows ` : `, and a closing `$` or `*` is the member's classifier (underlined or italic), not a word of it.
// `List~List~int~~` drew as `List<List>int<>` and the classifiers were shown as written.
#[test]
fn members_read_as_mermaids_class_member_shows_them() {
    let c = cls("classDiagram\n\
        class Square~Shape~{\n\
            int id\n\
            List~int~ position\n\
            setPoints(List~int~ points)\n\
            getPoints() List~int~\n\
        }\n\
        Square : +getDistanceMatrix() List~List~int~~\n\
        Square : someAbstractMethod()*\n\
        Square : someStaticMethod() String$\n\
        Square : String someField$\n\
        Square : -Map~K, V~ table");
    let sq = &c.classes[0];
    assert_eq!(sq.label, "Square<Shape>");
    assert_eq!(sq.fields, ["int id", "List<int> position", "String someField", "-Map<K, V> table"]);
    assert_eq!(
        sq.methods,
        ["setPoints(List<int> points)", "getPoints() : List<int>", "+getDistanceMatrix() : List<List<int>>", "someAbstractMethod()", "someStaticMethod() : String"]
    );
}

#[test]
fn an_abstract_member_is_italic_and_a_static_one_underlined() {
    let s = crate::scene("classDiagram\nclass Shape{\n  someAbstractMethod()*\n  int count$\n  plain()\n}", &DiagramStyle::neutral(false), None).unwrap();
    let span = |t: &str| s.labels.iter().find(|l| l.text == t).unwrap_or_else(|| panic!("{t}")).spans.clone();
    assert!(span("someAbstractMethod()").iter().any(|sp| sp.italic && sp.end as usize == "someAbstractMethod()".len()));
    assert!(span("int count").iter().any(|sp| sp.underline.is_some()));
    assert!(span("plain()").is_empty());
}

// classDiagram.jison: a relation is an optional relation type, `--` or `..`, and an optional relation type, each type
// any of `<|`, `|>`, `*`, `o`, `<`, `>` and `()` (the lollipop interface). Mermaid's documentation draws
// `Animal <|--|> Zebra` and `bar ()-- foo`; neither read here, so both diagrams stayed source.
#[test]
fn a_relation_takes_any_type_at_either_end_and_the_lollipop() {
    let ends = |src: &str| -> Vec<(String, Head, Line, Head, String)> {
        let c = cls(src);
        c.edges.iter().map(|e| (c.classes[e.from].id.clone(), e.start, e.line, e.end, c.classes[e.to].id.clone())).collect()
    };
    let e = |a: &str, s, l, t, b: &str| (a.to_owned(), s, l, t, b.to_owned());
    assert_eq!(ends("classDiagram\n    Animal <|--|> Zebra"), [e("Animal", Head::OpenTriangle, Line::Solid, Head::OpenTriangle, "Zebra")]);
    assert_eq!(ends("classDiagram\n  bar ()-- foo"), [e("bar", Head::Circle, Line::Solid, Head::None, "foo")]);
    assert_eq!(
        ends("classDiagram\n  A *..o B\n  C --() D\n  E o--* F\n  G <..> H"),
        [
            e("A", Head::DiamondFilled, Line::Dotted, Head::DiamondOpen, "B"),
            e("C", Head::None, Line::Solid, Head::Circle, "D"),
            e("E", Head::DiamondOpen, Line::Solid, Head::DiamondFilled, "F"),
            e("G", Head::Arrow, Line::Dotted, Head::Arrow, "H"),
        ]
    );
}

// classDiagram.jison BQUOTE_STR: a class name in backticks may hold spaces and signs (Mermaid's documentation
// writes `Animal Class!`); it did not read, so the diagram stayed source.
#[test]
fn a_class_name_in_backticks_may_hold_spaces_and_signs() {
    let c = cls("classDiagram\n    class `Animal Class!`\n    class `Car Class`\n    `Animal Class!` --> `Car Class`\n    `Car Class` : +int wheels");
    let names: Vec<(&str, &str)> = c.classes.iter().map(|k| (k.id.as_str(), k.label.as_str())).collect();
    assert_eq!(names, [("Animal Class!", "Animal Class!"), ("Car Class", "Car Class")]);
    assert_eq!((c.edges.len(), c.edges[0].end), (1, Head::Arrow));
    assert_eq!(c.classes[1].fields, ["+int wheels"]);
}

#[test]
fn a_generic_class_reads_at_every_letter_of_its_name() {
    let src = "classDiagram\nclass Runtime~S~";
    for end in "classDiagram\n".len()..=src.len() {
        let _ = crate::parse(&src[..end]);
    }
    assert_eq!(cls(src).classes[0].label, "Runtime<S>");
}

use super::*;

fn arch(src: &str) -> Architecture {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Architecture(a)) => a,
        _ => panic!("not an architecture diagram: {src:?}"),
    }
}

/// Mermaid's documentation example (docs/syntax/architecture.md).
const API: &str = "architecture-beta\n    group api(cloud)[API]\n\n    service db(database)[Database] in api\n    service disk1(disk)[Storage] in api\n    service disk2(disk)[Storage] in api\n    service server(server)[Server] in api\n\n    db:L -- R:server\n    disk1:T -- B:server\n    disk2:T -- B:db\n";

#[test]
fn reads_groups_services_junctions_and_edges() {
    let a = arch(API);
    assert_eq!(a.groups.len(), 1);
    assert_eq!(a.groups[0].icon.as_deref(), Some("cloud"));
    assert_eq!(a.nodes.iter().map(|n| (n.id.as_str(), n.parent)).collect::<Vec<_>>(), [("db", Some(0)), ("disk1", Some(0)), ("disk2", Some(0)), ("server", Some(0))]);
    assert_eq!(a.nodes[0].icon, Icon::Named("database".into()));
    assert_eq!(a.edges[0].dirs, [Dir::L, Dir::R]);
    let a = arch("architecture-beta\n  title Edges\n  group g1[\"One\"]\n  group g2['Two'] in g1\n  service a \"Text\"[A] in g1\n  service b(logos:aws)[B] in g2\n  junction j\n  a:R <-[Calls]-> L:j\n  j:B --> T:b\n  a{group}:B -- T:b{group}\n  align row a j");
    assert_eq!(a.title.as_deref(), Some("Edges"));
    assert_eq!((a.groups[1].title.as_deref(), a.groups[1].parent), (Some("Two"), Some(0)));
    assert_eq!(a.nodes[0].icon, Icon::Text("Text".into()));
    assert!(a.nodes[2].junction);
    assert_eq!((a.edges[0].into, a.edges[0].title.as_deref()), ([true, true], Some("Calls")));
    assert_eq!(a.edges[1].into, [false, true]);
    assert_eq!(a.edges[2].group, [true, true]);
}

#[test]
fn statements_architecture_db_refuses_are_named_and_the_rest_draws() {
    // An edge to an id not made yet, a parent that is not a group, a reused id, a `{group}` end
    // inside one group, a bad side and an alignment of one: each is refused on its own.
    for bad in ["a:R -- L:later", "service c in a", "service a", "group g\nservice x in g\nservice y in g\nx{group}:R -- L:y", "a:X -- L:b", "align row a"] {
        let src = format!("architecture-beta\nservice a\nservice b\n{bad}\nservice later");
        let reason = crate::unreadable_reason(&src);
        assert!(reason.is_none(), "it still draws: {bad} {reason:?}");
        let mut rejected = None;
        let lines: Vec<&str> = src.lines().skip(1).collect();
        assert!(parse(&lines, &mut rejected).is_some());
        assert!(matches!(rejected, Some(Rejected::Statement(_))), "{bad}");
    }
    assert!(crate::parse("architecture-beta\ngroup only").is_none(), "nothing to draw without a service");
}

#[test]
fn each_edge_puts_its_far_end_where_its_sides_say() {
    let a = arch(API);
    let cells = grid(&a);
    let at = |id: &str| cells[a.nodes.iter().position(|n| n.id == id).unwrap()];
    // db:L -- R:server: server left of db; disk1:T -- B:server: disk1 under server.
    assert_eq!(at("server").0 + 1, at("db").0);
    assert_eq!(at("server").1, at("db").1);
    assert_eq!((at("disk1").0, at("disk1").1), (at("server").0, at("server").1 + 1));
    assert_eq!((at("disk2").0, at("disk2").1), (at("db").0, at("db").1 + 1));
    // Two ends that would share a cell: the later goes further the same way; a bend goes across and down.
    let a = arch("architecture-beta\nservice a\nservice b\nservice c\nservice d\nservice e\na:R -- L:b\na:R -- L:c\nb:B -- L:d\nservice lone");
    let cells = grid(&a);
    assert_eq!(cells[0], (0, 0));
    let mut seen = std::collections::HashSet::new();
    assert!(cells.iter().all(|c| seen.insert(*c)), "no two in one cell: {cells:?}");
    assert_eq!(shift(Dir::B, Dir::L), (1, 1), "out of the bottom, in at the left: right and below");
    assert_eq!(shift(Dir::R, Dir::T), (1, 1));
    assert_eq!(shift(Dir::L, Dir::L), (-1, 0), "the same side on both ends: the first end's way, as Mermaid's shift");
    assert!(cells[5].0 > cells[..4].iter().map(|c| c.0).max().unwrap(), "an unconnected part goes right of the last");
}

#[test]
fn draws_icons_frames_titles_and_arrowheads() {
    let paint = DiagramStyle::neutral(false);
    let s = crate::scene(API, &paint, None).unwrap();
    let texts: Vec<&str> = s.labels.iter().map(|l| l.text.as_str()).collect();
    for t in ["API", "Database", "Server", "Storage"] {
        assert!(texts.contains(&t), "{t} in {texts:?}");
    }
    let s = crate::scene("architecture-beta\nservice a(cloud)[A]\nservice b(logos:aws)[B]\na:R --> L:b", &paint, None).unwrap();
    assert!(s.labels.iter().any(|l| l.text == "?"), "an icon Mermaid would need registered draws its ?");
    let arrows = s.ops.iter().filter(|o| matches!(o, crate::canvas::Op::Fill(p, _) if p.len() == 3)).count();
    assert_eq!(arrows, 1);
    let big = format!("architecture-beta\n{}", (0..=MAX_ITEMS).map(|i| format!("service s{i}\n")).collect::<String>());
    assert_eq!(crate::unreadable_reason(&big).map(|r| r.ends_with("too big to draw here")), Some(true));
    crate::tests::assert_prefixes_never_panic(API, true);
}

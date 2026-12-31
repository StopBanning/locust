use super::*;
use crate::DiagramStyle;

fn seq(src: &str) -> Sequence {
    match crate::parse(src).map(|p| p.diagram) {
        Some(crate::Diagram::Sequence(s)) => s,
        _ => panic!("not a sequence diagram: {src:?}"),
    }
}

#[test]
fn participants_messages_and_activation() {
    let s = seq(
        "sequenceDiagram\n  autonumber\n  actor U as User\n  participant A as API server\n  U->>+A: GET /items\n  A-->>-U: 200 OK\n  A->B: plain\n  B-->A: dotted\n  A-xB: lost\n  B--)A: async\n  A<<->>B: both\n  A->>A: think",
    );
    assert!(s.autonumber);
    let names: Vec<(&str, &str, Kind)> = s.participants.iter().map(|p| (p.id.as_str(), p.label.as_str(), p.kind)).collect();
    assert_eq!(names, [("U", "User", Kind::Actor), ("A", "API server", Kind::Box), ("B", "B", Kind::Box)]);
    let msgs: Vec<&Message> = s.events.iter().filter_map(|e| if let Event::Message(m) = e { Some(m) } else { None }).collect();
    assert_eq!((msgs[0].from, msgs[0].to, msgs[0].text.as_str(), msgs[0].activate), (0, 1, "GET /items", true));
    assert_eq!((msgs[1].dotted, msgs[1].tip, msgs[1].deactivate), (true, Tip::Filled, true));
    assert_eq!((msgs[2].dotted, msgs[2].tip), (false, Tip::None));
    assert_eq!((msgs[3].dotted, msgs[3].tip), (true, Tip::None));
    assert_eq!(msgs[4].tip, Tip::Cross);
    assert_eq!((msgs[5].dotted, msgs[5].tip), (true, Tip::Open));
    assert!(msgs[6].both);
    assert_eq!((msgs[7].from, msgs[7].to), (1, 1));
}

#[test]
fn notes_frames_boxes_and_explicit_activation() {
    let s = seq(
        "sequenceDiagram\n\
         title Frame commit\n\
         box rgb(30, 60, 90) Desk\n\
           participant web-app\n\
         end\n\
         box Storage\n\
           participant db\n\
         end\n\
         Note right of web-app: thinks\n\
         note over web-app,db: shared<br>two lines\n\
         loop Every minute\n\
           web-app->>db: ping\n\
         end\n\
         alt ok\n\
           activate db\n\
           db-->>web-app: rows\n\
           deactivate db\n\
         else error\n\
           db-->>web-app: 500\n\
         end\n\
         rect rgb(40, 80, 60)\n\
           opt maybe\n\
             web-app->db: x\n\
           end\n\
         end",
    );
    assert_eq!(s.title.as_deref(), Some("Frame commit"));
    assert_eq!(s.boxes.len(), 2);
    assert_eq!(s.boxes[0].title, "Desk");
    assert!(s.boxes[0].color.is_some());
    assert_eq!(s.participants[0].group, Some(0));
    assert_eq!(s.participants[1].group, Some(1));
    assert_eq!(s.participants[0].id, "web-app", "dashes in names");
    assert!(matches!(s.events[0], Event::Note(NotePos::Right(0), ref t) if t == "thinks"));
    assert!(matches!(s.events[1], Event::Note(NotePos::Over(0, 1), ref t) if t == "shared\ntwo lines"));
    assert!(matches!(s.events[2], Event::Open { kind: Some(ref k), ref label, .. } if k == "loop" && label == "Every minute"));
    assert!(s.events.iter().any(|e| matches!(e, Event::Else(l) if l == "error")));
    assert!(s.events.iter().any(|e| matches!(e, Event::Activate(1))));
    assert!(s.events.iter().any(|e| matches!(e, Event::Deactivate(1))));
    assert!(s.events.iter().any(|e| matches!(e, Event::Open { kind: None, fill: Some(_), .. })));
    assert_eq!(s.events.iter().filter(|e| matches!(e, Event::End)).count(), 4);
    assert!(draw(&s, &DiagramStyle::neutral(true)).is_some());
}

#[test]
fn only_sources_where_nothing_reads_are_rejected() {
    for src in ["sequenceDiagram", "sequenceDiagram\nA something B", "sequenceDiagram\n->>B: no sender\nend\nelse x"] {
        assert!(crate::parse(src).is_none(), "{src:?}");
    }
}

#[test]
fn a_line_that_does_not_read_is_skipped() {
    let msgs = |src: &str| seq(src).events.iter().filter(|e| matches!(e, Event::Message(_))).count();
    for src in [
        "sequenceDiagram\nA something B\nA->>B: hi",
        "sequenceDiagram\n->>B: no sender\nA->>B: hi",
        "sequenceDiagram\nA->>: no receiver\nA->>B: hi",
        "sequenceDiagram\nend\nelse x\nA->>B: hi",
        "sequenceDiagram\nNote sideways of A: x\nNote over A no colon\nA->>B: hi",
    ] {
        assert_eq!(msgs(src), 1, "{src:?}");
        assert_eq!(seq(src).participants.len(), 2, "a line that fails adds no participants: {src:?}");
    }
    let s = seq("sequenceDiagram\nloop unclosed\n  A->>B: hi\nbox unclosed\n  participant C");
    assert!(matches!(s.events.last(), Some(Event::End)), "an open frame closes at the end");
    assert_eq!(s.participants[2].group, Some(0));
    let s = seq("sequenceDiagram\nparticipant A@{ \"type\": \"database\" }\nA->>B: hi");
    assert_eq!(s.participants[0].label, "A");
}

#[test]
fn participant_types_draw_their_own_heads() {
    let src = "sequenceDiagram\n  participant W@{ \"type\": \"boundary\" }\n  participant C@{ \"type\" : \"control\" }\n  participant E@{ \"type\": \"entity\" }\n  participant D@{ \"type\": \"database\" }\n  participant L@{ \"type\": \"collections\" }\n  participant Q@{ \"type\": \"queue\" }\n  participant P@{ \"type\": \"mystery\" }\n  W->>C: a\n  C->>E: b\n  E->>D: c\n  D->>L: d\n  L->>Q: e\n  Q->>P: f";
    let s = seq(src);
    let kinds: Vec<Kind> = s.participants.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [Kind::Boundary, Kind::Control, Kind::Entity, Kind::Database, Kind::Collections, Kind::Queue, Kind::Box]);
    assert!(draw(&s, &DiagramStyle::neutral(false)).is_some());
    let scene = draw(&s, &DiagramStyle::neutral(false)).unwrap();
    let box_head = scene.pieces.iter().find(|p| p.key == "n:p6").unwrap();
    let geometry = |head: &crate::parts::Piece| {
        let mut svg = String::new();
        head.shape.append_svg(&mut svg, [0.0; 2], head.size, 100_000).unwrap();
        (svg.matches("<polygon ").count(), svg.matches("<polyline ").count())
    };
    for i in 0..6 {
        let head = scene.pieces.iter().find(|p| p.key == format!("n:p{i}")).unwrap();
        assert_ne!(geometry(head), geometry(box_head), "{:?} has its own outline and marks", kinds[i]);
    }
}

#[test]
fn create_destroy_and_numbering() {
    let s = seq(
        "sequenceDiagram\n  autonumber 10 5\n  A->>B: hello\n  create participant C\n  B->>C: make\n  destroy C\n  C-->>B: bye\n  autonumber off\n  A->>B: quiet",
    );
    let has = |f: &dyn Fn(&Event) -> bool| s.events.iter().any(f);
    assert!(has(&|e| matches!(e, Event::Number(Some((10, 5))))));
    assert!(has(&|e| matches!(e, Event::Number(None))));
    assert!(has(&|e| matches!(e, Event::Create(2))));
    assert!(has(&|e| matches!(e, Event::Destroy(2))));
    let paint = DiagramStyle::neutral(false);
    let scene = draw(&s, &paint).unwrap();
    let both = crate::scene("sequenceDiagram\n  A->>B: hello\n  B->>C: make\n  C-->>B: bye\n  A->>B: quiet", &paint, None).unwrap();
    assert!(scene.size[1] > both.size[1], "the created head takes room of its own");
    let badges: Vec<_> = scene.labels.iter().filter(|l| l.text.parse::<u32>().is_ok()).map(|l| l.text.as_str()).collect();
    assert_eq!(badges, ["10", "15", "20"], "the fourth message is unnumbered");
    let bottom = |key| scene.pieces.iter().any(|p| p.key == key);
    assert!(bottom("n:p0.end") && bottom("n:p1.end") && !bottom("n:p2.end"));
    let cross = scene.ops.iter().filter(|op| matches!(op,
        crate::canvas::Op::Stroke { points, closed: false, width, .. } if *width == 2.0
            && points.len() == 2 && (points[1][0] - points[0][0]).abs() == 14.0
            && (points[1][1] - points[0][1]).abs() == 14.0)).count();
    assert_eq!(cross, 2, "the destroyed lifeline ends in an X");
    assert!(crate::parse("sequenceDiagram\n  autonumber many\n  A->>B: hi").is_some(), "an autonumber it can't read is skipped");
}

#[test]
fn nesting_past_the_bound_still_rejects() {
    let deep = "loop x\n".repeat(crate::MAX_DEPTH + 1);
    assert!(crate::parse(&format!("sequenceDiagram\n{deep}A->>B: hi")).is_none());
}

#[test]
fn every_prefix_draws_or_falls_back_without_panicking() {
    crate::tests::assert_prefixes_never_panic(
        "sequenceDiagram\n  autonumber\n  actor U as User\n  U->>+A: hi\n  loop retry\n    A->>B: call\n    B--xA: fail\n  end\n  Note left of U: waits\n  A-->>-U: done",
        true,
    );
}

#[test]
fn long_messages_widen_their_gap() {
    let paint = DiagramStyle::neutral(false);
    let narrow = crate::scene("sequenceDiagram\nA->>B: hi", &paint, None).unwrap();
    let wide = crate::scene("sequenceDiagram\nA->>B: a much longer message that needs room", &paint, None).unwrap();
    assert!(wide.size[0] > narrow.size[0] + 100.0, "{:?} vs {:?}", wide.size, narrow.size);
}

#[test]
fn compact_sequence_statements_draw_in_written_order_and_keep_frames() {
    let line = "autonumber; participant A; participant B; alt allowed; A->>+B: One; B-->>-A: Two; else refused; A->>B: Three; end";
    let multi = seq(&format!("sequenceDiagram\n{line}"));
    let inline = seq(&format!("sequenceDiagram;{line}"));
    assert_eq!(format!("{inline:?}"), format!("{multi:?}"));
    assert!(matches!(inline.events.as_slice(), [
        Event::Number(Some((1, 1))), Event::Open { kind: Some(kind), label, .. },
        Event::Message(one), Event::Message(two), Event::Else(other), Event::Message(three), Event::End
    ] if kind == "alt" && label == "allowed" && other == "refused"
        && one.text == "One" && one.activate && two.text == "Two" && two.deactivate
        && three.text == "Three"), "{inline:?}");
    assert!(draw(&inline, &DiagramStyle::neutral(false)).is_some());
}

#[test]
fn compact_sequence_does_not_split_quotes_escapes_entities_or_payloads() {
    let s = seq(concat!(
        r#"sequenceDiagram; participant B@{ "type":"database", "note":"a;b" }; A->>B: {"message":"semi; \"still\"; here","tags":[1,2]};"#,
        "\n",
        r#"Note over A,B: 'don't; split'; B-->>A: do\;not#59; split; A->>B: don't split words; B->>A: done; %% A->>B: ignored"#,
    ));
    assert_eq!(s.participants[0].kind, Kind::Database);
    let labels: Vec<_> = s.events.iter().filter_map(|event| match event {
        Event::Message(m) => Some(m.text.as_str()),
        Event::Note(_, text) => Some(text.as_str()),
        _ => None,
    }).collect();
    assert_eq!(labels, [
        r#"{"message":"semi; \"still\"; here","tags":[1,2]}"#,
        "'don't; split'", r"do\;not; split", "don't split words", "done",
    ]);
}

#[test]
fn compact_sequence_still_honors_the_existing_event_limit() {
    let near = format!("sequenceDiagram;{}", "A->>B: x;".repeat(MAX_ITEMS));
    let over = format!("{near}A->>B: y;");
    assert!(crate::supported(&near));
    assert!(!crate::supported(&over));
}

#[test]
fn an_unmatched_delimiter_keeps_the_next_message_and_drops_the_trailing_separator() {
    for text in ["a 5\" nail", "`unfinished code", "(unfinished", "[unfinished", "{unfinished"] {
        let s = seq(&format!("sequenceDiagram\nA->>B: {text}; B->>A: ok;"));
        let messages: Vec<_> = s.events.iter().filter_map(|event| match event {
            Event::Message(m) => Some(m.text.as_str()),
            _ => None,
        }).collect();
        assert_eq!(messages, [text, "ok"], "{text}");
        let only = seq(&format!("sequenceDiagram\nA->>B: {text};"));
        assert!(matches!(only.events.as_slice(), [Event::Message(m)] if m.text == text), "{text}");
    }
}

#[test]
fn apostrophes_in_contractions_possessives_and_elisions_do_not_start_a_span() {
    for text in ["it's", "the users' list", "'tis"] {
        let s = seq(&format!("sequenceDiagram\nA->>B: {text}; B->>A: ok"));
        assert!(matches!(
            s.events.as_slice(), [Event::Message(first), Event::Message(second)]
                if first.text == text && second.text == "ok"
        ), "{text}: {s:?}");
    }
    assert_eq!(sequence_statements("'tis; ok"), ["'tis", "ok"]);
    assert_eq!(sequence_statements("the users' list;"), ["the users' list"]);
}

#[test]
fn a_possessive_cannot_take_the_next_quoted_message() {
    assert_eq!(
        sequence_statements("A->>B: the users' list; B->>A: 'a;b'"),
        ["A->>B: the users' list", "B->>A: 'a;b'"],
    );
}

#[test]
fn matched_pairs_keep_protecting_their_text_inside_an_unmatched_delimiter() {
    let line = r#"A->>B: ( unfinished ["a;b";c] and `d;e`; B->>A: ok; %% C->>D: ignored"#;
    assert_eq!(sequence_statements(line), [
        r#"A->>B: ( unfinished ["a;b";c] and `d;e`"#,
        "B->>A: ok",
    ]);
    assert_eq!(
        sequence_statements("A->>B: (unfinished [ with semicolon; still inside); B->>A: ok"),
        ["A->>B: (unfinished [ with semicolon; still inside)", "B->>A: ok"],
    );
}

// sequenceDb.ts addActor: the metadata's type decides the head (an `actor` too), the name after `as` beside the metadata
// is the label, and without it the metadata's "alias" is. Mermaid's documentation shows each; the label after the
// metadata was read as part of it and lost, so the head showed the bare id.
#[test]
fn a_participants_metadata_and_its_alias_both_read() {
    let s = seq("sequenceDiagram\n\
        participant API@{ \"type\": \"boundary\" } as Public API\n\
        actor DB@{ \"type\": \"database\" } as User Database\n\
        participant Svc@{ \"type\": \"control\", \"alias\": \"Auth Service\" }\n\
        participant Ext@{ \"type\": \"queue\", \"alias\": \"Internal\" } as External\n\
        API->>Svc: Authenticate\n\
        Svc->>DB: Query user\n\
        Svc->>Ext: Notify");
    let names: Vec<(&str, &str, Kind)> = s.participants.iter().map(|p| (p.id.as_str(), p.label.as_str(), p.kind)).collect();
    assert_eq!(
        names,
        [
            ("API", "Public API", Kind::Boundary),
            ("DB", "User Database", Kind::Database),
            ("Svc", "Auth Service", Kind::Control),
            ("Ext", "External", Kind::Queue),
        ]
    );
}

#[test]
fn a_message_to_oneself_takes_a_number() {
    let s = seq("sequenceDiagram\n  autonumber\n  A->>B: ask\n  B->>B: think\n  B->>A: answer");
    let scene = draw(&s, &DiagramStyle::neutral(false)).unwrap();
    let numbers: Vec<&str> = scene.labels.iter().map(|l| l.text.as_str()).filter(|t| t.parse::<u32>().is_ok()).collect();
    assert_eq!(numbers, ["1", "2", "3"]);
}

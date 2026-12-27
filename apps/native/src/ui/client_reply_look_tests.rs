//! One layout for every reply, and each client's own colours in it (KNOWN-DIFFERENCES, 27 Dec 2026): Antigravity's app
//! draws code words in a soft blue and a file with its language's icon; Claude's leaves both in the words' own ink.
use super::*;

const FILE: &str = "file:///Users/person/app/src/wire.rs#L8";
const SAID: &str = "Look at `total` in [wire.rs](file:///Users/person/app/src/wire.rs#L8) first.";

/// How far apart two solid colours are for a reader, by WCAG's formula (`Color` is linear light).
fn apart(a: Color, b: Color) -> f32 {
    let light = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (hi, lo) = (light(a).max(light(b)), light(a).min(light(b)));
    (hi + 0.05) / (lo + 0.05)
}

/// The window's state, the client that wrote the reply, dark, and whether it is an answer in a room.
type Drawn = (State, &'static str, bool, bool);

fn draw(runtime: &'static str, dark: bool, room: bool) -> Box<rune::Runtime<Drawn>> {
    let mut rt = Box::new(rune::Runtime::new(
        (State::default(), runtime, dark, room),
        |(s, runtime, dark, room), _| {
            let p = Palette::new(*dark).for_client(runtime);
            if *room {
                let record = crate::room_screen::RoomAnswerRecord { meta: None, items: Vec::new().into(), pieces: Vec::new(), running: false };
                let side = crate::beside::BesideFiles::drawn_room(s, "room", "post", "member", "mission", &record);
                crate::reply_actions::reply_beside(s, SAID, false, &p, &side)
            } else {
                crate::reply_actions::reply(s, SAID, false, &p)
            }
        },
        (720.0, 400.0),
        rune::Env::new(dark, 1.0),
    ));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn paints<S: 'static>(rt: &rune::Runtime<S>, within: [f32; 4], ink: Color) -> bool {
    rt.instances.iter().any(|i| {
        i.params[1] == rune::render::KIND_GLYPH
            && i.rect[1] >= within[1] && i.rect[1] < within[1] + within[3]
            && i.rect[0] >= within[0] && i.rect[0] < within[0] + within[2]
            && [ink.premul(1.0), ink.premul_srgb(1.0)].iter().any(|c| c.iter().zip(i.fill).all(|(c, f)| (c - f).abs() < 2e-3))
    })
}

fn icons(rt: &rune::Runtime<Drawn>) -> usize {
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_IMAGE && i.rect[2] == 14.0).count()
}

fn opens(rt: &rune::Runtime<Drawn>) -> bool {
    rt.elements().iter().any(|e| e.role == "link" && e.key.as_deref() == Some(FILE))
}

#[test]
fn only_antigravity_colours_its_code_words_and_they_read_easily_on_the_page() {
    for dark in [true, false] {
        let p = Palette::new(dark);
        for client in ["claude", "codex", "cursor", "opencode", "apple", ""] {
            let own = p.for_client(client);
            assert_eq!((own.code, own.names_files), (p.text, false), "{client:?}, dark={dark}");
        }
        let own = p.for_client("antigravity");
        assert!(own.names_files && own.code != p.text, "dark={dark}");
        assert_eq!(own.text, p.text, "the sentences keep their ink, dark={dark}");
        assert!(own.code != crate::look::tokens(dark).color("blue-text"), "softer than a link's blue, dark={dark}");
        assert_eq!(own.for_client("claude").code, p.text, "the next client's reply starts clean, dark={dark}");
        for ground in [p.bg, p.raised] {
            assert!(apart(own.code, ground) >= 4.5, "{} to one, dark={dark}", apart(own.code, ground));
        }
    }
}

#[test]
fn a_file_named_by_antigravity_has_its_icon_and_opens_and_claudes_stays_words() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let blue = Palette::new(dark).for_client("antigravity").code;
        let rt = draw("antigravity", dark, false);
        assert_eq!((icons(&rt), opens(&rt)), (1, true), "Antigravity, dark={dark}");
        assert!(paints(&rt, [0.0, 0.0, 720.0, 400.0], blue), "Antigravity's blue, dark={dark}");
        for client in ["claude", "codex"] {
            let rt = draw(client, dark, false);
            assert_eq!((icons(&rt), opens(&rt)), (0, false), "{client}, dark={dark}");
            assert!(!paints(&rt, [0.0, 0.0, 720.0, 400.0], blue), "{client} has no blue, dark={dark}");
        }
        // A room has no file of its own to open, so a name there is never drawn as a link (RoomScreen.tsx:1308-1315).
        let rt = draw("antigravity", dark, true);
        assert_eq!((icons(&rt), opens(&rt)), (1, false), "Antigravity in a room, dark={dark}");
    }
}

#[test]
fn each_reply_keeps_the_colours_of_the_client_that_wrote_it_after_a_switch() {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    let pane = s.ledger.as_mut().unwrap();
    let said = |id: &str, text: &str| ledger::Item::Assistant { item_id: id.into(), text: text.into(), r#final: true };
    pane.items = vec![
        ledger::Item::User(ASK.into()), said("one", "Claude names `alpha` here."),
        ledger::Item::User(NEXT.into()), said("two", "Antigravity names `beta` here."),
        ledger::Item::User("And now?".into()), said("three", "Claude names `gamma` here."),
    ];
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    pane.snapshot.turn_metas = [("one", "claude"), ("two", "antigravity"), ("three", "claude")]
        .map(|(id, runtime)| ledger::Metadata { mission_id: id.into(), runtime: runtime.into(), ..Default::default() }).into();
    s.flight = None;
    let mut rt = Box::new(rune::Runtime::new(s, |s, cx| crate::view(s, cx), (1280.0, 1400.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt.frame(0.016);
    let blue = Palette::new(true).for_client("antigravity").code;
    let line = |start: &str| rt.elements().into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(start))).unwrap_or_else(|| panic!("no {start:?}")).rect;
    let mut found = Vec::new();
    for e in rt.elements().into_iter().filter(|e| !e.exiting) {
        if let Some(name) = e.text.as_deref().filter(|t| t.ends_with("here.")).and_then(|t| ["alpha", "beta", "gamma"].into_iter().find(|n| t.contains(n))) {
            found.push((name, paints(&rt, e.rect, blue)));
        }
    }
    found.dedup();
    assert_eq!(found, [("alpha", false), ("beta", true), ("gamma", false)]);
    assert!(line("Claude names")[1] < line("Antigravity names")[1]);
}

#[test]
fn pressing_a_file_named_by_antigravity_opens_that_file() {
    let dir = std::env::temp_dir().join(format!("client-reply-look-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wire.rs");
    std::fs::write(&path, "fn total() {}\n").unwrap();
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    let pane = s.ledger.as_mut().unwrap();
    pane.header.folder = Some(dir.to_string_lossy().into_owned());
    pane.items = vec![ledger::Item::User(ASK.into()), ledger::Item::Assistant {
        item_id: "one".into(), text: format!("It is in [wire.rs](file://{}).", path.display()), r#final: true,
    }];
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    pane.snapshot.turn_metas = vec![ledger::Metadata { mission_id: "one".into(), runtime: "antigravity".into(), ..Default::default() }];
    s.flight = None;
    let mut rt = Box::new(rune::Runtime::new(s, |s, cx| crate::view(s, cx), (1280.0, 1000.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt.frame(0.016);
    let link = rt.elements().into_iter().find(|e| e.role == "link" && e.key.as_deref().is_some_and(|k| k.ends_with("wire.rs")))
        .expect("the file name is a link");
    let at = (link.rect[0] + link.rect[2] / 2.0, link.rect[1] + link.rect[3] / 2.0);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.016);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.016);
    rt.update(|s, _| crate::reply_actions::wait_for_file_open_test(s));
    let view = rt.state.file_view.as_ref().expect("the file opened");
    assert!(view.0.path.ends_with("wire.rs"), "{}", view.0.path);
    assert_eq!(view.1.as_deref(), Ok("fn total() {}\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

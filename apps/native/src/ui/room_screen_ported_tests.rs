//! RoomScreen.tsx ported from Electron (main 3f8b2e0b2), the 11 rows of the redraw audit's RoomScreen: the header (the
//! name that renames in place, its members, the side-by-side icon button), the empty room's note, your post as a
//! bubble, the sticky post head with its faces and pips, an answer as a ruled column with ghost buttons, the thread's
//! padding, and the composer's words. Drawn headless through the room's real `view` and read off the frame. Every
//! size and colour is read from `shell.css` (each rule read here is the same at 3f8b2e0b2; the lines named are
//! 3f8b2e0b2's) and the tokens.
use super::*;
use rune::{Color, ElementInfo, Env, Key, Runtime};
use std::collections::BTreeMap;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const ROOM_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/RoomScreen.tsx");

/// The declarations of the last rule that opens with `selector {` at the start of a line.
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.rfind(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> String {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim().to_owned())
        .unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

/// `NNpx` or a token, in points.
fn px(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

/// The colour a declaration names (a token).
fn ink(l: &Look, v: &str) -> Color {
    l.c(token(v))
}

/// One part of a two-part `padding: a b` (or `0 0 0 b`), in points.
fn pad(l: &Look, selector: &str, index: usize) -> f32 {
    let all = decl(selector, "padding");
    let parts: Vec<&str> = all.split_whitespace().collect();
    px(l, parts[index.min(parts.len() - 1)])
}

/// Colours are kept linear, where two dark tones a few steps apart in sRGB differ by under 0.002, so the match is
/// near exact.
fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4 && (a.a - b.a).abs() < 1e-4
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn look() -> Look {
    Look::new(true)
}

fn mate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: name.into(),
        role: "Code & Migrations".into(),
        runtime: Some("opencode".into()),
        model: Some("free".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

fn said(text: &str, phase: &str) -> RoomTranscriptView {
    RoomTranscriptView {
        phase: phase.into(),
        answer_text: text.into(),
        note_error: None,
        started_at: "2026-09-26T05:01:00.000Z".into(),
        runtime: "opencode".into(),
        model: "free".into(),
        live: None,
    }
}

/// a-room-names-who-it-asked.test.tsx:60-64: a room of three where the first post went to everyone (Booty missed it)
/// and the second to Wren alone.
fn pair(posts: bool) -> State {
    let mut s = State::default();
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_pip", "Pip"), mate("tm_booty", "Booty")];
    let post = |id: &str, text: &str, at: &str, missions: &[(&str, &str)], to: &[&str]| RoomPost {
        post_id: id.into(),
        text: text.into(),
        at: at.into(),
        missions: missions.iter().map(|(t, m)| ((*t).to_owned(), (*m).to_owned())).collect::<BTreeMap<_, _>>(),
        queued: Vec::new(),
        refused: BTreeMap::new(),
        to: to.iter().map(|t| (*t).to_owned()).collect(),
    };
    let room = PublicRoom {
        room_id: "room_pair".into(),
        name: "pair".into(),
        teammate_ids: vec!["tm_wren".into(), "tm_pip".into(), "tm_booty".into()],
        created_at: "2026-09-26T05:00:00.000Z".into(),
        posts: if posts {
            vec![
                post("post_all", "Everyone, a word.", "2026-09-26T05:01:00.000Z", &[("tm_wren", "m1"), ("tm_pip", "m2")], &[]),
                post("post_wren", "Wren, say more.", "2026-09-26T05:02:00.000Z", &[("tm_wren", "m3")], &["tm_wren"]),
            ]
        } else {
            Vec::new()
        },
        tasks: Vec::new(),
    };
    s.rooms.active = RoomView::Room(room.room_id.clone());
    s.rooms.rooms = vec![room];
    s.rooms.transcripts.insert("m1".into(), said("A word from Wren.", "completed"));
    s.rooms.transcripts.insert("m2".into(), said("A word from Pip.", "completed"));
    s.rooms.transcripts.insert("m3".into(), said("More from Wren.", "completed"));
    s
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 1400.0), Env::new(true, 1.0));
    for _ in 0..8 {
        rt.frame(0.05);
    }
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    shown(rt).iter().any(|e| e.key.as_deref() == Some(key))
}

fn with_text(rt: &Runtime<State>, words: &str) -> Vec<ElementInfo> {
    shown(rt).into_iter().filter(|e| e.text.as_deref() == Some(words)).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn point_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(rt);
}

/// A text's width at Electron's size, weight and face, laid out as the window lays it.
fn advance(words: &str, style: rune::TextStyle) -> f32 {
    rune::text::advance(words, style)
}

fn wide(drawn: f32, advance: f32) -> bool {
    drawn >= advance - 0.01 && drawn < advance + 1.0
}

/// The body's own face (shell.css:24-28): `font-size: var(--lc-text-body)` in the UI face at 400.
fn body_face(l: &Look) -> rune::TextStyle {
    let size = px(l, &decl("body", "font-size"));
    rune::TextStyle { size, weight: 400.0, ..crate::look::type_::BODY }
}

/// The mono face at a size.
fn mono_at(l: &Look, size: f32) -> rune::TextStyle {
    rune::TextStyle { size, ..l.ty.mono }
}

// ---- The header --------------------------------------------------------------------------------------------------

#[test]
fn the_room_header_is_a_screens_header_of_sixty_on_the_chrome_ground() {
    let l = look();
    let rt = window(pair(true));
    let header = info(&rt, "room-header");
    // `.lc-screen__header` (shell.css:11529-11538): 60 high on the chrome ground.
    assert!(near(header.rect[3], px(&l, &decl(".lc-screen__header", "height"))), "{:?}", header.rect);
    assert!(same(header.fill, ink(&l, &decl(".lc-screen__header", "background"))));
    // `padding: 0 var(--lc-space-7)`: the name starts 24 in.
    let name = info(&rt, "room-name");
    let side = decl(".lc-screen__header", "padding");
    assert!(near(name.rect[0] - header.rect[0], px(&l, side.split_whitespace().nth(1).unwrap())), "{:?} {:?}", name.rect, header.rect);
    // The side-by-side button and the menu are `.lc-room .lc-screen__header`'s gap apart (shell.css:4244-4246).
    let (toggle, menu) = (info(&rt, "room-side-by-side").rect, info(&rt, "room-menu-btn").rect);
    assert!(near(menu[0] - (toggle[0] + toggle[2]), px(&l, &decl(".lc-room .lc-screen__header", "gap"))), "{toggle:?} {menu:?}");
}

#[test]
fn the_rooms_name_is_a_button_in_the_bodys_face_that_says_it_renames() {
    let l = look();
    let rt = window(pair(true));
    let name = info(&rt, "room-name");
    assert_eq!(name.text.as_deref(), Some("pair"));
    assert_eq!(name.role, "button");
    // RoomScreen.tsx:905: `title="Rename this room"`.
    assert!(ROOM_TSX.contains("title=\"Rename this room\""));
    assert_eq!(name.help.as_deref(), Some("Rename this room"));
    // `.lc-room__name { font: inherit; color: inherit }` (shell.css:3305-3312) after `.lc-workroom__name`: the body's
    // 13.5 at 400 in the body's ink.
    assert!(rule(".lc-room__name").contains("font: inherit"));
    assert!(wide(name.rect[2], advance("pair", body_face(&l))), "drawn {} at the body's face", name.rect[2]);
    assert!(same(name.text_color.unwrap(), ink(&l, &decl("body", "color"))));
}

#[test]
fn pressing_the_name_opens_the_field_in_its_place_and_enter_keeps_and_escape_drops() {
    let l = look();
    let mut rt = window(pair(true));
    press(&mut rt, "room-name");
    assert!(rt.state.rooms.renaming, "the press opened the field");
    let field = info(&rt, "room-rename-input");
    assert_eq!(rt.state.rooms.rename_draft.text, "pair", "holding the name");
    // `.lc-input` (shell.css:10821-10830): 34 high on the raised ground in the card's edge.
    assert!(near(field.rect[3], px(&l, &decl(".lc-input", "height"))), "{:?}", field.rect);
    assert!(same(field.fill, ink(&l, &decl(".lc-input", "background"))));
    assert!(!has(&rt, "room-name"), "the field takes the name's place");
    // Escape drops it.
    rt.update(|s, _| assert!(handle_escape(s)));
    settle(&mut rt);
    assert!(!rt.state.rooms.renaming && has(&rt, "room-name"));
    // Enter keeps it: the field closes (with no data folder nothing is written, as Electron's `onRenameRoom` is absent).
    press(&mut rt, "room-name");
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert!(!rt.state.rooms.renaming, "Enter closed the field");
}

#[test]
fn leaving_the_field_keeps_it_and_a_late_keep_after_it_closed_does_nothing() {
    let mut s = pair(true);
    start_rename(&mut s, "pair");
    assert!(s.rooms.renaming && s.rooms.rename_draft.focused);
    // The caret is in it: nothing to keep yet.
    assert!(!rename_left(&mut s));
    s.rooms.rename_draft.focused = false;
    assert!(rename_left(&mut s), "losing the caret is `onBlur`");
    assert!(!s.rooms.renaming);
    // A second keep, after the field has closed and before the next frame, changes nothing.
    s.rooms.rename_draft.replace_text("Other");
    keep_rename(&mut s, "room_pair");
    assert!(!s.rooms.renaming && s.rooms.error.is_none() && !s.rooms.action_job.is_pending());
}

#[test]
fn the_members_sit_under_the_name_at_the_caption_size_in_muted_ink() {
    let l = look();
    let rt = window(pair(true));
    let members = info(&rt, "room-members");
    assert_eq!(members.text.as_deref(), Some("Wren · Pip · Booty"));
    // `.lc-room__members` (shell.css:3297-3303): `--lc-text-mono-caption` in `--lc-text-muted`, in the face around it.
    let size = px(&l, &decl(".lc-room__members", "font-size"));
    assert!(wide(members.rect[2], advance("Wren · Pip · Booty", rune::TextStyle { size, ..body_face(&l) })), "{}", members.rect[2]);
    assert!(same(members.text_color.unwrap(), ink(&l, &decl(".lc-room__members", "color"))));
    let name = info(&rt, "room-name");
    assert!(members.rect[1] >= name.rect[1] + name.rect[3] - 0.5, "under the name");
}

// case: opens one under another, with the side-by-side switch off
#[test]
fn side_by_side_is_an_icon_button_that_starts_off_and_lights_lime() {
    let l = look();
    let mut rt = window(pair(true));
    let off = info(&rt, "room-side-by-side");
    assert_eq!(off.label.as_deref(), Some("Answers side by side"));
    assert!(with_text(&rt, "Side by side").is_empty(), "an icon, no words");
    assert_eq!(off.help.as_deref(), Some("Answers side by side, to compare them"));
    // `.lc-button` (shell.css:686-699): 30 high, the control's edge and ground.
    assert!(near(off.rect[3], px(&l, &decl(".lc-button", "height"))));
    assert!(same(off.fill, ink(&l, &decl(".lc-button", "background"))));
    assert!(same(off.border, l.c("border-control")) && near(off.border_width, 1.0));
    assert!(!has(&rt, "room-post-answers-columns-post_all"), "one under another");
    press(&mut rt, "room-side-by-side");
    assert!(rt.state.rooms.side_by_side);
    rt.pointer_move(1.0, 1300.0);
    settle(&mut rt);
    let on = info(&rt, "room-side-by-side");
    // `.lc-button.is-active` (shell.css:715-719): the lime tint and edge.
    assert!(same(on.fill, ink(&l, &decl(".lc-button.is-active", "background"))), "{:?}", on.fill);
    assert!(same(on.border, ink(&l, &decl(".lc-button.is-active", "border-color"))));
    assert_eq!(on.help.as_deref(), Some("Answers one under another"));
    assert!(has(&rt, "room-post-answers-columns-post_all"));
}

// ---- The thread ----------------------------------------------------------------------------------------------------

#[test]
fn an_empty_room_says_so_as_a_plain_note() {
    let l = look();
    let rt = window(pair(false));
    let note = info(&rt, "room-empty-posts");
    assert!(note.text.as_deref().unwrap().starts_with("Nothing posted yet."));
    // `.lc-settings__note` (shell.css:12872-12876): 13 in text-secondary, no box around it.
    assert!(same(note.text_color.unwrap(), ink(&l, &decl(".lc-settings__note", "color"))));
    assert_eq!(note.fill.a, 0.0);
    assert_eq!(note.border_width, 0.0);
    let line_h = l.ty.body.line_height;
    assert!(note.rect[3] < line_h * 3.0, "a line or two of 13, {:?}", note.rect);
}

#[test]
fn the_thread_keeps_the_screens_padding_and_its_posts_sixteen_apart() {
    let l = look();
    let rt = window(pair(true));
    let feed = info(&rt, "room-feed").rect;
    let first = info(&rt, "room-post-post_all").rect;
    let second = info(&rt, "room-post-post_wren").rect;
    // `.lc-screen__scroll` (shell.css:11666-11671): `padding: 14px var(--lc-space-7) 22px`.
    let padding = decl(".lc-screen__scroll", "padding");
    let parts: Vec<&str> = padding.split_whitespace().collect();
    assert!(near(first[1] - feed[1], px(&l, parts[0])), "{first:?} {feed:?}");
    assert!(near(first[0] - feed[0], px(&l, parts[1])), "{first:?} {feed:?}");
    // `.lc-room__thread` (shell.css:4252-4256): 16 between posts.
    assert!(near(second[1] - (first[1] + first[3]), px(&l, &decl(".lc-room__thread", "gap"))), "{first:?} {second:?}");
    let board = info(&rt, "room-tasks").rect;
    assert!(board[1] > second[1], "the board comes after the posts (RoomScreen.tsx:1346)");
    assert!(near(feed[1] + feed[3] - (board[1] + board[3]), px(&l, parts[2])), "22 under the last: {board:?} {feed:?}");
}

// case: says who the post was put to, beside its time, and only on that post
#[test]
fn your_post_is_a_bubble_at_the_right_with_who_and_when_under_its_words() {
    let l = look();
    let rt = window(pair(true));
    let feed = info(&rt, "room-feed").rect;
    let inner = feed[2] - 2.0 * pad(&l, ".lc-screen__scroll", 1);
    let bubble = info(&rt, "room-post-you-post_wren");
    // `.lc-roompost__you` (shell.css:4276-4287): at the right, at most 70% wide, the person's bubble ground, the card's
    // corners, 6 by 8 inside.
    assert!(near(bubble.rect[0] + bubble.rect[2], feed[0] + feed[2] - pad(&l, ".lc-screen__scroll", 1)), "{:?}", bubble.rect);
    let share: f32 = decl(".lc-roompost__you", "max-width").trim_end_matches('%').parse::<f32>().unwrap() / 100.0;
    assert!(bubble.rect[2] <= inner * share + 0.5, "{} of {inner}", bubble.rect[2]);
    assert!(same(bubble.fill, ink(&l, &decl(".lc-roompost__you", "background"))));
    assert!(near(bubble.radius, px(&l, &decl(".lc-roompost__you", "border-radius"))));
    let words = info(&rt, "room-post-text-post_wren");
    assert!(near(words.rect[1] - bubble.rect[1], pad(&l, ".lc-roompost__you", 0)), "{:?} {:?}", words.rect, bubble.rect);
    assert!(near(words.rect[0] - bubble.rect[0], pad(&l, ".lc-roompost__you", 1)), "{:?} {:?}", words.rect, bubble.rect);
    assert!(wide(words.rect[2], advance("Wren, say more.", body_face(&l))), "the body's face: {}", words.rect[2]);
    // `.lc-roompost__at` (shell.css:4289-4293): "To Wren · <clock>" at the mono caption size, muted, at the right.
    let at = info(&rt, "room-post-time-post_wren");
    let text = at.text.clone().unwrap();
    assert!(text.starts_with("To Wren · "), "{text}");
    assert!(same(at.text_color.unwrap(), ink(&l, &decl(".lc-roompost__at", "color"))));
    assert!(wide(at.rect[2], advance(&text, mono_at(&l, px(&l, &decl(".lc-roompost__at", "font-size"))))), "{}", at.rect[2]);
    assert!(near(at.rect[0] + at.rect[2], bubble.rect[0] + bubble.rect[2] - pad(&l, ".lc-roompost__you", 1)));
    assert!(at.rect[1] >= words.rect[1] + words.rect[3] - 0.5, "under the words");
    // Only on that post.
    assert!(!info(&rt, "room-post-time-post_all").text.unwrap().contains("To "));
}

#[test]
fn a_posts_head_is_a_sticky_strip_with_the_headline_left_and_the_faces_right() {
    let l = look();
    let rt = window(pair(true));
    let head = info(&rt, "room-posthead-post_all");
    // `.lc-posthead` (shell.css:4518-4531): at least 38 high, the card's corners on the terminal ground, 6 across.
    assert!(head.rect[3] >= px(&l, &decl(".lc-posthead", "min-height")) - 0.5, "{:?}", head.rect);
    assert!(same(head.fill, ink(&l, &decl(".lc-posthead", "background"))));
    assert!(near(head.radius, px(&l, &decl(".lc-posthead", "border-radius"))));
    let counts = info(&rt, "room-posthead-counts-post_all");
    assert!(near(counts.rect[0] - head.rect[0], pad(&l, ".lc-posthead", 1)), "{:?} {:?}", counts.rect, head.rect);
    // `.lc-posthead__counts` (:4533-4540): the mono caption in text-secondary.
    assert!(same(counts.text_color.unwrap(), ink(&l, &decl(".lc-posthead__counts", "color"))));
    let words = counts.text.clone().unwrap();
    assert!(wide(counts.rect[2], advance(&words, mono_at(&l, px(&l, &decl(".lc-posthead__counts", "font-size"))))));
    // The faces at the right end, `BOT_SIZE.postFace` (botSizes.ts:33, 26) each, `--lc-space-1` apart (:4544-4548).
    let index = info(&rt, "room-posthead-index-post_all").rect;
    assert!(near(head.rect[0] + head.rect[2] - pad(&l, ".lc-posthead", 1), index[0] + index[2]), "{index:?} {:?}", head.rect);
    let (wren, pip) = (info(&rt, "room-posthead-face-post_all-tm_wren").rect, info(&rt, "room-posthead-face-post_all-tm_pip").rect);
    assert!(near(wren[2], 26.0) && near(wren[3], 26.0), "{wren:?}");
    assert!(near(pip[0] - (wren[0] + wren[2]), px(&l, &decl(".lc-posthead__index", "gap"))), "{wren:?} {pip:?}");
    // Under the bubble, `.lc-roompost`'s gap and `.lc-posthead`'s margin above it (shell.css:4270-4274, :4526).
    let bubble = info(&rt, "room-post-you-post_all").rect;
    let gap = px(&l, &decl(".lc-roompost", "gap")) + px(&l, decl(".lc-posthead", "margin").split_whitespace().next().unwrap());
    assert!(near(head.rect[1] - (bubble[1] + bubble[3]), gap), "{bubble:?} {:?}", head.rect);
}

// case: keeps the members it was not put to in the head’s strip, dim and not failed
#[test]
fn the_heads_faces_say_each_members_state_with_a_pip_and_a_dimness() {
    let l = look();
    let mut rt = window(pair(true));
    let not_asked = [("post_all", "tm_booty"), ("post_wren", "tm_pip"), ("post_wren", "tm_booty")];
    for (post, member) in not_asked {
        let face = info(&rt, &format!("room-posthead-face-{post}-{member}"));
        // `.lc-posthead__face.is-not-asked` (shell.css:4602-4608): .3, and no pip.
        assert!(near(face.opacity * 10.0, decl(".lc-posthead__face.is-not-asked", "opacity").parse::<f32>().unwrap() * 10.0), "{post} {member} {}", face.opacity);
        assert!(!has(&rt, &format!("room-posthead-pip-{post}-{member}")));
    }
    assert_eq!(info(&rt, "room-posthead-face-post_wren-tm_pip").label.as_deref(), Some("Pip, not asked"));
    assert_eq!(info(&rt, "room-posthead-face-post_wren-tm_pip").help.as_deref(), Some("Pip · not asked"));
    // Answered: `.lc-posthead__face` .85 with a green 7-point pip edged in the terminal ground (shell.css:4550-4584).
    let wren = info(&rt, "room-posthead-face-post_all-tm_wren");
    assert!(near(wren.opacity * 100.0, decl(".lc-posthead__face", "opacity").parse::<f32>().unwrap() * 100.0), "{}", wren.opacity);
    assert_eq!(wren.label.as_deref(), Some("Wren, answered"));
    let pip = info(&rt, "room-posthead-pip-post_all-tm_wren");
    assert!(same(pip.fill, ink(&l, &decl(".lc-posthead__face.is-answered .lc-posthead__pip", "background"))));
    assert!(same(pip.border, ink(&l, decl(".lc-posthead__pip", "border").split_whitespace().last().unwrap())));
    assert!(near(pip.rect[2], px(&l, &decl(".lc-posthead__pip", "width"))));
    // `right: -1px; bottom: -1px`: a point past the face's corner.
    assert!(near(pip.rect[0] + pip.rect[2], wren.rect[0] + wren.rect[2] + 1.0), "{:?} {:?}", pip.rect, wren.rect);
    assert!(near(pip.rect[1] + pip.rect[3], wren.rect[1] + wren.rect[3] + 1.0));
    // Nothing failed: no red pip anywhere.
    assert!(shown(&rt).iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("room-posthead-pip-"))).all(|e| !same(e.fill, l.c("red"))));
    // Under the pointer the face is whole (`:hover`, opacity 1).
    point_at(&mut rt, "room-posthead-face-post_all-tm_wren");
    assert!(near(info(&rt, "room-posthead-face-post_all-tm_wren").opacity, 1.0));
}

#[test]
fn a_waiting_member_is_a_hollow_pip_on_a_dim_face_and_a_running_one_amber() {
    let l = look();
    let mut s = pair(true);
    s.rooms.rooms[0].posts[0].missions.remove("tm_pip");
    s.rooms.rooms[0].posts[0].queued = vec!["tm_pip".into()];
    s.rooms.transcripts.insert("m1".into(), said("", "running"));
    let rt = window(s);
    let waiting = info(&rt, "room-posthead-face-post_all-tm_pip");
    // `.is-waiting` (shell.css:4567-4569, :4594-4597): .45, the pip hollow in the strong edge.
    assert!(near(waiting.opacity * 100.0, decl(".lc-posthead__face.is-waiting", "opacity").parse::<f32>().unwrap() * 100.0));
    let hollow = info(&rt, "room-posthead-pip-post_all-tm_pip");
    assert_eq!(hollow.fill.a, 0.0);
    assert!(same(hollow.border, ink(&l, &decl(".lc-posthead__face.is-waiting .lc-posthead__pip", "border-color"))));
    let running = info(&rt, "room-posthead-pip-post_all-tm_wren");
    assert!(same(running.fill, ink(&l, &decl(".lc-posthead__face.is-running .lc-posthead__pip", "background"))));
}

#[test]
fn pressing_a_face_brings_that_answer_up_under_the_head() {
    let mut s = pair(true);
    // A long last answer: the room follows its end, so the answer's top has scrolled away under its stuck head.
    s.rooms.transcripts.insert("m3".into(), said(&"A long paragraph of words. ".repeat(300), "completed"));
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let scroller = info(&rt, "room-thread-scroll").rect;
    let before = info(&rt, "room-answer-post_wren-tm_wren").rect;
    assert!(before[1] < scroller[1], "its top is above the view: {before:?} {scroller:?}");
    // `.lc-posthead { position: sticky }` (shell.css:4519): the head stays at the top, flush (`top: -14px`, :4266).
    let head = info(&rt, "room-posthead-post_wren").rect;
    assert!(near(head[1], scroller[1]), "stuck: {head:?} {scroller:?}");
    press(&mut rt, "room-posthead-face-post_wren-tm_wren");
    let after = info(&rt, "room-answer-post_wren-tm_wren").rect;
    // RoomScreen.tsx:516-525: the answer's top lands the head's height below the scroller's top.
    assert!(near(after[1] - scroller[1], 38.0), "{after:?} {scroller:?}");
}

#[test]
fn a_face_with_no_answer_card_to_land_on_moves_nothing() {
    let mut s = pair(true);
    s.rooms.transcripts.insert("m3".into(), said(&"A long paragraph of words. ".repeat(300), "completed"));
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let before = info(&rt, "room-answer-post_wren-tm_wren").rect;
    // Pip was not asked the post to Wren: RoomScreen.tsx:517-519 finds no card and returns.
    press(&mut rt, "room-posthead-face-post_wren-tm_pip");
    assert!(near(info(&rt, "room-answer-post_wren-tm_wren").rect[1], before[1]));
}

// ---- An answer -----------------------------------------------------------------------------------------------------

#[test]
fn an_answer_is_a_column_with_a_hairline_down_its_left_and_no_box() {
    let l = look();
    let rt = window(pair(true));
    let answer = info(&rt, "room-answer-post_all-tm_wren");
    // `.lc-roomanswer` (shell.css:4465-4471): `padding: 0 0 0 var(--lc-space-3)`, `border-left: 1px solid hairline`.
    assert_eq!(answer.fill.a, 0.0, "no ground");
    assert!(same(answer.border, ink(&l, decl(".lc-roomanswer", "border-left").split_whitespace().last().unwrap())));
    assert!(near(answer.border_width, px(&l, decl(".lc-roomanswer", "border-left").split_whitespace().next().unwrap())));
    let face = info(&rt, "room-answer-face-post_all-tm_wren");
    assert!(near(face.rect[0] - answer.rect[0], px(&l, decl(".lc-roomanswer", "padding").split_whitespace().nth(3).unwrap())), "{:?} {:?}", face.rect, answer.rect);
    // `BOT_SIZE.roomAnswer` (botSizes.ts:31): 30; its title is the name, with no name beside it.
    assert!(near(face.rect[2], 30.0), "{:?}", face.rect);
    assert_eq!(face.help.as_deref(), Some("Wren"));
    // The route and the state at the mono caption size in the muted ink (`.lc-roomanswer__phase`, :4668-4672).
    let route = info(&rt, "room-answer-route-post_all-tm_wren");
    assert!(same(route.text_color.unwrap(), ink(&l, &decl(".lc-roomanswer__phase", "color"))));
    let phase = info(&rt, "room-answer-phase-post_all-tm_wren");
    let size = px(&l, &decl(".lc-roomanswer__phase", "font-size"));
    assert!(wide(phase.rect[2], advance(phase.text.as_deref().unwrap(), mono_at(&l, size))));
    assert!(near(phase.rect[1] + phase.rect[3] / 2.0, face.rect[1] + face.rect[3] / 2.0), "one line with the face");
}

// case: draws every answer, each with a Reply beside its Open
#[test]
fn every_answer_has_ghost_buttons_four_apart_at_the_lines_end_with_their_hover_words() {
    let l = look();
    let rt = window(pair(true));
    assert_eq!(shown(&rt).iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("room-answer-who-"))).count(), 3);
    assert_eq!(shown(&rt).iter().filter(|e| e.label.as_deref() == Some("Reply to Wren")).count(), 2);
    assert_eq!(shown(&rt).iter().filter(|e| e.label.as_deref() == Some("Reply to Pip")).count(), 1);
    let reply = info(&rt, "room-answer-reply-post_all-tm_wren");
    // RoomScreen.tsx:1276, :1283, :1288.
    assert_eq!(reply.help.as_deref(), Some("Put your next post to Wren only"));
    assert_eq!(info(&rt, "room-answer-build-post_all-tm_wren").help.as_deref(), Some("Your next post, to everyone, building on Wren\u{2019}s answer"));
    assert_eq!(info(&rt, "room-answer-merge-post_all-tm_wren").help.as_deref(), Some("Your next post, to Wren only: merge the answers into one"));
    // `.lc-ghostbutton` (shell.css:11272-11283): 32 high, the strong edge, no ground.
    assert!(near(reply.rect[3], px(&l, &decl(".lc-ghostbutton", "height"))));
    assert!(same(reply.border, ink(&l, decl(".lc-ghostbutton", "border").split_whitespace().last().unwrap())));
    assert_eq!(reply.fill.a, 0.0);
    // `.lc-roomanswer__acts` (shell.css:4676-4681): `--lc-space-2` apart, the group at the line's end.
    let (build, merge, open) = (
        info(&rt, "room-answer-build-post_all-tm_wren").rect,
        info(&rt, "room-answer-merge-post_all-tm_wren").rect,
        info(&rt, "room-answer-open-post_all-tm_wren").rect,
    );
    let gap = px(&l, &decl(".lc-roomanswer__acts", "gap"));
    assert!(near(build[0] - (reply.rect[0] + reply.rect[2]), gap), "{:?} {build:?}", reply.rect);
    assert!(near(merge[0] - (build[0] + build[2]), gap) && near(open[0] - (merge[0] + merge[2]), gap));
    let answer = info(&rt, "room-answer-post_all-tm_wren").rect;
    assert!(near(open[0] + open[2], answer[0] + answer[2]), "at the end: {open:?} {answer:?}");
}

#[test]
fn a_ghost_button_under_the_pointer_takes_the_strong_hover_surface() {
    let l = look();
    let mut rt = window(pair(true));
    point_at(&mut rt, "room-answer-reply-post_all-tm_wren");
    let reply = info(&rt, "room-answer-reply-post_all-tm_wren");
    // `.lc-ghostbutton:hover` (shell.css:11285-11288).
    assert!(reply.hover > 0.99);
    assert!(same(reply.border, ink(&l, &decl(".lc-ghostbutton:hover", "border-color"))), "{:?}", reply.border);
}

// case: give an answer’s buttons a line of their own, together -- the first packaged drive found them broken in two around the route
#[test]
fn in_columns_an_answers_buttons_take_a_line_of_their_own_together() {
    let mut s = pair(true);
    s.rooms.side_by_side = true;
    let rt = window(s);
    assert!(rule(".lc-roompost__answers.is-columns .lc-roomanswer__acts").contains("flex-basis: 100%"));
    let acts = info(&rt, "room-answer-acts-post_all-tm_wren").rect;
    let route = info(&rt, "room-answer-route-post_all-tm_wren").rect;
    let who = info(&rt, "room-answer-who-post_all-tm_wren").rect;
    assert!(acts[1] >= route[1] + route[3] - 0.5, "a line under the route: {acts:?} {route:?}");
    assert!(near(acts[2], who[2]), "the whole line: {acts:?} {who:?}");
    let (reply, open) = (info(&rt, "room-answer-reply-post_all-tm_wren").rect, info(&rt, "room-answer-open-post_all-tm_wren").rect);
    assert!(near(reply[1], open[1]), "together, on one line");
    assert!(near(open[0] + open[2], acts[0] + acts[2]), "at its end (`justify-content: flex-end`)");
}

// ---- The composer ------------------------------------------------------------------------------------------------

#[test]
fn the_composer_names_where_a_post_goes_and_says_posting_while_it_does() {
    let mut s = pair(true);
    s.rooms.ask_to = vec!["tm_wren".into()];
    let mut rt = window(s);
    let send = info(&rt, "room-send");
    // RoomScreen.tsx:1652-1654.
    assert_eq!(send.label.as_deref(), Some("Ask Wren"));
    assert_eq!(send.help.as_deref(), Some("Ask Wren \u{2014} Shift+Enter for a new line"));
    // RoomScreen.tsx:1608, :1617-1618.
    assert_eq!(info(&rt, "room-ask-to").label.as_deref(), Some("Asking Wren only"));
    let chip = info(&rt, "room-ask-chip-tm_wren");
    assert_eq!(chip.label.as_deref(), Some("Stop asking Wren"));
    assert_eq!(chip.help.as_deref(), Some("Only Wren is asked. Remove to ask everyone in pair."));
    assert_eq!(info(&rt, "room-composer").label.as_deref(), Some("Ask Wren in pair"));
    rt.update(|s, _| {
        s.rooms.ask_to.clear();
        s.rooms.posting = true;
    });
    settle(&mut rt);
    assert_eq!(info(&rt, "room-send").help.as_deref(), Some("Post to pair \u{2014} Shift+Enter for a new line"));
    // RoomScreen.tsx:1670-1674: `busy ? 'Posting…'` in `.lc-settings__note`.
    let posting = info(&rt, "room-posting");
    assert_eq!(posting.text.as_deref(), Some("Posting\u{2026}"));
    assert!(same(posting.text_color.unwrap(), ink(&look(), &decl(".lc-settings__note", "color"))));
}

#[test]
fn removing_one_of_two_asked_says_remove_and_the_last_asks_everyone_again() {
    let mut s = pair(true);
    s.rooms.ask_to = vec!["tm_wren".into(), "tm_pip".into()];
    let mut rt = window(s);
    assert_eq!(info(&rt, "room-ask-chip-tm_pip").help.as_deref(), Some("Remove Pip"));
    assert_eq!(info(&rt, "room-ask-to").label.as_deref(), Some("Asking Wren and Pip only"));
    press(&mut rt, "room-ask-chip-tm_pip");
    assert_eq!(rt.state.rooms.ask_to, vec!["tm_wren".to_owned()]);
    press(&mut rt, "room-ask-chip-tm_wren");
    assert!(rt.state.rooms.ask_to.is_empty());
    assert!(!has(&rt, "room-ask-to"));
}

#[test]
fn reply_build_on_and_merge_each_write_who_the_next_post_goes_to_and_put_the_caret_in_the_box() {
    let mut rt = window(pair(true));
    // RoomScreen.tsx:579-582: Reply puts the next post to that member only, and focuses the box.
    press(&mut rt, "room-answer-reply-post_all-tm_pip");
    assert_eq!(rt.state.rooms.ask_to, vec!["tm_pip".to_owned()]);
    assert!(rt.state.rooms.draft.focused, "the caret in the box");
    assert_eq!(rt.state.rooms.draft.text, "", "Reply writes nothing");
    // :592-596: Build on is to everyone, with the post started.
    rt.update(|s, _| s.rooms.draft.focused = false);
    settle(&mut rt);
    press(&mut rt, "room-answer-build-post_all-tm_wren");
    assert!(rt.state.rooms.ask_to.is_empty(), "to everyone: {:?}", rt.state.rooms.ask_to);
    assert_eq!(rt.state.rooms.draft.text, "Build on Wren\u{2019}s answer above: ");
    assert!(rt.state.rooms.draft.focused);
    // :597-601: Merge is to that member only, with the merge written for them; nothing is sent.
    rt.update(|s, _| s.rooms.draft.focused = false);
    settle(&mut rt);
    let posts = rt.state.rooms.rooms[0].posts.len();
    press(&mut rt, "room-answer-merge-post_all-tm_pip");
    assert_eq!(rt.state.rooms.ask_to, vec!["tm_pip".to_owned()]);
    assert_eq!(
        rt.state.rooms.draft.text,
        "Merge the answers to my last post into one: keep what they agree on, say plainly where they differ, and name whose each part was."
    );
    assert!(rt.state.rooms.draft.focused);
    assert_eq!(rt.state.rooms.rooms[0].posts.len(), posts, "only written, never sent");
    assert!(!rt.state.rooms.posting);
}

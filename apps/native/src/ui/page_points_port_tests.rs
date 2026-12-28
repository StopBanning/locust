//! Component-scoped measurements. The pinned Electron declarations are beside this test.
use super::*;
use serde_json::json;
use std::sync::Arc;

const CSS: &str = include_str!("page_points_port.css");
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 8, 215, 99, 248, 207, 192, 0, 0, 3, 1, 1,
    0, 24, 221, 141, 176, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn css(rule: &str, property: &str) -> &'static str {
    CSS.lines()
        .find_map(|line| line.strip_prefix(&format!("{rule} {{ ")))
        .and_then(|line| line.split(';').find_map(|part| part.trim().strip_prefix(&format!("{property}: "))))
        .unwrap_or_else(|| panic!("{rule} has no {property}"))
}

fn token(word: &str) -> &str {
    word.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap()
}

fn px(word: &str) -> f32 {
    if word.starts_with("var(") {
        crate::look::tokens(true).px(token(word))
    } else {
        word.strip_suffix("px").unwrap().parse().unwrap()
    }
}

fn ink(rule: &str, property: &str, dark: bool) -> rune::Color {
    crate::look::tokens(dark).color(token(css(rule, property)))
}

fn keyed<'a>(elements: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"))
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.08, "{a} != {b}");
}

fn point(key: &str, secret: bool) -> locust_core::browser_point::BrowserPoint {
    let (html, styles) = if secret {
        ("<input type=\"password\" value=\"fixture-only\">", json!({"width":"200px"}))
    } else {
        ("<button id=\"save\">Save</button>", json!({
            "width":"180px", "color":"rgb(11, 22, 33)",
            "font-family":"VeryLongFontNameVeryLongFontNameVeryLongFontNameVeryLongFontNameVeryLongFontName"
        }))
    };
    let mut raw = json!({
        "selector": key, "html": html, "htmlLength": html.len(),
        "rect": {"x":4,"y":8,"width":180,"height":40}, "viewport":{"width":800,"height":600}, "styles": styles
    });
    if secret {
        raw["sensitive"] = json!("password");
    } else {
        raw["source"] = json!({"file":"src/SaveButton.tsx","line":18});
    }
    locust_core::browser_point::read_browser_point(&raw, "http://127.0.0.1:9786/").unwrap().point
}

fn selected(s: &mut State) {
    s.teammates.push(Teammate {
        id: "tm_point_test".into(), name: "Wren".into(), role: "Custom".into(),
        model: None, account: None, runtime: Some("claude".into()),
        runs_in: "ask".into(), folder: Some("/workspace".into()), busy: false,
    });
    s.conversations.insert("tm_point_test".into(), Conversation {
        conversation_id: None,
        turns: vec![("You".into(), "Show me.".into()), ("Wren".into(), "Ready.".into())],
    });
    s.selected = 0;
    s.browser.initialized = true;
}

fn fixture(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(s.appearance.unwrap_or(true));
    col().w(420.0).key("test-column").children(chips(s, &p))
        .child(el().key("test-after-tray").h(1.0))
}

fn draw(s: State, build: fn(&State, &mut Cx<State>) -> El) -> rune::Runtime<State> {
    let dark = s.appearance.unwrap_or(true);
    let text = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = rune::Runtime::with_text(s, build, (1170.0, 900.0), rune::Env::new(dark, 1.0), text);
    rt.frame(0.0);
    rt
}

fn with_points(dark: bool, has_picture: bool) -> State {
    let mut s = State::default();
    s.appearance = Some(dark);
    selected(&mut s);
    take_answer(&mut s, PointAnswer::Picked { point: point("button#save", false), png: None });
    take_answer(&mut s, PointAnswer::Picked { point: point("input#pw", true), png: None });
    if has_picture {
        s.page_points.chips[0].attachment = Some("page-part-1.png".into());
    }
    s
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

// Code-only: shell.css:24910–24911, 24914–24919. Both themes and painted geometry.
#[test]
fn the_chip_tray_its_words_and_note_use_electrons_surfaces_and_spacing() {
    for dark in [true, false] {
        let el = draw(with_points(dark, true), fixture).elements();
        let parent = keyed(&el, "test-column");
        let list = keyed(&el, "page-points");
        let chip = keyed(&el, "point-1/chip");
        let next = keyed(&el, "point-2/chip");
        let shot = keyed(&el, "point-1/picture");
        let note = keyed(&el, "point-1/note");
        let where_ = keyed(&el, "point-1/where");
        let border = px(css(".lc-pagepoint", "border").split_whitespace().next().unwrap());
        let gap = px(css(".lc-pagepoints", "gap"));
        assert_eq!(list.label.as_deref(), Some("Pointed parts of the page"));
        near(list.rect[0] - parent.rect[0], gap);
        near(parent.rect[2] - list.rect[2], gap * 2.0);
        let after = keyed(&el, "test-after-tray");
        near(after.rect[1] - list.rect[1] - list.rect[3], gap);
        near(next.rect[1] - chip.rect[1] - chip.rect[3], gap);
        assert_eq!(chip.fill, ink(".lc-pagepoint", "background", dark));
        assert_eq!(chip.border, crate::look::tokens(dark).color(token(css(".lc-pagepoint", "border").split_whitespace().last().unwrap())));
        near(chip.border_width, border);
        near(chip.radius, px(css(".lc-pagepoint", "border-radius")));
        near(shot.rect[1] - chip.rect[1], px("6px") + border);
        near(shot.rect[0] - chip.rect[0], px("8px") + border);
        near(where_.rect[0] - shot.rect[0] - shot.rect[2], px(css(".lc-pagepoint", "gap")));
        assert_eq!(where_.help.as_deref(), Some("http://127.0.0.1:9786/"));
        assert_eq!(where_.role, "text", "the address is help, not a browser-open control");
        for (key, rule) in [
            ("point-1/where", ".lc-pagepoint__where"),
            ("point-1/source", ".lc-pagepoint__source"),
            ("point-1/styles", ".lc-pagepoint__styles"),
            ("point-2/picture-note", ".lc-pagepoint__picture-note"),
        ] {
            let part = keyed(&el, key);
            let size = px(css(rule, "font-size"));
            let expected_height = if rule == ".lc-pagepoint__picture-note" { size * 1.35 } else { size * 1.55 };
            near(part.rect[3], expected_height);
            assert_eq!(part.text_color, Some(ink(rule, "color", dark)));
        }
        assert_eq!(note.fill, ink(".lc-pagepoint__note", "background", dark));
        assert_eq!(note.border, crate::look::tokens(dark).color("border-control"));
        near(note.border_width, px("1px"));
        near(note.radius, px(css(".lc-pagepoint__note", "border-radius")));
        near(note.rect[3], px(css(".lc-pagepoint__note", "font-size")) * 1.55 + 2.0 * (px("4px") + 1.0));
        assert_eq!(note.label.as_deref(), Some("Note on button#save"));
        assert!(note.focusable);
    }
}

// Code-only: shell.css:24912–24913. Paint a square PNG into the non-square
// slot, so a letterboxed draw fails even if the surrounding slot is right.
#[test]
fn the_thumbnail_slot_stays_fixed_and_the_picture_covers_it() {
    let mut s = with_points(true, true);
    let (_dir, store) = crate::org::tests::temp_store();
    let path = store.root().join("page-part-1.png");
    std::fs::write(&path, PNG).unwrap();
    s.page_points.chips[0].attachment = Some(path.to_string_lossy().into_owned());
    let mut rt = draw(s, fixture);
    let empty = rt.elements();
    let slot = keyed(&empty, "point-1/picture");
    let rule = ".lc-pagepoint__shot";
    near(slot.rect[2], px(css(rule, "width")));
    near(slot.rect[3], px(css(rule, "height")));
    near(slot.radius, px(css(rule, "border-radius")));
    assert_eq!(slot.fill, ink(rule, "background", true));
    assert!(!empty.iter().any(|e| e.text.as_deref() == Some("Picture")));
    assert!(!empty.iter().any(|e| e.key.as_deref() == Some("point-2/picture")));
    rt.update(|s, _| s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {})))));
    // The picture is decoded on another thread (rune's image.rs), so it is drawn until it is ready.
    let by = std::time::Instant::now() + std::time::Duration::from_secs(20);
    rt.frame(0.02);
    while !rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_IMAGE) && std::time::Instant::now() < by {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.update(|_, _| {});
        rt.frame(0.02);
    }
    let shown = rt.elements();
    let slot = keyed(&shown, "point-1/picture");
    assert_eq!(css(".lc-pagepoint__shot .lc-thumb", "object-fit"), "cover");
    assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_IMAGE
        && i.rect == slot.rect && i.radii == [slot.radius; 4]), "the picture paints the whole rounded slot");
}

// Code-only: PagePointChips.tsx:36–47. It is the actual thread view that mounts
// the note and routes Remove. Neither press opens a page or sends a message.
#[test]
fn the_composer_mounts_the_chips_and_removes_only_the_prescribed_part() {
    let mut s = with_points(true, true);
    let (_dir, store) = crate::org::tests::temp_store();
    let path = store.root().join("page-part-1.png");
    std::fs::write(&path, PNG).unwrap();
    s.page_points.chips[0].attachment = Some(path.to_string_lossy().into_owned());
    let mut rt = draw(s, crate::view);
    let all = rt.elements();
    assert!(all.iter().any(|e| e.key.as_deref() == Some("composer-box")), "the thread composer is drawn");
    assert_eq!(keyed(&all, "point-1/remove").label.as_deref(), Some("Remove button#save"));
    press(&mut rt, "point-1/remove");
    assert_eq!(rt.state.page_points.chips.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["point-2"]);
    assert!(!rt.state.page_points.notes.contains_key("point-1"));
    assert!(!path.exists(), "the discarded native thumbnail leaves the disk");
    assert!(rt.state.page_points.notes.contains_key("point-2"));
    assert!(rt.find("point-1/chip").is_none());
    assert!(rt.find("point-2/chip").is_some());
    assert!(rt.state.flight.is_none());
}

// Code-only: PagePointChips.tsx:37–42. Test actual Unicode input, not the eventual
// send-time serialization, which separately caps the length to 500.
#[test]
fn the_note_accepts_only_five_hundred_utf16_units_in_the_field() {
    let mut rt = draw(with_points(true, false), fixture);
    press(&mut rt, "point-1/note");
    rt.paste("🙂".repeat(252));
    rt.frame(0.02);
    assert_eq!(rt.state.page_points.notes["point-1"].text, "🙂".repeat(250));
}

// Code-only: PagePointChips.tsx:45–47 and shell.css:24920–24921.
#[test]
fn the_remove_icon_has_the_pinned_hit_box_and_hover_ink() {
    for dark in [true, false] {
        let mut rt = draw(with_points(dark, true), fixture);
        let all = rt.elements();
        let button = keyed(&all, "point-1/remove");
        let icon = keyed(&all, "point-1/remove-icon");
        let rule = ".lc-pagepoint__remove";
        near(icon.rect[2], 12.0);
        near(icon.rect[3], 12.0);
        near(button.rect[2], icon.rect[2] + 2.0 * px(css(rule, "padding")));
        near(button.rect[3], icon.rect[3] + 2.0 * px(css(rule, "padding")));
        near(button.radius, px(css(rule, "border-radius")));
        assert_eq!(button.fill, rune::Color::TRANSPARENT);
        assert_eq!(icon.text_color, Some(ink(rule, "color", dark)));
        assert_eq!(button.help.as_deref(), Some("Remove this part and its picture"));
        let (x, y) = rt.find("point-1/remove").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..40 { rt.frame(0.02); }
        let premul = ink(".lc-pagepoint__remove:hover", "background", dark).premul(1.0);
        assert!(rt.instances.iter().any(|i| near_rect(i.rect, button.rect) && i.fill == premul),
            "the pointer paints the hover surface");
    }
}

fn near_rect(a: [f32; 4], b: [f32; 4]) -> bool {
    a.into_iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.5)
}

// Code-only: after Composer passes ownership to Send, the old Remove can neither unlink that
// turn's picture nor touch a new chip drawn next. See App.tsx:10927–10930.
#[test]
fn a_stale_remove_cannot_delete_a_sent_picture_or_the_next_point() {
    let mut s = with_points(true, false);
    let (_dir, store) = crate::org::tests::temp_store();
    let path = store.root().join("sent-page-part.png");
    std::fs::write(&path, PNG).unwrap();
    s.page_points.chips[0].attachment = Some(path.to_string_lossy().into_owned());
    let mut rt = draw(s, fixture);
    let (x, y) = rt.find("point-1/remove").unwrap();
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        let (_, pictures) = super::with_points(s, "Take a look.", &[]);
        assert_eq!(pictures, [path.to_string_lossy()]);
        sent(s);
        take_answer(s, PointAnswer::Picked { point: point("button#other", false), png: None });
    });
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert!(path.is_file(), "the sent turn still owns its picture");
    assert!(rt.find("point-3/chip").is_some(), "the next point is not the old one");
}

// case: PagePointChips.tsx:24–27; AttachedImage.tsx:54–66 — only a decoded shot is an image, named and described by the attached path.
#[test]
fn the_composer_announces_only_decoded_shots_with_the_attached_path() {
    fn ax_part<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key { return Some(node); }
        node["children"].as_array()?.iter().find_map(|child| ax_part(child, key))
    }

    for dark in [true, false] {
        let mut s = with_points(dark, true);
        let (_dir, store) = crate::org::tests::temp_store();
        let present = store.root().join("pointed-shot.png");
        let refused = store.root().join("refused-shot.png");
        std::fs::write(&present, PNG).unwrap();
        std::fs::write(&refused, b"not an image").unwrap();
        let path = present.to_string_lossy().into_owned();
        s.page_points.chips[0].attachment = Some(path.clone());
        // An ordinary point with a failed image read is still present as a point.
        s.page_points.chips[1].attachment = Some(refused.to_string_lossy().into_owned());
        let mut rt = draw(s, crate::view);
        let key = "point-1/picture";
        let failures_key = "point-2/picture";
        let before = rt.elements();
        let slot = keyed(&before, key);
        assert!(ax_part(&rt.accessibility_json(), key).is_none(), "the reserved, waiting slot is silent");
        assert!(slot.help.is_none(), "no thumbnail tooltip before there is a thumbnail");

        rt.update(|s, _| s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {})))));
        rt.frame(0.02);
        let after = rt.elements();
        let shot = keyed(&after, key);
        assert_eq!(shot.rect, slot.rect, "decoding does not move the composer");
        let ax = rt.accessibility_json();
        let shot_ax = ax_part(&ax, key).expect("the decoded shot enters the accessibility tree");
        assert_eq!(shot_ax["role"], "image");
        assert_eq!(shot_ax["name"], path, "the attachment path is the image name");
        assert_eq!(shot.help.as_deref(), Some(path.as_str()), "the attachment path is also its tooltip");
        assert!(ax_part(&ax, failures_key).is_none(), "a refused picture stays silent");
        assert!(keyed(&after, failures_key).help.is_none());
    }
}

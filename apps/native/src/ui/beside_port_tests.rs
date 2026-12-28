//! The conversation-beside rows of the 30 Nov redraw audit (`reference/redraw-audit/half-1.md`,
//! "components/BesideConversation.tsx"), measured on the panel as the window draws it against Electron's stylesheet
//! (`shell.css` and `tokens.css` beside this app; the rules read here are 3f8b2e0b2's word for word, named by selector
//! and their 3f8b2e0b2 line), and its two presses made after the state they act on has changed, before the window draws
//! again.
use super::*;
use locust_core::bot_rig::FaceActivity;
use rune::{ElementInfo, Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// What `prop` is in the last rule written exactly `selector { … }` that sets it.
fn css(selector: &str, prop: &str) -> String {
    css_opt(selector, prop).unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn css_opt(selector: &str, prop: &str) -> Option<String> {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
        let mut body = rest[..rest.find('}').unwrap()].to_owned();
        while let Some(open) = body.find("/*") {
            let close = body[open..].find("*/").map_or(body.len(), |c| open + c + 2);
            body.replace_range(open..close, "");
        }
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return Some(value.trim().to_owned());
        }
        before = at;
    }
    None
}

fn has_prop(selector: &str, prop: &str) -> bool {
    css_opt(selector, prop).is_some()
}

fn token(name: &str) -> String {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("no {key}"));
    TOKENS_CSS[at + key.len()..].split(';').next().unwrap().trim().to_owned()
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')'))
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&token(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn hairline(value: &str) -> Color {
    let parts: Vec<&str> = value.split_whitespace().collect();
    assert_eq!(parts[..2], ["1px", "solid"], "{value}");
    colour(parts[2])
}

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];
const VIEWER_ACTION: &str = ".lc-viewer__action,\n.lc-viewer__close";

fn mate(id: &str, name: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: String::new(), runtime: Some("claude".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }
}

/// Wren in the middle; Sable's "Count from 1 to 150." beside it, its run in `state`.
fn with_sable(state: &str) -> State {
    let mut s = State { demo: true, ..State::default() };
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_sable", "Sable")];
    s.conversations.insert("tm_wren".into(), Conversation { conversation_id: Some("mission_wren".into()), turns: vec![] });
    s.recent.push(ConversationRow { id: "mission_sable".into(), title: "Count from 1 to 150.".into(), teammate: "Sable".into(), started_by: "native".into(), state: state.into(), updated: "2026-09-27T10:00:01.000Z".into() });
    s.beside = Some(BesideState { mission_id: "mission_sable".into(), title: "Count from 1 to 150.".into(), owner_name: Some("Sable".into()), items: vec![ledger::Item::Assistant { item_id: "m".into(), text: "1\n2\n3".into(), r#final: true }], ..Default::default() });
    s
}

/// The panel beside an empty middle `w` wide.
fn panel_in(s: State, w: f32, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut rt = Runtime::with_text(
        s,
        |s, _| row().w_full().h_full().child(el().key("middle").grow(1.).h_full()).child(beside_panel(s, &Palette::new(true)).unwrap_or_else(col)),
        (w, 800.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    rt.frame(0.0);
    rt.frame(0.3);
    rt
}

fn panel(s: State) -> Runtime<State> {
    panel_in(s, 1200.0, rune::FontSmoothing::default())
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn inside(rt: &Runtime<State>, key: &str) -> Vec<ElementInfo> {
    let path = format!("{}/", info(rt, key).path);
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.starts_with(&path)).collect()
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

fn painted_as(words: &str, style: rune::TextStyle, ink: Color, at: f32, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), style, ink, at),
        |(words, style, ink, at): &(String, rune::TextStyle, Color, f32), _| row().pl(*at).child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap()),
        (1200.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    glyphs_over(&probe.instances, r)
}

fn same_glyphs(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01))
}

/// The words drawn at `key` against Electron's `style` and `ink`, in both smoothings; `other` is a style Electron's is not,
/// which the probe must tell apart.
fn painted_in(key: &str, style: rune::TextStyle, other: rune::TextStyle, ink: Color) {
    for smoothing in SMOOTHINGS {
        let rt = panel_in(with_sable("completed"), 1200.0, smoothing);
        let e = info(&rt, key);
        let words = e.text.clone().unwrap();
        let drawn = glyphs_over(&rt.instances, e.rect);
        assert!(same_glyphs(&drawn, &painted_as(&words, style, ink, e.rect[0], smoothing)), "{words:?} in Electron's style ({smoothing:?})");
        assert!(!same_glyphs(&drawn, &painted_as(&words, other, ink, e.rect[0], smoothing)), "the probe tells {words:?}'s style apart ({smoothing:?})");
    }
}

fn at(size: f32) -> rune::TextStyle {
    rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING)
}

fn queue(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // The press is handled at the start of the next frame, against the state as it is then.
    rt.frame(0.0);
}

// `.lc-viewer` (shell.css:20883-20903 at 3f8b2e0b2) as the browser's: `--lc-viewer-width`, clamp(420px, 44vw, 520px)
// (tokens.css:655), a 1 hairline on its left; `.lc-beside` (:20913) on `--lc-bg-chrome`. Rust's was a fixed 320 on the
// sidebar's ground. The panel is named "Beside: <title>" (BesideConversation.tsx:62), and that name is not drawn.
#[test]
fn the_pane_is_the_viewer_width_on_the_chrome_ground_named_but_not_captioned_beside() {
    let clamp = token("viewer-width");
    let inner = clamp.strip_prefix("clamp(").and_then(|c| c.strip_suffix(')')).expect("a clamp");
    let parts: Vec<&str> = inner.split(", ").collect();
    let (least, most) = (length(parts[0]), length(parts[2]));
    let share: f32 = parts[1].strip_suffix("vw").unwrap().parse::<f32>().unwrap() / 100.0;
    let ground = colour(&css(".lc-beside", "background"));
    let edge = hairline(&css(".lc-viewer", "border-left"));
    for w in [800.0, 1050.0, 1400.0] {
        let rt = panel_in(with_sable("completed"), w, rune::FontSmoothing::default());
        let pane = info(&rt, "beside-panel");
        close(pane.rect[2], (w * share).clamp(least, most), &format!("the pane at a {w} window"));
        assert_eq!(pane.fill, ground);
        assert_eq!((pane.border, pane.border_width), (edge, 1.0));
        assert_eq!(pane.label.as_deref(), Some("Beside: Count from 1 to 150."));
        assert_eq!(pane.role, "complementary");
        close(info(&rt, "beside-head").rect[0], pane.rect[0] + 1.0, "the head inside the hairline");
    }
    let rt = panel(with_sable("completed"));
    assert!(!has(&rt, "beside-aria"));
    assert!(!texts(&rt).iter().any(|w| w.starts_with("Beside:")), "{:?}", texts(&rt));
}

// `.lc-viewer__head` (shell.css:21152-21159): 6 between, 8 by 12 of padding, a 1 hairline under it; the owner's face
// first at `BOT_SIZE.besideHead` (BesideConversation.tsx:64; botSizes.ts:53), then `.lc-beside__who` (:20917) a column 1
// apart: `.lc-viewer__name` (:21161) primary at `--lc-text-body`, `.lc-beside__title` (:20924) `--lc-text-mono-caption`
// in the window's own face (the rule names no family) in `--lc-text-muted`, both on the body's line.
#[test]
fn the_head_shows_the_owners_face_then_its_name_over_the_title_with_a_hairline_under_it() {
    let gap = length(&css(".lc-viewer__head", "gap"));
    let pad: Vec<f32> = css(".lc-viewer__head", "padding").split_whitespace().map(length).collect();
    let line = hairline(&css(".lc-viewer__head", "border-bottom"));
    let between = length(&css(".lc-beside__who", "gap"));
    let name_ink = colour(&css(".lc-viewer__name", "color"));
    let name_size = length(&css(".lc-viewer__name", "font-size"));
    let title_ink = colour(&css(".lc-beside__title", "color"));
    let title_size = length(&css(".lc-beside__title", "font-size"));
    assert!(!has_prop(".lc-beside__title", "font-family"), "the title keeps the window's face");
    let rt = panel(with_sable("completed"));
    let head = info(&rt, "beside-head");
    assert_eq!((head.border, head.border_width), (line, 1.0));
    let face = info(&rt, "beside-face");
    close(face.rect[0], head.rect[0] + pad[1], "the face 12 in");
    close(face.rect[2], locust_core::bot_spec::bot_size::BESIDE_HEAD, "22 across");
    close(face.rect[3], locust_core::bot_spec::bot_size::BESIDE_HEAD, "22 down");
    let who = info(&rt, "beside-who");
    close(who.rect[0], right(face.rect) + gap, "who 6 after the face");
    let name = info(&rt, "beside-name");
    let title = info(&rt, "beside-title");
    assert_eq!((name.text.as_deref(), name.text_color), (Some("Sable"), Some(name_ink)));
    assert_eq!((title.text.as_deref(), title.text_color), (Some("Count from 1 to 150."), Some(title_ink)));
    close(name.rect[3], name_size * type_::LEADING, "the name on the body's line");
    close(title.rect[1], bottom(name.rect) + between, "the title 1 under the name");
    close(title.rect[3], title_size * type_::LEADING, "the title on the body's line");
    close(head.rect[3], 2.0 * pad[0] + who.rect[3] + 1.0, "8 above and below the who column, and the hairline");
    painted_in("beside-name", at(name_size), at(13.0), name_ink);
    painted_in("beside-title", at(title_size), at(title_size).mono(), title_ink);
}

// `.lc-viewer__action` / `.lc-viewer__close` (shell.css:21173-21190): 13 icons (maximize, ×) in 3 of padding with the
// control radius, muted; under the pointer primary on `--lc-bg-control`. Named "Open it here" and "Close", titled "Open
// it here, to answer it" and "Close" (BesideConversation.tsx:70-75), after `.lc-viewer__spacer` (:21169) at the right.
// case: names whose conversation it is, and offers to open it here or close it
#[test]
fn open_here_and_close_are_13_icons_at_the_right_titled_as_electrons() {
    let pad = length(&css(VIEWER_ACTION, "padding"));
    let radius = length(&css(VIEWER_ACTION, "border-radius"));
    let rest = colour(&css(VIEWER_ACTION, "color"));
    let lit_fill = colour(&css(".lc-viewer__action:hover,\n.lc-viewer__close:hover", "background"));
    let gap = length(&css(".lc-viewer__head", "gap"));
    let head_px = length(css(".lc-viewer__head", "padding").split_whitespace().nth(1).unwrap());
    let mut rt = panel(with_sable("completed"));
    let head = info(&rt, "beside-head");
    let open = info(&rt, "beside-open-here");
    let x = info(&rt, "beside-close");
    close(right(x.rect), right(head.rect) - head_px, "× 12 in from the right");
    close(x.rect[0], right(open.rect) + gap, "open, then ×, 6 apart");
    for (key, name, title) in [("beside-open-here", BESIDE_OPEN_HERE, "Open it here, to answer it"), ("beside-close", "Close", "Close")] {
        let b = info(&rt, key);
        close(b.rect[2], 13.0 + 2.0 * pad, key);
        close(b.rect[3], 13.0 + 2.0 * pad, key);
        assert_eq!((b.radius, b.fill.a, b.role), (radius, 0.0, "button"));
        assert_eq!((b.label.as_deref(), b.help.as_deref()), (Some(name), Some(title)));
        let glyph = &inside(&rt, key)[0];
        assert_eq!(glyph.text_color.or(Some(glyph.fill)), Some(rest), "{key} muted");
    }
    assert!(!texts(&rt).iter().any(|w| w == "Open it here" || w == "Close"), "icons, not words");
    let (cx, cy) = (open.rect[0] + open.rect[2] / 2.0, open.rect[1] + open.rect[3] / 2.0);
    rt.pointer_move(cx, cy);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let lit = lit_fill.premul(1.0);
    assert!(
        rt.instances.iter().any(|i| (0..4).all(|k| (i.rect[k] - open.rect[k]).abs() < 0.75) && i.fill.iter().zip(lit).all(|(a, b)| (a - b).abs() < 1e-3)),
        "the control fill under the pointer"
    );
}

// BesideConversation.tsx:41, 64: the face works while the run goes (`starting`, `running`, `cancelling`) and rests
// otherwise; with no teammate to show there is no face, and the name falls back to "Conversation".
#[test]
fn the_face_works_while_the_run_goes_and_there_is_none_without_an_owner() {
    for (state, activity) in [("running", FaceActivity::Working), ("starting", FaceActivity::Working), ("cancelling", FaceActivity::Working), ("completed", FaceActivity::Idle), ("cancelled", FaceActivity::Idle)] {
        let rt = panel(with_sable(state));
        assert_eq!(rt.state.bot_stage.desired_activity("beside-tm_sable"), Some(activity), "{state}");
    }
    let mut s = with_sable("running");
    s.beside.as_mut().unwrap().owner_name = None;
    let rt = panel(s);
    assert!(!has(&rt, "beside-face"));
    assert_eq!(info(&rt, "beside-name").text.as_deref(), Some(BESIDE_FALLBACK_NAME));
}

// "Open it here" swaps the conversation beside into the middle (BesideConversation.tsx:19-20, 70); a press made after
// the panel was closed, before the window draws again, opens nothing.
#[test]
fn open_here_puts_it_in_the_middle_and_opens_nothing_once_it_was_closed() {
    let mut rt = panel(with_sable("completed"));
    queue(&mut rt, "beside-open-here");
    assert!(rt.state.beside.is_none(), "it leaves the panel");
    assert_eq!(rt.state.selected, 1, "Sable's conversation is in the middle");
    assert_eq!(rt.state.conversations.get("tm_sable").and_then(|c| c.conversation_id.as_deref()), Some("mission_sable"));

    let mut rt = panel(with_sable("completed"));
    rt.state.beside = None;
    queue(&mut rt, "beside-open-here");
    assert_eq!(rt.state.selected, 0, "Wren stays in the middle");
    assert!(!rt.state.conversations.contains_key("tm_sable"));
}

// Close shuts the panel at once (BesideConversation.tsx:73), whichever conversation is beside when it is pressed.
#[test]
fn close_shuts_the_panel_at_once() {
    let mut rt = panel(with_sable("completed"));
    queue(&mut rt, "beside-close");
    assert!(rt.state.beside.is_none());
    rt.frame(0.3);
    assert!(!has(&rt, "beside-panel"));
    let mut rt = panel(with_sable("completed"));
    rt.state.beside.as_mut().unwrap().mission_id = "mission_other".into();
    queue(&mut rt, "beside-close");
    assert!(rt.state.beside.is_none(), "the conversation beside now is closed");
    assert_eq!(rt.state.selected, 0, "and nothing is opened");
}

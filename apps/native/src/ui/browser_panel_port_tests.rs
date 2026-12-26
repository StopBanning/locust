//! The browser panel rows of the 30 Nov redraw audit (`reference/redraw-audit/half-1.md`, "components/BrowserPanel.tsx"),
//! measured on the panel as the window draws it against Electron's stylesheet (`shell.css` and `tokens.css` beside this
//! app; the rules read here are 3f8b2e0b2's word for word, named by selector and their 3f8b2e0b2 line), and its presses
//! made after the state they depend on has changed, before the window draws again.
use super::*;
use crate::browser::{Command, Profile};
use rune::{Env, ElementInfo, Runtime};
use serde_json::{Value, json};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const PANEL_TSX_WORDS: &str = "BrowserPanel.tsx at 3f8b2e0b2";

/// What `prop` is in the last rule written exactly `selector { … }` (one line or many) that sets it.
fn css(selector: &str, prop: &str) -> String {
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
            return value.trim().to_owned();
        }
        before = at;
    }
    panic!("no {prop} in {selector}")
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

/// The box sides `padding` names, as top, right, bottom, left.
fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        _ => panic!("{value}"),
    }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// A 1px solid edge in `border-bottom` / `border-left`: its colour.
fn hairline(value: &str) -> Color {
    let parts: Vec<&str> = value.split_whitespace().collect();
    assert_eq!(parts[..2], ["1px", "solid"], "{value}");
    colour(parts[2])
}

/// The app's fonts, glyphs rasterised as `smoothing` has it (`On` is macOS's default, `Off` the default elsewhere).
fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

/// The panel open beside an empty conversation `w` wide, after `prep`.
fn panel_in(w: f32, smoothing: rune::FontSmoothing, prep: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    crate::invariants::lock(&s.browser.host).open = true;
    prep(&mut s);
    let mut rt = Runtime::with_text(
        s,
        |s, _| row().w_full().h_full().child(el().key("middle").grow(1.).h_full()).child(browser_panel::view(s, &Palette::new(true)).unwrap_or_else(col)),
        (w, 800.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    rt.frame(0.0);
    rt.frame(0.3);
    rt
}

fn panel(prep: impl FnOnce(&mut State)) -> Runtime<State> {
    panel_in(1200.0, rune::FontSmoothing::default(), prep)
}

/// A shared tab on `url` called `title`, chosen.
fn tab(s: &mut State, title: &str, url: &str) -> u64 {
    let mut h = crate::invariants::lock(&s.browser.host);
    let id = h.add(Profile(None)).unwrap();
    let t = h.tabs.iter_mut().find(|t| t.id == id).unwrap();
    t.title = title.into();
    t.url = url.into();
    id
}

/// Wren, with its own sign-ins, in `hue`.
fn wren(s: &mut State, hue: &str) {
    crate::invariants::lock(&s.browser.host).profiles = vec![("tm_wren".into(), "Wren".into())];
    s.browser.hues = vec![("tm_wren".into(), hue.into())];
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn said(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// The element's child that is drawn inside it with words or a glyph (its first descendant).
fn inside(rt: &Runtime<State>, key: &str) -> Vec<ElementInfo> {
    let els = rt.elements();
    let path = format!("{}/", info(rt, key).path);
    els.into_iter().filter(|e| !e.exiting && e.path.starts_with(&path)).collect()
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| node(child, key))
}

fn a11y(rt: &Runtime<State>, key: &str) -> Value {
    node(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("{key} is not in the tree")).clone()
}

fn states(n: &Value) -> Vec<String> {
    n["states"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect()
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

/// The size a drawn text is at, as the window's accessibility tree gives it.
fn size_of(rt: &Runtime<State>, e: &ElementInfo) -> f32 {
    let tree: Vec<Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    let node = tree.iter().find(|n| n["p"] == e.path).unwrap_or_else(|| panic!("{:?} is not in the tree", e.text));
    node["s"].as_f64().unwrap() as f32
}

/// The glyphs painted over `r`, left to right: each mask's place from `r`'s left edge, its width and height.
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

/// Electron's `words` painted in `style` and `ink` from `at` across the window, rasterised as `smoothing` has it: masks
/// depend on the ink and on where a pen falls in the pixel, so words painted alike match the drawn words only where the
/// style does, on every platform.
fn painted_as(words: &str, style: rune::TextStyle, ink: Color, at: f32, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), style, ink, at),
        |(words, style, ink, at): &(String, rune::TextStyle, Color, f32), _| {
            row().pl(*at).child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap())
        },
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

/// The drawn words `e` against Electron's in `style`, in both smoothings, and against the same words one step off in
/// size, so the probe tells the sizes apart.
fn painted_in(prep: impl Fn(&mut State) + Copy, key_or_words: &str, style: rune::TextStyle, ink: Color) {
    for smoothing in SMOOTHINGS {
        let rt = panel_in(1200.0, smoothing, prep);
        let e = rt.elements().into_iter().find(|e| !e.exiting && (e.key.as_deref() == Some(key_or_words) || e.text.as_deref() == Some(key_or_words)))
            .unwrap_or_else(|| panic!("no {key_or_words}"));
        let words = e.text.clone().unwrap();
        // The address field's words start inside its 1 edge and 8 of padding (`.lc-browser__address`).
        let x0 = if e.key.as_deref() == Some("browser-address") { e.rect[0] + 1.0 + 8.0 } else { e.rect[0] };
        let drawn = glyphs_over(&rt.instances, [x0, e.rect[1], e.rect[2] - (x0 - e.rect[0]), e.rect[3]]);
        assert!(same_glyphs(&drawn, &painted_as(&words, style, ink, x0, smoothing)), "{words:?} in Electron's style ({smoothing:?})");
        let off = rune::TextStyle { size: style.size + 1.0, ..style };
        assert!(!same_glyphs(&drawn, &painted_as(&words, off, ink, x0, smoothing)), "the probe tells {words:?}'s size apart ({smoothing:?})");
    }
}

/// A style at `size` with the body's line (`font: inherit`), in `family`.
fn at(size: f32, mono: bool) -> rune::TextStyle {
    let style = rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING);
    if mono { style.mono() } else { style }
}

/// The instance an element's own box draws in: (fill, border), premultiplied.
fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    rt.instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH)
        .map(|i| (i.fill, i.border))
}

fn near(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4), "{what}: {a:?} against Electron's {b:?}");
}

fn queue(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    let found = rt.element_at(x, y).unwrap();
    assert!(found.path().split('/').any(|part| part == key), "{key} is under {:?}", found.path());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // The press is handled at the start of the next frame, against the state as it is then.
    rt.frame(0.0);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    queue(rt, key);
    rt.frame(0.3);
}

/// Changes the browser as the window learns of it, so the next frame draws it.
fn redraw(rt: &mut Runtime<State>, f: impl FnOnce(&mut crate::browser::Host) + Send + 'static) {
    rt.update(move |s, _| f(&mut crate::invariants::lock(&s.browser.host)));
    rt.frame(0.3);
}

fn help(rt: &Runtime<State>, key: &str) -> Option<String> {
    info(rt, key).help
}

fn host(rt: &Runtime<State>) -> std::sync::MutexGuard<'_, crate::browser::Host> {
    crate::invariants::lock(&rt.state.browser.host)
}

fn loads(rt: &Runtime<State>) -> Vec<String> {
    host(rt).tabs.iter().flat_map(|t| t.commands.iter()).filter_map(|c| if let Command::Load(a) = c { Some(a.clone()) } else { None }).collect()
}

// `.lc-viewer` (shell.css:20883-20903 at 3f8b2e0b2): `width: var(--lc-viewer-width)`, `clamp(420px, 44vw, 520px)`
// (tokens.css:655), `flex: none`, a 1 `--lc-border-hairline` on its left, on `--lc-bg-chrome`; `.lc-browser`
// (shell.css:24672) a column. Rust's old pane was a fixed 440 on `p.field`, padded 10.
#[test]
fn the_pane_is_the_viewer_width_on_the_chrome_ground_with_a_hairline_on_its_left() {
    assert_eq!(css(".lc-viewer", "width"), "var(--lc-viewer-width)");
    assert_eq!(css(".lc-viewer", "flex"), "none");
    let clamp = token("viewer-width");
    let inner = clamp.strip_prefix("clamp(").and_then(|c| c.strip_suffix(')')).expect("a clamp");
    let parts: Vec<&str> = inner.split(", ").collect();
    let (least, most) = (length(parts[0]), length(parts[2]));
    let share: f32 = parts[1].strip_suffix("vw").unwrap().parse::<f32>().unwrap() / 100.0;
    let ground = colour(&css(".lc-viewer", "background"));
    let edge = hairline(&css(".lc-viewer", "border-left"));
    for w in [800.0, 1050.0, 1400.0] {
        let rt = panel_in(w, rune::FontSmoothing::default(), |_| {});
        let pane = info(&rt, "browser-panel");
        close(pane.rect[2], (w * share).clamp(least, most), &format!("the pane at a {w} window"));
        close(right(pane.rect), w, "against the window's right edge");
        assert_eq!(pane.fill, ground, "the chrome ground");
        assert_eq!((pane.border, pane.border_width), (edge, 1.0), "the hairline");
        // The hairline is the left edge only: the head starts one in from it.
        close(info(&rt, "browser-head").rect[0], pane.rect[0] + 1.0, "inside the left hairline");
        close(info(&rt, "browser-head").rect[2], pane.rect[2] - 1.0, "the bands run edge to edge");
    }
}

// `.lc-viewer__head` (shell.css:21152-21159): `gap: var(--lc-space-3)`, `padding: var(--lc-space-4) var(--lc-space-5)`, a
// hairline under it; `.lc-viewer__name` (:21161-21167) primary at `--lc-text-body`; `.lc-browser__partition` (:24673) mono
// at `--lc-text-mono-caption` muted, `margin-left: 8px`; `.lc-viewer__spacer` (:21169) takes the rest, so + and × sit
// at the right (BrowserPanel.tsx:203-255).
#[test]
fn the_head_names_the_browser_and_its_isolated_session_and_puts_new_tab_and_hide_at_the_right() {
    let gap = length(&css(".lc-viewer__head", "gap"));
    let [py, px, _, _] = sides(&format!("{} {}", css(".lc-viewer__head", "padding").split_whitespace().next().unwrap(), css(".lc-viewer__head", "padding").split_whitespace().nth(1).unwrap()));
    let line = hairline(&css(".lc-viewer__head", "border-bottom"));
    let name_ink = colour(&css(".lc-viewer__name", "color"));
    let name_size = length(&css(".lc-viewer__name", "font-size"));
    assert_eq!(css(".lc-browser__partition", "font-family"), "var(--lc-font-mono)");
    let part_size = length(&css(".lc-browser__partition", "font-size"));
    let part_ink = colour(&css(".lc-browser__partition", "color"));
    let part_left = length(&css(".lc-browser__partition", "margin-left"));
    assert_eq!(css(".lc-viewer__spacer", "flex"), "1");
    let rt = panel(|_| {});
    let head = info(&rt, "browser-head");
    assert_eq!((head.border, head.border_width), (line, 1.0));
    let name = said(&rt, "Browser");
    assert_eq!(name.text_color, Some(name_ink));
    close(size_of(&rt, &name), name_size, "the name's size");
    close(name.rect[0], head.rect[0] + px, "12 in from the head's left");
    let part = info(&rt, "browser-partition");
    let words = said(&rt, "Isolated session");
    assert_eq!(words.text_color, Some(part_ink));
    close(size_of(&rt, &words), part_size, "the partition's size");
    close(part.rect[0], right(name.rect) + gap + part_left, "the head's gap and its own margin after the name");
    assert_eq!(help(&rt, "browser-partition").as_deref().unwrap(), "Isolated Chromium session (persist:locust-browser). Separate from your Chrome profile and cookies.");
    let plus = info(&rt, "browser-new-tab");
    let hide = info(&rt, "browser-hide");
    close(right(hide.rect), right(head.rect) - px, "× 12 in from the head's right");
    close(hide.rect[0], right(plus.rect) + gap, "+ then ×, the head's gap apart");
    close(head.rect[3], py * 2.0 + plus.rect[3].max(name_size * type_::LEADING) + 1.0, "8 above and below, and the hairline");
    painted_in(|_| {}, "Browser", at(name_size, false), name_ink);
    painted_in(|_| {}, "Isolated session", at(part_size, true), part_ink);
}

// `.lc-viewer__action` / `.lc-viewer__close` (shell.css:21173-21184): a 13 icon (BrowserPanel.tsx:236, 249) in
// `padding: 3px`, `border-radius: var(--lc-radius-control)`, transparent, `--lc-text-muted`; under the pointer (:21186-21190)
// `--lc-text-primary` on `--lc-bg-control`. + is named "New browser tab", titled "New tab"; × "Hide browser", titled
// "Hide browser (tabs stay open)".
#[test]
fn new_tab_and_hide_are_13_icons_in_3_of_padding_muted_and_primary_on_the_control_fill_under_the_pointer() {
    let pad = length(&css(".lc-viewer__action,\n.lc-viewer__close", "padding"));
    let radius = length(&css(".lc-viewer__action,\n.lc-viewer__close", "border-radius"));
    let rest = colour(&css(".lc-viewer__action,\n.lc-viewer__close", "color"));
    let lit = colour(&css(".lc-viewer__action:hover,\n.lc-viewer__close:hover", "color"));
    let lit_fill = colour(&css(".lc-viewer__action:hover,\n.lc-viewer__close:hover", "background"));
    let mut rt = panel(|_| {});
    for (key, name, title) in [("browser-new-tab", "New browser tab", "New tab"), ("browser-hide", "Hide browser", "Hide browser (tabs stay open)")] {
        let b = info(&rt, key);
        close(b.rect[2], 13.0 + 2.0 * pad, &format!("{key}'s width"));
        close(b.rect[3], 13.0 + 2.0 * pad, &format!("{key}'s height"));
        assert_eq!(b.radius, radius, "{key}'s radius");
        assert_eq!(b.fill.a, 0.0, "{key} has no fill at rest");
        let glyph = &inside(&rt, key)[0];
        assert_eq!(glyph.text_color.or(Some(glyph.fill)), Some(rest), "{key} muted at rest");
        let n = a11y(&rt, key);
        assert_eq!((n["role"].as_str(), n["name"].as_str(), help(&rt, key).as_deref()), (Some("button"), Some(name), Some(title)));
    }
    let hide = info(&rt, "browser-hide");
    rt.pointer_move(hide.rect[0] + hide.rect[2] / 2.0, hide.rect[1] + hide.rect[3] / 2.0);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let lit_box = painted(&rt, info(&rt, "browser-hide").rect).expect("the hovered button paints a box").0;
    near(lit_box, lit_fill, "the control fill under the pointer");
    // The elements list reports the resting ink; the painted icon carries the lit one.
    let glyph = inside(&rt, "browser-hide")[0].rect;
    let ink = lit.premul(1.0);
    assert!(
        rt.instances.iter().any(|i| (0..4).all(|k| (i.rect[k] - glyph[k]).abs() < 0.75) && i.fill.iter().zip(ink).all(|(a, b)| (a - b).abs() < 1e-3)),
        "the × is painted primary under the pointer"
    );
}

// `.lc-browser__partition.is-own` (shell.css:24683-24684): `--lc-text-secondary`, a 6 round `::before` in `--lc-tab-hue`
// 6 before the words; the words "<name>'s sign-ins", titled "<name>'s own sign-ins, apart from yours and every other
// teammate's." (BrowserPanel.tsx:213-219), the hue the teammate's (`--lc-hue-<hue>`, :216).
#[test]
fn a_teammates_tab_names_its_sign_ins_in_secondary_after_its_hue_dot() {
    let ink = colour(&css(".lc-browser__partition.is-own", "color"));
    let gap = length(&css(".lc-browser__partition.is-own", "gap"));
    let dot = length(&css(".lc-browser__partition.is-own::before", "width"));
    assert_eq!(css(".lc-browser__partition.is-own::before", "border-radius"), "50%");
    let hue = colour(&token("hue-teal"));
    let prep = |s: &mut State| {
        wren(s, "teal");
        crate::invariants::lock(&s.browser.host).add(Profile(Some("tm_wren".into()))).unwrap();
    };
    let rt = panel(prep);
    let words = said(&rt, "Wren's sign-ins");
    assert_eq!(words.text_color, Some(ink));
    let mark = info(&rt, "browser-partition-hue");
    assert_eq!((mark.rect[2], mark.rect[3], mark.radius, mark.fill), (dot, dot, dot / 2.0, hue));
    close(words.rect[0], right(mark.rect) + gap, "6 after the dot");
    assert_eq!(help(&rt, "browser-partition").as_deref().unwrap(), "Wren's own sign-ins, apart from yours and every other teammate's.");
    painted_in(prep, "Wren's sign-ins", at(length(&css(".lc-browser__partition", "font-size")), true), ink);
    // A hue that is not one of the eleven takes the panel's value before one is set (shell.css:24681).
    let rt = panel(|s| {
        wren(s, "plaid");
        crate::invariants::lock(&s.browser.host).add(Profile(Some("tm_wren".into()))).unwrap();
    });
    assert_eq!(info(&rt, "browser-partition-hue").fill, colour(&css(".lc-browser", "--lc-tab-hue")));
}

// BrowserPanel.tsx:226-243: with no teammate that signs in on its own, + opens a shared tab at once; with one, it opens
// the whose-tab row instead (`aria-haspopup="menu"`, `aria-expanded`).
#[test]
fn new_tab_opens_a_tab_at_once_unless_a_teammate_has_its_own_sign_ins() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    queue(&mut rt, "browser-new-tab");
    assert_eq!(host(&rt).tabs.len(), 2, "a tab at once, before the window draws again");
    assert!(!rt.state.browser.menu);
    rt.frame(0.3);
    assert!(!has(&rt, "browser-new-tab-menu"));
    assert!(!states(&a11y(&rt, "browser-new-tab")).iter().any(|s| s.contains("expanded")), "no menu to say is open or shut");

    let mut rt = panel(|s| wren(s, "teal"));
    assert!(states(&a11y(&rt, "browser-new-tab")).iter().any(|s| s == "collapsed"), "{:?}", states(&a11y(&rt, "browser-new-tab")));
    queue(&mut rt, "browser-new-tab");
    assert!(host(&rt).tabs.is_empty(), "no tab yet: + asks whose tab it is");
    assert!(rt.state.browser.menu);
    rt.frame(0.3);
    assert!(has(&rt, "browser-new-tab-menu"));
    assert!(states(&a11y(&rt, "browser-new-tab")).iter().any(|s| s == "expanded"));
}

// `.lc-browser__newtabmenu` (shell.css:24686): `gap: 4px`, `padding: 6px 10px`, a hairline under it, on `--lc-bg-raised`;
// its buttons (:24687) `gap: 6px`, a 1 `--lc-border-control` edge, `--lc-radius-control`, `padding: 4px 8px`,
// `--lc-text-primary` at `--lc-text-description`; `.lc-browser__hue` (:24689) a 6 round dot. The rows are "New tab" and
// "As <name>" (BrowserPanel.tsx:262-283); the teammate's own-sign-ins switch is in the teammate's dialog, not here.
#[test]
fn the_whose_tab_row_is_a_raised_band_of_bordered_new_tab_and_as_name_buttons() {
    let gap = length(&css(".lc-browser__newtabmenu", "gap"));
    let [py, px, _, _] = sides(&css(".lc-browser__newtabmenu", "padding"));
    let line = hairline(&css(".lc-browser__newtabmenu", "border-bottom"));
    let ground = colour(&css(".lc-browser__newtabmenu", "background"));
    let b = ".lc-browser__newtabmenu button";
    let inner = length(&css(b, "gap"));
    let edge = hairline(&css(b, "border"));
    let radius = length(&css(b, "border-radius"));
    let [bpy, bpx, _, _] = sides(&css(b, "padding"));
    let ink = colour(&css(b, "color"));
    let size = length(&css(b, "font-size"));
    let dot = length(&css(".lc-browser__hue", "width"));
    let hue = colour(&token("hue-rose"));
    let prep = |s: &mut State| {
        wren(s, "rose");
        s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
        s.browser.menu = true;
    };
    let rt = panel(prep);
    let menu = info(&rt, "browser-new-tab-menu");
    assert_eq!((menu.fill, menu.border, menu.border_width), (ground, line, 1.0));
    assert_eq!(a11y(&rt, "browser-new-tab-menu")["role"], "menu");
    let shared = info(&rt, "browser-new-tab-shared");
    let as_wren = info(&rt, "browser-new-tab-as-tm_wren");
    close(shared.rect[0], menu.rect[0] + px, "10 in");
    close(shared.rect[1], menu.rect[1] + py, "6 down");
    close(as_wren.rect[0], right(shared.rect) + gap, "4 apart");
    for (key, words) in [("browser-new-tab-shared", "New tab"), ("browser-new-tab-as-tm_wren", "As Wren")] {
        let button = info(&rt, key);
        assert_eq!((button.border, button.border_width, button.radius), (edge, 1.0, radius), "{key}'s edge");
        let label = said(&rt, words);
        assert_eq!(label.text_color, Some(ink));
        close(right(label.rect), right(button.rect) - bpx - 1.0, "8 of padding inside the edge");
        close(button.rect[3], 2.0 * (bpy + 1.0) + size * type_::LEADING, "4 above and below inside the edge");
        assert_eq!(a11y(&rt, key)["role"], "menu-item");
    }
    let mark = inside(&rt, "browser-new-tab-as-tm_wren").into_iter().find(|e| e.rect[2] == dot).expect("Wren's hue dot");
    assert_eq!((mark.rect[3], mark.radius, mark.fill), (dot, dot / 2.0, hue));
    close(said(&rt, "As Wren").rect[0], right(mark.rect) + inner, "6 after the dot");
    let words = texts(&rt);
    assert!(!words.iter().any(|w| w.contains("Own browser sign-ins") || w.starts_with("New tab as")), "{words:?}");
    painted_in(prep, "As Wren", at(size, false), ink);
}

// BrowserPanel.tsx:268-276: a row in it closes the row and opens the tab as that teammate.
#[test]
fn as_a_teammate_opens_its_tab_in_its_own_sign_ins_and_closes_the_row() {
    let mut rt = panel(|s| {
        wren(s, "teal");
        s.browser.menu = true;
    });
    queue(&mut rt, "browser-new-tab-as-tm_wren");
    assert_eq!(host(&rt).tabs.iter().map(|t| t.profile.clone()).collect::<Vec<_>>(), vec![Profile(Some("tm_wren".into()))]);
    assert!(!rt.state.browser.menu, "the row closes at once");
    rt.frame(0.3);
    assert!(!has(&rt, "browser-new-tab-menu"));
    queue(&mut rt, "browser-new-tab");
    rt.frame(0.3);
    queue(&mut rt, "browser-new-tab-shared");
    let h = host(&rt);
    assert_eq!(h.tabs.len(), 2);
    assert_eq!(h.tabs[1].profile, Profile(None), "New tab is the shared sign-ins");
}

// `.lc-browser__tabs` (shell.css:24674): a hairline under it; `.lc-browser__tab button` (:24676) `padding: 6px 8px`,
// `--lc-text-muted` at `--lc-text-description`, transparent; `[role='tab']` (:24677) `max-width: 200px` with an ellipsis;
// `[aria-selected='true']` (:24678) `--lc-bg-selected` in `--lc-text-primary`. The tab says its title or "New Tab", never
// "Loading…" (BrowserPanel.tsx:313); its × a 12 icon named "Close <title> tab", titled "Close tab" (:315-325).
#[test]
fn tabs_are_13_padded_6_by_8_the_chosen_one_on_the_selected_fill_cut_at_200_with_an_ellipsis() {
    let line = hairline(&css(".lc-browser__tabs", "border-bottom"));
    let t = ".lc-browser__tab button";
    let [py, px, _, _] = sides(&css(t, "padding"));
    let rest = colour(&css(t, "color"));
    let size = length(&css(t, "font-size"));
    let most = length(&css(".lc-browser__tab [role='tab']", "max-width"));
    assert_eq!(css(".lc-browser__tab [role='tab']", "text-overflow"), "ellipsis");
    let chosen_fill = colour(&css(".lc-browser__tab [aria-selected='true']", "background"));
    let chosen_ink = colour(&css(".lc-browser__tab [aria-selected='true']", "color"));
    let long = "A page whose title runs on far past the two hundred points a tab may take in the strip";
    let prep = |s: &mut State| {
        let first = tab(s, long, "https://example.com/long");
        tab(s, "", "");
        let mut h = crate::invariants::lock(&s.browser.host);
        h.tabs[1].loading = true;
        h.active = Some(first);
    };
    let rt = panel(prep);
    let strip = info(&rt, "browser-tabs");
    assert_eq!((strip.border, strip.border_width), (line, 1.0));
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    let chosen = info(&rt, &format!("browser-tab-{}", ids[0]));
    let other = info(&rt, &format!("browser-tab-{}", ids[1]));
    close(chosen.rect[2], most, "the long title's tab is no wider than 200");
    assert_eq!(chosen.fill, chosen_fill);
    assert_eq!(other.fill.a, 0.0, "the other tab has no fill");
    let words = &inside(&rt, &format!("browser-tab-{}", ids[0]))[0];
    assert_eq!(words.text_color, Some(chosen_ink));
    close(words.rect[0], chosen.rect[0] + px, "8 in");
    close(words.rect[1], chosen.rect[1] + py, "6 down");
    let glyphs = glyphs_over(&rt.instances, words.rect);
    assert!(glyphs.iter().all(|g| g[0] + g[1] <= words.rect[2] + 0.5), "cut inside the tab");
    assert!(texts(&rt).iter().any(|w| w == long), "the whole title is the tab's text, cut only where it is drawn");
    let untitled = said(&rt, "New Tab");
    assert_eq!(untitled.text_color, Some(rest), "a tab not chosen is muted");
    assert!(!texts(&rt).iter().any(|w| w == "Loading…"), "a loading tab keeps its title");
    let x = a11y(&rt, &format!("browser-tab-close-{}", ids[1]));
    assert_eq!((x["name"].as_str(), help(&rt, &format!("browser-tab-close-{}", ids[1])).as_deref()), (Some("Close New Tab tab"), Some("Close tab")));
    let close_box = info(&rt, &format!("browser-tab-close-{}", ids[1]));
    close(close_box.rect[2], 12.0 + 2.0 * px, "a 12 × padded 8 across");
    let n = a11y(&rt, &format!("browser-tab-{}", ids[0]));
    assert_eq!((n["role"].as_str(), help(&rt, &format!("browser-tab-{}", ids[0])).as_deref()), (Some("tab"), Some("https://example.com/long")));
    painted_in(prep, "New Tab", at(size, false), rest);
}

// `.lc-browser__tab.is-own` (shell.css:24682): `box-shadow: inset 0 -2px 0 var(--lc-tab-hue)`, a 2 line in the
// teammate's hue inside the tab's foot; titled "<name>'s sign-ins · <address>" (BrowserPanel.tsx:304).
#[test]
fn a_teammates_tab_is_underlined_2_in_its_hue_inside_its_foot() {
    assert_eq!(css(".lc-browser__tab.is-own", "box-shadow"), "inset 0 -2px 0 var(--lc-tab-hue)");
    let hue = colour(&token("hue-violet"));
    let rt = panel(|s| {
        wren(s, "violet");
        tab(s, "Shared", "https://example.com/");
        let mut h = crate::invariants::lock(&s.browser.host);
        let id = h.add(Profile(Some("tm_wren".into()))).unwrap();
        let t = h.tabs.iter_mut().find(|t| t.id == id).unwrap();
        t.title = "Mail".into();
        t.url = "https://mail.example.com/".into();
    });
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    let own = info(&rt, &format!("browser-tab-row-{}", ids[1]));
    let line = info(&rt, &format!("browser-tab-underline-{}", ids[1]));
    assert_eq!(line.fill, hue, "the hue line is drawn");
    close(line.rect[0], own.rect[0], "line starts at title edge");
    close(right(line.rect), right(own.rect), "line ends at close edge");
    close(bottom(line.rect), bottom(own.rect), "line is inside the tab");
    close(line.rect[3], 2.0, "line height");
    let words = info(&rt, &format!("browser-tab-{}", ids[1]));
    close(bottom(words.rect), bottom(own.rect), "inset: the line takes no room under the tab");
    let shared = info(&rt, &format!("browser-tab-row-{}", ids[0]));
    assert_eq!(shared.border_width, 0.0, "a shared tab has no line");
    assert_eq!(help(&rt, &format!("browser-tab-{}", ids[1])).as_deref(), Some("Wren's sign-ins · https://mail.example.com/"));
}

// `.lc-browser__tab { flex: none }` (shell.css:24689): alone in the strip, a teammate's tab still ends at its own ×, and
// so does its line. Seen 23 Dec in the light theme: the line ran on under the empty part of the strip.
#[test]
fn a_teammates_only_tab_is_as_wide_as_its_title_and_its_close() {
    assert_eq!(css(".lc-browser__tabs", "display"), "flex");
    let rt = panel(|s| {
        wren(s, "violet");
        let mut h = crate::invariants::lock(&s.browser.host);
        let id = h.add(Profile(Some("tm_wren".into()))).unwrap();
        let t = h.tabs.iter_mut().find(|t| t.id == id).unwrap();
        t.title = "Mail".into();
        t.url = "https://mail.example.com/".into();
    });
    let id = host(&rt).tabs[0].id;
    let own = info(&rt, &format!("browser-tab-row-{id}"));
    let line = info(&rt, &format!("browser-tab-underline-{id}"));
    close(line.rect[3], 2.0, "it has its owner's line");
    close(line.rect[0], own.rect[0], "the line begins with the tab");
    close(right(line.rect), right(own.rect), "the line spans the tab");
    close(right(own.rect), right(info(&rt, &format!("browser-tab-close-{id}")).rect), "the line ends with the tab");
    assert!(right(info(&rt, "browser-tabs").rect) > right(own.rect) + 100.0, "the strip goes on beyond it");
}

// BrowserPanel.tsx:203-390: head, the whose-tab row, the tabs, then one address bar; `.lc-browser__bar` (shell.css:24690)
// `gap: 6px`, `padding: 6px 10px`, a hairline under it. Back, Forward, Reload and the point button sit in it with the
// address and Go.
#[test]
fn head_row_tabs_then_one_bar_holding_back_forward_reload_point_address_and_go() {
    let gap = length(&css(".lc-browser__bar", "gap"));
    let [py, px, _, _] = sides(&css(".lc-browser__bar", "padding"));
    let line = hairline(&css(".lc-browser__bar", "border-bottom"));
    let rt = panel(|s| {
        wren(s, "teal");
        s.browser.menu = true;
        tab(s, "Example", "https://example.com/");
    });
    let order: Vec<f32> = ["browser-head", "browser-new-tab-menu", "browser-tabs", "browser-bar", "browser-viewport"].iter().map(|k| info(&rt, k).rect[1]).collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    for pair in [["browser-head", "browser-new-tab-menu"], ["browser-new-tab-menu", "browser-tabs"], ["browser-tabs", "browser-bar"], ["browser-bar", "browser-viewport"]] {
        close(info(&rt, pair[1]).rect[1], bottom(info(&rt, pair[0]).rect), &format!("{} straight under {}", pair[1], pair[0]));
    }
    let bar = info(&rt, "browser-bar");
    assert_eq!((bar.border, bar.border_width), (line, 1.0));
    let row: Vec<[f32; 4]> = ["browser-back", "browser-forward", "browser-reload", "browser-point", "browser-address", "browser-go"].iter().map(|k| info(&rt, k).rect).collect();
    close(row[0][0], bar.rect[0] + px, "10 in");
    for w in row.windows(2) {
        close(w[1][0], right(w[0]) + gap, "6 apart, left to right");
    }
    close(right(row[5]), right(bar.rect) - px, "Go 10 in from the right");
    let tallest = info(&rt, "browser-go").rect[3].max(info(&rt, "browser-address").rect[3]);
    close(bar.rect[3], tallest + 2.0 * py + 1.0, "6 above and below the tallest, and the hairline");
}

// Not in BrowserPanel.tsx: "Forget sign-ins", the "Local preview · web requests are blocked" line and the one-line
// "Open a page to browse here."; nor the switch each teammate's dialog holds.
#[test]
fn the_panel_draws_nothing_electrons_panel_lacks() {
    let rt = panel(|s| {
        wren(s, "teal");
        let mut h = crate::invariants::lock(&s.browser.host);
        let id = h.add(Profile(Some("tm_wren".into()))).unwrap();
        h.tabs.iter_mut().find(|t| t.id == id).unwrap().url = "locust-page://preview/index.html".into();
    });
    let words = texts(&rt);
    for gone in ["Forget sign-ins", "Local preview · web requests are blocked", "Open a page to browse here."] {
        assert!(!words.iter().any(|w| w == gone), "{gone:?} in {words:?}");
    }
    let rt = panel(|_| {});
    assert!(!texts(&rt).iter().any(|w| w == "Open a page to browse here."));
}

// BrowserPanel.tsx:330-361: Back and Forward are `.lc-viewer__action` arrows (13), disabled while the tab cannot go that
// way; the third is "Reload" (refresh) or, while loading, "Stop loading" (×), name and title alike.
#[test]
fn back_and_forward_are_arrows_disabled_when_the_tab_cannot_go_and_reload_turns_to_stop_loading() {
    let pad = length(&css(".lc-viewer__action,\n.lc-viewer__close", "padding"));
    let rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    for key in ["browser-back", "browser-forward"] {
        assert!(states(&a11y(&rt, key)).iter().any(|s| s == "disabled"), "{key} with nowhere to go");
        close(info(&rt, key).rect[2], 13.0 + 2.0 * pad, key);
    }
    let n = a11y(&rt, "browser-reload");
    assert_eq!((n["name"].as_str(), help(&rt, "browser-reload").as_deref()), (Some("Reload"), Some("Reload")));
    let rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        let mut h = crate::invariants::lock(&s.browser.host);
        h.tabs[0].back = true;
        h.tabs[0].forward = true;
        h.tabs[0].loading = true;
    });
    for key in ["browser-back", "browser-forward"] {
        assert!(!states(&a11y(&rt, key)).iter().any(|s| s == "disabled"), "{key} with somewhere to go");
    }
    let n = a11y(&rt, "browser-reload");
    assert_eq!((n["name"].as_str(), help(&rt, "browser-reload").as_deref()), (Some("Stop loading"), Some("Stop loading")));
    let words: Vec<String> = texts(&rt);
    for word in ["Back", "Forward", "Reload", "Stop"] {
        assert!(!words.iter().any(|w| w == word), "{word} is an icon's name, not words: {words:?}");
    }
}

// `.lc-browser__address` (shell.css:24692): `--lc-bg-field`, `--lc-text-primary`, a 1 `--lc-border-control` edge,
// `--lc-radius-control`, `padding: 5px 8px`, mono at `--lc-text-description`; placeholder "https://example.com,
// localhost:3000, or ./index.html" (BrowserPanel.tsx:380); Go a `.lc-button` (:383; shell.css:686-699): 30 high, 12
// across, `--lc-bg-control` with a `--lc-border-control` edge, `--lc-text-secondary` at 13.
#[test]
fn the_address_is_a_mono_field_with_electrons_placeholder_and_go_is_a_button() {
    let a = ".lc-browser__address";
    let fill = colour(&css(a, "background"));
    let edge = hairline(&css(a, "border"));
    let radius = length(&css(a, "border-radius"));
    let [py, px, _, _] = sides(&css(a, "padding"));
    assert_eq!(css(a, "font-family"), "var(--lc-font-mono)");
    let size = length(&css(a, "font-size"));
    let rt = panel(|s| {
        tab(s, "", "");
    });
    let field = info(&rt, "browser-address");
    assert_eq!((field.fill, field.border, field.border_width, field.radius), (fill, edge, 1.0, radius));
    let n = a11y(&rt, "browser-address");
    assert_eq!(n["name"], "Browser address");
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("https://example.com, localhost:3000, or ./index.html"), "Electron's placeholder");
    close(field.rect[3], 2.0 * (py + 1.0) + size * type_::LEADING, "5 above and below inside the edge, on a 13 line");
    let words = rt.elements().into_iter().find(|e| e.path.starts_with(&field.path) && e.path != field.path && e.text.is_some());
    if let Some(words) = words {
        close(words.rect[0], field.rect[0] + 1.0 + px, "8 in from the edge");
    }
    let go = info(&rt, "browser-go");
    close(go.rect[3], length(&css(".lc-button", "height")), "30 high");
    assert_eq!((go.fill, go.border), (colour(&css(".lc-button", "background")), hairline(&css(".lc-button", "border"))));
    assert_eq!(said(&rt, "Go").text_color, Some(colour(&css(".lc-button", "color"))));
    assert!(!tree.contains("Enter a web address or localhost URL"));
    // The typed address is drawn in mono at 13.
    let prep = |s: &mut State| {
        tab(s, "Example", "https://example.com/");
        s.browser.address.text = "localhost:3000".into();
    };
    painted_in(prep, "localhost:3000", at(size, true), colour(&css(a, "color")));
}

// `.lc-browser__error` (shell.css:24695): `padding: 8px 12px`, a hairline under it, `--lc-red-text` on `--lc-red-tint` at
// `--lc-text-description`, a `role="alert"` band (BrowserPanel.tsx:406-410) after the bar.
#[test]
fn an_address_that_does_not_open_says_so_in_a_red_band_under_the_bar() {
    let e = ".lc-browser__error";
    let [py, px, _, _] = sides(&css(e, "padding"));
    let line = hairline(&css(e, "border-bottom"));
    let ink = colour(&css(e, "color"));
    let ground = colour(&css(e, "background"));
    let size = length(&css(e, "font-size"));
    let mut rt = panel(|s| {
        tab(s, "", "");
        s.browser.address.text = "ftp://example.com/file".into();
    });
    queue(&mut rt, "browser-go");
    let refusal = rt.state.browser.local_error.clone().expect("the address was refused at once");
    rt.frame(0.3);
    let band = info(&rt, "browser-error");
    assert_eq!(band.text.as_deref(), Some(refusal.as_str()));
    assert_eq!((band.fill, band.text_color, band.border, band.border_width), (ground, Some(ink), line, 1.0));
    assert_eq!(a11y(&rt, "browser-error")["role"], "alert");
    close(band.rect[1], bottom(info(&rt, "browser-bar").rect), "straight under the bar");
    close(size_of(&rt, &band), size, "13");
    let glyphs = glyphs_over(&rt.instances, band.rect);
    close(glyphs[0][0], px, "12 in");
    assert!(band.rect[3] >= 2.0 * py + size, "8 above and below");
    assert!(loads(&rt).is_empty(), "nothing went to a site");
    // A press on a tab clears it (BrowserPanel.tsx:307).
    let id = host(&rt).tabs[0].id;
    press(&mut rt, &format!("browser-tab-{id}"));
    assert!(rt.state.browser.local_error.is_none() && !has(&rt, "browser-error"));
}

// `.lc-browser__note` (shell.css:24694): `padding: 8px 12px`, a hairline under it, `--lc-text-muted` at
// `--lc-text-description` on a 1.45 line; the words `browserRuntimeUnsupportedNote` (shared/browser.ts:155-159) for the
// conversation's runtime (BrowserPanel.tsx:51, 404), nothing for one that takes the browser's tools.
#[test]
fn a_runtime_without_per_run_tools_is_told_in_a_muted_note_band() {
    let n = ".lc-browser__note";
    let [_, px, _, _] = sides(&css(n, "padding"));
    let ink = colour(&css(n, "color"));
    let size = length(&css(n, "font-size"));
    let lh: f32 = css(n, "line-height").parse().unwrap();
    let with = |runtime: &'static str| {
        move |s: &mut State| {
            s.teammates.push(Teammate { id: "tm".into(), name: "Codec".into(), role: String::new(), runtime: Some(runtime.into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
            s.conversations.insert("tm".into(), Default::default());
            tab(s, "", "");
        }
    };
    let rt = panel(with("cursor"));
    let note = info(&rt, "browser-runtime-note");
    assert_eq!(note.text.as_deref(), Some("Cursor Agent does not accept per-run MCP tools, and Locust never edits your global agent settings. You can still browse here yourself, or switch this conversation to Claude Code, Codex, OpenCode, Copilot CLI, or an ACP agent when a teammate needs the browser."));
    assert_eq!((note.text_color, note.border_width), (Some(ink), 1.0));
    close(size_of(&rt, &note), size, "13");
    close(glyphs_over(&rt.instances, note.rect)[0][0], px, "12 in");
    let first_line = glyphs_over(&rt.instances, [note.rect[0], note.rect[1], note.rect[2], 8.0 + size * lh]).len();
    assert!(first_line > 0);
    let rt = panel(with("claude"));
    assert!(!has(&rt, "browser-runtime-note"), "Claude Code takes the browser's tools");
    assert_eq!(runtime_note("antigravity").unwrap().split(" does").next(), Some("Antigravity"));
    assert_eq!(runtime_note("someagent").unwrap().split(" does").next(), Some("someagent"));
}

// `.lc-browser__hint` (shell.css:24908): `padding: 6px 12px`, a hairline under it, `--lc-text-primary` on `--lc-bg-raised`
// at 13: "Click a part of the page to ask about it. Esc stops." while a part is being chosen (BrowserPanel.tsx:411-413).
#[test]
fn while_pointing_a_raised_band_says_how_to_choose_and_stop() {
    let h = ".lc-browser__hint";
    let ground = colour(&css(h, "background"));
    let ink = colour(&css(h, "color"));
    let line = hairline(&css(h, "border-bottom"));
    let size = length(&css(h, "font-size"));
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    assert!(!has(&rt, "browser-hint"));
    press(&mut rt, "browser-point");
    let band = info(&rt, "browser-hint");
    assert_eq!(band.text.as_deref(), Some("Click a part of the page to ask about it. Esc stops."));
    assert_eq!((band.fill, band.text_color, band.border, band.border_width), (ground, Some(ink), line, 1.0));
    close(size_of(&rt, &band), size, "13");
    assert_eq!(a11y(&rt, "browser-hint")["role"], "status");
}

// case: finds the viewer's frame showing the page, and no other
// apps/desktop/src/main/a-part-of-a-page-can-be-pointed-at.test.ts:19–28; main/page-pick.ts:101–115.
// Native renders preview pages in a separate browser tab, not in the card. The selected tab's own
// main frame is the viewer here. Drive the real panel press up to the per-view host command queue.
#[test]
fn the_point_press_only_queues_a_pick_in_the_selected_preview_view() {
    const PAGE: &str = "locust-page://bbb/site/index.html";
    let mut rt = panel(|s| {
        tab(s, "Other preview", "locust-page://aaa/index.html");
        tab(s, "Copy of the page", PAGE);
        tab(s, "Viewer", PAGE);
        tab(s, "Web", "https://example.com/");
    });
    let viewer = host(&rt).tabs[2].id;
    press(&mut rt, &format!("browser-tab-{viewer}"));
    press(&mut rt, "browser-point");
    let reply = {
        let mut h = host(&rt);
        let queued: Vec<_> = h.tabs.iter().flat_map(|t| t.commands.iter().map(move |c| (t.id, c))).collect();
        assert!(
            matches!(queued.as_slice(), [(id, Command::Point { .. })] if *id == viewer),
            "Point must queue exactly once on the selected view, not another tab even at the same address: {queued:?}"
        );
        match h.tabs[2].commands.pop_front().unwrap() {
            Command::Point { reply } => reply,
            _ => unreachable!("checked the point command above"),
        }
    };
    assert_eq!(rt.state.page_points.waiting.as_ref().map(|(_, _, tab)| *tab), Some(viewer));
    reply.send(locust_core::browser_point::PointAnswer::Nothing).unwrap();
    assert!(crate::page_points_ui::poll(&mut rt.state));
    assert!(rt.state.page_points.waiting.is_none());
    rt.frame(0.3);

    // An old Point press from the frame just drawn must not find a substitute when the selected
    // view no longer has a document. The identical page in the other tab still exists.
    host(&rt).tabs[2].url.clear();
    press(&mut rt, "browser-point");
    assert!(
        rt.state.page_points.waiting.is_none() && host(&rt).tabs.iter().all(|t| t.commands.is_empty()),
        "there is no target when the selected view no longer has a document"
    );
}

// `.lc-browser__viewport` (shell.css:24696): `min-height: 240px`, its content centred, on `--lc-bg-chrome`;
// `.lc-browser__empty` (:24698) `max-width: 360px`, `padding: 20px`, `--lc-text-muted` at 13 on a 1.5 line, 8 between
// its two paragraphs, which name the schemes and the partition in code (BrowserPanel.tsx:421-433).
#[test]
fn an_empty_tab_explains_the_browser_in_two_centred_muted_paragraphs() {
    let ground = colour(&css(".lc-browser__viewport", "background"));
    let least = length(&css(".lc-browser__viewport", "min-height"));
    let e = ".lc-browser__empty";
    let most = length(&css(e, "max-width"));
    let pad = length(&css(e, "padding"));
    let ink = colour(&css(e, "color"));
    let size = length(&css(e, "font-size"));
    let gap = length(&css(e, "gap"));
    assert_eq!(css(e, "line-height"), "1.5");
    let rt = panel(|s| {
        tab(s, "", "");
    });
    let port = info(&rt, "browser-viewport");
    assert_eq!(port.fill, ground);
    assert!(port.rect[3] >= least);
    let empty = info(&rt, "browser-empty");
    close(empty.rect[2], most, "360 across in a pane wider than it");
    close(empty.rect[0] + empty.rect[2] / 2.0, port.rect[0] + port.rect[2] / 2.0, "centred across");
    close(empty.rect[1] + empty.rect[3] / 2.0, port.rect[1] + port.rect[3] / 2.0, "centred down");
    let open = info(&rt, "browser-empty-open");
    let apart = info(&rt, "browser-empty-apart");
    assert_eq!(open.text.as_deref(), Some("Open any https:, http:, localhost, or workspace file: page above, or ask a teammate to use the browser."));
    assert_eq!(apart.text.as_deref(), Some("This browser runs in Locust\u{2019}s own Chromium partition (persist:locust-browser), separate from your Chrome profile and cookies. Before signing in, paying, sending, submitting a form, downloading, or leaving for a new site, teammates ask on an approval card in the conversation."));
    for p in [&open, &apart] {
        assert_eq!(p.text_color, Some(ink));
        close(size_of(&rt, p), size, "13");
    }
    close(open.rect[0], empty.rect[0] + pad, "20 in");
    close(apart.rect[1], bottom(open.rect) + gap, "8 between");
    let lines = (open.rect[3] / (size * 1.5)).round();
    close(open.rect[3], lines * size * 1.5, "a 1.5 line");
    // With a page, the place is the page's alone.
    let rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    assert!(!has(&rt, "browser-empty"));
    let _ = PANEL_TSX_WORDS;
}

// `.lc-browser__point` (shell.css:24903-24907; BrowserPanel.tsx:440-468): a 13 target in `padding: 3px`, the control
// radius, `--lc-text-muted`; `.is-active` primary on `--lc-bg-control`; `.is-sentence` the words at
// `--lc-text-mono-caption` in the window's face, `padding: 4px 8px`, no wider than 280; disabled at 0.72. Named as
// BrowserPointButton names it, titled with `BROWSER_POINT_SHORTCUT` when it can be pressed.
// case: a blocked page says it does not allow pointing
#[test]
fn the_point_button_is_a_target_or_its_sentence_named_and_titled_as_electrons() {
    let pad = length(&css(".lc-browser__point", "padding"));
    let rest = colour(&css(".lc-browser__point", "color"));
    let active = colour(&css(".lc-browser__point.is-active", "color"));
    let active_fill = colour(&css(".lc-browser__point.is-active", "background"));
    let faded: f32 = css(".lc-browser__point:disabled", "opacity").parse().unwrap();
    let s_pad = sides(&css(".lc-browser__point.is-sentence", "padding"));
    let s_most = length(&css(".lc-browser__point.is-sentence", "max-width"));
    let s_size = length(&css(".lc-browser__point.is-sentence", "font-size"));
    // No page: disabled, titled with its name alone.
    let rt = panel(|s| {
        tab(s, "", "");
    });
    let n = a11y(&rt, "browser-point");
    assert_eq!((n["name"].as_str(), help(&rt, "browser-point").as_deref()), (Some("Open a page to point at it."), Some("Open a page to point at it.")));
    assert!(states(&n).iter().any(|s| s == "disabled"));
    assert_eq!(info(&rt, "browser-point").opacity, faded);
    // A page: the target, muted, titled with the shortcut.
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    let b = info(&rt, "browser-point");
    close(b.rect[2], 13.0 + 2.0 * pad, "a 13 target in 3");
    let n = a11y(&rt, "browser-point");
    assert_eq!((n["name"].as_str(), help(&rt, "browser-point").as_deref(), n["shortcut"].as_str()), (Some("Point at a part of the page"), Some("Point at a part of the page (Ctrl+Shift+C)"), Some("Control+Shift+C")));
    let glyph = &inside(&rt, "browser-point")[0];
    assert_eq!(glyph.text_color.or(Some(glyph.fill)), Some(rest));
    assert!(!texts(&rt).iter().any(|w| w == "Point"), "an icon, not the word");
    // Pointing: primary on the control fill, "Stop pointing".
    press(&mut rt, "browser-point");
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let b = info(&rt, "browser-point");
    assert_eq!(b.fill, active_fill);
    let glyph = &inside(&rt, "browser-point")[0];
    assert_eq!(glyph.text_color.or(Some(glyph.fill)), Some(active));
    assert_eq!(a11y(&rt, "browser-point")["name"], "Stop pointing");
    // A page that will not run the picker: the sentence, in the window's face at 11.5.
    let url = "https://example.com/";
    let prep = move |s: &mut State| {
        tab(s, "Example", url);
        s.page_points.blocked = Some(url.into());
    };
    let rt = panel(prep);
    let b = info(&rt, "browser-point");
    let words = info(&rt, "browser-point-words");
    assert_eq!(words.text.as_deref(), Some(locust_core::browser_point::POINT_BLOCKED));
    assert!(b.rect[2] <= s_most + 0.5, "no wider than 280");
    close(words.rect[0], b.rect[0] + s_pad[1], "8 in");
    close(words.rect[1], b.rect[1] + s_pad[0], "4 down");
    assert_eq!(help(&rt, "browser-point").as_deref(), Some(locust_core::browser_point::POINT_BLOCKED), "disabled: titled with its name alone");
    for smoothing in SMOOTHINGS {
        let rt = panel_in(1200.0, smoothing, prep);
        let w = info(&rt, "browser-point-words");
        let drawn = glyphs_over(&rt.instances, w.rect);
        let ink = w.text_color.unwrap();
        let first: String = w.text.clone().unwrap().chars().take_while(|c| *c != ' ').collect();
        let sans = rune::TextStyle { size: s_size, ..type_::BODY }.lh(s_size * 1.3);
        let probe = painted_as(&first, sans, ink, w.rect[0], smoothing);
        assert!(same_glyphs(&drawn[..probe.len()], &probe), "the sentence's first word in the window's face at 11.5 ({smoothing:?})");
        assert!(!same_glyphs(&drawn[..probe.len()], &painted_as(&first, sans.mono(), ink, w.rect[0], smoothing)), "not mono ({smoothing:?})");
    }
}

// What only a press sends to a site (BrowserPanel.tsx:169-187): an address typed into the field goes nowhere until Go
// or Enter, trimmed; an empty one sends nothing.
#[test]
fn an_address_goes_to_a_site_only_on_go_or_enter_trimmed() {
    let mut rt = panel(|s| {
        tab(s, "", "");
    });
    press(&mut rt, "browser-address");
    for c in "  example.com ".chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Default::default() });
    }
    rt.frame(0.3);
    assert_eq!(rt.state.browser.address.text, "  example.com ");
    assert!(loads(&rt).is_empty(), "typing sends nothing");
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    assert_eq!(loads(&rt), vec!["https://example.com/".to_owned()], "Enter sends the trimmed address at once");
    host(&rt).tabs[0].commands.clear();
    rt.state.browser.address.text = "   ".into();
    rt.frame(0.3);
    queue(&mut rt, "browser-go");
    assert!(loads(&rt).is_empty() && rt.state.browser.local_error.is_none(), "an empty address sends nothing and says nothing");
    rt.state.browser.address.text = "example.org".into();
    queue(&mut rt, "browser-go");
    assert_eq!(loads(&rt), vec!["https://example.org/".to_owned()], "Go sends it");
}

// A closed panel can never act (`<aside hidden>`, BrowserPanel.tsx:201): presses queued on it after Hide, or after the
// panel closed elsewhere, before the window draws again, send nothing, open nothing and choose nothing.
#[test]
fn a_closed_panel_takes_no_press_made_before_it_was_drawn_again() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
        s.browser.address.text = "example.net".into();
        let mut h = crate::invariants::lock(&s.browser.host);
        for t in &mut h.tabs {
            t.back = true;
            t.forward = true;
        }
    });
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    let chosen = host(&rt).active;
    press(&mut rt, "browser-hide");
    assert!(!host(&rt).open, "Hide closes the panel");
    assert_eq!(host(&rt).tabs.len(), 2, "its tabs stay open");
    // Drawn open again, then closed from elsewhere (the terminal opening) before the next frame.
    redraw(&mut rt, |h| h.open = true);
    for key in ["browser-go", "browser-new-tab", &format!("browser-tab-{}", ids[0]), &format!("browser-tab-close-{}", ids[1]), "browser-back", "browser-forward", "browser-reload", "browser-point"] {
        host(&rt).open = false;
        queue(&mut rt, key);
        let h = host(&rt);
        assert_eq!(h.tabs.len(), 2, "{key}: no tab opened or closed");
        assert_eq!(h.active, chosen, "{key}: no tab chosen");
        assert!(h.tabs.iter().all(|t| t.commands.is_empty()), "{key}: nothing sent to a page");
        assert!(!h.open, "{key}: the panel stays closed");
        drop(h);
        assert!(rt.state.page_points.waiting.is_none(), "{key}: no pick began");
        redraw(&mut rt, |h| h.open = true);
    }
}

// A stale tab can never be chosen: pressing a tab closed since it was drawn (by a teammate, or its own sign-ins taken
// away) leaves the tab shown as it was, and its × closes nothing else.
#[test]
fn a_tab_closed_since_it_was_drawn_is_never_chosen() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
        s.browser.address.text = "https://example.org/".into();
    });
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    assert_eq!(host(&rt).active, Some(ids[1]));
    host(&rt).close(ids[0]);
    queue(&mut rt, &format!("browser-tab-{}", ids[0]));
    assert_eq!(host(&rt).active, Some(ids[1]), "the gone tab is not chosen");
    assert_eq!(rt.state.browser.address.text, "https://example.org/", "the address keeps the shown tab's");
    // Its ×, pressed after it was closed and before the strip is drawn again, closes nothing else.
    let mut rt2 = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
    });
    let ids2: Vec<u64> = host(&rt2).tabs.iter().map(|t| t.id).collect();
    host(&rt2).close(ids2[0]);
    queue(&mut rt2, &format!("browser-tab-close-{}", ids2[0]));
    assert_eq!(host(&rt2).tabs.iter().map(|t| t.id).collect::<Vec<_>>(), vec![ids2[1]], "closing a gone tab closes nothing else");
    // The control: a tab that is there is chosen at once.
    redraw(&mut rt, |h| {
        h.add(Profile(None)).unwrap();
    });
    queue(&mut rt, &format!("browser-tab-{}", ids[1]));
    assert_eq!(host(&rt).active, Some(ids[1]));
    assert_eq!(rt.state.browser.address.text, "https://example.org/");
}

// Choosing a tab shows its address: Electron's address follows the active tab while it is not being edited
// (BrowserPanel.tsx:51-55, set by selectTab at :301-304). The other tab is drawn, then pressed.
#[test]
fn choosing_a_tab_puts_its_address_in_the_bar() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
        s.browser.address.text = "https://example.org/".into();
    });
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    queue(&mut rt, &format!("browser-tab-{}", ids[0]));
    assert_eq!(host(&rt).active, Some(ids[0]), "the pressed tab is chosen");
    assert_eq!(rt.state.browser.address.text, "https://example.com/", "the bar shows the chosen tab's address");
}

// A tab's × closes that tab (BrowserPanel.tsx:315-318, closeTab(tab.id)) and leaves the other one open.
#[test]
fn a_tabs_close_button_closes_that_tab_only() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
    });
    let ids: Vec<u64> = host(&rt).tabs.iter().map(|t| t.id).collect();
    queue(&mut rt, &format!("browser-tab-close-{}", ids[0]));
    assert_eq!(host(&rt).tabs.iter().map(|t| t.id).collect::<Vec<_>>(), vec![ids[1]], "only the pressed tab closes");
}

// Back and Forward are disabled while the tab cannot go that way (BrowserPanel.tsx:336, 349): a press drawn while it
// could, made after it no longer can, sends nothing; one made while it can goes to the tab shown.
#[test]
fn back_and_forward_send_nothing_once_the_tab_cannot_go_that_way() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        let mut h = crate::invariants::lock(&s.browser.host);
        h.tabs[0].back = true;
        h.tabs[0].forward = true;
    });
    {
        let mut h = host(&rt);
        h.tabs[0].back = false;
        h.tabs[0].forward = false;
    }
    queue(&mut rt, "browser-back");
    queue(&mut rt, "browser-forward");
    assert!(host(&rt).tabs[0].commands.is_empty(), "nowhere to go: nothing sent");
    redraw(&mut rt, |h| {
        h.tabs[0].back = true;
        h.tabs[0].forward = true;
    });
    queue(&mut rt, "browser-back");
    queue(&mut rt, "browser-forward");
    let sent: Vec<&'static str> = host(&rt).tabs[0].commands.iter().map(|c| match c { Command::Back => "back", Command::Forward => "forward", _ => "other" }).collect();
    assert_eq!(sent, ["back", "forward"]);
}

// Reload or Stop is decided when it is pressed (BrowserPanel.tsx:358-360): a page that began loading since the button
// was drawn is stopped, not loaded again.
#[test]
fn reload_stops_a_page_that_began_loading_since_it_was_drawn() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
    });
    host(&rt).tabs[0].loading = true;
    queue(&mut rt, "browser-reload");
    assert!(matches!(host(&rt).tabs[0].commands.front(), Some(Command::Stop)), "stopped");
    host(&rt).tabs[0].commands.clear();
    host(&rt).tabs[0].loading = false;
    queue(&mut rt, "browser-reload");
    assert!(matches!(host(&rt).tabs[0].commands.front(), Some(Command::Reload)), "loaded again");
}

// The whose-tab row's buttons act only while it is open, and only as a teammate that still has its own sign-ins
// (`newTab(undefined, profile?.id)`; a-teammate-signs-in-apart-in-the-browser.test.ts:88-93).
#[test]
fn the_whose_tab_row_opens_nothing_once_shut_or_once_the_teammates_sign_ins_are_gone() {
    let mut rt = panel(|s| {
        wren(s, "teal");
        s.browser.menu = true;
    });
    for key in ["browser-new-tab-as-tm_wren", "browser-new-tab-shared"] {
        rt.update(|s, _| s.browser.menu = true);
        rt.frame(0.3);
        rt.state.browser.menu = false;
        queue(&mut rt, key);
        assert!(host(&rt).tabs.is_empty(), "{key}: the row was shut, nothing opened");
    }
    rt.update(|s, _| s.browser.menu = true);
    rt.frame(0.3);
    host(&rt).profiles.clear();
    queue(&mut rt, "browser-new-tab-as-tm_wren");
    assert!(host(&rt).tabs.is_empty(), "Wren's own sign-ins were taken away: no tab");
    assert_eq!(host(&rt).error.as_deref(), Some("That teammate does not have its own browser sign-ins any more, so no tab was opened."));
    assert!(!rt.state.browser.menu);
    // + with no teammate left opens a shared tab at once.
    rt.frame(0.3);
    queue(&mut rt, "browser-new-tab");
    assert_eq!(host(&rt).tabs.len(), 1);
    assert_eq!(host(&rt).tabs[0].profile, Profile(None));
}

// A press anywhere else in the panel shuts the whose-tab row (BrowserPanel.tsx:33-46).
#[test]
fn a_press_elsewhere_in_the_panel_shuts_the_whose_tab_row() {
    let mut rt = panel(|s| {
        wren(s, "teal");
        tab(s, "Example", "https://example.com/");
        s.browser.menu = true;
    });
    let id = host(&rt).tabs[0].id;
    press(&mut rt, &format!("browser-tab-{id}"));
    assert!(!rt.state.browser.menu && !has(&rt, "browser-new-tab-menu"));
}

#[test]
fn the_panel_reads_each_teammates_hue_with_its_sign_ins() {
    let root = std::env::temp_dir().join(format!("locust-browser-port-hues-{}", std::process::id()));
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [
        {"teammateId": "tm_wren", "name": "Wren", "hue": "butter", "ownBrowser": true},
        {"teammateId": "tm_sable", "name": "Sable", "hue": "rose"}
    ]})).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    crate::invariants::lock(&s.browser.host).open = true;
    keep_up(&mut s);
    assert_eq!(s.browser.hues, vec![("tm_wren".to_owned(), "butter".to_owned())]);
    let _ = std::fs::remove_dir_all(&root);
}

// case: BrowserPanel.tsx:300,309,313 uses “New Tab” for the actual tab created by the plus button.
#[test]
fn pressing_plus_titles_the_real_blank_tab_and_close_button_as_new_tab() {
    let mut rt = panel(|_| {});
    press(&mut rt, "browser-new-tab");
    let id = host(&rt).active.expect("a new tab is open");
    assert_eq!(a11y(&rt, &format!("browser-tab-{id}"))["name"], "New Tab", "empty title fallback");
    assert_eq!(a11y(&rt, &format!("browser-tab-close-{id}"))["name"], "Close New Tab tab", "close name");
}

// case: BrowserPanel.tsx:33–46 closes the whose-tab row on Escape without closing or making any tabs.
#[test]
fn escape_from_the_new_tab_button_dismisses_the_whose_tab_row_without_creating_a_tab() {
    let mut rt = panel(|s| {
        wren(s, "teal");
        tab(s, "Already open", "https://example.com/");
    });
    press(&mut rt, "browser-new-tab");
    assert!(has(&rt, "browser-new-tab-menu"), "precondition: the requested menu was drawn");
    let initial = host(&rt).active.expect("an existing tab");
    rt.key(Key::Escape.into());
    rt.frame(0.0);
    assert!(!has(&rt, "browser-new-tab-menu"), "Escape dismisses the menu");
    assert_eq!(host(&rt).active, Some(initial), "Escape does not select or create a tab");
    assert_eq!(host(&rt).tabs.len(), 1);
}

// case: BrowserPanel.tsx:49,52–56 and 301–305 use the selected tab's address from the current state, not its old render.
#[test]
fn choosing_a_tab_that_navigated_since_the_last_frame_shows_its_current_address() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
        s.browser.address.text = "https://example.org/".into();
    });
    let id = host(&rt).tabs[0].id;
    host(&rt).tabs[0].url = "https://example.com/current".to_owned();
    queue(&mut rt, &format!("browser-tab-{id}"));
    assert_eq!(host(&rt).active, Some(id), "the requested tab is selected");
    assert_eq!(rt.state.browser.address.text, "https://example.com/current", "the address uses the selected tab's current URL");
}

// case: BrowserPanel.tsx:49,52–56 and 315–319 follow the replacement tab when the active tab is closed.
#[test]
fn closing_the_active_tab_shows_the_address_of_its_replacement() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        tab(s, "Other", "https://example.org/");
        s.browser.address.text = "https://example.org/".into();
    });
    let (replacement, current) = {
        let h = host(&rt);
        (h.tabs[0].id, h.tabs[1].id)
    };
    queue(&mut rt, &format!("browser-tab-close-{current}"));
    assert_eq!(host(&rt).active, Some(replacement), "the host chose the remaining tab");
    assert_eq!(rt.state.browser.address.text, "https://example.com/", "the address shows the remaining tab's URL");
}

// case: BrowserPanel.tsx:52–56 and 382–384 keep typed text during host updates until the field blurs.
#[test]
fn a_host_address_update_does_not_overwrite_a_focused_draft() {
    let mut rt = panel(|s| {
        tab(s, "Example", "https://example.com/");
        s.browser.address.text = "https://example.com/".into();
    });
    press(&mut rt, "browser-address");
    rt.key(KeyEvent { key: Key::Text("draft".into()), mods: Default::default() });
    rt.frame(0.0);
    let draft = rt.state.browser.address.text.clone();
    assert!(draft.contains("draft"), "precondition: the real field took the typed draft");
    host(&rt).tabs[0].url = "https://example.com/current".into();
    assert!(!follow_address(&mut rt.state), "the browser update must defer while typing");
    assert_eq!(rt.state.browser.address.text, draft, "the browser update leaves the draft intact");
    rt.key(Key::Tab.into());
    rt.frame(0.0);
    assert!(follow_address(&mut rt.state), "after blur the browser update can land");
    assert_eq!(rt.state.browser.address.text, "https://example.com/current");
}

// case: shell.css:24903–24904 and tokens.css:600,602 (3f8b2e0b2) ease the pointing tool’s hover, then go idle.
#[test]
fn the_point_tool_fades_in_on_the_electron_hover_clock_then_stops_requesting_frames() {
    let secs = token("motion-hover").strip_suffix("ms").unwrap().parse::<f64>().unwrap() / 1000.0;
    let ground = colour(&css(".lc-browser__point:hover:not(:disabled)", "background")).premul(1.);
    let mut rt = panel(|s| { tab(s, "Example", "https://example.com/"); });
    let point = info(&rt, "browser-point").rect;
    assert!(!rt.frame(0.0), "the point control was resting");
    rt.pointer_move(point[0] + point[2] / 2., point[1] + point[3] / 2.);
    rt.frame(0.0);
    assert!(rt.frame(secs / 4.), "the hover needs an intermediate frame");
    let mixed = painted(&rt, point).expect("an intermediate point-button fill").0;
    assert!(mixed[3] > 0. && mixed[3] < ground[3], "the hover colour is partway from transparent to the control fill: {mixed:?}");
    rt.frame(secs);
    assert!(!rt.frame(secs / 4.), "the completed hover no longer asks for frames");
    assert_eq!(painted(&rt, point).expect("the hover fill").0, ground);
}

// case: BrowserPanel.tsx:365–384 and shell.css:24692: the address placeholder remains one line
// in the input even when the viewer is too narrow for the entire placeholder.
#[test]
fn the_empty_browser_address_stays_one_line_in_both_font_smoothings() {
    for smoothing in SMOOTHINGS {
        let empty = panel_in(1050.0, smoothing, |_| {});
        let filled = panel_in(1050.0, smoothing, |s| {
            s.browser.address.text = "https://example.com".into();
        });
        let address = info(&empty, "browser-address");
        assert!(address.rect[2] < 300.0, "the long placeholder must have a narrow field");
        assert_eq!(address.rect[3], info(&filled, "browser-address").rect[3], "the placeholder cannot add a line");
    }
}

// BrowserPanel.tsx:365-384 draws the address as an HTML input: a long address scrolls sideways on one line, and the
// field keeps its height instead of wrapping into a taller box.
#[test]
fn a_long_address_stays_on_one_line() {
    let mut rt = panel(|s| { tab(s, "Docs", "https://example.com"); });
    let before = info(&rt, "browser-address").rect;
    let [x, y, w, h] = before;
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    rt.paste(&"localhost:3000/a long path with words that would wrap in a box ".repeat(4));
    rt.frame(0.016);
    rt.frame(0.3);
    let after = info(&rt, "browser-address").rect;
    close(after[3], before[3], "the address field's height with a long address");
}

// case: BrowserPanel.tsx:329–417; shell.css:470–493,19011–19013,24690–24696,24908.
#[test]
fn the_browser_tool_band_follows_the_address_and_leaves_on_completion() {
    let mut rt = panel(|s| {
        tab(s, "Locust", "https://example.com/");
        s.browser.local_error = Some("The page could not be read.".into());
    });
    assert!(!has(&rt, "browser-activity"));
    let host = rt.state.browser.host.clone();
    let ticket = crate::invariants::lock(&host).begin_activity(crate::browser::Activity {
        teammate: "unlisted".into(),
        action: "Reading page",
        detail: Some("https://example.com/".into()),
    });
    rt.invalidate();
    rt.settle_all();
    rt.frame(0.0);
    let bar = info(&rt, "browser-bar");
    let activity = info(&rt, "browser-activity");
    let dot = info(&rt, "browser-activity-dot");
    let words = info(&rt, "browser-activity-words");
    let error = info(&rt, "browser-error");
    assert_eq!(words.text.as_deref(), Some("Teammate · Reading page — https://example.com/"));
    assert_eq!(activity.role, "status");
    assert!(states(&a11y(&rt, "browser-activity")).contains(&"live-polite".to_owned()));
    close(activity.rect[1], bottom(bar.rect), "activity starts below address");
    close(error.rect[1], bottom(activity.rect), "error follows activity");
    let selector = ".lc-browser__activity";
    let [pad_y, _, _, pad_x] = sides(&css(selector, "padding"));
    close(dot.rect[0] - activity.rect[0], pad_x, "activity left inset");
    close(words.rect[1] - activity.rect[1], pad_y, "activity top inset");
    close(words.rect[0] - right(dot.rect), length(&css(selector, "gap")), "activity gap");
    close(dot.rect[2], length(&css(".lc-dot", "width")), "activity dot");
    close(size_of(&rt, &words), length(&css(selector, "font-size")), "activity face");
    assert_eq!(dot.fill, colour(&css(".lc-tone-live.lc-tone-live", "color")));
    assert_eq!(activity.fill, colour(&css(selector, "background")));
    assert_eq!(words.text_color, Some(colour(&css(selector, "color"))));
    crate::invariants::lock(&host).end_activity(ticket);
    rt.invalidate();
    rt.settle_all();
    rt.frame(0.0);
    assert!(!has(&rt, "browser-activity"), "a completed tool does not leave a ghost status");
    close(info(&rt, "browser-error").rect[1], bottom(info(&rt, "browser-bar").rect), "the address is again beside the error");
}

#[test]
#[ignore = "opt-in paired Browser chrome images"]
fn render_job173_browser_activity() {
    let dir = std::path::PathBuf::from(std::env::var_os("JOB173_BROWSER_RENDER_DIR").expect("reference output directory"));
    fn init_for(dark: bool) -> State {
            let mut s = State::default();
            if dark {
                crate::scenes::thread_rich_scene(&mut s);
            } else {
                crate::scenes::thread_rich_light_scene(&mut s);
            }
            s.browser.initialized = true;
            tab(&mut s, "Example Domain", "https://example.com/");
            s.browser.address.text = "https://example.com/".into();
            crate::invariants::lock(&s.browser.host).begin_activity(crate::browser::Activity {
                teammate: "codec".into(), action: "Reading page", detail: Some("https://example.com/".into()),
            });
            s
    }
    for dark in [true, false] {
        let init: fn() -> State = if dark { || init_for(true) } else { || init_for(false) };
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Browser activity", (1219.0, 800.0), init, crate::view)
        };
        let png = dir.join(if dark { "browser-activity.png" } else { "browser-activity-light.png" });
        rune::tooling::headless(
            rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(vec![
                "--snap".into(), png.to_string_lossy().into_owned(),
                "--scale".into(), "1".into(), "--at".into(), "1".into(),
            ]),
        );
    }
}

// BrowserPanel.tsx:392–400 (3f8b2e0b2): the band is drawn the moment a teammate starts acting, so a new activity is
// itself a change the window must look at, even when the address and the page did not move.
#[test]
fn a_new_browser_activity_alone_asks_the_window_to_look_again() {
    // On a Mac `poll` looks only with a view to look at.
    super::attach_in_tests();
    let mut rt = panel(|s| {
        // Set up already, so its first poll never installs this test's browser for the whole process: `cargo test`
        // runs the window's tests in one process, and a later window drive then waited on this host for a turn that
        // never started (exec 00e39f6a8's Mac job, 20 Dec; engine_calls.rs's one-process install rule).
        s.browser.initialized = true;
        tab(s, "Locust", "https://example.com/");
    });
    let mut settled = true;
    for _ in 0..3 {
        rt.update(|s, tx| settled = !super::poll(s, tx));
    }
    let host = rt.state.browser.host.clone();
    let _ticket = crate::invariants::lock(&host).begin_activity(crate::browser::Activity {
        teammate: "unlisted".into(),
        action: "Reading page",
        detail: None,
    });
    let mut changed = false;
    rt.update(|s, tx| changed = super::poll(s, tx));
    assert!(settled, "nothing new: the poll reports no change (else this test proves nothing)");
    assert!(changed, "a teammate starting to use the browser is a change");
}

// BrowserPanel.tsx:33–45: a pointer-down outside the + and its menu closes
// it without taking the pressed control's own action or keyboard focus.
#[test]
fn pressing_outside_the_new_tab_menu_dismisses_it_and_still_edits_the_address() {
    let mut rt = panel(|s| {
        wren(s, "teal");
        tab(s, "Already open", "https://example.com/");
    });
    press(&mut rt, "browser-new-tab");
    assert!(has(&rt, "browser-new-tab-menu"));
    // The + itself is excluded from the observer, so it still toggles closed
    // instead of having the observer close first and the press reopen it.
    press(&mut rt, "browser-new-tab");
    assert!(!has(&rt, "browser-new-tab-menu"));
    press(&mut rt, "browser-new-tab");
    let (x,y) = hit_address(&rt);
    rt.pointer_down(x,y);
    rt.frame(0.016);
    assert!(!has(&rt, "browser-new-tab-menu"), "outside pointer-down must dismiss before release");
    rt.pointer_up(x,y);
    rt.frame(0.016);
    assert!(info(&rt, "browser-address").focused, "the outside press still focused the real address field");
    rt.paste("fixture"); rt.frame(0.016);
    assert!(rt.state.browser.address.text.contains("fixture"));
    assert_eq!(host(&rt).tabs.len(), 1, "dismissal must not make a tab");
    press(&mut rt, "browser-new-tab");
    let (x,y) = rt.find("middle").unwrap();
    rt.pointer_down(x,y); rt.frame(0.016);
    assert!(!has(&rt, "browser-new-tab-menu"), "a press elsewhere in the window also dismisses");
    rt.pointer_up(x,y); rt.frame(0.016);
}

fn hit_address(rt: &Runtime<State>) -> (f32,f32) {
    let (x,y) = rt.find("browser-address").unwrap();
    assert!(rt.element_at(x,y).unwrap().path().split('/').any(|part| part == "browser-address"));
    (x,y)
}

//! The find box's look against Electron at main 3f8b2e0b2: ThreadFind.tsx (the magnifier, the field, the step buttons
//! and their hover words, the count, the earlier-turns button) and shell.css `.lc-threadfind*` (:7063-7079 at
//! 3f8b2e0b2; the rules are the same text in this tree's shell.css, which the tests read). Electron has no test of its
//! own for these; each test measures what Electron's code decides, through the bar as the window draws it.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const FIND_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/ThreadFind.tsx");

/// A declaration of the last rule written for `selector` that sets `prop`, comments taken out.
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL.len();
    while let Some(at) = SHELL[..before].rfind(&head) {
        let rest = &SHELL[at + head.len()..];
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
    crate::look::tokens(true).raw(name)
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&token(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

/// A shorthand's four sides, top, right, bottom, left.
fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        3 => [v[0], v[1], v[2], v[1]],
        _ => [v[0], v[1], v[2], v[3]],
    }
}

/// A colour as the stylesheet resolves it, in tokens.css's dark values.
fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// A TSX attribute's number on the line that holds `line`, e.g. `size={13}`.
fn tsx_number(line: &str, attr: &str) -> f32 {
    let at = FIND_TSX.lines().find(|l| l.contains(line)).unwrap_or_else(|| panic!("no {line} in ThreadFind.tsx"));
    let from = at.find(&format!("{attr}={{")).unwrap_or_else(|| panic!("no {attr} on {at}")) + attr.len() + 2;
    at[from..].split('}').next().unwrap().parse().unwrap()
}

/// A TSX attribute's words on the element whose class is `class`, e.g. `title="Next match (Enter)"`.
fn tsx_words(class_and_label: &str, attr: &str) -> String {
    let at = FIND_TSX.lines().find(|l| l.contains(class_and_label)).unwrap_or_else(|| panic!("no {class_and_label}"));
    let from = at.find(&format!("{attr}=\"")).unwrap_or_else(|| panic!("no {attr} on {at}")) + attr.len() + 2;
    at[from..].split('"').next().unwrap().to_owned()
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

fn same(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against Electron's {b:?}");
}

const WIDE: f32 = 900.0;

/// The app's fonts, glyphs rasterised as `smoothing` has it: `On` is macOS's default (CoreText's dilation, which grows
/// each glyph's mask by a radius set by its ink and size), `Off` the default elsewhere.
fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

/// Both ways glyphs are rasterised, so a test that holds here holds on the Mac too.
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

/// The bar opened over a conversation, placed as the window places it: the find row, then the turns under it (which
/// mark a press by leaving the bottom, so a press that reaches them shows).
fn window(pieces: &[&str], earlier: usize) -> Runtime<State> {
    window_in(pieces, earlier, rune::FontSmoothing::default())
}

/// The same, its glyphs rasterised as `smoothing` has it.
fn window_in(pieces: &[&str], earlier: usize, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.find_pieces = pieces.iter().map(|p| (*p).to_owned()).collect();
    // The test's own pieces are what is searched (main.rs `find_pieces_now` reads them once the earlier turns are in).
    s.find_show_earlier = true;
    s.find_earlier_turns = earlier;
    open_find(&mut s);
    let text = fonts(smoothing);
    let mut rt = Runtime::with_text(
        s,
        |s, _| {
            let mut column = col().w_full().h_full();
            if let Some(find) = thread_find_bar(s, &Palette::new(true)) {
                column = column.child(find);
            }
            column.child(
                col().key("turns").w_full().grow(1.0).fill(Palette::new(true).raised).on_press(|s: &mut State| s.thread_away = true),
            )
        },
        (WIDE, 300.0),
        Env::new(true, 1.0),
        text,
    );
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn press_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    // The press is queued; its handler runs on this frame, against the state as it stands now.
    rt.frame(1.0 / 60.0);
}

fn type_query(rt: &mut Runtime<State>, query: &str) {
    press_at(rt, "find-query");
    settle(rt);
    rt.paste(query);
    rt.frame(0.016);
    rt.update(|s, _| refresh_find_hits(s));
    settle(rt);
}

/// The box an element's own fill and border draw in, if it draws one: (fill, border).
fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    let at: Vec<&rune::render::Instance> = rt
        .instances
        .iter()
        .filter(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] == rune::render::KIND_RECT)
        .collect();
    let ground = at.iter().find(|i| i.fill[3] > 0.0).map(|i| i.fill);
    let edge = at.iter().find(|i| i.params[0] > 0.0 && i.border[3] > 0.0 && i.fill[3] > 0.0).or(at.iter().find(|i| i.params[0] > 0.0 && i.border[3] > 0.0)).map(|i| i.border);
    (ground.is_some() || edge.is_some()).then(|| (ground.unwrap_or([0.0; 4]), edge.unwrap_or([0.0; 4])))
}

/// The glyphs drawn inside `rect`: their left and right edges and the colour of the first.
fn glyph_run(rt: &Runtime<State>, rect: [f32; 4]) -> Option<(f32, f32, [f32; 4])> {
    let inside = |i: &&rune::render::Instance| {
        i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] >= rect[0] - 0.5
            && i.rect[0] + i.rect[2] <= rect[0] + rect[2] + 0.5
            && i.rect[1] >= rect[1] - 2.0
            && i.rect[1] + i.rect[3] <= rect[1] + rect[3] + 2.0
    };
    let glyphs: Vec<&rune::render::Instance> = rt.instances.iter().filter(inside).collect();
    let first = glyphs.first()?;
    let left = glyphs.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min);
    let right = glyphs.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max);
    Some((left, right, first.fill))
}

/// The colour an icon or text draws in inside `rect` (its first glyph or picture).
fn ink_in(rt: &Runtime<State>, rect: [f32; 4]) -> Option<[f32; 4]> {
    rt.instances
        .iter()
        .find(|i| {
            (i.params[1] == rune::render::KIND_GLYPH || i.params[1] == rune::render::KIND_IMAGE)
                && i.rect[0] >= rect[0] - 1.0
                && i.rect[1] >= rect[1] - 1.0
                && i.rect[0] + i.rect[2] <= rect[0] + rect[2] + 1.0
                && i.rect[1] + i.rect[3] <= rect[1] + rect[3] + 1.0
        })
        .map(|i| i.fill)
}

/// How wide `words` lay out at `px`, in the mono face or the UI face: the advance the layout gives them, which places
/// the glyphs. It comes from the fonts' own metrics alone, so it is the same on every platform; the glyphs' masks are
/// not (whole pixels, and on the Mac grown by font smoothing's dilation by an amount set by the ink), so a run of their
/// edges cannot stand for the words' width everywhere.
fn laid_width(words: &str, px: f32, mono: bool) -> f32 {
    let mut probe = Runtime::with_text(
        (words.to_owned(), px, mono),
        |(words, px, mono): &(String, f32, bool), _| {
            let mut t = text(words.clone()).key("probe").font(rune::TextStyle { size: *px, ..crate::look::type_::BODY }).no_wrap();
            if *mono {
                t = t.spans(vec![rune::Span::new(0, words.len()).mono()]);
            }
            row().child(t)
        },
        (800.0, 100.0),
        Env::new(true, 1.0),
        fonts(rune::FontSmoothing::default()),
    );
    probe.frame(0.0);
    probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect[2]
}

/// The drawn words lay out as Electron's words do in Electron's style: the same fonts' advances, to a hundredth.
fn laid_as(drawn: f32, electron: f32, what: &str) {
    assert!((drawn - electron).abs() < 0.01, "{what}: laid out {drawn} wide against Electron's {electron}");
}

/// That words are painted inside `rect`: glyphs drawn over it (a mask may stand past the box by its dilation).
fn draws_in(rt: &Runtime<State>, rect: [f32; 4]) -> bool {
    rt.instances.iter().any(|i| {
        i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] < rect[0] + rect[2]
            && i.rect[0] + i.rect[2] > rect[0]
            && i.rect[1] < rect[1] + rect[3]
            && i.rect[1] + i.rect[3] > rect[1]
    })
}

fn point_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(rt);
}

// `.lc-threadfind` (shell.css:7063 at 3f8b2e0b2): sticky, `height: 0`, the box pushed right inside `padding: 0
// var(--lc-space-4)`; `.lc-threadfind__box` (:7064) `margin-top: var(--lc-space-3)`; `.lc-threadfind__bar` (:7065) a card
// of `--lc-bg-raised` with a 1 `--lc-border-card` edge, `--lc-radius-card`, `--lc-shadow-menu`, over the turns.
#[test]
fn the_find_box_floats_at_the_top_right_over_the_turns_and_moves_nothing() {
    assert_eq!(css(".lc-threadfind", "height"), "0");
    assert_eq!(css(".lc-threadfind", "justify-content"), "flex-end");
    let side = sides(&css(".lc-threadfind", "padding"));
    let top = length(&css(".lc-threadfind__box", "margin-top"));
    let l = crate::look::controls::Look::new(true);
    let mut rt = window(&["deploy"], 0);
    let row = info(&rt, "thread-find");
    assert_eq!(row.rect[3], 0.0, "the find row takes no height");
    assert_eq!(info(&rt, "turns").rect[1], 0.0, "the turns start at the top, as without find");
    let bar = info(&rt, "find-bar");
    near(bar.rect[0] + bar.rect[2], WIDE - side[1], "the bar's right edge");
    assert!(bar.rect[0] > WIDE / 2.0, "a small box at the right, not a strip: {:?}", bar.rect);
    near(bar.rect[1], top, "the bar's top");
    // At rest, the cursor elsewhere (focus is `:focus-within`'s own test).
    rt.update(|s, _| s.find_query.focused = false);
    settle(&mut rt);
    let (fill, edge) = painted(&rt, bar.rect).expect("the bar draws a card");
    same(fill, colour(&css(".lc-threadfind__bar", "background")), "the bar's ground");
    same(edge, colour(css(".lc-threadfind__bar", "border").split_once(" solid ").unwrap().1), "the bar's edge");
    assert_eq!(bar.border_width, length(css(".lc-threadfind__bar", "border").split_whitespace().next().unwrap()));
    assert_eq!(bar.radius, length(&css(".lc-threadfind__bar", "border-radius")));
    let shadow = css(".lc-threadfind__bar", "box-shadow");
    assert_eq!(shadow, "var(--lc-shadow-menu)");
    let pose = rt.presented_pose("find-bar").expect("the bar's pose");
    assert_eq!(pose.shadows(), l.t.shadows("shadow-menu").as_slice(), "the menu shadow");
    // Over the turns: a press on Close reaches the box, not the conversation drawn after it.
    press_at(&mut rt, "find-close");
    settle(&mut rt);
    assert!(!rt.state.find_open, "Close closed the box");
    assert!(!rt.state.thread_away, "the press did not fall through to the turns");
}

// ThreadFind.tsx:164 `<Icon name="search" size={13} />` starts the bar, in the bar's `--lc-text-muted` (shell.css:7065),
// inside its `padding: 2 2 2 6` and 1 edge.
#[test]
fn a_magnifier_starts_the_box() {
    let size = tsx_number("name=\"search\"", "size");
    let pad = sides(&css(".lc-threadfind__bar", "padding"));
    let rt = window(&["deploy"], 0);
    let bar = info(&rt, "find-bar");
    let glass = info(&rt, "find-magnifier");
    assert_eq!((glass.rect[2], glass.rect[3]), (size, size), "a {size} magnifier");
    near(glass.rect[0], bar.rect[0] + 1.0 + pad[3], "first in the bar, inside its padding");
    assert!(glass.rect[0] < info(&rt, "find-query").rect[0], "before the field");
    assert_eq!(glass.text_color, Some(colour(&css(".lc-threadfind__bar", "color"))), "in the bar's muted colour");
}

// `.lc-threadfind__input` (shell.css:7066-7067): `width: 180px`, no edge, no ground, `--lc-text-primary` at
// `--lc-text-body`, the placeholder `--lc-text-faint`; `.lc-threadfind__bar:focus-within` (:7071) lights the whole box
// with `--lc-focus-edge` and a 3 `--lc-focus-glow`.
#[test]
fn the_field_is_borderless_180_wide_at_body_size_and_its_focus_lights_the_box() {
    let width = length(&css(".lc-threadfind__input", "width"));
    let size = length(&css(".lc-threadfind__input", "font-size"));
    assert_eq!(css(".lc-threadfind__input", "border"), "0");
    assert_eq!(css(".lc-threadfind__input", "background"), "transparent");
    let mut rt = window(&["deploy"], 0);
    rt.update(|s, _| s.find_query.focused = false);
    settle(&mut rt);
    let field = info(&rt, "find-query");
    assert_eq!(field.rect[2], width, "the field is {width} wide");
    assert_eq!(field.border_width, 0.0, "no edge");
    assert_eq!(field.fill.a, 0.0, "no ground of its own");
    assert_eq!(field.text_color, Some(colour(&css(".lc-threadfind__input", "color"))));
    // The placeholder is drawn in the field's face: as wide as the same words at Electron's size, in the faint colour.
    // Its glyphs are all there is to measure (it has no element of its own), so the probe paints Electron's words the
    // way the field paints them: in the placeholder's ink, from the field's left edge. A glyph's mask depends on its ink
    // (font smoothing's dilation on the Mac) and on where its pen falls in the pixel, so only a probe painted alike can
    // stand beside it on every platform, and then it differs only if the style does.
    let words = tsx_words("className=\"lc-threadfind__input\"", "placeholder");
    let faint = colour(&css(".lc-threadfind__input::placeholder", "color"));
    let probe = |px: f32, at: f32, smoothing: rune::FontSmoothing| {
        let mut probe = Runtime::with_text(
            (words.clone(), px, at, faint),
            |(words, px, at, faint): &(String, f32, f32, Color), _| {
                row().pl(*at).child(text(words.clone()).font(rune::TextStyle { size: *px, ..crate::look::type_::BODY }).color(*faint).no_wrap())
            },
            (WIDE, 300.0),
            Env::new(true, 1.0),
            fonts(smoothing),
        );
        probe.frame(0.0);
        let glyphs: Vec<_> = probe.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).collect();
        let l = glyphs.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min);
        let rr = glyphs.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max);
        rr - l
    };
    for smoothing in SMOOTHINGS {
        let mut rt = window_in(&["deploy"], 0, smoothing);
        rt.update(|s, _| s.find_query.focused = false);
        settle(&mut rt);
        let field = info(&rt, "find-query");
        let (left, right, ink) = glyph_run(&rt, field.rect).expect("the placeholder is drawn");
        same(ink, faint, "the placeholder's colour");
        near(right - left, probe(size, field.rect[0], smoothing), &format!("the placeholder's width at Electron's size ({smoothing:?})"));
        let (at, half_off) = (probe(size, field.rect[0], smoothing), probe(size - 0.5, field.rect[0], smoothing));
        assert!((at - half_off).abs() > 1.0, "the probe tells half a point apart: {at} and {half_off}");
    }
    // At rest the box keeps its card edge; with the cursor in the field it is lit and glows.
    let glow_of = css(".lc-threadfind__bar:focus-within", "box-shadow");
    let glow = glow_of.split_once("0 0 0 ").unwrap().1;
    let (glow_width, glow_colour) = glow.split_once(' ').unwrap();
    let (glow_width, glow_colour) = (length(glow_width), colour(glow_colour));
    let glows = |rt: &Runtime<State>| rt.instances.iter().any(|i| i.fill == [0.0; 4] && i.params[0] == glow_width && i.border == glow_colour.premul(1.0));
    let edge = |rt: &Runtime<State>| painted(rt, info(rt, "find-bar").rect).expect("the bar").1;
    same(edge(&rt), colour(css(".lc-threadfind__bar", "border").split_once(" solid ").unwrap().1), "at rest");
    assert!(!glows(&rt), "no glow at rest");
    press_at(&mut rt, "find-query");
    settle(&mut rt);
    assert!(rt.state.find_query.focused, "the field has the cursor");
    same(edge(&rt), colour(&css(".lc-threadfind__bar:focus-within", "border-color")), "lit with the cursor in the field");
    assert!(glows(&rt), "a {glow_width} glow of --lc-focus-glow");
}

// ThreadFind.tsx:172-180: three `.lc-threadfind__step` buttons (shell.css:7073-7077), 26 by 26 with `--lc-radius-control`,
// the down chevron at 13 (turned over for Previous) and × at 12, `--lc-text-secondary`, the control fill and primary under
// the pointer, 0.4 and no press while nothing was found; named "Previous match", "Next match" and "Close find" with the
// hover words "Previous match (Shift+Enter)", "Next match (Enter)" and "Close (Esc)".
#[test]
fn previous_next_and_close_are_26_point_icon_buttons_with_their_hover_words() {
    let w = length(&css(".lc-threadfind__step", "width"));
    let h = length(&css(".lc-threadfind__step", "height"));
    let radius = length(&css(".lc-threadfind__step", "border-radius"));
    let ink = colour(&css(".lc-threadfind__step", "color"));
    let lit_fill = colour(&css(".lc-threadfind__step:hover:not(:disabled)", "background"));
    let lit_ink = colour(&css(".lc-threadfind__step:hover:not(:disabled)", "color"));
    let dim: f32 = css(".lc-threadfind__step:disabled", "opacity").parse().unwrap();
    assert_eq!(css(".lc-threadfind__step--up svg", "transform"), "rotate(180deg)");
    let mut rt = window(&["deploy deploy"], 0);
    type_query(&mut rt, "deploy");
    for (key, class, icon) in [
        ("find-prev", "lc-threadfind__step--up\" aria-label=\"Previous match\"", "chevron-down"),
        ("find-next", "aria-label=\"Next match\"", "chevron-down"),
        ("find-close", "aria-label=\"Close find\"", "close"),
    ] {
        let b = info(&rt, key);
        assert_eq!((b.rect[2], b.rect[3]), (w, h), "{key} is {w} by {h}");
        assert_eq!(b.radius, radius, "{key}'s corners");
        assert_eq!(b.role, "button");
        assert_eq!(b.label.as_deref(), Some(tsx_words(class, "aria-label").as_str()), "{key}'s name");
        assert_eq!(b.help.as_deref(), Some(tsx_words(class, "title").as_str()), "{key}'s hover words");
        assert!(b.text.is_none(), "{key} shows an icon, not words");
        assert!(b.focusable, "{key} can be pressed");
        assert_eq!(b.opacity, 1.0, "{key} is whole while there is something to step to");
        let glyph = info(&rt, &format!("{key}-icon"));
        let at = FIND_TSX.lines().position(|l| l.contains(class)).unwrap();
        let size = FIND_TSX.lines().skip(at).find(|l| l.contains(&format!("name=\"{icon}\""))).unwrap();
        let size: f32 = size.split("size={").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
        assert_eq!((glyph.rect[2], glyph.rect[3]), (size, size), "{key}'s icon is {size}");
        assert_eq!(glyph.text_color, Some(ink), "{key}'s icon at rest");
        same(ink_in(&rt, glyph.rect).expect("the icon draws"), ink, &format!("{key}'s icon drawn at rest"));
        assert!(painted(&rt, b.rect).is_none(), "{key} has no ground at rest");
        point_at(&mut rt, key);
        let (fill, _) = painted(&rt, b.rect).unwrap_or_else(|| panic!("{key} lights under the pointer"));
        same(fill, lit_fill, &format!("{key} under the pointer"));
        same(ink_in(&rt, glyph.rect).expect("the icon draws"), lit_ink, &format!("{key}'s icon under the pointer"));
        rt.pointer_move(5.0, 290.0);
        settle(&mut rt);
    }
    // Previous is Next's chevron turned over; the two draw the same icon at different turns.
    let turn = |rt: &Runtime<State>, key: &str| {
        let r = info(rt, key).rect;
        rt.instances.iter().find(|i| i.params[1] != rune::render::KIND_RECT && (0..2).all(|k| (i.rect[k] - r[k]).abs() < 2.0)).map(|i| i.uv)
    };
    assert_ne!(turn(&rt, "find-prev-icon"), turn(&rt, "find-next-icon"), "Previous is turned over");
    // Nothing found: Previous and Next fade to 0.4 and take no press; Close stays.
    type_query(&mut rt, "zzz");
    for key in ["find-prev", "find-next"] {
        let b = info(&rt, key);
        assert!((b.opacity - dim).abs() < 1e-3, "{key} at {dim} with nothing found: {}", b.opacity);
        assert!(!b.focusable, "{key} is disabled");
    }
    assert_eq!(info(&rt, "find-close").opacity, 1.0);
}

// `.lc-threadfind__count lc-mono` (ThreadFind.tsx:171, shell.css:7072): mono at `--lc-text-mono-caption`, muted,
// right-aligned in at least 64, never wrapping; `.lc-threadfind__earlier` (:7078-7079) under the bar at its right edge
// (`.lc-threadfind__box` column, `align-items: flex-end`, gap `--lc-space-2`): 2 6 padding, a 1 `--lc-border-card`
// edge, `--lc-radius-control`, `--lc-bg-raised`, secondary words at `--lc-text-description`, primary on hover.
#[test]
fn the_count_is_mono_caption_in_64_and_earlier_turns_are_a_small_bordered_button_under_the_box() {
    let min = length(&css(".lc-threadfind__count", "min-width"));
    let size = length(&css(".lc-threadfind__count", "font-size"));
    assert_eq!(css(".lc-threadfind__count", "text-align"), "right");
    for smoothing in SMOOTHINGS {
        let mut rt = window_in(&["deploy deploy"], 3, smoothing);
        let slot = info(&rt, "find-count");
        assert_eq!(slot.rect[2], min, "the count keeps its {min} before anything is typed");
        type_query(&mut rt, "deploy");
        let slot = info(&rt, "find-count");
        let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("1 of 2")).expect("the count");
        assert_eq!(slot.rect[2], min, "\"1 of 2\" fits in {min}");
        near(words.rect[0] + words.rect[2], slot.rect[0] + slot.rect[2], "the count sits at the right of its slot");
        let key = words.key.clone().unwrap_or_default();
        assert!(key.is_empty(), "the count words carry no key of their own");
        let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
        let node = tree.iter().find(|n| n["p"] == words.path).expect("drawn");
        assert_eq!(node["s"].as_f64().unwrap() as f32, size, "the count at the mono caption size");
        assert!(draws_in(&rt, words.rect), "the count draws");
        let (mono, ui) = (laid_width("1 of 2", size, true), laid_width("1 of 2", size, false));
        laid_as(words.rect[2], mono, &format!("the count in the mono face ({smoothing:?})"));
        assert!((mono - ui).abs() > 1.0, "the probe tells the faces apart: {mono} and {ui}");
        assert_eq!(words.text_color, Some(colour(&css(".lc-threadfind__count", "color"))));

        let gap = length(&css(".lc-threadfind__box", "gap"));
        let pad = sides(&css(".lc-threadfind__earlier", "padding"));
        let bar = info(&rt, "find-bar");
        let earlier = info(&rt, "find-earlier");
        near(earlier.rect[1], bar.rect[1] + bar.rect[3] + gap, "under the bar, a gap below it");
        near(earlier.rect[0] + earlier.rect[2], bar.rect[0] + bar.rect[2], "at the bar's right edge");
        assert!(earlier.rect[2] < bar.rect[2], "as wide as its words, not the box");
        let (fill, edge) = painted(&rt, earlier.rect).expect("a bordered button");
        same(fill, colour(&css(".lc-threadfind__earlier", "background")), "its ground");
        same(edge, colour(css(".lc-threadfind__earlier", "border").split_once(" solid ").unwrap().1), "its edge");
        assert_eq!(earlier.radius, length(&css(".lc-threadfind__earlier", "border-radius")));
        let label = info(&rt, "find-earlier-words");
        assert_eq!(label.text.as_deref(), Some("Also search the 3 earlier turns"));
        near(label.rect[0], earlier.rect[0] + 1.0 + pad[3], "its words inside 6 and the edge");
        near(label.rect[1] - earlier.rect[1], 1.0 + pad[0], "its words 2 down inside the edge");
        // Its words are the button's name, so a11y lists the button, not them: measure them as drawn.
        let small = length(&css(".lc-threadfind__earlier", "font-size"));
        assert!(draws_in(&rt, label.rect), "its words draw");
        let (at, half_off) = (laid_width("Also search the 3 earlier turns", small, false), laid_width("Also search the 3 earlier turns", small + 0.5, false));
        laid_as(label.rect[2], at, &format!("its words at the description size ({smoothing:?})"));
        assert!((at - half_off).abs() > 1.0, "the probe tells half a point apart: {at} and {half_off}");
        assert_eq!(label.text_color, Some(colour(&css(".lc-threadfind__earlier", "color"))));
        point_at(&mut rt, "find-earlier");
        let lit = glyph_run(&rt, info(&rt, "find-earlier-words").rect).expect("its words draw").2;
        same(lit, colour(&css(".lc-threadfind__earlier:hover", "color")), "primary under the pointer");
        // Pressed, it brings the earlier turns into the search.
        rt.update(|s, _| s.find_show_earlier = false);
        rt.frame(1.0 / 60.0);
        press_at(&mut rt, "find-earlier");
        settle(&mut rt);
        assert!(rt.state.find_show_earlier, "the earlier turns are searched");
    }
}

// A step pressed in the frame after the matches went (the button still drawn whole) steps nowhere; ThreadFind.tsx:102
// `if (ranges.current.length === 0) return`.
#[test]
fn a_step_pressed_after_the_matches_went_goes_nowhere() {
    for key in ["find-next", "find-prev"] {
        let mut rt = window(&["deploy deploy deploy"], 0);
        type_query(&mut rt, "deploy");
        assert!(info(&rt, key).focusable, "{key} drawn live");
        rt.update(|s, _| s.find_pieces = vec!["nothing here".into()]);
        press_at(&mut rt, key);
        assert_eq!(rt.state.find_index, 0, "{key} pressed with nothing to step to");
        assert!(rt.state.find_hits.is_empty());
        // And a press while the hits are there steps.
        rt.update(|s, _| s.find_pieces = vec!["deploy deploy deploy".into()]);
        settle(&mut rt);
        press_at(&mut rt, key);
        assert_eq!(rt.state.find_index, if key == "find-next" { 1 } else { 2 }, "{key} steps");
    }
}

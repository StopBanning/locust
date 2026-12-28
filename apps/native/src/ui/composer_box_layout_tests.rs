use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
pub(super) fn css(selector: &str) -> &'static str {
    let start = CSS.rfind(&format!("\n{selector} {{")).expect(selector) + selector.len() + 3;
    CSS[start..].split('}').next().unwrap()
}
pub(super) fn value<'a>(rule: &'a str, name: &str) -> &'a str {
    rule.split(';').flat_map(str::lines).map(str::trim)
        .find_map(|l| l.strip_prefix(&format!("{name}:")))
        .unwrap_or_else(|| panic!("missing {name} in {rule}")).trim()
}
fn px(rule: &str, key: &str) -> f32 {
    value(rule,key).split_whitespace().next().unwrap().trim_end_matches("px").parse().unwrap()
}

pub(super) fn state(draft: &str) -> State {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.browser.initialized = true;
    s.flight = None;
    s.status = "Ready".into();
    s.draft.text = draft.into();
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    s
}
/// Boxed, and made in a frame of its own: the window's state is too large to sit on a test thread's stack while it draws.
pub(super) fn window(s: State) -> Box<rune::Runtime<State>> {
    let mut rt = mounted(s);
    settle(&mut rt);
    rt
}
fn mounted(s: State) -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(s, crate::view, (1280., 960.), rune::Env::new(true, 1.)))
}
pub(super) fn settle(rt: &mut rune::Runtime<State>) {
    rt.settle_all();
    for _ in 0..12 { rt.frame(0.05); }
}
pub(super) fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}
pub(super) fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() < 0.2, "{what}: got {got}, expected {want}");
}
fn bottom(r: [f32; 4]) -> f32 { r[1] + r[3] }

fn field_viewport(rt: &rune::Runtime<State>) -> [f32; 4] {
    rt.elements()[element(rt,"composer").parent.unwrap()].rect
}

// case: lays the +, the field and the buttons out on one row
#[test]
fn draws_the_box_as_one_row_with_even_insets_and_column_gaps() {
    let rt = window(state(""));
    let b = element(&rt, "composer-box").rect;
    let plus = element(&rt, "plus").rect;
    let field = field_viewport(&rt);
    let send = element(&rt, "send").rect;
    let row = px(css(".lc-composer__controls .lc-send"), "height");
    let pad = px(css(".lc-composer__box"), "padding");
    let gap = px(css(".lc-composer__box"), "column-gap");
    near(b[3], row + 2. * pad, "one-line metal box");
    near(plus[0] - b[0], pad, "left padding");
    near(b[0] + b[2] - send[0] - send[2], pad, "right padding");
    near(plus[1] + plus[3] / 2., field[1] + row / 2., "plus is centred in the row");
    near(field[0] - plus[0] - plus[2], gap, "field starts after the first column gap");
    near(send[1] - b[1], pad, "top padding");
    near(bottom(b) - bottom(send), pad, "bottom padding");
}

// case: keeps the buttons on the last line as the field grows
#[test]
fn puts_the_buttons_at_the_bottom_of_a_taller_message() {
    let rt = window(state("first\nsecond\nthird"));
    let b = element(&rt, "composer-box").rect;
    let field = field_viewport(&rt);
    let send = element(&rt, "send").rect;
    near(bottom(send), bottom(field), "send stays at the last line");
    near(bottom(b) - bottom(field), px(css(".lc-composer__box"), "padding"), "last line inset");
    assert!(field[3] > send[3], "the draft must wrap into multiple lines");
}

// case: makes one line of text as tall as the send, so they share a centre
#[test]
fn one_line_of_typing_shares_the_center_of_the_send_disc() {
    let rt = window(state("MMMMM"));
    let f = element(&rt,"composer").rect;
    let b = element(&rt,"send").rect;
    let field = css(".lc-composer textarea");
    let row = px(field, "line-height") + 2. * px(css(".lc-composer__box > textarea"), "padding");
    near(f[3], row, "one-line padded field");
    near(f[1] + f[3] / 2., b[1] + b[3] / 2., "centre");
    // The same run of glyphs, shaped at the size Electron gives the field. This reads actual
    // paint widths instead of the app's font declaration.
    let font = rune::TextStyle { size: px(field, "font-size"), weight: 400.0, line_height: px(field, "line-height"), ..type_::BODY };
    let mut expected = rune::Runtime::new(font, |font, _| text("MMMMM").font(*font),
        (300., 100.), rune::Env::new(true, 1.));
    expected.frame(0.);
    let glyphs = |rt: &[rune::render::Instance], rect: [f32; 4]| {
        rt.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH &&
            i.rect[0] >= rect[0] && i.rect[0] < rect[0]+rect[2] &&
            i.rect[1] >= rect[1] && i.rect[1] < rect[1]+rect[3])
            .map(|i| i.rect[2]).collect::<Vec<_>>()
    };
    let want = glyphs(&expected.instances,[0.,0.,300.,100.]);
    let got = glyphs(&rt.instances,f);
    assert_eq!(got.len(),5, "{got:?}");
    assert_eq!(want.len(),got.len());
    for (got,want) in got.into_iter().zip(want) { near(got,want,"typed glyph width"); }
}

// case: the chat box grows with what is in it, to its most, then scrolls (0.484)
#[test]
fn long_drafts_scroll_inside_the_padded_field_cap() {
    let mut rt = window(state(&vec!["more text"; 32].join("\n")));
    let f = element(&rt,"composer");
    let v = field_viewport(&rt);
    near(v[3], px(css(".lc-composer textarea"), "max-height"), "textarea viewport including padding");
    assert!(f.rect[3] > v[3], "the field has more text than it can show");
    rt.wheel(v[0]+v[2]/2., v[1]+v[3]/2., -120.);
    settle(&mut rt);
    assert!(element(&rt,"composer").scrolled[1] > 0., "a wheel moves the draft inside its cap");
    near(field_viewport(&rt)[3],v[3],"wheel does not change the box's height");
}

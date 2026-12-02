//! The rail flyout rows of the 30 Nov redraw audit (`reference/redraw-audit/half-2.md`, "### RailFlyout"), measured
//! on the card as drawn against Electron's RailFlyout.tsx and stylesheet at 3f8b2e0b2. `shell.css` and `tokens.css`
//! beside this app differ from 3f8b2e0b2 elsewhere, but every rule read here is 3f8b2e0b2's word for word at a shifted
//! line; each is named by its selector and its 3f8b2e0b2 line. Words RailFlyout.tsx writes are literals with its line.
use super::*;
use crate::{org, store::Store};
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const VIEW: (f32, f32) = (900.0, 700.0);
/// Where main.rs would hang the card: the face's top, under the title bar.
const TOP: f32 = 120.0;
const AT: &str = "2026-11-28T07:31:07.919Z";

/// What `prop` is in the last rule written exactly `selector { … }` that sets it (a later rule wins, as in the cascade).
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

/// A token's dark value: the `:root` block comes first in tokens.css.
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

fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        3 => [v[0], v[1], v[2], v[1]],
        _ => [v[0], v[1], v[2], v[3]],
    }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// Two colours the same to within 0.0001 a channel (rune's colours are linear: dark tokens a few sRGB steps apart differ
/// by under 0.002).
fn same(a: Color, b: Color, what: &str) {
    assert!((a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4 && (a.a - b.a).abs() < 1e-4,
        "{what}: {a:?} against Electron's {b:?}");
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"))
}

fn measured(words: &str, font: rune::TextStyle) -> f32 {
    fonts().measure(words, font, 1.0).0
}

/// A text's laid-out width against the width its words measure: the layout keeps whole points, up to one under.
fn as_wide(a: f32, b: f32, what: &str) {
    assert!(a >= b - 1.0 && a < b + 0.5, "{what}: {a:.3} against Electron's {b:.3}");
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

fn wren(id: &str, name: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: "Code & Migrations".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None }
}

/// A conversation `name` took, in `state`.
fn theirs(s: &mut State, id: &str, title: &str, name: &str, state: &str) {
    s.recent.push(ConversationRow { id: id.into(), title: title.into(), teammate: name.into(), started_by: "native".into(),
        state: state.into(), updated: AT.into() });
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: title.into(), created_at: AT.into(), updated: AT.into(), ..Default::default()
    });
}

/// Wren's card, pinned, in the rail's layout, with these conversations of theirs.
fn pinned(rows: &[(&str, &str, &str)]) -> State {
    let mut s = State::default();
    s.demo = true;
    s.layout_pref = "compact".into();
    s.layout_compact.set(true);
    s.teammates = vec![wren("tm_wren", "Wren"), wren("tm_juno", "Juno")];
    for (id, title, state) in rows {
        theirs(&mut s, id, title, "Wren", state);
    }
    s.rail_open = Some("tm_wren".into());
    s.rail_pinned = true;
    s
}

/// The card as main.rs hangs it, with the window's menu layer over it.
fn card(s: State) -> Runtime<State> {
    let mut rt = Runtime::with_text(
        s,
        |s, cx| {
            let p = Palette::new(true);
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            el().w_full().h_full().children(flyout(s, &p, TOP)).children(crate::context_menu::view(s, &p, VIEW, measured))
        },
        VIEW,
        Env::new(true, 1.0),
        fonts(),
    );
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The alpha the element's own box paints with, premultiplied, as instances carry it.
fn painted_alpha(rt: &Runtime<State>, key: &str) -> f32 {
    let rect = info(rt, key).rect;
    rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH)
        .map(|i| i.fill[3])
        .unwrap_or_else(|| panic!("{key} paints nothing"))
}

fn press_at(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// `<span className="lc-fieldlabel">Conversations</span>` (RailFlyout.tsx:144); `.lc-fieldlabel` (shell.css:10815 at
// 3f8b2e0b2): the description size, weight 600, `--lc-text-secondary`, the words in their own case.
#[test]
fn conversations_is_a_field_label_in_its_own_case_and_secondary() {
    let size = length(&css(".lc-fieldlabel", "font-size"));
    let weight: f32 = css(".lc-fieldlabel", "font-weight").parse().unwrap();
    let ink = colour(&css(".lc-fieldlabel", "color"));
    let rt = card(pinned(&[("m_one", "Fix the cart", "completed")]));
    let label = info(&rt, "rail-conversations");
    assert_eq!(label.text.as_deref(), Some("Conversations"), "as written, not upper case");
    same(label.text_color.expect("painted words"), ink, "--lc-text-secondary");
    as_wide(label.rect[2], measured("Conversations", rune::TextStyle { size, weight, ..type_::BODY }), "13, weight 600, the UI face");
    // `.lc-railflyout__count { margin-left: auto }` (:18595): the count keeps the row's right end, 12 in.
    let pad = sides(&css(".lc-railflyout__label", "padding"));
    let row = info(&rt, "rail-flyout").rect;
    close(right(row) - right(info(&rt, "rail-count").rect), pad[1] + 1.0, "12 in from the card's 1 edge");
}

// `<span className="lc-mono lc-railflyout__key">Ctrl 1</span>` (RailFlyout.tsx:211) after "All of X's conversations";
// `.lc-railflyout__key` (shell.css:18716): `--lc-text-mono-label`, `--lc-text-muted`; the words take the room
// (`.lc-railflyout__action > span:first-of-type { flex: 1 }`, :18707), so it sits at the action's end, inside its 0 8.
#[test]
fn all_of_theirs_carries_its_key_at_its_end_in_muted_mono_label() {
    let size = length(&css(".lc-railflyout__key", "font-size"));
    let ink = colour(&css(".lc-railflyout__key", "color"));
    let pad = sides(&css(".lc-railflyout__action", "padding"));
    let rt = card(pinned(&[("m_one", "Fix the cart", "completed")]));
    let key = info(&rt, "rail-all-theirs-key");
    assert_eq!(key.text.as_deref(), Some("Ctrl 1"));
    same(key.text_color.expect("painted words"), ink, "--lc-text-muted");
    as_wide(key.rect[2], measured("Ctrl 1", rune::TextStyle { size, weight: 400.0, ..type_::BODY }.mono()), "10.5 mono");
    let action = info(&rt, "rail-all-theirs").rect;
    close(right(action) - right(key.rect), pad[1], "8 in from the action's end");
    assert!(key.rect[1] >= action[1] && bottom(key.rect) <= bottom(action), "on the action's own line");
}

// `<span className={`lc-dot lc-tone-${view.tone}${live ? ' is-pulsing' : ''}`} />` (RailFlyout.tsx:187) with
// `missionPhaseView(mission.phase, …)` (RailFlyout.tsx:154; status.ts:490-507 at 3f8b2e0b2): running `live`, completed
// `blue` (no list quieting in the card), interrupted and failed `red`, cancelled `muted`. Each tone's ink is
// `.lc-tone-<tone>.lc-tone-<tone>` (shell.css:19011-19033); `.lc-dot` is 6 round (:470); only the running one pulses,
// `lcPulse 1.6s` (:478) on shell.css's keyframes (:7641): 1, 0.28 half way, 1.
#[test]
fn a_rows_dot_wears_its_phases_tone_and_only_a_running_one_pulses() {
    let dot = length(&css(".lc-dot", "width"));
    let tone = |t: &str| colour(&css(&format!(".lc-tone-{t}.lc-tone-{t}"), "color"));
    let frames = &SHELL_CSS[SHELL_CSS.rfind("@keyframes lcPulse {").unwrap()..];
    let low: f32 = frames.split("50% { opacity: ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap();
    let rows = [
        ("m_run", "running", "live"),
        ("m_done", "completed", "blue"),
        ("m_cut", "interrupted", "red"),
        ("m_fail", "failed", "red"),
        ("m_stop", "cancelled", "muted"),
    ];
    let listed: Vec<(&str, &str, &str)> = rows.iter().map(|(id, state, _)| (*id, *id, *state)).collect();
    let mut rt = card(pinned(&listed));
    for (id, state, t) in rows {
        let spot = info(&rt, &format!("rail-dot-{id}"));
        assert_eq!((spot.rect[2], spot.rect[3]), (dot, dot), "{state}: 6 round");
        same(spot.fill, tone(t), &format!("{state}: lc-tone-{t}"));
    }
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
    assert!((painted_alpha(&rt, "rail-dot-m_run") - low).abs() < 0.05, "running, half way through 1.6s: {}", painted_alpha(&rt, "rail-dot-m_run"));
    assert!((painted_alpha(&rt, "rail-dot-m_done") - 1.0).abs() < 0.01, "a finished one stands still");
}

// `.lc-railflyout__empty` (shell.css:18671 at 3f8b2e0b2): `padding: 2px 12px 12px` under the rule.
#[test]
fn the_empty_line_stands_2_under_the_rule_and_12_in_and_under() {
    let pad = sides(&css(".lc-railflyout__empty", "padding"));
    let rt = card(pinned(&[]));
    let shell = info(&rt, "rail-empty").rect;
    let words = info(&rt, "rail-empty-words");
    assert_eq!(words.text.as_deref(), Some("Nothing yet — pick Wren and write below."));
    close(words.rect[1] - shell[1], pad[0], "2 above");
    close(words.rect[0] - shell[0], pad[3], "12 before");
    close(right(shell) - right(words.rect), pad[1], "12 after");
    close(bottom(shell) - bottom(words.rect), pad[2], "12 under");
}

// RailFlyout.tsx:181-185: a right-click on a row opens the same conversation menu as the sidebar's rows, at the pointer.
#[test]
fn a_right_click_on_a_row_opens_its_conversation_menu_at_the_pointer() {
    let mut rt = card(pinned(&[("m_one", "Fix the cart", "completed")]));
    let row = info(&rt, "rail-row-m_one").rect;
    let (x, y) = (row[0] + 30.0, row[1] + row[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    let menu = rt.state.row_menu.clone().expect("the conversation's menu");
    assert_eq!(menu.target, "m_one");
    assert_eq!((menu.x, menu.y), (x, y));
    assert!(menu.items.iter().any(|i| i.action == "rename") && menu.items.iter().any(|i| i.action == "save-record"));
    assert_eq!(rt.state.rail_open.as_deref(), Some("tm_wren"), "the card stays");
    // A row the list let go before the window drew again opens no menu.
    rt.update(|s, _| {
        s.row_menu = None;
        s.recent.clear();
    });
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    assert!(rt.state.row_menu.is_none());
}

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn with_store(mut s: State) -> (Fixture, Store, State) {
    let path = Fixture(std::env::temp_dir().join(format!(
        "locust-rail-rename-{}-{}",
        std::process::id(),
        locust_core::invariants::unique_nanos()
    )));
    std::fs::create_dir_all(path.0.join("electron")).unwrap();
    let store = Store::new(path.0.join("native"), path.0.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": []})).unwrap();
    s.data = Some(store.clone());
    s.org = org::load_org(&store);
    (path, store, s)
}

// M35 (Sidebar.tsx:497-521): Rename chosen in the rail pins the card of the row's teammate, and the row becomes the field
// (RailFlyout.tsx:157-180): the row's 30 and 0 8 (`.lc-railflyout__list > .lc-railflyout__rename`, shell.css:18612),
// `.lc-input`'s edge and ground (:10821), the title in it; Enter commits once, Escape abandons.
#[test]
fn rename_in_the_rail_pins_the_card_and_the_row_becomes_its_field() {
    let mut s = pinned(&[("m_one", "Fix the cart", "completed"), ("m_two", "Tax table", "completed")]);
    s.rail_open = None;
    s.rail_pinned = false;
    let (_dir, store, s) = with_store(s);
    let mut rt = card(s);
    rt.update(|s, _| sidebar::apply_org_action(s, "m_one", "rename"));
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!((rt.state.rail_open.as_deref(), rt.state.rail_pinned), (Some("tm_wren"), true), "Wren's card, pinned");
    let field = info(&rt, "rail-rename-m_one");
    assert!(!has(&rt, "rail-row-m_one"), "the row is the field");
    assert_eq!(field.label.as_deref(), Some("Name this conversation"));
    assert_eq!(rt.state.rename_draft.text, "Fix the cart", "defaultValue={{mission.title}}");
    close(field.rect[3], length(&css(".lc-railflyout__list > .lc-railflyout__rename", "height")), "the row's own height");
    same(field.fill, colour(&css(".lc-input", "background")), "--lc-bg-raised");
    let edge = css(".lc-input", "border");
    same(field.border, colour(edge.split_whitespace().nth(2).unwrap()), "--lc-border-card");
    // Enter, pressed twice before the window draws again: one rename, the second lands on no field.
    rt.update(|s, _| s.rename_draft.replace_text("Cart, shipped"));
    rt.frame(0.016);
    rt.key(rune::Key::Enter.into());
    rt.key(rune::Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(org::load_org(&store).titles.get("m_one").map(String::as_str), Some("Cart, shipped"));
    assert!(rt.state.rename_id.is_none() && rt.state.rename_draft.text.is_empty());
    // Escape abandons: nothing written.
    rt.update(|s, _| sidebar::apply_org_action(s, "m_two", "rename"));
    rt.frame(0.016);
    rt.frame(0.016);
    rt.update(|s, _| s.rename_draft.replace_text("Never this"));
    rt.frame(0.016);
    rt.key(rune::Key::Escape.into());
    rt.frame(0.016);
    assert!(rt.state.rename_id.is_none());
    assert!(!org::load_org(&store).titles.contains_key("m_two"));
}

// RailFlyout.tsx:93-111: pinned, Esc or a press anywhere outside the card closes it, except on a rail slot
// (`.lc-railslot`), whose own press moves the card or closes it; a press inside the card keeps it.
#[test]
fn pinned_a_press_outside_closes_the_card_but_not_one_on_the_rail_or_in_it() {
    let mut rt = card(pinned(&[("m_one", "Fix the cart", "completed")]));
    let card_rect = info(&rt, "rail-flyout").rect;
    press_at(&mut rt, card_rect[0] + 20.0, card_rect[1] + 20.0);
    rt.frame(0.016);
    assert_eq!(rt.state.rail_open.as_deref(), Some("tm_wren"), "a press in the card keeps it");
    press_at(&mut rt, RAIL_WIDTH / 2.0, VIEW.1 - 40.0);
    rt.frame(0.016);
    assert_eq!(rt.state.rail_open.as_deref(), Some("tm_wren"), "the rail is not outside");
    press_at(&mut rt, right(card_rect) + 80.0, card_rect[1] + 20.0);
    rt.frame(0.016);
    assert!(rt.state.rail_open.is_none() && !rt.state.rail_pinned, "a press elsewhere closes it");
    // Opened by hover, nothing listens outside: the pointer leaving closes it.
    rt.update(|s, _| s.rail_open = Some("tm_wren".into()));
    rt.frame(0.016);
    assert!(!has(&rt, "rail-flyout-outside"));
}

// Not modal (RailFlyout.tsx:105: a press on `.lc-railslot` is not outside): with Wren's card pinned, one press on Juno's
// face moves the card to Juno.
#[test]
fn pinned_one_press_on_another_face_opens_theirs() {
    let s = pinned(&[("m_one", "Fix the cart", "completed")]);
    let mut rt = Runtime::with_text(
        s,
        |s, cx| {
            let p = Palette::new(true);
            let top = s.rail_open.as_ref().and_then(|id| cx.layout(&format!("rail-{id}"))).map(|r| r[1]).unwrap_or(TOP);
            el().w_full().h_full().child(row().w_full().h_full().child(rail(s, &p))).children(flyout(s, &p, top))
        },
        VIEW,
        Env::new(true, 1.0),
        fonts(),
    );
    rt.frame(0.0);
    rt.frame(0.016);
    let juno = info(&rt, "rail-tm_juno").rect;
    press_at(&mut rt, juno[0] + juno[2] / 2.0, juno[1] + juno[3] / 2.0);
    rt.frame(0.016);
    assert_eq!((rt.state.rail_open.as_deref(), rt.state.rail_pinned), (Some("tm_juno"), true));
}

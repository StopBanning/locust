//! The Routines screen ported from Electron's `AutomationsScreen.tsx` (main 3f8b2e0b2), drawn headless in the real
//! window. Every size and colour is read from `shell.css` here (the file at 3f8b2e0b2 for every rule read below; the
//! line each comment names is main's), and every word from the component.
//!
//! Electron has no test of its own for the row's layout or its Remove; these measure what its code decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREEN_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/AutomationsScreen.tsx");
const ARMED_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/ArmedButton.tsx");
const BOT_SIZES: &str = include_str!("../../../desktop/src/renderer/src/botSizes.ts");

/// The declarations of the last rule naming `selector` on its own or in a list (the one the cascade keeps).
fn rule(selector: &str) -> &'static str {
    let mut at = None;
    for end in [" {", ",\n"] {
        let head = format!("\n{selector}{end}");
        if let Some(found) = SHELL.rfind(&head) {
            at = Some(at.map_or(found, |a: usize| a.max(found)));
        }
    }
    let at = at.unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + SHELL[at..].find('{').unwrap() + 1;
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

/// One declaration's value in that rule.
fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

/// A length as CSS gives it: `NNpx` or a token.
fn length(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

/// The two values of `padding: a b`.
fn padding(l: &Look, selector: &str) -> (f32, f32) {
    let v = decl(selector, "padding");
    let mut parts = v.split_whitespace();
    let y = length(l, parts.next().unwrap());
    (y, parts.next().map_or(y, |x| length(l, x)))
}

fn colour(l: &Look, v: &str) -> Color {
    l.c(token(v))
}

/// `BOT_SIZE.<name>` in botSizes.ts.
fn bot_size(name: &str) -> f32 {
    let at = BOT_SIZES.find(&format!("  {name}: ")).unwrap_or_else(|| panic!("no {name} in botSizes.ts"));
    BOT_SIZES[at + name.len() + 4..].split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

fn look() -> Look {
    Look::new(true)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1200.0, 1600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A Routines screen over a real data folder holding `routines`, so a Remove that goes through is seen on disk.
fn on_disk(routines: Value) -> (State, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("locust-routines-ported-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("routines.json", &json!({"schemaVersion": 1, "routines": routines})).unwrap();
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.file = crate::routines::list(&store).unwrap();
    s.data = Some(store);
    (s, root)
}

fn saved_ids(s: &State) -> Vec<String> {
    let file = crate::routines::list(s.data.as_ref().unwrap()).unwrap();
    file["routines"].as_array().unwrap().iter().map(|r| r["routineId"].as_str().unwrap().to_owned()).collect()
}

fn routine(id: &str, name: &str, schedule: Option<Value>) -> Value {
    let mut r = json!({"routineId": id, "name": name, "teammateId": "codec", "steps": ["Review changes"], "runs": 1,
        "createdAt": "2026-11-01T00:00:00.000Z", "learnedFrom": [],
        "route": {"runtime": "codex", "mode": "ask"}});
    if let Some(schedule) = schedule {
        r["schedule"] = schedule;
    }
    r
}

fn daily() -> Value {
    json!({"kind": "daily", "at": "09:00"})
}

/// The word on the armed Remove, read from the component (AutomationsScreen.tsx:403).
fn armed_words() -> &'static str {
    let at = SCREEN_TSX.find("armedLabel=\"").expect("the Remove names what its second press does") + "armedLabel=\"".len();
    &SCREEN_TSX[at..at + SCREEN_TSX[at..].find('"').unwrap()]
}

/// ArmedButton.tsx:17 `SETTLE_MS`.
fn settle_ms() -> u64 {
    let at = ARMED_TSX.find("export const SETTLE_MS = ").unwrap() + "export const SETTLE_MS = ".len();
    ARMED_TSX[at..].split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
}

/// Ages the armed Remove past the settle, as a person's second, deliberate press comes.
fn age_the_arm(rt: &mut Runtime<State>) {
    let wait = std::time::Duration::from_millis(settle_ms() + 50);
    if let Some((_, at)) = rt.state.routines.armed_remove.as_mut() {
        *at = at.checked_sub(wait).unwrap();
    }
}

#[test]
fn one_press_on_remove_removes_nothing_and_asks_remove_for_good() {
    // AutomationsScreen.tsx:398-408: Remove is an ArmedButton. ArmedButton.tsx:58-61: the first press only arms it, and
    // the armed button says and is named by `armedLabel`.
    assert_eq!(armed_words(), "Remove for good?");
    assert_eq!(super::REMOVE_ARMED, armed_words());
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    press(&mut rt, "routine-remove-rt_one");
    assert_eq!(saved_ids(&rt.state), ["rt_one"], "one press removed the routine");
    assert!(has(&rt, "routine-rt_one"), "the row is still on screen");
    let armed = info(&rt, "routine-remove-rt_one");
    assert_eq!(armed.label.as_deref(), Some(armed_words()), "the armed button is named by what the second press does");
    assert_eq!(info(&rt, "routine-remove-armed-rt_one").text.as_deref(), Some(armed_words()), "and says it");
}

#[test]
fn a_second_press_a_settle_later_removes_the_routine() {
    // ArmedButton.tsx:62-66: the second press, at least SETTLE_MS after the first, confirms.
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None), routine("rt_two", "Tidy the docs", None)]));
    let mut rt = window(s);
    press(&mut rt, "routine-remove-rt_one");
    age_the_arm(&mut rt);
    press(&mut rt, "routine-remove-rt_one");
    rt.update(|s, _| wait_for_write_test(s));
    settle(&mut rt);
    assert_eq!(saved_ids(&rt.state), ["rt_two"], "the confirmed press removed only that routine");
    assert!(!has(&rt, "routine-rt_one"));
    assert!(rt.state.routines.armed_remove.is_none());
}

#[test]
fn a_double_click_is_not_a_second_decision() {
    // ArmedButton.tsx:63-64 (M34): a second press inside SETTLE_MS does nothing.
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    press(&mut rt, "routine-remove-rt_one");
    press(&mut rt, "routine-remove-rt_one");
    assert_eq!(saved_ids(&rt.state), ["rt_one"], "two quick presses removed it");
    assert_eq!(info(&rt, "routine-remove-rt_one").label.as_deref(), Some(armed_words()), "still asking");
}

#[test]
fn escape_takes_the_question_back() {
    // ArmedButton.tsx:55-60: Escape on an armed button disarms it.
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    press(&mut rt, "routine-remove-rt_one");
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.state.routines.armed_remove.is_none(), "Escape disarmed it");
    assert_eq!(info(&rt, "routine-remove-rt_one").label.as_deref(), Some("Remove Ship the release"));
    age_the_arm(&mut rt);
    press(&mut rt, "routine-remove-rt_one");
    assert_eq!(saved_ids(&rt.state), ["rt_one"], "after Escape a press arms again, it does not remove");
}

#[test]
fn remove_is_off_while_the_routine_waits_for_review() {
    // AutomationsScreen.tsx:401-404: disabled while `routineAwaitsReview` (shared/routine-recovery.ts:9-12), with its title.
    let mut held = routine("rt_held", "Ship the release", None);
    held["execution"] = json!({"attemptId": "a1", "status": "held", "step": 1, "of": 1, "startedAt": "2026-11-01T00:00:00.000Z",
        "updatedAt": "2026-11-01T00:00:00.000Z", "steps": ["Review changes"], "reason": "Check it.", "canContinue": false});
    let (s, _root) = on_disk(json!([held]));
    let mut rt = window(s);
    let remove = info(&rt, "routine-remove-rt_held");
    assert!(SCREEN_TSX.contains("'Waiting for your review: check it and abandon it before removing it'"));
    assert_eq!(remove.help.as_deref(), Some("Waiting for your review: check it and abandon it before removing it"));
    for _ in 0..2 {
        press(&mut rt, "routine-remove-rt_held");
        age_the_arm(&mut rt);
    }
    assert!(rt.state.routines.armed_remove.is_none());
    assert_eq!(saved_ids(&rt.state), ["rt_held"]);
}

#[test]
fn the_routines_are_one_card_of_rows_with_the_card_edge_between_them() {
    // `.lc-routinelist.lc-settingcard` (shell.css:12472-12480): the card edge and radius on the raised fill. Each row
    // (shell.css:17393-17399, 17480-17484) is padded by space-3 down and space-4 across, its foot on the card edge,
    // and the last row has none (17436-17438).
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", Some(daily())), routine("rt_b", "Beta", None)]));
    let rt = window(s);
    let card = info(&rt, "routine-list");
    assert!(same(card.border, colour(&l, decl(".lc-settingcard", "border").trim_start_matches("1px solid "))), "card edge");
    assert_eq!(card.border_width, 1.0);
    assert_eq!(card.radius, length(&l, decl(".lc-settingcard", "border-radius")));
    assert!(same(card.fill, colour(&l, decl(".lc-settingcard", "background"))));
    let (pad_y, _) = padding(&l, ".lc-automations .lc-routinerow");
    let pad_x = length(&l, decl(".lc-automations > .lc-routinelist .lc-routinerow", "padding-left"));
    let (row, line) = (info(&rt, "routine-rt_a"), info(&rt, "routine-line-rt_a"));
    assert!((line.rect[0] - row.rect[0] - pad_x).abs() < 0.5 && (line.rect[1] - row.rect[1] - pad_y).abs() < 0.5, "{line:?} in {row:?}", line = line.rect);
    assert!((row.rect[0] - card.rect[0] - 1.0).abs() < 0.5 && (row.rect[2] - (card.rect[2] - 2.0)).abs() < 0.5, "rows fill the card: {row:?} in {card:?}", row = row.rect, card = card.rect);
    assert!(same(row.border, colour(&l, decl(".lc-automations > .lc-routinelist .lc-routinerow", "border-bottom-color"))));
    assert_eq!(row.border_width, 1.0, "a line under a row that is not the last");
    // The scheduled one first (AutomationsScreen.tsx:117-124), then the rest; the line under each takes its room.
    let b = info(&rt, "routine-rt_b");
    assert!((b.rect[1] - (row.rect[1] + row.rect[3])).abs() < 0.5, "no gap between rows (shell.css:17285-17288)");
    assert_eq!(b.border_width, 1.0, "the add row follows, so a line under the last routine too");
    // The last row of the card ends on the card's inner edge: nothing under it (17436-17438).
    let last = info(&rt, "routine-templates-open").rect;
    assert!((card.rect[1] + card.rect[3] - 1.0 - (last[1] + last[3])).abs() < 0.5, "{last:?} in {card:?}", card = card.rect);
}

#[test]
fn a_routine_is_one_line_face_name_chip_run_then_its_actions() {
    // AutomationsScreen.tsx:289-409 in order, `grid-template-columns: auto minmax(0, 1fr) auto auto auto`, top-aligned
    // (shell.css:17393-17399); the face `BOT_SIZE.routineRow`, a pixel down (17402-17404).
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", Some(daily()))]));
    let rt = window(s);
    let face = info(&rt, "routine-face-rt_a").rect;
    let size = bot_size("routineRow");
    assert_eq!((face[2], face[3]), (size, size));
    let keys = ["routine-face-rt_a", "routine-name-rt_a", "routine-sched-rt_a", "routine-run-rt_a", "routine-actions-rt_a"];
    let rects: Vec<[f32; 4]> = keys.iter().map(|k| info(&rt, k).rect).collect();
    let gap = length(&l, decl(".lc-automations .lc-routinerow", "gap"));
    for pair in rects.windows(2) {
        assert!((pair[1][0] - (pair[0][0] + pair[0][2]) - gap).abs() < 0.5, "one line, a gap apart: {pair:?}");
    }
    // Job232 fixes Electron's unequal-height boxes pinned to the top
    // (shell.css:17393–17410). Their first line shares Run's centre.
    let centre=|r:[f32;4]|r[1]+r[3]/2.0;
    let title=info(&rt,"routine-title-rt_a").rect;
    let seat=centre(rects[3]);
    for r in [face,title,rects[2],rects[4]] {
        assert!((centre(r)-seat).abs()<0.6,"first-line seat {r:?} vs {seat}");
    }
    let line = info(&rt, "routine-line-rt_a").rect;
    let actions = rects[4];
    assert!((line[0] + line[2] - (actions[0] + actions[2])).abs() < 0.5, "the actions end the line");
    // The name: the name ink (shell.css:17441-17451); its meta in the muted ink on one line (17850-17853, 17453-17458).
    assert_eq!(info(&rt, "routine-title-rt_a").text_color.map(|c| same(c, colour(&l, decl(".lc-automations .lc-routinerow__name", "color")))), Some(true));
    let meta = info(&rt, "routine-chain-rt_a");
    assert_eq!(meta.text_color.map(|c| same(c, colour(&l, decl(".lc-routinerow__meta", "color")))), Some(true));
    assert!(meta.rect[3] < 22.0, "one line: {:?}", meta.rect);
}

#[test]
fn the_schedule_is_a_chip_and_says_no_schedule_when_there_is_none() {
    // AutomationsScreen.tsx:344-346 and `.lc-automations .lc-routinerow__sched` (shell.css:17490-17499).
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", Some(daily())), routine("rt_b", "Beta", None)]));
    let rt = window(s);
    assert!(SCREEN_TSX.contains("{schedule ?? 'no schedule'}"));
    assert_eq!(info(&rt, "routine-when-rt_b").text.as_deref(), Some("no schedule"));
    let sel = ".lc-automations .lc-routinerow__sched";
    let chip = info(&rt, "routine-sched-rt_a");
    assert!(same(chip.border, colour(&l, decl(sel, "border").trim_start_matches("1px solid "))));
    assert_eq!(chip.border_width, 1.0);
    assert_eq!(chip.radius, length(&l, decl(sel, "border-radius")));
    let (py, px) = padding(&l, sel);
    let words = info(&rt, "routine-when-rt_a");
    assert!((words.rect[0] - chip.rect[0] - 1.0 - px).abs() < 0.5 && (words.rect[1] - chip.rect[1] - 1.0 - py).abs() < 0.5, "{:?} in {:?}", words.rect, chip.rect);
    assert_eq!(words.text_color.map(|c| same(c, colour(&l, decl(sel, "color")))), Some(true), "muted, never amber");
}

#[test]
fn pause_edit_and_remove_are_icons_named_and_titled_as_electrons() {
    // AutomationsScreen.tsx:364-408: Export a word; Pause (only with a schedule), Edit and Remove 28 squares
    // (`.lc-iconbutton`, shell.css:17683-17693) with their titles and names.
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", Some(daily())), routine("rt_b", "Beta", None)]));
    let rt = window(s);
    let side = length(&l, decl(".lc-iconbutton", "width"));
    for (key, name, title) in [
        ("routine-pause-rt_a", "Pause Alpha", "Pause: it stops going on its own; Run still runs it"),
        ("routine-edit-rt_a", "Edit Alpha", "Edit routine"),
        ("routine-remove-rt_a", "Remove Alpha", "Remove routine"),
    ] {
        assert!(SCREEN_TSX.contains(&format!("'{title}'")) || SCREEN_TSX.contains(&format!("\"{title}\"")), "{title}");
        let b = info(&rt, key);
        assert_eq!((b.rect[2], b.rect[3]), (side, length(&l, decl(".lc-iconbutton", "height"))), "{key}");
        assert_eq!(b.radius, length(&l, decl(".lc-iconbutton", "border-radius")), "{key}");
        assert_eq!(b.label.as_deref(), Some(name));
        assert_eq!(b.help.as_deref(), Some(title));
        assert_eq!(b.text, None, "{key} is a glyph, not a word");
    }
    let export = info(&rt, "routine-export-rt_a");
    assert_eq!(export.label.as_deref(), Some("Export Alpha"));
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Export") && !words.iter().any(|w| w == "Save as file"), "Export, as AutomationsScreen.tsx:365 says");
    assert!(!has(&rt, "routine-pause-rt_b"), "no Pause without a schedule (AutomationsScreen.tsx:377)");
    assert!(has(&rt, "routine-edit-rt_b") && has(&rt, "routine-remove-rt_b"));
}

#[test]
fn a_paused_routine_offers_resume() {
    let mut paused = routine("rt_a", "Alpha", Some(daily()));
    paused["paused"] = json!(true);
    let (s, _root) = on_disk(json!([paused]));
    let rt = window(s);
    let b = info(&rt, "routine-pause-rt_a");
    assert_eq!(b.label.as_deref(), Some("Resume Alpha"));
    assert_eq!(b.help.as_deref(), Some("Resume: it goes on its own again, counting from now"));
    assert!(SCREEN_TSX.contains("'Resume: it goes on its own again, counting from now'"));
}

#[test]
fn last_run_is_amber_and_the_wait_is_muted() {
    // `.lc-automations .lc-routinerow__failed` amber, `__waits` muted (shell.css:17419-17434).
    let l = look();
    let mut failed = routine("rt_a", "Alpha", None);
    failed["lastFailed"] = json!("the check still failed");
    let mut waits = routine("rt_b", "Beta", Some(daily()));
    waits["route"] = json!({"runtime": "codex", "mode": "approve-each"});
    let (s, _root) = on_disk(json!([failed, waits.clone()]));
    let rt = window(s);
    let line = info(&rt, "routine-failed-rt_a");
    assert_eq!(line.text.as_deref(), Some("Last run: the check still failed"));
    assert_eq!(line.text_color.map(|c| same(c, colour(&l, decl(".lc-automations .lc-routinerow__failed", "color")))), Some(true));
    assert!(locust_core::routines::waits_for_you(&waits).is_some());
    let w = info(&rt, "routine-waits-rt_b");
    assert_eq!(w.text_color.map(|c| same(c, colour(&l, decl(".lc-automations .lc-routinerow__waits", "color")))), Some(true));
}

#[test]
fn the_add_rows_are_rows_of_the_same_card() {
    // `.lc-routinerow.lc-routineadd` (shell.css:17656-17681): a card-colour line on top, an 18 box with the strong edge
    // and the control radius, the raised-2 fill on hover; the add rows end the card.
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", None)]));
    let mut rt = window(s);
    let card = info(&rt, "routine-list").rect;
    let add = info(&rt, "routine-templates-open");
    assert!(add.rect[1] > info(&rt, "routine-rt_a").rect[1] && add.rect[1] + add.rect[3] <= card[1] + card[3] + 0.5, "inside the card, under the rows");
    assert!(same(add.border, colour(&l, decl(".lc-routineadd", "border-top").trim_start_matches("1px solid "))));
    let plus = info(&rt, "routine-templates-open-plus");
    let side = length(&l, decl(".lc-routineadd__plus", "width"));
    assert_eq!((plus.rect[2], plus.rect[3]), (side, length(&l, decl(".lc-routineadd__plus", "height"))));
    assert!(same(plus.border, colour(&l, decl(".lc-routineadd__plus", "border").trim_start_matches("1px solid "))));
    assert_eq!(plus.radius, length(&l, decl(".lc-routineadd__plus", "border-radius")));
    assert_eq!(plus.text, None, "a glyph, not a typed +");
    let meta = info(&rt, "routine-templates-line");
    assert_eq!(meta.text_color.map(|c| same(c, colour(&l, decl(".lc-routinerow__meta", "color")))), Some(true));
    let r = add.rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    let lit = info(&rt, "routine-templates-open");
    assert!(lit.hover > 0.99, "the add row lights under the pointer");
    let _ = decl(".lc-routineadd:hover", "background");
}

#[test]
fn the_empty_shelf_lists_conversations_in_one_card_with_a_save_button_on_each() {
    // `.lc-savable__card` (shell.css:3063-3070): the card edge and radius, padded space-1; rows (3072-3089) padded
    // space-3/space-4, a hairline between; Save as routine a `.lc-button` (AutomationsScreen.tsx:259-265).
    let l = look();
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.file = json!({"schemaVersion": 1, "routines": []});
    let owner = s.teammates[0].id.clone();
    let row = |id: &str, title: &str| locust_core::engine::ConversationRow { id: id.into(), teammate: owner.clone(), title: title.into(), started_by: "the person".into(), state: "completed".into(), updated: "2026-11-20T10:00:00.000Z".into() };
    s.routines.savable = vec![
        super::SavableRow { row: row("m1", "Friday release checks"), saved: None },
        super::SavableRow { row: row("m2", "Monday triage"), saved: None },
    ];
    let rt = window(s);
    let card = info(&rt, "routine-savable-card");
    assert!(same(card.border, colour(&l, decl(".lc-savable__card", "border").trim_start_matches("1px solid "))));
    assert_eq!(card.radius, length(&l, decl(".lc-savable__card", "border-radius")));
    let inset = length(&l, decl(".lc-savable__card", "padding"));
    let first = info(&rt, "routine-savable-row-m1");
    assert!((first.rect[1] - card.rect[1] - 1.0 - inset).abs() < 0.5, "{:?} in {:?}", first.rect, card.rect);
    let (py, px) = padding(&l, ".lc-savable__row");
    let name = info(&rt, "routine-savable-face-m1").rect;
    assert!((name[0] - first.rect[0] - px).abs() < 0.5, "padded across by space-4");
    assert_eq!(name[2], bot_size("savableRow"), "the owner's face at BOT_SIZE.savableRow");
    assert!(first.rect[3] >= 2.0 * py, "padded down by space-3");
    assert_eq!(first.border_width, 0.0, "no line above the first row");
    let second = info(&rt, "routine-savable-row-m2");
    assert_eq!(second.border_width, 1.0);
    assert!(same(second.border, colour(&l, decl(".lc-savable__row + .lc-savable__row", "border-top").trim_start_matches("1px solid "))));
    let save = info(&rt, "routine-save-box-m1");
    assert!(same(save.border, l.c("border-control")) && same(save.fill, l.c("bg-control")), "a .lc-button");
    assert_eq!(save.rect[3], 30.0, "a .lc-button is 30 high");
}

#[test]
fn the_foot_note_has_its_clock_and_on_off_is_a_link() {
    // AutomationsScreen.tsx:481-490: `<Icon name="clock" size={12} />` then the sentence (`.lc-screen__note`,
    // shell.css:11605-11612, 16 above it, 13 muted); On/Off a `.lc-linkbutton` (shell.css:4029-4037), lime.
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", None)]));
    let rt = window(s);
    assert!(SCREEN_TSX.contains("<Icon name=\"clock\" size={12} />"));
    let clock = info(&rt, "routines-login-clock").rect;
    assert_eq!((clock[2], clock[3]), (12.0, 12.0));
    let words = info(&rt, "routines-login-words");
    assert!(words.rect[0] > clock[0] + clock[2], "the clock comes first");
    assert!((words.rect[0] - (clock[0] + clock[2]) - length(&l, decl(".lc-screen__note", "gap"))).abs() < 0.5);
    assert_eq!(words.text_color.map(|c| same(c, colour(&l, decl(".lc-screen__note", "color")))), Some(true));
    let note = info(&rt, "routines-login-note").rect;
    let list = info(&rt, "routine-list").rect;
    assert!((note[1] - (list[1] + list[3]) - length(&l, decl(".lc-screen__note", "margin-top"))).abs() < 0.5, "{note:?} under {list:?}");
    let link = info(&rt, "routines-login-switch");
    assert_eq!(link.text_color.map(|c| same(c, colour(&l, decl(".lc-linkbutton", "color")))), Some(true));
    assert_eq!(link.role, "button");
}

#[test]
fn job173_remove_has_electrons_destructive_wash_on_keyboard_focus_without_arming() {
    // AutomationsScreen.tsx:399–408 (ArmedButton), ArmedButton.tsx:61–65
    // (only a press arms), shell.css:17707–17712 (:hover and :focus-visible).
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    let key = "routine-remove-rt_one";
    let wash = colour(&l, decl(".lc-automations .lc-routinerow__remove:focus-visible", "background"));
    assert!(same(rt.painted_fill(key).expect("painted Remove"), Color::TRANSPARENT));
    let focusable = rt.elements().iter().filter(|el| el.focusable).count();
    for _ in 0..=focusable {
        if info(&rt, key).focus_visible { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.05);
    }
    settle(&mut rt);
    let focused = info(&rt, key);
    assert!(focused.focus_visible, "Tab reaches the real Remove button");
    assert!(same(rt.painted_fill(key).expect("painted Remove"), wash), "keyboard focus has the destructive wash");
    assert!(rt.state.routines.armed_remove.is_none(), "focus does not count as a press");
    assert_eq!(saved_ids(&rt.state), ["rt_one"]);
    rt.key(rune::Key::Tab.into());
    settle(&mut rt);
    assert!(!info(&rt, key).focus_visible);
    assert!(same(rt.painted_fill(key).expect("painted Remove"), Color::TRANSPARENT), "blur leaves no wash");
}

#[test]
fn job173_the_routines_card_starts_below_the_header_without_an_extra_inset() {
    // AutomationsScreen.tsx:147–190,281–282 and shell.css:11529–11538,
    // 17474–17478: the card is the first populated child after the header.
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", Some(daily()))]));
    let rt = window(s);
    let head = info(&rt, "routines-header").rect;
    let card = info(&rt, "routine-list").rect;
    let margin = length(&l, decl(".lc-automations > .lc-routinelist", "margin-top"));
    assert!((card[1] - (head[1] + head[3]) - margin).abs() < 0.5, "{head:?}, {card:?}: only the card margin");
}

#[test]
fn job173_routine_lines_inherit_the_written_prose_leading() {
    // shell.css:24–30,17441–17458,17490–17498,17850–17853. The control-sized
    // name, its mono caption and the schedule inherit the same line-height.
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let leading = TOKENS.split_once("--lc-leading-prose:").unwrap().1.split(';').next().unwrap().trim().parse::<f32>().unwrap();
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", Some(daily()))]));
    let rt = window(s);
    let name     = ".lc-automations .lc-routinerow__name";
    let meta     = ".lc-routinerow__meta";
    let schedule = ".lc-automations .lc-routinerow__sched";
    for (key, selector) in [("routine-title-rt_one", name), ("routine-chain-rt_one", meta), ("routine-when-rt_one", schedule)] {
        let desired = leading * length(&l, decl(selector, "font-size"));
        let got = info(&rt, key).rect[3];
        assert!((got - desired).abs() < 0.5, "{key}: {got} vs {desired}");
    }
}

#[test]
fn a03_the_login_clock_uses_the_screen_edge_not_the_card_inset() {
    // AutomationsScreen.tsx:481–490: the note is a direct child of the screen.
    // shell.css:11605–11612 adds a top margin and a clock gap, not a side
    // inset. The card alone has space-7 margins (shell.css:17474–17478).
    let l = look();
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    let shelf = info(&rt, "routines-shelf").rect;
    let note = info(&rt, "routines-login-note").rect;
    let clock = info(&rt, "routines-login-clock").rect;
    let list = info(&rt, "routine-list").rect;
    let clock_inset = length(&l, decl(".lc-automations > .lc-routinelist", "margin-left"));
    // Job232 fixes the screen-edge foot in Electron (11605–11612).
    assert!((note[0] - shelf[0]-clock_inset).abs() < 0.1, "the note starts at the list inset: note={note:?}, screen={shelf:?}");
    assert!((clock[0] - shelf[0]-clock_inset).abs() < 0.1, "the clock starts at the list inset");
    assert!((list[0] - clock[0]).abs() < 0.1, "the card and its foot share the inset");
    let words = info(&rt, "routines-login-words").rect;
    let gap = length(&l, decl(".lc-screen__note", "gap"));
    assert!((words[0] - clock[0] - clock[2] - gap).abs() < 0.1, "words follow the clock at the reference gap");
    let top = length(&l, decl(".lc-screen__note", "margin-top"));
    assert!((note[1] - list[1] - list[3] - top).abs() < 0.1, "the note follows the card's lower edge");

    // The link still opens the Startup setting (AutomationsScreen.tsx:483–488).
    press(&mut rt, "routines-login-switch");
    assert_eq!(rt.state.settings_panel.page, Some(crate::settings_pages::SettingsPageId::App));
}

#[test]
fn a04_armed_remove_reads_whole_as_teams_armed_remove_does() {
    // A decided difference (Big Brother, 21 Dec 2026): Electron keeps the 28-point icon box when armed and clips
    // "Remove for good?" to its middle word (AutomationsScreen.tsx:398–408, ArmedButton.tsx:50–52,71–73,
    // shell.css:11272–11282). Here it reads whole, drawn as Team's armed Remove is: a 26-point red-tinted button.
    let (s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    let mut rt = window(s);
    let key = "routine-remove-rt_one";
    press(&mut rt, key);
    let armed = info(&rt, key);
    let edit = info(&rt, "routine-edit-rt_one").rect;
    assert_eq!(armed.label.as_deref(), Some(armed_words()));
    assert_eq!(armed.help.as_deref(), Some(armed_words()));
    assert_eq!(armed.rect[3], 26.0, "Team's armed height");
    let words = info(&rt, "routine-remove-armed-rt_one");
    assert_eq!(words.text.as_deref(), Some(armed_words()));
    assert!(words.visible[2] >= words.rect[2] - 0.5 && words.visible[3] >= words.rect[3] - 0.5, "no part of the question is clipped");
    assert!(words.rect[0] >= armed.rect[0] && words.rect[0] + words.rect[2] <= armed.rect[0] + armed.rect[2], "the words sit inside the button");
    assert!(edit[0] + edit[2] <= armed.rect[0] || armed.rect[0] + armed.rect[2] <= edit[0], "the armed button never covers Edit");
    assert_eq!(saved_ids(&rt.state), ["rt_one"], "the first press only arms");
}

#[test]
fn a05_the_save_and_template_offers_inherit_body_leading_on_both_lines() {
    // Both offers have the same name and meta spans (AutomationsScreen.tsx:449–476).
    // The name and meta inherit the body's leading (shell.css:24–30,
    // 17441–17458,17652–17663,17850–17853).
    let l = look();
    let (mut s, _root) = on_disk(json!([routine("rt_one", "Ship the release", None)]));
    s.recent.push(locust_core::engine::ConversationRow {
        id: "done".into(),
        title: "Release check".into(),
        teammate: "codec".into(),
        started_by: "the person".into(),
        state: "completed".into(),
        updated: "2026-11-20T10:00:00.000Z".into(),
    });
    let rt = window(s);
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let leading = TOKENS.split_once("--lc-leading-prose:").unwrap().1.split(';').next().unwrap().trim().parse::<f32>().unwrap();
    let name = ".lc-automations .lc-routinerow__name";
    let meta = ".lc-routinerow__meta";
    let gap = length(&l, decl(name, "gap"));
    let pad = padding(&l, ".lc-automations .lc-routinerow").0;
    for (row, title, hint, title_words) in [
        ("routine-save-from-conversation-offer", "routine-save-from-conversation-title", "routine-save-from-conversation-hint", "Save a routine from a finished conversation"),
        ("routine-templates-open", "routine-templates-title", "routine-templates-line", "Start from a template"),
    ] {
        let row = info(&rt, row).rect;
        let title_info = info(&rt, title);
        let hint_info = if hint == "routine-save-from-conversation-hint" {
            rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Right-click any conversation, then Save as routine"))
                .expect("the Save offer's caption is painted")
        } else {
            info(&rt, hint)
        };
        assert_eq!(title_info.text.as_deref(), Some(title_words));
        assert!(hint_info.text.as_deref().is_some_and(|caption| !caption.is_empty()), "the reference caption is present");
        let title = title_info.rect;
        let hint = hint_info.rect;
        assert!((title[3] - leading * length(&l, decl(name, "font-size"))).abs() < 0.1, "the offer's title uses the reference leading: {title:?}");
        assert!((hint[3] - leading * length(&l, decl(meta, "font-size"))).abs() < 0.1, "the offer's mono meta uses the reference leading: {hint:?}");
        assert!((hint[1] - title[1] - title[3] - gap).abs() < 0.1, "the title and meta have the reference gap");
        let top_rule = decl(".lc-routineadd", "border-top").split_whitespace().next().unwrap();
        assert!((title[1] - row[1] - pad - length(&l, top_rule)).abs() < 0.1, "the title sits inside the row padding and top line");
    }
}

// AutomationsScreen.tsx:351–358: even the other routine's Run explains the
// step being replayed for this teammate.
#[test]
fn job207_automation_run_hover_names_the_running_step() {
    let (s, _root) = on_disk(json!([routine("rt_a", "Alpha", None), routine("rt_b", "Beta", None)]));
    let mut rt = window(s);
    for key in ["routine-run-rt_a", "routine-run-rt_b"] {
        assert!(info(&rt, key).focusable, "{key} can be pressed while nobody runs one");
    }
    rt.update(|s, _| {
        s.org.routines.push(crate::org::RoutineName { id: "rt_a".into(), name: "Alpha".into(), steps: 3, ..Default::default() });
        s.mission_owners.insert("m_step".into(), "codec".into());
        s.ledger_summaries.insert("m_step".into(), ledger::Summary {
            mission_id: "m_step".into(), running: true, started_by_kind: Some("routine".into()),
            started_by_routine: Some("rt_a".into()), started_by_step: Some(2), ..Default::default()
        });
    });
    settle(&mut rt);
    for key in ["routine-run-rt_a", "routine-run-rt_b"] {
        assert_eq!(info(&rt, key).help.as_deref(), Some("Alpha is running: routine · step 2 of 3"));
        assert!(!info(&rt, key).focusable, "{key} can't be started beside the running one");
        assert!((info(&rt, key).opacity - 0.45).abs() < 0.01, "{key} looks off");
    }
}

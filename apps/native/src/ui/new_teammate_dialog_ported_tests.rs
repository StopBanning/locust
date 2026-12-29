//! The New teammate / Edit teammate dialog ported from Electron's `NewTeammateDialog.tsx` (main 3f8b2e0b2), drawn
//! headless. Sizes and colours are read from `shell.css` (main's line named in each comment), words from the component,
//! `shared/ipc.ts` and the Electron tests named in each `// case:` line.
use super::*;
use crate::look::controls::Look;
use locust_core::connector_reader::{Connector, Status};
use locust_core::store::Store;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const DIALOG_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/NewTeammateDialog.tsx");
const IPC_TS: &str = include_str!("../../../desktop/src/shared/ipc.ts");
const SKILL_RUNTIMES_TS: &str = include_str!("../../../desktop/src/shared/skill-runtimes.ts");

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

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .lines()
        .flat_map(|line| line.split(';'))
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn length(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

/// `padding` as top, right, bottom, left.
fn sides(l: &Look, selector: &str) -> [f32; 4] {
    let parts: Vec<f32> = decl(selector, "padding").split_whitespace().map(|p| length(l, p)).collect();
    match parts.as_slice() {
        [a] => [*a; 4],
        [y, x] => [*y, *x, *y, *x],
        [t, x, b] => [*t, *x, *b, *x],
        [t, r, b, le] => [*t, *r, *b, *le],
        _ => panic!("{selector} padding"),
    }
}

fn colour(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop)))
}

/// The colour token at the end of a `border: 1px solid var(--lc-…)` declaration.
fn edge(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop).split_whitespace().last().unwrap()))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn look() -> Look {
    Look::new(true)
}

fn wren() -> Value {
    json!({"teammateId":"tm_wren","name":"Wren","hue":"lime","role":"Code & Migrations","createdAt":"2026-09-05T05:00:00.000Z",
        "avatar":{"shape":"classic","eyes":"dots","antenna":"single","mouth":"smile"},
        "route":{"runtime":"codex","model":"gpt-6-luna","mode":"accept-edits"}})
}

fn state(teammate: Option<Value>) -> State {
    let mut s = State::default();
    crate::team_scene(&mut s);
    s.engine = None;
    let team: Vec<Value> = teammate.iter().cloned().collect();
    s.people_panel.team = json!({ "teammates": team });
    edit(&mut s, teammate.as_ref().and_then(|t| t["teammateId"].as_str()));
    s
}

/// The dialog alone, in a window tall enough to show the whole body, as Electron's tests render the whole markup.
fn draw(mut s: State) -> Runtime<State> {
    wait_for_skills_test(&mut s);
    let mut rt = Runtime::new(s, |s, _| rune::col().items_start().child(edit_form(s, &Palette::new(true))), (1100.0, 4000.0), Env::new(true, 1.0));
    for _ in 0..6 {
        rt.frame(0.05);
    }
    rt
}

/// App.tsx:11610–11624 mounts New/Edit teammate outside the workroom,
/// so these dialog interaction tests mount the app shell, not just the pane.
fn draw_screen(mut s: State, size: (f32, f32)) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
    for _ in 0..6 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// The node the accessibility tree has for `key`.
fn node(rt: &Runtime<State>, key: &str) -> Value {
    fn walk(v: &Value, key: &str) -> Option<Value> {
        if v["key"].as_str() == Some(key) {
            return Some(v.clone());
        }
        v["children"].as_array().into_iter().flatten().find_map(|c| walk(c, key))
    }
    walk(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("no {key} in the accessibility tree"))
}

fn in_state(rt: &Runtime<State>, key: &str, state: &str) -> bool {
    node(rt, key)["states"].as_array().into_iter().flatten().any(|s| s == state)
}

fn placeholder(rt: &Runtime<State>, key: &str) -> Option<String> {
    node(rt, key)["placeholder"].as_str().map(str::to_owned)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 {
        rt.frame(0.05);
    }
}

/// A word the dialog says, read from the TSX: the text between `start` and the next `end` after it.
fn said(start: &str, end: &str) -> String {
    let at = DIALOG_TSX.find(start).unwrap_or_else(|| panic!("NewTeammateDialog.tsx does not say {start}"));
    let rest = &DIALOG_TSX[at + start.len()..];
    rest[..rest.find(end).unwrap()].trim().to_owned()
}

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn store_with(teammate: &Value) -> (Temp, Store) {
    let root = Temp(std::env::temp_dir().join(format!("locust-teammate-dialog-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&root.0).unwrap();
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[teammate],"missionOwners":{},"settings":{}})).unwrap();
    (root, store)
}

fn connectors() -> Vec<Connector> {
    // teammate-folder-row.test.tsx:109-113.
    let one = |name: &str, location: &str, status| Connector { name: name.into(), location: location.into(), status, said: None, checked_in_ms: None, last_connected_ms: None };
    vec![
        one("claude.ai Robinhood", "https://agent.robinhood.com/mcp/trading", Status::Connected),
        one("claude.ai Gmail", "https://gmailmcp.googleapis.com/mcp/v1", Status::Connected),
        one("claude.ai Notion", "https://mcp.notion.com/mcp", Status::NeedsAuth),
    ]
}

fn checked_boxes(rt: &Runtime<State>, on: bool) -> usize {
    connectors().iter().filter(|c| in_state(rt, &format!("team-connector-{}", c.name), if on { "checked" } else { "unchecked" })).count()
}

// case: offers every connector the host reported, none ticked and off when the teammate has no list (0.798)
#[test]
fn every_reported_connector_is_offered_unticked_and_the_field_says_off() {
    let mut s = state(Some(wren()));
    s.connectors.connectors = Some(connectors());
    let rt = draw(s);
    assert!(has(&rt, "team-connectors-field"));
    assert_eq!(checked_boxes(&rt, true), 0);
    assert_eq!(checked_boxes(&rt, false), 3);
    let words = texts(&rt).join("\n");
    assert!(words.contains("Off. This teammate works without your connectors"), "{words}");
    assert!(texts(&rt).iter().any(|t| t == "Robinhood"), "the claude.ai prefix is dropped");
    assert!(!texts(&rt).iter().any(|t| t == "claude.ai Robinhood"));
    // `.lc-connectorpick` (shell.css:16177-16189): 26 high, the control edge and fill, muted words at the description size.
    let l = look();
    let pick = info(&rt, "team-connector-claude.ai Gmail");
    assert!(near(pick.rect[3], length(&l, decl(".lc-connectorpick", "height"))));
    assert!(same(pick.fill, colour(&l, ".lc-connectorpick", "background")) && same(pick.border, edge(&l, ".lc-connectorpick", "border")));
}

// case: shows a teammate with one ticked as on, exactly its list, and says the rest will ask
#[test]
fn a_teammate_with_one_ticked_reads_on_and_a_press_writes_the_list() {
    let mut mate = wren();
    mate["connectors"] = json!(["claude.ai Robinhood"]);
    let (_root, store) = store_with(&mate);
    let mut s = state(Some(mate));
    s.data = Some(store.clone());
    s.connectors.connectors = Some(connectors());
    let mut rt = draw(s);
    assert_eq!(checked_boxes(&rt, true), 1);
    assert_eq!(checked_boxes(&rt, false), 2);
    let words = texts(&rt).join("\n");
    assert!(words.contains("On. The ticked ones work without asking") && words.contains("a call to one not ticked asks you first"), "{words}");
    // `.lc-connectorpick.is-on` (shell.css:16191-16195): the lime edge on the lime tint, primary words.
    let l = look();
    let on = info(&rt, "team-connector-claude.ai Robinhood");
    assert!(same(on.fill, colour(&l, ".lc-connectorpick.is-on", "background")) && same(on.border, l.c(token(decl(".lc-connectorpick.is-on", "border-color")))));
    // A tick writes at once (onSetConnectors, NewTeammateDialog.tsx:905-908).
    press(&mut rt, "team-connector-claude.ai Gmail");
    let saved = people::team(&store).unwrap();
    assert_eq!(saved["teammates"][0]["connectors"], json!(["claude.ai Robinhood", "claude.ai Gmail"]));
}

// case: still offers a connector the person has not finished signing into, dimmed
#[test]
fn a_connector_not_signed_into_yet_is_offered_dimmed() {
    let mut s = state(Some(wren()));
    s.connectors.connectors = Some(connectors());
    let rt = draw(s);
    let notion = info(&rt, "team-connector-claude.ai Notion");
    let dim: f32 = decl(".lc-connectorpick.is-unready", "opacity").parse().unwrap();
    assert!((notion.opacity - dim).abs() < 0.01, "{} vs {dim}", notion.opacity);
    assert!(notion.help.as_deref().is_some_and(|h| h.contains("not signed in yet")), "{:?}", notion.help);
}

// case: is absent while creating, and absent when the host reported nothing
#[test]
fn no_connectors_while_creating_or_when_none_were_reported() {
    let mut s = state(Some(wren()));
    s.connectors.connectors = Some(vec![]);
    assert!(!has(&draw(s), "team-connectors-field"));
    let mut s = state(None);
    s.connectors.connectors = Some(connectors());
    assert!(!has(&draw(s), "team-connectors-field"));
}

fn with_skill(runtime: &str, model: &str) -> (Temp, State) {
    let mut mate = wren();
    mate["route"] = json!({"runtime": runtime, "model": model, "mode": "accept-edits"});
    let (root, store) = store_with(&mate);
    let skill = locust_core::tune::TuneSkill { name: "check-the-cause".into(), description: "When a test fails for no clear reason".into(), body: "Read the failure first.".into() };
    locust_core::teammate_skills::add(&store, "tm_wren", &skill, None).unwrap();
    let mut s = state(Some(mate));
    s.data = Some(store);
    crate::pages::show(&mut s, crate::pages::Page::Team);
    edit(&mut s, Some("tm_wren"));
    (root, s)
}

#[test]
fn editing_a_teammate_reads_each_skill_once_across_redraws() {
    let (_root, mut s) = with_skill("claude", "sonnet");
    let second = locust_core::tune::TuneSkill {
        name: "follow-the-evidence".into(),
        description: "When a check needs an explanation".into(),
        body: "Follow the evidence.".into(),
    };
    locust_core::teammate_skills::add(s.data.as_ref().unwrap(), "tm_wren", &second, None).unwrap();
    // A new edit may overtake the first requested snapshot; start with the real current store.
    s.people_panel.skill_scope = None;
    edit(&mut s, Some("tm_wren"));
    let mut rt = draw(s);
    for _ in 0..8 {
        rt.invalidate();
        rt.frame(0.016);
    }
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"));
    assert!(texts(&rt).iter().any(|t| t == "follow-the-evidence"));
    assert_eq!(rt.state.people_panel.skills.body_reads, 2, "each SKILL.md reads once across redraws");
}

#[test]
fn polling_an_open_skill_dialog_notices_an_external_body_edit_and_remove() {
    let (_root, mut s) = with_skill("claude", "sonnet");
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let path = s.data.as_ref().unwrap().root().join("teammate-skills/tm_wren/check-the-cause/SKILL.md");
    let body = |s: &State| -> Option<String> {
        s.people_panel.skills.value().as_ref()?.as_ref().ok()?.first()?.body.clone()
    };
    let mut rt = draw(s);
    assert_eq!(body(&rt.state).as_deref(), Some("Read the failure first."));
    let reads = rt.state.people_panel.skills.body_reads;
    super::poll(&mut rt.state);
    wait_for_skills_test(&mut rt.state);
    assert_eq!(rt.state.people_panel.skills.body_reads - reads, 0, "an unchanged poll reads no skill bodies");
    std::fs::write(path, "Read the edited failure instead.").unwrap();
    let changed = super::poll(&mut rt.state);
    assert!(wait_for_skills_test(&mut rt.state) || changed, "body edit changes the dialog snapshot");
    assert_eq!(rt.state.people_panel.skills.body_reads - reads, 1, "a changed body is read once");
    assert_eq!(body(&rt.state).as_deref(), Some("Read the edited failure instead."));
    rt.invalidate();
    rt.frame(0.016);
    let remove = rt.elements().into_iter().find_map(|e| e.key.filter(|k| k.starts_with("team-skill-remove-"))).unwrap();
    press(&mut rt, &remove);
    assert!(!has(&rt, "team-tune-skills"), "Remove refreshes the dialog immediately");
}

#[test]
fn job217_skill_poll_keeps_rows_while_the_worker_is_held_and_index_is_unknown() {
    use std::sync::{Arc, Mutex, mpsc};
    let (_root, mut s) = with_skill("claude", "sonnet");
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let path = s.data.as_ref().unwrap().root().join("teammate-skills/skills.json");
    let mut rt = Box::new(draw(s));
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"));
    // Drain any quiet sampled look from setup before installing the worker gate.
    wait_for_skills_test(&mut rt.state);
    let (entered, started) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let caller = std::thread::current().id();
    std::fs::write(path, b"broken").unwrap();
    rt.state.people_panel.skill_gate = Some(Arc::new(move || {
        assert_ne!(caller, std::thread::current().id());
        entered.send(()).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    super::poll(&mut rt.state);
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.invalidate();
    rt.frame(0.05);
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"));
    release.send(()).unwrap();
    rt.state.people_panel.skill_gate = None;
    wait_for_skills_test(&mut rt.state);
    rt.invalidate();
    rt.frame(0.05);
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"), "unknown cannot remove a drawn skill");
    let mut fern = wren();
    fern["teammateId"] = json!("tm_fern");
    fern["name"] = json!("Fern");
    rt.state.people_panel.team["teammates"].as_array_mut().unwrap().push(fern);
    edit(&mut rt.state, Some("tm_fern"));
    wait_for_skills_test(&mut rt.state);
    rt.invalidate();
    rt.frame(0.05);
    assert!(!texts(&rt).iter().any(|t| t == "check-the-cause"), "a new teammate never inherits the prior skill");
    edit(&mut rt.state, None);
    rt.invalidate();
    rt.frame(0.05);
    assert!(!has(&rt, "team-tune-skills"));
}

// case: lists the skills a teammate keeps, each with Remove
#[test]
fn the_skills_a_teammate_keeps_are_listed_with_a_ghost_remove() {
    let (_root, s) = with_skill("claude", "sonnet");
    let rt = draw(s);
    let l = look();
    let label = info(&rt, "team-tune-skills");
    assert!(texts(&rt).iter().any(|t| t == "Skills"));
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"), "the skill's name");
    assert!(texts(&rt).iter().any(|t| t == "Kept from tunes. A run loads one only when the work matches when to use it."));
    let remove = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("team-skill-remove-"))).expect("Remove");
    // `.lc-ghostbutton` (shell.css:11272-11284): no fill, the strong edge.
    assert!(remove.fill.a < 0.01 && same(remove.border, edge(&l, ".lc-ghostbutton", "border")), "a ghost Remove");
    assert!(label.rect[3] > 0.0);
}

// case: says when they wait for Claude Code, and shows nothing when there are none
#[test]
fn the_skills_note_says_when_they_wait_and_no_skills_shows_nothing() {
    let any = SKILL_RUNTIMES_TS.split("SKILL_RUNTIME_ANY = '").nth(1).map(|r| r.split('\'').next().unwrap().to_owned());
    // Each scene owns a large State and Runtime. Keep those locals off
    // the calling stack so the three scenes never reserve three copies.
    #[inline(never)]
    fn skill_words(runtime: &str, model: &str) -> Vec<String> {
        let (_root, s) = with_skill(runtime, model);
        texts(&draw(s))
    }
    #[inline(never)]
    fn no_skill_words() -> Vec<String> {
        let (_root, store) = store_with(&wren());
        let mut s = state(Some(wren()));
        s.data = Some(store);
        texts(&draw(s))
    }
    let words = skill_words("gemini", "account-default").join("\n");
    let want = format!("Only a {} run is handed these", any.as_deref().unwrap_or(locust_core::skill_runtimes::SKILL_RUNTIME_ANY));
    assert!(words.contains(&want), "{want} in {words}");
    assert!(skill_words("codex", "gpt-6").join("\n").contains("A run loads one only when the work matches"));
    assert!(!no_skill_words().iter().any(|t| t == "Skills"));
}

#[test]
fn it_is_a_dialog_560_wide_with_its_head_sub_title_and_close() {
    // NewTeammateDialog.tsx:497-506; `.lc-dialog` (shell.css:10705-10717), `__head` (10719-10727), `__title` (10729-10735),
    // `__sub` (10738-10746), `__close` (10753-10767).
    let l = look();
    let mut rt = draw(state(None));
    let dialog = info(&rt, "team-form");
    assert!(near(dialog.rect[2], length(&l, decl(".lc-dialog", "width"))));
    assert!(near(dialog.radius, length(&l, decl(".lc-dialog", "border-radius"))));
    assert!(same(dialog.fill, colour(&l, ".lc-dialog", "background")) && same(dialog.border, edge(&l, ".lc-dialog", "border")));
    assert_eq!(dialog.label.as_deref(), Some("New teammate"));
    let head = info(&rt, "team-dialog-head");
    assert!(head.rect[3] >= length(&l, decl(".lc-dialog__head", "min-height")) - 0.5);
    let [_, right, _, left] = sides(&l, ".lc-dialog__head");
    let title = info(&rt, "team-dialog-title");
    assert_eq!(title.text.as_deref(), Some(said("{editing ? 'Edit teammate' : '", "'").as_str()));
    let font = dialog_title_style(&l);
    assert!(near(font.size, length(&l, decl(".lc-dialog__title", "font-size"))) && near(font.weight, decl(".lc-dialog__title", "font-weight").parse().unwrap()));
    assert!(same(title.text_color.unwrap(), colour(&l, ".lc-dialog__title", "color")));
    assert!(near(title.rect[0] - head.rect[0], left), "{left} in");
    let sub = info(&rt, "team-dialog-sub");
    assert_eq!(sub.text.as_deref(), Some(said("<span className=\"lc-dialog__sub\">", "<").as_str()));
    assert!(same(sub.text_color.unwrap(), colour(&l, ".lc-dialog__sub", "color")) && near(l.ty.body.size, length(&l, decl(".lc-dialog__sub", "font-size"))));
    let close = info(&rt, "team-dialog-close");
    assert!(near(close.rect[2], length(&l, decl(".lc-dialog__close", "width"))) && near(close.rect[3], length(&l, decl(".lc-dialog__close", "height"))));
    assert!(near(head.rect[0] + head.rect[2] - (close.rect[0] + close.rect[2]), right), "the × {right} from the right");
    press(&mut rt, "team-dialog-close");
    assert!(!rt.state.people_panel.form_open, "the × closes it");
    // An edit is "Edit teammate", not "Edit <name>".
    let rt = draw(state(Some(wren())));
    assert_eq!(info(&rt, "team-dialog-title").text.as_deref(), Some(said("{editing ? '", "'").as_str()));
}

// NewTeammateDialog.tsx:517–530 and shell.css:10821–10830 use a centered single-line input.
#[test]
fn the_name_line_is_centered_in_the_input() {
    let mut rt = draw_screen(state(None), (1100.0, 900.0));
    press(&mut rt, "person-field-0");
    rt.paste("Ada");
    rt.frame(0.05);
    let entry = info(&rt, "person-field-0");
    let [_, y, _, height] = entry.rect;
    let [_, caret_y, _, caret_height] = entry.caret.expect("Name takes focus");
    assert!(near(height, length(&look(), decl(".lc-input", "height"))));
    assert!((caret_y + caret_height / 2.0 - (y + height / 2.0)).abs() < 2.0, "{entry:?}");
}

#[test]
fn the_foot_is_cancel_then_the_primary_at_the_right_and_the_body_scrolls_between() {
    // `.lc-dialog__foot` (shell.css:11262-11270), `.lc-dialog__body` (10785-10794), `max-height` (10708); the buttons
    // NewTeammateDialog.tsx:1104-1116.
    let l = look();
    let mut s = state(None);
    s.people_panel.fields[0] = field("Ada");
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let mut rt = draw_screen(s, (1100.0, 700.0));
    let scrim = info(&rt, "team-dialog-scrim");
    assert!(same(scrim.fill, colour(&l, ".lc-scrim", "background")), "the scrim's dim");
    let dialog = info(&rt, "team-form");
    assert!(dialog.rect[3] <= scrim.rect[3] - l.t.px("space-8") + 0.5, "never taller than the window: {:?} in {:?}", dialog.rect, scrim.rect);
    let foot = info(&rt, "team-dialog-foot");
    assert!(same(foot.fill, colour(&l, ".lc-dialog__foot", "background")));
    assert!(foot.rect[1] + foot.rect[3] <= dialog.rect[1] + dialog.rect[3] + 0.5, "the foot stays on screen");
    let [_, right, _, _] = sides(&l, ".lc-dialog__foot");
    let cancel = info(&rt, "team-cancel");
    let create = info(&rt, "team-save");
    assert!(cancel.rect[0] < create.rect[0], "Cancel first, then Create teammate");
    assert!(near(foot.rect[0] + foot.rect[2] - (create.rect[0] + create.rect[2]), right), "at the right, {right} in");
    assert!(near(create.rect[0] - (cancel.rect[0] + cancel.rect[2]), length(&l, decl(".lc-dialog__foot", "gap"))));
    assert!(same(create.fill, colour(&l, ".lc-primarybutton", "background")), "the primary is the filled one");
    assert!(cancel.fill.a < 0.01 && same(cancel.border, edge(&l, ".lc-ghostbutton", "border")), "Cancel is the ghost");
    assert_eq!(texts(&rt).iter().filter(|t| *t == "Create teammate").count(), 1);
    let body = info(&rt, "team-dialog-body");
    let fields = info(&rt, "team-dialog-fields");
    assert!(fields.rect[3] > body.rect[3], "the body scrolls: {} of {}", body.rect[3], fields.rect[3]);
    press(&mut rt, "team-cancel");
    assert!(!rt.state.people_panel.form_open, "Cancel closes it");
}

#[test]
fn it_opens_first_with_what_a_teammate_is() {
    // NewTeammateDialog.tsx:509-511; `.lc-dialog__note` (shell.css:11248-11254).
    let l = look();
    let rt = draw(state(None));
    let note = info(&rt, "team-dialog-note");
    assert_eq!(note.text.as_deref(), Some(said("<p className=\"lc-dialog__note\">", "</p>").as_str()));
    assert!(same(note.text_color.unwrap(), colour(&l, ".lc-dialog__note", "color")) && near(l.ty.body.size, length(&l, decl(".lc-dialog__note", "font-size"))));
    let fields = info(&rt, "team-dialog-fields");
    let [top, _, _, left] = sides(&l, ".lc-dialog__body");
    assert!(near(note.rect[1] - fields.rect[1], top) && near(note.rect[0] - fields.rect[0], left), "first in the body");
    assert!(info(&rt, "team-identity").rect[1] > note.rect[1]);
}

#[test]
fn a_role_is_a_card_in_a_grid_of_two_and_custom_asks_what_they_do() {
    // NewTeammateDialog.tsx:160-162, 768-801; ipc.ts:4354-4362; `.lc-rolegrid` / `.lc-rolecard` (shell.css:11134-11170).
    let l = look();
    let roles: Vec<&str> = DIALOG_TSX.split("const ROLES").nth(1).unwrap().split("= (").nth(1).unwrap().split('[').nth(1).unwrap().split(']').next().unwrap()
        .split(',').map(|r| r.trim().trim_matches('\'')).filter(|r| !r.is_empty()).collect();
    let descriptions = IPC_TS.split("export const ROLE_DESCRIPTIONS").nth(1).unwrap().split('}').next().unwrap();
    let mut s = state(None);
    s.people_panel.fields[0] = field("Ada");
    let mut rt = draw(s);
    assert_eq!(roles.len(), ROLE_CARDS.len());
    for (role, _) in ROLE_CARDS {
        assert!(roles.contains(&role), "{role} is one of Electron's");
    }
    for (i, role) in roles.iter().enumerate() {
        let name = info(&rt, &format!("team-role-name-{role}"));
        assert_eq!(name.text.as_deref(), Some(*role));
        let desc_line = descriptions.lines().find(|line| line.trim_start().trim_start_matches('\'').starts_with(role)).unwrap();
        let desc = desc_line.split(": '").nth(1).unwrap().trim_end_matches(',').trim_end_matches('\'');
        let d = info(&rt, &format!("team-role-desc-{role}"));
        assert_eq!(d.text.as_deref(), Some(desc));
        assert!(same(d.text_color.unwrap(), colour(&l, ".lc-rolecard__desc", "color")));
        assert!(same(name.text_color.unwrap(), colour(&l, ".lc-rolecard__name", "color")));
        // Two to a row, in Electron's order.
        let card = info(&rt, &format!("team-role-{role}"));
        let first = info(&rt, &format!("team-role-{}", roles[i - i % 2]));
        assert!(near(card.rect[1], first.rect[1]), "{role} on the row of {}", roles[i - i % 2]);
        if i % 2 == 1 {
            assert!(near(card.rect[0] - (first.rect[0] + first.rect[2]), length(&l, decl(".lc-rolegrid", "gap"))));
            assert!(near(card.rect[2], first.rect[2]), "equal columns");
        }
    }
    // Electron's opening role is Research & Briefs (NewTeammateDialog.tsx:321), the chosen card lime.
    let opening = said("useState<TeammateRole>(initial?.role ?? '", "'");
    let chosen = info(&rt, &format!("team-role-{opening}"));
    assert!(in_state(&rt, &format!("team-role-{opening}"), "checked"));
    assert!(same(chosen.fill, colour(&l, ".lc-rolecard.is-selected", "background")) && same(chosen.border, l.c(token(decl(".lc-rolecard.is-selected", "border-color")))));
    let other = info(&rt, "team-role-Docs & QA");
    assert!(same(other.fill, colour(&l, ".lc-rolecard", "background")) && same(other.border, edge(&l, ".lc-rolecard", "border")));
    assert!(near(chosen.radius, length(&l, decl(".lc-rolecard", "border-radius"))));
    assert!(!has(&rt, "team-role-title"), "What they do is for Custom only");
    press(&mut rt, "team-role-Custom");
    assert_eq!(rt.state.people_panel.fields[1].text, "Custom");
    let words = texts(&rt);
    assert!(words.iter().any(|t| t == "What they do"));
    let hint = format!("Shown {}", said("<span className=\"lc-field__hint\">Shown", "<"));
    assert!(words.iter().any(|t| *t == hint), "{hint}");
    assert_eq!(placeholder(&rt, "team-role-title"), Some(format!("e.g. {}", said("placeholder=\"e.g.", "\""))));
    rt.state.people_panel.role_title = field("Release manager");
    let saved = build_entry_from_form(&rt.state).unwrap();
    assert_eq!(saved["role"], "Custom");
    assert_eq!(saved["roleTitle"], "Release manager");
}

#[test]
fn a_fields_name_is_the_description_size_at_600_in_secondary() {
    // `.lc-fieldlabel` (shell.css:10815-10819), on every field the dialog names.
    let l = look();
    let rt = draw(state(Some(wren())));
    let size = length(&l, decl(".lc-fieldlabel", "font-size"));
    let weight: f32 = decl(".lc-fieldlabel", "font-weight").parse().unwrap();
    let font = field_label_style(&l);
    assert!(near(font.size, size) && near(font.weight, weight), "{} {}", font.size, font.weight);
    // Every field's name is drawn in that style's colour, and as tall as a line of it.
    let one_line = info(&rt, "team-label-name").rect[3];
    for word in ["Name", "Model", "Look", "Pets", "Role", "Own copy", "Monthly limit", "Instructions"] {
        let e = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(word)).unwrap_or_else(|| panic!("no {word}"));
        assert!(same(e.text_color.unwrap(), colour(&l, ".lc-fieldlabel", "color")), "{word} in secondary");
        assert!(near(e.rect[3], one_line), "{word} drawn in the label's type: {} vs {one_line}", e.rect[3]);
    }
}

#[test]
fn the_model_is_one_line_with_change_at_its_right_and_says_what_it_runs() {
    // NewTeammateDialog.tsx:575-622; `.lc-teammatemodel__row` (shell.css:11184-11189), `__whose` (11196-11198),
    // `__hint` (11213-11216).
    let l = look();
    let mut s = state(None);
    s.engine = Some(Kind::Native);
    s.demo = true;
    s.models.insert(LEDGER_TARGET.into(), vec![]);
    let mut rt = draw(s);
    let line = info(&rt, "team-model-row");
    let name = info(&rt, "team-model-name");
    let whose = info(&rt, "team-model-whose");
    let change = info(&rt, "team-model-change");
    assert!(near(name.rect[1] + name.rect[3] / 2.0, whose.rect[1] + whose.rect[3] / 2.0), "the chat box's on the name's line");
    assert_eq!(whose.text.as_deref(), Some(" · the chat box's, until you pick one"));
    assert!(same(whose.text_color.unwrap(), colour(&l, ".lc-teammatemodel__whose", "color")));
    assert!(near(line.rect[0] + line.rect[2], change.rect[0] + change.rect[2]), "Change at the row's right");
    assert!(texts(&rt).iter().any(|t| t == "Change"));
    let hint = info(&rt, "team-model-hint");
    assert_eq!(hint.text.as_deref(), Some(said("<span className=\"lc-teammatemodel__hint\">", "</span>").as_str()));
    assert!(same(hint.text_color.unwrap(), colour(&l, ".lc-teammatemodel__hint", "color")));
    press(&mut rt, "team-model-change");
    assert!(rt.state.people_panel.model_open);
    assert!(texts(&rt).iter().any(|t| t == "Cancel"), "Change reads Cancel while the picker is open");
}

#[test]
fn the_limit_is_a_narrow_box_with_the_dollar_inside_and_says_no_limit() {
    // NewTeammateDialog.tsx:952-981; `.lc-limitinput` (shell.css:16110-16146).
    let l = look();
    let mut s = state(None);
    s.people_panel.fields[0] = field("Ada");
    let mut rt = draw(s);
    let input = info(&rt, "team-monthly-limit");
    let boxed = info(&rt, "team-limit-box");
    assert!(near(boxed.rect[2], length(&l, decl(".lc-limitinput", "width"))));
    assert_eq!(placeholder(&rt, "team-monthly-limit").as_deref(), Some("No limit"));
    assert!(same(input.fill, colour(&l, ".lc-limitinput input", "background")) && same(input.border, edge(&l, ".lc-limitinput input", "border")));
    let dollar = info(&rt, "team-limit-currency");
    assert_eq!(dollar.text.as_deref(), Some("$"));
    assert!(near(dollar.rect[0] - boxed.rect[0], length(&l, decl(".lc-limitinput__currency", "left"))), "the $ drawn inside the box");
    // Not an amount: the amber edge and Electron's words in amber, and nothing saves.
    rt.update(|s, _| s.people_panel.limit = field("five"));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let input = info(&rt, "team-monthly-limit");
    assert!(same(input.border, l.c(token(decl(".lc-limitinput input[aria-invalid='true']", "border-color")))), "amber-edged: {:?} for {:?}, invalid {}", input.border, rt.state.people_panel.limit.text, in_state(&rt, "team-monthly-limit", "invalid"));
    let hint = info(&rt, "team-limit-hint");
    assert_eq!(hint.text.as_deref(), Some(said("? 'Enter an amount like", "'").as_str()).map(|rest| format!("Enter an amount like {rest}")).as_deref());
    assert!(same(hint.text_color.unwrap(), l.c("amber-text")), "lc-tone-amber");
    assert!(in_state(&rt, "team-save", "disabled"), "Create stays off");
    assert!(in_state(&rt, "team-monthly-limit", "invalid"), "aria-invalid");
}

#[test]
fn instructions_say_their_example_and_the_approvals_card_closes_the_body() {
    // NewTeammateDialog.tsx:983-995, 1086-1099; `.lc-summarycard` (shell.css:11223-11246).
    let l = look();
    let rt = draw(state(Some(wren())));
    let box_ = info(&rt, "person-field-2");
    assert_eq!(placeholder(&rt, "person-field-2"), Some(format!("Answer {}", said("placeholder=\"Answer", "\""))));
    assert!(box_.rect[3] >= length(&l, decl(".lc-field__text", "min-height")) - 0.5);
    assert!(texts(&rt).iter().any(|t| t == "Optional. Every turn Wren takes is given these, after a group's instructions."));
    let card = info(&rt, "team-summary");
    let [top, right, _, left] = sides(&l, ".lc-summarycard");
    let summary = info(&rt, "team-permissions");
    assert!(near(summary.rect[0] - card.rect[0], left + 1.0), "{left} in, past the edge");
    assert!(card.rect[3] >= summary.rect[3] + 2.0 * top - 0.5, "{top} above and below");
    assert!(near(card.radius, length(&l, decl(".lc-summarycard", "border-radius"))));
    assert!(same(card.fill, colour(&l, ".lc-summarycard", "background")) && same(card.border, edge(&l, ".lc-summarycard", "border")));
    let label = info(&rt, "team-summary-label");
    assert_eq!(label.text.as_deref(), Some("APPROVALS"));
    let label_font = summary_label_style(&l);
    assert!(label_font.family == l.ty.mono.family && near(label_font.size, length(&l, decl(".lc-summarycard__label", "font-size"))), "lc-mono at the mono label size");
    assert!(near(card.rect[0] + card.rect[2] - (label.rect[0] + label.rect[2]), right + 1.0));
    let fields = info(&rt, "team-dialog-fields");
    let [_, _, bottom, _] = sides(&l, ".lc-dialog__body");
    assert!(near(fields.rect[1] + fields.rect[3] - (card.rect[1] + card.rect[3]), bottom), "the last thing in the body");
}

#[test]
fn own_browser_sign_ins_is_a_switch_that_writes_at_once() {
    // NewTeammateDialog.tsx:932-950: Off and On sentences, written onto the record when pressed.
    let (_root, store) = store_with(&wren());
    let mut s = state(Some(wren()));
    s.data = Some(store.clone());
    let mut rt = draw(s);
    let off = texts(&rt).into_iter().find(|t| t.starts_with("Off. Wren uses")).expect("the Off sentence");
    assert!(DIALOG_TSX.contains("uses the browser panel's shared sign-ins, as every teammate does. Turn this on to give it its own, so two teammates can be in two accounts on one site."));
    assert!(off.ends_with("uses the browser panel's shared sign-ins, as every teammate does. Turn this on to give it its own, so two teammates can be in two accounts on one site."));
    press(&mut rt, "team-own-browser");
    assert_eq!(people::team(&store).unwrap()["teammates"][0]["ownBrowser"], json!(true));
    assert!(texts(&rt).iter().any(|t| t.starts_with("On. In the browser panel, Wren signs in to sites apart from you")));
    // A new teammate has nothing to write it onto.
    assert!(!has(&draw(state(None)), "team-own-browser"));
}

#[test]
fn the_team_screen_opens_the_dialog_over_itself() {
    // App.tsx:11610–11624 (3f8b2e0b2) owns the dialog at the shell;
    // shell.css:10661–10671 starts its scrim below the title bar, over the sidebar too.
    let l = look();
    let (_root, store) = store_with(&wren());
    let mut s = state(Some(wren()));
    s.data = Some(store);
    s.people_panel.form_open = false;
    let mut rt = draw_screen(s, (1219.0, 800.0));
    assert!(!has(&rt, "team-form"));
    press(&mut rt, "team-new");
    rt.update(|s,_| wait_for_form_test(s));
    for _ in 0..6 { rt.frame(0.05); }
    let scrim = info(&rt, "team-dialog-scrim");
    let window = info(&rt, "app-window");
    let screen = info(&rt, "people-screen");
    let inset: Vec<f32> = decl(".lc-scrim", "inset").split_whitespace()
        .map(|v| if v == "0" { 0.0 } else { length(&l, v) }).collect();
    let top = inset[0];
    assert!(scrim.rect[0] < screen.rect[0], "the sidebar is under the scrim too");
    let expected = [window.rect[0] + inset[3], window.rect[1] + top,
        window.rect[2] - inset[1] - inset[3], window.rect[3] - top - inset[2]];
    assert!(scrim.rect.into_iter().zip(expected).all(|(actual, expected)| near(actual, expected)),
        "shell.css .lc-scrim inset: {:?}, expected {:?}", scrim.rect, expected);
    assert!(same(scrim.fill, colour(&l, ".lc-scrim", "background")));
    let dialog = info(&rt, "team-form");
    for axis in [0, 1] {
        assert!(near(dialog.rect[axis] + dialog.rect[axis + 2] / 2.0,
            scrim.rect[axis] + scrim.rect[axis + 2] / 2.0), "centred along axis {axis}");
    }
    assert!(dialog.rect[1] + dialog.rect[3] <= scrim.rect[1] + scrim.rect[3]);
    // The scrim itself has no onClick; the dialog's own close button does (NewTeammateDialog.tsx:497–505).
    rt.pointer_down(32.0, dialog.rect[1] + 20.0);
    rt.pointer_up(32.0, dialog.rect[1] + 20.0);
    rt.frame(0.05);
    assert!(has(&rt, "team-form"), "a press on the dim sidebar does not dismiss the dialog");
    press(&mut rt, "team-dialog-close");
    assert!(!has(&rt, "team-form"));
}

#[test]
fn create_stays_off_while_the_name_is_another_teammates_in_any_case() {
    // NewTeammateDialog.tsx:412-414 at 3f8b2e0b2: `taken` matches another teammate's name trimmed and in any case, and
    // `canCreate` needs `taken === undefined`: a second Wren would make both unreachable by name (A2.18).
    let mut s = state(None);
    s.people_panel.team = json!({ "teammates": [wren()] });
    s.people_panel.fields[0] = field(" wREN ");
    let rt = draw(s);
    assert!(in_state(&rt, "team-save", "disabled"), "Create stays off for a name another teammate has");
    // The same dialog with a free name can create: the check is the name, not the dialog.
    let mut s = state(None);
    s.people_panel.team = json!({ "teammates": [wren()] });
    s.people_panel.fields[0] = field("Ada");
    let rt = draw(s);
    assert!(!in_state(&rt, "team-save", "disabled"), "Create is on for a free name");
}

/// The words the Voice select shows on its face.
fn voice_shown(rt: &Runtime<State>) -> String {
    let [x, y, w, h] = info(rt, "team-voice").rect;
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| {
        let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
        (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
    }).collect::<Vec<_>>().join(" | ")
}

fn press_at(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} absent"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        rt.frame(0.05);
    }
}

#[test]
fn the_voice_is_a_select_of_talks_own_and_chatgpts_nine_and_its_hint_names_the_teammate() {
    // NewTeammateDialog.tsx:1071-1084, voice-call.ts:44-57.
    let rt = draw(state(None));
    assert!(texts(&rt).iter().any(|t| t == "Voice"), "the field's name");
    let select = info(&rt, "team-voice");
    assert_eq!(select.label.as_deref(), Some("Voice for this teammate"));
    assert_eq!(voice_shown(&rt), "Talk\u{2019}s own voice, from Settings", "a new teammate has Talk's own");
    let l = look();
    let instructions = info(&rt, "person-field-0");
    assert!(near(select.rect[3], length(&l, decl(".lc-input", "height"))), "an .lc-input's height: {:?}", select.rect);
    assert!(near(select.rect[2], instructions.rect[2]) || select.rect[2] > instructions.rect[2], "full width (.lc-voicepick > .lc-select flex 1)");
    assert!(texts(&rt).iter().any(|t| t == "How this teammate sounds when you press Talk in its conversation. ChatGPT\u{2019}s voices, on your ChatGPT plan; the work stays on its own AI agent."));
    let rt = draw(state(Some(wren())));
    assert!(texts(&rt).iter().any(|t| t.starts_with("How Wren sounds when you press Talk in Wren\u{2019}s conversation.")));
    // Every voice of voice-call.ts, in its order, as `Name — about`.
    let voices = include_str!("../../../desktop/src/shared/voice-call.ts");
    let words: Vec<String> = voice_options().iter().map(|o| o.words.clone()).collect();
    assert_eq!(words.len(), 10);
    for (i, line) in voices.lines().filter(|l| l.trim_start().starts_with("{ id: '")).enumerate() {
        let id = line.split("id: '").nth(1).unwrap().split('\'').next().unwrap();
        let about = line.split("about: '").nth(1).unwrap().split('\'').next().unwrap();
        let name = format!("{}{}", id[..1].to_uppercase(), &id[1..]);
        assert_eq!(words[i + 1], format!("{name} \u{2014} {about}"));
    }
}

#[test]
fn choosing_a_voice_saves_it_and_talks_own_takes_it_off_an_edit() {
    // NewTeammateDialog.tsx:398 `...(voice !== '' ? { voice } : editing ? { voice: null } : {})`.
    let mut rt = draw_screen(state(Some(wren())), (1400.0, 3200.0));
    // Select.tsx opens its list on a click (`onClick`), never on the pointer passing over it.
    let (x, y) = rt.find("team-voice").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert!(!has(&rt, "team-voice-maple"), "hovering leaves the list shut");
    press_at(&mut rt, "team-voice");
    assert!(has(&rt, "team-voice-maple"), "the list opens");
    press_at(&mut rt, "team-voice-maple");
    assert!(!has(&rt, "team-voice-maple"), "the list closes on a choice");
    let select = include_str!("../../../desktop/src/renderer/src/components/Select.tsx");
    assert!(select.contains("setOpen(false)\n    buttonRef.current?.focus()"));
    assert!(info(&rt, "team-voice").focused, "the mouse choice leaves keyboard focus on the select");
    assert_eq!(voice_shown(&rt), "Maple \u{2014} Cheerful and candid");
    assert_eq!(build_entry_from_form(&rt.state).unwrap()["voice"], "maple", "Save writes it");
    press_at(&mut rt, "team-voice");
    press_at(&mut rt, "team-voice-talk");
    assert!(build_entry_from_form(&rt.state).unwrap().get("voice").is_none(), "Talk's own: the record keeps no voice");
    // A kept voice opens chosen.
    let mut kept = wren();
    kept["voice"] = json!("cove");
    let rt = draw(state(Some(kept)));
    assert_eq!(voice_shown(&rt), "Cove \u{2014} Composed and direct");
}

// case: NewTeammateDialog.tsx:790–798 gives the Custom role an HTML text input and maxLength.
#[test]
fn job171_custom_role_stops_at_the_html_limit_in_the_mounted_box() {
    let limit: usize = DIALOG_TSX.split_once("value={roleTitle}").unwrap().1
        .split_once("maxLength={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
    let mut rt = draw(state(Some(wren())));
    press(&mut rt, "team-role-Custom");
    press(&mut rt, "team-role-title");
    let prefix = "x".repeat(limit - 2);
    rt.paste(format!("{prefix}🦉Z"));
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.role_title.text, format!("{prefix}🦉"));
    rt.paste("X");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.role_title.text, format!("{prefix}🦉"));
    rt.key(rune::Key::Command('a').into());
    rt.paste("Review all releases");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.role_title.text, "Review all releases", "a selection makes room for its replacement");
}

// case: NewTeammateDialog.tsx:982–991 and shared/ipc.ts:1757 cap the textarea's input, not just its save.
#[test]
fn job171_teammate_instructions_stop_at_the_html_limit_in_the_mounted_box() {
    let limit: usize = IPC_TS.split_once("export const MAX_TEAMMATE_INSTRUCTIONS = ").unwrap().1
        .lines().next().unwrap().trim().replace('_', "").parse().unwrap();
    let mut rt = draw(state(Some(wren())));
    press(&mut rt, "person-field-2");
    let prefix = format!("Scope\n{}", "t".repeat(limit - 7));
    assert_eq!(prefix.encode_utf16().count(), limit - 1);
    // A whole surrogate pair cannot fit in the one unit left.
    rt.paste(format!("{prefix}🦉Z"));
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.fields[2].text, prefix);
    rt.paste("X");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.fields[2].text, format!("{prefix}X"));
    rt.paste("Y");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.fields[2].text, format!("{prefix}X"));
    rt.key(rune::Key::Command('a').into());
    rt.paste("Check the new version.");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.fields[2].text, "Check the new version.", "a selection makes room for its replacement");
}

// case: NewTeammateDialog.tsx:518–531 lets a replacement fit within the Name input's maxLength.
#[test]
fn job171_name_replacement_can_use_the_room_in_its_selection() {
    let limit: usize = DIALOG_TSX.split_once("value={name}").unwrap().1
        .split_once("maxLength={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
    let mut s = state(Some(wren()));
    s.people_panel.fields[0] = field(&"A".repeat(limit));
    let mut rt = draw(s);
    press(&mut rt, "person-field-0");
    rt.key(rune::Key::Command('a').into());
    rt.paste("B".repeat(limit + 1));
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.fields[0].text, "B".repeat(limit));
}

/// CSS line boxes and the border box, not a held font's glyph ink (shell.css:24–37,
/// 10785–10808,11134–11170,11248–11254; NewTeammateDialog.tsx:507–515,769–785).
#[test]
fn job182_a15_the_mounted_opening_note_and_role_cards_keep_the_css_line_boxes() {
    let l = look();
    let rt = draw_screen(state(None), (1219.0, 800.0));
    let note = info(&rt, "team-dialog-note");
    let note_lh = length(&l, decl(".lc-dialog__note", "font-size"))
        * decl(".lc-dialog__note", "line-height").parse::<f32>().unwrap();
    let note_lines = (note.rect[3] / note_lh).round();
    assert!(note_lines >= 1.0 && near(note.rect[3], note_lines * note_lh), "opening note line box: {note:?}");
    assert!(near(info(&rt, "team-identity").rect[1] - note.rect[1] - note.rect[3],
        length(&l, decl(".lc-dialog__body", "gap"))), "note and identity keep the body gap");

    let role = "Docs & QA";
    let card = info(&rt, &format!("team-role-{role}"));
    let name = info(&rt, &format!("team-role-name-{role}"));
    let desc = info(&rt, &format!("team-role-desc-{role}"));
    let inherited: f32 = l.t.raw(token(decl("body", "line-height"))).parse().unwrap();
    let name_lh = length(&l, decl(".lc-rolecard__name", "font-size")) * inherited;
    let desc_lh = length(&l, decl(".lc-rolecard__desc", "font-size"))
        * decl(".lc-rolecard__desc", "line-height").parse::<f32>().unwrap();
    let desc_gap = length(&l, decl(".lc-rolecard__desc", "margin-top"));
    let [_, _, _, left] = sides(&l, ".lc-rolecard");
    let border = length(&l, decl(".lc-rolecard", "border").split_whitespace().next().unwrap());
    assert!(near(name.rect[0] - card.rect[0], left + border), "border lays out inside the card's padding, {:?} {:?}", name.rect, card.rect);
    assert!(near(name.rect[3], name_lh), "the role name inherits the shell's leading: {:?} vs {name_lh}", name.rect);
    assert!(near(desc.rect[3], desc_lh), "the description has its own leading: {:?} vs {desc_lh}", desc.rect);
    assert!(near(desc.rect[1] - name.rect[1] - name.rect[3], desc_gap), "the description follows its name");
}

// case: The short member of an equal-height Role row centers its contents inside the button (NewTeammateDialog.tsx:771–783; shell.css:11134–11170).
#[test]
fn job182_a15_a_short_role_centers_beside_a_wrapping_description() {
    // The dialog's own cards are wide enough for every description in Figtree, so the grid is drawn alone, narrower.
    let mut uneven = false;
    for width in [300.0, 340.0, 380.0, 420.0] {
        let mut rt = Box::new(Runtime::new(state(None), |s: &State, _| {
            crate::look::configure_fonts(&s.settings_panel.settings, false);
            col().w_full().child(role_section(s, &Look::new(true)))
        }, (width, 1200.0), Env::new(true, 1.0)));
        rt.frame(0.0);
        for pair in ROLE_CARDS.chunks_exact(2) {
            let box_parts = |(role, _): (&str, &str)| {
                (info(&rt, &format!("team-role-{role}")).rect,
                 info(&rt, &format!("team-role-name-{role}")).rect,
                 info(&rt, &format!("team-role-desc-{role}")).rect)
            };
            let boxes = [box_parts(pair[0]), box_parts(pair[1])];
            let [(a, _, ad), (b, _, bd)] = boxes;
            assert!(near(a[3], b[3]), "the CSS grid gives both buttons the same row height");
            uneven |= !near(ad[3], bd[3]);
            for (card, name, desc) in boxes {
                let above = name[1] - card[1];
                let below = card[1] + card[3] - desc[1] - desc[3];
                assert!(near(above, below), "the button centers its content: top {above}, bottom {below}");
            }
        }
    }
    assert!(uneven, "one of these widths wraps one description of a pair and not the other");
}

#[derive(Default)]
struct PreviewTrace {
    started: std::sync::atomic::AtomicUsize,
    dropped: std::sync::atomic::AtomicUsize,
    finished: std::sync::atomic::AtomicBool,
    no_output: std::sync::atomic::AtomicBool,
    fault: std::sync::atomic::AtomicBool,
    hold: std::sync::Mutex<Option<PreviewHold>>,
}
struct PreviewHold {
    entered: std::sync::mpsc::Sender<Arc<std::sync::atomic::AtomicBool>>,
    release: std::sync::mpsc::Receiver<()>,
    cancelled: std::sync::mpsc::Sender<()>,
}
struct PreviewAudio(Arc<PreviewTrace>);
struct PreviewLease(Arc<PreviewTrace>);
impl locust_core::voice_audio::Audio for PreviewAudio {
    fn record(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::Recording>, String> {
        panic!("A kept greeting must never open the microphone")
    }
    fn call(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::AudioPeer>, String> {
        panic!("A kept greeting must never start a call")
    }
    fn prepare_play(&self, audio: &[u8], cancel: Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn locust_core::voice_audio::Playback>, String> {
        assert!(locust_core::voice_preview::valid_greeting(audio));
        if self.0.no_output.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("No audio output device is available.".into());
        }
        let hold = locust_core::invariants::lock(&self.0.hold).take();
        if let Some(hold) = hold {
            hold.entered.send(cancel.clone()).unwrap();
            hold.release.recv().unwrap();
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                hold.cancelled.send(()).unwrap();
                return Err("Cancelled".into());
            }
        }
        assert!(!self.0.fault.load(std::sync::atomic::Ordering::Acquire), "fixture playback start fault");
        Ok(Box::new(PreviewLease(Arc::clone(&self.0))))
    }
}
impl locust_core::voice_audio::Playback for PreviewLease {
    fn enable(&self) {
        self.0.started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn finished(&self) -> bool {
        self.0.finished.load(std::sync::atomic::Ordering::SeqCst)
    }
}
impl Drop for PreviewLease {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn voice_preview_fixture(voice: Option<&str>) -> (Temp, Runtime<State>, Arc<PreviewTrace>) {
    let mut teammate = wren();
    teammate["voice"] = json!(voice);
    let (dir, store) = store_with(&teammate);
    if let Some(voice) = voice {
        let mut kept = vec![0; 1000];
        kept[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
        locust_core::voice_preview::save(&store, voice, &kept).unwrap();
    }
    let mut s = state(Some(teammate));
    // The mounted action wears the real window poll, which bypasses data work in demo mode.
    s.demo = false;
    s.data = Some(store);
    s.browser.initialized = true;
    s.voice = crate::voice_panel::Panel::picture();
    let trace = Arc::<PreviewTrace>::default();
    s.voice.audio = Some(Arc::new(PreviewAudio(Arc::clone(&trace))));
    (dir, draw_screen(s, (1219.0, 3000.0)), trace)
}

fn preview_button(rt: &Runtime<State>) -> ElementInfo {
    info(rt, "team-voice-play")
}

fn wait_for_preview_state(
    rt: &mut Runtime<State>,
    why: &str,
    reached: impl Fn(&Runtime<State>) -> bool,
) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !reached(rt) {
        assert!(std::time::Instant::now() < deadline, "{why}");
        rt.update_if(|s, tx| crate::poll_data(s, 0.0, tx));
        rt.frame(0.0);
        if !reached(rt) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn wait_for_preview(rt: &mut Runtime<State>, trace: &PreviewTrace, count: usize) {
    wait_for_preview_state(rt, "the kept greeting never starts", |rt| {
        trace.started.load(std::sync::atomic::Ordering::SeqCst) == count
            && texts(rt).iter().any(|t| t == "Stop")
    });
}

// case: VoicePlay.tsx:25–37,41–48 — second press stops the only playing greeting.
#[test]
fn job183_a16_a_second_press_stops_the_only_mounted_preview() {
    use std::sync::atomic::Ordering::SeqCst;
    let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
    press_at(&mut rt, "team-voice-play");
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Stop Maple"));
    assert!(texts(&rt).iter().any(|t| t == "Getting Maple…"));
    wait_for_preview(&mut rt, &trace, 1);
    assert!(texts(&rt).iter().any(|t| t == "Stop"));
    press_at(&mut rt, "team-voice-play");
    assert_eq!(trace.started.load(SeqCst), 1, "a stop is not another start");
    assert_eq!(trace.dropped.load(SeqCst), 1, "the live lease is released");
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
}

// case: VoicePlay.tsx:20,34–37 — end and unmount stop the preview and release it.
#[test]
fn job183_a16_end_and_dialog_close_release_the_preview_and_restore_idle() {
    use std::sync::atomic::Ordering::SeqCst;
    let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    press_at(&mut rt, "team-voice-play");
    wait_for_preview(&mut rt, &trace, 1);
    trace.finished.store(true, SeqCst);
    wait_for_preview_state(&mut rt, "the ended greeting never returns to idle", |rt| {
        preview_button(rt).label.as_deref() == Some("Hear Maple")
            && trace.dropped.load(SeqCst) == 1
    });
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
    assert_eq!(trace.dropped.load(SeqCst), 1);
    trace.finished.store(false, SeqCst);
    press_at(&mut rt, "team-voice-play");
    wait_for_preview(&mut rt, &trace, 2);
    press_at(&mut rt, "team-dialog-close");
    assert_eq!(trace.dropped.load(SeqCst), 2, "closing cancels before another poll");
    assert!(!rt.state.people_panel.form_open);
    rt.update(|s, _| edit(s, Some("tm_wren")));
    rt.frame(0.0);
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
}

// case: VoicePlay.tsx:41–48 — Tell why Hear it waits when Talk's own voice is held.
#[test]
fn job183_a16_talks_own_keeps_the_preview_disabled() {
    let (_dir, mut rt, trace) = voice_preview_fixture(None);
    let button = preview_button(&rt);
    assert!(!button.focusable);
    assert_eq!(button.label.as_deref(), Some("Pick a voice to hear it"));
    assert_eq!(button.help.as_deref(), Some("Pick a voice to hear it"));
    assert!(texts(&rt).iter().any(|t| t == "Hear it"));
    press_at(&mut rt, "team-voice-play");
    assert_eq!(trace.started.load(std::sync::atomic::Ordering::SeqCst), 0);
}

// case: VoicePlay.tsx:22,33–37,50 — no host mounts no preview; refused playback restores the button.
#[test]
fn job183_a16_no_preview_host_or_output_is_not_a_playing_sample() {
    let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    trace.no_output.store(true, std::sync::atomic::Ordering::SeqCst);
    press_at(&mut rt, "team-voice-play");
    wait_for_preview_state(&mut rt, "the player refusal never lands", |rt| {
        preview_button(rt).label.as_deref() == Some("Hear Maple")
    });
    assert!(texts(&rt).iter().any(|t| t == "The kept greeting could not play."));
    assert_eq!(trace.started.load(std::sync::atomic::Ordering::SeqCst), 0);
    rt.update(|s, _| s.voice.audio = None);
    wait_for_preview_state(&mut rt, "the preview control must leave when its host is removed", |rt| {
        !has(rt, "team-voice-play")
    });
    assert!(!has(&rt, "team-voice-play"));
    assert!(has(&rt, "team-voice"), "the voice choice still works with no preview host");
}

// case: voicePreview.ts:64–69 — a host with no kept greeting and no live preview reports unavailable, never fakes sound.
#[test]
fn job183_a16_an_uncached_greeting_explains_the_unavailable_first_call() {
    let (dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    std::fs::remove_file(dir.0.join("native/voice-previews/maple.webm")).unwrap();
    press_at(&mut rt, "team-voice-play");
    wait_for_preview_state(&mut rt, "the missing greeting never lands", |rt| {
        preview_button(rt).label.as_deref() == Some("Hear Maple")
    });
    let note = info(&rt, "team-voice-preview-note");
    let l = look();
    assert_eq!(note.text.as_deref(), Some("Maple cannot be played here."));
    assert_eq!(note.role, "status");
    assert!(same(note.text_color.unwrap(), colour(&l, ".lc-voiceplay__note", "color")));
    let leading: f32 = l.t.raw(token(decl("body", "line-height"))).parse().unwrap();
    assert!(near(note.rect[3], length(&l, decl(".lc-voiceplay__note", "font-size")) * leading));
    assert_eq!(trace.started.load(std::sync::atomic::Ordering::SeqCst), 0);
}


/// VoicePlay.tsx:41–51: the idle button names its own voice, is enabled, and explains the plan.
#[test]
fn job185_names_the_voice_it_plays_and_says_it_is_a_play() {
    // case: names the voice it plays, and says it is a play
    let (_dir, rt, _trace) = voice_preview_fixture(Some("sol"));
    let button = preview_button(&rt);
    assert_eq!(button.label.as_deref(), Some("Hear Sol"));
    assert_eq!(button.help.as_deref(), Some("Hear Sol say hello. The first time takes a few seconds, on your ChatGPT plan."));
    assert!(button.focusable);
    assert!(rt.elements().iter().any(|el| !el.exiting
        && el.path.starts_with(&format!("{}/", button.path))
        && el.text.as_deref() == Some("Hear it")));
}

/// VoicePlay.tsx:22,44–46: only a host can show the button, and it must wait for an actual choice.
#[test]
fn job185_waits_for_a_voice_and_mounts_no_play_without_a_host() {
    // case: waits for a voice to be picked, and is not there without a way to play one
    let (_dir, mut rt, trace) = voice_preview_fixture(None);
    let button = preview_button(&rt);
    assert_eq!(button.help.as_deref(), Some("Pick a voice to hear it"));
    assert!(!button.focusable);
    press_at(&mut rt, "team-voice-play");
    assert_eq!(trace.started.load(std::sync::atomic::Ordering::SeqCst), 0);
    rt.update(|s, _| {
        s.people_panel.entry["voice"] = json!("sol");
        s.voice.audio = None;
    });
    rt.frame(0.0);
    assert!(has(&rt, "team-voice"));
    assert!(!has(&rt, "team-voice-play"));
}

#[test]
fn name_takes_focus_when_create_or_edit_opens() {
    assert!(DIALOG_TSX.contains("nameRef.current?.focus()"));
    for teammate in [None, Some(wren())] {
        let creating = teammate.is_none();
        let mut rt = draw_screen(state(teammate), (1120.0, 820.0));
        let name = info(&rt, "person-field-0");
        assert!(name.focused && name.caret.is_some());
        if creating {
            rt.key(rune::Key::Text("Ada".into()).into());
            rt.frame(0.05);
            assert_eq!(rt.state.people_panel.fields[0].text, "Ada");
        }
    }
}

#[test]
fn the_teammates_folder_clamps_the_path_and_shows_it_in_full_on_hover() {
    assert!(DIALOG_TSX.contains("title={initial?.folder ?? 'The project folder'}"));
    assert_eq!(decl(".lc-folderrow__path", "-webkit-line-clamp"), "2");
    let path = format!("/fixture/{}/project", "subfolder/".repeat(30));
    let mut entry = wren();
    entry["folder"] = json!(path);
    let mut s = state(Some(entry));
    s.engine = Some(Kind::Native);
    let mut rt = draw_screen(s, (1120.0, 2700.0));
    let node = info(&rt, "team-folder-path");
    let paint = look();
    assert!(same(node.fill, colour(&paint, ".lc-folderrow__path", "background")));
    assert!(same(node.border, edge(&paint, ".lc-folderrow__path", "border")));
    assert_eq!(node.help.as_deref(), Some(path.as_str()));
    let [top, _, bottom, _] = sides(&paint, ".lc-folderrow__path");
    assert!(node.rect[3] <= 2.0 * type_::BODY.line_height + top + bottom + 2.5);
    let (x, y) = rt.find("team-folder-path").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(1.0);
    assert_eq!(rt.help_tooltip().map(|(words, _)| words), Some(path.as_str()));
}

#[test]
fn an_unselected_role_eases_its_hover_border_over_electrons_motion_token() {
    let s = state(None);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| rune::col().items_start().child(edit_form(s, &Palette::new(true))),
        (1100.0, 4000.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let key = "team-role-Docs & QA";
    let (x, y) = rt.find(key).unwrap();
    let rest = info(&rt, key).hover;
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.045);
    let middle = info(&rt, key).hover;
    assert!(middle > rest && middle < 1.0, "{middle}");
    for _ in 0..4 { rt.frame(0.045); }
    assert!(near(info(&rt, key).hover, 1.0));
}

#[test]
fn at_947_the_teammate_model_wraps_inside_the_inline_editor() {
    let mut entry = wren();
    entry["route"] = json!({"runtime":"codex","model":"very-long-model".repeat(13),"mode":"ask"});
    let mut s = state(Some(entry));
    s.engine = Some(Kind::Native);
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (947.0, 780.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let route = info(&rt, "team-model-name");
    let change = info(&rt, "team-model-change");
    // NewTeammateDialog.tsx:576–590 and shell.css:11184–11198 keep the route
    // in a shrinkable column with Change on its right.
    assert!(route.rect[0] + route.rect[2] + 6.0 <= change.rect[0] + 0.25);
    assert!(route.rect[3] > 13.5 * 1.55);
    assert!(info(&rt, "person-field-0").focused);
}

#[test]
fn narrow_teammate_editor_tabs_through_the_mounted_dialog_in_both_directions() {
    let mut entry = wren();
    entry["name"] = json!("W".repeat(40));
    entry["role"] = json!("Custom");
    entry["roleTitle"] = json!("W".repeat(60));
    let mut s = state(Some(entry));
    s.engine = Some(Kind::Native);
    s.demo = true;
    s.people_panel.error = "This teammate could not be saved. Try again.".into();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (947.0, 780.0), Env::new(true, 1.0), fonts);
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);

    let focused = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.focused).expect("modal has focus");
    let dialog = info(&rt, "team-form");
    let prefix = format!("{}/", dialog.path);
    let start = focused(&rt);
    assert_eq!(start.key.as_deref(), Some("person-field-0"));
    let mut forward = vec![start.path.clone()];
    let mut keys = vec![start.key];
    for _ in 0..256 {
        rt.key(rune::Key::Tab.into());
        rt.frame(0.0);
        let next = focused(&rt);
        assert!(next.path.starts_with(&prefix), "Tab went outside the editor: {next:?}");
        if next.path == forward[0] { break; }
        assert!(!forward.contains(&next.path), "repeated Tab stop: {next:?}");
        assert!(next.rect[0] >= dialog.rect[0] - 0.25 && next.rect[0] + next.rect[2] <= dialog.rect[0] + dialog.rect[2] + 0.25, "{next:?}");
        forward.push(next.path);
        keys.push(next.key);
    }
    assert_eq!(focused(&rt).path, forward[0], "Tab wraps back to Name");
    // NewTeammateDialog.tsx:520–589,768–820,956–1001,1074–1115.
    let mut cursor = 0;
    for anchor in ["person-field-0", "team-model-change", "team-role-title", "team-own-copy",
        "team-monthly-limit", "person-field-2", "team-interview", "team-voice", "team-cancel",
        "team-save", "team-dialog-close"] {
        let at = keys[cursor..].iter().position(|key| key.as_deref() == Some(anchor))
            .unwrap_or_else(|| panic!("{anchor} absent or out of order: {keys:?}"));
        cursor += at + 1;
    }
    for expected in forward.iter().rev().chain(std::iter::once(&forward[0])).take(forward.len()) {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(0.0);
        assert_eq!(&focused(&rt).path, expected);
    }
    assert!(info(&rt, "team-dialog-error").rect[2] <= dialog.rect[2] - 36.0 + 0.25);
}

#[test]
fn narrow_inline_model_picker_enters_search_and_keeps_change_before_it() {
    let mut s = state(Some(wren()));
    s.engine = Some(Kind::Native);
    s.demo = true;
    s.models.insert(LEDGER_TARGET.into(), vec![locust_core::engine::Models {
        teammate: None, runtime: "codex".into(), model: None, effort: None, models: vec![
            locust_core::engine::Model { id: "gpt-5".into(), name: "GPT-5".into(), efforts: vec![] },
        ],
    }]);
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (947.0, 780.0), Env::new(true, 1.0), fonts);
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    press(&mut rt, "team-model-change");
    let field = info(&rt, "model-search");
    assert!(field.focused, "RoutePicker.tsx:421–430 autofocuses its inline search");
    let bounds = info(&rt, "team-dialog-body").rect;
    for key in ["model-search", "model-menu"] {
        let [x, _, width, _] = info(&rt, key).rect;
        assert!(x >= bounds[0] - 0.25 && x + width <= bounds[0] + bounds[2] + 0.25, "{key}");
    }
}

// NewTeammateDialog.tsx:1047–1053,1067 and main/index.ts:5806–5813:
// a refused Remove keeps the old skills and says why beside the list.
#[cfg(unix)]
#[test]
fn job210_a_refused_remove_says_so_beside_the_skills_and_can_retry() {
    let (_root, s) = with_skill("claude", "sonnet");
    let store = s.data.as_ref().unwrap().clone();
    // The actual index write must fail: nothing new can be written beside it.
    use std::os::unix::fs::PermissionsExt;
    let kept_in = store.root().join("teammate-skills");
    let writable = std::fs::metadata(&kept_in).unwrap().permissions();
    std::fs::set_permissions(&kept_in, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut rt = draw(s);
    let remove = rt.elements().into_iter().find_map(|e| e.key.filter(|k| k.starts_with("team-skill-remove-"))).unwrap();
    press(&mut rt, &remove);
    let refusal = "That skill could not be removed. The teammate’s skills are unchanged.";
    assert!(texts(&rt).iter().any(|t| t == refusal), "the dialog must say the same refusal as Electron");
    let alert = node(&rt, "team-skill-problem");
    assert_eq!(alert["role"].as_str(), Some("alert"));
    assert!(texts(&rt).iter().any(|t| t == "check-the-cause"), "the skill is still drawn");
    assert_eq!(locust_core::teammate_skills::list_checked(&store, Some("tm_wren")).unwrap().len(), 1);
    std::fs::set_permissions(&kept_in, writable).unwrap();
    press(&mut rt, &remove);
    assert!(!texts(&rt).iter().any(|t| t == refusal), "a successful retry clears the old refusal");
    assert!(!has(&rt, "team-tune-skills"));
    assert!(locust_core::teammate_skills::list_checked(&store, Some("tm_wren")).unwrap().is_empty());
}

#[test]
fn stopping_a_held_preview_start_keeps_the_window_live_and_replays_once() {
    use std::sync::{atomic::Ordering, mpsc};
    let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    let (entered, opening) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    let (cancelled, stopped) = mpsc::channel();
    *locust_core::invariants::lock(&trace.hold) = Some(PreviewHold { entered, release: hold, cancelled });
    press_at(&mut rt, "team-voice-play");
    let timeout = Duration::from_secs(30);
    let cancel = opening.recv_timeout(timeout).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).iter().any(|t| t == "Getting Maple…"));
    rt.key(rune::Key::Tab.into());
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|element| element.focused));
    press_at(&mut rt, "team-voice-play");
    assert!(cancel.load(Ordering::Acquire));
    release.send(()).unwrap();
    stopped.recv_timeout(timeout).unwrap();
    assert_eq!(trace.started.load(Ordering::SeqCst), 0);
    press_at(&mut rt, "team-voice-play");
    wait_for_preview(&mut rt, &trace, 1);
    press_at(&mut rt, "team-voice-play");
    assert_eq!(trace.dropped.load(Ordering::SeqCst), 1);
}

#[test]
fn a_faulted_preview_start_shows_the_refusal_and_releases_the_button() {
    use std::sync::atomic::Ordering;
    let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
    trace.fault.store(true, Ordering::Release);
    press_at(&mut rt, "team-voice-play");
    wait_for_preview_state(&mut rt, "playback fault refusal never arrives", |rt| {
        texts(rt).iter().any(|t| t == "The kept greeting could not play.")
    });
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
    assert_eq!(trace.started.load(Ordering::SeqCst), 0);
}

#[test]
fn a_held_greeting_cannot_start_after_the_dialog_voice_or_profile_changes() {
    use std::sync::{atomic::Ordering, mpsc};
    for change in ["close", "voice", "profile"] {
        let (_dir, mut rt, trace) = voice_preview_fixture(Some("maple"));
        let (_other, other_store) = store_with(&wren());
        let (entered, opening) = mpsc::channel();
        let (release, hold) = mpsc::channel();
        let (cancelled, stopped) = mpsc::channel();
        *locust_core::invariants::lock(&trace.hold) = Some(PreviewHold { entered, release: hold, cancelled });
        press_at(&mut rt, "team-voice-play");
        let timeout = Duration::from_secs(30);
        let cancel = opening.recv_timeout(timeout).unwrap();
        if change == "close" {
            press_at(&mut rt, "team-dialog-close");
        } else {
            rt.update(move |s, tx| {
                if change == "voice" {
                    s.people_panel.entry["voice"] = json!("sol");
                } else {
                    s.data = Some(other_store);
                }
                poll_voice_preview(s, tx);
            });
        }
        assert!(cancel.load(Ordering::Acquire), "{change}");
        release.send(()).unwrap();
        stopped.recv_timeout(timeout).unwrap();
        assert_eq!(trace.started.load(Ordering::SeqCst), 0, "{change}");
    }
}

// index.ts:4918-4927 and 4871-4877: a preview is offered wherever Talk runs, and nowhere else.
#[test]
fn a_voice_can_be_heard_before_it_is_chosen_wherever_talk_runs() {
    for (platform, heard) in [("darwin", true), ("win32", true), ("linux", false)] {
        let (_dir, mut rt, _) = voice_preview_fixture(Some("sol"));
        rt.update(move |s, _| s.voice.runs_on(platform));
        rt.frame(0.0);
        assert!(has(&rt, "team-voice"), "{platform}");
        assert_eq!(has(&rt, "team-voice-play"), heard, "{platform}");
    }
}

struct HelloCodex(std::path::PathBuf);
impl locust_core::runtime::codex_voice::CallHost for HelloCodex {
    fn discover(&self) -> Option<std::process::Command> {
        let mut command = std::process::Command::new("python3");
        command.env_clear().arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/fixtures/voice-app-server.py")).arg(&self.0).arg("");
        Some(command)
    }
}

/// A line whose voice says nothing until `answers`, speaks while it holds, and is quiet again after.
#[derive(Default)]
struct HelloLine {
    answers: std::sync::atomic::AtomicBool,
    asked: std::sync::atomic::AtomicBool,
    hung_up: std::sync::atomic::AtomicUsize,
}
struct HelloAudio(Arc<HelloLine>);
struct HelloCall(Arc<HelloLine>);
impl locust_core::voice_audio::Audio for HelloAudio {
    fn record(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::Recording>, String> {
        panic!("a hello never opens the microphone")
    }
    fn call(&self, _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_audio::AudioPeer>, String> {
        panic!("a hello is not a person's call")
    }
    fn can_call(&self) -> bool {
        true
    }
    fn greeting(&self, hello: &[u8], _: &std::sync::atomic::AtomicBool) -> Result<Box<dyn locust_core::voice_greeting::GreetingPeer>, String> {
        assert!(hello.starts_with(b"RIFF"));
        Ok(Box::new(HelloCall(self.0.clone())))
    }
    fn prepare_play(&self, _: &[u8], _: Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn locust_core::voice_audio::Playback>, String> {
        panic!("nothing is kept yet")
    }
}
impl Drop for HelloCall {
    fn drop(&mut self) {
        self.0.hung_up.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}
impl locust_core::voice_audio::AudioPeer for HelloCall {
    fn offer(&self) -> &str {
        "v=0\r\noffer"
    }
    fn accept(&mut self, sdp: &str) -> Result<(), String> {
        assert_eq!(sdp, "v=0\r\nanswer");
        Ok(())
    }
    fn set_muted(&mut self, _: bool) {}
    fn take_levels(&self) -> [f32; 2] {
        [0.0, if self.0.answers.load(std::sync::atomic::Ordering::SeqCst) { 1.0 } else { 0.0 }]
    }
}
impl locust_core::voice_greeting::GreetingPeer for HelloCall {
    fn say_hello(&mut self) {
        self.0.asked.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    fn hello_said(&self) -> bool {
        true
    }
    fn finish(self: Box<Self>) -> Option<Vec<u8>> {
        let mut greeting = vec![7; 1000];
        greeting[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
        Some(greeting)
    }
}

fn first_hello_fixture() -> (Temp, Runtime<State>, Arc<HelloLine>) {
    let (dir, mut rt, _) = voice_preview_fixture(Some("maple"));
    let kept = dir.0.join("native/voice-previews");
    std::fs::remove_file(kept.join("maple.webm")).unwrap();
    // The computer's own speech was made before, so this test makes no sound file of its own.
    let mut hello = vec![0; 100];
    hello[..4].copy_from_slice(b"RIFF");
    hello[8..12].copy_from_slice(b"WAVE");
    std::fs::write(kept.join("hello.wav"), hello).unwrap();
    std::fs::write(dir.0.join("notifications"), b"").unwrap();
    let line = Arc::<HelloLine>::default();
    let (audio, root) = (HelloAudio(line.clone()), dir.0.clone());
    rt.update(move |s, _| {
        s.home.folder_path = Some(root.to_string_lossy().into_owned());
        s.voice.audio = Some(Arc::new(audio));
        s.voice.calls_through(locust_core::runtime::codex_voice::VoiceCalls::new(Arc::new(HelloCodex(root))));
    });
    rt.frame(0.0);
    (dir, rt, line)
}

// voicePreview.ts:83-199, VoicePlay.tsx:25-38: the first press calls the voice, says "Stop" once it speaks, and keeps
// what it said, so the second is no call at all.
#[test]
fn the_first_hear_it_calls_the_voice_and_keeps_its_greeting() {
    use std::sync::atomic::Ordering;
    let (dir, mut rt, line) = first_hello_fixture();
    press_at(&mut rt, "team-voice-play");
    wait_for_preview_state(&mut rt, "the voice is never greeted", |_| line.asked.load(Ordering::SeqCst));
    assert!(texts(&rt).iter().any(|t| t == "Getting Maple…"));
    line.answers.store(true, Ordering::SeqCst);
    wait_for_preview_state(&mut rt, "the button never says it is playing", |rt| texts(rt).iter().any(|t| t == "Stop"));
    line.answers.store(false, Ordering::SeqCst);
    wait_for_preview_state(&mut rt, "the greeting never ends", |rt| preview_button(rt).label.as_deref() == Some("Hear Maple"));
    assert!(!has(&rt, "team-voice-preview-note"));
    assert_eq!(line.hung_up.load(Ordering::SeqCst), 1);
    let store = Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    assert_eq!(locust_core::voice_preview::saved(&store, "maple").unwrap()[4..], [7; 996]);
    // What was asked of Codex: this voice, and a call with nothing of the person's in it.
    let wire = std::fs::read_to_string(dir.0.join("wire")).unwrap();
    let start = wire.lines().map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|sent| sent["method"] == "thread/realtime/start").expect("a call");
    assert_eq!(start["params"]["voice"], "maple");
    assert_eq!(start["params"]["includeStartupContext"], false);
}

#[test]
fn stopping_a_first_hello_hangs_up_and_keeps_nothing() {
    use std::sync::atomic::Ordering;
    let (dir, mut rt, line) = first_hello_fixture();
    press_at(&mut rt, "team-voice-play");
    wait_for_preview_state(&mut rt, "the voice is never greeted", |_| line.asked.load(Ordering::SeqCst));
    press_at(&mut rt, "team-voice-play");
    assert_eq!(preview_button(&rt).label.as_deref(), Some("Hear Maple"));
    wait_for_preview_state(&mut rt, "the call is never hung up", |_| line.hung_up.load(Ordering::SeqCst) == 1);
    assert!(!has(&rt, "team-voice-preview-note"));
    assert!(!dir.0.join("native/voice-previews/maple.webm").exists());
}

#[test]
fn job231_d_teammate_title_uses_the_dialog_tracking() {
    let rt=draw(state(None));
    let title=info(&rt,"team-dialog-title");
    assert_eq!(title.text_style.unwrap().tracking,-0.15);
    let subtitle=info(&rt,"team-dialog-sub");
    let close=info(&rt,"team-dialog-close");
    assert!(subtitle.target[0]+subtitle.target[2]<=close.target[0]);
    let audit=rt.layout_audit();
    let probe=audit.iter().find(|p|p.path==subtitle.path).unwrap();
    assert!(probe.cuts_text && !probe.wraps_text,"subtitle is a cut single line");
}


// NewTeammateDialog.tsx:581 and routeName.ts:216–226: the account's
// sentinel is not a person-facing model name, even before the catalogue arrives.
#[test]
fn job232_new_teammate_names_the_runtime_not_the_account_default_sentinel() {
    let mut entry=wren();
    entry["route"]=json!({"runtime":"codex","model":"account-default","mode":"ask"});
    let mut s=state(Some(entry));
    s.models.insert(LEDGER_TARGET.into(),vec![]);
    let rt=Box::new(draw(s));
    assert_eq!(info(&rt,"team-model-name").text.as_deref(),Some("Codex"));
    assert!(!texts(&rt).iter().any(|t|t.contains("account-default")));
}

fn saved_wren(store: &Store) -> Value {
    people::team(store).unwrap()["teammates"][0].clone()
}

// A saved form has an actual profile and page before it opens. Keep State
// construction separate from the mounted runtime and wait for the write receipt.
#[inline(never)]
fn saving_form_state(store: &Store, mate: Value) -> State {
    let id = mate["teammateId"].as_str().unwrap().to_owned();
    let mut s = state(Some(mate));
    s.data = Some(store.clone());
    edit(&mut s, Some(&id));
    s
}
#[inline(never)]
fn saving_form_window(store: &Store, mate: Value) -> Box<Runtime<State>> {
    Box::new(Runtime::new(saving_form_state(store, mate), |s, _| {
        rune::col().items_start().child(edit_form(s, &Palette::new(true)))
    }, (1100.0, 4000.0), Env::new(true, 1.0)))
}

// The form is a picture of the record from when it was opened. Electron's update carries the route for the same reason.
#[test]
fn saving_the_form_keeps_what_was_changed_elsewhere_while_it_was_open() {
    let (_root, store) = store_with(&wren());
    let mut rt = saving_form_window(&store, wren());
    let route = json!({"runtime":"claude","model":"sonnet","mode":"ask"});
    let mut elsewhere = people::team(&store).unwrap();
    elsewhere["teammates"][0]["route"] = route.clone();
    elsewhere["teammates"][0]["instructions"] = json!("Answer briefly.");
    store.save_json("teammates.json", &elsewhere).unwrap();
    rt.update(|s,_| { s.people_panel.fields[0] = field("Wren the Second"); save(s); });
    wait_form_write_test(&mut rt);
    assert_eq!(rt.state.people_panel.error, "");
    let saved = saved_wren(&store);
    assert_eq!(saved["name"], "Wren the Second");
    assert_eq!(saved["route"], route, "the model picked elsewhere stays");
    assert_eq!(saved["instructions"], "Answer briefly.");

    // What the form did change is written, a model picked in it included.
    rt.update(|s,_| {
        edit(s, Some("tm_wren"));
        pick_model(s, TurnPick { model: "opus".into(), effort: None, runtime: Some("claude".into()), account: None });
        s.people_panel.fields[2] = field("");
        save(s);
    });
    wait_form_write_test(&mut rt);
    assert_eq!(rt.state.people_panel.error, "");
    let saved = saved_wren(&store);
    assert_eq!(saved["route"]["model"], "opus");
    assert_eq!(saved["instructions"].as_str().unwrap_or(""), "", "emptied in the form");
}

// NewTeammateDialog.tsx:398: Talk's own voice drops the teammate's.
#[test]
fn going_back_to_talks_own_voice_is_saved() {
    let mut mate = wren();
    mate["voice"] = json!("maple");
    let (_root, store) = store_with(&mate);
    let mut rt = saving_form_window(&store, mate);
    rt.update(|s,_| { choose_voice(s, 0); save(s); });
    wait_form_write_test(&mut rt);
    assert_eq!(rt.state.people_panel.error, "");
    assert!(saved_wren(&store).get("voice").is_none());
}

// NewTeammateDialog.tsx:1008: the keys field is there for a teammate that exists, and gone with the form.
#[test]
fn opening_a_teammate_to_edit_draws_its_keys() {
    let mut rt = draw(state(Some(wren())));
    assert!(has(&rt, "team-keys"));
    rt.update(|s, _| close_form(s));
    assert_eq!(rt.state.people_panel.editing, None);
    assert!(!has(&draw(state(None)), "team-keys"), "a new teammate has no id to keep keys under yet");
}

/// The real Team card presses must leave a still-unpolled roster receipt,
/// not mount a form from the cached roster on the press's own frame.
#[test]
fn job258_team_new_and_edit_wait_for_their_own_roster_visit() {
    let (_root, store) = store_with(&wren());
    let mut s = state(Some(wren()));
    s.data = Some(store);
    close_form(&mut s);
    s.reduced_motion.set(true);
    let mut rt = Box::new(draw_screen(s, (1440.0, 1200.0)));
    let click = |rt: &mut Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    };
    click(&mut rt, "team-new");
    assert!(!rt.state.people_panel.form_open, "no form until the worker receipt is taken");
    // A second real press resolves only its own teammate, not the New request.
    click(&mut rt, "team-edit-tm_wren");
    assert!(!rt.state.people_panel.form_open);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !rt.state.people_panel.form_open {
        rt.update_if(|s,_| poll(s));
        assert!(std::time::Instant::now() < deadline, "the Edit press did not land");
        std::thread::yield_now();
    }
    assert_eq!(rt.state.people_panel.editing.as_deref(), Some("tm_wren"));
    assert_eq!(rt.state.people_panel.fields[0].text, "Wren");
    rt.frame(0.0);
    assert!(rt.find("team-form").is_some());
    rt.update(|s,_| close_form(s));
    rt.frame(0.0);
    click(&mut rt, "team-new");
    assert!(!rt.state.people_panel.form_open);
    rt.update(|s,_| crate::pages::show(s, crate::pages::Page::Home));
    rt.update(|s,_| crate::pages::show(s, crate::pages::Page::Team));
    // Do not mount a request from the old visit after returning to Team.
    rt.update_if(|s,_| poll(s));
    assert!(!rt.state.people_panel.form_open);
}

#[test]
fn a_form_opens_without_the_last_ones_refusal() {
    let (_root, store) = store_with(&wren());
    let mut s = state(Some(wren()));
    s.data = Some(store);
    s.people_panel.error = "Another teammate is already called Wren. Pick another name.".into();
    open_edit(&mut s, "tm_wren");
    wait_for_form_test(&mut s);
    assert_eq!(s.people_panel.error, "");
}

#[test]
fn a_refused_interview_leaves_the_message_box_as_it_was() {
    let mut s = state(None);
    crate::composer_wiring::restore_failed_draft(&mut s, locust_core::interview::interview_prompt("Wren", "Code & Migrations"));
    assert_eq!(s.draft.text, "", "the interview's opening is not the person's words");
    crate::composer_wiring::restore_failed_draft(&mut s, "Read the folder".into());
    assert_eq!(s.draft.text, "Read the folder");
}

/// The section stayed hidden, and connectors stayed off, until Settings had been opened once.
#[test]
fn opening_a_teammate_asks_for_the_connectors_it_may_use() {
    use locust_core::connector_reader::{Read, Reader};
    let (_root, mut s) = with_skill("claude", "sonnet");
    s.connectors.connectors = None;
    let (woke, wake) = std::sync::mpsc::channel();
    s.connectors_job.set_waker(std::sync::Arc::new(move || { let _ = woke.send(()); }));
    crate::connectors_section::use_reader(std::sync::Arc::new(Reader::new(
        Box::new(|_| Some(Read::Text("mail: https://example.test/mcp - \u{2714} Connected".into()))), Box::new(|| 0))));
    open_edit(&mut s, "tm_wren");
    wait_for_form_test(&mut s);
    wake.recv_timeout(std::time::Duration::from_secs(20)).expect("the form asked for the connectors");
    crate::connectors_section::poll(&mut s);
    assert!(has(&draw(s), "team-connector-mail"));
}

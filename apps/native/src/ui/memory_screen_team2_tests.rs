//! Round 31, Track A, piece 1: the Memory screen as Electron's `MemoryScreen.tsx` draws it (main 3dd0bca), where today's
//! Rust still differed -- the header band that scrolled away with the sections, the lede's measure, three rows whose
//! button sat at the wrong end, the boxes' `maxLength` -- and the five cases of the Electron tests that render
//! MemoryScreen with no Rust test named for them.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREEN_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/MemoryScreen.tsx");

fn look() -> crate::look::controls::Look {
    crate::look::controls::Look::new(true)
}

fn here() -> String {
    people::workspace_id(std::path::Path::new("/tmp/shop"))
}

fn kept(id: &str, words: &str) -> Value {
    json!({"memoryId": id, "text": words, "scope": "workspace", "workspaceId": here(), "workspaceName": "shop",
        "by": {"name": "you"}, "createdAt": "2026-09-01T10:00:00.000Z", "status": "kept", "enabled": true})
}

/// a-tidy-pass-is-answered-in-one-press.test.tsx:29-31: two kept that a merge joins, one a retirement forgets.
fn tidy_pass() -> Vec<Value> {
    let a = kept("mem_a", "Deploys go out on Thursdays.");
    let b = kept("mem_b", "We deploy every Thursday.");
    let c = kept("mem_c", "The API is on port 3000.");
    let mut merge = a.clone();
    merge["memoryId"] = json!("mem_m");
    merge["text"] = json!("Deploys go out every Thursday.");
    merge["status"] = json!("proposed");
    merge["merges"] = json!(["mem_a", "mem_b"]);
    merge["by"] = json!({"name": "Wren"});
    merge["missionId"] = json!("mission_tidy");
    let mut retire = c.clone();
    retire["memoryId"] = json!("mem_r");
    retire["status"] = json!("proposed");
    retire["forgets"] = json!("mem_c");
    retire["reason"] = json!("the API moved to 3001");
    retire["by"] = json!({"name": "Wren"});
    retire["missionId"] = json!("mission_tidy");
    vec![a, b, c, merge, retire]
}

fn state(memories: Vec<Value>) -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.tab = 1;
    s.people_panel.memory_tab = true;
    s.people_panel.memory_mode = "auto".to_owned();
    s.people_panel.memories = json!({"memories": memories, "forgotten": []});
    s.home.folder_path = Some("/tmp/shop".into());
    s
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// The screen as the window shows it: `view`, in a window `height` high.
fn window(s: State, height: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| col().w_full().h_full().child(view(s, &Palette::new(true))), (1000.0, height), Env::new(true, 1.0));
    settle(&mut rt);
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

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

fn right(e: &ElementInfo) -> f32 {
    e.rect[0] + e.rect[2]
}

/// The declarations of the last rule that names `selector` alone.
fn rule(selector: &str) -> &'static str {
    let at = SHELL.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + SHELL[at..].find('{').unwrap() + 1;
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

/// A Memory screen over a real data folder, so a press's save is read back from disk.
static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn on_disk(memories: Vec<Value>) -> (State, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("locust-memory-team2-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = state(memories);
    s.data = Some(store);
    (s, root)
}

// ---- a-tidy-pass-is-answered-in-one-press.test.tsx ----

#[test]
// case: is offered once two or more are waiting, beside why it is safe
fn is_offered_once_two_or_more_are_waiting_beside_why_it_is_safe() {
    let two = window(state(tidy_pass()), 3000.0);
    let said = texts(&two);
    assert!(said.iter().any(|t| t == "Keep all 2"), "{said:?}");
    assert!(said.iter().any(|t| t == "Anything you keep can be put back."), "{said:?}");
    // Beside it: the words and the button on one row of the Waiting box.
    let words = two.elements().into_iter().find(|e| e.text.as_deref() == Some("Anything you keep can be put back.")).unwrap();
    let button = info(&two, "memory-keep-all");
    assert!(button.rect[1] < words.rect[1] + words.rect[3] && words.rect[1] < button.rect[1] + button.rect[3], "on one row");
    let one = window(state(tidy_pass()[..4].to_vec()), 3000.0);
    assert!(!texts(&one).iter().any(|t| t.contains("Keep all")), "one waiting is answered on its own");
}

#[test]
// case: keeps each in turn, in order, and says every refusal once
fn keeps_each_in_turn_in_order_and_says_every_refusal_once() {
    let stale = "What this suggestion would change has changed since it was made, so it was dropped. Everything is as it was.";
    let ids: Vec<String> = ["mem_m", "mem_r", "mem_x", "mem_y"].into_iter().map(str::to_owned).collect();
    let mut asked = Vec::new();
    let said = crate::memory_card::keep_every(&ids, |id| {
        asked.push(id.to_owned());
        (id == "mem_x" || id == "mem_y").then(|| stale.to_owned())
    });
    assert_eq!(asked, ids);
    assert_eq!(said.as_deref(), Some(stale), "two refusals, said once");
    assert_eq!(crate::memory_card::keep_every(&["mem_m".to_owned()], |_| None), None);

    // And the screen's press keeps both waiting suggestions, the merge first (MemoryScreen.tsx:142-144).
    let (s, root) = on_disk(vec![]);
    let store = s.data.as_ref().unwrap();
    people::add_memory_in(store, "Deploys go out every Thursday.", None, "workspace", &here(), "shop", json!({"name": "Wren"}), "proposed", None).unwrap();
    people::add_memory_in(store, "The API is on port 3001.", None, "workspace", &here(), "shop", json!({"name": "Wren"}), "proposed", None).unwrap();
    let mut s = s;
    s.people_panel.memories = people::memories(s.data.as_ref().unwrap()).unwrap();
    let mut rt = window(s, 3000.0);
    press(&mut rt, "memory-keep-all");
    let after = people::memories(rt.state.data.as_ref().unwrap()).unwrap();
    let statuses: Vec<&str> = after["memories"].as_array().unwrap().iter().map(|m| m["status"].as_str().unwrap_or("")).collect();
    assert_eq!(statuses, vec!["kept", "kept"], "{after}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
// case: waits for each before the next: a later one is judged against what the earlier one did
fn waits_for_each_before_the_next_a_later_one_is_judged_against_what_the_earlier_one_did() {
    // Rust's keep is a call that returns when the store has written it; the next starts after. What the first did is on
    // disk when the second is judged: here the second refuses unless the first has already been kept.
    let mut order = Vec::new();
    let mut first_done = false;
    let ids = vec!["first".to_owned(), "second".to_owned()];
    let said = crate::memory_card::keep_every(&ids, |id| {
        order.push(format!("start {id}"));
        let refused = (id == "second" && !first_done).then(|| "judged before the first was kept".to_owned());
        if id == "first" {
            first_done = true;
        }
        order.push(format!("end {id}"));
        refused
    });
    assert_eq!(order, vec!["start first", "end first", "start second", "end second"]);
    assert_eq!(said, None, "the second saw what the first did");
}

#[test]
// case: has the suggestion mark, not a switch; a kept memory keeps its switch
fn has_the_suggestion_mark_not_a_switch_a_kept_memory_keeps_its_switch() {
    let rt = window(state(tidy_pass()), 3000.0);
    let switches = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "switch").count();
    assert_eq!(switches, 3, "the three kept memories");
    assert!(has(&rt, "memory-suggested-mem_m") && has(&rt, "memory-suggested-mem_r"), "each suggestion wears the mark");
    assert!(!has(&rt, "memory-switch-mem_m") && !has(&rt, "memory-switch-mem_r"));
    assert!(has(&rt, "memory-switch-mem_a"));
}

// ---- a-memory-shows-what-it-said-before.test.tsx ----

#[test]
// case: shows what it said before, with Put it back, and when it changed
fn shows_what_it_said_before_with_put_it_back_and_when_it_changed() {
    let mut m = kept("mem_1", "Orb suite: 31/31 passing.");
    m["by"] = json!({"name": "Yurt"});
    m["previousText"] = json!("Orb suite: 29/31, two flaky.");
    m["updatedAt"] = json!("2026-09-24T05:00:00.000Z");
    m["name"] = json!("orb-suite-status");
    let rt = window(state(vec![m]), 3000.0);
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Was: Orb suite: 29/31, two flaky."), "{said:?}");
    assert_eq!(info(&rt, "memory-put-back-mem_1").text.as_deref(), Some("Put it back"));
    let day = crate::memory_card::when_short("2026-09-24T05:00:00.000Z");
    assert!(!day.is_empty());
    assert!(said.iter().any(|t| t.contains(&format!("changed {day}"))), "{said:?}");
}

// ---- MemoryScreen.tsx, drawn in the window ----

#[test]
fn the_header_band_stays_while_the_sections_scroll_under_it() {
    // `.lc-screen__header` is `flex: none` above `.lc-screen__scroll`, the one that scrolls (shell.css:11529-11538,
    // 11666-11671; MemoryScreen.tsx:363-372).
    assert_eq!(decl(".lc-screen__header", "flex"), "none");
    assert_eq!(decl(".lc-screen__scroll", "overflow-y"), "auto");
    let many: Vec<Value> = (0..30).map(|i| kept(&format!("mem_{i}"), &format!("Memory number {i} is about the shop."))).collect();
    let mut rt = window(state(many), 700.0);
    let band = info(&rt, "memory-header");
    let about = info(&rt, "memory-about");
    let r = info(&rt, "people-scroll").rect;
    rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, -600.0);
    settle(&mut rt);
    let band_after = info(&rt, "memory-header");
    assert!(near(band_after.rect[1], band.rect[1]), "the band stays at {} (was {})", band_after.rect[1], band.rect[1]);
    assert!(info(&rt, "memory-about").rect[1] < about.rect[1] - 100.0, "the sections moved under it");
    assert!(near(r[1], band.rect[1] + band.rect[3]), "the scroll starts under the band");
}

#[test]
fn a_sections_lede_keeps_its_62ch_measure() {
    // `.lc-settings__lede` (shell.css:12325-12331): `max-width: 62ch`, measured in the lede's own face and size, which
    // the Memory sections set to 12.5 (26116-26120).
    assert_eq!(decl(".lc-settings__lede", "max-width"), "62ch");
    let l = look();
    let small = rune::TextStyle { size: 12.5, weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(12.5 * 1.45);
    let measure = 62.0 * rune::text::advance("0", small);
    let rt = window(state(vec![kept("mem_1", "Tests run with pnpm test.")]), 3000.0);
    let lede = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Every teammate in a folder reads"))).unwrap();
    assert!(lede.rect[2] <= measure + 0.5, "the lede is {} wide, past 62ch = {measure}", lede.rect[2]);
    let section = info(&rt, "memory-mode");
    assert!(section.rect[2] - 32.0 > measure + 20.0, "the section is wider than the measure, so the measure is what holds it");
}

#[test]
fn the_notice_is_a_note_and_dismiss_follows_its_words() {
    // MemoryScreen.tsx:373-380: `p.lc-settings__note.lc-memory__notice`, the words then a space then Dismiss. In a
    // paragraph the ghost button's `margin-left: auto` pushes nothing.
    let l = look();
    let mut s = state(vec![kept("mem_1", "Tests run with pnpm test.")]);
    s.people_panel.memory_notice = Some("Wren remembered 1 thing.".into());
    let rt = window(s, 3000.0);
    let words = info(&rt, "memory-notice-words");
    let font = l.ty.body;
    assert!(near(font.size, l.t.px("text-description")), "the note's size (shell.css:12873)");
    let dismiss = info(&rt, "memory-notice-dismiss");
    // The words take their own width, not the line's, so Dismiss is a space past their last letter.
    let ends = words.rect[0] + rune::text::advance("Wren remembered 1 thing.", font);
    assert!(near(right(&words), ends), "the words are {} wide, their own width ends at {ends}", words.rect[2]);
    assert!(near(dismiss.rect[0], ends + rune::text::advance(" ", font)), "Dismiss at {} after words ending {ends}", dismiss.rect[0]);
    let first = info(&rt, "memory-about");
    assert!(near(first.rect[1], info(&rt, "memory-notice").rect[1] + info(&rt, "memory-notice").rect[3] + l.t.px("space-3")), "space-3 under it");
}

#[test]
fn forgets_confirm_puts_yes_after_the_words_and_cancel_at_the_end() {
    // MemoryScreen.tsx:555-575, a `.lc-memoryform__row` that is not `--start` (shell.css:3889-3894, 3913-3915).
    let l = look();
    let mut rt = window(state(vec![kept("mem_1", "Tests run with pnpm test.")]), 3000.0);
    press(&mut rt, "memory-forget-all");
    let words = info(&rt, "memory-forget-confirm");
    let yes = info(&rt, "memory-forget-yes");
    let cancel = info(&rt, "memory-forget-cancel");
    let section = info(&rt, "memory-forget");
    // A `span` in a flex row is as wide as its words (or the line, when they wrap), never stretched past them.
    let small = rune::TextStyle { size: 12.5, weight: 400.0, line_height: 0.0, ..l.ty.body }.lh(12.5 * 1.45);
    let own = rune::text::advance(words.text.as_deref().unwrap(), small);
    assert!(words.rect[2] <= own.min(section.rect[2] - 32.0) + 0.5, "the words are {} wide, their own {own}", words.rect[2]);
    // A flex row that wraps: Yes, forget follows the words where it fits, else it starts the next line.
    let start = section.rect[0] + 16.0;
    if right(&words) + l.t.px("space-2") + yes.rect[2] <= right(&section) - 16.0 + 0.5 {
        assert!(near(yes.rect[0], right(&words) + l.t.px("space-2")), "Yes, forget follows the words: {} vs {}", yes.rect[0], right(&words));
    } else {
        assert!(near(yes.rect[0], start) && yes.rect[1] >= words.rect[1] + words.rect[3] - 0.5, "Yes, forget starts the next line");
    }
    assert!((cancel.rect[1] + cancel.rect[3] / 2.0 - yes.rect[1] - yes.rect[3] / 2.0).abs() < 1.0, "Cancel on Yes's line: {:?} {:?} {:?}", words.rect, yes.rect, cancel.rect);
    assert!(near(right(&cancel), right(&section) - 16.0), "Cancel at the row's end: {} vs {}", right(&cancel), right(&section) - 16.0);
    assert!(cancel.rect[0] > right(&yes) + 40.0, "with room between");
}

#[test]
fn remember_follows_where_it_applies() {
    // MemoryScreen.tsx:520-536: the segmented choice, then `.lc-primarybutton`, which has no `margin-left: auto`.
    assert!(!rule(".lc-primarybutton").contains("margin-left"));
    let l = look();
    let mut s = state(vec![]);
    s.people_panel.memory.replace_text("The API is on port 3001.");
    let rt = window(s, 3000.0);
    let choice = info(&rt, "memory-scope");
    let remember = info(&rt, "memory-remember");
    assert!(near(remember.rect[0], right(&choice) + l.t.px("space-2")), "Remember at {} after the choice ending {}", remember.rect[0], right(&choice));
}

fn focus(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn what_to_remember_stops_at_300() {
    // `maxLength={300}` (MemoryScreen.tsx:515): a paste past it keeps 300, counted as `.length` counts.
    assert!(SCREEN_TSX.contains("aria-label=\"What to remember\"") && SCREEN_TSX.contains("maxLength={300}"));
    let mut rt = window(state(vec![]), 3000.0);
    focus(&mut rt, "memory-text");
    rt.paste("a".repeat(320));
    settle(&mut rt);
    assert_eq!(rt.state.people_panel.memory.text.len(), 300);
    assert_eq!(info(&rt, "memory-count").text.as_deref(), Some("300 of 300: a memory is one or two sentences"));
}

#[test]
fn a_memory_edited_in_its_row_stops_at_300() {
    // The row's box, `maxLength={300}` (MemoryScreen.tsx:199).
    let mut rt = window(state(vec![kept("mem_1", "Tests run.")]), 3000.0);
    press(&mut rt, "memory-edit-button-mem_1");
    focus(&mut rt, "memory-edit-mem_1");
    rt.paste("b".repeat(400));
    settle(&mut rt);
    assert_eq!(rt.state.people_panel.memory_edit.text.encode_utf16().count(), 300);
}

#[test]
fn about_you_stops_at_its_limit_and_counts_as_length_does() {
    // `maxLength={MAX_ABOUT_YOU}` (MemoryScreen.tsx:629) and `MAX_ABOUT_YOU - text.length` (608): a crab is two units.
    let mut rt = window(state(vec![]), 3000.0);
    focus(&mut rt, "about-you");
    rt.paste("🦀".repeat(700));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "100 characters left"), "{:?}", texts(&rt));
    rt.paste("c".repeat(200));
    settle(&mut rt);
    assert_eq!(rt.state.people_panel.note.text.encode_utf16().count(), 1500);
}

#[inline(never)]
fn job253_boxed_memory_window(s: State) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(s, |s, _| col().w_full().h_full().child(view(s, &Palette::new(true))), (1000.0, 3000.0), Env::new(true, 1.0)));
    settle(&mut rt);
    rt
}

#[inline(never)]
fn job253_stale_memory_window() -> (Box<Runtime<State>>, std::path::PathBuf, String) {
    let (mut s, root) = on_disk(vec![]);
    let store = s.data.as_ref().unwrap();
    store.save_json("memories.json", &json!({"schemaVersion":1, "memories":[
        kept("mem_c", "The release is on Thursday.")
    ]})).unwrap();
    let (count, refused) = people::propose_tidy_from(
        store, &here(), json!({"name":"Wren"}), Some("mission_tidy"),
        &[locust_core::memory_tidy::TidySuggestion::Retire {
            id: "mem_c".into(), reason: "The release date is superseded.".into()
        }],
    ).unwrap();
    assert_eq!(count, 1);
    assert!(refused.is_empty());
    s.people_panel.memories = people::memories(store).unwrap();
    let proposal = s.people_panel.memories["memories"].as_array().unwrap()
        .iter().find(|m| m["status"] == "proposed").unwrap()["memoryId"].as_str().unwrap().to_owned();
    let rt = job253_boxed_memory_window(s);
    (rt, root, proposal)
}

// App.tsx:4696–4703: a refused memory change may itself have changed
// the list (a stale proposal is dropped); refresh the list without
// losing the words of the refusal or the source memory.
#[test]
fn job253_a_dropped_stale_memory_proposal_leaves_the_screen_after_its_own_refusal() {
    let (mut rt, root, proposal) = job253_stale_memory_window();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(root);
    let store = rt.state.data.as_ref().unwrap().clone();
    let button = format!("memory-keep-{proposal}");
    assert!(has(&rt, &button), "the actual Forget it action is on a stale proposal card");
    // A second profile owner edits the source through the checked writer,
    // after this window has displayed the pending suggestion.
    people::change_memory(&store, "mem_c", "edit", Some("The release is on Friday.")).unwrap();
    press(&mut rt, &button);
    let after = people::memories(&store).unwrap();
    assert_eq!(after["memories"].as_array().unwrap().len(), 1);
    assert_eq!(after["memories"][0]["text"], "The release is on Friday.");
    rt.update(|s, _| wait_for_profile_test(s));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t.contains("so it was dropped")), "the refusal is still said");
    assert!(!has(&rt, &button), "the dropped suggestion must not still offer Forget it");
    assert!(texts(&rt).iter().any(|t| t == "The release is on Friday."), "the newest kept memory is displayed");
}

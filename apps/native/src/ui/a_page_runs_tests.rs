//! A page a teammate made runs (Electron `renderer/src/a-page-opens-running.test.tsx`, 0.425, and
//! `a-page-a-teammate-made-runs-in-its-turn.test.tsx`, 0.580), drawn headless.
//!
//! The FileViewer now owns its isolated local HTML surface (FileViewer.tsx:319–335), and so does a page in a turn's
//! card on a Mac (page_card_ui_tests.rs). Where there is no web view for the card, which is what these draw unless they
//! say otherwise, its page still runs in Native's Browser beside the thread; its "Show the change" is source.
use super::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(crate) struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn temp(name: &str) -> (Temp, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-page-runs-{name}-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&root).unwrap();
    let real = root.canonicalize().unwrap();
    (Temp(root), real)
}

pub(crate) const PAGE: &str = "--- /dev/null\n+++ b/index.html\n@@ -0,0 +1,2 @@\n+<!doctype html>\n+<h1>Cozy Corner Coffee</h1>\n";
const CHANGED_PAGE: &str = "--- a/index.html\n+++ b/index.html\n@@ -1,2 +1,2 @@\n <!doctype html>\n-<h1>Old</h1>\n+<h1>New</h1>\n";
pub(crate) const SCRIPT: &str = "--- /dev/null\n+++ b/build.ts\n@@ -0,0 +1,1 @@\n+export const x = 1\n";

/// A finished turn that wrote each `(path, patch)`, through Electron's events.
pub(crate) fn turn(writes: &[(&str, &str)]) -> Vec<ledger::Item> {
    let mut rows: Vec<(&str, Value)> = vec![("run.started", json!({}))];
    for (i, (path, patch)) in writes.iter().enumerate() {
        let id = format!("w{i}");
        let patch = json!({"text": patch, "truncated": false, "added": 1, "removed": 0});
        rows.push(("tool.started", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "started"})));
        rows.push(("tool.completed", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "completed", "patch": patch})));
    }
    rows.push(("message.delta", json!({"itemId": "m", "operation": "append", "text": "Done.", "final": true})));
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-11-19T05:00:00.000Z", "payload": payload}}))
            .collect(),
    );
    t.items
}

pub(crate) fn state(folder: &Path) -> State {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("opencode".into()), folder: Some(folder.to_string_lossy().into_owned()), runs_in: "ask".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    s
}

/// The thread of a conversation in `folder` with `items`, drawn as the window draws an open conversation.
fn thread(folder: &Path, items: Vec<ledger::Item>) -> rune::Runtime<State> {
    let mut s = state(folder);
    s.ledger = Some(pane(&s, "mission_page", items));
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s), (800.0, 2400.0), rune::Env::new(true, 1.0));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}

/// Conversation `id` of the state's teammate, holding `items`.
pub(crate) fn pane(s: &State, id: &str, items: Vec<ledger::Item>) -> LedgerPane {
    LedgerPane {
        cold_tip: None,
        header: s.teammates[0].clone(),
        conversation: Conversation { conversation_id: Some(id.into()), turns: Vec::new() },
        items,
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: id.into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

pub(crate) fn texts<T>(rt: &rune::Runtime<T>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect::<Vec<_>>().join("\n")
}

pub(crate) fn keys<T>(rt: &rune::Runtime<T>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

/// A row's change, drawn open: the diff heads itself with the file's state in lower case (review_changes::file_diff).
/// Its code lines are drawn token by token, so a line's words are never one text; the state is what can be read.
pub(crate) fn a_diff_is_open(said: &str) -> bool {
    said.lines().any(|l| l == "added" || l == "modified")
}

/// The turn's files card (its rows are keyed under the turn's foot) runs a page.
fn running(keys: &[String]) -> bool {
    keys.iter().any(|k| k.contains("/foot/") && k.ends_with("/page"))
}

// a-page-a-teammate-made-runs-in-its-turn.test.tsx

/// Without a web view for the card: page_card_ui_tests.rs has Electron's case, where the page runs in it.
#[test]
fn opens_a_new_web_page_so_it_runs() {
    let (_t, work) = temp("new");
    let rt = thread(&work, turn(&[("index.html", PAGE)]));
    let said = texts(&rt);
    assert!(running(&keys(&rt)), "{said}");
    assert!(said.contains("index.html, running"), "{said}");
    assert!(said.contains(crate::reply_page_ui::RUNS_APART), "{said}");
    assert!(!a_diff_is_open(&said), "the page, not its change: {said}");
    // Its source a press away, which is also the control for `a_diff_is_open`.
    let mut rt = rt;
    let switch = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Show the change") || e.text.as_deref() == Some("Show the change")).expect("Show the change");
    let [x, y, w, h] = switch.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    for _ in 0..3 {
        rt.frame(0.05);
    }
    let said = texts(&rt);
    assert!(a_diff_is_open(&said), "{said}");
}

// case: opens the page even when another file came first, and only the page
#[test]
fn opens_the_page_even_when_another_file_came_first_and_only_the_page() {
    let (_t, work) = temp("second");
    let rt = thread(&work, turn(&[("build.ts", SCRIPT), ("index.html", PAGE)]));
    let said = texts(&rt);
    assert!(running(&keys(&rt)), "{said}");
    assert!(said.contains("build.ts"), "its row is there, folded: {said}");
    assert!(!said.contains("export const x") && !a_diff_is_open(&said), "{said}");
}

// CompareView.tsx:431–448 and pinnedPages.ts:6–11 now mount the actual page.
// Keep the old Preview witness for the platform without the inline stage.
#[test]
fn comparison_without_inline_stage_keeps_preview() {
    use locust_core::compare::ChangesIn;
    let (_t, root) = temp("cmp-cell");
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let folder = root.join("project");
    std::fs::create_dir_all(&folder).unwrap();
    let copy_a = locust_core::compare_copies::compare_root(&store).join("cmp_cell1-a");
    std::fs::create_dir_all(&copy_a).unwrap();
    std::fs::write(copy_a.join("index.html"), "<!doctype html>\n<h1>Cozy Corner Coffee</h1>").unwrap();

    let mut s = state(&folder);
    s.data = Some(store);
    s.compare.compares = vec![compare_record("cmp_cell1", Some(ChangesIn::Copy), None)];
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some("cmp_cell1".into());
    s.compare.loaded = true;
    let mut items = turn(&[("index.html", PAGE)]);
    for item in &mut items {
        if let ledger::Item::Tool { detail, .. } = item {
            detail.arguments = json!({"file_path": "index.html"}).to_string();
        }
    }
    s.compare.snapshots.insert(
        "m_a".into(),
        ledger::Snapshot { tip: "m_a".into(), items, ..Default::default() },
    );
    s.compare.snapshots.insert(
        "m_b".into(),
        ledger::Snapshot { tip: "m_b".into(), items: vec![ledger::Item::Assistant { item_id: "mb".into(), text: "Done.".into(), r#final: true }], ..Default::default() },
    );

    s.page_cards.here = false;
    let mut rt = rune::Runtime::new(
        s,
        |s, _| {
            let _memo = s.view_memo.open();
            crate::compare_view::view(s, &Palette::new(true))
        },
        (1200.0, 1200.0),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(|s, _, tx| crate::page_card_ui::poll(s, tx));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    assert!(rt.state.view_memo.drawn_pages().is_empty(), "no page runs in a comparison's cell");
    let all_keys = keys(&rt);
    // The comparison cell exposes its single column preview button and never opens a second turn-files page card.
    assert!(all_keys.iter().any(|k| k == "compare-preview-a-index.html"), "{all_keys:?}");
    assert!(!running(&all_keys), "comparison cell must not draw a second page preview card: {all_keys:?}");
    press(&mut rt, "compare-preview-a-index.html");
    crate::browser_panel::attach_in_tests();
    // Past the first poll's setup: it installs the browser tools for the whole process (browser_rest_tests.rs).
    rt.state.browser.initialized = true;
    crate::browser_panel::poll(&mut rt.state, &mut Tx::default());
    let urls = loaded(&rt.state);
    assert_eq!(urls.len(), 1, "{urls:?} problem: {:?}", rt.state.compare.problem);
    let res = browser_read(&rt.state.browser.host, &urls[0]);
    assert_eq!(res.status, 200);
    assert_eq!(res.body, b"<!doctype html>\n<h1>Cozy Corner Coffee</h1>");
}

/// A local comparison's actual durable record, one admitted folder per
/// column and turn. The page host is real; no WebView or external service.
#[inline(never)]
fn comparison_pages(two_turns: bool, live_last: bool, viewport: (f32, f32)) -> (Temp, locust_core::compare::CompareStore, Box<rune::Runtime<State>>) {
    use locust_core::compare::{ChangesIn, CompareRoute, CompareSlotId, CompareStore, CreateCompareInput};
    let (temp, root) = temp("pinned-comparison");
    let data = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let store = CompareStore::from_store(&data).unwrap();
    let compare = store.create(CreateCompareInput {
        teammate_id: None, prompt: "Build a page".into(),
        routes: ["One", "Two", "Three"].into_iter().map(|name| {
            let mut route = CompareRoute::new("codex", format!("model-{name}"));
            route.label = Some(format!("Column {name}"));
            route
        }).collect(),
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap();
    let mut s = Box::new(state(&project));
    s.home.folder_path = Some(project.to_string_lossy().into_owned());
    s.data = Some(data.clone());
    for slot in [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C] {
        let letter = slot.as_str();
        let root = locust_core::compare_copies::compare_root(&data);
        let copy = locust_core::compare_copies::make_compare_copy(&project, &compare.compare_id, slot, &root, None).unwrap();
        std::fs::write(copy.join("index.html"), format!("<h1>Page {letter}</h1>")).unwrap();
        std::fs::write(copy.join("later.html"), "<h1>Not the first new page</h1>").unwrap();
        let other = PAGE.replace("index.html", "later.html");
        let changed = CHANGED_PAGE.replace("index.html", "old.htm");
        for at in 0..if two_turns { 2 } else { 1 } {
            let mission = format!("madeup_{letter}_{at}");
            store.add_turn(&compare.compare_id, slot, &mission).unwrap();
            let mut writes = vec![("index.html", PAGE), ("later.html", other.as_str())];
            if slot == CompareSlotId::B {
                writes.insert(0, ("build.ts", SCRIPT));
                writes.insert(0, ("old.htm", changed.as_str()));
            }
            let mut items = turn(&writes);
            // Older non-stage Preview would also see tool arguments; the
            // pinned stage still must use the recorded ADDED patch.
            for item in &mut items {
                if let ledger::Item::Tool { detail, .. } = item { detail.arguments = json!({"file_path": "index.html"}).to_string(); }
            }
            s.compare.snapshots.insert(mission.clone(), ledger::Snapshot {
                tip: mission.clone(), items,
                running: live_last && slot == CompareSlotId::C,
                turn_metas: vec![ledger::Metadata { mission_id: mission, prompt: "Build another page".into(),
                    cwd: Some(copy.to_string_lossy().into_owned()), workspace_id: Some(locust_core::people::workspace_id(&project)), ..Default::default() }],
                ..Default::default()
            });
        }
    }
    s.compare.compares = vec![store.get(&compare.compare_id).unwrap().unwrap()];
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(compare.compare_id);
    s.compare.loaded = true;
    s.page_cards.here = true;
    let mut rt = Box::new(rune::Runtime::with_text(*s, |s, cx| {
        let _memo = s.view_memo.open();
        let body = crate::compare_view::view(s, &Palette::new(true));
        crate::page_card_ui::built(s, |key| cx.layout(key));
        body
    }, viewport, rune::Env::new(true, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)));
    rt.poll = Some(|s, _, tx| crate::page_card_ui::poll(s, tx));
    settle_comparison(&mut rt);
    (temp, store, rt)
}

fn settle_comparison(rt: &mut rune::Runtime<State>) {
    for _ in 0..12 { rt.frame(0.05); }
}

fn actual_pages(s: &State) -> Vec<(u64, Vec<u8>, Option<crate::browser::Place>)> {
    let Some(host) = s.page_cards.host() else { return Vec::new() };
    let host = crate::invariants::lock(host);
    host.tabs.iter().filter_map(|tab| {
        let address = tab.commands.iter().find_map(|cmd| match cmd { crate::browser::Command::Load(url) => Some(url), _ => None })?;
        let body = host.read_preview(tab.id, address, address);
        assert_eq!(body.status, 200, "{address}");
        Some((tab.id, body.body, host.places.as_ref().and_then(|places| places.get(&tab.id).copied())))
    }).collect()
}

fn pinned_rects(rt: &rune::Runtime<State>) -> Vec<(String, [f32; 4])> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| {
        let key = e.key?;
        (key.starts_with("compare/page/") && key.ends_with("/page")).then_some((key, e.rect))
    }).collect()
}

// case: stays folded in a comparison's cell, whose page runs above it
// CompareView.tsx:431–448, pinnedPages.ts:6–11, ActivityCard.tsx:424–444.
#[test]
fn stays_folded_in_a_comparisons_cell_whose_page_runs_above_it() {
    let (_temp, _store, mut rt) = comparison_pages(false, false, (1350.0, 1250.0));
    let rects = pinned_rects(&rt);
    assert_eq!(rects.len(), 3, "{rects:?}");
    assert!(rects.windows(2).all(|r| (r[0].1[1] - r[1].1[1]).abs() < 1.0), "pages line up: {rects:?}");
    for (_, rect) in rects { assert_eq!(rect[3], 422.0); }
    assert_eq!(actual_pages(&rt.state).len(), 3);
    for letter in ["a", "b", "c"] {
        assert!(actual_pages(&rt.state).iter().any(|(_, body, _)| body == format!("<h1>Page {letter}</h1>").as_bytes()));
    }
    let said = texts(&rt);
    assert_eq!(said.matches("The page ").count(), 3, "{said}");
    for name in ["One", "Two", "Three"] { assert!(said.contains(&format!("The page Column {name} made, running")), "{said}"); }
    assert!(!keys(&rt).iter().any(|key| key.starts_with("compare-preview-")));
    assert!(crate::invariants::lock(&rt.state.browser.host).tabs.is_empty());
    // Open the actual activity disclosure in column A. Its pinned page
    // stays folded, but the file row can still explicitly show its change.
    let group = keys(&rt).into_iter().find(|key| key.starts_with("fold/compare/") && key.contains("compare-said-a/") && key.contains("/group/"))
        .expect("the column A's steps");
    press(&mut rt, &group);
    settle_comparison(&mut rt);
    assert!(texts(&rt).contains("index.html"));
    let file = rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref().is_some_and(|label| label.starts_with("index.html ADDED"))
        && e.key.as_deref().is_some_and(|key| key.contains("compare-said-a/"))).expect("its file row");
    assert_eq!(file.expanded, Some(false), "the pinned page itself stays folded below (other files may open normally)");
    let key = file.key.unwrap();
    press(&mut rt, &key);
    settle_comparison(&mut rt);
    assert_eq!(rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap().expanded, Some(true));
    assert!(a_diff_is_open(&texts(&rt)), "the person may expressly open its change");
    assert_eq!(actual_pages(&rt.state).len(), 3, "opening the source does not run a second page");
}

#[test]
fn comparison_pages_are_clipped_to_their_own_scroll_and_running_turns_wait() {
    let (_temp, _store, mut rt) = comparison_pages(true, true, (725.0, 750.0));
    assert_eq!(rt.state.view_memo.drawn_pages().len(), 4, "one for each completed cell, none for running C");
    let viewport = crate::compare_view::page_viewport(&rt.state);
    assert!(viewport[2] > 0.0 && viewport[3] > 0.0);
    let scroll = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("compare-scroll")).unwrap().rect;
    assert!((viewport[1] - scroll[1] - 47.0).abs() < 1.0, "the pinned headers occupy the first 47pt of the actual scroller");
    for (_, _, place) in actual_pages(&rt.state) {
        if let Some(cut) = place.and_then(|place| place.cut().map(|(cut, _)| cut)) {
            assert!(cut[0] >= viewport[0] && cut[0] + cut[2] <= viewport[0] + viewport[2] + 0.01);
            assert!(cut[1] >= viewport[1], "never cover sticky heads");
        }
    }
    let first = actual_pages(&rt.state);
    assert!(!first.is_empty());
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 900.0, 550.0));
    settle_comparison(&mut rt);
    let now = actual_pages(&rt.state);
    assert!(first.iter().any(|(id, _, _)| now.iter().find(|(after, _, _)| after == id).is_none_or(|(_, _, place)| place.is_none_or(|p| p.cut().is_none()))),
        "a page scrolled away must not cover the window");
    for (_, _, place) in now {
        if let Some((cut, _)) = place.and_then(|p| p.cut()) {
            assert!(cut[0] >= viewport[0] && cut[1] >= viewport[1]);
        }
    }
    assert!(!texts(&rt).contains("The page Column Three made, running"));
    assert!(!texts(&rt).contains("The page's folder could not be checked."), "a running cell has no page or refusal yet");
}

#[test]
fn comparison_page_follows_the_short_sticky_body_beside_a_long_reply() {
    let (_temp, _store, mut rt) = comparison_pages(false, false, (1350.0, 900.0));
    rt.update(|s, _| {
        let words = (0..45).map(|i| format!("Paragraph {i}: the long answer remains below this page.")).collect::<Vec<_>>().join("\n\n");
        s.compare.snapshots.get_mut("madeup_b_0").unwrap().items.push(ledger::Item::Assistant {
            item_id: "long-answer".into(), text: words.into(), r#final: true,
        });
    });
    settle_comparison(&mut rt);
    let frame = |rt: &rune::Runtime<State>, letter: &str| {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|key| {
            key.starts_with("compare/page/") && key.contains(&format!("/{letter}/")) && key.ends_with("/frame")
        })).expect("the mounted page frame").rect
    };
    let before_b = frame(&rt, "b");
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 0.0, 320.0));
    settle_comparison(&mut rt);
    let a = frame(&rt, "a");
    let b = frame(&rt, "b");
    assert!(before_b[1] - b[1] > 150.0, "the actual long column scrolled: {before_b:?} -> {b:?}");
    assert!(a[1] > b[1] + 80.0, "the shorter real body slid to stay below its sticky head: {a:?}, {b:?}");
    let pages = actual_pages(&rt.state);
    let (_, _, place) = pages.iter().find(|(_, body, _)| body == b"<h1>Page a</h1>").expect("the short column remains mounted");
    let place = place.expect("the short column's existing host place");
    assert!(place.cut().is_some(), "the frame is still visible");
    assert!(place.rect.iter().zip(a).all(|(actual, drawn)| (*actual - drawn).abs() < 1.0),
        "the stage follows the actual frame, including its sticky offset: {:?} vs {a:?}", place.rect);
}

#[test]
fn comparison_stage_reuses_capacity_and_refuses_the_next_page() {
    let (_temp, _store, mut rt) = comparison_pages(false, true, (1350.0, 1250.0));
    assert_eq!(actual_pages(&rt.state).len(), 2);
    {
        let mut host = crate::invariants::lock(rt.state.page_cards.host().unwrap());
        while host.tabs.len() < 32 {
            host.add(crate::browser::Profile(None)).unwrap();
        }
    }
    rt.update(|s, _| s.compare.snapshots.get_mut("madeup_c_0").unwrap().running = false);
    settle_comparison(&mut rt);
    assert_eq!(crate::invariants::lock(rt.state.page_cards.host().unwrap()).tabs.len(), 32);
    assert_eq!(actual_pages(&rt.state).len(), 2, "the next page cannot open a second host");
    assert!(texts(&rt).contains("Close a browser tab before opening another."), "{}", texts(&rt));
}

#[test]
fn comparison_page_cannot_use_an_unrecorded_copy_or_outside_path() {
    let (_temp, _store, mut rt) = comparison_pages(false, false, (1350.0, 1250.0));
    assert_eq!(actual_pages(&rt.state).len(), 3);
    let other = PathBuf::from(rt.state.home.folder_path.as_deref().unwrap());
    std::fs::write(other.join("index.html"), "<h1>Another folder</h1>").unwrap();
    rt.update(|s, _| {
        s.compare.snapshots.get_mut("madeup_c_0").unwrap().turn_metas[0].cwd = Some(other.to_string_lossy().into_owned());
        let outside = "../index.html";
        let patch = PAGE.replace("index.html", outside);
        s.compare.snapshots.get_mut("madeup_b_0").unwrap().items = turn(&[(outside, &patch)]);
    });
    settle_comparison(&mut rt);
    let pages = actual_pages(&rt.state);
    assert_eq!(pages.len(), 1, "the other column's authority cannot be widened");
    assert_eq!(rt.state.view_memo.drawn_pages().len(), 2, "a different admitted cwd cannot register a page at all");
    assert_eq!(pages[0].1, b"<h1>Page a</h1>");
    assert!(texts(&rt).contains("The page's folder could not be checked."), "{}", texts(&rt));
}

/// The stage's host refuses such a path too; a column's own answer must not lean on it.
#[test]
fn a_columns_page_names_no_way_out_of_its_copy() {
    let (_temp, _store, rt) = comparison_pages(false, false, (1350.0, 1250.0));
    let drawn = rt.state.view_memo.drawn_pages();
    let (_, page) = drawn.iter().next().unwrap();
    let owner = page.comparison().unwrap();
    let (path, root) = owner.open_target(&rt.state, "index.html").unwrap();
    assert_eq!(path, root.join("index.html"));
    let copy = root.to_string_lossy();
    for out in ["../index.html".to_owned(), "pages/../../index.html".into(), format!("{copy}/../index.html"), "/index.html".into()] {
        assert!(owner.open_target(&rt.state, &out).is_err(), "{out}");
    }
}

#[test]
fn comparison_stage_checks_the_durable_slot_after_the_draw() {
    use locust_core::compare::CompareSlotId;
    let (_temp, store, mut rt) = comparison_pages(false, true, (1350.0, 1250.0));
    let id = rt.state.compare.active_id.clone().unwrap();
    assert_eq!(actual_pages(&rt.state).len(), 2);
    // The stage is still drawn from the previous read; another owner
    // replaced that slot on disk before it could open the page.
    store.retry(&id, CompareSlotId::C, "madeup_replacement").unwrap();
    rt.update(|s, _| s.compare.snapshots.get_mut("madeup_c_0").unwrap().running = false);
    settle_comparison(&mut rt);
    assert_eq!(actual_pages(&rt.state).len(), 2);
    assert!(texts(&rt).contains("The page's folder could not be checked."), "{}", texts(&rt));
}

#[test]
fn comparison_stage_does_not_treat_an_unreadable_record_as_its_old_view() {
    let (_temp, _store, mut rt) = comparison_pages(false, true, (1350.0, 1250.0));
    assert_eq!(actual_pages(&rt.state).len(), 2);
    std::fs::write(rt.state.data.as_ref().unwrap().root().join("compares.json"), "{unreadable").unwrap();
    rt.update(|s, _| s.compare.snapshots.get_mut("madeup_c_0").unwrap().running = false);
    settle_comparison(&mut rt);
    assert_eq!(actual_pages(&rt.state).len(), 2);
    assert!(texts(&rt).contains(locust_core::compare::UNREADABLE), "{}", texts(&rt));
}

#[test]
fn job254_pressed_keep_drops_stage_pages_and_does_not_remount_during_the_held_worker() {
    use locust_core::compare::CompareSlotId;
    let (_temp,store,mut rt)=comparison_pages(false,false,(1350.0,1250.0));
    let id=rt.state.compare.active_id.clone().unwrap();
    let project=PathBuf::from(rt.state.home.folder_path.as_deref().unwrap());
    let stage=rt.state.page_cards.host().unwrap().clone();
    let old={
        let host=crate::invariants::lock(&stage);
        let old:Vec<_>=host.tabs.iter().map(|tab|(tab.id,host.preview_mount(tab.id).unwrap().to_owned())).collect();
        assert_eq!(old.len(),3);
        old
    };
    let (entered,entering)=std::sync::mpsc::channel();
    let (release,released)=std::sync::mpsc::channel();
    rt.state.compare.file_work_test_gate=Some(Box::new(move||{
        entered.send(()).unwrap();
        let _=released.recv_timeout(std::time::Duration::from_secs(10));
    }));
    rt.poll=Some(|s,_,tx|crate::compare_view::poll_file_work(s)|crate::page_card_ui::poll(s,tx));
    press(&mut rt,"compare-keep-a");
    entering.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    settle_comparison(&mut rt);
    {
        let host=crate::invariants::lock(&stage);
        assert!(host.tabs.is_empty(),"old copy page reopened while Keep owns the copies");
        for (tab,url) in old{assert_eq!(host.read_preview(tab,&url,&url).status,404);}
    }
    assert!(!texts(&rt).contains("The page's folder could not be checked."),"closing for Keep is not a folder refusal");
    assert!(store.get(&id).unwrap().unwrap().kept.is_none(),"worker still held");
    release.send(()).unwrap();
    let until=std::time::Instant::now()+std::time::Duration::from_secs(10);
    loop{
        rt.frame(0.05);
        if rt.state.compare.compares.iter().any(|cmp|cmp.compare_id==id&&cmp.kept.is_some()){break;}
        assert!(std::time::Instant::now()<until,"Keep did not land: {:?}",rt.state.compare.problem);
        std::thread::yield_now();
    }
    settle_comparison(&mut rt);
    assert_eq!(store.get(&id).unwrap().unwrap().kept.unwrap().slot,CompareSlotId::A);
    assert_eq!(std::fs::read(project.join("index.html")).unwrap(),b"<h1>Page a</h1>");
    let now=actual_pages(&rt.state);
    assert_eq!(now.len(),1);
    assert_eq!(now[0].1,b"<h1>Page a</h1>");
}

#[test]
fn comparison_keep_withdraws_the_losing_page_and_only_uses_the_stamped_project() {
    use locust_core::compare::CompareSlotId;
    let (_temp, store, mut rt) = comparison_pages(false, false, (1350.0, 1250.0));
    let id = rt.state.compare.active_id.clone().unwrap();
    let project = PathBuf::from(rt.state.home.folder_path.as_deref().unwrap());
    let old = actual_pages(&rt.state);
    assert_eq!(old.len(), 3);
    std::fs::write(project.join("index.html"), "<h1>Kept Page A</h1>").unwrap();
    let kept = store.keep(&id, CompareSlotId::A, Some(vec!["index.html".into()])).unwrap();
    let copy_root = locust_core::compare_copies::compare_root(rt.state.data.as_ref().unwrap());
    rt.poll = None;
    rt.update(|s, _| s.compare.compares = vec![kept]);
    rt.frame(0.05);
    assert!(actual_pages(&rt.state).is_empty(), "the build closes retired copy owners before another poll");
    // Windows cannot remove a directory while its checked preview handle
    // is held. The build above remains the actual proof that every old
    // card closes; now the fixture can physically remove those copies.
    for letter in ["a", "b", "c"] { std::fs::remove_dir_all(copy_root.join(format!("{id}-{letter}"))).unwrap(); }
    rt.poll = Some(|s, _, tx| crate::page_card_ui::poll(s, tx));
    settle_comparison(&mut rt);
    let pages = actual_pages(&rt.state);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].1, b"<h1>Kept Page A</h1>");
    let words = texts(&rt);
    assert_eq!(words.matches("Its copy was removed when you kept Column One, so the page it made is no longer on this computer. What it said about it is below.").count(), 2, "{words}");
    let other = project.join("different");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("index.html"), "<h1>Another project</h1>").unwrap();
    rt.update(|s, _| {
        s.teammates[0].folder = Some(other.to_string_lossy().into_owned());
        s.home.folder_path = Some(other.to_string_lossy().into_owned());
    });
    settle_comparison(&mut rt);
    assert!(actual_pages(&rt.state).is_empty(), "a new active project is not page authority");
    assert!(rt.state.view_memo.drawn_pages().is_empty(), "a different project cannot even register the kept stage");
}

// case: leaves a changed page and any other new file folded, as before
#[test]
fn leaves_a_changed_page_and_any_other_new_file_folded_as_before() {
    let (_t, work) = temp("folded");
    let rt = thread(&work, turn(&[("index.html", CHANGED_PAGE)]));
    let said = texts(&rt);
    assert!(!running(&keys(&rt)), "{said}");
    assert!(!said.contains("<h1>New</h1>") && !a_diff_is_open(&said), "{said}");
    let rt = thread(&work, turn(&[("build.ts", SCRIPT)]));
    let said = texts(&rt);
    assert!(said.contains("build.ts"), "{said}");
    assert!(!said.contains("export const x") && !a_diff_is_open(&said), "{said}");
}

/// The page's Page, pressed: the page is loaded in the browser panel at its own address, and the panel opens.
fn press<T>(rt: &mut rune::Runtime<T>, ending: &str) {
    let key = keys(rt).into_iter().find(|k| k.ends_with(ending)).unwrap_or_else(|| panic!("no {ending}"));
    let (x, y) = rt.find(&key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn loaded(s: &State) -> Vec<String> {
    let host = crate::invariants::lock(&s.browser.host);
    host.tabs.iter().flat_map(|t| t.commands.iter()).filter_map(|c| if let crate::browser::Command::Load(url) = c { Some(url.clone()) } else { None }).collect()
}

#[test]
fn runs_the_new_page_beside_the_conversation_at_its_own_address_when_its_page_is_pressed() {
    let (_t, work) = temp("press");
    std::fs::write(work.join("index.html"), "<!doctype html>\n<h1>Cozy Corner Coffee</h1>\n").unwrap();
    let mut rt = thread(&work, turn(&[("index.html", PAGE)]));
    assert!(loaded(&rt.state).is_empty(), "nothing runs until the person asks");
    // A tab already there, the panel shut: the page runs in that tab, and the panel opens on it.
    {
        let mut host = crate::invariants::lock(&rt.state.browser.host);
        host.add(crate::browser::Profile(None)).unwrap();
        host.open = false;
    }
    // The files card's Page (its keys are under the turn's foot), not the step card's.
    let page = keys(&rt).into_iter().find(|k| k.contains("/foot/") && k.ends_with("/run")).expect("the files card's Page");
    let (x, y) = rt.find(&page).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    let urls = loaded(&rt.state);
    assert_eq!(urls.len(), 1, "{urls:?} status: {}", rt.state.status);
    assert!(urls[0].starts_with("locust-page://") && urls[0].ends_with("/index.html"), "{urls:?}");
    let host = crate::invariants::lock(&rt.state.browser.host);
    assert!(host.open);
    let res = host.read_preview(host.active.unwrap(), &urls[0], &urls[0]);
    assert_eq!(res.status, 200, "body: {}", String::from_utf8_lossy(&res.body));
    assert_eq!(res.body, b"<!doctype html>\n<h1>Cozy Corner Coffee</h1>\n");
}

// a-page-opens-running.test.tsx: the viewer.

fn viewer(folder: &Path, path: &str, body: &str) -> rune::Runtime<State> {
    let mut s = state(folder);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    reply_actions::install_view(&mut s, reply_actions::FileTarget { path: path.into(), start: 1, end: 1 }, Ok(body.into()), Some(folder));
    let mut rt = rune::Runtime::new(s, |s, _| reply_actions::viewer(s, &Palette::new(true)).unwrap_or_else(col), (800.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// case: runs a page in a sandboxed frame at its own address, with Page and Source
#[test]
fn runs_a_page_in_a_sandboxed_frame_at_its_own_address_with_page_and_source() {
    let (_t, work) = temp("viewer");
    std::fs::create_dir_all(work.join("site")).unwrap();
    std::fs::write(work.join("site/index.html"), "<h1>Corner Shop</h1>").unwrap();
    let rt = viewer(&work, "site/index.html", "<h1>Corner Shop</h1>");
    let said = texts(&rt);
    assert!(said.lines().any(|l| l == "Page"), "{said}");
    assert!(said.lines().any(|l| l == "Source"), "{said}");
    assert!(said.contains("cannot reach Locust, your files or your accounts"), "{said}");
    let urls = viewer_loaded(&rt.state);
    assert_eq!(urls.len(), 1, "{urls:?} status: {}", rt.state.status);
    // Its own address: the page's folder under a 24-hex token, never the file path or the project above it.
    let re = locust_core::invariants::regex(r"^locust-page://[0-9a-f]{24}/index\.html$");
    assert!(re.is_match(&urls[0]), "{urls:?}");
    let res = browser_read(crate::file_view_page::test_host(&rt.state).unwrap(), &urls[0]);
    assert_eq!(res.status, 200, "body: {}", String::from_utf8_lossy(&res.body));
    assert!(res.mime.contains("text/html"), "{}", res.mime);
    assert_eq!(res.body, b"<h1>Corner Shop</h1>");
}

// case: runs nothing without a page address -- the same file shows as its source
#[test]
fn runs_nothing_without_a_page_address_the_same_file_shows_as_its_source() {
    let (_t, work) = temp("source");
    let rt = viewer(&work, "site/index.html", "<h1>Corner Shop</h1>");
    assert!(texts(&rt).contains("<h1>Corner Shop</h1>"), "the page's own words, as text");
    assert!(viewer_loaded(&rt.state).is_empty(), "a file with no granted address runs nothing");
    assert!(rt.find("file-reader/page").is_none() && rt.find("file-reader/point").is_none());
    // Any other file has no Page at all.
    let rt = viewer(&work, "src/cart.ts", "export const x = 1");
    assert!(!keys(&rt).iter().any(|k| k == "file-reader/page"), "{:?}", keys(&rt));
}

// case: previews a new page, and only a new one
#[test]
fn previews_a_new_page_and_only_a_new_one() {
    use locust_core::changes::{File, NewDocument, new_document};
    let file = |status: &str| File { path: "C:/work/site/index.html".into(), status: status.into(), hunks: vec![] };
    assert_eq!(new_document(&file("ADDED")), Some(NewDocument::Page));
    assert_eq!(new_document(&file("MODIFIED")), None);
}

// R92: local page preview and comparison page previews (load-to-read + workspace confinement).

fn compare_record(id: &str, changes_in: Option<locust_core::compare::ChangesIn>, kept: Option<locust_core::compare::CompareSlotId>) -> locust_core::compare::Compare {
    use locust_core::compare::{Compare, CompareKept, CompareRoute, CompareSlot, CompareSlotId};
    Compare {
        compare_id: id.into(),
        teammate_id: None,
        prompt: "Build a page".into(),
        created_at: "2026-11-27T00:00:00Z".into(),
        slots: vec![
            CompareSlot { slot: CompareSlotId::A, route: CompareRoute::new("claude", "sonnet"), mission_ids: vec!["m_a".into()], refused: None, retried: vec![], folder: None },
            CompareSlot { slot: CompareSlotId::B, route: CompareRoute::new("codex", "o3"), mission_ids: vec!["m_b".into()], refused: None, retried: vec![], folder: None },
        ],
        changes: true,
        changes_in,
        blind: false,
        kept: kept.map(|slot| CompareKept { slot, at: "2026-11-27T00:01:00Z".into(), brought: Some(vec!["index.html".into()]) }),
        judge: None,
        base: None,
        rerun_of: None,
        reruns: vec![],
        settled: true,
        point_drafts: vec![],
    }
}

#[test]
fn comparison_copy_page_loads_and_serves_through_host_read_preview() {
    use locust_core::compare::{ChangesIn, CompareSlotId};
    let (_t, root) = temp("cmp-copy");
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let folder = root.join("project");
    std::fs::create_dir_all(&folder).unwrap();
    let copy_a = locust_core::compare_copies::compare_root(&store).join("cmp_page1-a");
    std::fs::create_dir_all(&copy_a).unwrap();
    std::fs::write(copy_a.join("index.html"), "<h1>Copy Column A</h1>").unwrap();

    let mut s = state(&folder);
    s.data = Some(store);
    s.compare.compares = vec![compare_record("cmp_page1", Some(ChangesIn::Copy), None)];
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some("cmp_page1".into());
    s.compare.loaded = true;

    crate::compare_view::preview_column_page(&mut s, CompareSlotId::A, "index.html");
    assert_eq!(s.compare.problem, None);
    // The next browser poll populates data_root & workspace before WKWebView reads the scheme URL.
    crate::browser_panel::attach_in_tests();
    // Past the first poll's setup: it installs the browser tools for the whole process (browser_rest_tests.rs).
    s.browser.initialized = true;
    crate::browser_panel::poll(&mut s, &mut Tx::default());
    let urls = loaded(&s);
    assert_eq!(urls.len(), 1, "{urls:?}");
    let res = browser_read(&s.browser.host, &urls[0]);
    assert_eq!(res.status, 200, "body: {}", String::from_utf8_lossy(&res.body));
    assert_eq!(res.body, b"<h1>Copy Column A</h1>");
}

#[test]
fn comparison_worktree_from_home_folder_and_kept_column_serve_while_discarded_column_is_refused() {
    use locust_core::compare::CompareSlotId;
    let (_t, root) = temp("cmp-home");
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let folder = root.join("project");
    let wt_a = folder.join(".locust/compare/cmp_page2-a");
    std::fs::create_dir_all(&wt_a).unwrap();
    std::fs::write(wt_a.join("index.html"), "<h1>Home Worktree A</h1>").unwrap();

    // No teammate selected — comparison launched from Home with only s.home.folder_path set.
    let mut s = State::default();
    s.data = Some(store.clone());
    s.home.folder_path = Some(folder.to_string_lossy().into_owned());
    s.compare.compares = vec![compare_record("cmp_page2", None, None)];
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some("cmp_page2".into());
    s.compare.loaded = true;

    crate::compare_view::preview_column_page(&mut s, CompareSlotId::A, "index.html");
    assert_eq!(s.compare.problem, None);
    crate::browser_panel::attach_in_tests();
    // Past the first poll's setup: it installs the browser tools for the whole process (browser_rest_tests.rs).
    s.browser.initialized = true;
    crate::browser_panel::poll(&mut s, &mut Tx::default());
    let urls = loaded(&s);
    assert_eq!(urls.len(), 1, "{urls:?}");
    let res = browser_read(&s.browser.host, &urls[0]);
    assert_eq!(res.status, 200, "body: {}", String::from_utf8_lossy(&res.body));
    assert_eq!(res.body, b"<h1>Home Worktree A</h1>");

    // After Keep removes the copies, the kept column (A) serves from the folder and non-kept (B) is refused.
    std::fs::remove_dir_all(&wt_a).unwrap();
    std::fs::write(folder.join("index.html"), "<h1>Kept In Folder</h1>").unwrap();
    s.compare.compares = vec![compare_record("cmp_page2", None, Some(CompareSlotId::A))];
    crate::invariants::lock(&s.browser.host).tabs[0].commands.clear();

    crate::compare_view::preview_column_page(&mut s, CompareSlotId::A, "index.html");
    assert_eq!(s.compare.problem, None);
    let kept_urls = loaded(&s);
    assert_eq!(kept_urls.len(), 1);
    let kept_res = browser_read(&s.browser.host, &kept_urls[0]);
    assert_eq!(kept_res.status, 200);
    assert_eq!(kept_res.body, b"<h1>Kept In Folder</h1>");

    crate::invariants::lock(&s.browser.host).tabs[0].commands.clear();
    crate::compare_view::preview_column_page(&mut s, CompareSlotId::B, "index.html");
    assert_eq!(
        s.compare.problem.as_deref(),
        Some("Its copy was removed when you kept another model, so this page is no longer on this computer.")
    );
    assert!(loaded(&s).is_empty());
}

#[test]
fn file_viewer_page_uses_workspace_json_fallback_refuses_outside_and_stays_confined_when_workspace_changes() {
    let (_t, root) = temp("viewer-confinement");
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    // The real window creates its native root before opening (main.rs:
    // diagnostic_log::begin, which calls diagnostic_log::note_at). Store::new
    // alone only resolves its path; the page grant must not guess a missing root.
    std::fs::create_dir_all(store.root()).unwrap();
    let folder_a = root.join("folder-a");
    let folder_b = root.join("folder-b");
    let outside = root.join("outside");
    std::fs::create_dir_all(folder_a.join("site")).unwrap();
    std::fs::create_dir_all(&folder_b).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(folder_a.join("site/index.html"), "<h1>Workspace A</h1>").unwrap();
    std::fs::write(outside.join("secret.html"), "<h1>Secret</h1>").unwrap();
    // Teammate has no folder on its record; workspace.json supplies folder_a.
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(
        store.electron().join("workspace.json"),
        serde_json::json!({"schemaVersion": 1, "path": folder_a.to_string_lossy()}).to_string(),
    )
    .unwrap();

    // The runner checks its installed native profile before the Electron fallback.
    // As at startup, use this fixture's own profile rather than the process's
    // unrelated remembered workspace. Do not seed a teammate or Home folder.
    let _hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.data = Some(store);
    s.teammates.push(crate::Teammate {
        id: "tm".into(),
        name: "Codec".into(),
        role: "Custom".into(),
        model: None,
        runtime: Some("opencode".into()),
        folder: None,
        runs_in: "ask".into(),
        account: None,
        busy: false,
    });
    s.conversations.insert("tm".into(), Default::default());
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    assert_eq!(crate::thread_view::conversation_folder(&s), Some(folder_a.canonicalize().unwrap()),
        "the installed profile must read its Electron workspace.json fallback");
    reply_actions::open_file(&mut s, reply_actions::FileTarget { path: "site/index.html".into(), start: 1, end: 1 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s, _| reply_actions::viewer(s, &Palette::new(true)).unwrap_or_else(col),
        (800.0, 1200.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let urls = viewer_loaded(&rt.state);
    assert_eq!(urls.len(), 1, "status: {}; viewer refusal: {:?}", rt.state.status, rt.state.handed_file_refusal);
    let url = urls[0].clone();
    let tab = crate::invariants::lock(crate::file_view_page::test_host(&rt.state).unwrap()).active.unwrap();
    let res = crate::invariants::lock(crate::file_view_page::test_host(&rt.state).unwrap()).read_preview(tab, &url, &url);
    assert_eq!(res.status, 200);
    assert_eq!(res.body, b"<h1>Workspace A</h1>");

    // Switching workspace revokes the token; this file's private host is not part of the browser poll.
    rt.state.teammates[0].folder = Some(folder_b.to_string_lossy().into_owned());
    crate::file_view_page::poll(&mut rt.state, &mut Tx::default());
    let revoked = crate::invariants::lock(crate::file_view_page::test_host(&rt.state).unwrap()).read_preview(tab, &url, &url);
    assert_eq!(revoked.status, 404, "the old local authority no longer exists");

    // App.tsx:2339–2341: a refused page address exposes no Page, Point or Reload.
    let rt_outside = viewer(&folder_b, "../outside/secret.html", "<h1>Secret</h1>");
    assert!(viewer_loaded(&rt_outside.state).is_empty(), "outside page must never load");
    assert!(rt_outside.find("file-reader/page").is_none());
    assert!(rt_outside.find("file-reader/point").is_none());
    assert!(rt_outside.find("file-reader/reload").is_none());
}


fn viewer_loaded(s: &State) -> Vec<String> {
    let Some(host) = crate::file_view_page::test_host(s) else { return vec![] };
    crate::invariants::lock(host).tabs.iter().flat_map(|tab| &tab.commands)
        .filter_map(|command| match command { crate::browser::Command::Load(url) => Some(url.clone()), _ => None }).collect()
}

fn browser_read(host: &crate::browser::Shared, address: &str) -> locust_core::page_preview::Response {
    let host = crate::invariants::lock(host);
    host.read_preview(host.active.expect("the mounted page's tab"), address, address)
}

/// The two actual window roads use different mounted capabilities even when their tab numbers happen to match.
#[test]
fn file_viewer_source_revokes_only_its_own_page_browser_page_stays_live() {
    let (_temp, work) = temp("two-native-surfaces");
    std::fs::create_dir_all(work.join("browser")).unwrap();
    std::fs::create_dir_all(work.join("viewer")).unwrap();
    std::fs::write(work.join("browser/index.html"), "browser page").unwrap();
    std::fs::write(work.join("viewer/index.html"), "viewer page").unwrap();
    let mut s = state(&work);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    reply_actions::open_file(&mut s, reply_actions::FileTarget { path: "viewer/index.html".into(), start: 1, end: 1 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| {
        let p = Palette::new(true);
        row().w_full().h_full()
            .child(col().w(320.0).child(crate::reply_page_ui::page_control("run-other-page".into(), "browser/index.html".into(), &p)))
            .child(reply_actions::viewer(s, &p).unwrap_or_else(col))
    }, (1240.0, 1000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    press(&mut rt, "run-other-page");
    let browser_url = loaded(&rt.state).pop().expect("the Page press mounted its page");
    let viewer_url = viewer_loaded(&rt.state).pop().expect("the file viewer mounted its page");
    let browser = rt.state.browser.host.clone();
    let viewer = crate::file_view_page::test_host(&rt.state).unwrap().clone();
    let browser_tab = crate::invariants::lock(&browser).active.unwrap();
    let viewer_tab = crate::invariants::lock(&viewer).active.unwrap();
    assert_eq!(crate::invariants::lock(&browser).read_preview(browser_tab, &browser_url, &browser_url).body, b"browser page");
    assert_eq!(crate::invariants::lock(&viewer).read_preview(viewer_tab, &viewer_url, &viewer_url).body, b"viewer page");
    assert_ne!(crate::invariants::lock(&browser).read_preview(browser_tab, &browser_url, &viewer_url).status, 200);
    assert_ne!(crate::invariants::lock(&viewer).read_preview(viewer_tab, &viewer_url, &browser_url).status, 200);

    press(&mut rt, "file-reader/source");
    assert_eq!(crate::invariants::lock(&viewer).read_preview(viewer_tab, &viewer_url, &viewer_url).status, 404);
    assert_eq!(crate::invariants::lock(&browser).read_preview(browser_tab, &browser_url, &browser_url).body, b"browser page");
    press(&mut rt, "file-reader/page");
    let next = viewer_loaded(&rt.state).pop().expect("a new mounted viewer page");
    let next_tab = crate::invariants::lock(&viewer).active.unwrap();
    assert_ne!(viewer_tab, next_tab, "Source closed the old mount");
    assert_eq!(crate::invariants::lock(&viewer).read_preview(next_tab, &next, &viewer_url).status, 404);
    assert_eq!(crate::invariants::lock(&viewer).read_preview(next_tab, &next, &next).body, b"viewer page");
}

//! A new web page runs in its turn's card (Electron `a-page-a-teammate-made-runs-in-its-turn.test.tsx`, 0.580), drawn
//! headless: which pages run, where, and when each is let go. No web view is made in a test; the page's host is what
//! browser_mac.rs keeps its views in step with.
use super::*;
use crate::messages::a_page_runs_tests::{PAGE, SCRIPT, Temp, a_diff_is_open, keys, pane, state, temp, texts, turn};

const HIGH: f32 = 900.0;

/// The open conversation, its last turn having written `writes`, in a scroll with room to scroll the turn away.
fn thread(name: &str, writes: &[(&str, &str)]) -> (Temp, rune::Runtime<State>) {
    let (kept, work) = temp(name);
    std::fs::write(work.join("index.html"), "<h1>Cozy Corner Coffee</h1>").unwrap();
    let mut s = state(&work);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.ledger = Some(pane(&s, "mission_page", turn(writes)));
    s.page_cards.here = true;
    let mut rt = rune::Runtime::new(s, |s, _| {
        let _memo = s.view_memo.open();
        let drawn = col().key("messages").w_full().h(HIGH).scroll(ScrollSpec { stick_bottom: false })
            .on_layout_tx(|s: &mut State, r, _| s.prompt_rail.viewport_rect = r)
            .child(col().w_full()
                .child(message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s))
                .child(el().w_full().h(3000.0).min_h(3000.0)));
        built(s, |_| None);
        drawn
    }, (800.0, HIGH), rune::Env::new(true, 1.0));
    rt.poll = Some(|s, _, tx| poll(s, tx));
    settle(&mut rt);
    (kept, rt)
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..8 { rt.frame(0.05); }
}

/// The addresses of the pages that run in cards.
fn running(s: &State) -> Vec<String> {
    let Some(host) = &s.page_cards.host else { return Vec::new() };
    crate::invariants::lock(host).tabs.iter().flat_map(|t| &t.commands)
        .filter_map(|c| match c { crate::browser::Command::Load(url) => Some(url.clone()), _ => None }).collect()
}

fn host(s: &State) -> std::sync::MutexGuard<'_, Host> {
    crate::invariants::lock(s.page_cards.host.as_ref().expect("a page has run"))
}

fn press(rt: &mut rune::Runtime<State>, wanted: impl Fn(&rune::ElementInfo) -> bool) {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| wanted(e)).expect("the control").rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.05);
}

fn page_rect(rt: &rune::Runtime<State>) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.contains("/foot/") && k.ends_with("/page"))).expect("the page's card").rect
}

// case: opens a new web page, so it runs
#[test]
fn opens_a_new_web_page_so_it_runs() {
    let (_t, mut rt) = thread("card", &[("index.html", PAGE)]);
    let said = texts(&rt);
    assert!(said.contains("index.html, running"), "{said}");
    assert!(!said.contains(crate::reply_page_ui::RUNS_APART) && !keys(&rt).iter().any(|k| k.ends_with("/run")), "nothing to press: {said}");
    assert!(!said.contains(OPENING) && !a_diff_is_open(&said), "{said}");
    let urls = running(&rt.state);
    assert_eq!(urls.len(), 1, "{urls:?} status: {}", rt.state.status);
    assert!(urls[0].starts_with("locust-page://") && urls[0].ends_with("/index.html"), "{urls:?}");
    let tab = host(&rt.state).active.unwrap();
    assert_eq!(host(&rt.state).read_preview(tab, &urls[0], &urls[0]).body, b"<h1>Cozy Corner Coffee</h1>");
    assert!(crate::invariants::lock(&rt.state.browser.host).tabs.is_empty(), "the browser is not where it runs");
    // `.lc-docpreview__frame` (shell.css:21251-21258), and the view stands just where the card has it.
    let [x, y, w, h] = page_rect(&rt);
    assert_eq!(h, FRAME_H);
    let place = *host(&rt.state).places.as_ref().unwrap().values().next().expect("its place");
    assert_eq!(place.rect, [x, y, w, FRAME_H - 1.0], "all but the card's line under it");
    assert_eq!(place.through, rt.state.prompt_rail.viewport_rect);
    // Its source in its place, and nothing of it left running.
    press(&mut rt, |e| e.label.as_deref() == Some("Show the change") || e.text.as_deref() == Some("Show the change"));
    settle(&mut rt);
    assert!(a_diff_is_open(&texts(&rt)), "{}", texts(&rt));
    assert!(running(&rt.state).is_empty());
}

#[test]
fn only_the_new_page_runs_and_only_once() {
    let (_t, rt) = thread("one", &[("build.ts", SCRIPT), ("index.html", PAGE)]);
    assert_eq!(running(&rt.state).len(), 1);
    let (_t, rt) = thread("none", &[("build.ts", SCRIPT)]);
    assert!(rt.state.page_cards.host.is_none(), "no page, no host");
}

#[test]
fn a_page_scrolled_away_is_let_go_and_starts_again_when_it_is_back() {
    // This one has not loaded yet, so there is nothing to keep; page_still_ui_tests.rs has those that have.
    let (_t, mut rt) = thread("scroll", &[("index.html", PAGE)]);
    let first = running(&rt.state);
    let tab = host(&rt.state).active.unwrap();
    let at = page_rect(&rt);
    // Partly out: it goes on, cut to the scroll.
    rt.wheel(400.0, 300.0, -(at[1] + 100.0));
    settle(&mut rt);
    assert_eq!(running(&rt.state), first);
    let place = *host(&rt.state).places.as_ref().unwrap().values().next().unwrap();
    let (seen, page) = place.cut().expect("part of it shows");
    assert!(seen[1] >= 0.0 && seen[3] < FRAME_H - 1.0 && page[1] < 0.0 && page[3] == FRAME_H - 1.0, "{seen:?} {page:?}");
    rt.wheel(400.0, 300.0, -FRAME_H);
    settle(&mut rt);
    assert!(running(&rt.state).is_empty() && rt.state.page_cards.cards.is_empty());
    assert_eq!(host(&rt.state).read_preview(tab, &first[0], &first[0]).status, 404, "nothing runs, so nothing is read");
    assert_eq!(page_rect(&rt)[3], FRAME_H, "the scroll keeps its height");
    rt.wheel(400.0, 300.0, 5000.0);
    settle(&mut rt);
    assert_eq!(running(&rt.state).len(), 1);
    assert_ne!(running(&rt.state), first, "afresh");
}

#[test]
fn a_folded_card_lets_its_page_go_with_no_further_frame() {
    let (_t, mut rt) = thread("fold", &[("index.html", PAGE)]);
    assert_eq!(running(&rt.state).len(), 1);
    // Nothing polls after this: the build that leaves the card out is what closes the page.
    rt.poll = None;
    let head = |e: &rune::ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("fold/") && k.ends_with("/files"));
    press(&mut rt, head);
    assert!(running(&rt.state).is_empty(), "{:?}", keys(&rt));
    // Opened again before anything looked: the page starts afresh, not a white box with nothing behind it.
    press(&mut rt, head);
    rt.poll = Some(|s, _, tx| poll(s, tx));
    settle(&mut rt);
    assert_eq!(running(&rt.state).len(), 1);
}

#[test]
fn another_conversation_or_screen_lets_the_page_go() {
    let (_t, mut rt) = thread("other", &[("index.html", PAGE)]);
    let first = running(&rt.state);
    // The same turn's files under another conversation: the page is that one's own, not the one that ran.
    rt.update(|s, _| s.ledger = Some(pane(s, "mission_other", turn(&[("index.html", PAGE)]))));
    settle(&mut rt);
    assert_eq!(running(&rt.state).len(), 1);
    assert_ne!(running(&rt.state), first);
    rt.poll = None;
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    rt.frame(0.05);
    assert!(running(&rt.state).is_empty());
}

#[test]
fn a_page_that_could_not_run_is_tried_in_another_conversation() {
    let (_t, mut rt) = thread("refused-other", &[("index.html", PAGE)]);
    {
        let mut host = host(&rt.state);
        let tab = host.tabs[0].id;
        host.cannot_show(tab, locust_core::page_preview::rules::NOT_ISOLATED);
    }
    rt.invalidate();
    settle(&mut rt);
    assert!(running(&rt.state).is_empty(), "it could not run here");
    // The same turn's files under another conversation: what was refused was the other one's page, so this one starts.
    rt.update(|s, _| s.ledger = Some(pane(s, "mission_other", turn(&[("index.html", PAGE)]))));
    settle(&mut rt);
    assert_eq!(running(&rt.state).len(), 1);
    assert!(!texts(&rt).contains(locust_core::page_preview::rules::NOT_ISOLATED));
}

#[test]
fn a_page_that_could_not_run_is_tried_again_on_coming_back_to_it() {
    let (_t, mut rt) = thread("refused-back", &[("index.html", PAGE)]);
    {
        let mut host = host(&rt.state);
        let tab = host.tabs[0].id;
        host.cannot_show(tab, locust_core::page_preview::rules::NOT_ISOLATED);
    }
    rt.invalidate();
    settle(&mut rt);
    assert!(running(&rt.state).is_empty(), "it could not run");
    for mission in ["mission_other", "mission_page"] {
        rt.update(|s, _| s.ledger = Some(pane(s, mission, turn(&[("index.html", PAGE)]))));
        settle(&mut rt);
    }
    assert_eq!(running(&rt.state).len(), 1, "a refusal goes with its card");
    assert!(!texts(&rt).contains(locust_core::page_preview::rules::NOT_ISOLATED));
}

#[test]
fn a_page_that_cannot_run_says_why_in_its_place() {
    let (_t, mut rt) = thread("refused", &[("index.html", PAGE)]);
    {
        let mut host = host(&rt.state);
        let tab = host.tabs[0].id;
        host.cannot_show(tab, locust_core::page_preview::rules::NOT_ISOLATED);
    }
    rt.invalidate();
    settle(&mut rt);
    let said = texts(&rt);
    assert!(said.contains(locust_core::page_preview::rules::NOT_ISOLATED), "{said}");
    assert!(!said.contains("index.html, running"), "{said}");
    assert!(running(&rt.state).is_empty(), "it is not tried again while it stands there");
    assert_ne!(rt.state.status, locust_core::page_preview::rules::NOT_ISOLATED, "said once");
    // A page outside the conversation's folder never starts: core's own words for it.
    let mut s = State::default();
    let (_t, work) = temp("outside");
    let owner = Owner { conversation: "c".into(), folder: Some(work), comparison: None };
    assert!(start(&mut s, &Drawn { path: "../elsewhere.html".into(), owner: owner.clone(), html: None }).is_err());
    assert!(host(&s).tabs.is_empty());
    let nowhere = Drawn { path: "index.html".into(), owner: Owner { folder: None, ..owner }, html: None };
    assert_eq!(start(&mut s, &nowhere), Err(NO_FOLDER.to_owned()));
}

#[test]
fn a_transcript_that_is_not_the_open_conversation_keeps_its_page_button() {
    let (_t, work) = temp("apart");
    let mut s = state(&work);
    s.ledger = Some(pane(&s, "mission_page", turn(&[("index.html", PAGE)])));
    s.page_cards.here = true;
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s), (800.0, HIGH), rune::Env::new(true, 1.0));
    settle(&mut rt);
    let said = texts(&rt);
    assert!(said.contains(crate::reply_page_ui::RUNS_APART) && !said.contains(OPENING), "{said}");
}

#[test]
fn a_smaller_trouble_is_said_and_the_page_goes_on() {
    let (_t, mut rt) = thread("trouble", &[("index.html", PAGE)]);
    host(&rt.state).error = Some("The file was not saved.".into());
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.status, "The file was not saved.");
    assert_eq!(running(&rt.state).len(), 1);
}

#[test]
fn a_page_steps_aside_for_what_opens_over_it() {
    let (_t, mut rt) = thread("covered", &[("index.html", PAGE)]);
    let given = |s: &State| host(s).places.as_ref().unwrap().values().all(|place| place.cut().is_none());
    assert!(!given(&rt.state));
    rt.poll = None;
    rt.update(|s, _| s.palette_open = true);
    rt.frame(0.05);
    // Nothing has loaded here, so there is no picture to wait for (page_still_ui_tests.rs has the pictures).
    assert!(given(&rt.state), "in the build that opens it");
    rt.update(|s, _| s.palette_open = false);
    rt.frame(0.05);
    assert!(!given(&rt.state));
    assert_eq!(running(&rt.state).len(), 1, "it went on all the while");
    // The page lies over the window's own drawing: a menu missing from the list would open unseen behind it. (Nothing
    // here says where a menu lies, so each counts as over all of it.)
    let opens: [(&str, fn(&mut State, bool)); 7] = [
        ("the models to compare", |s, on| {
            use crate::compare_view::CompareComposerMode;
            s.compare.composer_mode = if on { CompareComposerMode::Compare } else { CompareComposerMode::Direct };
            s.compare.model_menu = on.then_some(0);
        }),
        ("the model list", |s, on| s.model_menu = on.then(String::new)),
        ("the ways to work", |s, on| s.mode_menu = on),
        ("the + menu", |s, on| s.plus_menu = on),
        ("the folders", |s, on| s.reference_menu = on),
        ("the ways to compare", |s, on| s.compare.mode_menu = on),
        ("find", |s, on| s.find_open = on),
    ];
    for (what, open) in opens {
        rt.update(|s, _| open(s, true));
        rt.frame(0.05);
        assert!(given(&rt.state), "{what}");
        rt.update(|s, _| open(s, false));
        rt.frame(0.05);
        assert!(!given(&rt.state), "{what} closed");
    }
    // The Browser panel's page lies over the same drawing.
    assert!(!crate::browser_panel::occluded(&rt.state));
    rt.state.usage_panel.open = true;
    assert!(crate::browser_panel::occluded(&rt.state), "a dialog's scrim covers the side pane too");
    rt.state.usage_panel.open = false;
    // The way back down floats over the scroll's end, where no page may cover it.
    let current = owner(&rt.state).unwrap();
    let whole = through(&rt.state, &current);
    rt.state.thread_away = true;
    assert_eq!(through(&rt.state, &current)[3], whole[3] - (24.0 + 8.0 + 30.0 + 4.0));
}

#[test]
fn a_page_that_stands_there_wakes_nothing() {
    let (_t, mut rt) = thread("idle", &[("index.html", PAGE)]);
    assert!(on_its_way(&host(&rt.state)), "its address is still to load");
    host(&rt.state).tabs[0].commands.clear();
    assert!(!on_its_way(&host(&rt.state)));
    settle(&mut rt);
    let mut tx = Tx::default();
    assert!(!poll(&mut rt.state, &mut tx), "nothing changed, so nothing is drawn again");
    assert_eq!(rt.wake_deadline(), None);
    host(&rt.state).tabs[0].loading = true;
    assert!(on_its_way(&host(&rt.state)));
}

#[test]
fn a_page_is_cut_to_the_scroll() {
    let through = [100.0, 50.0, 600.0, 400.0];
    let cut = |y: f32| Place { rect: [120.0, y, 500.0, 359.0], through, ..Default::default() }.cut();
    assert_eq!(cut(60.0), Some(([120.0, 60.0, 500.0, 359.0], [0.0, 0.0, 500.0, 359.0])), "whole");
    assert_eq!(cut(-50.0), Some(([120.0, 50.0, 500.0, 259.0], [0.0, -100.0, 500.0, 359.0])), "its top is cut off");
    assert_eq!(cut(400.0), Some(([120.0, 400.0, 500.0, 50.0], [0.0, 0.0, 500.0, 359.0])), "its end is cut off");
    assert_eq!(cut(450.0), None);
    assert_eq!(cut(-309.0), None);
}

#[test]
fn a_page_keeps_its_cards_corners_where_the_scroll_does_not_cut_it() {
    use crate::browser::Round;
    let through = [100.0, 50.0, 600.0, 400.0];
    let all = Round { radius: 9.0, top: true, bottom: true };
    let corners = |y: f32, round: Round| Place { rect: [120.0, y, 500.0, 359.0], through, round }.corners();
    assert_eq!(corners(60.0, all), all, "whole");
    assert_eq!(corners(-50.0, all), Round { top: false, ..all }, "its top is cut straight");
    assert_eq!(corners(400.0, all), Round { bottom: false, ..all }, "its end is cut straight");
    assert_eq!(corners(60.0, Round { top: false, ..all }), Round { top: false, ..all }, "under a bar");
    assert_eq!(corners(60.0, Round::default()), Round::default(), "in the middle of a turn's card");
}

/// Every menu hung from a control is one a page steps aside for, or is named here with why it need not be.
#[test]
fn no_menu_opens_behind_a_page() {
    let listed = include_str!("page_card_ui.rs");
    let mut missing = Vec::new();
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui")).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") { continue; }
        let source = std::fs::read_to_string(&path).unwrap();
        for call in ["menu_card(l, ", "menu_card(&l, ", "menu_card_overflow_visible(l, "] {
            for (at, _) in source.match_indices(call) {
                let rest = source[at + call.len()..].trim_start_matches("&format!(");
                let Some(key) = rest.strip_prefix('"').and_then(|rest| rest.split(['"', '{']).next()) else { continue };
                if !listed.contains(&format!("\"{key}")) { missing.push(format!("{name}: {key}")); }
            }
        }
    }
    assert!(missing.is_empty(), "a page would hide these (page_card_ui.rs `over`): {missing:?}");
}

#[test]
fn the_window_keeps_the_cards_pages_in_step() {
    let main = include_str!("../main.rs");
    assert!(main.contains("changed |= page_card_ui::poll(s, tx);"));
    assert!(main.contains("    page_card_ui::built(s, |key| cx.layout(key));\n    app\n"));
    let mac = include_str!("../browser_mac.rs");
    // The FileViewer's own surface and rules, in a third place: attached, hidden and disposed of with the others.
    assert_eq!(mac.matches("for host in [&NATIVE, &FILE_PREVIEW, &CARD_PAGES]").count(), 3);
    assert!(mac.contains("sync_in(shared, &CARD_PAGES, None, true)"));
    // Rune's layer is raised over its siblings in a window with frost or glass: a page left at its own height runs unseen.
    assert!(mac.contains("parent.addSubview(outer); over_the_drawing(outer, PAGE_Z);"));
    assert!(mac.contains("const PAGE_Z: f64 = rune::DRAWN_LAYER_Z + 1.0;"));
    assert!(mac.contains("card::view(mtm, &config, shared, id)") && mac.contains("card::window_onto(mtm, &view)"));
}

// Cmd and +: the page goes along with its card and is told once how much larger everything is; what is kept of where the
// card is stays as it was laid out.
#[test]
fn a_running_page_follows_the_windows_zoom() {
    let (_t, mut rt) = thread("zoom", &[("index.html", PAGE)]);
    let kept = |rt: &rune::Runtime<State>| {
        let host = host(&rt.state);
        (host.zoom, *host.places.as_ref().unwrap().values().next().expect("its place"))
    };
    let (before, small) = kept(&rt);
    assert_eq!(before, 1.0);
    rt.update(|_, tx| tx.set_view_zoom(1.25));
    settle(&mut rt);
    let (zoom, place) = kept(&rt);
    assert_eq!(zoom, 1.25);
    let [x, y, w, _] = page_rect(&rt);
    // The card's line stays whole on the screen, so it is less than a point of the layout here.
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.3);
    assert!(near(place.rect, [x, y, w, FRAME_H - 1.0]), "as laid out, in a window with room for less: {place:?}");
    assert!(place.rect[2] < small.rect[2], "{place:?} {small:?}");
    // Its place in the window's own points: the card's, as it is drawn.
    let there = place.in_window(zoom);
    assert_eq!(there.rect, rt.logical_to_window(place.rect));
    assert!(there.rect[2] > place.rect[2] * 1.2 && there.through[2] > place.through[2] * 1.2, "{there:?}");
    assert_eq!(there.round.radius, place.round.radius * 1.25);
    // A card whose layout does not change is told of no new place: the look after it moves the page.
    host(&rt.state).zoom = 1.0;
    let tab = host(&rt.state).active.unwrap();
    host(&rt.state).places.as_mut().unwrap().remove(&tab);
    rt.frame(0.05);
    assert_eq!(kept(&rt), (1.25, place));
    assert_eq!(running(&rt.state).len(), 1, "it is not started again");
}

#[test]
fn a_places_corners_and_scroll_grow_with_the_window() {
    let place = Place { rect: [10.0, 20.0, 100.0, 80.0], through: [0.0, 40.0, 200.0, 300.0], round: Round { radius: 9.0, top: true, bottom: true } };
    assert_eq!(place.in_window(1.0), place);
    let large = place.in_window(2.0);
    assert_eq!(large, Place { rect: [20.0, 40.0, 200.0, 160.0], through: [0.0, 80.0, 400.0, 600.0], round: Round { radius: 18.0, top: true, bottom: true } });
    // Cut where the scroll cuts it, and only the corners that show are round.
    assert_eq!(large.cut(), Some(([20.0, 80.0, 200.0, 120.0], [0.0, -40.0, 200.0, 160.0])));
    assert_eq!(large.corners(), Round { radius: 18.0, top: false, bottom: true });
}

#[test]
fn every_web_view_is_put_where_the_zoomed_window_shows_it() {
    // No web view is made in a test, so what is asked of WebKit is read from the source.
    let mac = include_str!("../browser_mac.rs");
    assert!(mac.contains("place.in_window(zoom)") && mac.contains("crate::browser::in_window(h.rect, zoom)"));
    assert!(mac.contains("&paint.in_window(zoom)"));
    assert!(mac.contains("sync_in(shared, &NATIVE, None, false)") && mac.contains("sync_in(shared, &FILE_PREVIEW, hint, true)"));
    assert!(mac.contains("p.view.setPageZoom(larger)"));
    for source in [include_str!("browser_panel.rs"), include_str!("file_view_page.rs")] {
        assert!(source.contains(".zoom = tx.view_zoom();"));
    }
}

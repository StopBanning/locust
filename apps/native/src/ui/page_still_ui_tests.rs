//! The still picture that stands in for a page while something is open over it, while the way back down lies across its
//! end, and while it starts again. No web view is made in a test: `takes` holds what would be asked of one, and the test
//! lands the pictures. The order itself is core's (`page_still`).
use super::*;
use crate::messages::a_page_runs_tests::{PAGE, Temp, pane, state, temp, turn};

const KEY: &str = "turn/page";
const VIEW: [f32; 4] = [200.0, 50.0, 800.0, 600.0];
const RECT: [f32; 4] = [220.0, 200.0, 700.0, 359.0];
/// The scroll where nothing of the page is in sight.
const AWAY: [f32; 4] = [VIEW[0], 900.0, VIEW[2], 300.0];

thread_local! { static MENU: std::cell::Cell<Option<[f32; 4]>> = const { std::cell::Cell::new(None) }; }

/// Where the last build laid out the one menu a test opens.
fn laid_out(key: &str) -> Option<[f32; 4]> {
    MENU.get().filter(|_| key == "mode-menu")
}

/// The window drawn once, with the page's card in it.
fn draw(s: &State) {
    let _memo = s.view_memo.open();
    page(s, &Look::new(true), KEY, "index.html", "index.html").expect("the card's page");
    built(s, laid_out);
}

/// One frame of the window: `poll`, as main.rs runs it.
fn look_once(s: &mut State) {
    poll(s, &mut Tx::default());
}

/// The page has loaded.
fn load(s: &State) {
    let mut host = crate::invariants::lock(s.page_cards.host.as_ref().expect("a page has run"));
    let mut read = Vec::new();
    for tab in &mut host.tabs {
        if let Some(crate::browser::Command::Load(url)) = tab.commands.pop_front() {
            read.push((tab.id, url.clone()));
            tab.url = url;
        }
        tab.loading = false;
    }
    // As browser_mac.rs does for each file it is asked for.
    for (id, url) in read { host.page_reads(id, &url, &url); }
}

/// How many pictures have been asked for since this was last called, and a white one of `width` landed for each.
fn land(s: &mut State, width: u32) -> usize {
    let takes = std::mem::take(s.page_cards.takes.as_mut().unwrap());
    for one in &takes {
        one.held.land(one.number, Some(page_still::Picture { width, height: 1, rgba: vec![255; width as usize * 4] }));
    }
    takes.len()
}

fn picture(s: &State) -> u32 {
    s.page_cards.kept.borrow().iter().map(|one| one.held.pixels.size().0).max().unwrap_or(0)
}

/// The part of the window the page's own view shows in.
fn view(s: &State) -> Option<[f32; 4]> {
    let host = crate::invariants::lock(s.page_cards.host.as_ref().unwrap());
    let place = *host.places.as_ref().unwrap().values().next().expect("it runs, and has its place");
    place.cut().map(|(seen, _)| seen)
}

/// Whether the one page that runs has no place, which is what hides its view.
fn hidden(s: &State) -> bool {
    crate::invariants::lock(s.page_cards.host.as_ref().unwrap()).places.as_ref().unwrap().is_empty() && running(s).len() == 1
}

fn running(s: &State) -> Vec<u64> {
    crate::invariants::lock(s.page_cards.host.as_ref().unwrap()).tabs.iter().map(|t| t.id).collect()
}

/// A page that has run and loaded, its first picture (1 wide) taken.
fn loaded(name: &str) -> (Temp, State) {
    let (kept, work) = temp(name);
    std::fs::write(work.join("index.html"), "<h1>Cozy Corner Coffee</h1>").unwrap();
    MENU.set(None);
    CLOCK.set(0.0);
    let mut s = state(&work);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.ledger = Some(pane(&s, "mission_page", turn(&[("index.html", PAGE)])));
    s.page_cards.here = true;
    s.page_cards.takes = Some(Vec::new());
    s.prompt_rail.viewport_rect = VIEW;
    draw(&s);
    s.page_cards.rects.insert(KEY.into(), RECT);
    look_once(&mut s);
    assert_eq!(land(&mut s, 9), 0, "nothing to picture yet");
    assert!(!to_look_at(&s, 0.0));
    load(&s);
    assert!(to_look_at(&s, 0.0), "loaded since the last look");
    look_once(&mut s);
    assert_eq!(land(&mut s, 1), 1, "once it has loaded");
    look_once(&mut s);
    assert!(!to_look_at(&s, 0.0));
    assert_eq!((land(&mut s, 9), view(&s)), (0, Some(RECT)), "and no more while it stands there");
    (kept, s)
}

/// Looks on until the view has given way or come back, at most a few frames.
fn frames(s: &mut State) {
    for _ in 0..4 { look_once(s); }
}

#[test]
fn a_page_goes_from_under_a_menu_once_its_picture_is_drawn() {
    let (_t, mut s) = loaded("still-menu");
    let ran = running(&s);
    s.palette_open = true;
    draw(&s);
    assert_eq!(view(&s), Some(RECT), "it waits for its picture");
    look_once(&mut s);
    look_once(&mut s);
    assert_eq!(view(&s), Some(RECT), "and the one from before will not do");
    assert_eq!((land(&mut s, 2), picture(&s)), (1, 2));
    look_once(&mut s);
    assert_eq!(view(&s), Some(RECT), "the frame that draws it");
    frames(&mut s);
    assert_eq!(view(&s), None);
    assert_eq!(running(&s), ran, "it goes on behind it");
    // The window made narrower under the dialog: pictured again as it is now.
    let narrow = [RECT[0], RECT[1], 500.0, RECT[3]];
    s.page_cards.rects.insert(KEY.into(), narrow);
    CLOCK.set(page_still::AGAIN);
    look_once(&mut s);
    assert_eq!((land(&mut s, 3), view(&s)), (1, None));
    look_once(&mut s);
    assert_eq!(land(&mut s, 9), 0, "once");
    s.palette_open = false;
    draw(&s);
    assert_eq!((view(&s), picture(&s)), (Some(narrow), 3), "back in the build that closes it, the picture still under it");
}

#[test]
fn a_page_that_gives_no_picture_is_not_waited_for_long() {
    let (_t, mut s) = loaded("still-busy");
    s.palette_open = true;
    draw(&s);
    look_once(&mut s);
    CLOCK.set(page_still::PATIENCE);
    frames(&mut s);
    assert_eq!((view(&s), picture(&s)), (None, 1), "the older one stands");
    assert_eq!(land(&mut s, 2), 1);
    assert_eq!(picture(&s), 2, "until the new one is here");
}

#[test]
fn only_what_meets_the_page_covers_it() {
    let (_t, mut s) = loaded("still-apart");
    let end = RECT[1] + RECT[3];
    s.mode_menu = true;
    MENU.set(Some([240.0, end + 100.0, 200.0, 80.0]));
    draw(&s);
    frames(&mut s);
    assert_eq!((view(&s), land(&mut s, 2)), (Some(RECT), 0), "a menu below it");
    // Its shadow reaches over the page.
    MENU.set(Some([240.0, end + 1.0, 200.0, 80.0]));
    draw(&s);
    look_once(&mut s);
    assert_eq!(land(&mut s, 2), 1);
    frames(&mut s);
    assert_eq!(view(&s), None);
    MENU.set(Some([RECT[0] + RECT[2] + 60.0, RECT[1], 200.0, 80.0]));
    draw(&s);
    assert_eq!(view(&s), Some(RECT), "a menu beside it");
    // A menu met only by the part of the page that is scrolled away.
    s.prompt_rail.viewport_rect = [VIEW[0], RECT[1] + 200.0, VIEW[2], 300.0];
    MENU.set(Some([240.0, RECT[1], 200.0, 80.0]));
    draw(&s);
    frames(&mut s);
    assert_eq!(land(&mut s, 3), 0);
    // Open, and nobody knows where: as over all of the window.
    MENU.set(None);
    draw(&s);
    look_once(&mut s);
    assert_eq!(land(&mut s, 3), 1);
    frames(&mut s);
    assert_eq!(view(&s), None);
}

#[test]
fn the_strip_at_the_end_shows_the_picture_and_follows_the_page() {
    let (_t, mut s) = loaded("still-strip");
    // The page's last points reach into the strip.
    s.prompt_rail.viewport_rect = [VIEW[0], VIEW[1], VIEW[2], RECT[1] + RECT[3] - VIEW[1]];
    s.thread_away = true;
    draw(&s);
    look_once(&mut s);
    assert_eq!((view(&s), land(&mut s, 2)), (Some(RECT), 1), "whole until the picture is here");
    let scroll = |s: &State| {
        let host = &mut crate::invariants::lock(s.page_cards.host.as_ref().unwrap());
        let id = host.tabs[0].id;
        host.page_scrolled(id);
        host.tabs[0].scrolled
    };
    assert!(scroll(&s), "a scroll before the strip shows counts too");
    frames(&mut s);
    let short = [RECT[0], RECT[1], RECT[2], RECT[3] - 66.0];
    assert_eq!((view(&s), land(&mut s, 9)), (Some(short), 0));
    CLOCK.set(page_still::AGAIN);
    look_once(&mut s);
    assert_eq!(land(&mut s, 2), 1);
    // It scrolls: pictured again, but no more often than ten times a second.
    scroll(&s);
    look_once(&mut s);
    assert_eq!(land(&mut s, 9), 0);
    CLOCK.set(2.0 * page_still::AGAIN);
    look_once(&mut s);
    assert_eq!((land(&mut s, 3), picture(&s)), (1, 3));
    look_once(&mut s);
    assert_eq!((land(&mut s, 9), view(&s)), (0, Some(short)));
    // A dialog over all of it: the strip stays while the rest waits.
    s.palette_open = true;
    draw(&s);
    look_once(&mut s);
    assert_eq!((view(&s), land(&mut s, 4)), (Some(short), 1));
    frames(&mut s);
    assert_eq!(view(&s), None);
    s.palette_open = false;
    s.thread_away = false;
    draw(&s);
    look_once(&mut s);
    assert!(!scroll(&s));
    CLOCK.set(1.0);
    look_once(&mut s);
    assert_eq!((view(&s), land(&mut s, 9)), (Some(RECT), 0), "no strip, so nothing follows it");
}

#[test]
fn a_page_starts_again_behind_the_picture_it_left() {
    let (_t, mut s) = loaded("still-again");
    let first = running(&s);
    let rewrite = |s: &State, words: &str| std::fs::write(s.page_cards.kept.borrow()[0].drawn.owner.folder.as_ref().unwrap().join("index.html"), words).unwrap();
    s.prompt_rail.viewport_rect = AWAY;
    look_once(&mut s);
    assert_eq!((land(&mut s, 1), picture(&s)), (1, 1), "its picture kept while its card is drawn");
    frames(&mut s);
    // A teammate writes the page again meanwhile: the one that comes back is made from that.
    rewrite(&s, "<h1>Cozy Corner Coffee, open late</h1>");
    s.prompt_rail.viewport_rect = VIEW;
    place(&s);
    assert!(hidden(&s), "not shown as it was, even for a frame");
    look_once(&mut s);
    draw(&s);
    assert!(running(&s).len() == 1 && running(&s) != first);
    assert_eq!(view(&s), None, "its picture until it has painted");
    load(&s);
    look_once(&mut s);
    assert_eq!(view(&s), None);
    assert_eq!(land(&mut s, 2), 1);
    look_once(&mut s);
    assert_eq!(view(&s), Some(RECT));
    // One whose first paint never comes is shown as it is.
    s.prompt_rail.viewport_rect = AWAY;
    look_once(&mut s);
    rewrite(&s, "<h1>Closed</h1>");
    s.prompt_rail.viewport_rect = VIEW;
    look_once(&mut s);
    assert_eq!(view(&s), None);
    CLOCK.set(page_still::START_PATIENCE);
    look_once(&mut s);
    assert_eq!(view(&s), Some(RECT));
}

#[test]
fn a_picture_goes_with_its_card_and_only_a_few_are_kept() {
    let (_t, mut s) = loaded("still-few");
    let drawn = s.page_cards.kept.borrow()[0].drawn.clone();
    for n in 0..6 {
        let held = Arc::new(Held::default());
        held.land(1, Some(page_still::Picture { width: 1, height: 1, rgba: vec![0; 4] }));
        s.page_cards.kept.get_mut().push(Kept { key: format!("other/{n}"), drawn: drawn.clone(), held, asked: 1, at: 1.0 + n as f64, size: [1.0; 2] });
    }
    look(&mut s, 9.0);
    let holds: Vec<bool> = s.page_cards.kept.borrow().iter().map(|one| one.held.holds()).collect();
    assert_eq!(holds, [false, false, false, true, true, true, true], "the newest");
    let late = s.page_cards.kept.borrow()[1].held.clone();
    late.land(1, Some(page_still::Picture { width: 1, height: 1, rgba: vec![0; 4] }));
    assert!(!late.holds(), "one let go does not come back late");
    // The next build draws none of them.
    { let _memo = s.view_memo.open(); built(&s, laid_out); }
    look_once(&mut s);
    assert!(s.page_cards.kept.borrow().is_empty() && s.page_cards.cards.is_empty());
}

#[test]
fn a_page_scrolled_away_is_hidden_and_comes_back_as_it_was() {
    let (_t, mut s) = loaded("still-away");
    let ran = running(&s);
    s.prompt_rail.viewport_rect = AWAY;
    look_once(&mut s);
    assert!(!hidden(&s), "pictured as it is left, first");
    assert_eq!(land(&mut s, 2), 1);
    frames(&mut s);
    assert!(hidden(&s) && running(&s) == ran);
    look_once(&mut s);
    assert_eq!(land(&mut s, 9), 0, "nothing more to do for it");
    s.prompt_rail.viewport_rect = VIEW;
    look_once(&mut s);
    assert_eq!((running(&s), view(&s), land(&mut s, 9)), (ran, Some(RECT), 0), "the same page, at once");
    // Its card folded, or another conversation's, while it is out of sight: let go in that build, as ever.
    s.prompt_rail.viewport_rect = AWAY;
    look_once(&mut s);
    { let _memo = s.view_memo.open(); built(&s, laid_out); }
    assert!(running(&s).is_empty());
}

/// A page kept out of sight, its picture taken.
fn kept(name: &str) -> (Temp, State) {
    let (t, mut s) = loaded(name);
    s.prompt_rail.viewport_rect = AWAY;
    look_once(&mut s);
    land(&mut s, 1);
    frames(&mut s);
    assert!(hidden(&s));
    (t, s)
}

#[test]
fn a_kept_page_that_has_ended_or_failed_starts_again() {
    for failed in [false, true] {
        let (_t, mut s) = kept(if failed { "still-failed" } else { "still-ended" });
        let ran = running(&s);
        {
            let mut host = crate::invariants::lock(s.page_cards.host.as_ref().unwrap());
            if failed { host.cannot_show(ran[0], "Not loaded."); } else { assert!(!host.page_ended(ran[0]), "not loaded again out of sight"); }
        }
        look_once(&mut s);
        look_once(&mut s);
        assert!(running(&s).is_empty() && s.page_cards.cards.is_empty());
        s.prompt_rail.viewport_rect = VIEW;
        look_once(&mut s);
        assert!(running(&s).len() == 1 && running(&s) != ran);
        assert_eq!(view(&s), None, "behind its picture");
        // One that ends in sight is loaded again where it stands, once.
        let mut host = crate::invariants::lock(s.page_cards.host.as_ref().unwrap());
        let id = host.tabs[0].id;
        assert_eq!((host.page_ended(id), host.page_ended(id), host.tabs[0].lost), (true, false, false));
    }
}

#[test]
fn a_kept_page_does_not_come_back_past_a_refusal() {
    let (_t, mut s) = kept("still-refused");
    let policy = serde_json::json!({ "browser": false }).as_object().unwrap().clone();
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState { path: "/test/policy.json".into(), present: true, policy, error: None }));
    s.prompt_rail.viewport_rect = VIEW;
    look_once(&mut s);
    locust_core::org_policy::use_policy_on_this_thread(None);
    assert!(running(&s).is_empty() && matches!(s.page_cards.cards[KEY].shown, Shown::Refused(_)));
}

#[test]
fn the_last_three_pages_out_of_sight_are_kept() {
    let (_t, mut s) = loaded("still-three");
    let keys: Vec<String> = (0..5).map(|n| format!("turn/{n}")).collect();
    let rect = |n: usize| [RECT[0], 1000.0 * (n + 2) as f32, RECT[2], RECT[3]];
    let draw_all = |s: &State| {
        let _memo = s.view_memo.open();
        for key in &keys { page(s, &Look::new(true), key, "index.html", "index.html").unwrap(); }
        built(s, laid_out);
    };
    draw_all(&s);
    for (n, key) in keys.iter().enumerate() { s.page_cards.rects.insert(key.clone(), rect(n)); }
    let mut clock = 0.0;
    let mut show = |s: &mut State, n: usize| {
        clock += 1.0;
        CLOCK.set(clock);
        s.prompt_rail.viewport_rect = [VIEW[0], rect(n)[1] - 10.0, VIEW[2], VIEW[3]];
        look_once(s);
        load(s);
        for _ in 0..5 { look_once(s); land(s, 1); }
        s.page_cards.cards.keys().map(|key| key[5..].parse().unwrap()).collect::<Vec<usize>>()
    };
    for n in 0..3 { show(&mut s, n); }
    assert_eq!(show(&mut s, 3), [0, 1, 2, 3], "one in sight, three that are not");
    let kept = running(&s);
    assert_eq!(show(&mut s, 0), [0, 1, 2, 3]);
    assert_eq!(running(&s), kept, "the first is the same page still");
    assert_eq!(show(&mut s, 4), [0, 2, 3, 4], "the one unused the longest goes, not the one opened first");
}

#[test]
fn a_page_covered_for_a_while_rests_behind_its_picture() {
    let (_t, mut s) = loaded("still-rest");
    s.palette_open = true;
    draw(&s);
    look_once(&mut s);
    assert_eq!(land(&mut s, 2), 1);
    frames(&mut s);
    assert!(view(&s).is_none() && !hidden(&s), "a menu open for a moment does not stop it");
    let mut tx = Tx::default();
    let (_, wait) = look(&mut s, 0.0);
    assert_eq!(wait, Some(page_still::REST_AFTER), "looked at again then, though nothing else happens");
    CLOCK.set(page_still::REST_AFTER);
    poll(&mut s, &mut tx);
    assert!(hidden(&s));
    assert_eq!(look(&mut s, page_still::REST_AFTER).1, None, "and no more after that");
    // Made narrower meanwhile: it is woken for a picture that fits, then rests again.
    let narrow = [RECT[0], RECT[1], 500.0, RECT[3]];
    s.page_cards.rects.insert(KEY.into(), narrow);
    look_once(&mut s);
    assert_eq!((hidden(&s), land(&mut s, 3)), (false, 1));
    look_once(&mut s);
    assert!(hidden(&s));
    s.palette_open = false;
    draw(&s);
    assert_eq!(view(&s), Some(narrow), "back in the build that closes it");
}

#[test]
fn the_window_takes_and_draws_the_pictures() {
    let ui = include_str!("page_card_ui.rs");
    assert!(ui.contains("crate::browser_mac::picture_card(one.tab, one.number, one.held, wake);"));
    assert!(ui.contains("for one in takes { take(s, one); }"));
    assert!(ui.contains("    if to_look_at(s, now) { tx.wake_after(Duration::ZERO); }"));
    let mac = include_str!("../browser_mac.rs");
    // A page with no place is hidden, and one that reads a file is followed.
    assert!(mac.contains("Some(place)=>place.is_some()") && mac.contains("frame.setHidden(!visible);") && mac.contains("p.view.setHidden(!visible);"));
    assert!(mac.contains("h.page_reads(self.ivars().id, mount, &address);\n                h.read_preview(self.ivars().id, mount, &address)"));
    // Only a page in a card answers for its process; WebKit goes on seeing to every other view's by itself.
    assert!(mac.contains("(self.ivars().in_card || selector != sel!(webViewWebContentProcessDidTerminate:))"));
    assert!(mac.contains("host.mount_matches(self.ivars().id, self.ivars().mount.as_deref()) && host.page_ended(self.ivars().id)"));
    assert!(mac.contains("card::picture(page.as_deref(), move |taken|"));
    assert!(mac.contains(r#"if value["kind"] == "scrolled" { host.page_scrolled(self.ivars().id); }"#));
    assert!(include_str!("../browser_wheel.js").contains("handler.postMessage(JSON.stringify({ kind: 'scrolled' }))"));
    // In memory only.
    let card = include_str!("../page_card_mac.rs");
    for word in ["fs::", "File", "writeTo", "Representation"] {
        assert!(!card.contains(word), "{word}");
    }
    // What `over` looks for is what the menus are called.
    for (key, drawn) in [
        ("model-picker", include_str!("thread_view.rs")),
        ("mode-menu", include_str!("thread_view.rs")),
        ("plus-attach", include_str!("thread_view.rs")),
        ("plus-folder", include_str!("thread_view.rs")),
        ("plus-attach-words", include_str!("thread_view.rs")),
        ("plus-folder-words", include_str!("thread_view.rs")),
        ("folder-menu", include_str!("reference_chips.rs")),
        ("compare-mode-menu", include_str!("compare_view.rs")),
        ("model-chip-card", include_str!("agent_card_ui.rs")),
        ("context-ring-menu", include_str!("runtime_commands_ui.rs")),
        ("rail-flyout", include_str!("rail.rs")),
        ("prompt-rail-tip", include_str!("prompt_rail.rs")),
    ] {
        let named = format!("\"{key}\"");
        assert!(drawn.contains(&named), "{key} is drawn");
        assert!(ui.contains(&named), "{key} is looked for");
    }
    // A row's menu and a project's are called by their own names: both sides ask the menu which it is.
    assert!(ui.contains("let menu = crate::context_menu::panel_key(s);") && ui.contains("&[menu.as_str()]"));
    assert!(include_str!("context_menu.rs").contains("col().key(panel_key(s)).role(\"menu\")"));
    let voice = include_str!("voice_panel.rs");
    for key in ["voice-consent", "voice-note"] {
        assert!(voice.contains(&format!(".key(\"{key}\")")), "{key}");
    }
}

#[test]
fn a_page_zoomed_with_the_window_is_pictured_again() {
    let (_t, mut s) = loaded("still-zoom");
    s.palette_open = true;
    draw(&s);
    look_once(&mut s);
    look_once(&mut s);
    assert_eq!(land(&mut s, 2), 1);
    frames(&mut s);
    assert_eq!(view(&s), None);
    look_once(&mut s);
    assert_eq!(land(&mut s, 9), 0, "nothing changed");
    // Its card takes the same room in the layout, but the page in it was laid out for a window shown larger.
    crate::invariants::lock(s.page_cards.host.as_ref().unwrap()).zoom = 2.0;
    CLOCK.set(page_still::AGAIN);
    look_once(&mut s);
    assert_eq!((land(&mut s, 3), view(&s)), (1, None));
    look_once(&mut s);
    assert_eq!((land(&mut s, 9), picture(&s)), (0, 3), "once");
}

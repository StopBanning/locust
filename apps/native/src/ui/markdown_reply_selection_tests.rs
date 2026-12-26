//! Pointer and clipboard coverage through the drawn conversation, not a detached Markdown widget.

use super::*;

const PROSE: &str = "The total now keeps the original price.";
const CODE: &str = "const total = items.reduce((sum, item) => sum + item.price, 0);";

fn reply_text(rt: &rune::Runtime<State>, starts: &str) -> rune::ElementInfo {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.path.contains("/messages/")
            && e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
        .unwrap_or_else(|| panic!("no thread reply starting with {starts:?}"))
}

fn frame(rt: &mut rune::Runtime<State>) {
    rt.frame(1.0 / 60.0);
}

fn drag_held(rt: &mut rune::Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_down(from.0, from.1);
    frame(rt);
    rt.pointer_move(to.0, to.1);
    frame(rt);
}

fn release(rt: &mut rune::Runtime<State>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    frame(rt);
}

// case: Job 84 reply-code drag; Thread.tsx:335–337 renders reply prose and code as text;
// SelectionAsk.tsx:29–42,62–65 reads the browser's selection within one reply after release.
#[test]
fn a_markdown_reply_can_be_selected_and_copied_including_its_code() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let mut s = State::default();
            crate::scenes::reply_code_scene(&mut s);
            s.appearance = Some(dark);
            s.browser.initialized = true;
            let _families = rune::text::with_families("Figtree", "Geist Mono");
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            fonts.set_font_smoothing(smoothing);
            let mut rt = rune::Runtime::with_text(
                s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0), fonts,
            );
            let board = rune::clipboard::memory();
            rt.use_clipboard(&board);
            for _ in 0..20 { frame(&mut rt); }

            let [px, py, pw, ph] = reply_text(&rt, PROSE).rect;
            let prose_start = (px + 1.0, py + ph / 2.0);
            let prose_end = (px + pw - 1.0, py + ph / 2.0);
            drag_held(&mut rt, prose_start, prose_end);
            assert_eq!(reply_text(&rt, PROSE).selected.as_deref(), Some(PROSE), "prose is highlighted while dragging");
            assert!(rt.find("selection-ask").is_none(), "the selection is not final while dragging");
            release(&mut rt, prose_end);
            assert!(rt.find("selection-ask").is_some(), "the selection is a part of one reply");

            let [cx, cy, cw, ch] = reply_text(&rt, CODE).rect;
            let first_line_y = cy + ch / 4.0;
            let code_end = (cx + cw - 1.0, first_line_y);
            drag_held(&mut rt, (cx + 1.0, first_line_y), code_end);
            assert_eq!(reply_text(&rt, CODE).selected.as_deref(), Some(CODE), "only the dragged code line is highlighted");
            release(&mut rt, code_end);
            rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: rune::Mods { cmd: true, logo: true, ..Default::default() } });
            frame(&mut rt);
            assert_eq!(board.text().map(|t| t.to_string()).as_deref(), Some(CODE), "Cmd+C copies the selected code, without its fence");

            // Browser selection spans rendered blocks within the same reply.
            drag_held(&mut rt, prose_start, code_end);
            release(&mut rt, code_end);
            assert_eq!(reply_text(&rt, PROSE).selected.as_deref(), Some(PROSE));
            assert_eq!(reply_text(&rt, CODE).selected.as_deref(), Some(CODE));
            rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: rune::Mods { cmd: true, logo: true, ..Default::default() } });
            frame(&mut rt);
            let copied = board.text().expect("the selected blocks were copied");
            assert_eq!(copied.lines().filter(|line| !line.is_empty()).collect::<Vec<_>>(), [PROSE, CODE]);
            for _ in 0..60 { frame(&mut rt); }
            assert!(!rt.frame(1.0 / 60.0), "a released selection doesn't request another animation frame");
        }
    }
}

#[inline(never)]
fn job206_ask_state() -> Box<State> {
    let mut s = Box::new(State::default());
    crate::scenes::reply_code_scene(&mut s);
    s.browser.initialized = true;
    s.draft.replace_text("Keep these drafted words");
    // Extend this real reply so a wheel or scroll request moves the selected
    // line. Keep the first line intact for the same drag as the existing test.
    if let ledger::Item::Assistant { text, .. } = &mut s.ledger.as_mut().unwrap().items[1] {
        for i in 0..36 { text.push_str(&format!("\n\nAnother line of the answer, paragraph {i}.")); }
    }
    s
}

// Keep the large State construction and Runtime construction in separate
// frames. In particular the nested-scroller witness must not mount a first
// Runtime only to move its state into a second one on the test stack.
#[inline(never)]
fn job206_mount_ask(state: Box<State>, view: fn(&State, &mut Cx<State>) -> El) -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(*state, view, (1215., 800.), rune::Env::new(true, 1.)))
}

#[inline(never)]
fn job206_ask_window() -> Box<rune::Runtime<State>> {
    let mut rt = job206_mount_ask(job206_ask_state(), crate::view);
    rt.on_key = Some(crate::on_key);
    for _ in 0..20 { frame(&mut rt); }
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0., 0.));
    for _ in 0..10 { frame(&mut rt); }
    rt
}

fn job206_show_selection(rt: &mut rune::Runtime<State>) {
    let [x,y,w,h] = reply_text(rt, PROSE).rect;
    let mid = y + h/2.;
    drag_held(rt, (x+1., mid), (x+w-1., mid));
    release(rt, (x+w-1.,mid));
    for _ in 0..6 { frame(rt); }
    assert_eq!(reply_text(rt, PROSE).selected.as_deref(), Some(PROSE));
    assert!(rt.find("selection-ask").is_some(), "the actual selection offers Ask");
}

// SelectionAsk.tsx:66–74 (3f8b2e0b2): scrolling dismisses the offer.
// A tap or click on a stale offer must not insert old words after the scroll.
#[test]
fn job206_a_scroll_hides_ask_without_changing_the_draft() {
    let mut rt = job206_ask_window();
    job206_show_selection(&mut rt);
    let before = reply_text(&rt, PROSE).rect[1];
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("messages")).unwrap().rect;
    rt.wheel(x + w / 2.0, y + h / 2.0, -160.0);
    for _ in 0..20 { frame(&mut rt); }
    let after = reply_text(&rt, PROSE).rect[1];
    assert!(before - after > 80., "the selected reply really scrolled ({before} to {after})");
    assert!(rt.find("selection-ask").is_none(), "scroll dismisses Ask");
    assert_eq!(rt.state.draft.text, "Keep these drafted words");
}

// An enclosing scroller translates the whole transcript without changing the
// selected reply's position inside its own scroller.
#[test]
fn job226_scrolling_another_viewport_does_not_dismiss_the_thread_offer() {
    fn view(s: &State, cx: &mut Cx<State>) -> El {
        col().w_full().h_full().key("outer-scroll").scroll(ScrollSpec { stick_bottom: false })
            .child(el().h(64.0).w_full().key("outer-row"))
            .child(col().w_full().h(800.0).child(crate::view(s, cx)))
            .child(el().h(160.0).w_full())
    }
    let mut rt = job206_mount_ask(job206_ask_state(), view);
    for _ in 0..20 { frame(&mut rt); }
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0., 0.));
    for _ in 0..10 { frame(&mut rt); }
    job206_show_selection(&mut rt);
    let position = |rt: &rune::Runtime<State>| {
        let y = reply_text(rt, PROSE).rect[1];
        let viewport = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("messages")).unwrap().rect[1];
        (y, viewport)
    };
    let before = position(&rt);
    let (x, y) = rt.find("outer-row").unwrap();
    rt.wheel(x, y, -40.0);
    for _ in 0..20 { frame(&mut rt); }
    let after = position(&rt);
    assert!(before.1 - after.1 > 10., "the other scroller really moved the transcript");
    assert!(((before.0-before.1) - (after.0-after.1)).abs() < 1., "the reply did not scroll inside its transcript");
    assert!(rt.find("selection-ask").is_some(), "the offer belongs to the transcript, not the scroller around it");
    assert_eq!(rt.state.draft.text, "Keep these drafted words");
}

// SelectionAsk.tsx:74: a resize also dismisses, even without scrolling.
#[test]
fn job206_a_resize_hides_ask_in_the_real_thread() {
    let mut rt = job206_ask_window();
    job206_show_selection(&mut rt);
    let before = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("messages")).unwrap().rect;
    rt.set_viewport((1215., 860.), 1.);
    for _ in 0..20 { frame(&mut rt); }
    let after = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("messages")).unwrap().rect;
    assert!(after[3]-before[3] > 40., "the thread viewport resized");
    assert!(rt.find("selection-ask").is_none(), "resize dismisses Ask");
    assert_eq!(rt.state.draft.text, "Keep these drafted words");
}

// SelectionAsk.tsx:67–70: Escape puts the Ask away, not the draft.
#[test]
fn job206_escape_hides_ask_without_erasing_the_composer() {
    let mut rt = job206_ask_window();
    job206_show_selection(&mut rt);
    rt.key(Key::Escape.into());
    for _ in 0..20 { frame(&mut rt); }
    assert!(rt.find("selection-ask").is_none(), "Escape dismisses Ask");
    assert_eq!(rt.state.draft.text, "Keep these drafted words");
}

/// The offer is measured where its reply stands, so choosing words in another place starts that measure again.
#[test]
fn choosing_other_words_after_the_reply_moved_still_offers_ask() {
    let mut rt = job206_ask_window();
    job206_show_selection(&mut rt);
    // Selecting again while the first offer stands, with the reply a little lower than where that one was measured.
    rt.update(|s, _| s.selection_ask_rect = s.selection_ask_rect.map(|[x, y, w, h]| [x, y - 40.0, w, h]));
    rt.update(|s, _| s.selection_ask = None);
    frame(&mut rt);
    job206_show_selection(&mut rt);
}

/// A press lands on what was drawn: when other words were chosen since, the old button quotes nothing.
#[test]
fn an_ask_button_drawn_for_other_words_quotes_nothing() {
    for stale in [true, false] {
        let mut rt = job206_ask_window();
        job206_show_selection(&mut rt);
        let (x, y) = rt.find("selection-ask").unwrap();
        if stale { rt.state.selection_ask.as_mut().unwrap().text = "words chosen since".into(); }
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frame(&mut rt);
        assert_eq!(rt.state.draft.text == "Keep these drafted words", stale, "{}", rt.state.draft.text);
    }
}

// SelectionAsk.tsx:62–74: a Shift key selection, just like a released drag,
// offers the actual selected words. Pressing Ask quotes them once.
#[test]
fn job207_shift_arrows_offer_the_keyboard_selected_words_once() {
    let mut rt = job206_ask_window();
    let [x, y, _, h] = reply_text(&rt, PROSE).rect;
    let at = (x + 1., y + h / 2.);
    rt.pointer_down(at.0, at.1);
    release(&mut rt, at);
    for _ in 0..3 {
        rt.key(rune::KeyEvent { key: rune::Key::Right, mods: rune::Mods { shift: true, ..Default::default() } });
        frame(&mut rt);
    }
    assert_eq!(reply_text(&rt, PROSE).selected.as_deref(), Some("The"));
    let (x, y) = rt.find("selection-ask").expect("the keyboard selection offers Ask");
    rt.pointer_down(x, y);
    frame(&mut rt);
    rt.pointer_up(x, y);
    for _ in 0..10 { frame(&mut rt); }
    assert_eq!(rt.state.draft.text, "> The\n\nKeep these drafted words");
    assert!(rt.find("selection-ask").is_none());
}

/// The button offered for selected words takes the next Tab, once: Tab again goes on, and Shift+Tab never lands on it.
#[test]
fn tab_reaches_a_selections_button_once_and_shift_tab_passes_it() {
    fn view(_: &(), _: &mut rune::Cx<()>) -> El {
        let button = |key: &'static str| el().key(key).size(80., 24.).role("button").focusable(true).on_press(|_: &mut ()| {});
        col().w_full().h_full().padding(10.).gap(10.)
            .child(text("some words to select").key("words").font(crate::look::type_::BODY).selectable(true))
            .child(button("before"))
            .child(button("offered").keeps_text_selection().selection_action())
            .child(button("after"))
    }
    let selected = || {
        let mut rt = rune::Runtime::new((), view, (400., 300.), rune::Env::new(true, 1.));
        rt.frame(0.);
        let [x, y, _, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("words")).unwrap().rect;
        rt.pointer_down(x + 1., y + h / 2.);
        rt.frame(0.016);
        rt.pointer_move(x + 60., y + h / 2.);
        rt.frame(0.016);
        rt.pointer_up(x + 60., y + h / 2.);
        rt.frame(0.016);
        assert!(rt.selected_text().is_some());
        rt
    };
    let tab = |rt: &mut rune::Runtime<()>, shift| {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { shift, ..Default::default() } });
        rt.frame(0.016);
        rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
    };
    let mut rt = selected();
    assert_eq!(tab(&mut rt, false).as_deref(), Some("offered"));
    assert_eq!(tab(&mut rt, false).as_deref(), Some("after"), "it does not hold the keyboard");
    assert_ne!(tab(&mut selected(), true).as_deref(), Some("offered"), "backwards is ordinary navigation");
}

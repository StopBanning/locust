//! A LONG LIST IS DRAWN AS FAR AS IT IS READ (`renderer/src/a-long-list-is-drawn-as-far-as-it-is-read.test.tsx`):
//! the sidebar draws one page (`LIST_PAGE = 80`) of ungrouped conversations newest first, says how many more there are
//! (and pressing that button draws another page), always draws far enough to hold the one open, and draws the whole
//! list with no footer when it fits in a page.
use super::*;
use rune::{Env, Runtime};

fn make_rows(count: usize) -> Vec<ConversationRow> {
    let base = chrono::DateTime::parse_from_rfc3339("2026-10-15T00:00:00Z").unwrap();
    (0..count)
        .map(|index| {
            let at = base - chrono::Duration::minutes(index as i64);
            ConversationRow {
                id: format!("m_{index}"),
                title: format!("Conversation {index}"),
                teammate: "Wren".into(),
                started_by: "native".into(),
                state: "completed".into(),
                updated: at.to_rfc3339(),
            }
        })
        .collect()
}

fn draw(count: usize, selected_mission_id: Option<&str>) -> Runtime<State> {
    draw_at(count, selected_mission_id, (280.0, 6000.0), true, rune::text::FontSmoothing::Off)
}

fn draw_at(count: usize, selected_mission_id: Option<&str>, size: (f32, f32), dark: bool, smoothing: rune::text::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.teammates.push(Teammate {
        id: "tm_wren".into(),
        name: "Wren".into(),
        role: "Custom".into(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    });
    if let Some(id) = selected_mission_id {
        let mut conv = Conversation::default();
        conv.conversation_id = Some(id.to_owned());
        s.conversations.insert("tm_wren".into(), conv);
    }
    s.recent = make_rows(count);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    s.appearance = Some(dark);
    let mut rt = Runtime::with_text(s, |s, _| sidebar(s, &Palette::new(s.appearance.unwrap_or(true))), size, Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn drawn_row_count(rt: &Runtime<State>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("recent-m_")))
        .count()
}

fn words(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn draws_one_page_newest_first_and_says_how_many_more_there_are() {
    // case: draws one page, newest first, and says how many more there are
    assert_eq!(LIST_PAGE, 80);
    let mut rt = draw(300, None);
    assert_eq!(drawn_row_count(&rt), 80);
    let said = words(&rt);
    assert!(said.contains("Conversation 0"), "{said}");
    assert!(!said.contains("Conversation 80"), "row at LIST_PAGE must not be drawn yet");
    assert!(said.contains("220 more conversations"), "{said}");

    // Pressing the footer button draws the next page.
    let (x, y) = rt.find("sidebar-list-more").expect("N more conversations button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(drawn_row_count(&rt), 160);
    let after = words(&rt);
    assert!(after.contains("Conversation 80"), "second page should now be drawn");
    assert!(after.contains("140 more conversations"), "{after}");
}

#[test]
fn always_draws_far_enough_to_hold_the_one_open() {
    // case: always draws far enough to hold the one open
    let rt = draw(300, Some("m_200"));
    assert_eq!(drawn_row_count(&rt), 201);
    let said = words(&rt);
    assert!(said.contains("Conversation 200"), "{said}");
    assert!(said.contains("99 more conversations"), "{said}");

    // Singular when exactly one remains.
    let rt_one = draw(300, Some("m_298"));
    assert_eq!(drawn_row_count(&rt_one), 299);
    let one_said = words(&rt_one);
    assert!(one_said.contains("1 more conversation"), "{one_said}");
    assert!(!one_said.contains("1 more conversations"), "{one_said}");
}

#[test]
fn is_drawn_whole_when_it_fits_in_a_page_with_nothing_more_to_say() {
    // case: is drawn whole when it fits in a page, with nothing more to say
    let rt = draw(12, None);
    assert_eq!(drawn_row_count(&rt), 12);
    assert!(rt.find("sidebar-list-more").is_none());
    let said = words(&rt);
    assert!(!said.contains("more conversation"), "{said}");
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
}

fn advance_layout(rt: &mut Runtime<State>) {
    for _ in 0..12 { rt.frame(0.016); }
}

#[test]
fn a_page_loads_before_the_more_button_shows_at_the_sidebar_margin() {
    // case: ListWindow.tsx:23,26–28,43–51 loads another page at a 600px scrollbar root margin.
    let mut rt = draw_at(300, None, (280.0, 800.0), true, rune::text::FontSmoothing::Off);
    rt.set_system_scroll_bars(rune::ScrollBars::Always);
    advance_layout(&mut rt);
    let view = element(&rt, "team-list").rect;
    let button = element(&rt, "sidebar-list-more").rect;
    let bottom = view[1] + view[3];
    let offset = button[1] - bottom;
    assert!(offset > 620.0, "fixture's first page must be more than 600px below the view");

    rt.update(|_, tx| tx.scroll_to_instant("team-list", 0.0, offset - 610.0));
    advance_layout(&mut rt);
    assert_eq!(drawn_row_count(&rt), 80, "610px away: page must not load yet");
    rt.update(|_, tx| tx.scroll_to_instant("team-list", 0.0, offset - 590.0));
    advance_layout(&mut rt);
    assert_eq!(drawn_row_count(&rt), 160, "590px away: page must load before it shows");
    assert_eq!(element(&rt, "sidebar-list-more").label.as_deref(), Some("140 more conversations"));
    advance_layout(&mut rt);
    assert_eq!(drawn_row_count(&rt), 160, "only the page that crossed the margin was loaded");
}

#[test]
fn more_is_a_quiet_row_with_its_words_under_the_titles() {
    // case: shell.css:383–389,20505–20526 at 3f8b2e0b2, the list-more row footprint and hover.
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let prop = |rule: &str, name: &str| -> String {
        let start = format!("\n{rule} {{");
        let (_, body) = css.split_once(&start).unwrap();
        let prefix = format!("{name}:");
        body.split_once('}').unwrap().0.split(';')
            .find_map(|d| d.trim().strip_prefix(&prefix).map(str::trim)).unwrap().to_owned()
    };
    let px = |value: &str| value.strip_suffix("px").unwrap().parse::<f32>().unwrap();
    let token = |value: &str| value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap().to_owned();
    let ht = px(&prop(".lc-listmore", "height"));
    let padding = prop(".lc-listmore", "padding");
    let left = px(padding.split_whitespace().last().unwrap());
    let radius = token(&prop(".lc-listmore", "border-radius"));
    let radius_declaration = format!("--lc-{radius}:");
    let radius_px = px(tokens.split_once(&radius_declaration).unwrap().1.split(';').next().unwrap().trim());
    let rest_ink = token(&prop(".lc-listmore", "color"));
    let hover_ink = token(&prop(".lc-listmore:hover", "color"));
    let hover_fill = token(&prop(".lc-listmore:hover", "background"));
    let caption = token(&prop(".lc-row__meta", "font-size"));
    let caption_px = px(tokens.split_once(&format!("--lc-{caption}:")).unwrap().1.split(';').next().unwrap().trim());
    let leading = token(&prop("body", "line-height"));
    let leading = tokens.split_once(&format!("--lc-{leading}:")).unwrap().1.split(';').next().unwrap()
        .trim().parse::<f32>().unwrap();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [false, true] {
        for smoothing in [rune::text::FontSmoothing::Off, rune::text::FontSmoothing::On] {
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            fonts.set_font_smoothing(smoothing);
            let l = crate::look::controls::Look::new(dark);
            // Draw the same production footer without a scroll observer so it remains
            // visible through hover, like Electron's button without IntersectionObserver.
            let mut rt = Runtime::with_text(State::default(), |_, cx| {
                col().w_full().child(list_more_button(&crate::look::controls::Look::new(cx.system_dark()), 220, LIST_PAGE))
            }, (280.0, 800.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let button = element(&rt, "sidebar-list-more");
            let words = element(&rt, "sidebar-list-more-text");
            assert_eq!(button.rect[3], ht, "the footer has the Electron row's height");
            assert_eq!(words.rect[0] - button.rect[0], left, "words align with conversation titles");
            assert_eq!(button.radius, radius_px);
            assert!((words.rect[3] - caption_px * leading).abs() <= 1.0,
                "caption uses inherited leading: {:?} vs {}", words.rect, caption_px * leading);
            assert_eq!(button.fill.a, 0.0);
            assert_eq!(words.text_color, Some(l.c(&rest_ink)));
            assert!(button.focusable);
            rt.pointer_move(button.rect[0] + 5.0, button.rect[1] + button.rect[3] / 2.0);
            advance_layout(&mut rt);
            let hovered = element(&rt, "sidebar-list-more");
            let words = element(&rt, "sidebar-list-more-text");
            let wash = l.c(&hover_fill).premul(1.0);
            assert!(rt.instances.iter().any(|i| i.params[1] != rune::render::KIND_GLYPH
                && i.rect.iter().zip(hovered.rect).all(|(a, b)| (a - b).abs() < 0.75)
                && i.fill.iter().zip(wash).all(|(a, b)| (a - b).abs() < 0.004)),
                "hover paints the wash at the button, hover: {}", hovered.hover);
            // Group colour is resolved in paint rather than ElementInfo's own text colour.
            let ink = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= words.rect[0] - 0.5 && i.rect[0] < words.rect[0] + words.rect[2])
                .expect("a glyph on the painted button").fill;
            let expected = l.c(&hover_ink).premul(1.0);
            assert!(ink.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.004),
                "hover brightens the words: {ink:?} vs {expected:?}");
        }
    }
}

// case: ListWindow.tsx:35–54. The More button also works without an intersection observation.
#[test]
fn a_manual_more_press_pages_when_there_is_no_scroll_observer() {
    let mut rt = Runtime::new(State::default(), |s, cx| {
        let budget = s.sidebar_list_budget.max(LIST_PAGE);
        let look = crate::look::controls::Look::new(cx.system_dark());
        col().w_full().child(list_more_button(&look, 300 - budget, budget))
    }, (280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert_eq!(rt.state.sidebar_list_budget.max(LIST_PAGE), LIST_PAGE, "no observer queued a page");
    let start = element(&rt, "sidebar-list-more");
    assert_eq!(start.label.as_deref(), Some("220 more conversations"));
    let (x, y) = rt.find("sidebar-list-more").expect("manual More");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.sidebar_list_budget, 2 * LIST_PAGE, "one manual press gets one page");
    assert_eq!(element(&rt, "sidebar-list-more").label.as_deref(), Some("140 more conversations"));
}


// case: ListWindow.tsx:39–51 observes on layout/scroll changes without polling at rest.
#[test]
fn the_paging_observer_asks_for_no_frames_once_the_next_button_is_offscreen() {
    let mut rt = Runtime::new(State::default(), |s, _| {
        let budget = s.sidebar_list_budget.max(LIST_PAGE);
        let look = crate::look::controls::Look::new(true);
        // Isolate the real button and its scroll geometry from the sidebar's live thumb and faces.
        // Page one is within the margin; later pages fall beyond it.
        col().w_full().h_full().child(col().key("team-list").w_full().h(700.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().child(el().h(if budget == LIST_PAGE { 1290.0 } else { 1600.0 }))
                .child(list_more_button(&look, 300 - budget, budget))))
    }, (280.0, 800.0), Env::new(true, 1.0));
    // This probe is for the observer, not the scroll engine easing the moved control.
    // Reduced Motion lands the geometry, so a lingering frame would come from polling the list.
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert_eq!(rt.state.sidebar_list_budget.max(LIST_PAGE), LIST_PAGE);
    advance_layout(&mut rt);
    assert_eq!(rt.state.sidebar_list_budget, LIST_PAGE * 2, "the observed page is mounted");
    assert!(!rt.frame(0.016), "the paging observer asks for no new frame at rest; rect {:?}, budget {}",
        element(&rt, "sidebar-list-more").rect, rt.state.sidebar_list_budget);
    assert!(rt.wake_deadline().is_none(), "paging does not schedule a poll");
}

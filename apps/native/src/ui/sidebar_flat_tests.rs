//! THE FLAT SIDEBAR, AS IT IS WRITTEN (`main/the-flat-sidebar-is-written-down.test.ts`): one-line conversation rows
//! whose marks all take the owner's face footprint, the roster as one capped row of faces (+N, Team at the end) in the
//! wide sidebar only, one sentence and one Clear for the face filter and the search together, and a way in for
//! Conversations, Rooms, Routines, Settings and the roster. Electron reads its stylesheet; these draw the sidebar and
//! measure it. The title cases ("the title is cut by the column") are core's `ledger::mission_title_tests`.
use super::*;
use rune::{Env, Runtime};

/// Drawn at the sidebar's own width, as the window gives it (the root takes the whole viewport).
const SIDEBAR_W: f32 = crate::window_glass::SIDEBAR_WIDTH;

fn mate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: name.into(),
        role: "Custom".into(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

fn conv(id: &str, title: &str, teammate: &str, minutes_ago: i64) -> ConversationRow {
    let at = chrono::DateTime::parse_from_rfc3339("2026-11-20T12:00:00Z").unwrap() - chrono::Duration::minutes(minutes_ago);
    ConversationRow {
        id: id.into(),
        title: title.into(),
        teammate: teammate.into(),
        started_by: "native".into(),
        state: "completed".into(),
        updated: at.to_rfc3339(),
    }
}

/// A team of `n` named t0..t(n-1), made in that order.
fn team(n: usize) -> Vec<Teammate> {
    (0..n).map(|i| mate(&format!("tm_{i}"), &format!("T{i}"))).collect()
}

fn state(teammates: Vec<Teammate>, recent: Vec<ConversationRow>) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates = teammates;
    s.recent = recent;
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (SIDEBAR_W, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The whole window, wide or compact as asked.
fn window(mut s: State, layout: &str) -> Runtime<State> {
    s.layout_pref = layout.into();
    let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn layout(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    layout(rt, key).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn keys_starting(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    let mut found: Vec<(f32, f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.filter(|k| k.starts_with(prefix)).map(|k| (e.rect[0], e.rect[1], k)))
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    found.dedup_by(|a, b| a.2 == b.2);
    found.into_iter().map(|(_, _, k)| k).collect()
}

/// The faces in the strip, left to right.
fn strip_faces(rt: &Runtime<State>) -> Vec<String> {
    let strip = rect(rt, "sidebar-faces");
    let mut faces: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key?;
            let id = key.strip_prefix("teammate-")?.to_owned();
            (e.rect[1] >= strip[1] && e.rect[1] < strip[1] + strip[3]).then_some((e.rect[0], id))
        })
        .collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    faces.into_iter().map(|(_, id)| id).collect()
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

const LONG: &str = "Go through every file under apps/native/src/ui and tell me which of them still draws the old two-line conversation row, then fix each";

// --- the conversation row ---------------------------------------------------------------------------------------

#[test]
fn lets_only_the_title_give_so_nothing_is_pushed_off_the_edge() {
    // case: lets only the title give, so nothing is pushed off the edge
    let mut s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_long", LONG, "Wren", 0)]);
    // See where the actions will sit without asking the title to reserve a strip.
    let mut open = Conversation::default();
    open.conversation_id = Some("m_long".into());
    s.conversations.insert("tm_wren".into(), open);
    let rt = draw(s);
    let row = rect(&rt, "recent-m_long");
    let title = rect(&rt, "conversation-title-m_long");
    let menu = rect(&rt, "org-menu-open-m_long");
    assert!(menu[0] + menu[2] <= row[0] + row[2] + 0.5, "the actions stay inside the row: {menu:?} in {row:?}");
    assert!(row[0] + row[2] <= SIDEBAR_W, "the row stays inside the column: {row:?}");
    // No strip held for the actions: they float 4 from the row's end over its last points, as
    // `.lc-teammate__missionmenu { position: absolute; right: 4px }` does, and the title runs to 6 from its end.
    assert!((menu[0] + menu[2] - (row[0] + row[2] - 4.0)).abs() < 0.5, "the actions float at the row's end: {menu:?} in {row:?}");
    assert!(title[0] + title[2] <= row[0] + row[2] - 6.0 + 0.5, "the title stops 6 from the row's end: {title:?} in {row:?}");
    // 130 characters would take some 900 points at 14: held inside its row, it is cut, whatever the column's width.
    assert!(title[2] < row[2], "the title is cut, not drawn at its full length: {title:?} in {row:?}");
}

#[test]
fn is_one_line_never_two() {
    // case: is one line, never two
    let s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_long", LONG, "Wren", 0), conv("m_short", "Hi", "Wren", 1)]);
    let rt = draw(s);
    for key in ["recent-m_long", "recent-m_short"] {
        assert_eq!(rect(&rt, key)[3], 32.0, "{key} is `.lc-conv`'s 32 high");
    }
    // No second line: nothing under the title says who or when (the old subtitle "Wren · native · …").
    assert!(!texts(&rt).iter().any(|t| t.contains(" · native")), "{:?}", texts(&rt));
}

#[test]
fn keeps_the_unowned_row_aligned_with_every_other_one() {
    // case: keeps the unowned row aligned with every other one
    let s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_owned", "Owned", "Wren", 0), conv("m_nobody", "Nobody's", "", 1)]);
    let rt = draw(s);
    let nobody = rect(&rt, "conversation-nobody-m_nobody");
    assert_eq!(nobody[2], 16.0, "`.lc-conv__nobody` is 16 wide");
    assert_eq!(rect(&rt, "conversation-title-m_nobody")[0], rect(&rt, "conversation-title-m_owned")[0]);
}

#[test]
fn gives_every_rows_mark_the_owners_face_footprint_whatever_size_the_face_is() {
    // case: gives every row's mark the owner's face footprint, whatever size the face is (0.561)
    let mut s = state(
        vec![mate("tm_wren", "Wren")],
        vec![conv("m_owned", "Owned", "Wren", 0), conv("m_model", "A model's", "", 1), conv("m_nobody", "Nobody's", "", 2)],
    );
    s.ledger_summaries.insert("m_model".into(), locust_core::ledger::Summary {
        mission_id: "m_model".into(),
        runtime: "claude".into(),
        model: "opus".into(),
        ..Default::default()
    });
    let rt = draw(s);
    // `BOT_SIZE.conversationOwner` is 20 (botSizes.ts), more than the nobody box's 16.
    assert_eq!(rect(&rt, "conversation-owner-m_owned")[2], 20.0);
    assert_eq!(rect(&rt, "conversation-runtime-m_model")[2], 20.0);
    let nobody = rect(&rt, "conversation-nobody-m_nobody");
    let owned_mark = rect(&rt, "conversation-owner-m_owned");
    assert_eq!(nobody[0] - owned_mark[0], 2.0, "16 wide and 2 either side make the face's 20");
    let x = rect(&rt, "conversation-title-m_owned")[0];
    for id in ["m_model", "m_nobody"] {
        assert_eq!(rect(&rt, &format!("conversation-title-{id}"))[0], x, "{id}'s title starts where the owned one's does");
    }
}

// --- the roster is one row, and the rail is left alone -------------------------------------------------------------

#[test]
fn draws_the_faces_only_in_the_wide_sidebar() {
    // case: draws the faces only in the wide sidebar
    let wide = window(state(team(3), vec![]), "wide");
    assert_eq!(strip_faces(&wide).len(), 3);
    let compact = window(state(team(3), vec![]), "compact");
    assert!(layout(&compact, "sidebar-faces").is_none(), "the rail draws no faces strip");
    assert_eq!(keys_starting(&compact, "rail-tm_").len(), 3, "the rail draws its own faces instead");
    // And none at all with no team (`teammates.length > 0`).
    assert!(layout(&draw(state(vec![], vec![])), "sidebar-faces").is_none());
}

#[test]
fn keeps_the_way_to_the_full_roster_in_a_fixed_place() {
    // case: keeps the way to the full roster in a fixed place
    let at = |n: usize| rect(&draw(state(team(n), vec![])), "sidebar-faces-team");
    let one = at(1);
    for n in [3, 5, 12] {
        let team_at = at(n);
        assert_eq!((team_at[0], team_at[1]), (one[0], one[1]), "Team does not move with {n} teammates");
    }
    // At the row's end (`margin-left: auto`), inside the column: the strip's padding is `var(--lc-space-3)`, 6
    // (shell.css `.lc-faces`, :20109 at 3f8b2e0b2; it was 10 here before the 30 Nov port).
    let strip = rect(&draw(state(team(1), vec![])), "sidebar-faces");
    assert!((one[0] + one[2] - (strip[0] + strip[2] - 6.0)).abs() < 0.5, "Team ends at the strip's padding: {one:?} {strip:?}");
}

/// Wren owns two conversations, Sable one; one of Wren's and Sable's say "parser".
fn filtered(face: Option<&str>, query: &str) -> Runtime<State> {
    let mut s = state(
        vec![mate("tm_wren", "Wren"), mate("tm_sable", "Sable")],
        vec![conv("m_w1", "Fix the parser", "Wren", 0), conv("m_w2", "Tidy the docs", "Wren", 1), conv("m_s1", "Parser tests", "Sable", 2)],
    );
    s.sidebar_face_filter = face.map(Into::into);
    s.sidebar_query = TextEdit::new(query);
    draw(s)
}

fn said(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-faces-clearsaid")).and_then(|e| e.text)
}

#[test]
fn says_when_the_list_is_filtered_in_one_sentence_covering_both_filters() {
    // case: says when the list is filtered, in one sentence covering both filters
    // conversationList.ts `narrowingLine`: `${narrowedBy.join(' · ')} — ${shown} of ${of}`.
    assert_eq!(said(&filtered(Some("tm_wren"), "parser")).as_deref(), Some("Wren · \"parser\" — 1 of 2"));
    assert_eq!(said(&filtered(Some("tm_wren"), "")).as_deref(), Some("Wren — 2 of 2"));
    assert_eq!(said(&filtered(None, "parser")).as_deref(), Some("\"parser\" — 2 of 3"));
    // An unfiltered list says nothing.
    assert_eq!(said(&filtered(None, "")), None);
    // And the face's filter narrows the rows themselves.
    let rt = filtered(Some("tm_wren"), "");
    assert_eq!(keys_starting(&rt, "recent-m_"), ["recent-m_w1", "recent-m_w2"]);
}

#[test]
fn carries_the_count_which_is_what_separates_filtered_from_empty() {
    // case: carries the count, which is what separates filtered from empty
    // Nothing of Sable's matches "docs": filtered, not empty, and the count says so.
    let mut s = state(
        vec![mate("tm_wren", "Wren"), mate("tm_sable", "Sable")],
        vec![conv("m_w1", "Tidy the docs", "Wren", 0), conv("m_s1", "Parser tests", "Sable", 1), conv("m_s2", "Ship it", "Sable", 2)],
    );
    s.sidebar_face_filter = Some("tm_sable".into());
    s.sidebar_query = TextEdit::new("docs");
    let rt = draw(s);
    assert_eq!(said(&rt).as_deref(), Some("Sable · \"docs\" — 0 of 2"));
    assert!(keys_starting(&rt, "recent-m_").is_empty());
}

#[test]
fn clears_both_at_once_since_it_offered_one_way_out_of_two_filters() {
    // case: clears both at once, since it offered one way out of two filters
    let mut rt = filtered(Some("tm_wren"), "parser");
    press(&mut rt, "sidebar-faces-clearlink");
    assert_eq!(rt.state.sidebar_face_filter, None);
    assert_eq!(rt.state.sidebar_query.text, "");
    rt.frame(0.05);
    assert_eq!(said(&rt), None);
    assert_eq!(keys_starting(&rt, "recent-m_").len(), 3);
}

#[test]
fn still_gives_the_rail_the_layout_it_already_had() {
    // case: still gives the rail the layout it already had
    let rt = window(state(team(3), vec![conv("m_1", "One", "T0", 0)]), "compact");
    let faces = keys_starting(&rt, "rail-tm_");
    assert_eq!(faces, ["rail-tm_0", "rail-tm_1", "rail-tm_2"], "a column of faces, in roster order");
    let xs: Vec<f32> = faces.iter().map(|k| rect(&rt, k)[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] == w[1]), "one above another: {xs:?}");
    assert!(layout(&rt, "recent-m_1").is_none(), "the rail draws no conversation rows");
}

// --- nothing loses its way in ---------------------------------------------------------------------------------------

fn place(name: &str) -> State {
    let mut rt = draw(state(team(1), vec![conv("m_1", "One", "T0", 0)]));
    let key = format!("sidebar-place-{}", name.to_lowercase());
    // In the places list, above the conversations.
    let places = rect(&rt, "sidebar-places");
    let at = rect(&rt, &key);
    assert!(at[1] >= places[1] && at[1] + at[3] <= places[1] + places[3] + 0.5, "{name} is in the places list");
    assert!(at[1] < rect(&rt, "recent-m_1")[1], "{name} is above the conversations");
    assert!(texts(&rt).iter().any(|t| t == name), "{name} is said");
    press(&mut rt, &key);
    rt.state
}

#[test]
fn conversations_has_a_button_in_the_places_list_at_the_top() {
    // case: Conversations has a button in the places list at the top
    // case: ${name} has a button in the places list at the top
    assert!(crate::pages::is(&place("Conversations"), crate::pages::Page::Missions));
}

#[test]
fn rooms_has_a_button_in_the_places_list_at_the_top() {
    // case: Rooms has a button in the places list at the top
    assert!(matches!(place("Rooms").rooms.active, crate::room_screen::RoomView::List));
}

#[test]
fn routines_has_a_button_in_the_places_list_at_the_top() {
    // case: Routines has a button in the places list at the top
    assert!(crate::pages::is(&place("Routines"), crate::pages::Page::Routines));
}

#[test]
fn settings_has_a_button_in_the_footer() {
    // case: Settings has a button in the footer
    let mut rt = draw(state(team(1), vec![]));
    let footer = rect(&rt, "sidebar-footer");
    let settings = rect(&rt, "sidebar-footer-settings");
    assert!(settings[1] >= footer[1], "{settings:?} in {footer:?}");
    press(&mut rt, "sidebar-footer-settings");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
}

#[test]
fn the_roster_is_reachable_too_from_the_faces_row_rather_than_the_footer() {
    // case: the roster is reachable too, from the faces row rather than the footer
    let mut rt = draw(state(team(2), vec![]));
    let strip = rect(&rt, "sidebar-faces");
    let team_at = rect(&rt, "sidebar-faces-team");
    assert!(team_at[1] >= strip[1] && team_at[1] < strip[1] + strip[3], "Team is in the faces row");
    press(&mut rt, "sidebar-faces-team");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team));
}

#[test]
fn gives_the_roster_its_full_word_back_which_the_narrow_row_could_not_hold() {
    // case: gives the roster its full word back, which the narrow row could not hold
    let rt = draw(state(team(2), vec![]));
    let footer = rect(&rt, "sidebar-footer");
    let in_footer: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.rect[1] >= footer[1] && e.rect[1] < footer[1] + footer[3])
        .filter_map(|e| e.text)
        .collect();
    assert!(in_footer.iter().any(|t| t == "Settings"), "{in_footer:?}");
    assert!(!in_footer.iter().any(|t| t == "Team" || t == "Teammates"), "the footer no longer carries the roster: {in_footer:?}");
    // The faces row's own Team is not the footer's.
    assert!(texts(&rt).iter().any(|t| t == "Team"));
}

#[test]
fn keeps_every_footer_cell_sharing_the_width_rather_than_claiming_it() {
    // case: keeps every footer cell sharing the width rather than claiming it
    let rt = draw(state(team(1), vec![]));
    let settings = rect(&rt, "sidebar-footer-settings");
    let board = rect(&rt, "sidebar-footer-board");
    // With Board present, shell.css uses auto auto minmax(0, 1fr):
    // reserve Settings and Board's words, then keep the readiness line inside the sidebar.
    let ready = rect(&rt, "sidebar-ready");
    assert!(settings[0] + settings[2] <= board[0]);
    assert!(board[0] + board[2] <= ready[0]);
    assert!(ready[0] + ready[2] <= SIDEBAR_W);
}

// --- the roster strip at twelve teammates ----------------------------------------------------------------------------

#[test]
fn caps_the_faces_rather_than_letting_the_strip_run_past_the_column() {
    // case: caps the faces rather than letting the strip run past the column
    // Sidebar.tsx: FACES_WITHOUT_CHIP = 5, FACES_WITH_CHIP = 4.
    for (n, drawn) in [(1, 1), (5, 5), (6, 4), (12, 4)] {
        assert_eq!(shown_face_count(n), drawn, "{n} teammates");
        let rt = draw(state(team(n), vec![]));
        assert_eq!(strip_faces(&rt).len(), drawn, "{n} teammates draw {drawn} faces");
        assert_eq!(layout(&rt, "sidebar-faces-more").is_some(), n > 5, "{n} teammates: the +N chip");
    }
}

#[test]
fn counts_what_it_does_not_draw_instead_of_hiding_it() {
    // case: counts what it does not draw instead of hiding it
    let rt = draw(state(team(12), vec![]));
    assert!(texts(&rt).iter().any(|t| t == "+8"), "{:?}", texts(&rt));
    let more = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-faces-more")).unwrap();
    assert_eq!(more.label.as_deref(), Some("8 more on the team — open the roster"));
    let mut rt = rt;
    press(&mut rt, "sidebar-faces-more");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team));
}

#[test]
fn never_scrolls_sideways() {
    // case: never scrolls sideways
    // Fifty-nine teammates make the widest count Electron worried about, `+55`; everything still ends in the column.
    let rt = draw(state(team(59), vec![]));
    assert!(texts(&rt).iter().any(|t| t == "+55"));
    let width = crate::window_glass::sidebar_width(&rt.state);
    let mut keys = strip_faces(&rt).into_iter().map(|id| format!("teammate-{id}")).collect::<Vec<_>>();
    keys.extend(["sidebar-faces-more".to_owned(), "sidebar-faces-team".to_owned()]);
    for key in keys {
        let r = rect(&rt, &key);
        assert!(r[0] >= 0.0 && r[0] + r[2] <= width, "{key} {r:?} ends inside the {width} column");
    }
}

#[test]
fn shows_the_ones_being_worked_with_not_the_ones_made_first() {
    // case: shows the ones being worked with, not the ones made first
    // T5 has the newest conversation, T3 the next; the rest have none and keep the roster's order.
    let s = state(team(7), vec![conv("m_a", "Newest", "T5", 0), conv("m_b", "Older", "T3", 30), conv("m_c", "Oldest", "T3", 90)]);
    let rt = draw(s);
    assert_eq!(strip_faces(&rt), ["tm_5", "tm_3", "tm_0", "tm_1"]);
    // A row whose time is not a time sorts as no work (`Number.isNaN(at) ? held`).
    let team = team(3);
    let owned = vec![(Some("tm_2".to_owned()), Some("not a time".to_owned())), (Some("tm_1".to_owned()), Some("2026-11-20T12:00:00Z".to_owned()))];
    let order: Vec<&str> = faces_by_recency(&team, &owned).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(order, ["tm_1", "tm_0", "tm_2"]);
}

#[test]
fn leaves_the_rail_listing_everybody_which_is_a_different_shape() {
    // case: leaves the rail listing everybody, which is a different shape
    let rt = window(state(team(12), vec![]), "compact");
    assert_eq!(keys_starting(&rt, "rail-tm_").len(), 12);
    assert!(!texts(&rt).iter().any(|t| t == "+8"), "the rail carries no count");
}

// --- through the window: a face's card filters the list --------------------------------------------------------------

#[test]
fn a_faces_card_filters_the_list_to_that_teammate_and_clear_puts_everyone_back() {
    let s = state(
        vec![mate("tm_wren", "Wren"), mate("tm_sable", "Sable")],
        vec![conv("m_w1", "Fix the parser", "Wren", 0), conv("m_s1", "Parser tests", "Sable", 1)],
    );
    let mut rt = window(s, "wide");
    rt.poll = Some(crate::poll);
    let (x, y) = rt.find("teammate-tm_wren").expect("Wren's face in the strip");
    rt.pointer_move(x, y);
    // Sidebar.tsx:424–429 opens only after 120ms of intent.
    rt.frame(0.0);
    rt.frame(0.0);
    rt.frame(0.121);
    rt.frame(0.0);
    // The card opens beside the face (main.rs's wide-sidebar flyout line), with the list filter in it.
    let face = rect(&rt, "teammate-tm_wren");
    let filter = rect(&rt, "rail-filter");
    assert!(filter[0] >= crate::window_glass::sidebar_width(&rt.state), "the card sits beside the sidebar: {filter:?}");
    assert!(filter[1] + filter[3] > face[1] - 6.0, "the card's top is at the face's: {filter:?} {face:?}");
    let filter_words = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-filter")).and_then(|e| e.label);
    assert_eq!(filter_words.as_deref(), Some("Only Wren’s in the list"));
    let (fx, fy) = rt.find("rail-filter").unwrap();
    rt.pointer_down(fx, fy);
    rt.pointer_up(fx, fy);
    rt.frame(0.05);
    rt.frame(0.05);
    assert_eq!(rt.state.sidebar_face_filter.as_deref(), Some("tm_wren"));
    assert_eq!(keys_starting(&rt, "recent-m_"), ["recent-m_w1"]);
    assert_eq!(said(&rt).as_deref(), Some("Wren — 1 of 1"));
    press(&mut rt, "sidebar-faces-clearlink");
    rt.frame(0.05);
    assert_eq!(keys_starting(&rt, "recent-m_"), ["recent-m_w1", "recent-m_s1"]);
}

// --- the ages line up ----------------------------------------------------------------------------------------------

/// A routine of `steps` steps whose run is on step `at`, drawn in the sidebar; the width its step words take.
fn step_words_width(steps: usize, at: usize) -> (String, f32) {
    let mut s = state(vec![mate("tm_wren", "Wren")], vec![conv("m_run", "Morning check", "Wren", 0)]);
    s.recent[0].state = "running".into();
    s.mission_owners.insert("m_run".into(), "tm_wren".into());
    s.org.routines.push(crate::org::RoutineName { id: "rt_x".into(), name: "Morning".into(), steps, ..Default::default() });
    s.ledger_summaries.insert("m_run".into(), locust_core::ledger::Summary {
        mission_id: "m_run".into(),
        running: true,
        started_by_kind: Some("routine".into()),
        started_by_routine: Some("rt_x".into()),
        started_by_step: Some(at),
        ..Default::default()
    });
    // The window's own fonts: without them every face measures as the fallback, which has no equal-width digits.
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| sidebar(s, &Palette::new(true)), (SIDEBAR_W, 1400.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let age = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conversation-age-m_run")).expect("the step words sit where the age does");
    (age.text.clone().unwrap(), age.rect[2])
}

#[test]
fn lines_the_ages_up() {
    // Electron's `.lc-conv__age` takes tabular-nums so the digits of one row's age sit under the next row's. Rust's age
    // words are drawn in the mono face, where every digit is one width: the same number of digits takes the same room
    // whichever digits they are, while one digit more takes more.
    let (one_ones, narrow) = step_words_width(11, 11);
    let (eights, wide) = step_words_width(88, 88);
    assert_eq!((one_ones.as_str(), eights.as_str()), ("step 11 of 11", "step 88 of 88"));
    assert_eq!(narrow, wide, "11s and 88s take the same width");
    let (short, shorter) = step_words_width(8, 1);
    assert_eq!(short, "step 1 of 8");
    assert!(shorter < narrow, "two fewer digits take less room");
}

// Sidebar.tsx:1120–1126 at 3f8b2e0b2: an Escape in a nonempty
// focused search clears just the search. An empty search passes it on.
#[test]
fn job207_search_escape_clears_first_and_empty_search_passes_escape_on() {
    let mut s = state(vec![mate("tm_wren","Wren")], vec![conv("m_one","A question","Wren",0)]);
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = window(s, "wide");
    rt.on_key = Some(crate::on_key);
    press(&mut rt, "sidebar-search");
    rt.paste("A question");
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.sidebar_query.text, "A question");
    assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref()==Some("sidebar-search")));
    rt.key(Key::Escape.into());
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.sidebar_query.text, "", "first Escape clears the focused search");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home), "first Escape leaves the covered page alone");
    assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref()==Some("sidebar-search")));
    rt.key(Key::Escape.into());
    for _ in 0..6 { rt.frame(0.05); }
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation), "empty search passes Escape on to the window");
}

fn job207_naming_window() -> (crate::org::tests::Temp, store::Store, Runtime<State>, String) {
    let (dir, store) = crate::org::tests::temp_store();
    let mut s = state(vec![mate("tm_wren","Wren")], vec![conv("m_one","Old conversation","Wren",0)]);
    s.browser.initialized = true;
    s.data = Some(store.clone());
    s.org = org::load_org(&store);
    let gid = org::create_group(&store, &mut s.org, "Old project").unwrap();
    let mut rt = window(s, "wide");
    rt.on_key = Some(crate::on_key);
    (dir, store, rt, gid)
}

fn job207_fill_name(rt: &mut Runtime<State>, key: &str, words: &str) {
    for _ in 0..6 { rt.frame(0.05); }
    press(rt, key);
    // Rune's logical Command key without extra modifiers is platform
    // primary (Ctrl on Linux, Cmd on Mac); the logo key on Linux is
    // Super, not select-all.
    rt.key(Key::Command('a').into());
    rt.frame(0.05);
    assert_eq!(rt.state.rename_draft.range(), (0, rt.state.rename_draft.text.len()),
        "select all really chose the old name before typing its replacement");
    rt.paste(words);
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.rename_draft.text, words);
    assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref()==Some(key)), "{key} is focused");
}

fn job207_name_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(key.into());
    for _ in 0..8 { rt.frame(0.05); }
}

fn job207_conversation_menu(rt: &mut Runtime<State>) {
    let (x,y) = rt.find("recent-m_one").expect("conversation row");
    rt.secondary_down(x,y); rt.secondary_up(x,y);
    for _ in 0..6 { rt.frame(0.05); }
}

// Sidebar.tsx:890–910: Enter commits; Escape abandons the actual name edit.
#[test]
fn job207_conversation_rename_keys_save_or_abandon_the_durable_title() {
    let (_dir, store, mut rt, _) = job207_naming_window();
    for (key, words) in [(Key::Escape,"Not kept"), (Key::Enter,"Kept title")] {
        let before = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("recent-m_one")).unwrap().rect;
        job207_conversation_menu(&mut rt);
        press(&mut rt,"row-menu-item-rename");
        let els = rt.elements();
        let after = els.iter().find(|e| e.key.as_deref()==Some("recent-m_one")).unwrap().rect;
        let field = els.iter().find(|e| e.key.as_deref()==Some("rename-draft")).unwrap().rect;
        assert!((before[1]-after[1]).abs()<0.6 && (before[3]-after[3]).abs()<0.6);
        assert!((field[3]-28.0).abs()<0.6 && field[1]>=after[1] && field[1]+field[3]<=after[1]+after[3]+0.6);
        assert!(rt.find("rename-save").is_none(), "no second editor below the list");
        job207_fill_name(&mut rt,"rename-draft",words);
        job207_name_key(&mut rt,key.clone());
        assert!(rt.find("rename-draft").is_none(), "editor closed");
        let org = org::load_org(&store);
        if key == Key::Enter { assert_eq!(org.titles.get("m_one").map(String::as_str),Some("Kept title")); }
        else { assert!(!org.titles.contains_key("m_one")); }
    }
}

// Sidebar.tsx:703–722: Enter keeps the existing project's new name; Escape abandons.
#[test]
fn job207_project_rename_keys_save_or_abandon_the_durable_name() {
    let (_dir, store, mut rt, gid) = job207_naming_window();
    for (key, words, expect) in [(Key::Escape,"Not kept","Old project"), (Key::Enter,"Kept project","Kept project")] {
        press(&mut rt,&format!("group-menu-{gid}"));
        press(&mut rt,&format!("group-rename-{gid}"));
        let input=rt.elements().into_iter().find(|e| e.key.as_deref()==Some(&format!("group-rename-input-{gid}"))).unwrap();
        assert!((input.rect[3]-26.0).abs()<0.6);
        assert!(rt.find(&format!("group-rename-save-{gid}")).is_none());
        job207_fill_name(&mut rt,&format!("group-rename-input-{gid}"),words);
        job207_name_key(&mut rt,key);
        assert!(rt.find(&format!("group-rename-input-{gid}")).is_none(), "editor closed");
        assert_eq!(org::load_org(&store).groups.iter().find(|g| g.group_id==gid).unwrap().name, expect);
    }
}

// Sidebar.tsx:1774–1790: Enter names a new project, Escape creates nothing.
#[test]
fn job207_new_project_name_keys_create_only_on_enter() {
    let (_dir, store, mut rt, _) = job207_naming_window();
    for (key, words, count) in [(Key::Escape,"Not made",1), (Key::Enter,"New project",2)] {
        job207_conversation_menu(&mut rt);
        press(&mut rt,"row-menu-item-move-to-project");
        press(&mut rt,"row-menu-sub-item-new-project");
        job207_fill_name(&mut rt,"rename-draft",words);
        job207_name_key(&mut rt,key);
        assert!(rt.find("rename-draft").is_none(), "editor closed");
        let org = org::load_org(&store);
        assert_eq!(org.groups.len(),count);
        if count==2 {
            let new = org.groups.iter().find(|g| g.name=="New project").unwrap();
            assert_eq!(org.members["m_one"].group_id, new.group_id);
        }
    }
}

fn job207_teammate_menu_window(layout: &str, busy: bool) -> (crate::org::tests::Temp, store::Store, Runtime<State>) {
    let (dir, store) = crate::org::tests::temp_store();
    let profile = serde_json::json!({"schemaVersion":1,
        "teammates":[
            {"teammateId":"tm_wren","name":"Wren","role":"Custom","hue":"pearl","createdAt":"2026-01-01T00:00:00Z"},
            {"teammateId":"tm_sage","name":"Sage","role":"Custom","hue":"pearl","createdAt":"2026-01-01T00:00:00Z"}],
        "missionOwners":{"m_one":"tm_wren"}});
    store.save_json("teammates.json",&profile).unwrap();
    let mut team = native::parse_roster(&profile.to_string()).unwrap();
    assert_eq!(team.len(),2);
    team[0].busy = busy;
    let mut s = state(team, vec![conv("m_one","A question","Wren",0)]);
    s.browser.initialized = true;
    s.data = Some(store.clone());
    s.org = org::load_org(&store);
    s.mission_owners.insert("m_one".into(),"tm_wren".into());
    for mate in &s.teammates { s.conversations.insert(mate.id.clone(),Default::default()); }
    let rt = window(s,layout);
    (dir,store,rt)
}

/// The removal is written away from the window's thread: waits for its answer, then draws it.
fn land_removal(rt: &mut Runtime<State>) {
    rt.update(|s,_| crate::people_panel::wait_for_remove_test(s));
    for _ in 0..8 { rt.frame(0.05); }
}

fn job207_open_teammate_menu(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).expect(key);
    rt.secondary_down(x,y); rt.secondary_up(x,y);
    for _ in 0..8 { rt.frame(0.05); }
    assert!(rt.find("row-menu-item-message-them").is_some());
    assert!(rt.find("row-menu-item-edit").is_some());
    assert!(rt.find("row-menu-item-remove-teammate").is_some());
}

// App.tsx:966–992, Sidebar.tsx:1264,1509: both schools' faces offer the
// same actual menu; removal is a second armed choice and only that mate goes.
#[test]
fn job207_teammate_menu_on_roster_and_rail_arms_then_removes_only_the_idle_teammate() {
    for (layout,key) in [("wide","teammate-tm_wren"),("compact","rail-tm_wren")] {
        let (_dir,store,mut rt) = job207_teammate_menu_window(layout,false);
        job207_open_teammate_menu(&mut rt,key);
        press(&mut rt,"row-menu-item-remove-teammate");
        let confirmed = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("row-menu-item-remove-teammate-label")).unwrap();
        assert_eq!(confirmed.text.as_deref(),Some("Remove for good?"));
        assert_eq!(locust_core::people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),2);
        for _ in 0..16 { rt.frame(0.05); }
        press(&mut rt,"row-menu-item-remove-teammate");
        land_removal(&mut rt);
        let kept = locust_core::people::team(&store).unwrap();
        assert_eq!(kept["teammates"].as_array().unwrap().len(),1);
        assert_eq!(kept["teammates"][0]["teammateId"],"tm_sage");
        assert!(rt.find(key).is_none());
        assert!(rt.find("row-menu").is_none());
    }
}

/// An engine with two running conversations, which notes what it was asked to stop.
struct TwoRunning(std::sync::Mutex<Vec<String>>);
impl locust_core::engine_api::EngineApi for TwoRunning {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<engine::Started, String> { unreachable!() }
    fn stop(&self, id: &str) -> Result<String, String> { self.0.lock().unwrap().push(id.to_owned()); Ok("Stop requested".into()) }
    fn owns(&self, id: &str) -> bool { self.running().iter().any(|run| run == id) }
    fn running(&self) -> Vec<String> { vec!["m_sage".into(), "m_one".into()] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { Vec::new() }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { Vec::new() }
}

// App.tsx:7157–7172 (R22): a teammate removed mid-run is stopped, then removed; nobody else's run is touched.
#[test]
fn a_teammate_removed_while_working_has_their_own_run_stopped_and_is_gone() {
    // The engine is chosen once for a whole process, so this fake has a process of its own.
    const CHILD: &str = "LOCUST_REMOVE_RUNNING_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::a_teammate_removed_while_working_has_their_own_run_stopped_and_is_gone");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let engine = std::sync::Arc::new(TwoRunning(Default::default()));
    locust_core::engine_api::install(engine.clone()).unwrap();
    let (_dir, store, mut rt) = job207_teammate_menu_window("wide", true);
    let mut file = locust_core::people::team(&store).unwrap();
    file["missionOwners"]["m_sage"] = serde_json::json!("tm_sage");
    store.save_json("teammates.json", &file).unwrap();
    job207_open_teammate_menu(&mut rt, "teammate-tm_wren");
    press(&mut rt, "row-menu-item-remove-teammate");
    let asked = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("row-menu-item-remove-teammate-label")).unwrap();
    assert_eq!(asked.text.as_deref(), Some("Remove, and stop what they are running?"));
    rt.update(|s, _| s.demo = false);
    for _ in 0..16 { rt.frame(0.05); }
    press(&mut rt, "row-menu-item-remove-teammate");
    land_removal(&mut rt);
    let kept = locust_core::people::team(&store).unwrap();
    assert_eq!(kept["teammates"].as_array().unwrap().iter().map(|t| t["teammateId"].as_str().unwrap()).collect::<Vec<_>>(), ["tm_sage"]);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while engine.0.lock().unwrap().is_empty() {
        assert!(std::time::Instant::now() < until, "their run was never stopped");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(*engine.0.lock().unwrap(), ["m_one"]);
}

#[test]
fn job207_teammate_menu_message_them_uses_the_target_face_not_the_other_teammate() {
    let (_dir,_store,mut rt) = job207_teammate_menu_window("wide",false);
    job207_open_teammate_menu(&mut rt,"teammate-tm_sage");
    press(&mut rt,"row-menu-item-message-them");
    assert_eq!(selected_conversation(&rt.state).unwrap().0.id,"tm_sage");
    assert!(rt.find("composer").is_some());
    assert!(rt.find("row-menu").is_none());
}

#[test]
fn job207_teammate_menu_edit_opens_the_real_target_teammate_form() {
    let (_dir,_store,mut rt) = job207_teammate_menu_window("compact",false);
    job207_open_teammate_menu(&mut rt,"rail-tm_sage");
    press(&mut rt,"row-menu-item-edit");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    for _ in 0..8 { rt.frame(0.05); }
    // people_panel::edit loads the complete saved record into entry; the
    // old editing Option is not set by this form. Check its exact record and
    // the drawn name field, not that unused option.
    assert_eq!(rt.state.people_panel.entry["teammateId"], "tm_sage");
    assert_eq!(rt.state.people_panel.fields[0].text, "Sage");
    assert!(rt.find("team-dialog-title").is_some(), "the real existing teammate form mounts");
    assert!(rt.find("person-field-0").is_some(), "the actual target name input is mounted");
    assert!(rt.find("row-menu").is_none());
}

// ContextMenu.tsx:255–258: the second click of one double-click is not a
// second decision, so it neither removes the teammate nor shuts the menu.
#[test]
fn a_double_click_on_remove_only_arms_it() {
    let (_dir, store, mut rt) = job207_teammate_menu_window("wide", false);
    let kept = |store: &store::Store| locust_core::people::team(store).unwrap()["teammates"].as_array().unwrap().len();
    job207_open_teammate_menu(&mut rt, "teammate-tm_wren");
    press(&mut rt, "row-menu-item-remove-teammate");
    press(&mut rt, "row-menu-item-remove-teammate");
    assert_eq!(kept(&store), 2, "a double-click never removes anybody");
    assert!(layout(&rt, "row-menu-item-remove-teammate-label").is_some(), "the armed choice still stands");
    for _ in 0..16 { rt.frame(0.05); }
    press(&mut rt, "row-menu-item-remove-teammate");
    land_removal(&mut rt);
    assert_eq!(kept(&store), 1, "a press of its own is the answer");
}

// RailFlyout.tsx:95–107: a press on a rail face is not a press outside the
// pinned card, so the face itself says what happens: its own shuts the card,
// another's moves it.
#[test]
fn a_rail_face_decides_what_happens_to_the_pinned_card() {
    let (_dir, _store, mut rt) = job207_teammate_menu_window("compact", false);
    let pinned = |rt: &Runtime<State>| rt.state.rail_open.clone().filter(|_| rt.state.rail_pinned);
    press(&mut rt, "rail-tm_wren");
    for _ in 0..12 { rt.frame(0.05); }
    assert_eq!(pinned(&rt).as_deref(), Some("tm_wren"));
    press(&mut rt, "rail-tm_sage");
    for _ in 0..12 { rt.frame(0.05); }
    assert_eq!(pinned(&rt).as_deref(), Some("tm_sage"), "another face moves the card");
    press(&mut rt, "rail-tm_sage");
    for _ in 0..12 { rt.frame(0.05); }
    assert_eq!(pinned(&rt), None, "the same face shuts its card instead of opening it again");
}

// Sidebar.tsx:407–435, 1910–1911: a short pass over a face does not
// open its card. 120ms of intent opens it; a 160ms leave allows the
// pointer to cross from the face to the card without closing it.
#[test]
fn job209_flyout_hover_waits_on_the_window_clock_in_both_sidebar_layouts() {
    for (layout, key) in [("compact", "rail-tm_wren"), ("wide", "teammate-tm_wren")] {
        let mut rt = window(state(vec![mate("tm_wren", "Wren")], vec![]), layout);
        rt.poll = Some(crate::poll);
        let (x, y) = rt.find(key).expect("the real face");
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.find("rail-flyout").is_none(), "{layout}: pointer intent has not elapsed");
        rt.frame(0.119);
        assert!(rt.find("rail-flyout").is_none(), "{layout}: no early hover opening");
        let deadline = rt.wake_deadline().expect("the quiet window asks for one wake");
        assert!((deadline - (0.05 + 0.120)).abs() < 0.001, "{layout}: {deadline}");
        rt.frame(0.002);
        rt.frame(0.0);
        assert!(rt.find("rail-flyout").is_some(), "{layout}: opens at 120ms");
        rt.pointer_move(1380.0, 870.0);
        rt.frame(0.0);
        rt.frame(0.0);
        rt.frame(0.159);
        assert!(rt.find("rail-flyout").is_some(), "{layout}: the crossing grace still holds");
        let (cx, cy) = rt.find("rail-flyout").unwrap();
        rt.pointer_move(cx, cy);
        rt.frame(0.0);
        rt.frame(0.0);
        rt.frame(0.002);
        assert!(rt.find("rail-flyout").is_some(), "{layout}: entering the card cancels its old close");
        rt.pointer_move(1380.0, 870.0);
        rt.frame(0.0);
        rt.frame(0.0);
        rt.frame(0.161);
        rt.frame(0.0);
        assert!(rt.find("rail-flyout").is_none(), "{layout}: closes at 160ms even with no other input");
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.080);
        rt.pointer_move(1380.0, 870.0);
        rt.frame(0.0);
        rt.frame(0.250);
        assert!(rt.find("rail-flyout").is_none(), "{layout}: leaving before intent cancels the old open");
    }
}

// Sidebar.tsx:441–449: a click pins at once, not after the hover delay.
#[test]
fn job209_click_pins_without_waiting_and_cancels_the_delayed_hover_close() {
    let mut rt = window(state(vec![mate("tm_wren", "Wren")], vec![]), "compact");
    rt.poll = Some(crate::poll);
    let (x, y) = rt.find("rail-tm_wren").expect("the real face");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.find("rail-flyout").is_some(), "the press opens at once");
    rt.pointer_move(1380.0, 870.0);
    rt.frame(0.0);
    rt.frame(0.400);
    assert!(rt.find("rail-flyout").is_some(), "a pin survives both timer deadlines");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.400);
    assert!(rt.find("rail-flyout").is_none(), "unpinning does not revive a delayed hover");
}

// Sidebar.tsx:721–727,904–908: a deliberate move of the keyboard to Search is
// also a save; it is not a second save after Escape.
#[test]
fn job231_inline_rename_commits_on_blur_in_both_rows() {
    let (_dir,store,mut rt,gid)=job207_naming_window();
    job207_conversation_menu(&mut rt);
    press(&mut rt,"row-menu-item-rename");
    job207_fill_name(&mut rt,"rename-draft","Conversation from blur");
    press(&mut rt,"sidebar-search");
    for _ in 0..8 { rt.frame(0.05); }
    assert!(rt.elements().iter().any(|e| !e.exiting && e.focused && e.key.as_deref()==Some("sidebar-search")), "Search really took the keyboard");
    assert!(rt.find("rename-draft").is_none());
    assert_eq!(org::load_org(&store).titles.get("m_one").map(String::as_str),Some("Conversation from blur"));
    press(&mut rt,&format!("group-menu-{gid}"));
    press(&mut rt,&format!("group-rename-{gid}"));
    job207_fill_name(&mut rt,&format!("group-rename-input-{gid}"),"Project from blur");
    press(&mut rt,"sidebar-search");
    for _ in 0..8 { rt.frame(0.05); }
    assert!(rt.elements().iter().any(|e| !e.exiting && e.focused && e.key.as_deref()==Some("sidebar-search")), "Search really took the keyboard");
    assert!(rt.find(&format!("group-rename-input-{gid}")).is_none());
    assert_eq!(org::load_org(&store).groups.iter().find(|g|g.group_id==gid).unwrap().name,"Project from blur");
}

// Sidebar.tsx:703–728,890–910,1774–1791; shell.css:10821–10830,
// 10846–10862,20248–20255,20751–20757. Press each real entry and inspect
// the mounted focused field and its frame, not a second demonstration field.
#[test]
fn job237_sidebar_names_keep_the_shared_input_frame_in_their_own_rows() {
    let (_dir, store, mut rt, gid)=job207_naming_window();
    let settled=|rt:&mut Runtime<State>| {
        for _ in 0..12 {rt.frame(0.016);}
        rt.settle_all();rt.frame(0.016);
    };
    let elem=|rt:&Runtime<State>,key:&str|rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"));
    let near=|a:f32,b:f32|assert!((a-b).abs()<0.35,"{a} vs {b}");
    let check=|rt:&Runtime<State>, key:&str, h:f32| {
        let field=elem(rt,key);
        let l=crate::look::controls::Look::new(true);
        assert_eq!(field.role,"textbox");
        assert!(field.focused && field.visible[2]>0.0 && field.visible[3]>0.0,"{key}: actual focused field {:?}",field.rect);
        assert_eq!(field.fill,l.c("bg-raised"));
        assert_eq!(field.radius,8.0);
        assert_eq!(field.border,l.c("focus-edge"));
        near(field.border_width,1.0);
        near(field.rect[3],h);
        assert_eq!(field.text_style.as_ref().map(|s|s.size),Some(13.0));
        assert!(rt.presented_pose(key).unwrap().shadows().iter().any(|s|s.spread==3.0&&s.color==l.c("focus-glow")));
        let probe=rt.layout_audit().into_iter().find(|p|p.path==field.path).expect("actual shaped text field");
        let (_,inner)=probe.text_width.expect("the field has a shaped line");
        near(field.rect[2]-inner,14.0); // 6px padding + 1px border each side
        field.rect
    };
    // Existing conversation rename: the input lives in the same row, leaving
    // room for the 32px menu seat, at the 6px left margin.
    job207_conversation_menu(&mut rt);
    press(&mut rt,"row-menu-item-rename");settled(&mut rt);
    let field=check(&rt,"rename-draft",28.0);let row=elem(&rt,"recent-m_one").rect;
    near(field[0]-row[0],6.0);
    near(row[0]+row[2]-field[0]-field[2],32.0);
    job207_name_key(&mut rt,Key::Escape);
    // Existing named project's field has the 6px sides, 4px top/bottom.
    press(&mut rt,&format!("group-menu-{gid}"));
    press(&mut rt,&format!("group-rename-{gid}"));settled(&mut rt);
    let field=check(&rt,&format!("group-rename-input-{gid}"),26.0);
    let row=elem(&rt,&format!("group-header-{gid}")).rect;
    near(field[0]-row[0],6.0);near(field[1]-row[1],4.0);
    near(row[0]+row[2]-field[0]-field[2],6.0);near(row[1]+row[3]-field[1]-field[3],4.0);
    job207_name_key(&mut rt,Key::Escape);
    // New project is first in the list, with only the named input, not a
    // caption and Save button appended underneath the conversation list.
    job207_conversation_menu(&mut rt);
    press(&mut rt,"row-menu-item-move-to-project");
    press(&mut rt,"row-menu-sub-item-new-project");settled(&mut rt);
    let field=check(&rt,"rename-draft",26.0);
    let row=elem(&rt,"sidebar-new-project-row").rect;
    near(field[0]-row[0],6.0);near(field[1]-row[1],4.0);
    assert!(field[1]+field[3]<=elem(&rt,&format!("group-header-{gid}")).rect[1]);
    assert!(rt.find("rename-save").is_none());
    job207_fill_name(&mut rt,"rename-draft","Not created");
    press(&mut rt,"sidebar-search");settled(&mut rt);
    assert!(rt.find("rename-draft").is_none(),"blur abandons the uncreated project");
    assert_eq!(org::load_org(&store).groups.len(),1);
}

#[test]
fn job253_pinning_from_a_held_sidebar_does_not_erase_a_title_saved_elsewhere() {
    let (_dir,store,mut rt,_gid)=job207_naming_window();
    // The window already holds its organization snapshot. The engine's
    // ordinary title writer now saves another title to the same store.
    locust_core::people::set_mission_title(&store,"m_one","Newer title from the engine").unwrap();
    assert_eq!(org::load_org(&store).titles.get("m_one").map(String::as_str),Some("Newer title from the engine"));
    job207_conversation_menu(&mut rt);
    press(&mut rt,"row-menu-item-pin-to-top");
    let saved=org::load_org(&store);
    assert!(saved.pins.contains(&"m_one".to_owned()));
    assert_eq!(saved.titles.get("m_one").map(String::as_str),Some("Newer title from the engine"),
        "pinning is not permission to discard a newer title");
}

// Sidebar.tsx:750–764, App.tsx:1135–1165, ContextMenu.tsx:264–302.
// The old project action keys remain, and the same shared menu owns focus.
#[test]
fn job259_project_actions_keyboard_returns_to_project_and_renames_in_place() {
    let (_dir, store, mut rt, gid) = job207_naming_window();
    let trigger = format!("group-menu-{gid}");
    let settings = format!("group-settings-{gid}");
    let rename = format!("group-rename-{gid}");
    let remove = format!("group-remove-{gid}");
    let panel = format!("group-menu-panel-{gid}");
    // Walk real keyboard focus from the mounted page instead of assigning it.
    for _ in 0..160 {
        if rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&trigger)) { break; }
        job207_name_key(&mut rt, Key::Tab);
    }
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&trigger)));
    job207_name_key(&mut rt, Key::Enter);
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some(&panel) && e.role=="menu"));
    job207_name_key(&mut rt, Key::End);
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&remove)));
    job207_name_key(&mut rt, Key::Down);
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&settings)));
    job207_name_key(&mut rt, Key::Down);
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&rename)));
    job207_name_key(&mut rt, Key::Escape);
    assert!(rt.find(&panel).is_none());
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&trigger)));
    job207_name_key(&mut rt, Key::Enter);
    job207_name_key(&mut rt, Key::Text("r".into()));
    let field = format!("group-rename-input-{gid}");
    assert!(rt.elements().iter().any(|e|e.focused && e.key.as_deref()==Some(&field)));
    assert!(rt.find(&panel).is_none());
    job207_name_key(&mut rt, Key::Escape);
    assert!(rt.find(&field).is_none());
    assert_eq!(org::load_org(&store).groups.iter().find(|g|g.group_id==gid).unwrap().name,"Old project");
}

// ContextMenu.tsx:27: "a menu that outlives the row it points at is pointing at nothing". The narrow sidebar has no
// project rows, so a menu left open there would be out of sight and still take the letter R.
#[test]
fn a_project_menu_whose_button_is_gone_is_closed_and_takes_no_keys() {
    let (_dir, _store, mut rt, gid) = job207_naming_window();
    let (trigger, panel) = (format!("group-menu-{gid}"), format!("group-menu-panel-{gid}"));
    rt.state.layout_pref = "auto".into();
    rt.invalidate();
    for _ in 0..16 { rt.frame(0.05); }
    press(&mut rt, &trigger);
    assert!(rt.find(&panel).is_some());
    // A web page in the conversation makes way for this menu where it lies, not for a menu it can't find anywhere.
    let layout = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect);
    assert_eq!(crate::page_card_ui::covered_by(&rt.state, layout).map(|parts| parts.len()), Some(1));
    rt.set_viewport((600.0, 850.0), 1.0);
    for _ in 0..16 { rt.frame(0.05); }
    assert!(rt.state.layout_compact.get() && rt.find(&trigger).is_none(), "the narrow sidebar has no such button");
    assert!(rt.find(&panel).is_none());
    job207_name_key(&mut rt, Key::Text("r".into()));
    assert!(rt.state.rename_id.is_none(), "a menu nobody sees renames nothing");
    assert!(!crate::context_menu::is_open(&rt.state), "nor does it hold back the narrow sidebar's cards");
    rt.set_viewport((1240.0, 860.0), 1.0);
    for _ in 0..16 { rt.frame(0.05); }
    assert!(rt.find(&trigger).is_some() && rt.find(&panel).is_none(), "and it does not come back by itself");
    press(&mut rt, &trigger);
    assert!(rt.find(&panel).is_some(), "one press opens it again");
}

/// In a list that is scrolled, the menu opens at its button and not where the button lay before.
#[test]
fn a_project_menu_opens_at_its_button_in_a_scrolled_list() {
    let (_dir, _store, mut rt, gid) = job207_naming_window();
    let (trigger, panel) = (format!("group-menu-{gid}"), format!("group-menu-panel-{gid}"));
    rt.state.recent = (0..60).map(|n| conv(&format!("m_{n}"), "Example conversation", "Wren", n)).collect();
    rt.invalidate();
    for _ in 0..16 { rt.frame(0.05); }
    // The menu's top, from the bottom of its button.
    let open = |rt: &mut Runtime<State>| {
        press(rt, &trigger);
        for _ in 0..16 { rt.frame(0.05); }
        let (button, menu) = (rect(rt, &trigger), rect(rt, &panel));
        job207_name_key(rt, Key::Escape);
        for _ in 0..16 { rt.frame(0.05); }
        assert!(rt.find(&panel).is_none());
        (button[1], menu[1] - (button[1] + button[3]))
    };
    let (before, gap) = open(&mut rt);
    let list = rect(&rt, "team-list");
    rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, -12.0);
    for _ in 0..16 { rt.frame(0.05); }
    let (after, scrolled) = open(&mut rt);
    assert!((before - after).abs() > 10.0, "the list was scrolled: {before} {after}");
    assert!((gap - scrolled).abs() < 1.0, "{gap} {scrolled}");
}

// Project removal is the shared two-decision menu, not a delete of conversations.
#[test]
fn job259_project_remove_requires_two_deliberate_choices_and_keeps_contents() {
    let (_dir, store, mut rt, gid) = job207_naming_window();
    let other = org::create_group(&store, &mut rt.state.org, "Other project").unwrap();
    org::assign_to_group(&store, &mut rt.state.org, "m_one", Some(&gid)).unwrap();
    for _ in 0..12 { rt.frame(0.05); }
    let trigger = format!("group-menu-{gid}");
    let remove = format!("group-remove-{gid}");
    press(&mut rt, &trigger);
    assert!(rt.find("recent-m_one").is_some());
    assert!(rt.find(&remove).is_some());
    press(&mut rt, &remove);
    press(&mut rt, &remove);
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some(&remove)&&e.label.as_deref()==Some("Remove for good?")));
    assert_eq!(org::load_org(&store).members["m_one"].group_id,gid);
    assert_eq!(org::load_org(&store).groups.len(),2);
    // The active card has a real next press after the double-click interval.
    for _ in 0..16 { rt.frame(0.05); }
    press(&mut rt, &remove);
    for _ in 0..12 { rt.frame(0.05); }
    let saved=org::load_org(&store);
    assert!(saved.groups.iter().any(|g|g.group_id==other));
    assert!(!saved.groups.iter().any(|g|g.group_id==gid));
    assert!(!saved.members.contains_key("m_one"));
    assert!(rt.find("recent-m_one").is_some(),"the conversation is still in the list");
}

// Sidebar.tsx:2021–2030: the two footer destinations are HTML buttons,
// not pointer-only decorations. Real Tab, Enter and Space on the wide sidebar.
#[inline(never)]
fn footer_keys_window(dark:bool)->Box<Runtime<State>>{
    let mut s=state(vec![mate("tm_wren","Wren")],vec![conv("m_one","Example conversation","Wren",0)]);
    s.appearance=Some(dark);
    s.layout_pref="wide".into();
    s.browser.initialized=true;
    crate::pages::show(&mut s,crate::pages::Page::Home);
    let mut rt=Box::new(Runtime::new(s,crate::view,(1240.,860.),Env::new(dark,1.0)));
    rt.on_key=Some(crate::on_key);
    for _ in 0..8 {rt.frame(0.05);}
    rt
}
#[test]
fn job259_wide_footer_board_and_settings_take_real_keyboard_presses(){
    for dark in [true,false] {
        let mut rt=footer_keys_window(dark);
        for (target,other,key,page) in [
            ("sidebar-footer-board","sidebar-footer-settings",Key::Enter,crate::pages::Page::Board),
            ("sidebar-footer-settings","sidebar-footer-board",Key::Text(" ".into()),crate::pages::Page::Settings),
        ]{
            assert!(rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some(other) && e.role=="button"));
            assert!(rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some(target) && e.role=="button"));
            assert!(!crate::pages::is(&rt.state,page));
            for _ in 0..160 {
                if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(target)){break;}
                rt.key(Key::Tab.into());rt.frame(0.016);
            }
            assert!(rt.elements().iter().any(|e|!e.exiting && e.focused && e.focus_visible && e.key.as_deref()==Some(target)), "Tab never reached {target}");
            rt.key(key.into());
            for _ in 0..8 {rt.frame(0.05);}
            assert!(crate::pages::is(&rt.state,page),"the real key must open {target}");
        }
    }
}

// Sidebar.tsx:1303–1316. Both the rest-of-roster button and the named Team
// button are real buttons. With twelve teammates +8 is a positive seat.
#[inline(never)]
fn job259_roster_keys_window(dark:bool)->Box<Runtime<State>>{
    let mut s=state(team(12),vec![conv("m_one","Example conversation","T0",0)]);
    s.appearance=Some(dark);
    s.layout_pref="wide".into();
    s.browser.initialized=true;
    crate::pages::show(&mut s,crate::pages::Page::Home);
    let mut rt=Box::new(Runtime::new(s,crate::view,(1240.,860.),Env::new(dark,1.0)));
    rt.on_key=Some(crate::on_key);
    for _ in 0..8 {rt.frame(0.05);}
    rt
}
fn job259_tab_roster_button(rt:&mut Runtime<State>,target:&str,key:Key){
    let actual=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(target)).expect("visible roster button");
    assert_eq!(actual.role,"button");
    assert!(actual.visible[2]>0.0&&actual.visible[3]>0.0);
    assert!(!crate::pages::is(&rt.state,crate::pages::Page::Team));
    for _ in 0..160 {
        if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(target)){break;}
        rt.key(Key::Tab.into());rt.frame(0.016);
    }
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.focus_visible&&e.key.as_deref()==Some(target)),"Tab never reached {target}");
    rt.key(key.into());
    for _ in 0..8 {rt.frame(0.05);}
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Team),"the real key must open Team from {target}");
}
#[test]
fn job259_wide_team_button_has_a_real_keyboard_entrance(){
    for dark in [true,false] {
        for key in [Key::Enter,Key::Text(" ".into())] {
            let mut rt=job259_roster_keys_window(dark);
            job259_tab_roster_button(&mut rt,"sidebar-faces-team",key);
        }
    }
}
#[test]
fn job259_wide_roster_overflow_has_a_real_keyboard_entrance(){
    for dark in [true,false] {
        for key in [Key::Enter,Key::Text(" ".into())] {
            let mut rt=job259_roster_keys_window(dark);
            assert!(texts(&rt).iter().any(|s|s=="+8"));
            job259_tab_roster_button(&mut rt,"sidebar-faces-more",key);
        }
    }
}

//! A ROOM STAYS IN THE SIDEBAR (`renderer/src/a-room-stays-in-the-sidebar.test.ts`, 9 cases), with Electron's own
//! fixture: the room "Release", one post answered by Wren and Booty.
use super::*;
use crate::conversation_list::SidebarMission;
use locust_core::room_store::{PublicRoom, RoomPost};
use rune::{Env, Runtime};

fn conversation(mission_id: &str, last_at: Option<&str>, title: &str, phase: &str) -> SidebarMission {
    SidebarMission {
        mission_id: mission_id.into(),
        title: title.into(),
        phase: phase.into(),
        last_at: last_at.map(Into::into),
        root_id: None,
        member_ids: Vec::new(),
        owner_id: None,
        said: String::new(),
        nested_under: None,
        integrity_issue_count: 0,
        needs_you: false,
        app_started: false,
    }
}

const POST_TITLE: &str = "In one sentence each: what does README.md say?";

fn answer(mission_id: &str, last_at: &str) -> SidebarMission {
    conversation(mission_id, Some(last_at), POST_TITLE, "completed")
}

fn titled(mission_id: &str, last_at: &str, title: &str) -> SidebarMission {
    conversation(mission_id, Some(last_at), title, "completed")
}

fn release() -> PublicRoom {
    PublicRoom {
        room_id: "room_release".into(),
        name: "Release".into(),
        teammate_ids: vec!["tm_wren".into(), "tm_booty".into()],
        created_at: "2026-09-23T04:30:00.000Z".into(),
        posts: vec![RoomPost {
            post_id: "post_1".into(),
            text: POST_TITLE.into(),
            at: "2026-09-23T04:31:00.000Z".into(),
            missions: [("tm_wren".to_owned(), "mission_wren".to_owned()), ("tm_booty".to_owned(), "mission_booty".to_owned())].into(),
            queued: Vec::new(),
            starting: Vec::new(),
            refused: Default::default(),
            to: Vec::new(),
        }],
        tasks: Vec::new(),
    }
}

fn empty_room(room_id: &str, name: &str, created_at: &str) -> PublicRoom {
    PublicRoom { room_id: room_id.into(), name: name.into(), teammate_ids: vec![], created_at: created_at.into(), posts: vec![], tasks: vec![] }
}

/// Each entry as Electron's test spells it: `room:<name>` for a room, the title for a conversation.
fn spelled(entries: &[ListEntry<'_>]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            ListEntry::Room { room, .. } => format!("room:{}", room.name),
            ListEntry::Conversation(mission) => mission.title.clone(),
        })
        .collect()
}

#[test]
fn is_one_row_for_its_answers_where_its_newest_answer_was() {
    // case: is one row for its answers, where its newest answer was
    let list = [
        titled("mission_other_new", "2026-09-23T05:00:00.000Z", "Fix the tests"),
        answer("mission_wren", "2026-09-23T04:32:00.000Z"),
        titled("mission_between", "2026-09-23T04:31:30.000Z", "Something else"),
        answer("mission_booty", "2026-09-23T04:31:20.000Z"),
    ];
    let rooms = [release()];
    let entries = with_rooms_folded(&list, &rooms);
    assert_eq!(spelled(&entries), ["Fix the tests", "room:Release", "Something else"]);
    let ListEntry::Room { answers, .. } = &entries[1] else { panic!("the second entry is the room") };
    assert_eq!(answers.iter().map(|m| m.mission_id.as_str()).collect::<Vec<_>>(), ["mission_wren", "mission_booty"]);
}

#[test]
fn finds_a_room_answer_that_was_replied_to_by_any_turn_of_the_conversation() {
    // case: finds a room answer that was replied to, by any turn of the conversation
    let mut replied = answer("mission_reply", "2026-09-23T04:40:00.000Z");
    replied.member_ids = vec!["mission_wren".into(), "mission_reply".into()];
    let list = [replied];
    let rooms = [release()];
    assert!(matches!(with_rooms_folded(&list, &rooms)[0], ListEntry::Room { .. }));
}

#[test]
fn keeps_a_room_nobody_has_posted_to_yet_placed_by_when_it_was_made() {
    // case: keeps a room nobody has posted to yet, placed by when it was made
    let list = [
        conversation("mission_running", Some("2026-09-23T04:00:00.000Z"), "Still going", "running"),
        titled("mission_new", "2026-09-23T05:00:00.000Z", "Newer"),
        titled("mission_old", "2026-09-23T04:10:00.000Z", "Older"),
    ];
    let rooms = [empty_room("room_fresh", "Fresh", "2026-09-23T04:45:00.000Z")];
    let entries = with_rooms_folded(&list, &rooms);
    assert_eq!(spelled(&entries), ["Still going", "Newer", "room:Fresh", "Older"]);
    let ListEntry::Room { answers, .. } = &entries[2] else { panic!("the third entry is the room") };
    assert!(answers.is_empty());
}

#[test]
fn leaves_every_other_conversation_as_it_was() {
    // case: leaves every other conversation as it was
    let list = [titled("a", "2026-09-23T05:00:00.000Z", "A"), titled("b", "2026-09-23T04:00:00.000Z", "B")];
    for rooms in [vec![], vec![release()]] {
        let entries = with_rooms_folded(&list, &rooms);
        assert!(entries.iter().all(|entry| matches!(entry, ListEntry::Conversation(_))));
        assert_eq!(spelled(&entries), ["A", "B"]);
    }
}

#[test]
fn are_newest_first_like_every_other_row() {
    // case: are newest first, like every other row
    let list = [titled("mission_old", "2026-09-20T00:00:00.000Z", "Old work")];
    let rooms = [
        empty_room("room_a", "Made first", "2026-09-23T01:00:00.000Z"),
        empty_room("room_b", "Made second", "2026-09-23T02:00:00.000Z"),
        empty_room("room_c", "Made third", "2026-09-23T03:00:00.000Z"),
    ];
    assert_eq!(spelled(&with_rooms_folded(&list, &rooms)), ["room:Made third", "room:Made second", "room:Made first", "Old work"]);
}

fn untimed(mission_id: &str) -> SidebarMission {
    conversation(mission_id, None, "x", "completed")
}

#[test]
fn is_its_newest_post_when_no_answer_has_a_time() {
    // case: is its newest post when no answer has a time
    let (wren, booty) = (untimed("mission_wren"), untimed("mission_booty"));
    assert_eq!(room_last_at(&release(), &[&wren, &booty]), "2026-09-23T04:31:00.000Z");
}

#[test]
fn is_its_newest_answer_when_that_came_after_the_post() {
    // case: is its newest answer when that came after the post
    let wren = conversation("mission_wren", Some("2026-09-23T04:35:00.000Z"), "x", "completed");
    let booty = conversation("mission_booty", Some("2026-09-23T04:33:00.000Z"), "x", "completed");
    assert_eq!(room_last_at(&release(), &[&wren, &booty]), "2026-09-23T04:35:00.000Z");
}

#[test]
fn is_its_making_only_when_nobody_has_posted_to_it() {
    // case: is its making only when nobody has posted to it
    let empty = PublicRoom { posts: vec![], ..release() };
    assert_eq!(room_last_at(&empty, &[]), "2026-09-23T04:30:00.000Z");
}

#[test]
fn ignores_a_time_that_is_not_one() {
    // case: ignores a time that is not one
    let wren = conversation("mission_wren", Some("not a time"), "x", "completed");
    assert_eq!(room_last_at(&release(), &[&wren]), "2026-09-23T04:31:00.000Z");
    let unposted = PublicRoom { posts: vec![], ..release() };
    assert_eq!(room_last_at(&unposted, &[&wren]), "2026-09-23T04:30:00.000Z");
}

// --- through the sidebar --------------------------------------------------------------------------------------------

fn mate(id: &str, name: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: "Custom".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }
}

fn listed(id: &str, title: &str, teammate: &str, updated: &str, state: &str) -> ConversationRow {
    ConversationRow { id: id.into(), title: title.into(), teammate: teammate.into(), started_by: "native".into(), state: state.into(), updated: updated.into() }
}

fn drawn(rt: &Runtime<State>) -> Vec<String> {
    let mut found: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            (key.starts_with("recent-") || (key.starts_with("sidebar-room-") && !key.starts_with("sidebar-room-title-") && !key.starts_with("sidebar-room-mark-") && !key.starts_with("sidebar-room-working-") && !key.starts_with("sidebar-room-dot-")))
                .then_some((e.rect[1], key))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, key)| key).collect()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("{key} is drawn"))
}

#[inline(never)]
fn release_sidebar_state(wren_state: &str) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_booty", "Booty")];
    s.recent = vec![
        listed("mission_other_new", "Fix the tests", "Wren", "2026-09-23T05:00:00.000Z", "completed"),
        listed("mission_wren", POST_TITLE, "Wren", "2026-09-23T04:32:00.000Z", wren_state),
        listed("mission_between", "Something else", "Booty", "2026-09-23T04:31:30.000Z", "completed"),
        listed("mission_booty", POST_TITLE, "Booty", "2026-09-23T04:31:20.000Z", "completed"),
    ];
    s.rooms.rooms = vec![release(), empty_room("room_fresh", "Fresh", "2026-09-22T00:00:00.000Z")];
    s
}

fn release_sidebar(wren_state: &str) -> Runtime<State> {
    let mut rt = Runtime::new(release_sidebar_state(wren_state), |s, _| sidebar(s, &Palette::new(true)), (crate::window_glass::SIDEBAR_WIDTH, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The open room is a `.lc-conv.is-active` row: it shows on a light Mac's glass as a conversation does, and the pointer
/// on it changes nothing (shell.css:19933-19941, the open rule after the hover's).
#[test]
fn the_open_room_shows_on_a_light_macs_glass_and_keeps_its_ground_under_the_pointer() {
    let mut s = State::default();
    s.demo = true;
    s.mac_glass = true;
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_booty", "Booty")];
    s.recent = vec![listed("mission_wren", POST_TITLE, "Wren", "2026-09-23T04:32:00.000Z", "completed")];
    s.rooms.rooms = vec![release(), empty_room("room_fresh", "Fresh", "2026-09-22T00:00:00.000Z")];
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = crate::room_screen::RoomView::Room("room_release".into());
    let mut rt = Runtime::new(s, |s, _| sidebar(s, &Palette::new(false)), (crate::window_glass::SIDEBAR_WIDTH, 1400.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let fill = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    assert_eq!(fill(&rt, "sidebar-room-room_release").fill, color("#1c1e1d").alpha(0.07));
    assert_eq!(fill(&rt, "sidebar-room-room_fresh").fill.a, 0.0);
    // What is painted on the row's own rectangle, before the pointer and under it.
    let painted = |rt: &Runtime<State>, key: &str| {
        let at = rect(rt, key);
        rt.instances.iter().filter(|i| i.rect.iter().zip(at).all(|(a, b)| (a - b).abs() <= 1.0)).map(|i| (i.fill, i.border)).collect::<Vec<_>>()
    };
    for (key, changes) in [("sidebar-room-room_release", false), ("sidebar-room-room_fresh", true)] {
        let before = painted(&rt, key);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(1.0);
        assert_eq!(painted(&rt, key) != before, changes, "{key} under the pointer: {before:?} then {:?}", painted(&rt, key));
    }
}

#[test]
fn the_sidebar_draws_a_room_as_one_row_among_its_conversations_and_opens_it() {
    let mut rt = release_sidebar("completed");
    assert_eq!(
        drawn(&rt),
        ["recent-mission_other_new", "sidebar-room-room_release", "recent-mission_between", "sidebar-room-room_fresh"],
        "the room where its newest answer was, its answers not drawn again, the empty one where its making puts it"
    );
    // No Rooms section of its own: the places list is the way to the Rooms screen.
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("sidebar-rooms")));
    // A conversation's row: one line, its name on the titles' x, the people glyph in the face's place.
    let room = rect(&rt, "sidebar-room-room_release");
    assert_eq!(room[3], 32.0);
    assert_eq!(rect(&rt, "sidebar-room-title-room_release")[0], rect(&rt, "conversation-title-mission_other_new")[0]);
    // Its dot's slot where a conversation's is, at the left (Sidebar.tsx `roomRow`: the quiet dot when nothing runs).
    assert_eq!(rect(&rt, "sidebar-room-dot-room_release")[0], rect(&rt, "conversation-dot-mission_other_new")[0]);
    // Electron's geometry: `.lc-conv` 6 in, the dot 6, the people mark 20 (`.lc-conv__room`), 6 between each, so the
    // title starts 44 into the row, and the row 14 in from the column (`.lc-sidebar__scroll` 8, `.lc-convlist` 6).
    let row = rect(&rt, "sidebar-room-room_release");
    assert_eq!(rect(&rt, "sidebar-room-dot-room_release")[0] - row[0], 6.0);
    assert_eq!(rect(&rt, "sidebar-room-title-room_release")[0] - row[0], 6.0 + 6.0 + 6.0 + 20.0 + 6.0);
    assert_eq!(row[0] - rect(&rt, "sidebar")[0], 14.0);
    assert_eq!(rect(&rt, "sidebar-room-mark-room_release")[2], 20.0);
    // Sidebar.tsx:1406: the pointer title is Open {name}; the previous member
    // words stay as the spoken description.
    let room_row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-room-room_release")).unwrap();
    assert_eq!(room_row.help.as_deref(), Some("Open Release"));
    let tree = rt.accessibility_tree();
    let spoken = tree.nodes.iter().find_map(|(_, n)| (n.author_id() == Some("sidebar-room-room_release")).then_some(n)).unwrap();
    assert_eq!(spoken.description(), Some("Release: a room with Wren and Booty"));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("sidebar-room-working-room_release")), "nothing in it works");
    let (x, y) = rt.find("sidebar-room-room_release").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(matches!(&rt.state.rooms.active, crate::room_screen::RoomView::Room(id) if id == "room_release"));
}

#[test]
fn a_room_whose_answer_is_working_works_and_stands_where_that_live_answer_does() {
    // Wren's answer is running: the list puts a live conversation first, so the room stands there, wearing the
    // working footprint (`lc-conv__working`) and its name's shimmer; the empty room does neither.
    let rt = release_sidebar("running");
    assert_eq!(drawn(&rt)[0], "sidebar-room-room_release");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sidebar-room-working-room_release")));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("sidebar-room-working-room_fresh")));
    // `.lc-conv__working` keeps the dot's 6 by 6 footprint, so a run starting never moves the room's name: it starts
    // 44 into the row, as a finished room's does.
    let working = rect(&rt, "sidebar-room-working-room_release");
    assert_eq!((working[2], working[3]), (6.0, 6.0));
    let row = rect(&rt, "sidebar-room-room_release");
    assert_eq!(rect(&rt, "sidebar-room-title-room_release")[0] - row[0], 6.0 + 6.0 + 6.0 + 20.0 + 6.0);
}

// case: speed pass (view_memo.rs `drew_shimmer`): a room whose answer works says, as its shimmering name is drawn, that
// the window has motion to keep, so the poll asks no list of its own; a room with nothing working says nothing
#[test]
fn a_working_rooms_shimmering_name_tells_the_window_it_drew_motion() {
    assert_eq!(release_sidebar("running").state.view_memo.shimmer(), Some(true), "the room's working name was drawn");
    assert_eq!(release_sidebar("completed").state.view_memo.shimmer(), None, "nothing in the list works");
}

#[test]
fn a_room_holding_the_open_conversation_is_drawn_however_far_down_the_list_it_is() {
    // Sidebar.tsx: `openAt` finds a room by any of its answers, and the list draws at least that far.
    let mut s = State::default();
    s.demo = true;
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_booty", "Booty")];
    let base = chrono::DateTime::parse_from_rfc3339("2026-09-24T00:00:00Z").unwrap();
    s.recent = (0..LIST_PAGE + 5)
        .map(|i| listed(&format!("m_{i}"), &format!("Conversation {i}"), "Booty", &(base - chrono::Duration::minutes(i as i64)).to_rfc3339(), "completed"))
        .collect();
    s.recent.push(listed("mission_wren", POST_TITLE, "Wren", "2026-09-23T04:32:00.000Z", "completed"));
    s.rooms.rooms = vec![release()];
    let mut open = Conversation::default();
    open.conversation_id = Some("mission_wren".into());
    s.conversations.insert("tm_wren".into(), open);
    let mut rt = Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (crate::window_glass::SIDEBAR_WIDTH, 8000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(drawn(&rt).iter().any(|k| k == "sidebar-room-room_release"), "the open answer's room is drawn past the first page");
    assert!(drawn(&rt).iter().any(|k| k == &format!("recent-m_{}", LIST_PAGE + 4)), "and every row above it");
}


// Sidebar.tsx:755: even an empty project has the same title on its menu.
#[test]
fn job207_project_menu_hover_says_rename_or_remove() {
    let mut rt = release_sidebar("completed");
    rt.update(|s, _| {
        s.org.groups.push(locust_core::groups::Group::new("g_test".into(), "Work".into(), "2026-09-23T04:00:00.000Z".into(), String::new(), None));
    });
    rt.frame(0.016);
    let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("group-menu-g_test")).unwrap();
    assert_eq!(menu.help.as_deref(), Some("Rename or remove this project"));
}

// Sidebar.tsx:817–832: the same room can be reached via its sidebar button.
#[test]
fn job227_sidebar_room_row_activates_by_tab_and_space() {
    let mut rt=Box::new(release_sidebar("completed"));rt.set_tab_visits_controls(true);
    for _ in 0..200{
        if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.focus_visible&&e.key.as_deref()==Some("sidebar-room-room_release")){break;}
        rt.key(rune::Key::Tab.into());rt.frame(0.016);
    }
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some("sidebar-room-room_release")));
    rt.key(rune::Key::Text(" ".into()).into());rt.frame(0.016);
    assert!(matches!(&rt.state.rooms.active,crate::room_screen::RoomView::Room(id) if id=="room_release"));
    let tree=rt.accessibility_tree();
    let current=|key:&str|tree.nodes.iter().find(|(_,n)|n.author_id()==Some(key)).unwrap().1.aria_current();
    assert_eq!(current("sidebar-room-room_release"),Some(rune::accesskit::AriaCurrent::Page));
    assert_eq!(current("sidebar-room-room_fresh"),None);
    for _ in 0..200{
        if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.focus_visible&&e.key.as_deref()==Some("sidebar-room-room_fresh")){break;}
        rt.key(rune::Key::Tab.into());rt.frame(0.016);
    }
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some("sidebar-room-room_fresh")));
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    assert!(matches!(&rt.state.rooms.active,crate::room_screen::RoomView::Room(id) if id=="room_fresh"));
}

// The menu now belongs to the actual window's shared overlay, not a
// child of the isolated sidebar. The original hover, focus and Space
// assertions below remain exactly the same.
#[inline(never)]
fn project_menu_window() -> Box<Runtime<State>> {
    let mut s = release_sidebar_state("completed");
    s.layout_pref = "wide".into();
    s.browser.initialized = true;
    let mut rt = Box::new(Runtime::new(s, crate::view, (1240.0, 860.0), Env::new(true, 1.0)));
    rt.on_key=Some(crate::on_key);
    rt.frame(0.0);
    rt
}

#[test]
fn job231_project_menu_waits_for_hover_or_keyboard_focus() {
    let mut rt = project_menu_window();
    rt.update(|s, _| s.org.groups.push(locust_core::groups::Group::new(
        "g_test".into(), "Work".into(), "2026-09-23T04:00:00.000Z".into(), String::new(), None)));
    rt.frame(0.0);
    rt.frame(1.0);
    let menu = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("group-menu-g_test")).unwrap();
    let hidden = menu(&rt);
    assert_eq!(hidden.label.as_deref(), Some("Actions for Work"));
    assert_eq!([hidden.rect[2], hidden.rect[3]], [24.0, 24.0]);
    assert!(hidden.opacity < 0.01);
    let head = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("group-head-g_test")).unwrap();
    let name=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("group-name-g_test")).unwrap();
    assert!((name.rect[1]+name.rect[3]/2.0-hidden.rect[1]-hidden.rect[3]/2.0).abs()<0.6,
        "the project name is centred beside its menu");
    rt.pointer_move(head.rect[0] + 2.0, head.rect[1] + head.rect[3] / 2.0);
    rt.frame(0.5);
    assert!(menu(&rt).opacity > 0.99);
    rt.pointer_move(-20.0, -20.0);
    rt.frame(0.5);
    rt.set_tab_visits_controls(true);
    for _ in 0..200 {
        if menu(&rt).focused { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.016);
    }
    rt.frame(0.5);
    assert!(menu(&rt).focused && menu(&rt).focus_visible);
    assert!(menu(&rt).opacity > 0.99);
    rt.key(rune::Key::Text(" ".into()).into());
    rt.frame(0.016);
    assert!(rt.find("group-menu-panel-g_test").is_some());
}

// Sidebar.tsx:821–831 and shell.css:19913–19942: a quiet room title
// reads like the ordinary conversation beside it, until hover or selection.
#[test]
fn job232_room_title_uses_quiet_ink_then_name_ink() {
    let mut rt=Box::new(release_sidebar("completed"));
    let l=crate::look::controls::Look::new(true);
    // ElementInfo.text_color is the ungrouped base; paint/content.rs mixes
    // the inherited hover-group tint into the actual glyphs afterwards.
    let ink=|rt:&Runtime<State>,expected:rune::Color|{
        let [x,y,w,h]=rect(rt,"sidebar-room-title-room_release");
        let painted=rt.instances.iter().find(|i| {
            let [gx,gy,gw,gh]=i.rect;
            i.params[1]==rune::render::KIND_GLYPH
                && (x..x+w).contains(&(gx+gw/2.0))
                && (y..y+h).contains(&(gy+gh/2.0))
        }).expect("the room title paints glyphs").fill;
        let expected=expected.premul(1.0);
        assert!(painted.iter().zip(expected).all(|(a,b)|(a-b).abs()<4e-3),"painted {painted:?}, expected {expected:?}");
    };
    ink(&rt,l.c("text-secondary"));
    let (x,y)=rt.find("sidebar-room-room_release").unwrap();
    rt.pointer_move(x,y);for _ in 0..12{rt.frame(0.05);}
    ink(&rt,l.c("text-name"));
    rt.pointer_move(-20.,-20.);for _ in 0..12{rt.frame(0.05);}
    ink(&rt,l.c("text-secondary"));
    let (x,y)=rt.find("sidebar-room-room_release").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
    assert!(matches!(rt.state.rooms.active,crate::room_screen::RoomView::Room(ref id) if id=="room_release"));
    rt.pointer_move(-20.,-20.);for _ in 0..12{rt.frame(0.05);}
    ink(&rt,l.c("text-name"));
}

// Sidebar.tsx:756–759, App.tsx:1135–1165 and shell.css:15898–15902:
// opening project actions positions a menu at the button, not a new list row.
#[inline(never)]
fn job259_project_window() -> Box<Runtime<State>> {
    let mut s = State::default();
    crate::scenes::org_sidebar_scene(&mut s);
    s.browser.initialized = true;
    let mut rt = Box::new(Runtime::new(s, crate::view, (1240.0, 860.0), Env::new(true, 1.0)));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0); rt.settle_all(); rt.frame(0.016);
    rt
}

#[test]
fn job259_open_project_actions_do_not_move_the_project_conversation() {
    let mut rt = job259_project_window();
    let before = rect(&rt, "conversation-open-sample-3");
    let trigger = "group-menu-grp_locust";
    let (x, y) = rt.find(trigger).expect("Actions for Locust");
    rt.pointer_move(x, y); rt.frame(0.016); rt.settle_all(); rt.frame(0.016);
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.path().contains(trigger)));
    rt.pointer_down(x, y); rt.pointer_up(x, y);
    rt.frame(0.016); rt.settle_all(); rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Project settings…")));
    assert_eq!(rect(&rt, "conversation-open-sample-3"), before,
        "the action menu floats; the first conversation stays where it was");
    rt.key(rune::Key::Escape.into());
    rt.frame(0.016); rt.settle_all(); rt.frame(0.016);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Project settings…")));
    assert_eq!(rect(&rt, "conversation-open-sample-3"), before);
}

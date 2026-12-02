//! The sidebar's presses that open, rename and remove conversations, each pressed again after the state it acts on has
//! changed and before the window draws again: what asks first, what is never removed twice, what a stale row can never
//! do. Electron, at 3f8b2e0b2: the row's `⋯` opens the conversation's own menu at the button's bottom-right
//! (Sidebar.tsx:1043-1053, `onMissionMenu(mission.missionId, { x: box.right, y: box.bottom })`), the same one a
//! right-click opens (Sidebar.tsx `onContextMenu`); its Delete says "Delete for good?" on the first press and deletes
//! every turn of the row on the second (App.tsx:1368-1388, ContextMenu.tsx `choose`); a renamed row's field commits once
//! and goes (Sidebar.tsx `renamingMissionId`, `onRenameDone`).
use super::*;
use crate::{org, store::Store};
use rune::{Env, Runtime};
use serde_json::json;

const VIEW: (f32, f32) = (900.0, 800.0);
const AT: &str = "2026-11-28T07:31:07.919Z";
/// The one row these tests remove, and the one beside it that must never go with it.
const GOES: &str = "m_press_goes";
const STAYS: &str = "m_press_stays";
/// App.tsx:1372 `confirmLabel: 'Delete for good?'`.
const ASKS: &str = "Delete for good?";

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Two conversations in this app's own record, listed in the sidebar.
fn seeded() -> (Fixture, Store, State) {
    let path = Fixture(std::env::temp_dir().join(format!(
        "locust-sidebar-press-{}-{}",
        std::process::id(),
        locust_core::invariants::unique_nanos()
    )));
    std::fs::create_dir_all(path.0.join("electron")).unwrap();
    let store = Store::new(path.0.join("native"), path.0.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": []})).unwrap();
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = State::default();
    s.data = Some(store.clone());
    s.org = org::load_org(&store);
    for (id, title) in [(GOES, "Fix the cart"), (STAYS, "Keep the tax table")] {
        std::fs::write(dir.join(format!("{id}.jsonl")), format!(
            "{}\n", json!({"recordType": "mission.created", "metadata": {"missionId": id, "prompt": title}})
        )).unwrap();
        s.recent.push(ConversationRow { id: id.into(), title: title.into(), teammate: String::new(),
            started_by: "native".into(), state: "completed".into(), updated: AT.into() });
        s.ledger_summaries.insert(id.into(), ledger::Summary {
            mission_id: id.into(), title: title.into(), created_at: AT.into(), updated: AT.into(), ..Default::default()
        });
    }
    (path, store, s)
}

/// The sidebar with the window's menu layer over it, as main.rs draws the two.
fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        s,
        |s, cx| {
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            let p = Palette::new(true);
            el().w_full().h_full().child(row().w_full().h_full().child(sidebar(s, &p))).children(crate::context_menu::view(s, &p, VIEW, measured))
        },
        VIEW,
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

/// A press as a hand makes it, with no frame after it: what it changes is not drawn before the next press lands.
fn press_now(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    press_now(rt, key);
    rt.frame(0.016);
}

fn live(store: &Store, id: &str) -> bool {
    store.ledger_dir().unwrap().join(format!("{id}.jsonl")).exists()
}

fn trashed(store: &Store, id: &str) -> bool {
    store.ledger_dir().unwrap().join(".trash").join(format!("{id}.jsonl")).is_file()
}

/// The `⋯` of `id`, shown as the pointer shows it.
fn dots_shown(rt: &mut Runtime<State>, id: &str) -> [f32; 4] {
    let hovered = id.to_owned();
    rt.update(move |s, _| s.recent_hover = Some(hovered));
    rt.frame(0.016);
    rt.frame(0.016);
    rect(rt, &format!("org-menu-open-{id}"))
}

#[test]
fn the_dots_open_the_rows_own_menu_at_their_corner_and_its_delete_asks_first() {
    let (_dir, store, s) = seeded();
    let mut rt = window(s);
    let dots = dots_shown(&mut rt, GOES);
    press(&mut rt, &format!("org-menu-open-{GOES}"));
    let menu = rt.state.row_menu.clone().expect("the `⋯` opens the conversation's menu");
    assert_eq!(menu.target, GOES);
    assert!((menu.x - (dots[0] + dots[2])).abs() < 0.5 && (menu.y - (dots[1] + dots[3])).abs() < 0.5,
        "hung from the button's bottom-right ({}, {}), not ({}, {})", dots[0] + dots[2], dots[1] + dots[3], menu.x, menu.y);
    assert!(rt.state.org_menu_id.is_none(), "no second menu of the sidebar's own");
    let delete = menu.items.iter().find(|i| i.action == "delete").expect("a Delete row");
    assert_eq!(delete.confirm_label.as_deref(), Some(ASKS));
    rt.frame(0.016);

    press(&mut rt, "row-menu-item-delete");
    assert!(live(&store, GOES) && !trashed(&store, GOES), "the first press only asks");
    assert_eq!(rt.state.row_menu.as_ref().and_then(|m| m.armed.as_deref()), Some("Delete"));
    rt.frame(0.016);
    let asked = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("row-menu-item-delete-label")).unwrap();
    assert_eq!(asked.text.as_deref(), Some(ASKS));

    press(&mut rt, "row-menu-item-delete");
    assert!(!live(&store, GOES) && trashed(&store, GOES), "the second press deletes");
    assert!(live(&store, STAYS) && !trashed(&store, STAYS), "and only the row it was opened on");
    assert!(rt.state.row_menu.is_none());
}

#[test]
fn presses_landing_before_the_window_draws_again_delete_once_and_nothing_beside_it() {
    let (_dir, store, s) = seeded();
    let mut rt = window(s);
    dots_shown(&mut rt, GOES);
    press(&mut rt, &format!("org-menu-open-{GOES}"));
    rt.frame(0.016);
    // Three presses on Delete with no frame between them: the first asks, the second deletes and closes the menu, the
    // third lands on a menu that is gone and does nothing (ContextMenu.tsx `choose`).
    for _ in 0..3 {
        press_now(&mut rt, "row-menu-item-delete");
    }
    rt.frame(0.016);
    assert!(trashed(&store, GOES) && !live(&store, GOES));
    assert!(live(&store, STAYS) && !trashed(&store, STAYS));
    assert!(rt.state.row_menu.is_none());
    assert_ne!(rt.state.status, locust_core::trash::ELECTRON_ONLY, "no second delete was tried on the row already gone");
    assert!(!matches!(rt.state.status_tone, StatusTone::Amber), "{}", rt.state.status);
}

#[test]
fn a_row_the_list_let_go_opens_nothing_and_no_menu() {
    let (_dir, store, s) = seeded();
    let mut rt = window(s);
    let gone = rt.state.recent.iter().find(|r| r.id == GOES).cloned().unwrap();
    // Each press lands on the row as last drawn, after the conversation left the list (deleted from the Conversations
    // screen, say) and before the window draws again; the frame after it runs the press against the list as it is now.
    let presses: [(&str, fn(&mut Runtime<State>, [f32; 4])); 3] = [
        ("the `⋯`", |rt, _| press_now(rt, &format!("org-menu-open-{GOES}"))),
        ("a right-click", |rt, row| {
            rt.secondary_down(row[0] + 40.0, row[1] + row[3] / 2.0);
            rt.secondary_up(row[0] + 40.0, row[1] + row[3] / 2.0);
        }),
        ("a press", |rt, _| press_now(rt, &format!("recent-{GOES}"))),
    ];
    for (what, pressed) in presses {
        dots_shown(&mut rt, GOES);
        let row = rect(&rt, &format!("recent-{GOES}"));
        rt.update(|s, _| s.recent.retain(|r| r.id != GOES));
        pressed(&mut rt, row);
        rt.frame(0.016);
        assert!(rt.state.row_menu.is_none(), "{what} on a row no longer listed opens no menu");
        assert!(rt.state.org_menu_id.is_none(), "{what} on a row no longer listed opens no menu of the sidebar's own");
        assert!(rt.state.ledger.is_none(), "{what} on a row no longer listed opens nothing");
        assert!(live(&store, GOES) && live(&store, STAYS));
        // The row comes back, drawn again, for the next press.
        let back = gone.clone();
        rt.update(move |s, _| s.recent.insert(0, back));
        rt.frame(0.016);
    }
}

#[test]
fn a_rename_saved_twice_before_its_field_goes_keeps_the_name_given() {
    let (_dir, store, mut s) = seeded();
    s.rename_id = Some(GOES.into());
    s.rename_draft.replace_text("Cart, shipped");
    let mut rt = window(s);
    press_now(&mut rt, "rename-save");
    press_now(&mut rt, "rename-save");
    rt.frame(0.016);
    assert_eq!(rt.state.org.titles.get(GOES).map(String::as_str), Some("Cart, shipped"));
    assert_eq!(org::load_org(&store).titles.get(GOES).map(String::as_str), Some("Cart, shipped"), "as written");
    assert!(rt.state.rename_id.is_none());
}

#[test]
fn a_rename_for_a_row_the_list_let_go_names_nothing() {
    let (_dir, store, mut s) = seeded();
    s.rename_id = Some(GOES.into());
    s.rename_draft.replace_text("Cart, shipped");
    let mut rt = window(s);
    rt.update(|s, _| s.recent.retain(|r| r.id != GOES));
    press_now(&mut rt, "rename-save");
    rt.frame(0.016);
    assert!(!rt.state.org.titles.contains_key(GOES));
    assert!(!org::load_org(&store).titles.contains_key(GOES), "nothing written for a row that is gone");
    assert!(rt.state.rename_id.is_none(), "and its field goes");
}

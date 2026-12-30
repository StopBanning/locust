//! A RIGHT-CLICK MENU STAYS IN THE WINDOW, and reads the way Claude's does (ContextMenu.tsx).
//!
//! Colin, 2026-09-22, with his menu beside the one the Claude app draws: "right click folding under window, also can
//! we clean it up a little bit like the one you use?" So: placed by `route_rows::place_menu` (flipped to the other side
//! of the pointer along whichever axis it would cross, held off the edge when neither side has room); no title bar,
//! what was clicked is the menu's accessible name; short rows with a real one-letter key drawn at the end; a hairline
//! between kinds of action; Delete in red and asking in place ("Delete for good?") before it acts; lists behind `›`;
//! a row that cannot be used now is greyed with its reason said out loud, never an arrow into a list that would
//! refuse. It closes on Escape and on a press anywhere else.

use super::*;
use locust_core::route_rows::place_menu;

/// How far left of the ⋯ button's right edge App.tsx opens the header's menu (`at.right - 220`, App.tsx:10445 at
/// 3f8b2e0b2); the menu itself is as wide as its longest row, between `MIN_WIDTH` and `MAX_WIDTH`.
pub(super) const MENU_WIDTH: f32 = 220.0;
/// `.lc-context` (shell.css:15898-15909): `min-width: 208px; max-width: 320px` under the global `border-box`
/// (shell.css:14), so the edge and the padding are inside them.
const MIN_WIDTH: f32 = 208.0;
const MAX_WIDTH: f32 = 320.0;
/// `.lc-context__sub` (shell.css:20800-20814): `min-width: 180px`, growing, and `max-height: 320px` with its own scroll.
const SUB_MIN_WIDTH: f32 = 180.0;
const SUB_MAX_HEIGHT: f32 = 320.0;
const PAD: f32 = 4.0;
/// `.lc-context__item` (shell.css:15911-15928): `padding: 4px 8px`, `border-radius: 5px`.
const ROW_PAD_Y: f32 = 4.0;
const ROW_PAD_X: f32 = 8.0;
const ROW_RADIUS: f32 = crate::look::shape::CONTEXT_MENU_ROW;
/// `.lc-context` and `.lc-context__sub` (:15898, :20800): `border-radius: 8px`.
const RADIUS: f32 = crate::look::shape::CONTEXT_MENU_SURFACE;
const ROW_H: f32 = 28.0;
/// Relative line height for `.lc-context__item` (shell.css:15924–15925).
const ROW_LEADING: f32 = 1.35;

fn row_face(l: &crate::look::controls::Look) -> rune::TextStyle {
    l.ty.control.lh(l.ty.control.size * ROW_LEADING)
}
const WHY_H: f32 = 17.0;
const SEP_H: f32 = 9.0;
/// How close a menu may come to the window's edge (ContextMenu.tsx `EDGE`).
const EDGE: f32 = 8.0;

/// One row (ContextMenuItem).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Item {
    pub(super) label: String,
    /// A real key while the menu is open, drawn upper case at the row's end.
    pub(super) shortcut: Option<char>,
    /// A list behind the row; choosing the row means choosing from it.
    pub(super) submenu: Option<Vec<Item>>,
    pub(super) checked: bool,
    /// Shown instead of `label` once pressed once: the second press acts.
    pub(super) confirm_label: Option<String>,
    pub(super) danger: bool,
    pub(super) divider_above: bool,
    pub(super) disabled_reason: Option<String>,
    pub(super) title: Option<String>,
    /// What choosing it does, handed to `run`.
    pub(super) action: String,
}

impl Item {
    pub(super) fn new(label: &str, action: &str) -> Item {
        Item { label: label.into(), action: action.into(), ..Item::default() }
    }
    pub(super) fn key(mut self, c: char) -> Item {
        self.shortcut = Some(c);
        self
    }
    pub(super) fn divided(mut self) -> Item {
        self.divider_above = true;
        self
    }
    pub(super) fn danger(mut self, confirm: &str) -> Item {
        self.danger = true;
        self.confirm_label = Some(confirm.into());
        self
    }
    pub(super) fn checked(mut self, on: bool) -> Item {
        self.checked = on;
        self
    }
    pub(super) fn list(mut self, entries: Vec<Item>) -> Item {
        self.submenu = Some(entries);
        self
    }
    pub(super) fn titled(mut self, words: String) -> Item {
        self.title = Some(words);
        self
    }
    pub(super) fn refused(mut self, why: Option<&str>) -> Item {
        self.disabled_reason = why.map(str::to_owned);
        self
    }
}

/// An open menu (ContextMenuState, with the armed item and the open list).
#[derive(Clone, Debug, Default)]
pub(super) struct MenuState {
    pub(super) x: f32,
    pub(super) y: f32,
    /// What was right-clicked: the menu's accessible name, not drawn.
    pub(super) title: String,
    /// The conversation it acts on.
    pub(super) target: String,
    /// The button it hangs from, when opened by a toolbar/rail button rather than a right-click.
    pub(super) anchor: Option<String>,
    pub(super) items: Vec<Item>,
    pub(super) armed: Option<String>,
    pub(super) open_sub: Option<String>,
    /// The project button it hung from is no longer drawn: "a menu that outlives the row it points at is pointing at
    /// nothing" (ContextMenu.tsx:27), so it is over, and does not come back with the button.
    pub(super) lost: std::cell::Cell<bool>,
    /// Where that button is has been read once: before that it is only not known yet.
    pub(super) placed: std::cell::Cell<bool>,
}

impl MenuState {
    /// The key of the list open beside one of its rows, as `view` draws it.
    pub(super) fn sub_key(&self) -> Option<String> {
        let label = self.open_sub.as_ref()?;
        let at = self.items.iter().rposition(|item| item.submenu.is_some() && item.disabled_reason.is_none() && item.label == *label)?;
        Some(format!("row-menu-sub-{}", row_names(&self.items)[at]))
    }
}

fn slug(label: &str) -> String {
    label
        .chars()
        .filter_map(|c| if c.is_ascii_alphanumeric() { Some(c.to_ascii_lowercase()) } else if c == ' ' { Some('-') } else { None })
        .collect()
}

/// Each row's name within its menu, no two alike: its label's slug, with the row's place after a point where the slug is
/// empty or a row above has it (ContextMenu.tsx:159,343,381 key a row by its whole label; a slug keeps only the Latin
/// letters of one, and holds no point of its own).
fn row_names(items: &[Item]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let plain = slug(&item.label);
        let taken = plain.is_empty() || names.contains(&plain);
        names.push(if taken { format!("{plain}.{i}") } else { plain });
    }
    names
}

fn row_height(item: &Item) -> f32 {
    if item.disabled_reason.is_some() { ROW_H + WHY_H } else { ROW_H }
}

/// The menu's size before it has been measured: rows, hairlines and padding.
pub(super) fn estimated_size(items: &[Item]) -> (f32, f32) {
    let mut h = PAD * 2.0 + 2.0;
    for (i, item) in items.iter().enumerate() {
        if item.divider_above && i > 0 {
            h += SEP_H;
        }
        h += row_height(item);
    }
    (MIN_WIDTH, h)
}

/// Where the row of `index` starts below the menu's top.
fn row_top(items: &[Item], index: usize) -> f32 {
    let mut y = PAD + 1.0;
    for (i, item) in items.iter().enumerate() {
        if item.divider_above && i > 0 {
            y += SEP_H;
        }
        if i == index {
            break;
        }
        y += row_height(item);
    }
    y
}

// App.tsx:1168–1188,1299–1321,1344–1349. Check again when a menu
// item acts, because a new receipt can arrive while the menu is open.
const STILL_STARTING: &str = "This conversation is still starting. It can be changed once its first receipt lands.";
const ASSIGN_RUNNING: &str = "Wait for the run to finish before handing it over.";
const SAVE_RUNNING: &str = "This is still running. It can be saved when it finishes.";
const NO_STEPS: &str = "Nothing here was typed by you, so there are no steps to replay.";

fn mission_active(s: &State, id: &str) -> bool {
    // App.tsx:1166–1168,1299–1321: an admitted run is already live,
    // even if the history row has not come back yet.
    s.recent.iter().any(|m| m.id == id && m.state == "running")
        || s.send_admitted_rows.iter().any(|row| (row.conversation == id || row.turn == id)
            && !row.listed_in(&s.recent))
        || s.ledger_summaries.get(id).is_some_and(|m| m.running)
        || s.flight.as_ref().is_some_and(|f| f.conversation_id.as_deref() == Some(id))
        || s.ledger.as_ref().is_some_and(|p| p.snapshot.tip == id && p.snapshot.running)
}

fn blocked(s: &State, id: &str, running: &'static str) -> Option<&'static str> {
    if id.starts_with("pending:") { Some(STILL_STARTING) }
    else if mission_active(s, id) { Some(running) }
    else { None }
}

fn assign_item(s: &State, id: &str) -> Option<Item> {
    if s.teammates.is_empty() { return None; }
    let owner = s.mission_owners.get(id);
    Some(Item::new("Assign to", "").refused(blocked(s, id, ASSIGN_RUNNING)).list(
        s.teammates.iter().map(|mate|
            Item::new(&mate.name, &format!("assign:{}", mate.id)).checked(owner == Some(&mate.id))
        ).collect()
    ))
}

fn save_routine_item(s: &State, id: &str) -> Item {
    let reason = blocked(s, id, SAVE_RUNNING).or_else(||
        (s.routines.read_saved)(id).and_then(|r| r.draft).is_none().then_some(NO_STEPS));
    Item::new("Save conversation as routine", "conversation:save-routine").key('s').divided().refused(reason)
}

/// The right-click menu for one sidebar conversation (App.tsx `openMissionMenu`), with the actions this window has.
pub(super) fn conversation_menu(s: &State, mission_id: &str, title: &str, at: (f32, f32)) -> MenuState {
    conversation_menu_at(s, mission_id, title, at, chrono::Local::now())
}

/// The same menu opened at `now` on the person's own clock: its snooze times are counted from then.
pub(super) fn conversation_menu_at(s: &State, mission_id: &str, title: &str, at: (f32, f32), now: chrono::DateTime<chrono::Local>) -> MenuState {
    let missions = sidebar::recent_missions(s);
    let row = missions.iter().find(|m| m.mission_id == mission_id);
    let keys = row.map(conversation_list::conversation_keys).unwrap_or_else(|| vec![mission_id.to_owned()]);
    let pinned = s.org.pins.iter().any(|k| keys.contains(k));
    let settled = row.is_some_and(|m| conversation_list::held_for(m, &s.org.settled).is_some());
    let live = row.is_some_and(|m| m.phase == "running");
    let group_of = keys.iter().find_map(|k| s.org.members.get(k)).map(|m| m.group_id.clone());
    let mut items = vec![
        Item::new("Open", "open").key('o'),
        Item::new("Open beside", "beside").key('b'),
        Item::new("Rename", "rename").key('r'),
        Item::new(if pinned { "Unpin" } else { "Pin to top" }, "pin").key('p'),
    ];
    if settled {
        items.push(Item::new("Bring back", "settle").key('k'));
    } else {
        items.push(Item::new("Settle", "settle").key('t'));
        items.push(Item::new("Snooze", "").list(
            settled::snooze_choices(now)
                .into_iter()
                .map(|choice| Item::new(&choice.label, &format!("snooze:{}", choice.until)))
                .collect(),
        ));
    }
    let mut groups: Vec<Item> = s
        .org
        .groups
        .iter()
        .map(|g| Item::new(&g.name, &format!("group:{}", g.group_id)).checked(group_of.as_deref() == Some(g.group_id.as_str())))
        .collect();
    groups.push(Item::new("Ungrouped", "group:").checked(group_of.is_none()));
    groups.push(Item::new("New project…", "new-project"));
    items.push(Item::new("Move to project", "").divided().list(groups));
    items.extend(assign_item(s, mission_id));
    items.push(save_routine_item(s, mission_id));
    items.push(Item::new("Save the record…", "save-record").key('e'));
    items.push(Item::new("Copy its record id", "copy-id").key('c'));
    items.push(
        Item::new("Delete", "delete")
            .key('d')
            .divided()
            .danger("Delete for good?")
            .refused(live.then_some("This is still running. Stop it first.")),
    );
    MenuState { x: at.0, y: at.1, title: title.to_owned(), target: mission_id.to_owned(), anchor: None, items, armed: None, open_sub: None, ..Default::default() }
}

/// The teammate's three shared actions, from App.tsx:966–992.
pub(super) fn open_teammate_menu(s: &mut State, id: &str, at: (f32, f32)) {
    let Some(mate) = s.teammates.iter().find(|mate| mate.id == id) else { return };
    let name = mate.name.clone();
    let count = s.data.as_ref().and_then(|store| locust_core::routines::list(store).ok())
        .and_then(|file| file["routines"].as_array().map(|rows| rows.iter().filter(|row| row["teammateId"] == id).count()))
        .unwrap_or(0);
    let words = if teammate_active(s, id) {
        "Remove, and stop what they are running?".to_owned()
    } else if count == 0 {
        "Remove for good?".to_owned()
    } else {
        format!("Remove, with {count} routine{}?", if count == 1 { "" } else { "s" })
    };
    rail::close(s);
    s.row_menu = Some(MenuState {
        x: at.0, y: at.1, title: name, target: id.to_owned(), anchor: None,
        items: vec![
            Item::new("Message them", "teammate:message").key('m'),
            Item::new("Edit", "teammate:edit").key('e'),
            Item::new("Remove teammate", "teammate:remove").divided().danger(&words),
        ],
        ..Default::default()
    });
}

fn teammate_active(s: &State, id: &str) -> bool {
    s.teammates.iter().any(|mate| mate.id == id && mate.busy)
        || s.opening_teammate.as_deref() == Some(id)
        || s.flight.as_ref().is_some_and(|flight| flight.teammate_id == id)
        || crate::send_away::starting_for(s, id)
        || sidebar::recent_missions(s).iter().any(|row| row.owner_id.as_deref() == Some(id) && locust_core::cover_activity::is_stoppable(&row.phase))
}

/// Whether a menu is open: one whose button is gone is over, though nothing has pressed it shut.
pub(super) fn is_open(s: &State) -> bool {
    s.row_menu.as_ref().is_some_and(|m| !m.lost.get())
}

/// Whether the window's menu is currently hung from `anchor`.
pub(super) fn is_anchored_to(s: &State, anchor: &str) -> bool {
    is_open(s) && s.row_menu.as_ref().and_then(|m| m.anchor.as_deref()) == Some(anchor)
}

// Sidebar.tsx:750–764 and App.tsx:1135–1165: project actions use
// the same ContextMenu as ordinary conversation actions, at the button's right/bottom.
pub(super) fn toggle_project_menu(s: &mut State, id: &str) {
    let anchor = format!("group-menu-{id}");
    if is_anchored_to(s, &anchor) {
        s.row_menu = None;
        return;
    }
    let Some(group) = s.org.groups.iter().find(|g| g.group_id == id) else { return };
    s.row_menu = Some(MenuState {
        title: group.name.clone(),
        target: id.to_owned(),
        anchor: Some(anchor),
        items: vec![
            Item::new("Project settings…", &format!("project:settings:{id}")).key('s'),
            Item::new("Rename", &format!("project:rename:{id}")).key('r'),
            Item::new("Remove project", &format!("project:remove:{id}"))
                .divided().danger("Remove for good?"),
        ],
        ..Default::default()
    });
}

/// The one open project's actual button, measured only while its menu is open.
pub(super) fn project_anchor(s: &State) -> Option<&str> {
    s.row_menu.as_ref()?.anchor.as_deref().filter(|anchor| anchor.starts_with("group-menu-"))
}

/// Preserve the stable project menu and item keys, including keyboard focus.
pub(super) fn panel_key(s: &State) -> String {
    if project_anchor(s).is_some() {
        return format!("group-menu-panel-{}", s.row_menu.as_ref().unwrap().target);
    }
    "row-menu".into()
}

fn top_item_key(menu: &MenuState, index: usize, name: &str) -> String {
    if let Some((action, id)) = menu.items[index].action.strip_prefix("project:").and_then(|a| a.split_once(':')) {
        return format!("group-{action}-{id}");
    }
    format!("row-menu-item-{name}")
}

/// The sidebar/rail `+` menu, drawn as the right-click menu is (App.tsx `openAddMenu`):
/// pressing the same `+` button while it is open closes it instead of reopening it.
pub(super) fn toggle_add_menu(s: &mut State, anchor: &str, box_rect: [f32; 4]) {
    if is_anchored_to(s, anchor) {
        s.row_menu = None;
        return;
    }
    let mut items = vec![
        Item::new("New teammate", "add:new-teammate").key('t'),
        Item::new("New room", "add:new-room").key('r'),
        Item::new("Import a conversation…", "add:import-conversation").key('i'),
    ];
    if !s.layout_compact.get() {
        items.push(Item::new("New project", "add:new-project").key('p'));
    }
    s.row_menu = Some(MenuState {
        x: box_rect[0],
        y: box_rect[1] + box_rect[3] + 4.0,
        title: "Add".into(),
        target: String::new(),
        anchor: Some(anchor.to_owned()),
        items,
        armed: None,
        open_sub: None,
        ..Default::default()
    });
}

/// The Memory page's "Tidy up…" (App.tsx:7956-7974 `openTidyMenu`): who reads the memories, 4px under the button's left
/// edge. Pressing the button again closes it.
pub(super) fn toggle_tidy_menu(s: &mut State, anchor: &str, box_rect: [f32; 4]) {
    if is_anchored_to(s, anchor) {
        s.row_menu = None;
        return;
    }
    let mut items: Vec<Item> = crate::people_panel::tidy_teammates(s)
        .map(|t| Item::new(&format!("Ask {}", t.name), &format!("tidy:{}", t.id)))
        .collect();
    if items.is_empty() {
        items.push(Item::new("Add a teammate first", "").refused(Some("A tidy pass is a teammate reading the memories.")));
    }
    s.row_menu = Some(MenuState {
        x: box_rect[0],
        y: box_rect[1] + box_rect[3] + 4.0,
        title: "Tidy up with".into(),
        target: String::new(),
        anchor: Some(anchor.to_owned()),
        items,
        armed: None,
        open_sub: None,
        ..Default::default()
    });
}

/// Does what `item` says (ContextMenu.tsx `choose`): a refused row or a list does nothing; a destructive row arms
/// on its first press and acts on its second.
pub(super) fn choose(s: &mut State, item: &Item, tx: &mut Tx) {
    let Some(menu) = s.row_menu.as_mut() else { return };
    if item.disabled_reason.is_some() {
        return;
    }
    if let Some((_, id)) = item.action.strip_prefix("project:").and_then(|a| a.split_once(':'))
        && (id != menu.target || !menu.items.iter().any(|current| current == item))
    {
        return;
    }
    if item.submenu.is_some() {
        // Opened by the press as by hover; a press does not close what hovering just opened under it.
        menu.open_sub = Some(item.label.clone());
        return;
    }
    if item.confirm_label.is_some() && menu.armed.as_deref() != Some(item.label.as_str()) {
        menu.armed = Some(item.label.clone());
        return;
    }
    // The second click of one double-click isn't a second decision
    // (ContextMenu.tsx:255–258).
    if item.confirm_label.is_some() && tx.press_clicks() > 1 { return; }
    let target = menu.target.clone();
    s.row_menu = None;
    run(s, &target, &item.action, tx);
}

fn run(s: &mut State, target: &str, action: &str, tx: &mut Tx) {
    if crate::reply_actions::run_inline_file_choice(s, target, action, tx) {
        return;
    }
    if crate::header_menu::run(s, action, tx) {
        return;
    }
    if crate::rail::run_needs_you_action(s, action, tx) {
        return;
    }
    match action {
        "" => {}
        "open" => peer_thread::open_mission_by_id(s, target.to_owned(), tx),
        "copy-id" => tx.copy(target.to_owned()),
        "conversation:save-routine" => {
            if blocked(s, target, SAVE_RUNNING).is_none() {
                crate::routines_panel::save_conversation(s, target);
            }
        }
        action if action.starts_with("assign:") => {
            assign_conversation(s, target, &action["assign:".len()..], tx);
        }
        action if action.starts_with("tidy:") => {
            crate::people_panel::ask_to_tidy(s, &action["tidy:".len()..], tx);
        }
        "teammate:message" => select_teammate(s, target, tx),
        "teammate:edit" => {
            if s.teammates.iter().any(|mate| mate.id == target) {
                crate::people_panel::open_edit(s, target);
            }
        }
        "teammate:remove" => crate::people_panel::request_remove(s, target),
        "add:new-teammate" => crate::people_panel::open_new(s),
        "add:new-room" => crate::room_screen::open_new(s),
        "add:import-conversation" => crate::import_dialog::open(s),
        action if action.starts_with("project:") => {
            let Some((verb, id)) = action["project:".len()..].split_once(':') else { return };
            if id != target { return; }
            let Some(group) = s.org.groups.iter().find(|g| g.group_id == id) else { return };
            match verb {
                "settings" => crate::group_settings_dialog::open(s, id),
                "rename" => {
                    s.rename_id = Some(format!("@rename-group:{id}"));
                    s.rename_draft.replace_text(&group.name);
                    s.rename_draft.focused = true;
                    tx.focus_key(format!("group-rename-input-{id}"));
                }
                "remove" => {
                    if let Some(store) = s.data.clone()
                        && let Err(words) = org::remove_group(&store, &mut s.org, id)
                    {
                        s.status = words;
                        s.status_tone = StatusTone::Amber;
                    }
                }
                _ => {}
            }
        }
        "add:new-project" => {
            s.rename_id = Some("@new-project:".into());
            s.rename_draft.clear();
            s.rename_draft.focused = true;
        }
        other => sidebar::apply_org_action(s, target, other),
    }
}

/// App.tsx:1051–1083. Persist first; if the shown record is the one
/// being assigned, keep it open (and keep its route and typed draft).
pub(super) fn assign_conversation(s: &mut State, id: &str, teammate_id: &str, tx: &mut Tx) {
    if let Some(reason) = blocked(s, id, ASSIGN_RUNNING) {
        s.status = reason.into();
        s.status_tone = StatusTone::Muted;
        return;
    }
    if s.mission_owners.get(id).is_some_and(|owner| owner == teammate_id) {
        return;
    }
    let Some(index) = s.teammates.iter().position(|mate| mate.id == teammate_id) else { return };
    if !s.recent.iter().any(|m| m.id == id) && !s.ledger_summaries.contains_key(id) { return; }
    let Some(store) = s.data.as_ref() else {
        s.status = "No native data folder for conversation organization.".into();
        s.status_tone = StatusTone::Amber;
        return;
    };
    if let Err(reason) = locust_core::people::assign_mission(store, teammate_id, id) {
        s.status = reason;
        s.status_tone = StatusTone::Amber;
        return;
    }
    s.mission_owners.insert(id.to_owned(), teammate_id.to_owned());
    // A list read before this move knows the old owner, and rows no longer ask the file again: read it afresh instead.
    crate::refresh_recent(s);
    let name = s.teammates[index].name.clone();
    if let Some(row) = s.recent.iter_mut().find(|row| row.id == id) {
        row.teammate = name.clone();
    }
    if crate::pages::is(s, crate::pages::Page::Conversation) {
        if let Some(pane) = &mut s.ledger {
            if pane.conversation.conversation_id.as_deref() == Some(id) || pane.snapshot.tip == id {
                let mut owner = s.teammates[index].clone();
                owner.runtime = pane.header.runtime.clone().or(owner.runtime);
                owner.model = pane.header.model.clone().or(owner.model);
                owner.account = pane.header.account.clone();
                owner.busy = false;
                pane.header = owner;
                s.selected = index;
            }
        } else if let Some(old) = s.teammates.get(s.selected)
            && s.conversations.get(&old.id).is_some_and(|c| c.conversation_id.as_deref() == Some(id))
            && let Some(conversation) = s.conversations.remove(&old.id)
        {
            s.conversations.insert(teammate_id.to_owned(), conversation);
            s.selected = index;
        }
    }
    s.row_notices.success(format!("Moved to {name}."), tx);
}

/// ContextMenu.tsx:264–302. The active panel owns the arrows; a refused
/// row is not a keyboard destination. Move actual Rune focus, not just the
/// painted selection. A pointer-opened submenu does not take focus.
fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(menu) = s.row_menu.as_ref().filter(|m| !m.lost.get()) else { return false };
    if event.mods.ctrl || event.mods.alt || event.mods.cmd {
        return false;
    }
    let names = row_names(&menu.items);
    let open = menu.open_sub.as_ref().and_then(|label| menu.items.iter()
        .rposition(|item| &item.label == label && item.submenu.is_some() && item.disabled_reason.is_none()));
    if matches!(event.key, Key::Left | Key::Escape) && let Some(i) = open {
        let trigger = top_item_key(menu, i, &names[i]);
        s.row_menu.as_mut().unwrap().open_sub = None;
        tx.focus_key(trigger);
        return true;
    }
    let focused = tx.focused();
    if matches!(event.key, Key::Right) {
        if let Some(i) = names.iter().enumerate().position(|(i,name)| focused == Some(top_item_key(menu,i,name).as_str()))
            && let Some(entries) = menu.items[i].submenu.as_ref()
            && menu.items[i].disabled_reason.is_none()
        {
            let first = entries.iter().position(|entry| entry.disabled_reason.is_none())
                .map(|pos| format!("row-menu-sub-item-{}", row_names(entries)[pos]));
            let label = menu.items[i].label.clone();
            s.row_menu.as_mut().unwrap().open_sub = Some(label);
            if let Some(first) = first {
                tx.focus_key(first.clone());
                tx.scroll_into_view(first);
            }
            return true;
        }
        return false;
    }
    if matches!(event.key, Key::Up | Key::Down | Key::Home | Key::End) {
        let (items, prefix) = if let Some(entries) = open.and_then(|i| menu.items[i].submenu.as_deref())
            .filter(|_| focused.is_some_and(|key| key.starts_with("row-menu-sub-item-")))
        {
            (entries, "row-menu-sub-item-")
        } else {
            (menu.items.as_slice(), "row-menu-item-")
        };
        let keys: Vec<_> = row_names(items).into_iter().zip(items).enumerate()
            .filter(|(_, (_, item))| item.disabled_reason.is_none())
            .map(|(i, (name, _))| if prefix == "row-menu-item-" {
                top_item_key(menu, i, &name)
            } else { format!("{prefix}{name}") }).collect();
        if !keys.is_empty() {
            let at = keys.iter().position(|key| focused == Some(key.as_str()));
            let next = match event.key {
                Key::Home => 0,
                Key::End => keys.len() - 1,
                Key::Down => at.map_or(0, |i| (i + 1) % keys.len()),
                Key::Up => at.map_or(keys.len() - 1, |i| (i + keys.len() - 1) % keys.len()),
                _ => unreachable!(),
            };
            tx.focus_key(keys[next].clone());
            tx.scroll_into_view(keys[next].clone());
        }
        return true;
    }
    let Key::Text(typed) = &event.key else { return false };
    let mut chars = typed.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return false };
    let Some(item) = menu.items.iter().find(|i| i.shortcut.is_some_and(|k| k.eq_ignore_ascii_case(&c))).cloned() else {
        return false;
    };
    choose(s, &item, tx);
    true
}

fn close(s: &mut State) {
    s.row_menu = None;
}

/// The list behind a row, its left edge at `at.0` (a pixel over the menu's right edge) and its top at `at.1`; `menu_left`
/// is the menu's own left edge, for the side it opens on when the right has no room.
fn sub_panel(l: &crate::look::controls::Look, menu: &MenuState, name: &str, parent: &Item, at: (f32, f32), menu_left: f32, win: (f32, f32)) -> El {
    let entries = parent.submenu.clone().unwrap_or_default();
    let h = (PAD * 2.0 + 2.0 + entries.len() as f32 * ROW_H).min(SUB_MAX_HEIGHT);
    // To the right of its row, to the left when the right would cross the window's edge (`.is-left`, its right edge a
    // pixel over the menu's left: `right: calc(100% - 1px)`); lifted by however much it would hang below the bottom.
    let to_left = at.0 + SUB_MIN_WIDTH > win.0 - EDGE;
    let below = at.1 + h - (win.1 - EDGE);
    let top = if below > 0.0 { at.1 - below.min((at.1 - EDGE).max(0.0)) } else { at.1 };
    let mut panel = sub_surface(l, col().key(format!("row-menu-sub-{name}")).role("menu").label(parent.label.clone()))
        .min_w(SUB_MIN_WIDTH)
        .max_h(SUB_MAX_HEIGHT)
        .focus_group()
        .scroll(ScrollSpec { stick_bottom: false });
    panel = if to_left { panel.pin(None, Some(top), Some(win.0 - (menu_left + 1.0)), None) } else { panel.absolute(at.0, top) };
    let _ = menu;
    for (name, entry) in row_names(&entries).into_iter().zip(entries) {
        let pick = entry.clone();
        let mut r = item_row(l, &format!("row-menu-sub-item-{name}"), &entry.label, false)
            .role("menuitemradio")
            .checked(entry.checked)
            .disabled(entry.disabled_reason.is_some())
            .focusable(entry.disabled_reason.is_none());
        if let Some(why) = &entry.disabled_reason {
            r = r.description(why.clone()).help(why.clone());
        } else {
            r = r.on_press_tx(move |s: &mut State, tx| choose(s, &pick, tx));
        }
        if entry.checked {
            // `.lc-context__tick` (shell.css:20821-20824): lime, at the row's own size.
            r = r.child(text("✓").key(format!("row-menu-tick-{name}")).font(row_face(l)).color(l.c("lime")).a11y_hidden());
        }
        panel = panel.child(r);
    }
    panel
}

/// `.lc-context` (shell.css:15898-15909): the second raised ground, a 1px `border-strong` edge, corners of 8 and the
/// popover's shadow, the same panel its lists open in.
fn surface(l: &crate::look::controls::Look, e: El) -> El {
    let mut e = e.padding(PAD).radius(RADIUS).fill(l.c("bg-raised-2")).border(1.0, l.c("border-strong")).border_layout();
    for shadow in l.t.shadows("shadow-popover") {
        e = e.box_shadow(shadow);
    }
    e
}

/// A submenu's own panel, as `.lc-context__sub` draws it: a step lighter than the menu (bg-raised-2), its 1px
/// border-strong edge the hairline where it overlaps the menu by a pixel, corners of 8 and the popover's shadow.
fn sub_surface(l: &crate::look::controls::Look, e: El) -> El {
    let edge = (1.0, l.c("border-strong"));
    #[cfg(test)]
    SUB_EDGE.with(|c| c.set(Some(edge)));
    let mut e = e.padding(PAD).radius(RADIUS).fill(l.c("bg-raised-2")).border(edge.0, edge.1).border_layout();
    for shadow in l.t.shadows("shadow-popover") {
        e = e.box_shadow(shadow);
    }
    e
}

#[cfg(test)]
thread_local! {
    /// The submenu's edge as last drawn: its width and colour, for the window's own tests (Rune does not list borders).
    pub(super) static SUB_EDGE: std::cell::Cell<Option<(f32, rune::Color)>> = const { std::cell::Cell::new(None) };
}

/// A row of the menu or of a list. Its pressed flash is `look::press`'s wash over its hover, let go over
/// `--lc-motion-press`: Electron's `.lc-context__item` has no `:active` rule (shell.css:15911-15977), so the chosen row
/// flashes as the quiet controls press (Big Brother, 6 Dec, M12), and the menu fades out with it.
fn item_row(l: &crate::look::controls::Look, key: &str, label: &str, danger: bool) -> El {
    let ink = if danger { l.c("red-text") } else { l.c("text-primary") };
    let hover = if danger { l.c("red-tint") } else { l.c("bg-selected") };
    let row = row()
        .key(key.to_owned())
        .role("menuitem")
        .label(label.to_owned())
        .w_full()
        .min_h(ROW_H)
        .px(ROW_PAD_X)
        .py(ROW_PAD_Y)
        .gap(16.0)
        .radius(ROW_RADIUS)
        .center_y()
        // The label's whole width counts toward the menu's (`.lc-context__label`, shell.css:15937-15944, cut with "…"
        // only past `max-width`), and the key or arrow sits at the row's end. A growing label would count for nothing.
        .justify_between()
        // The keyboard's place looks as the pointer's does (`.lc-context__item:focus-visible`, shell.css:15930-15935).
        .hover(hover)
        .hover_group_focus()
        .child(text(label.to_owned()).key(format!("{key}-label")).font(row_face(l)).color(ink).shrink().truncate());
    crate::look::press::pressed_wash(l, row, hover)
}

/// The open menu, drawn over the whole window: a press anywhere else closes it, Escape closes it, and it sits where
/// `place_menu` puts a menu of `measured` size (or its estimate, before it has been laid out) in a window `win` big.
pub(super) fn view(s: &State, p: &Palette, win: (f32, f32), measured: Option<(f32, f32)>) -> Option<El> {
    view_at(s, p, win, measured, None)
}

pub(super) fn view_at(s: &State, p: &Palette, win: (f32, f32), measured: Option<(f32, f32)>, project_at: Option<(f32, f32)>) -> Option<El> {
    let menu = s.row_menu.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    let size = measured.unwrap_or_else(|| estimated_size(&menu.items));
    let at = if project_anchor(s).is_none() { (menu.x, menu.y) } else {
        menu.lost.set(menu.lost.get() || (menu.placed.get() && project_at.is_none()));
        menu.placed.set(menu.placed.get() || project_at.is_some());
        project_at.filter(|_| !menu.lost.get())?
    };
    let (left, top) = place_menu(at, size, win);
    let mut list = crate::window_glass::frosted_surface(s, p.dark, surface(&l, col().key(panel_key(s)).role("menu").label(menu.title.clone())))
        .absolute(left, top)
        .min_w(MIN_WIDTH)
        .max_w(MAX_WIDTH)
        .focusable(true)
        .focus_group();
    let width = size.0;
    let mut sub = None;
    for ((i, item), name) in menu.items.iter().enumerate().zip(row_names(&menu.items)) {
        if item.divider_above && i > 0 {
            list = list.child(
                el().key(format!("row-menu-sep-{i}")).role("separator").h(1.0).mx(6.0).my(4.0).fill(l.c("border-hairline")),
            );
        }
        let key = top_item_key(menu, i, &name);
        let chosen = item.clone();
        if item.submenu.is_some() && item.disabled_reason.is_none() {
            // A row that opens a list rather than doing something: on hover as on press, as a submenu does everywhere.
            let open = menu.open_sub.as_deref() == Some(item.label.as_str());
            let hovered = item.label.clone();
            let mut r = item_row(&l, &key, &item.label, false)
                .expanded(open)
                .focusable(true)
                // `.lc-context__more` (shell.css:20793-20796): muted, at the row's own size.
                .child(text("›").key(format!("{key}-more")).font(row_face(&l)).color(l.c("text-muted")).a11y_hidden())
                .on_hover_change(move |s: &mut State, over, _| {
                    if over && let Some(m) = s.row_menu.as_mut() {
                        m.open_sub = Some(hovered.clone());
                    }
                })
                .on_press_tx(move |s: &mut State, tx| choose(s, &chosen, tx));
            if open {
                r = r.fill(l.c("bg-selected"));
                sub = Some(crate::window_glass::frosted_surface(s, p.dark, sub_panel(&l, menu, &name, item, (left + width - 1.0, top + row_top(&menu.items, i) - PAD - 1.0), left, win)));
            }
            list = list.child(r);
            continue;
        }
        let armed = menu.armed.as_deref() == Some(item.label.as_str());
        let shown = if armed { item.confirm_label.clone().unwrap_or_else(|| item.label.clone()) } else { item.label.clone() };
        let refused = item.disabled_reason.is_some();
        let mut r = item_row(&l, &key, &shown, item.danger && !refused);
        if let Some(c) = item.shortcut.filter(|_| !refused) {
            r = r.shortcut_hint(c.to_ascii_uppercase().to_string()).child(
                text(c.to_ascii_uppercase().to_string()).key(format!("{key}-key")).font(l.ty.mono.lh(l.ty.mono.size * ROW_LEADING)).color(l.c("text-muted")).a11y_hidden(),
            );
        }
        if let Some(why) = &item.disabled_reason {
            // Said out loud, not left in a tooltip: a greyed row whose reason only shows on hover reads as broken.
            r = col()
                .key(key.clone())
                .role("menuitem")
                .label(item.label.clone())
                .description(why.clone())
                .help(why.clone())
                .disabled(true)
                .w_full()
                .min_h(ROW_H)
                .px(ROW_PAD_X)
                .py(ROW_PAD_Y)
                .radius(ROW_RADIUS)
                .gap(1.0)
                .child(text(item.label.clone()).key(format!("{key}-label")).font(row_face(&l)).color(l.c("text-muted")).truncate())
                .child(text(why.clone()).key(format!("{key}-why")).font(l.ty.body.lh(l.ty.body.size * ROW_LEADING)).color(l.c("text-muted")).wrap());
        } else {
            if let Some(title) = &item.title { r = r.help(title.clone()); }
            r = r.focusable(true).on_press_tx(move |s: &mut State, tx| choose(s, &chosen, tx));
        }
        list = list.child(r);
    }
    let layer =
        el().key("row-menu-layer")
            .role("none")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(
                el().key("row-menu-scrim")
                    .role("none")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .on_press(close)
                    .on_secondary_press(|s: &mut State, _, _| close(s)),
            )
            .child(list)
            .children(sub)
            .on_key(on_key)
            .modal(false, close)
            .modal_scroll_anchor("row-menu-scrim");
    Some(if let Some(anchor) = &menu.anchor { layer.focus_return(anchor.clone()) } else { layer })
}

#[cfg(test)]
#[path = "context_menu_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "context_menu_look_tests.rs"]
mod look_tests;
#[cfg(test)]
#[path = "the_chosen_menu_row_flashes_tests.rs"]
mod the_chosen_menu_row_flashes_tests;

#[cfg(test)]
#[path = "conversation_actions_180_tests.rs"]
mod conversation_actions_180_tests;

//! App.tsx:1168–1188,1299–1352 at 3f8b2e0b2. Use the real sidebar and menu, not a hand-built menu.
use super::*;
use rune::{Env, Runtime};

fn draft(id: &str) -> Option<locust_core::routine_draft::Saved> {
    locust_core::routine_draft::saved_from(id, |id| {
        if !matches!(id, "menu_finished" | "menu_host" | "menu_live") { return None; }
        Some((ledger::Metadata {
            mission_id: id.into(), prompt: "Make the quarterly report.".into(),
            started_by_kind: (id == "menu_host").then(|| "routine".into()),
            ..Default::default()
        }, "completed".into()))
    })
}

fn state() -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.browser.initialized = true;
    s.demo = true;
    s.flight = None;
    s.ledger = None;
    s.recent = [
        ("menu_finished", "completed"),
        ("menu_host", "completed"),
        ("menu_live", "running"),
        ("pending:codec", "running"),
    ].into_iter().map(|(id, phase)| ConversationRow {
        id: id.into(), teammate: "Codec".into(), title: id.into(),
        state: phase.into(), started_by: "native".into(), updated: "2026-11-18T10:00:00Z".into(),
    }).collect();
    s.mission_owners.insert("menu_finished".into(), "codec".into());
    s.routines.read_saved = draft;
    s
}

fn mount(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    frame(&mut rt);
    rt
}

fn frame(rt: &mut Runtime<State>) { for _ in 0..8 { rt.frame(0.05); } }

fn el(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing mounted element {key}"))
}

fn context(rt: &mut Runtime<State>, target: &str) {
    let (x,y) = rt.find(&format!("conversation-open-{target}")).expect("sidebar conversation");
    rt.secondary_down(x,y); rt.secondary_up(x,y); frame(rt);
    assert_eq!(rt.state.row_menu.as_ref().unwrap().target, target);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing press target {key}"));
    rt.pointer_down(x,y); rt.pointer_up(x,y); frame(rt);
}

fn temporary_store() -> (crate::store::Store, std::path::PathBuf) {
    let home = std::env::temp_dir().join(format!("job180-assignment-{}", native::uuid_v4().unwrap()));
    let store = crate::store::Store::new(home.join("native"), home.join("electron")).unwrap();
    std::fs::create_dir_all(home.join("native")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [
            {"teammateId":"codec","name":"Codec","role":"Custom","createdAt":"2026-11-18T10:00:00Z"},
            {"teammateId":"argon","name":"Argon","role":"Custom","createdAt":"2026-11-18T10:00:00Z"},
            {"teammateId":"scout","name":"Scout","role":"Custom","createdAt":"2026-11-18T10:00:00Z"}
        ],
        "missionOwners":{"menu_finished":"codec"}
    })).unwrap();
    (store, home)
}

// App.tsx:1299–1321,1051–1083: one ordered roster, current owner ticked; assigning updates
// the clicked conversation and leaves a different open conversation alone.
#[test]
fn a17_the_real_assign_menu_ticks_the_owner_and_persists_the_clicked_conversation() {
    let (store, home) = temporary_store();
    let mut s = state();
    s.data = Some(store.clone());
    let mut rt = mount(s);
    let before = crate::page_shown(&rt.state);
    context(&mut rt,"menu_finished");
    press(&mut rt,"row-menu-item-assign-to");
    assert_eq!(el(&rt,"row-menu-tick-codec").text.as_deref(),Some("✓"));
    assert!(rt.find("row-menu-tick-argon").is_none());
    assert!(el(&rt,"row-menu-sub-item-codec").rect[1] < el(&rt,"row-menu-sub-item-argon").rect[1]);
    assert!(el(&rt,"row-menu-sub-item-argon").rect[1] < el(&rt,"row-menu-sub-item-scout").rect[1]);
    press(&mut rt,"row-menu-sub-item-argon");
    assert_eq!(locust_core::people::mission_owners(&store).unwrap().get("menu_finished").map(String::as_str),Some("argon"));
    assert_eq!(rt.state.mission_owners.get("menu_finished").map(String::as_str),Some("argon"));
    assert_eq!(crate::page_shown(&rt.state),before);
    context(&mut rt,"menu_finished");
    press(&mut rt,"row-menu-item-assign-to");
    assert_eq!(el(&rt,"row-menu-tick-argon").text.as_deref(),Some("✓"));
    // A mounted option captured before the engine begins must not write after it becomes live.
    rt.update(|s, _| s.recent.iter_mut().find(|row| row.id == "menu_finished").unwrap().state = "running".into());
    frame(&mut rt);
    press(&mut rt,"row-menu-sub-item-scout");
    assert_eq!(locust_core::people::mission_owners(&store).unwrap().get("menu_finished").map(String::as_str),Some("argon"));
    assert_eq!(rt.state.status, "Wait for the run to finish before handing it over.");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a17_starting_and_running_conversations_explain_why_assignment_cannot_open() {
    let mut rt = mount(state());
    for (target, reason) in [
        ("menu_live", "Wait for the run to finish before handing it over."),
        ("pending:codec", "This conversation is still starting. It can be changed once its first receipt lands."),
    ] {
        context(&mut rt,target);
        let assign = el(&rt,"row-menu-item-assign-to");
        assert!(!assign.focusable);
        assert_eq!(el(&rt,"row-menu-item-assign-to-why").text.as_deref(),Some(reason));
        assert!(rt.find("row-menu-item-assign-to-more").is_none());
        rt.key(rune::Key::Escape.into()); frame(&mut rt);
    }
}

// App.tsx:1338–1352 opens the editor for the clicked record, without saving a routine yet.
#[test]
fn a18_save_from_the_real_menu_opens_the_clicked_draft_without_leaving_the_page() {
    let mut rt = mount(state());
    let before = crate::page_shown(&rt.state);
    context(&mut rt,"menu_finished");
    assert_eq!(el(&rt,"row-menu-item-save-conversation-as-routine-key").text.as_deref(),Some("S"));
    press(&mut rt,"row-menu-item-save-conversation-as-routine");
    assert_eq!(crate::page_shown(&rt.state),before);
    assert_eq!(el(&rt,"routine-editor-title").text.as_deref(),Some("Save as routine"));
    assert_eq!(rt.state.routines.entry["teammateId"],"codec");
    assert_eq!(rt.state.routines.steps[0].text,"Make the quarterly report.");
}

#[test]
fn a18_host_words_and_active_turns_have_the_reference_refusals() {
    let mut rt = mount(state());
    for (id, reason) in [
        ("menu_host", "Nothing here was typed by you, so there are no steps to replay."),
        ("menu_live", "This is still running. It can be saved when it finishes."),
        ("pending:codec", "This conversation is still starting. It can be changed once its first receipt lands."),
    ] {
        context(&mut rt,id);
        assert_eq!(el(&rt,"row-menu-item-save-conversation-as-routine-why").text.as_deref(),Some(reason));
        assert!(!el(&rt,"row-menu-item-save-conversation-as-routine").focusable);
        rt.key(rune::Key::Text("s".into()).into()); frame(&mut rt);
        assert!(rt.state.routines.fields.is_empty());
        rt.key(rune::Key::Escape.into()); frame(&mut rt);
    }
}

// ContextMenu.tsx:159 keys a list's rows by their whole labels. Two names with no Latin letter in them are two rows, each
// ticked and pressed as itself.
#[test]
fn two_teammates_with_no_latin_letter_in_their_names_are_two_rows_of_the_assign_list() {
    let (store, home) = temporary_store();
    let mut s = state();
    s.data = Some(store.clone());
    for (id, name) in [("codec", "Юлия"), ("argon", "晓明")] {
        s.teammates.iter_mut().find(|mate| mate.id == id).unwrap().name = name.into();
    }
    let mut rt = mount(s);
    context(&mut rt, "menu_finished");
    press(&mut rt, "row-menu-item-assign-to");
    let row = |rt: &Runtime<State>, name: &str| {
        let rows: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "menuitemradio" && e.label.as_deref() == Some(name)).collect();
        assert_eq!(rows.len(), 1, "one row for {name}");
        rows[0].key.clone().unwrap()
    };
    let (owner, other) = (row(&rt, "Юлия"), row(&rt, "晓明"));
    assert_ne!(owner, other, "each row has a name of its own");
    press(&mut rt, &other);
    assert_eq!(rt.state.mission_owners["menu_finished"], "argon", "the second name's row hands it to the second teammate");
    let _ = std::fs::remove_dir_all(home);
}

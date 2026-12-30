//! Electron's `an-app-started-conversation-says-so-in-the-sidebar.test.tsx`, case by case, on the drawn sidebar and
//! conversation_list.rs's `conversation_source_matches` and `app_started_conversation`.
use super::*;
use crate::conversation_list::{ConversationSource, app_started_conversation, conversation_source_matches};

const AT: &str = "2026-10-11T05:00:00.000Z";

/// A turn of a conversation: `kind` is its `startedBy.kind`, `parent` the turn it continues.
fn turn(s: &mut State, id: &str, kind: Option<&str>, parent: Option<&str>, at: &str) {
    s.recent.push(ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Wren".into(),
        started_by: kind.unwrap_or("native").into(), state: "completed".into(), updated: at.into() });
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(), parent: parent.map(Into::into),
        created_at: at.into(), updated: at.into(), started_by_kind: kind.map(Into::into), ..Default::default()
    });
}

fn draw(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// The whole window, wide enough for the sidebar: the source list opens over it (main.rs `view`).
fn window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1300.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn rail_draw(mut s: State) -> rune::Runtime<State> {
    s.teammates.push(Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.rail_open = Some("tm_wren".into());
    let mut rt = rune::Runtime::new(s, |s, _| el().w_full().h_full()
        .children(crate::rail::flyout(s, &Palette::new(true), 18.0)), (600.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn marks(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "img" && e.key.as_deref().is_some_and(|k| k.starts_with("conversation-app-")))
        .filter_map(|e| e.key).collect()
}

fn said(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text.or(e.label)).collect::<Vec<_>>().join("\n")
}

fn listed(rt: &rune::Runtime<State>) -> Vec<String> {
    let mut rows: Vec<_> = rt.elements().into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("recent-")))
        .map(|e| (e.rect[1], e.key.unwrap().trim_start_matches("recent-").to_owned())).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, id)| id).collect()
}

fn press(rt: &mut rune::Runtime<State>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.032);
    rt.frame(1.0);
}

fn app_and_person() -> State {
    let mut s = State::default();
    s.demo = true;
    turn(&mut s, "from_app", Some("mcp"), None, AT);
    turn(&mut s, "from_person", None, None, "2026-10-11T04:00:00.000Z");
    s
}

#[test]
fn has_a_quiet_accessible_origin_mark_and_offers_the_source_filter() {
    // case: has a quiet accessible origin mark and offers the source filter
    let rt = draw(app_and_person());
    assert_eq!(marks(&rt), ["conversation-app-from_app"], "one plug, on the app-started row");
    let plug = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("conversation-app-from_app")).unwrap();
    assert_eq!((plug.role, plug.label.as_deref()), ("img", Some("Started by another app through Locust")));
    // Before the title, as a routine's clock is.
    let (plug_x, _) = rt.find("conversation-app-from_app").unwrap();
    let (title_x, _) = rt.find("conversation-title-from_app").unwrap();
    assert!(plug_x < title_x);
    assert!(!said(&rt).to_lowercase().contains("via app"), "no words after the title");
    let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-source-trigger")).expect("the source menu");
    assert_eq!((menu.role, menu.label.as_deref()), ("combobox", Some("Conversation source")));
    assert!(said(&rt).contains("All conversations"));
    // It opens a list of the three sources (`aria-haspopup="listbox"`), over the window.
    let mut rt = window(app_and_person());
    let (x, y) = rt.find("sidebar-source-trigger").unwrap();
    press(&mut rt, x, y);
    assert!(rt.elements().iter().any(|e| e.role == "listbox" && e.label.as_deref() == Some("Conversation source")));
    let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-source-content")).expect("the drawn select surface");
    assert_eq!(menu.border_width, 1.0);
    assert_eq!(menu.border, crate::look::controls::Look::new(true).c("border-strong"));

    let options: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "option").filter_map(|e| e.label.or(e.text)).collect();
    assert_eq!(options, ["All conversations", "Started here", "Via apps"]);
    // The compact rail flyout has the same accessible mark, before the conversation words.
    let compact = rail_draw(app_and_person());
    let plug = compact.elements().into_iter().find(|el| el.key.as_deref() == Some("rail-app-from_app")).unwrap();
    assert_eq!((plug.role, plug.label.as_deref()), ("img", Some("Started by another app through Locust")));
    assert!(compact.find("rail-app-from_app").unwrap().0 < compact.find("rail-title-from_app").unwrap().0);
    assert!(!said(&compact).contains("via app"));
}

#[test]
fn leaves_ordinary_rows_quiet_and_offers_no_unnecessary_filter() {
    // case: leaves ordinary rows quiet and offers no unnecessary filter
    let mut s = State::default();
    s.demo = true;
    turn(&mut s, "person", None, None, AT);
    let rt = draw(s);
    assert!(marks(&rt).is_empty());
    assert!(!said(&rt).contains("Started by another app"));
    assert!(!said(&rt).contains("Conversation source"));
    assert!(rt.find("sidebar-source-trigger").is_none());
    let compact = rail_draw(rt.state);
    assert!(compact.find("rail-row-person").is_some());
    assert!(compact.find("rail-app-person").is_none());
    assert!(!said(&compact).contains("Started by another app"));
}

fn mission(id: &str, app_started: bool) -> crate::conversation_list::SidebarMission {
    crate::conversation_list::SidebarMission { mission_id: id.into(), title: id.into(), phase: "completed".into(),
        last_at: Some(AT.into()), root_id: None, member_ids: vec![], owner_id: None, said: String::new(), nested_under: None,
        integrity_issue_count: 0, needs_you: false, app_started }
}

#[test]
fn filters_app_starts_independently_of_search_and_teammate_selection() {
    // case: filters app starts independently of search and teammate selection
    let (app, person) = (mission("app", true), mission("person", false));
    let kept = |source| [&app, &person].into_iter().filter(|m| conversation_source_matches(m, source)).map(|m| m.mission_id.as_str()).collect::<Vec<_>>();
    assert_eq!(kept(ConversationSource::All), ["app", "person"]);
    assert_eq!(kept(ConversationSource::App), ["app"]);
    assert_eq!(kept(ConversationSource::Person), ["person"]);
    // In the window: choosing a source narrows the list and says so, and a search narrows within it.
    let mut rt = window(app_and_person());
    assert_eq!(listed(&rt), ["from_app", "from_person"]);
    let choose = |rt: &mut rune::Runtime<State>, words: &str| {
        let (x, y) = rt.find("sidebar-source-trigger").unwrap();
        press(rt, x, y);
        let option = rt.elements().into_iter().find(|e| e.role == "option" && e.label.as_deref().or(e.text.as_deref()) == Some(words)).unwrap();
        press(rt, option.rect[0] + option.rect[2] / 2.0, option.rect[1] + option.rect[3] / 2.0);
    };
    choose(&mut rt, "Via apps");
    assert_eq!(rt.state.sidebar_source, ConversationSource::App);
    assert_eq!(listed(&rt), ["from_app"]);
    assert!(said(&rt).contains("Via apps · 1 of 2 conversations"), "{}", said(&rt));
    choose(&mut rt, "Started here");
    assert_eq!(listed(&rt), ["from_person"]);
    // The menu stays while it narrows, even once no app-started row is left to list.
    assert!(rt.find("sidebar-source-trigger").is_some());
    // A search inside Started here never brings an app's row back, and finds the person's own.
    let found = |s: &State| sidebar_missions_now(s).into_iter().map(|m| m.mission_id).collect::<Vec<_>>();
    rt.state.sidebar_query = TextEdit::new("from_app");
    assert!(found(&rt.state).is_empty());
    rt.state.sidebar_query = TextEdit::new("Conversation");
    assert_eq!(found(&rt.state), ["from_person"]);
    rt.state.sidebar_query = TextEdit::new("");
    choose(&mut rt, "All conversations");
    assert_eq!(listed(&rt), ["from_app", "from_person"]);
}

#[test]
fn keeps_the_first_turn_origin_when_either_the_app_or_person_follows_up_live_and_restored() {
    // case: keeps the first turn origin when either the app or person follows up, live and restored
    assert!(app_started_conversation(Some("mcp"), None, None));
    assert!(!app_started_conversation(None, None, None));
    assert!(!app_started_conversation(Some("mcp"), None, Some(None)));
    assert!(app_started_conversation(None, None, Some(Some("mcp"))));
    assert!(app_started_conversation(None, Some(Some("mcp")), None));
    assert!(!app_started_conversation(Some("mcp"), Some(None), None));
    assert!(!app_started_conversation(Some("routine"), None, None));
    // In the window: an app's conversation the person followed up keeps its plug; the person's one an app followed
    // up has none.
    let mut s = State::default();
    s.demo = true;
    turn(&mut s, "app_root", Some("mcp"), None, "2026-10-11T05:00:00.000Z");
    turn(&mut s, "app_reply", None, Some("app_root"), "2026-10-11T05:01:00.000Z");
    turn(&mut s, "person_root", None, None, "2026-10-11T04:00:00.000Z");
    turn(&mut s, "person_reply", Some("mcp"), Some("person_root"), "2026-10-11T04:01:00.000Z");
    let rt = draw(s);
    assert_eq!(listed(&rt), ["app_reply", "person_reply"], "one row each, on its latest turn");
    assert_eq!(marks(&rt), ["conversation-app-app_reply"]);
    let compact = rail_draw(rt.state);
    assert!(compact.find("rail-app-app_reply").is_some());
    assert!(compact.find("rail-row-person_reply").is_some());
    assert!(compact.find("rail-app-person_reply").is_none());
}

// case: sits in its own row, not in the faces narrowing slab
#[test]
fn the_source_picker_sits_below_search_in_its_own_row() {
    let mut s = app_and_person();
    // Draw the narrowing slab too: the chooser must not be a part of it.
    s.sidebar_query = TextEdit::new("Conversation");
    let rt = draw(s);
    let elements = rt.elements();
    let indexed = |key: &str| elements.iter().position(|e| e.key.as_deref() == Some(key)).expect(key);
    let trigger = &elements[indexed("sidebar-source-trigger")];
    let source_row = indexed("sidebar-source-row");
    let narrow = indexed("sidebar-faces-clear");
    assert_eq!(trigger.path.rsplit_once('/').unwrap().0, elements[source_row].path, "the chooser belongs to its own row");
    assert!(!elements[source_row].path.starts_with(&format!("{}/", elements[narrow].path)));
    let search = &elements[indexed("sidebar-search-box")];
    assert!(elements[source_row].rect[1] >= search.rect[1] + search.rect[3]);
    assert!(elements[source_row].rect[1] < elements[narrow].rect[1], "the chooser is nearer to search than the narrowing slab");
}

// case: has no slab of its own and lines its words up with the search box
#[test]
fn the_quiet_source_picker_lines_up_with_the_search_box() {
    let rt = draw(app_and_person());
    let elements = rt.elements();
    let named = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).expect(key);
    let frame = named("sidebar-source-row");
    let trigger = named("sidebar-source-trigger");
    let words = elements.iter().find(|e| e.text.as_deref() == Some("All conversations")).unwrap();
    let search = named("sidebar-search-box");
    assert_eq!(frame.fill, Color::TRANSPARENT, "the row has no filled slab");
    assert_eq!(trigger.fill, Color::TRANSPARENT, "the resting trigger has no filled slab");
    assert_eq!(words.rect[0], search.rect[0], "the words align with search's leading edge");
    assert_eq!(words.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));
}

// Job 259: Sidebar.tsx:1136–1142, Select.tsx:333, shell.css:13476–13480.
// The quiet source combobox has no layout border; the focus-only 3-point
// glow is still present in Electron. Prove the actual keyboard seat and the
// pixels outside the drawn trigger, not a declared style.
#[inline(never)]
fn render_source_focus(
    folder: &std::path::Path,
    name: &str,
    keys: Option<serde_json::Value>,
) -> (rune::text::pixel_compare::Image, serde_json::Value) {
    fn closed(s: &mut State) { crate::scenes::sidebar_sources_scene(s); s.appearance=Some(false); }
    fn open(s: &mut State) { crate::scenes::sidebar_sources_open_scene(s); s.appearance=Some(false); }
    const SCENES: &[(&str, fn(&mut State))] = &[("closed",closed),("open",open)];
    let png=folder.join(format!("{name}.png"));let tree=folder.join(format!("{name}.json"));
    let mut args=vec!["--scene".into(),if keys.is_some() {"open".into()} else {"closed".into()},
        "--theme".into(),"light".into(),"--size".into(),"1240x860".into(),"--scale".into(),"1".into(),
        "--at".into(),"1".into(),"--snap".into(),png.to_string_lossy().into_owned(),
        "--tree".into(),tree.to_string_lossy().into_owned()];
    if let Some(keys)=keys {
        let script=folder.join(format!("{name}-keys.json"));
        std::fs::write(&script,serde_json::to_vec(&keys).unwrap()).unwrap();
        args.extend(["--script".into(),script.to_string_lossy().into_owned()]);
    }
    crate::picture_render(SCENES,args);
    (rune::text::pixel_compare::Image::read_png(&png).unwrap(),serde_json::from_slice(&std::fs::read(tree).unwrap()).unwrap())
}

#[test]
fn the_source_selector_paints_a_glow_when_real_tab_closes_its_list_and_focuses_it() {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let i=NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
    let tmp=Temp(std::env::temp_dir().join(format!("locust-source-focus-{}-{i}",std::process::id())));
    std::fs::create_dir(&tmp.0).unwrap();
    let (normal,nt)=render_source_focus(&tmp.0,"normal",None);
    let (focused,ft)=render_source_focus(&tmp.0,"focused",Some(serde_json::json!([{"t":0.25,"type":"key","name":"Tab"}])));
    let (away,at)=render_source_focus(&tmp.0,"away",Some(serde_json::json!([{"t":0.25,"type":"key","name":"Tab"},{"t":0.55,"type":"key","name":"Tab"}])));
    let trigger=|t:&serde_json::Value| t["elements"].as_array().unwrap().iter()
        .find(|e| e["key"]=="sidebar-source-trigger").unwrap().clone();
    let n=trigger(&nt);let f=trigger(&ft);let a=trigger(&at);
    assert_eq!(n["rect"], f["rect"]);assert_eq!(n["rect"], a["rect"]);
    assert_eq!(f["focused"], true);assert_eq!(f["focusVisible"],true);assert_eq!(f["expanded"],false);
    assert_eq!(n["focused"],false);assert_eq!(a["focused"],false);
    let rect:[f64;4]=std::array::from_fn(|i|f["rect"][i].as_f64().unwrap());
    let pixel=|im:&rune::text::pixel_compare::Image,x:usize,y:usize| {
        let at=(y*im.width as usize+x)*3;[im.rgb[at],im.rgb[at+1],im.rgb[at+2]]
    };
    let y=rect[1].round() as usize-2;let x=(rect[0]+rect[2]*0.5).round() as usize;
    let mut matching=0;
    for xx in x-8..=x+8 {
        let before=pixel(&normal,xx,y);let actual=pixel(&focused,xx,y);
        let expected: [u8;3]=std::array::from_fn(|i| (f64::from(before[i])*0.95+[28.0,30.0,29.0][i]*0.05).round() as u8);
        assert_eq!(pixel(&away,xx,y),before,"focus glow goes away when Tab moves on");
        if actual!=before && actual.iter().zip(expected).all(|(&a,b)|a.abs_diff(b)<=2){matching+=1;}
    }
    assert!(matching>=12,"the actual three-point focus glow must appear over the normal sidebar plate; matched {matching} of 17 pixels");
}

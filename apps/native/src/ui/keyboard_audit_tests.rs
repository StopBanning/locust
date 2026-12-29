//! Job227 D: the mounted controls' actual keyboard and accessibility routes.
//! This read-only census never runs a control callback. In particular a Send,
//! Delete, Connect, or Restore discovered here is not pressed.
use super::*;
use super::layout_audit_tests::{routine_fixture,compared_fixture,room_fixture,scout_fixture};
use std::collections::HashMap;
use serde_json::Value;
use rune::{Runtime, Env};

const SIZE: (f32,f32)=(1120.,720.);
fn settle(rt:&mut Runtime<State>){rt.frame(0.016);rt.settle_all();rt.frame(0.016);}
fn flag(v:&Value,field:&str)->bool {v[field].as_bool()==Some(true)}
fn words<'a>(v:&'a Value,field:&str)->&'a str {v[field].as_str().unwrap_or("")}
fn clean(s:&str)->String{s.replace(['\t','\r','\n']," ")}
fn control(v:&Value)->bool {flag(v,"primary")||flag(v,"double")||flag(v,"input")||flag(v,"focusable")||flag(v,"ax_click")||flag(v,"ax_disabled")}

/// Scenes with nothing to press or type in.
const NO_CONTROLS:&[&str]=&["icons","icons-light"];
/// The gaps each scene had on 28 Dec 2026 (keyboard_audit_known.txt). A scene may have fewer, never more.
fn known_gaps()->HashMap<(String,String),usize>{
    include_str!("keyboard_audit_known.txt").lines().filter(|l|!l.starts_with('#')&&!l.trim().is_empty()).map(|l|{
        let mut p=l.split('\t');
        let (scene,gap,n)=(p.next().unwrap(),p.next().unwrap(),p.next().unwrap().parse().unwrap());
        ((scene.to_owned(),gap.to_owned()),n)
    }).collect()
}
const GAPS:&[&str]=&["NO_AX_ROLE","NO_AX_NAME","NO_AX_ACTIVATION","NO_FOCUS","NO_TAB","NO_STANDARD_ENTER","NO_STANDARD_SPACE",
    "CUSTOM_ENTER_UNPROVEN","DOUBLE_ONLY","DUPLICATE_NAME"];

fn inspect(rt:&Runtime<State>,name:&str){
    let rows=rt.keyboard_audit();
    let mut found=HashMap::<&str,usize>::new();
    let elements=rt.elements();
    let by_path:HashMap<_,_>=elements.iter().map(|e|(e.path.as_str(),e)).collect();
    let mut names=HashMap::<(String,String),Vec<String>>::new();
    let mut count=0;
    for r in rows.iter().filter(|r|control(r)){
        let path=words(r,"path");
        let Some(e)=by_path.get(path) else {continue};
        let role=words(r,"ax_role");let label=words(r,"ax_name").trim();
        let allowed=flag(r,"allowed");
        let reachable=flag(r,"reachable");
        let primary=flag(r,"primary");
        let input=flag(r,"input");
        let disabled=flag(r,"ax_disabled");
        let mut tags=Vec::new();
        if !allowed {
            if flag(r,"ax_click")||flag(r,"ax_focus")||flag(r,"focusable")||!r["tab"].is_null(){
                tags.push("BEHIND_MODAL_REACHABLE");
            } else {tags.push("BLOCKED");}
        } else if !reachable {tags.push("NOT_DRAWN");}
        else if disabled {tags.push("DISABLED");}
        else {
            count+=1;
            if role.is_empty() {tags.push("NO_AX_ROLE");}
            if label.is_empty() {tags.push("NO_AX_NAME");}
            if primary&&!flag(r,"ax_click") {tags.push("NO_AX_ACTIVATION");}
            if !flag(r,"focusable") {tags.push("NO_FOCUS");}
            if flag(r,"focusable")&&r["tab"].is_null()&&r["group"].is_null(){tags.push("NO_TAB");}
            // The two step-owner seats in these seeded editors have an actual
            // mounted Enter proof in job228_routine_step_mode_copy_and_goal...
            // below. A custom key handler is not generally considered proven.
            let proved_step_enter = role == "combo-box" && e.role == "combobox" && flag(r,"custom_key")
                && matches!(e.key.as_deref(),Some("routine-step-who-0" | "routine-step-who-1"));
            if primary&&!input&&!flag(r,"enter")&&!proved_step_enter {
                tags.push(if flag(r,"custom_key"){"CUSTOM_ENTER_UNPROVEN"}else{"NO_STANDARD_ENTER"});
            }
            if primary&&!input&&!flag(r,"space"){tags.push("NO_STANDARD_SPACE");}
            if flag(r,"double")&&!primary {tags.push("DOUBLE_ONLY");}
            if !label.is_empty() {
                let mut owner=e.parent;
                let mut card=None;
                while let Some(i)=owner{
                    let a=&elements[i];
                    if let Some(key)=a.key.as_deref()&& (key.contains("card")||key.contains("dialog")||key.contains("reply")||key.contains("menu")){
                        card=Some(a.path.clone());break;
                    }
                    owner=a.parent;
                }
                if let Some(card)=card {names.entry((card,label.to_owned())).or_default().push(path.to_owned());}
            }
            if tags.is_empty(){tags.push("STANDARD_ROAD");}
        }
        for tag in &tags {*found.entry(*tag).or_default()+=1;}
        eprintln!("KEYBOARD_CONTROL\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            name, clean(path), clean(words(r,"key")),clean(role),clean(label),
            r["tab"], clean(words(r,"group")),clean(words(r,"modal")),tags.join(","));
    }
    for ((card,name_in_card),members) in names {
        if members.len()>1 {
            *found.entry("DUPLICATE_NAME").or_default()+=1;
            eprintln!("KEYBOARD_DUPLICATE\t{name}\t{}\t{}\t{}",clean(&card),clean(&name_in_card),members.join(" | "));
        }
    }
    eprintln!("KEYBOARD_CASE\t{name}\t{count}\t{}",rows.len());
    // What the census found is held to: something to press, nothing reachable behind a dialog, and no more gaps in
    // a control's name, focus, Return or Space than the scene had.
    let known=known_gaps();
    let mut worse=Vec::new();
    if count==0&&!NO_CONTROLS.contains(&name){worse.push(format!("{name}: nothing here can be pressed or typed in"));}
    if let Some(n)=found.get("BEHIND_MODAL_REACHABLE"){worse.push(format!("{name}: {n} controls behind the open dialog are still reachable"));}
    for gap in GAPS {
        let (now,was)=(found.get(gap).copied().unwrap_or(0),known.get(&(name.to_owned(),(*gap).to_owned())).copied().unwrap_or(0));
        if now>was {worse.push(format!("{name}\t{gap}\t{now} (was {was})"));}
    }
    assert!(worse.is_empty(),"the keyboard census got worse:\n{}",worse.join("\n"));
}

#[inline(never)]
fn mount(name:&str,fixture:impl FnOnce(&mut State),open:Option<&str>){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    locust_core::teammate_tooltip::remember_own_models(std::iter::empty());
    let mut s=State::default();
    fixture(&mut s);
    s.demo=true;s.browser.initialized=true;s.reduced_motion.set(true);
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,SIZE,Env::new(dark,1.),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    settle(&mut rt);
    // Only known harmless dialog openers from the existing mounted layout
    // fixtures. Never press Save, Run within a dialog, Send, Remove, or Restore.
    if let Some(key)=open{
        let Some((x,y))=rt.find(key)else{panic!("{name}: the fixture's opener {key} is not on screen");};
        rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    }
    rt.pointer_leave();settle(&mut rt);
    inspect(&rt,name);
}

fn named(shard:usize){
    for (i,(name,scene)) in SCENES.iter().enumerate(){
        if i%12!=shard {continue;}
        if name.starts_with("replay"){eprintln!("KEYBOARD_INACCESSIBLE\t{name}\tsaved exchange not a fixture");continue;}
        mount(name,*scene,None);
    }
}
macro_rules! shards {($($name:ident=$n:expr),*)=>{$(#[test]fn $name(){named($n);})*}}
shards!(job227_keyboard_sweep_00=0,job227_keyboard_sweep_01=1,job227_keyboard_sweep_02=2,
    job227_keyboard_sweep_03=3,job227_keyboard_sweep_04=4,job227_keyboard_sweep_05=5,
    job227_keyboard_sweep_06=6,job227_keyboard_sweep_07=7,job227_keyboard_sweep_08=8,
    job227_keyboard_sweep_09=9,job227_keyboard_sweep_10=10,job227_keyboard_sweep_11=11);

#[test]
fn job227_keyboard_sweep_settings(){
    for page in settings_pages::SETTINGS_PAGES {
        let name=format!("settings:{}",page.id.as_str());
        mount(&name,|s|{
            team_scene(s);pages::show(s,pages::Page::Settings);
            s.settings_panel.page=Some(page.id);
        },None);
    }
}

#[test]
fn job227_keyboard_sweep_dialogs(){
    for (name,key) in [("routine-new","routine-new"),("routine-edit","routine-edit-rt_review"),
        ("routine-run","routine-run-rt_review"),("routine-templates","routine-templates-open"),("routine-export","routine-export-rt_review")]{
        mount(name,routine_fixture,Some(key));
    }
    mount("feedback",|s|{team_scene(s);s.feedback_dialog.suppress_os_open=true;feedback_dialog::open(s,None);},None);
    mount("quit-guard",|s|{team_scene(s);s.quit_guard.open=true;s.quit_guard.message="A teammate is still working.".into();s.quit_guard.detail="Synthetic detail".into();},None);
    mount("new-teammate",|s|{people_scene(s);people_panel::edit(s,None);},None);
    mount("tune",|s|{team_scene(s);s.tune_card=Some(tune_teammate::sample_card("codex"));},None);
    mount("import",|s|{
        use locust_core::session_import::{ImportRuntime,ImportableSession};
        team_scene(s);s.import_dialog.open=true;
        s.import_dialog.sessions=Some(vec![ImportableSession{runtime:ImportRuntime::Claude,session_id:"synthetic".into(),title:"A sample session".into(),cwd:"/sample/workspace".into(),folder_name:"workspace".into(),updated_at:"2026-11-29T14:00:00Z".into(),bytes:10,open_now:false,folder_missing:false}]);
    },None);
}
#[test]
fn job227_keyboard_sweep_panels(){
    mount("compare-list",|s|{compared_fixture(s,false);s.compare.active_id=None;},None);
    mount("compare-three-columns",|s|compared_fixture(s,false),None);
    mount("compare-blind-three-columns",|s|compared_fixture(s,true),None);
    mount("room-list",|s|room_fixture(s,true),None);
    mount("room-conversation",|s|room_fixture(s,false),None);
    mount("room-side-by-side",|s|{room_fixture(s,false);s.rooms.side_by_side=true;},None);
    mount("new-room",|s|{team_scene(s);room_screen::open_new(s);},None);
    mount("side-chat",|s|{ledger_transcript_scene(s);s.side_chat=Some(side_chat::presentation_side_fixture("audit-side"));},None);
    mount("terminal-command",terminal_panel::seed_command_scene,None);
    mount("scout-ready-card",scout_fixture,None);
    mount("scout-invite",|s|{scout_fixture(s);s.scout.invite_open=true;},None);
    mount("scout-settings",|s|{scout_fixture(s);pages::show(s,pages::Page::Settings);s.settings_panel.page=Some(settings_pages::SettingsPageId::App);},None);
    mount("group-settings",|s|{org_sidebar_scene(s);if let Some(group)=s.org.groups.first(){let id=group.group_id.clone();group_settings_dialog::open(s,&id);}},None);
    mount("folder-confirmation",|s|{team_scene(s);s.home.folder_path=Some("/".into());folder_confirmation::hold_send(s);},None);
}


#[inline(never)]
fn window(fixture: fn(&mut State))->Box<Runtime<State>> {
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut s=State::default();fixture(&mut s);
    s.demo=true;s.browser.initialized=true;s.reduced_motion.set(true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1215.,800.),Env::new(true,1.),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.on_key=Some(crate::on_key);rt.set_tab_visits_controls(true);settle(&mut rt);rt
}
fn press_key(rt:&mut Runtime<State>,key:Key){rt.key(key.into());settle(rt);}
fn focused(rt:&Runtime<State>)->Option<rune::ElementInfo>{rt.elements().into_iter().find(|e|e.focused&&!e.exiting)}
fn tab_to(rt:&mut Runtime<State>,name:&str)->rune::ElementInfo {
    for _ in 0..120 {
        if let Some(e)=focused(rt)&&e.key.as_deref()==Some(name)&&e.focus_visible{return e;}
        press_key(rt,Key::Tab);
    }
    panic!("Tab never reached {name}, last {:?}",focused(rt).map(|e|e.path));
}
fn info(rt:&Runtime<State>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}

// ChangesPanel.tsx:338–353 renders a folder as an ordinary named button.
#[test]
fn job227_a_changes_folder_has_a_named_keyboard_disclosure_in_the_full_page(){
    let mut rt=window(changes_panel::scene);
    let key="changes-tree-folder-src/";
    let folder=tab_to(&mut rt,key);
    assert_eq!(folder.role,"button");assert_eq!(folder.label.as_deref(),Some("Folder src"));
    assert_eq!(folder.expanded,Some(true));
    assert!(rt.accessibility_json().to_string().contains("Folder src"));
    assert!(rt.find("changes-tree-file-0").is_some());
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(info(&rt,key).expanded,Some(false));
    assert!(rt.find("changes-tree-file-0").is_none(),"only the folder's rows were folded");
    assert!(info(&rt,key).focused && info(&rt,key).focus_visible);
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(info(&rt,key).expanded,Some(true));
    assert!(rt.find("changes-tree-file-0").is_some());
}

// ThreadItems.tsx:446–452 has a plain code block, unlike Native's additional
// copy control. Native's existing code action must have its own name and Tab
// road (CopyButton.tsx:41–46 names the subject of other copy controls).
#[test]
fn job227_a_code_blocks_own_copy_is_named_tab_reachable_and_copies_only_code(){
    let mut rt=window(reply_code_scene);
    let board=rune::clipboard::memory();rt.use_clipboard(&board);
    let code=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref().is_some_and(|k|k.starts_with("reply-code-copy-"))).expect("code block's own copy");
    let key=code.key.unwrap();
    let chosen=tab_to(&mut rt,&key);
    assert_eq!(chosen.role,"button");assert!(chosen.focus_visible);
    assert!(chosen.label.as_deref().is_some_and(|label|label.starts_with("Copy code block ")));
    assert!(rt.accessibility_json().to_string().contains(chosen.label.as_deref().unwrap()));
    press_key(&mut rt,Key::Text(" ".into()));
    let got=board.text().expect("the block's own copy put bytes on the memory clipboard");
    assert!(got.starts_with("const total = items.reduce("));
    assert!(got.contains("keep every character"));
    assert!(!got.contains("The total now keeps the original price."));
}

// Actual shortcut opens a harmless nested modal. No activation of a palette
// action, account, filesystem, Send, or other external effect.
#[test]
fn job227_nested_dialog_escape_restores_the_frontmost_opener_then_the_original_field(){
    let mut rt=window(ledger_transcript_scene);
    tab_to(&mut rt,"composer");
    let shortcut=|rt:&mut Runtime<State>,key:char|{
        rt.key(KeyEvent{key:Key::Command(key),mods:rune::Mods{cmd:true,ctrl:!cfg!(target_os="macos"),..Default::default()}});
        settle(rt);
    };
    shortcut(&mut rt,'/');
    assert!(rt.find("dialog-scrim-keyboard-sheet").is_some());
    tab_to(&mut rt,"keyboard-close");
    shortcut(&mut rt,'k');
    assert!(rt.find("dialog-scrim-palette").is_some());
    // While this top modal exists, no background control has an AX focus
    // or press action; Tab only walks the actual palette's controls.
    let audit=rt.keyboard_audit();
    for row in audit.iter().filter(|row|!flag(row,"allowed")){
        assert!(!flag(row,"ax_click")&&!flag(row,"ax_focus")&&row["tab"].is_null(),
            "control behind the modal leaked: {}",words(row,"path"));
    }
    for _ in 0..8 {
        press_key(&mut rt,Key::Tab);
        let after=focused(&rt).expect("the palette always has a focused control");
        assert!(after.path.contains("dialog-scrim-palette/"),"Tab left the palette: {}",after.path);
        assert!(after.focus_visible);
    }
    press_key(&mut rt,Key::Escape);
    assert!(rt.find("dialog-scrim-palette").is_none());
    assert!(rt.find("dialog-scrim-keyboard-sheet").is_some(),"Escape closes only the frontmost dialog");
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("keyboard-close"));
    press_key(&mut rt,Key::Escape);
    assert!(rt.find("dialog-scrim-keyboard-sheet").is_none());
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("composer"));
}


// TurnUndo.tsx:79–81,108–109. Use both harmless controls; never press the
// separate destructive Undo control (even with a fixture).
#[test]
fn job227_keep_and_ask_again_have_named_buttons_and_keyboard_activation(){
    let mut rt=window(changes_panel::undo_scene);
    let keep=tab_to(&mut rt,"changes-undo-keep");
    assert_eq!(keep.role,"button");assert_eq!(keep.label.as_deref(),Some("Keep them"));
    assert!(keep.focus_visible);
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("changes-undo-keep").is_none());
    let ask=tab_to(&mut rt,"changes-undo-ask-mission_example");
    assert_eq!(ask.role,"button");assert_eq!(ask.label.as_deref(),Some("Undo these changes"));
    assert!(ask.focus_visible);
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("changes-undo-keep").is_some(),"only asks, does not Undo");
    assert!(!rt.state.undo_job.is_pending(),"the confirmation is not a restore request");
}

// Sidebar.tsx:1065,1168–1170,1492–1508. The compact rail is still a row
// of real buttons, not a pointer-only navigation strip.
#[test]
fn job227_compact_rail_places_home_and_teammate_have_the_keyboard(){
    fn compact(s:&mut State){team_scene(s);s.layout_pref="compact".into();}
    let mut rt=window(compact);
    let board=tab_to(&mut rt,"rail-place-board");
    assert_eq!(board.label.as_deref(),Some("Board"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Board));
    let home=tab_to(&mut rt,"rail-home-button");
    assert_eq!(home.label.as_deref(),Some("Home"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Home));
    let face=tab_to(&mut rt,"rail-codec");
    assert!(face.label.as_deref().is_some_and(|s|s.contains("Codec")));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("rail-flyout").is_some(),"Space opened that teammate's real rail flyout");
}

// Composer.tsx:2239 names the actual textarea, including when no draft
// is present. A real key types, never sends.
#[test]
fn job227_message_field_has_the_electron_name_and_takes_a_key(){
    let mut rt=window(reply_code_scene);
    let message=tab_to(&mut rt,"composer");
    assert_eq!(message.label.as_deref(),Some("Message"));
    let ax=rt.accessibility_tree();
    assert!(ax.nodes.iter().any(|(_,n)|n.author_id()==Some("composer")&&n.label()==Some("Message")));
    press_key(&mut rt,Key::Text("x".into()));
    assert!(rt.state.draft.text.ends_with('x'));
}

#[test]
fn job227_idle_model_chip_can_open_its_real_picker_with_space(){
    struct Restore(Option<fn(&mut State,String)>);
    impl Drop for Restore{fn drop(&mut self){crate::MODEL_REQUEST.with(|r|r.set(self.0));}}
    let _restore=Restore(crate::MODEL_REQUEST.with(|r|r.replace(Some(|_,_|{}))));
    let mut rt=window(reply_code_scene);
    rt.update(|s,_|s.demo=false);settle(&mut rt);
    assert!(!composer_running(&rt.state));
    let chip=tab_to(&mut rt,"model-chip");
    assert_eq!(chip.role,"button");
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("model-picker").is_some(),"ordinary idle route chip opened its picker");
}

#[test]
fn job227_mode_folder_and_chat_kind_chips_open_their_own_menus_with_space(){
    for (chip,menu) in [("mode-chip","mode-menu"),("folder-chip","folder-menu"),("compare-mode-chip","compare-mode-menu")]{
        let mut rt=window(reply_code_scene);
        let before=tab_to(&mut rt,chip);
        assert_eq!(before.role,"button");assert!(before.label.as_ref().is_some_and(|n|!n.is_empty()));
        press_key(&mut rt,Key::Text(" ".into()));
        assert!(rt.find(menu).is_some(),"{} opened its own menu",chip);
    }
}

// Thread.tsx:749,777–781: one disclosure in each receipt state,
// both keyboard buttons. No run or file action is asked.
#[test]
fn job227_quiet_receipt_details_and_open_summary_are_keyboard_disclosures(){
    let mut rt=window(nobodys_conversation_scene);
    let details=tab_to(&mut rt,"receipt-details");
    assert_eq!(details.expanded,Some(false));
    assert!(rt.find("durable-receipt").is_none());
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("durable-receipt").is_some());
    let summary=tab_to(&mut rt,"receipt-summary");
    assert_eq!(summary.expanded,Some(true));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("durable-receipt").is_none());
    assert!(rt.find("receipt-details").is_some());
}

// Composer.tsx:1938–1942,1960–1974. Focus the dangerous controls, but only
// activate Edit: the words come back, no request to send/stop/remove.
#[test]
fn job227_queue_edit_works_by_keyboard_and_dangerous_neighbours_have_seats(){
    let mut rt=window(composer_queue_scene);
    let stop=tab_to(&mut rt,"queued-stop-and-send");
    assert_eq!(stop.label.as_deref(),Some("Stop and send now"));
    let discard=tab_to(&mut rt,"queued-discard");
    assert_eq!(discard.label.as_deref(),Some("Discard the queued message"));
    let edit=tab_to(&mut rt,"queued-edit");
    assert_eq!(edit.label.as_deref(),Some("Edit"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.draft.text,"Also check the queue strip while this turn runs.");
    assert!(rt.find("queued-edit").is_none());
    assert!(rt.state.queue_rows.is_empty());
}

// PromptRail.tsx:201–209. Actual keyboard mark jumps the real selected
// question to the viewport's top, using the existing reduced-motion road.
#[test]
fn job227_a_prompt_rail_mark_is_tab_reachable_and_space_jumps_to_its_own_bubble(){
    // Match the established mounted rail witness: a real wheel movement
    // and ordinary frames, not a forced settle (which models reopening the
    // window and may land the follow-the-end track).
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    let mut rt = Box::new(Runtime::with_text(
        s, crate::view, (1219.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(look::BASE_FONTS, look::FAMILIES),
    ));
    rt.on_key = Some(crate::on_key);
    rt.set_tab_visits_controls(true);
    rt.set_system_reduced_motion(true);
    for _ in 0..20 { rt.frame(0.016); }
    let mark = {
        let mut mark = None;
        for _ in 0..120 {
            rt.key(Key::Tab.into());
            for _ in 0..3 { rt.frame(0.016); }
            if let Some(e) = focused(&rt)
                && e.key.as_deref() == Some("prompt-rail-mark-0")
                && e.focus_visible
            {
                mark = Some(e);
                break;
            }
        }
        mark.expect("Tab reaches the real first rail mark with its visible focus")
    };
    assert_eq!(mark.label.as_deref(),Some("Read the release checklist."));
    let port = info(&rt, "messages").rect;
    rt.wheel(port[0] + port[2]/2.0, port[1] + port[3]/2.0, 100.0);
    for _ in 0..10 { rt.frame(0.016); }
    let target = "mission_j164_1/ledger-item-0-person-bubble";
    let before = info(&rt,target).rect[1];
    assert!(before < port[1]-100.0, "the first bubble is far above the reader: {before}");
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("prompt-rail-mark-0"));
    rt.key(Key::Text(" ".into()).into());
    rt.frame(1.0/60.0);
    let first = info(&rt,target).rect[1];
    assert!((first-port[1]).abs()<1.5,
        "reduced-motion keyboard press lands the bubble on its first frame: {before} -> {first}, top {}", port[1]);
    for _ in 0..80 { rt.frame(0.016); }
    let after=info(&rt,target).rect[1];
    assert!((after-port[1]).abs()<1.5,
        "the first bubble, not another question, stays at the top: {after}, top {}",port[1]);
}

// RoutineDialog.tsx:580–607,644–655: choose a schedule/days in the unsaved
// editor. Do not Save, Run, create a link, or touch the folder.
#[test]
fn job227_routine_schedule_choices_and_days_are_keyboard_controls(){
    let mut rt=window(routine_fixture);
    let (x,y)=rt.find("routine-edit-rt_review").expect("the edit opener");
    rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    assert!(rt.find("routine-editor-name").is_some());
    let daily=tab_to(&mut rt,"routine-schedule-kind-daily");
    assert_eq!(daily.label.as_deref(),Some("Daily"));
    assert_eq!(daily.role,"radio");
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("routine-schedule-value-daily").is_some());
    assert_eq!(rt.state.routines.schedule["kind"],"daily");
    let weekly=tab_to(&mut rt,"routine-schedule-kind-weekly");
    assert_eq!(weekly.label.as_deref(),Some("On set days"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("routine-schedule-value-weekly").is_some());
    let day=tab_to(&mut rt,"routine-schedule-day-6");
    assert_eq!(day.label.as_deref(),Some("Sat"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.state.routines.schedule["days"].as_array().unwrap().contains(&serde_json::json!(6)));
    assert!(rt.accessibility_json().to_string().contains("Sat"));
}

// TitleBar.tsx:38–42: opening the list is safe; never answer its card.
#[test]
fn job227_titlebar_needs_you_can_open_its_list_by_keyboard(){
    let mut rt=window(approval_scene_dark);
    let chip=tab_to(&mut rt,"titlebar-needs-you");
    assert!(chip.label.as_deref().is_some_and(|s|s.contains("need")));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.find("row-menu").is_some());
    assert_eq!(rt.state.row_menu.as_ref().unwrap().title,"Waiting for you");
}

// RoutePicker.tsx:617,620–626: both the open picker and its actual typing
// field have names. The synthetic route catalogue already exists.
#[test]
fn job227_model_picker_search_has_its_own_accessible_name(){
    let mut rt=window(models_scene);
    let search=tab_to(&mut rt,"model-search");
    assert_eq!(search.label.as_deref(),Some("Search runtimes and models"));
    let tree=rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_,n)|n.author_id()==Some("model-picker")&&n.label()==Some("Choose runtime and model")));
    assert!(tree.nodes.iter().any(|(_,n)|n.author_id()==Some("model-search")&&n.label()==Some("Search runtimes and models")));
    press_key(&mut rt,Key::Text("x".into()));
    assert!(rt.state.model_query.text.ends_with('x'));
}

// DecisionCard.tsx:53–54,91,113–119. The group is a programmatic stop,
// not a Tab stop. The actual two option buttons remain in Tab order;
// do not choose either (choosing would send a reply).
#[test]
fn job228_decision_group_is_not_a_tab_stop_but_each_choice_has_its_own_seat() {
    let mut rt = window(crate::scenes::thread_decision_scene);
    let one = tab_to(&mut rt, "decision-option-1");
    assert_eq!(one.label.as_deref(), Some("Keep notes.md"));
    press_key(&mut rt, Key::Tab);
    let two = focused(&rt).expect("the next decision option");
    assert_eq!(two.key.as_deref(), Some("decision-option-2"));
    assert_eq!(two.label.as_deref(), Some("Keep NOTES.txt"));
    assert!(two.focus_visible);
}

#[test]
fn job228_a_model_row_has_a_named_tab_seat_and_space_selects_only_that_route() {
    let mut rt = window(crate::scenes::models_scene);
    let current = tab_to(&mut rt, "model-codex-gpt-6.1-sol");
    assert_eq!(current.label.as_deref(), Some("GPT-6.1 Sol, in use"));
    let candidate = tab_to(&mut rt, "model-codex-gpt-6-astra");
    assert_eq!(candidate.label.as_deref(), Some("GPT-6 Astra"));
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(rt.find("model-picker").is_none());
    assert_eq!(rt.state.picks.get("codec").unwrap().model, "gpt-6-astra");
    assert!(rt.state.flight.is_none());
}

// SelectionAsk.tsx:62–74,84–97: the floating button is a keyboard
// action of the selected text, not a new selection. Only insert a quote.
#[test]
fn job228_tab_to_ask_preserves_real_selection_and_space_quotes_once() {
    let mut rt = window(crate::scenes::reply_code_scene);
    rt.update(|s,_| s.draft.replace_text("Keep the draft"));
    for _ in 0..20 { rt.frame(0.016); }
    let prose = "The total now keeps the original price.";
    let selected = |rt: &Runtime<State>| rt.elements().into_iter().find(|e|
        e.path.contains("/messages/") && e.text.as_deref()==Some(prose) && !e.exiting
    ).expect("the actual reply text");
    let [x,y,w,h] = selected(&rt).rect;
    let mid = y + h/2.0;
    rt.pointer_down(x+1.0,mid);rt.frame(0.016);
    rt.pointer_move(x+w-1.0,mid);rt.frame(0.016);
    rt.pointer_up(x+w-1.0,mid);rt.frame(0.016);
    assert_eq!(selected(&rt).selected.as_deref(),Some(prose));
    assert!(rt.find("selection-ask").is_some());
    rt.key(Key::Tab.into());rt.frame(0.016);
    let ask = focused(&rt).expect("the selection's keyboard action");
    assert_eq!(ask.key.as_deref(),Some("selection-ask"));
    assert_eq!(ask.label.as_deref(),Some("Ask about this"));
    assert!(ask.focus_visible);
    assert_eq!(selected(&rt).selected.as_deref(),Some(prose));
    rt.key(Key::Text(" ".into()).into());
    for _ in 0..10 { rt.frame(0.016); }
    assert_eq!(rt.state.draft.text,format!("> {prose}\n\nKeep the draft"));
    assert!(rt.find("selection-ask").is_none());
    assert!(selected(&rt).selected.is_none());
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("composer"));
}

// RoutineDialog.tsx:282–299,328–340,358–374,488–529.
// All changes stay in the unsaved editor. The check command is never run.
#[test]
fn job228_routine_step_mode_copy_and_goal_choices_have_real_keyboard_seats() {
    let mut rt = window(|s| {
        routine_fixture(s);
        s.routines.file["routines"][0]["route"]["mode"] = serde_json::json!("accept-edits");
        s.routines.file["routines"][0]["steps"] = serde_json::json!(["Read notes.", "Report it."]);
    });
    let (x,y)=rt.find("routine-edit-rt_review").expect("the edit opener");
    rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    rt.update(|s,_| s.routines.check_command = Some("fixture check".into()));
    settle(&mut rt);
    let who=tab_to(&mut rt,"routine-step-who-0");
    assert!(who.label.as_deref().unwrap().contains("Who takes step 1"));
    assert_eq!(who.role,"combobox");
    let hand_offs=rt.state.routines.entry["handOffs"].clone();
    // RoutineDialog.tsx:491–505 and Select.tsx:244–274: open, move
    // to Argon's row, then choose. Opening and highlighting are not commits.
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(info(&rt,"routine-step-who-0").expanded,Some(true));
    assert_eq!(rt.state.routines.entry["handOffs"],hand_offs);
    press_key(&mut rt,Key::Down);
    assert_eq!(rt.state.routines.entry["handOffs"],hand_offs);
    press_key(&mut rt,Key::Enter);
    assert_eq!(rt.state.routines.entry["handOffs"][0]["teammateId"], "argon");
    assert_eq!(info(&rt,"routine-step-who-0").expanded,Some(false));
    assert!(info(&rt,"routine-step-who-0").focused);
    let checker=tab_to(&mut rt,"routine-step-check-0");
    assert_eq!(checker.label.as_deref(),Some("Checker: must approve"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.entry["handOffs"][0]["check"], true);
    let who2=tab_to(&mut rt,"routine-step-who-1");
    assert_eq!(who2.role,"combobox");
    let before_second=rt.state.routines.entry["handOffs"].clone();
    press_key(&mut rt,Key::Enter);
    assert_eq!(info(&rt,"routine-step-who-1").expanded,Some(true));
    assert_eq!(rt.state.routines.entry["handOffs"],before_second);
    press_key(&mut rt,Key::Down);
    press_key(&mut rt,Key::Enter);
    assert_eq!(rt.state.routines.entry["handOffs"][1]["teammateId"], "argon");
    assert_eq!(rt.state.routines.entry["handOffs"][0],before_second[0]);
    assert_eq!(info(&rt,"routine-step-who-1").expanded,Some(false));
    assert!(info(&rt,"routine-step-who-1").focused);
    let ok=tab_to(&mut rt,"routine-step-ok-1");
    assert_eq!(ok.label.as_deref(),Some("Wait for my OK first"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.entry["handOffs"][1]["askFirst"], true);
    tab_to(&mut rt,"routine-may-read");
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.reads_only, Some(true));
    assert!(rt.find("routine-in-copy-true").is_none());
    tab_to(&mut rt,"routine-may-change");
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.reads_only, Some(false));
    tab_to(&mut rt,"routine-in-copy-true");
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.entry["inCopy"], true);
    tab_to(&mut rt,"routine-goal");
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.state.routines.entry["untilCheck"]["tries"], 3);
    tab_to(&mut rt,"routine-goal-stop");
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.state.routines.entry["untilCheck"].is_null());
    assert!(rt.find("routine-editor-name").is_some());
}

// Composer.tsx:2040–2076: ordinary option buttons in the completion list.
// Choose a fixture file, only attaching its path to the draft.
#[test]
fn job228_completion_file_option_can_be_attached_by_keyboard() {
    // Composer.tsx:1509–1525 deliberately takes Tab in the field as
    // "choose", not "move focus". Preserve that ordinary keyboard road.
    let mut field_rt = window(crate::scenes::composer_mention_scene);
    let field_choice = info(&field_rt,"file-completion-0");
    let first_path=field_choice.help.expect("the first drawn path");
    assert!(field_choice.item_selected);
    let (x,y)=field_rt.find("composer").expect("message field");
    field_rt.pointer_down(x,y);field_rt.pointer_up(x,y);settle(&mut field_rt);
    press_key(&mut field_rt,Key::Tab);
    assert!(field_rt.state.attached.contains(&first_path));
    assert!(field_rt.find("at-menu").is_none());
    assert_eq!(focused(&field_rt).and_then(|e|e.key).as_deref(),Some("composer"));

    // With the completion still displayed but the keyboard elsewhere in
    // this composer, the HTML buttons are also ordinary Tab seats. Start
    // at the footer (the fixture's prior focus), then use real reverse Tab
    // so we do not pass through the field's own "choose on Tab" handler.
    let mut rt = window(crate::scenes::composer_mention_scene);
    rt.update(|_,tx| tx.focus_key("folder-chip"));settle(&mut rt);
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("folder-chip"));
    let mut choice=None;
    for _ in 0..120 {
        rt.key(KeyEvent{key:Key::Tab,mods:rune::Mods{shift:true,..Default::default()}});
        settle(&mut rt);
        let focus=focused(&rt).expect("reverse Tab keeps a keyboard seat");
        if focus.key.as_deref()==Some("file-completion-0") && focus.focus_visible {
            choice=Some(focus);break;
        }
        assert!(rt.find("at-menu").is_some(),"reverse Tab must reach the options before the field");
    }
    let choice=choice.expect("reverse Tab reaches the actual first completion button");
    assert_eq!(choice.role,"option");
    let path=choice.help.expect("the path of the drawn completion");
    assert!(choice.label.as_deref().unwrap().contains(&path));
    press_key(&mut rt,Key::Text(" ".into()));
    assert!(rt.state.attached.contains(&path));
    assert_eq!(rt.state.draft.text.trim_end(),"Please read");
    assert!(rt.find("at-menu").is_none());
    assert_eq!(focused(&rt).and_then(|e|e.key).as_deref(),Some("composer"));
}

// Composer.tsx:1870–1874. Both choices are keyboard seats, but only the
// choose-folder button is pressed, with the headless picker left unanswered.
#[test]
fn job228_folder_refusal_choices_have_keyboard_seats_and_choose_opens_picker() {
    let mut rt = window(|s| {
        team_scene(s);
        s.home.folder_path=Some("/".into());
        folder_confirmation::hold_send(s);
    });
    let start = tab_to(&mut rt,"folder-question-start");
    assert_eq!(start.label.as_deref(),Some("Start here"));
    let choose=tab_to(&mut rt,"folder-question-choose");
    assert_eq!(choose.label.as_deref(),Some("Choose another folder"));
    press_key(&mut rt,Key::Text(" ".into()));
    assert_eq!(rt.file_dialog().expect("the actual host picker").0,rune::FileDialogKind::Folder);
    assert!(rt.find("folder-question").is_some());
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(rt.find("folder-question").is_some());
}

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

fn inspect(rt:&Runtime<State>,name:&str){
    let rows=rt.keyboard_audit();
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
            if primary&&!input&&!flag(r,"enter") {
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
        eprintln!("KEYBOARD_CONTROL\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            name, clean(path), clean(words(r,"key")),clean(role),clean(label),
            r["tab"], clean(words(r,"group")),clean(words(r,"modal")),tags.join(","));
    }
    for ((card,name_in_card),members) in names {
        if members.len()>1 {
            eprintln!("KEYBOARD_DUPLICATE\t{name}\t{}\t{}\t{}",clean(&card),clean(&name_in_card),members.join(" | "));
        }
    }
    eprintln!("KEYBOARD_CASE\t{name}\t{count}\t{}",rows.len());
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
        let Some((x,y))=rt.find(key)else{eprintln!("KEYBOARD_INACCESSIBLE\t{name}\tmissing fixture opener {key}");return;};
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

//! Job 226 A: passive mounted geometry census. The Runtime inspector uses the
//! retained text and hit tables from this frame, not a second measurement or a
//! click that could start an external action.
use super::*;
use std::collections::{HashMap,HashSet};
use rune::{ElementInfo,LayoutAuditProbe,Runtime};

const SMALL:(f32,f32)=(1120.0,720.0);
const WIDE:(f32,f32)=(1240.0,860.0);
const LONG_PATH:&str="modules/deeply-nested-components/implementation-and-review/another-very-long-directory";
const LONG_TITLE:&str="A longer synthetic conversation title about the next release\nAnd its second line";
const LONG_MODEL:&str="A very long model display name (Extended reasoning preview with tools)";
const LONG_WORD:&str="ExtraordinarilyLongUnbrokenSyntheticWordForMeasuringARealUnwrappedProseLineAcrossTheEntireConversationWithoutAnyBreak";

type Rect=[f32;4];
fn area(r:Rect)->bool {r[2]>0.5&&r[3]>0.5}
fn inside(r:Rect,p:Rect,x:bool)->bool {
    let (a,b)=if x {(0,2)}else{(1,3)};
    r[a]>=p[a]-1.0 && r[a]+r[b]<=p[a]+p[b]+1.0
}
fn intersect(a:Rect,b:Rect)->Rect {
    let x=a[0].max(b[0]);let y=a[1].max(b[1]);
    [x,y,(a[0]+a[2]).min(b[0]+b[2])-x,(a[1]+a[3]).min(b[1]+b[3])-y]
}
fn id(e:&ElementInfo)->String {
    let text=e.text.as_deref().or(e.label.as_deref()).unwrap_or("");
    format!("{}:{}:{}",e.key.as_deref().unwrap_or("unkeyed"),e.role,text.chars().take(96).collect::<String>().replace(['\n','\r','\t']," "))
}

// Reviewed exceptions from the first mounted census. Match the actual owner
// and finding kind, not a numeric allowance. None hides a new route/row fault.
fn reviewed_exception(kind:&str,e:&ElementInfo,owner:&str,name:&str)->bool {
    let key=e.key.as_deref().unwrap_or("");let words=e.text.as_deref().unwrap_or("");
    match kind {
        "ZERO_TEXT" => words=="\u{200b}" && owner.ends_with("/settings-connectors-more-line"),
        "COLUMN_X" => (words=="•" && owner.contains("/routine-export-paths/dialog-body/"))
            || (words=="LOCUST" && owner.ends_with("/home-cover-lockup"))
            || (key=="titlebar-needs-you" && owner.starts_with("app-window/titlebar/"))
            || (key.starts_with("home-card-free-") && owner.contains("/home-team-grid/home-card-"))
            || (["Oct","Nov","Dec"].contains(&words) && owner.contains("/usage-heatmap/"))
            || (key=="routines-login-words" && owner.ends_with("/routines-tail")),
        "COLUMN_Y"|"WINDOW_Y" => name.starts_with("kit") && words.starts_with("The window is taking shape. Teammates live on the left"),
        "CENTRE_HIT" => {
            let behind_model=owner.ends_with("/model-picker")||owner.contains("/model-picker/model-menu/");
            let behind_folder=owner.ends_with("/folder-menu/folder-menu-choose");
            (behind_model && (key=="composer"||key=="composer-box"||key.starts_with("next-step-")||key=="next-steps-start-all"))
            || (behind_folder && (key=="composer"||key=="composer-box"))
            || (key=="receipt-details" && owner.ends_with("/plus-menu/plus-attach"))
        }
        _=>false,
    }
}

fn inspect(rt:&Runtime<State>,name:&str,variant:&str,size:(f32,f32))->usize {
    let bounds=[0.,0.,size.0,size.1];
    let elements=rt.elements();let probes=rt.layout_audit();
    let elements_by_path:HashMap<_,_>=elements.iter().map(|e|(e.path.as_str(),e)).collect();
    let facts:HashMap<_,_>=probes.iter().map(|p|(p.path.as_str(),p)).collect();
    let eligible=|e:&ElementInfo| !e.exiting&&!e.inert&&!e.virtual_extent&&e.opacity>0.01;
    let visible=|e:&ElementInfo| eligible(e)&&area(intersect(e.visible,bounds));
    let all_semantic=|e:&ElementInfo,p:&LayoutAuditProbe|p.pressable||e.text_style.is_some()&&e.text.as_ref().is_some_and(|t|!t.trim().is_empty());
    let mut seen=HashSet::new();let mut count=0usize;let mut exclusions=0usize;let mut unknown=0usize;
    let mut report=|kind:&str,e:&ElementInfo,owner:&str,extra:String| {
        let detail=format!("{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{}",name,variant,kind,id(e),e.path,owner,e.rect,extra);
        if seen.insert(detail.clone()){eprintln!("LAYOUT_FINDING\t{detail}");count+=1; if !reviewed_exception(kind,e,owner,name){unknown+=1;eprintln!("LAYOUT_UNREVIEWED\t{detail}");}}
    };
    let mut semantic=HashSet::new();
    for e in elements.iter().filter(|e|eligible(e)) {
        let Some(p)=facts.get(e.path.as_str()) else {continue;};
        if !all_semantic(e,p){continue;}
        if !visible(e) {
            // The worst case of text squeezed out of a row has no visible
            // area at all. Count it if its own parent is on screen, its
            // allocated origin stands in that parent, and it is not a
            // deliberately off-screen scroll child.
            if !area(e.rect) && p.parent.as_deref().and_then(|at|elements_by_path.get(at)).is_some_and(|a|
                visible(a)&&inside([e.rect[0],e.rect[1],0.0,0.0],a.visible,true)&&inside([e.rect[0],e.rect[1],0.0,0.0],a.visible,false)) {
                report(if p.pressable{"ZERO_CONTROL"}else{"ZERO_TEXT"},e,p.parent.as_deref().unwrap_or("window"),"no drawable box in a visible parent".into());
            }
            continue;
        }
        semantic.insert(e.path.as_str());
        assert!(e.rect.iter().all(|n|n.is_finite()), "{name}/{variant}: nonfinite box at {}",e.path);
        // A child's own clipping can be intentional (ellipse/fade) but a
        // vertical scroll never excuses a horizontally overflowing label.
        let mut parent=p.parent.as_deref();
        let mut may_x=p.scroll_x;let mut may_y=p.scroll_y;
        let mut clips=p.clip;
        let mut absolute=p.absolute;
        let mut outside=[false;2];let mut saw=[false;2];
        while let Some(path)=parent {
            let (Some(a),Some(q))=(elements_by_path.get(path),facts.get(path))else{break;};
            semantic.insert(path);
            // An absolute popup is judged in its own box. Its parent may be
            // the icon that anchors it, not the surface that owns its words.
            if absolute{break;}
            may_x|=q.scroll_x;may_y|=q.scroll_y;clips|=q.clip;
            for (axis,allow) in [(0,may_x),(1,may_y)] {
                if !saw[axis]&&!allow&&!inside(e.rect,a.rect,axis==0)&&area(a.rect) {
                    saw[axis]=true;
                    report(match (axis,clips){(0,false)=>"COLUMN_X",(1,false)=>"COLUMN_Y",(0,true)=>"CLIPPED_COLUMN_X",_=>"CLIPPED_COLUMN_Y"},e,&a.path,format!("{} {:?}",id(a),a.rect));
                }
                outside[axis]|=allow;
            }
            parent=q.parent.as_deref();absolute=q.absolute;
        }
        for (axis,allow) in [(0,outside[0]||may_x),(1,outside[1]||may_y)] {
            if !allow&&!inside(e.rect,bounds,axis==0){report(if axis==0{"WINDOW_X"}else{"WINDOW_Y"},e,"window",format!("{bounds:?}"));}
        }
        if let Some((words,space))=p.text_width && words>space+1.0 && !p.cuts_text&&!may_x {
            report(if p.wraps_text{"WRAPPED_OVERFLOW"}else{"WORDS"},e,&e.path,format!("line {words:.2} / box {space:.2}"));
        }
        if p.pressable&&!p.centre_hits {
            let cx=e.rect[0]+e.rect[2]*0.5;let cy=e.rect[1]+e.rect[3]*0.5;
            let showing=intersect(e.visible,bounds);
            if inside([cx,cy,0.,0.],showing,true)&&inside([cx,cy,0.,0.],showing,false) {
                report("CENTRE_HIT",e,p.centre_target.as_deref().unwrap_or("no target"),format!("at {cx:.1},{cy:.1}"));
            }else if may_x||may_y {exclusions+=1;}else{
                report("CENTRE_OUTSIDE",e,p.centre_target.as_deref().unwrap_or("no target"),format!("at {cx:.1},{cy:.1}"));
            }
        }
    }
    // Only in-flow siblings of an actual horizontal flex parent. Layered,
    // pinned overlays are not neighbours. Require visible semantic content
    // in both subtrees; don't call an intentional background div a collision.
    let mut rows:HashMap<&str,Vec<&ElementInfo>>=HashMap::new();
    for e in elements.iter().filter(|e|visible(e)&&semantic.contains(e.path.as_str())) {
        let Some(p)=facts.get(e.path.as_str())else{continue;};
        if p.absolute{continue;}
        if let Some(owner)=p.parent.as_deref()&&facts.get(owner).is_some_and(|a|a.row){
            rows.entry(owner).or_default().push(e);
        }
    }
    for (row,mut children) in rows {
        children.sort_by(|a,b|a.rect[0].total_cmp(&b.rect[0]));
        for (i,a) in children.iter().enumerate() {
            for b in children.iter().skip(i+1).take_while(|b|b.rect[0]<a.rect[0]+a.rect[2]-1.0) {
                let overlap=intersect(intersect(a.visible,b.visible),bounds);
                if overlap[2]>1.0&&overlap[3]>1.0{
                    report("ROW_OVERLAP",a,row,format!("{} {} {:?}",id(b),b.path,b.rect));
                }
            }
        }
    }
    assert!(!probes.is_empty(),"{name}/{variant}: nothing laid out");
    eprintln!("LAYOUT_CASE\t{name}\t{variant}\t{}\t{}\t{count}\t{exclusions}",
        elements.iter().filter(|e|visible(e)).count(),probes.iter().filter(|p|p.pressable).count());
    unknown
}

fn lengthen(s:&mut State) {
    s.settings_panel.settings.reply_size="largest".into();
    for r in &mut s.recent {r.title=LONG_TITLE.into();}
    for o in s.ledger_summaries.values_mut(){o.title=LONG_TITLE.into();}
    let mut model_names:Vec<_>=s.models.iter().map(|(id,rows)|(id.clone(),rows.clone())).collect();
    for (_,rows) in &mut model_names {
        for row in rows {
            for model in &mut row.models {model.name=LONG_MODEL.into();}
        }
    }
    for (id,rows) in model_names{s.models.insert(id,rows);}
    for name in s.resolved_model_names.values_mut(){*name=LONG_MODEL.into();}
    for t in &mut s.teammates {
        if let (Some(runtime),Some(model))=(&t.runtime,&t.model){s.resolved_model_names.insert(format!("{runtime}:{model}"),LONG_MODEL.into());}
    }
    if let Some((target,_))=s.file_view.as_mut(){target.path=format!("{LONG_PATH}/{}",target.path);}
    if let Some(b)=s.beside.as_mut(){b.title=LONG_TITLE.into();}
    if let Some(side)=s.side_chat.as_mut() {
        side.model=LONG_MODEL.into();
        for turn in &mut side.turns {turn.prompt=format!("{}\n\n{LONG_WORD}",turn.prompt);}
    }
    for cmp in &mut s.compare.compares {cmp.prompt=LONG_TITLE.into();}
    for sn in s.compare.snapshots.values_mut() {
        for item in &mut sn.items {
            if let ledger::Item::Assistant{text,..}=item{*text=format!("{text}\n\n{LONG_WORD}");}
        }
    }
    for room in &mut s.rooms.rooms {
        room.name=LONG_TITLE.into();
        for post in &mut room.posts{post.text=format!("{}\n\n{LONG_WORD}",post.text);}
    }
    for trans in s.rooms.transcripts.values_mut(){trans.answer_text=format!("{}\n\n{LONG_WORD}",trans.answer_text);trans.model=LONG_MODEL.into();}
    if s.import_dialog.open {
        if let Some(sessions)=s.import_dialog.sessions.as_mut(){
            for session in sessions{session.title=LONG_TITLE.into();session.cwd=format!("/{LONG_PATH}");}
        }
    }
    if let Some(state)=s.scout.state.as_mut(){
        for card in &mut state.cards {
            if let Some(locust_core::scout::types::ScoutFix::Ready{files,..})=card.fix.as_mut(){
                for file in files{*file=format!("{LONG_PATH}/{file}");}
            }
        }
    }
    if let Some(routines)=s.routines.file["routines"].as_array_mut(){
        for routine in routines{routine["name"]=serde_json::json!(LONG_TITLE);}
    }
    if let Some(pane)=s.ledger.as_mut() {
        // Preserve all item kinds, IDs and card ownership. Change only the
        // human's synthetic prose and the first assistant paragraph.
        if let Some(ledger::Item::User(text))=pane.items.iter_mut().find(|v|matches!(v,ledger::Item::User(_))){
            *text=format!("{text}\n\n{LONG_WORD} and {LONG_PATH}/component.rs");
        }
        if let Some(ledger::Item::Assistant{text,..})=pane.items.iter_mut().find(|v|matches!(v,ledger::Item::Assistant{..})){
            *text=format!("{text}\n\n{LONG_WORD}");
        }
        for item in &mut pane.items {
            if let ledger::Item::Tool{detail,..}=item && !detail.display_target.is_empty(){
                detail.display_target=format!("{LONG_PATH}/{}",detail.display_target);
            }
        }
        pane.snapshot.items=pane.items.clone();
    }
    if !s.draft.text.is_empty(){s.draft.replace_text(format!("{} {LONG_WORD}",s.draft.text));}
}

fn settle(rt:&mut Runtime<State>){
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
}
fn pressed(rt:&mut Runtime<State>,key:&str,name:&str)->bool{
    if let Some((x,y))=rt.find(key){rt.pointer_down(x,y);rt.pointer_up(x,y);settle(rt);true}
    else{eprintln!("LAYOUT_INACCESSIBLE\t{name}\tmissing fixture opener {key}");false}
}

#[inline(never)]
fn audit_one(name:&str,fixture:impl FnOnce(&mut State),open:Option<&str>){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    // Catalogue spellings are thread-local (teammate_tooltip.rs); a previous
    // fixture's intentionally long names must not reach the next ordinary one.
    locust_core::teammate_tooltip::remember_own_models(std::iter::empty());
    let mut s=State::default();
    fixture(&mut s);
    s.demo=true;s.browser.initialized=true;s.reduced_motion.set(true);
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,SMALL,rune::Env::new(dark,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    settle(&mut rt);
    if open.is_some_and(|key|!pressed(&mut rt,key,name)){return;}
    rt.pointer_leave();settle(&mut rt);
    let expected=match name {
        "routine-new"|"routine-edit"=>Some("routine-editor-name"),
        "routine-run"=>Some("routine-run-cancel"),
        "routine-templates"=>Some("routine-templates"),
        "routine-export"=>Some("routine-export-cancel"),
        "feedback"=>Some("feedback-sheet"),"quit-guard"=>Some("quit-guard-quit"),
        "new-teammate"=>Some("team-form"),"tune"=>Some("tune-modal"),"import"=>Some("import-dialog"),
        "compare-three-columns"|"compare-blind-three-columns"=>Some("compare-columns"),
        "room-list"=>Some("rooms-screen"),"room-conversation"=>Some("room-thread-scroll"),
        "new-room"=>Some("room-create-card"),"side-chat"=>Some("side-chat-panel"),
        "scout-ready-card"=>Some("scout-cards"),"scout-invite"=>Some("scout-invite-dialog"),
        "group-settings"=>Some("group-settings-dialog"),"folder-confirmation"=>Some("folder-question-choose"),
        _=>None,
    };
    if expected.is_some_and(|key|rt.find(key).is_none()){
        eprintln!("LAYOUT_INACCESSIBLE\t{name}\tfixture did not mount {}",expected.unwrap());return;
    }
    assert_named_textboxes(&rt,name);
    let mut unknown=inspect(&rt,name,"1120-standard",SMALL);
    rt.set_viewport(WIDE,1.0);settle(&mut rt);unknown+=inspect(&rt,name,"1240-standard",WIDE);
    rt.update(|s,_|lengthen(s));settle(&mut rt);unknown+=inspect(&rt,name,"1240-largest-long",WIDE);
    rt.set_viewport(SMALL,1.0);settle(&mut rt);unknown+=inspect(&rt,name,"1120-largest-long",SMALL);
    if std::env::var_os("LOCUST_LAYOUT_DIAGNOSTIC").is_none(){assert_eq!(unknown,0,"{name}: unreviewed mounted layout findings");}
}

/// Read the actual accessibility tree; placeholder or adjacent visual prose
/// is not a textbox name. The existing layout sweep mounts every fixture.
fn assert_named_textboxes(rt:&Runtime<State>,name:&str) {
    use rune::accesskit::Role;
    let tree=rt.accessibility_tree();
    for (_,n) in &tree.nodes {
        if matches!(n.role(),Role::TextInput|Role::MultilineTextInput|Role::SearchInput|Role::PasswordInput) {
            assert!(n.label().is_some_and(|label|!label.trim().is_empty()),
                "{name}: unnamed mounted text box {:?}", n.author_id());
        }
    }
}

#[inline(never)]
fn named_field(fixture:impl FnOnce(&mut State),key:&str,expected:&str) {
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut s=State::default();fixture(&mut s);s.demo=true;s.browser.initialized=true;
    s.layout_pref="wide".into();
    let mut rt=Box::new(Runtime::with_text(s,crate::view,WIDE,rune::Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    settle(&mut rt);settle(&mut rt);
    assert_named_textboxes(&rt,key);
    let tree=rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_,n)|n.author_id()==Some(key)&&n.label()==Some(expected)),
        "the actual {key} says {expected}");
}

#[test]
fn job229_the_sidebar_and_room_editors_have_their_spoken_names() {
    named_field(org_sidebar_scene,"sidebar-search","Search conversations");
    named_field(|s|{org_sidebar_scene(s);s.rename_id=Some("sample-1".into());},"rename-draft","Name this conversation");
    named_field(|s|{org_sidebar_scene(s);s.rename_id=Some("@new-project:sample-1".into());},"rename-draft","Name this project");
    // org_sidebar_scene's made-up project has its own stable key.
    named_field(|s|{org_sidebar_scene(s);s.rename_id=Some("@rename-group:grp_locust".into());},"group-rename-input-grp_locust","Project name");
    named_field(|s|{team_scene(s);room_screen::open_new(s);},"room-create-name","Room name");
    named_field(|s|{room_fixture(s,false);s.rooms.renaming=true;},"room-rename-input","Room name");
    named_field(|s|{room_fixture(s,false);s.rooms.adding_task=true;},"room-task-add-input","Add a task");
}

fn named_scenes(shard:usize){
    for (i,(name,scene)) in SCENES.iter().enumerate().filter(|(i,_)|i%12==shard) {
        let _=i;
        // Replay depends on a file a real --ask saved. The fixture cannot be
        // read safely as arbitrary user data; the same surfaces are covered
        // by the synthetic ledger scenes.
        if name.starts_with("replay"){eprintln!("LAYOUT_INACCESSIBLE\t{name}\trequires an actual saved exchange; synthetic ledger covers the window");continue;}
        audit_one(name,*scene,None);
    }
}
macro_rules! shards {($($name:ident=$n:expr),*)=>{$(#[test]fn $name(){named_scenes($n);})*}}
shards!(job226_layout_sweep_00=0,job226_layout_sweep_01=1,job226_layout_sweep_02=2,
    job226_layout_sweep_03=3,job226_layout_sweep_04=4,job226_layout_sweep_05=5,
    job226_layout_sweep_06=6,job226_layout_sweep_07=7,job226_layout_sweep_08=8,
    job226_layout_sweep_09=9,job226_layout_sweep_10=10,job226_layout_sweep_11=11);

#[test]
fn job226_layout_sweep_settings_pages(){
    for page in settings_pages::SETTINGS_PAGES {
        let name=format!("settings:{}",page.id.as_str());
        audit_one(&name,|s|{
            team_scene(s);pages::show(s,pages::Page::Settings);
            s.settings_panel.page=Some(page.id);
        },None);
    }
}

pub(super) fn routine_fixture(s:&mut State){
    routines_panel::scene(s);
    s.routines.file["routines"][0]["steps"]=serde_json::json!(["Read C:/work/notes.txt and report."]);
    s.routines.file["routines"][0]["inputs"]=serde_json::json!([{"key":"topic","label":"Topic","kind":"text","required":true}]);
}

#[test]
fn job226_layout_sweep_dialogs(){
    for (name,key) in [("routine-new","routine-new"),("routine-edit","routine-edit-rt_review"),("routine-run","routine-run-rt_review"),("routine-templates","routine-templates-open"),("routine-export","routine-export-rt_review")]{
        audit_one(name,routine_fixture,Some(key));
    }
    audit_one("feedback",|s|{team_scene(s);s.feedback_dialog.suppress_os_open=true;feedback_dialog::open(s,None);},None);
    audit_one("quit-guard",|s|{team_scene(s);s.quit_guard.open=true;s.quit_guard.message="A teammate is still working.".into();s.quit_guard.detail=LONG_TITLE.into();},None);
    audit_one("new-teammate",|s|{people_scene(s);people_panel::edit(s,None);},None);
    audit_one("tune",|s|{team_scene(s);s.tune_card=Some(tune_teammate::sample_card("codex"));},None);
    audit_one("import",|s|{
        use locust_core::session_import::{ImportRuntime,ImportableSession};
        team_scene(s);s.import_dialog.open=true;
        s.import_dialog.sessions=Some(vec![ImportableSession{runtime:ImportRuntime::Claude,session_id:"synthetic".into(),title:"A sample session".into(),cwd:"/sample/workspace".into(),folder_name:"workspace".into(),updated_at:"2026-11-29T14:00:00Z".into(),bytes:10,open_now:false,folder_missing:false}]);
    },None);
}

pub(super) fn compared_fixture(s:&mut State,blind:bool){
    use locust_core::compare::{Compare,CompareRoute,CompareSlot,CompareSlotId};
    team_scene(s);pages::show(s,pages::Page::Compare);
    let slot=|slot:CompareSlotId,id:&str|CompareSlot{slot,route:CompareRoute::new("codex","model"),mission_ids:vec![id.into()],refused:None,retried:vec![],folder:None};
    for id in ["audit-one","audit-two","audit-three"]{
        s.compare.snapshots.insert(id.into(),ledger::Snapshot{tip:id.into(),
            items:vec![ledger::Item::Assistant{item_id:id.into(),text:"A short answer.\n\n## A heading\n\nA longer response with **bold** words, `inline code` and a list:\n\n- First thing\n- Second thing".into(),r#final:true}],..Default::default()});
    }
    s.compare.compares=vec![Compare{compare_id:"audit-compare".into(),teammate_id:None,prompt:"What does the next release need?".into(),created_at:"2026-12-01T10:00:00Z".into(),
        slots:vec![slot(CompareSlotId::A,"audit-one"),slot(CompareSlotId::B,"audit-two"),slot(CompareSlotId::C,"audit-three")],changes:false,changes_in:None,blind,kept:None,judge:None,base:None,rerun_of:None,reruns:vec![],settled:false,point_drafts:vec![]}];
    s.compare.active_id=Some("audit-compare".into());s.compare.loaded=true;
}

pub(super) fn room_fixture(s:&mut State,list:bool){
    use locust_core::room_store::{PublicRoom,RoomPost};
    team_scene(s);pages::show(s,pages::Page::Rooms);
    let ids=[s.teammates[0].id.clone(),s.teammates[1].id.clone()];
    let post=RoomPost{post_id:"audit-room-post".into(),text:"Can the two of you review the design?".into(),at:"2026-12-01T10:00:00Z".into(),
        missions:std::collections::BTreeMap::from([(ids[0].clone(),"audit-room-one".into()),(ids[1].clone(),"audit-room-two".into())]),queued:vec![],starting:vec![],refused:Default::default(),to:vec![]};
    s.rooms.active=if list{room_screen::RoomView::List}else{room_screen::RoomView::Room("audit-room".into())};
    s.rooms.rooms=vec![PublicRoom{room_id:"audit-room".into(),name:"The release".into(),teammate_ids:ids.to_vec(),created_at:String::new(),posts:vec![post],tasks:vec![]}];
    s.rooms.readable=true;
    for (id,mission) in ids.iter().zip(["audit-room-one","audit-room-two"]){
        s.mission_owners.insert(mission.into(),id.clone());
        s.ledger_summaries.insert(mission.into(),ledger::Summary{mission_id:mission.into(),runtime:"codex".into(),model:"model".into(),created_at:"2026-12-01T10:00:01Z".into(),..Default::default()});
        s.rooms.transcripts.insert(mission.into(),room_screen::RoomTranscriptView{phase:"completed".into(),answer_text:"## The answer\n\nThe design is ready to review.".into(),started_at:"2026-12-01T10:00:01Z".into(),runtime:"codex".into(),model:"model".into(),..Default::default()});
    }
}
#[test]
fn job226_layout_sweep_other_panels(){
    audit_one("compare-list",|s|{compared_fixture(s,false);s.compare.active_id=None;},None);
    audit_one("compare-three-columns",|s|compared_fixture(s,false),None);
    audit_one("compare-blind-three-columns",|s|compared_fixture(s,true),None);
    audit_one("room-list",|s|room_fixture(s,true),None);
    audit_one("room-conversation",|s|room_fixture(s,false),None);
    audit_one("room-side-by-side",|s|{room_fixture(s,false);s.rooms.side_by_side=true;},None);
    audit_one("new-room",|s|{team_scene(s);room_screen::open_new(s);},None);
    audit_one("side-chat",|s|{ledger_transcript_scene(s);s.side_chat=Some(side_chat::presentation_side_fixture("audit-side"));},None);
    audit_one("terminal-command",terminal_panel::seed_command_scene,None);
}

pub(super) fn scout_fixture(s:&mut State){
    use locust_core::scout::types::{ScoutCard,ScoutDraft,ScoutFact,ScoutFix,ScoutSettings,ScoutState,ScoutUrgency,card_of};
    home_panel::home_scene(s);
    let at=chrono::DateTime::parse_from_rfc3339("2026-10-23T11:00:00Z").unwrap();
    let fact=ScoutFact{draft:Some(ScoutDraft{teammate_id:"codec".into(),name:"Codec".into(),message:"Review the failing check.".into()}),
        ..ScoutFact::simple("check:audit:fails",ScoutUrgency::Now,"A synthetic check still fails: one failed.")};
    let card=ScoutCard{fix:Some(ScoutFix::Ready{fix_id:"rt_audit_fix".into(),name:"Codec".into(),files:vec!["src/check.rs".into(),"src/read.rs".into()],added:Some(1),removed:Some(2),mission_id:"audit-fix".into()}),..card_of(fact,"audit-ready",at,false)};
    s.scout.state=Some(ScoutState{settings:ScoutSettings{on:true,..Default::default()},cards:vec![card],look_ids:vec![],last_look_at:None,model_said:None,today:None,notes:vec![]});
    s.scout.now_ms=Some(at.timestamp_millis());
}
#[test]
fn job226_layout_sweep_more_dialogs_and_cards(){
    audit_one("scout-ready-card",scout_fixture,None);
    audit_one("scout-invite",|s|{scout_fixture(s);s.scout.invite_open=true;},None);
    audit_one("scout-settings",|s|{scout_fixture(s);pages::show(s,pages::Page::Settings);s.settings_panel.page=Some(settings_pages::SettingsPageId::App);},None);
    audit_one("group-settings",|s|{org_sidebar_scene(s);if let Some(group)=s.org.groups.first(){let id=group.group_id.clone();group_settings_dialog::open(s,&id);}},None);
    audit_one("folder-confirmation",|s|{team_scene(s);s.home.folder_path=Some("/".into());folder_confirmation::hold_send(s);},None);
}

#[inline(never)]
fn room_window_for_fit(columns:bool,long_model:bool)->Box<Runtime<State>>{
    let mut s=State::default();room_fixture(&mut s,false);
    s.demo=true;s.browser.initialized=true;s.reduced_motion.set(true);
    s.rooms.side_by_side=columns;
    if long_model {
        for trans in s.rooms.transcripts.values_mut(){trans.model=LONG_MODEL.into();}
    }
    let mut rt=Box::new(Runtime::with_text(s,crate::view,SMALL,rune::Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    settle(&mut rt);rt
}

#[test]
fn job226_room_post_counts_and_their_face_index_both_fit_the_line(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let rt=room_window_for_fit(false,false);let elements=rt.elements();
    let item=|key:&str|elements.iter().find(|e|e.key.as_deref()==Some(key)).expect("room post mounted");
    let counts=item("room-post-time-audit-room-post");
    let face=item("room-posthead-face-audit-room-post-codec");
    let next=item("room-posthead-face-audit-room-post-argon");
    assert!(counts.text.as_ref().is_some_and(|w|w.contains("answered")));
    let words=rune::text::measure(counts.text.as_deref().unwrap(),&[],counts.text_style.unwrap(),None).0;
    assert!(counts.rect[2]>=words-1.0,"the room counts actually have a reading width: {:?}, need {words}",counts.rect);
    assert!(counts.rect[0]+counts.rect[2]<=face.rect[0]+0.5,"counts and face index stay separate");
    assert!(face.rect[0]+face.rect[2]<=next.rect[0]+0.5,"faces keep their own press seats");
    assert!(rt.layout_audit().iter().find(|p|p.path==face.path).unwrap().centre_hits);
    assert!(rt.layout_audit().iter().find(|p|p.path==next.path).unwrap().centre_hits);
}

#[test]
fn job226_long_room_post_counts_are_ellipsized_before_the_face_buttons(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut rt=room_window_for_fit(false,false);
    rt.update(|s,_|{
        let ids:Vec<_>=s.teammates.iter_mut().map(|t|{
            t.name=format!("A long made-up teammate name {}",LONG_WORD);
            t.id.clone()
        }).collect();
        s.rooms.rooms[0].posts[0].to=ids;
        // RoomScreen.tsx:1023–1049: the header counts run states, not the
        // addressed recipients (which live inside the person's own bubble).
        // Make a genuinely long live summary instead of a long To caption.
        for transcript in s.rooms.transcripts.values_mut(){transcript.phase="running".into();}
    });settle(&mut rt);
    let els=rt.elements();
    let counts=els.iter().find(|e|e.key.as_deref()==Some("room-post-time-audit-room-post")).unwrap();
    let face=els.iter().find(|e|e.key.as_deref()==Some("room-posthead-face-audit-room-post-codec")).unwrap();
    assert!(counts.rect[2]>0.0&&counts.rect[0]+counts.rect[2]<=face.rect[0]+0.5);
    let p=rt.layout_audit().into_iter().find(|n|n.path==counts.path).unwrap();
    let (drawn,space)=p.text_width.expect("counts text layout");
    assert!(drawn<=space+1.0,"actual elided words remain behind their face index: {drawn} > {space}");
    assert!(rune::text::measure(counts.text.as_deref().unwrap(),&[],counts.text_style.unwrap(),None).0>space+5.0,
        "the full text really is longer than the available line");
}

#[test]
fn job226_room_answer_long_model_wraps_with_its_own_column(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let rt=room_window_for_fit(true,true);let elements=rt.elements();
    let card=elements.iter().find(|e|e.key.as_deref()==Some("room-answer-audit-room-post-codec")).expect("answer card");
    // RoomScreen.tsx:1236–1258: the face owns the name; routeChrome supplies
    // the full recorded model label, not a raw runtime/model string.
    let expected=locust_core::teammate_tooltip::route_chrome("codex",LONG_MODEL,
        &locust_core::teammate_tooltip::model_display_name("codex",LONG_MODEL)," / ");
    let route=elements.iter().find(|e|e.key.as_deref()==Some("room-answer-route-audit-room-post-codec")&&e.text.as_deref()==Some(expected.as_str())).expect("full recorded model label");
    let proof=rt.layout_audit().into_iter().find(|p|p.path==route.path).unwrap();
    let (words,space)=proof.text_width.expect("the recorded route has laid-out words");
    assert!(inside(route.rect,card.rect,true),"the whole model label stays in its own card: {:?} in {:?}",route.rect,card.rect);
    assert!(words<=space+1.0,"the label's actual lines fit its available text: {words} > {space}");
    let owner=elements.iter().find(|e|e.key.as_deref()==Some("room-answer-face-audit-room-post-codec")).expect("owner face");
    assert!(!elements.iter().any(|e|e.path.starts_with(&format!("{}/",card.path))&&e.text.as_deref()==Some("Codec")),
        "RoomScreen.tsx:1247 no second name next to a known face");
    assert!(route.rect[1]>=owner.rect[1]+owner.rect[3]-0.5 || route.rect[0]>=owner.rect[0]+owner.rect[2]-0.5,
        "the long route never overlaps the face, whether it wraps below or alongside: {:?} vs {:?}",route.rect,owner.rect);
    let open=elements.iter().find(|e|e.key.as_deref()==Some("room-answer-open-audit-room-post-codec")).expect("answer Open");
    assert!(inside(open.rect,card.rect,true),"answer action remains in its own column");
    assert!(rt.layout_audit().iter().find(|p|p.path==open.path).unwrap().centre_hits,"the actual centre reaches this answer");
}

/// Optional focused default geometry manifest: in the independent mutation
/// build run this once without a fault and once with only the old layout
/// restored. These are actual drawn boxes at the ordinary 1215x800 startup
/// size, not a new picture lock. Compare only the affected room's elements.
#[test]
fn job226_room_default_geometry_manifest(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut rt=room_window_for_fit(false,false);
    rt.set_viewport((1215.0,800.0),1.0);settle(&mut rt);
    let elements=rt.elements();
    let post=elements.iter().find(|e|e.key.as_deref()==Some("room-post-audit-room-post")).expect("actual room post");
    let prefix=format!("{}/",post.path);
    for e in elements.iter().filter(|e|!e.exiting && e.path.starts_with(&prefix)) {
        let relevant=e.text_style.is_some() || e.key.as_deref().is_some_and(|k|
            k.starts_with("room-posthead-face-")||k.starts_with("room-answer-")||k.starts_with("room-post-time-"));
        if !relevant || e.opacity<=0.01 {continue;}
        let rect=[e.rect[0]-post.rect[0],e.rect[1]-post.rect[1],e.rect[2],e.rect[3]];
        let label=e.key.as_deref().unwrap_or("unkeyed");
        let words=e.text.as_deref().unwrap_or("").replace(['\n','\t']," ");
        eprintln!("LAYOUT_GEOMETRY\t{label}\t{words}\t{:?}",rect);
    }
}

#[inline(never)]
fn fit_fixture(fixture:fn(&mut State),size:(f32,f32),long:bool)->Box<Runtime<State>>{
    let mut s=State::default();fixture(&mut s);
    s.demo=true;s.browser.initialized=true;s.reduced_motion.set(true);
    if long {lengthen(&mut s);}
    let mut rt=Box::new(Runtime::with_text(s,crate::view,size,rune::Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    settle(&mut rt);rt
}

#[test]
fn job226_long_model_picker_label_ellipsizes_within_its_own_clickable_row(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut rt=fit_fixture(models_scene,WIDE,true);
    let elements=rt.elements();
    let key="model-codex-gpt-6-astra";
    let row=elements.iter().find(|e|e.key.as_deref()==Some(key)).expect("the actual available model row");
    let label=elements.iter().find(|e|e.path.starts_with(&format!("{}/",row.path))&&e.text.as_deref()==Some(LONG_MODEL)).expect("the real long display name");
    let proof=rt.layout_audit().into_iter().find(|p|p.path==label.path).unwrap();
    let (words,space)=proof.text_width.expect("actual laid-out text");
    assert!(inside(label.rect,row.rect,true),"label stays in row: {:?} vs {:?}",label.rect,row.rect);
    assert!(label.rect[2]<=row.rect[2]*0.6+0.5,"the label does not consume the detail's seat");
    assert!(words<=space+1.0&&rune::text::measure(LONG_MODEL,&[],label.text_style.unwrap(),None).0>space+1.0,
        "the full model name is genuinely longer, and the laid-out words fit: {words} vs {space}");
    assert!(rt.layout_audit().iter().find(|p|p.path==row.path).unwrap().centre_hits);
    assert!(pressed(&mut rt,key,"picker-witness"));
    assert!(rt.state.model_menu.is_none(),"the visible row takes its own model's press");
    assert!(rt.state.picks.values().any(|p|p.model=="gpt-6-astra"),"the pressed row selected its own model");
}

#[inline(never)]
fn title_fit(fixture:fn(&mut State),prefix:&str){
    // Use the real title refresh after mounting the ordinary fixture, as
    // the census does. The sidebar's first mounted memo contains the old
    // list; choosing an initial long State alone does not exercise an update.
    let mut rt=fit_fixture(fixture,WIDE,false);
    rt.update(|s,_|lengthen(s));settle(&mut rt);
    let els=rt.elements();
    let title=els.iter().find(|e|e.key.as_deref().is_some_and(|k|k.starts_with(prefix))&&e.text.as_deref().is_some_and(|t|t.contains("And its second line"))).expect("a long real conversation title");
    let facts=rt.layout_audit();
    let mut at=facts.iter().find(|p|p.path==title.path).unwrap().parent.as_deref();
    let owner=loop {
        let p=at.expect("title has a real row");
        let e=els.iter().find(|e|e.path==p).unwrap();
        if e.role=="button"{break e;}
        at=facts.iter().find(|f|f.path==p).unwrap().parent.as_deref();
    };
    assert!(inside(title.rect,owner.rect,false),"one line title stays in its own row: {:?} vs {:?}",title.rect,owner.rect);
    assert!(title.rect[3]<owner.rect[3],"a clipped title is one actual text line");
    assert!(title.text.as_deref().is_some_and(|t|!t.contains('\n')&&t.contains("And its second line")));
    assert!(owner.label.as_deref().is_some_and(|w|w.contains("\n")&&w.contains("And its second line")),"the original title hasn't been rewritten in the stored/semantic label");
}
#[test]
fn job226_sidebar_title_keeps_a_two_line_name_on_the_css_one_line_row(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    title_fit(org_sidebar_scene,"conversation-title-");
}
#[test]
fn job226_rail_title_keeps_a_two_line_name_on_the_css_one_line_row(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    title_fit(rail::flyout_scene,"rail-title-");
}

#[inline(never)]
fn print_geometry(fixture:fn(&mut State),scope:&str,owner_prefix:&str){
    let rt=fit_fixture(fixture,(1215.0,800.0),false);let els=rt.elements();
    for e in els.iter().filter(|e|!e.exiting && e.key.as_deref().is_some_and(|k|k.starts_with(owner_prefix))) {
        let prefix=format!("{}/",e.path);
        if !area(e.visible){continue;}
        for item in els.iter().filter(|i|!i.exiting&&(i.path==e.path||i.path.starts_with(&prefix))&&i.opacity>0.01) {
            if !area(item.rect){continue;}
            let rect=item.rect;
            let words=item.text.as_deref().unwrap_or("").replace(['\n','\t']," ");
            let label=item.key.as_deref().unwrap_or("unkeyed");
            eprintln!("LAYOUT_GEOMETRY\t{scope}:{}:{label}\t{words}\t{:?}",e.key.as_deref().unwrap(),rect);
        }
    }
}
#[test]
fn job226_default_picker_sidebar_rail_geometry_manifests(){
    let _scope=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    print_geometry(models_scene,"picker","model-codex-gpt-6-astra");
    print_geometry(org_sidebar_scene,"sidebar","conversation-title-");
    print_geometry(rail::flyout_scene,"rail","rail-title-");
}

// Job 227 E5: actual retained list rows in the thread, not a measurement of a
// stand-in marker font. A list crossing 9→10 has to reserve the wider number
// for both rows; nested number boxes have the same obligation.
const ORDERED_WITNESS: &str = "1. First list item\n2. Second list item\n\nAn intervening paragraph.\n\n9. Before the next decade\n10. After the next decade\n\n- Outer bullet item\n  1. Nested first item\n  2. Nested second item";

#[inline(never)]
fn marker_window(reply: &str, mono: &str, size: &str) -> Box<Runtime<State>> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    let items = vec![
        ledger::Item::User("A list of things".into()),
        ledger::Item::Assistant { item_id: "marker-reply".into(), text: ORDERED_WITNESS.into(), r#final: true },
    ];
    let pane = s.ledger.as_mut().unwrap();
    pane.items = items.clone();
    pane.snapshot.items = items;
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    s.flight = None;
    s.demo = true;
    s.browser.initialized = true;
    s.settings_panel.settings.reply_font = reply.into();
    s.settings_panel.settings.code_font = mono.into();
    s.settings_panel.settings.reply_size = size.into();
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1240.0, 1100.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(look::BASE_FONTS, look::FAMILIES)));
    settle(&mut rt);
    rt
}

fn numbered_item(elements: &[ElementInfo], marker: &str, body: &str) -> (ElementInfo, ElementInfo, ElementInfo) {
    let ancestors = |index: usize| std::iter::successors(elements[index].parent, |&i| elements[i].parent);
    let body = elements.iter().position(|e| !e.exiting && e.text.as_deref() == Some(body)).expect("the reply item is mounted");
    let row = ancestors(body).find(|&i| elements[i].role == "listitem").expect("the text belongs to a list item");
    let marker = elements.iter().enumerate().find(|(i,e)| !e.exiting && e.text.as_deref() == Some(marker)
        && ancestors(*i).find(|&i| elements[i].role == "listitem") == Some(row)).expect("the item's own marker").0;
    let list = ancestors(row).find(|&i| elements[i].role == "list").expect("the containing list");
    (elements[marker].clone(), elements[body].clone(), elements[list].clone())
}

fn marker_room(rt: &Runtime<State>, marker: &ElementInfo) -> (f32, f32) {
    rt.layout_audit().iter().find(|p| p.path == marker.path).and_then(|p| p.text_width).expect("the actual marker's retained text layout")
}

#[test]
fn job227_actual_atkinson_markers_fit_the_widest_number_of_each_list() {
    let _family = rune::text::with_families(look::FAMILIES.0, look::FAMILIES.1);
    let rt = marker_window("atkinson", "atkinson", "largest");
    let elements = rt.elements();
    for ((num1, body1), (num2, body2), indent) in [
        (("1.", "First list item"), ("2.", "Second list item"), 20.0_f32),
        (("9.", "Before the next decade"), ("10.", "After the next decade"), 20.0),
        (("1.", "Nested first item"), ("2.", "Nested second item"), 12.0),
    ] {
        let (a, first, list) = numbered_item(&elements, num1, body1);
        let (b, second, _) = numbered_item(&elements, num2, body2);
        let (words_a, room_a) = marker_room(&rt, &a);
        let (words_b, room_b) = marker_room(&rt, &b);
        let widest = words_a.max(words_b);
        assert!(room_a + 0.01 >= widest && room_b + 0.01 >= widest,
            "{num1}/{num2}: actual Atkinson Mono needs {widest:.2}; allocated widths {room_a:.2}/{room_b:.2}");
        assert!((a.rect[2] - b.rect[2]).abs() < 0.01, "a list's markers have one common width");
        let font = a.text_style.unwrap();
        assert_eq!(font.family, rune::Family::Mono, "the actual marker uses the selected code face, not the reply face");
        let gap = rune::text::measure("x x", &[], font, None).0 - rune::text::measure("xx", &[], font, None).0;
        let expected = indent.max(widest.ceil() + gap);
        assert!((a.rect[2] - expected).abs() < 0.1, "the marker width is just the actual widest number and trailing space: {} vs {expected}", a.rect[2]);
        for (number, text) in [(a, first), (b, second)] {
            assert!((text.rect[0] - list.rect[0] - indent).abs() < 0.1, "the reader's existing item inset is retained");
            assert!(number.visible[0] <= number.rect[0] + 1.0 && number.visible[0] + number.visible[2] >= number.rect[0] + number.rect[2] - 1.0,
                "the complete outside marker is horizontally visible in the actual conversation");
            assert!((number.rect[0] + number.rect[2] - text.rect[0]).abs() < 0.1, "marker box ends at its own item's beginning");
            assert!((number.rect[1] - text.rect[1]).abs() < 0.1, "marker stays on its own first line");
        }
    }
}

fn glyph_boxes(rt: &Runtime<State>, marker: &ElementInfo, body: &ElementInfo) -> Vec<[f32; 4]> {
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] >= marker.rect[0] - 2.0 && i.rect[0] < body.rect[0] - 0.5
        && i.rect[1] >= marker.rect[1] && i.rect[1] < marker.rect[1] + marker.rect[3])
        .map(|i| [i.rect[0] - body.rect[0], i.rect[1] - marker.rect[1], i.rect[2], i.rect[3]]).collect()
}

// The old marker ends a space before the item. Compare its real glyph instances,
// not just the nominal padding; the default reply must not shift by a point.
fn old_marker_glyphs(number: &str, font: rune::TextStyle, indent: f32) -> Vec<[f32; 4]> {
    let gap = rune::text::measure("x x", &[], font, None).0 - rune::text::measure("xx", &[], font, None).0;
    let mut rt = Runtime::new((number.to_owned(), font, indent, gap), |(number, font, indent, gap), _| {
        row().pl(96.0).child(text(number.clone()).font(*font).exact_lines().w(*indent).align(rune::Align::End).pr(*gap).key("original-number"))
            .child(el().w(1.0).h(font.line_px()).key("original-body"))
    }, (240.0, 80.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let mark = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("original-number")).unwrap();
    let body = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("original-body")).unwrap();
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .map(|i| [i.rect[0] - body.rect[0], i.rect[1] - mark.rect[1], i.rect[2], i.rect[3]]).collect()
}

#[test]
fn job227_default_numbered_item_and_nested_marker_keep_their_old_glyph_and_body_positions() {
    let _family = rune::text::with_families(look::FAMILIES.0, look::FAMILIES.1);
    let rt = marker_window("figtree", "geist", "standard");
    let elements = rt.elements();
    for (number, body, indent) in [("1.", "First list item", 20.0), ("1.", "Nested first item", 12.0)] {
        let (mark, body, list) = numbered_item(&elements, number, body);
        assert!((body.rect[0] - list.rect[0] - indent).abs() < 0.1, "the existing root/nested item indentation remains");
        let (words, room) = marker_room(&rt, &mark);
        assert!(room + 0.01 >= words, "the default {number} now has its full marker box, including nested defaults");
        assert!((mark.rect[0] + mark.rect[2] - body.rect[0]).abs() < 0.1, "the outside marker's right edge is unchanged");
        let prior = old_marker_glyphs(number, mark.text_style.unwrap(), indent);
        let actual = glyph_boxes(&rt, &mark, &body);
        assert_eq!(prior.len(), 2, "both original glyphs were shaped");
        assert_eq!(actual.len(), 2, "both current glyphs paint beside the item");
        assert!(prior.iter().zip(&actual).all(|(a,b)| a.iter().zip(b).all(|(a,b)| (a-b).abs() <= 1.0)),
            "the old and new marker's glyph geometry stays at the same right edge: {prior:?} vs {actual:?}");
    }
}

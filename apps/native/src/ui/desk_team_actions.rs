//! Browser Team removal goes through the actual desktop Team worker.
//! The browser already holds DeskHost's existing active-browser authority.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue},store::Store};
use serde_json::{json,Value};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex}};

pub(super) const CHANNELS:&[&str]=&["teammates:remove","scout:notes","scout:edit-post","rooms:post",
    "scout:log","scout:look","scout:tune","scout:set","scout:dismiss","scout:post","scout:fix-again","scout:fix-apply","scout:fix-skip","scout:away-status"];
#[derive(Clone,PartialEq,Eq)]
struct Profile{root:PathBuf,electron:PathBuf}
impl Profile {fn of(store:&Store)->Self {Self{root:store.root().to_owned(),electron:store.electron().to_owned()}}}
struct Removed{scope:Profile,id:String,own:bool}
#[derive(Default)]
pub(super) struct Changes {
    removed:Mutex<Vec<Removed>>,
    removal:Mutex<()>,
    room_posts:Mutex<Vec<Profile>>,
    scout:Mutex<Option<(Profile,std::sync::Weak<locust_core::scout::host::ScoutHost>)>>,
    away:Mutex<Option<(Profile,std::sync::Weak<locust_core::scout_away::ScoutAway>)>>,
    away_answer:Mutex<Option<(Profile,locust_core::scout_away::ScoutAwayStatus)>>,
}
pub(super) type Shared=Arc<Changes>;
fn refused()->DeskValue {DeskValue::Json(json!({"ok":false,"error":{"code":"TEAMMATE_REJECTED","message":"That teammate could not be removed."}}))}
/// main/index.ts:7432–7450; App.tsx:7134–7163.
/// The request worker does the real write and returns its own receipt,
/// independently of any movement on the covered window.
/// Only the window's already-owned Scout may answer a browser. Hold a
/// weak receipt: replacing the desktop profile never keeps its host alive.
pub(super) fn publish(s:&State,changes:&Shared){
    let current=s.data.as_ref().and_then(|store|{
        s.scout.host.as_ref().filter(|host|host.matches_store(store))
            .map(|host|(Profile::of(store),Arc::downgrade(host)))
    });
    *changes.scout.lock().unwrap_or_else(|e|e.into_inner())=current;
    let away=s.data.as_ref().and_then(|store|crate::phone_section::scout_away_owner(s).map(|owner|(Profile::of(store),Arc::downgrade(&owner))));
    *changes.away.lock().unwrap_or_else(|e|e.into_inner())=away;
}

const BAD_SCOUT:&str="Scout could not read that request.";
fn scout_id(v:&Value)->Result<&str,String>{v.as_str().filter(|id|locust_core::ledger::safe_id(id)).ok_or_else(||BAD_SCOUT.into())}
fn scout_change(v:&Value)->Result<locust_core::scout::types::ScoutChange,String>{
    use locust_core::scout::types::{ScoutChange,ScoutWatchesPatch,ScoutQuietHours,SCOUT_EVERY_MINUTES,SCOUT_BRIEF_HOURS};
    let obj=v.as_object().ok_or(BAD_SCOUT)?;
    // shared/scout.ts:248–250 and desk-calls: scout:set excludes fixes.
    // Never accept a teammate/route, automatic fix permission or other
    // field the browser could use to widen the host's authority.
    if obj.keys().any(|k|!matches!(k.as_str(),"on"|"everyMinutes"|"watches"|"notify"|"goal"|"waitWhileWorking"|"quiet"|"briefAt")){
        return Err(BAD_SCOUT.into());
    }
    let flag=|key:&str|obj.get(key).map(|v|v.as_bool().ok_or(BAD_SCOUT)).transpose();
    let hours=|value:&Value|value.as_u64().and_then(|v|u32::try_from(v).ok()).filter(|v|*v<=23).ok_or(BAD_SCOUT);
    let every_minutes=obj.get("everyMinutes").map(|v|v.as_u64().and_then(|n|u32::try_from(n).ok()).filter(|n|SCOUT_EVERY_MINUTES.contains(n)).ok_or(BAD_SCOUT)).transpose()?;
    let goal=obj.get("goal").map(|v|v.as_str().map(str::to_owned).ok_or(BAD_SCOUT)).transpose()?;
    let quiet=match obj.get("quiet"){
        None=>None,Some(Value::Null)=>Some(None),Some(value)=>{
            let q=value.as_object().filter(|q|q.len()==2&&q.contains_key("from")&&q.contains_key("to")).ok_or(BAD_SCOUT)?;
            let (from,to)=(hours(&q["from"])?,hours(&q["to"])?);
            if from==to{return Err(BAD_SCOUT.into());}
            Some(Some(ScoutQuietHours{from,to}))
        }
    };
    let brief_at=match obj.get("briefAt"){None=>None,Some(Value::Null)=>Some(None),Some(v)=>Some(Some(hours(v).ok().filter(|h|SCOUT_BRIEF_HOURS.contains(h)).ok_or(BAD_SCOUT)?))};
    let watches=if let Some(value)=obj.get("watches"){
        let w=value.as_object().ok_or(BAD_SCOUT)?;
        if w.keys().any(|k|!matches!(k.as_str(),"comments"|"github"|"teammates"|"check")){return Err(BAD_SCOUT.into());}
        let flag=|key:&str|w.get(key).map(|v|v.as_bool().ok_or(BAD_SCOUT)).transpose();
        Some(ScoutWatchesPatch{comments:flag("comments")?,github:flag("github")?,teammates:flag("teammates")?,check:flag("check")?})
    }else{None};
    Ok(ScoutChange{on:flag("on")?,every_minutes,watches,notify:flag("notify")?,goal,wait_while_working:flag("waitWhileWorking")?,quiet,brief_at,fixes:None})
}

pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,
    desk:crate::desk_reads::Shared,changes:Shared,wake:Option<Waker>){
    for &channel in CHANNELS.iter().filter(|channel|channel.starts_with("scout:")) {
        let store=store.clone();let desk=desk.clone();let changes=changes.clone();let wake=wake.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            // A scoped read stays checked until its result; a mutation
            // carries its own accepted address and never repeats on loss.
            if channel=="scout:log"{
                if !args.is_empty(){return Err(BAD_SCOUT.into());}
                return crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|{
                    let host=changes.scout.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
                        .filter(|(scope,_)|scope==&Profile::of(&store)).and_then(|(_,host)|host.upgrade())
                        .ok_or("Scout’s record is not available yet.")?;
                    let log=host.scout.log_checked()?;
                    Ok(DeskValue::Json(json!({"entries":log.entries.iter().map(|row|row.to_json()).collect::<Vec<_>>(),
                        "held":log.held.iter().map(|row|row.to_json()).collect::<Vec<_>>()})))
                },channel);
            }
            if channel=="scout:away-status"{
                let check=match args{[]|[DeskValue::Undefined]=>false,[DeskValue::Json(Value::Bool(check))]=>*check,_=>return Err(BAD_SCOUT.into())};
                return crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|{
                    let away=changes.away.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
                        .filter(|(scope,_)|scope==&Profile::of(&store)).and_then(|(_,away)|away.upgrade())
                        .ok_or("Scout’s away record is not available yet.")?;
                    let status=away.status_checked(check)?;
                    let answer=status.to_public_json();
                    *changes.away_answer.lock().unwrap_or_else(|e|e.into_inner())=Some((Profile::of(&store),status));
                    if let Some(wake)=&wake{wake();}
                    Ok(DeskValue::Json(answer))
                },channel);
            }
            let (chosen,made)=crate::desk_reads::in_scope(&desk,&store,|folder,made,_,_|Ok((folder.map(std::path::Path::to_owned),made)),channel)?;
            let folder=chosen.as_ref().filter(|_|!made).cloned();
            let host=changes.scout.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
                .filter(|(scope,_)|scope==&Profile::of(&store)).and_then(|(_,host)|host.upgrade())
                .ok_or("Scout’s record is not available yet.")?;
            if host.deps.workspace_folder_override()!=chosen{return Err("The folder changed before Scout could act.".into());}
            use locust_core::scout::types::ScoutOutcome;
            let result=match (channel,args) {
                ("scout:notes",[DeskValue::Json(Value::String(text))])=>host.scout.save_notes_checked(text),
                ("scout:edit-post",[DeskValue::Json(id),DeskValue::Json(Value::String(text))])=>host.scout.edit_post_checked(scout_id(id)?,text),
                ("scout:look",[])=>host.scout.look_checked(),
                ("scout:set",[DeskValue::Json(change)])=>host.scout.set_from_settings(&scout_change(change)?),
                ("scout:tune",[DeskValue::Json(id)])=>host.scout.tune_checked(scout_id(id)?),
                ("scout:dismiss",[DeskValue::Json(id)])|("scout:dismiss",[DeskValue::Json(id),DeskValue::Undefined])=>
                    host.scout.dismiss_checked(scout_id(id)?,None),
                ("scout:dismiss",[DeskValue::Json(id),DeskValue::Json(how)])=>{
                    let how=match how.as_str(){Some("sent")=>Some(ScoutOutcome::Sent),Some("changed")=>Some(ScoutOutcome::Changed),Some("dismissed")=>Some(ScoutOutcome::Dismissed),None if how.is_null()=>None,_=>return Err(BAD_SCOUT.into())};
                    host.scout.dismiss_checked(scout_id(id)?,how)
                }
                ("scout:post",[DeskValue::Json(id)])=>host.scout.post_visible_checked(scout_id(id)?),
                ("scout:fix-again",[DeskValue::Json(id)])=>host.scout.fix_again_checked(scout_id(id)?),
                ("scout:fix-apply",[DeskValue::Json(id)])=>host.scout.apply_fix_checked(scout_id(id)?,folder.as_deref().ok_or("Choose the folder this fix was prepared for.")?),
                ("scout:fix-skip",[DeskValue::Json(id)])=>host.scout.skip_fix_checked(scout_id(id)?),
                _=>return Err(BAD_SCOUT.into()),
            };
            if let Some(wake)=&wake{wake();}
            Ok(DeskValue::Json(result?.to_json()))
        }));
    }
    {
        let store=store.clone();let desk=desk.clone();let changes=changes.clone();let wake=wake.clone();
        handlers.insert("rooms:post".into(),Arc::new(move|_,args|{
            let workspace=crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|Ok(folder.map(std::path::Path::to_owned)),"rooms:post")?;
            #[cfg(test)]
            let stand_in=desk.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone();
            #[cfg(test)]
            let engine:&dyn locust_core::engine_api::EngineApi=match &stand_in{Some(engine)=>engine.as_ref(),None=>locust_core::engine_api::api()};
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            let (answer,refresh)=locust_core::rooms::desk_post(&store,workspace.as_deref(),engine,args);
            if refresh{
                changes.room_posts.lock().unwrap_or_else(|e|e.into_inner()).push(Profile::of(&store));
                if let Some(wake)=&wake{wake();}
            }
            answer
        }));
    }
    handlers.insert(CHANNELS[0].into(),Arc::new(move|_,args|{
        let [DeskValue::Json(Value::String(id))]=args else{return Ok(refused())};
        if !locust_core::ledger::safe_id(id){return Ok(refused());}
        let _removal=changes.removal.lock().unwrap_or_else(|e|e.into_inner());
        crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|Ok(()),"teammates:remove")?;
        #[cfg(test)]
        let stand_in=desk.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone();
        #[cfg(not(test))]
        let stand_in=None;
        let Ok(own)=crate::people_panel::remove_on_disk(&store,id,false,stand_in) else{return Ok(refused());};
        changes.removed.lock().unwrap_or_else(|e|e.into_inner()).push(Removed{scope:Profile::of(&store),id:id.clone(),own});
        if let Some(wake)=&wake{wake();}
        Ok(DeskValue::Json(json!({"ok":true,"data":{}})))
    }));
}
pub(super) fn poll(s:&mut State,changes:&Shared)->bool {
    let removed=std::mem::take(&mut *changes.removed.lock().unwrap_or_else(|e|e.into_inner()));
    let Some(scope)=s.data.as_ref().map(Profile::of) else{return false};
    let mut changed=false;
    if let Some((profile,status))=changes.away_answer.lock().unwrap_or_else(|e|e.into_inner()).take(){
        if profile==scope{changed|=crate::phone_section::land_desk_away(s,status);}
    }
    let mut room_posts=changes.room_posts.lock().unwrap_or_else(|e|e.into_inner());
    room_posts.retain(|profile|profile==&scope);
    if !room_posts.is_empty() && !s.rooms.action_job.is_pending() && !s.rooms.change_job.is_pending(){
        room_posts.clear();drop(room_posts);
        s.rooms.load_job.cancel();
        crate::room_screen::refresh(s);changed=true;
    } else {drop(room_posts);}
    for receipt in removed.into_iter().filter(|r|r.scope==scope) {
        crate::people_panel::apply_desk_removal(s,&receipt.id,receipt.own);
        changed=true;
    }
    changed
}

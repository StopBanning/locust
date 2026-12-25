//! Public paired-browser calls for stored team things. DeskHost performs
//! access checks and orders mutations before reaching these same checked
//! writers used by the desktop. No window-state draft or caller folder.
use crate::{desk_host::DeskValue, groups, people, room_store, store::Store};
use serde_json::{json, Value};
use std::path::Path;

pub const CHANNELS: &[&str] = &[
    "groups:create", "groups:rename", "groups:remove", "groups:instructions", "groups:route", "groups:assign",
    "rooms:create", "rooms:rename", "rooms:remove",
    "memory:add", "memory:remove", "memory:restore", "memory:update",
    "approval-rules:list",
];

fn rejected(code: &str, message: &str) -> Value {
    json!({"ok":false,"error":{"code":code,"message":message}})
}
fn empty() -> Value { json!({"ok":true,"data":{}}) }
fn need<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key].as_str().ok_or_else(|| "That request could not be read.".into())
}
fn single(v: &Value) -> Result<&str, String> {
    v.as_str().ok_or_else(|| "That request could not be read.".into())
}
fn group(store: &Store, channel: &str, asked: &Value) -> Result<Value,String> {
    // main/index.ts:7612–7676. Checked store writer takes the file lock.
    match channel {
        "groups:create" => { groups::create_group(store, single(asked)?)?; }
        "groups:rename" => { groups::rename_group(store, need(asked,"groupId")?, need(asked,"name")?)?; }
        "groups:remove" => { groups::remove_group(store, single(asked)?)?; }
        "groups:assign" => {
            let selected=need(asked,"missionId")?;
            let root=crate::desk_actions::conversation_root(store,selected)?;
            let tip=crate::auto_compact::tip(store,&root).ok_or("That conversation could not be read.")?;
            let group=match asked.get("groupId"){
                None|Some(Value::Null)=>None,
                Some(value)=>Some(single(value)?),
            };
            let mut keys=Vec::new();
            let mut next=tip;
            loop {
                if keys.len()>=2000 || keys.contains(&next){return Err("That conversation could not be read.".into());}
                let record=crate::desk_actions::recorded(store,&next)?;
                keys.push(next.clone());
                match record["continuesFrom"]["missionId"].as_str(){
                    Some(parent)=>next=parent.to_owned(),
                    None=>break,
                }
            }
            if keys.last()!=Some(&root) || !keys.iter().any(|id|id==selected){return Err("That conversation moved on.".into());}
            groups::assign_conversation(store,&root,&keys,group)?;
        }
        "groups:instructions" => { groups::set_group_instructions(store, need(asked,"groupId")?, need(asked,"instructions")?)?; }
        "groups:route" => {
            let id = need(asked,"groupId")?;
            let route = if let Some(route)=asked.get("route") {
                if !people::is_teammate_route(route){return Err("That route is not one a mission can start on".into());}
                let mode = need(route,"mode")?;
                // A browser must not choose Auto or gain other privileges by
                // writing a group route. Ordinary admission also checks policy.
                if mode == "auto" { return Err("Choose Auto in Locust on your computer.".into()); }
                let optional = |key:&str| -> Result<Option<String>,String> {
                    route.get(key).map(|v|v.as_str().map(str::to_owned).ok_or("That route could not be read.".to_owned())).transpose()
                };
                Some(groups::GroupRoute{runtime:need(route,"runtime")?.into(),model:need(route,"model")?.into(),
                    mode:mode.into(),account:optional("account")?,effort:optional("effort")?})
            }else{None};
            groups::set_group_route(store,id,route)?;
        }
        _ => return Err("That request could not be read.".into()),
    }
    Ok(empty())
}

fn room(store:&Store, channel:&str, asked:&Value)->Result<Value,String>{
    // main/index.ts:7694–7733. Only current roster members may be chosen.
    match channel {
        "rooms:create" => {
            let ids=asked["teammateIds"].as_array().ok_or("Every teammate in a room has to be on the roster.")?
                .iter().map(|v|single(v).map(str::to_owned)).collect::<Result<Vec<_>,_>>()?;
            let roster=people::team_read_only(store)?;
            if ids.iter().any(|id|!roster["teammates"].as_array().is_some_and(|rows| rows.iter().any(|t|t["teammateId"]==*id))){
                return Err("Every teammate in a room has to be on the roster.".into());
            }
            let created=room_store::create(store,need(asked,"name")?,&ids)?;
            Ok(json!({"ok":true,"data":{"room":room_store::room_to_json(&created)}}))
        }
        "rooms:rename" => {
            let renamed=room_store::rename(store,need(asked,"roomId")?,need(asked,"name")?)?;
            Ok(json!({"ok":true,"data":{"room":room_store::room_to_json(&renamed)}}))
        }
        "rooms:remove" => { room_store::remove(store,single(asked)?)?; Ok(empty()) }
        _ => Err("That request could not be read.".into()),
    }
}

fn memory(store:&Store,workspace:Option<&Path>,channel:&str,asked:&Value)->Result<DeskValue,String>{
    // main/index.ts:9193–9230, 9267–9276. The workspace is from the host,
    // never from request JSON. The writer applies the same secret checks.
    match channel {
        "memory:add" => {
            let folder=workspace.ok_or("Choose the folder your teammates work in first.")?;
            let key=people::workspace_id(folder);
            let name=folder.file_name().and_then(|n|n.to_str()).unwrap_or_default();
            people::add_memory_in(store,need(asked,"text")?,None,need(asked,"scope")?,&key,name,json!({"name":"you"}),"kept",None)?;
        }
        "memory:remove" => { people::change_memory(store,single(asked)?,"remove",None)?; }
        "memory:restore" => { people::change_memory(store,single(asked)?,"restore",None)?; }
        "memory:update" => {
            // MemoryScreen sends exactly one of these values per press.
            // Do not perform partial writes for an ambiguous combined call.
            let id=need(asked,"memoryId")?;
            let present=["text","enabled","keep"].into_iter().filter(|key|asked.get(*key).is_some()).count();
            if present != 1 {return Err("That memory change could not be read.".into());}
            if let Some(text)=asked.get("text"){people::change_memory(store,id,"edit",Some(single(text)?))?;}
            else if let Some(enabled)=asked.get("enabled"){
                people::set_memory_enabled(store,id,enabled.as_bool().ok_or("That memory change could not be read.")?)?;
            }else if asked["keep"]==true{people::change_memory(store,id,"keep",None)?;}
            else{return Err("That memory change could not be read.".into());}
        }
        _ => return Err("That request could not be read.".into()),
    }
    // Same public projection as the initial read, including stale file evidence.
    crate::desk_reads::read(store,workspace,"memory:list",&[])
}

pub fn answer(store:&Store,workspace:Option<&Path>,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    if channel=="approval-rules:list"{
        if !args.is_empty(){return Err("That request could not be read.".into());}
        return Ok(DeskValue::Json(match crate::approval_rule_store::list(store){
            Ok(rows)=>json!({"ok":true,"rules":crate::approval_rule_store::to_json(&rows)["rules"]}),
            Err(reason)=>json!({"ok":false,"message":reason}),
        }));
    }
    let [DeskValue::Json(asked)] = args else {return Err("That request could not be read.".into());};
    if channel.starts_with("groups:"){return Ok(DeskValue::Json(group(store,channel,asked).unwrap_or_else(|e|rejected("GROUP_REJECTED",&e))));}
    if channel.starts_with("rooms:"){return Ok(DeskValue::Json(room(store,channel,asked).unwrap_or_else(|e|rejected("ROOM_REJECTED",&e))));}
    if channel.starts_with("memory:"){return memory(store,workspace,channel,asked).or_else(|e|Ok(DeskValue::Json(rejected("MEMORY_REJECTED",&e))));}
    Err("Locust on your computer does not know that call.".into())
}

#[cfg(test)]
#[path="desk_team_tests.rs"]
mod tests;

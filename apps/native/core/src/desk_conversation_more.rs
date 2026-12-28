//! The browser's conversation actions are checked on the same native send,
//! side-question and live handoff roads as the desktop. A missing, corrupt
//! or no-longer-local source is not authority to choose another one.
use super::*;

pub(super) const CHANNELS:&[&str]=&["teammates:tag","mission:hand-off","mission:handoff-preview","side:ask"];
const UNCONFIRMED:&str="The request was not confirmed. Check the conversation before trying again.";
const SOURCE:&str="That conversation could not be read from the local ledger.";
const SIDE_BAD:&str="That request was rejected.";

fn say(message:&str)->Value {json!({"ok":false,"message":message})}

fn chosen(chosen:Option<&Path>)->Result<PathBuf,String>{
    chosen.filter(|p|p.is_absolute()).and_then(|p|p.canonicalize().ok())
        .filter(|p|p.is_dir()&&!installation(p)).ok_or(NO_WORKSPACE.into())
}
fn roster(store:&Store)->Result<Vec<crate::engine::Teammate>,String>{
    native::parse_roster(&crate::people::team_read_only(store)?.to_string())
}
struct Source {
    prior:native::TurnRecords,
    owner:crate::engine::Teammate,
    folder:PathBuf,
}
fn records(store:&Store,mission:&str)->Result<native::TurnRecords,String>{
    let (path,read)=readable_ledger(store,mission)?;
    let metadata=read.records[0]["metadata"].clone();
    // A native or Electron cloud receipt does not authorize a local send.
    locally_recorded(store,mission)?;
    let events=read.records.iter().filter_map(|r|r.get("event").cloned()).collect();
    let checkpoints=read.records.iter().filter(|r|r["recordType"]=="mission.checkpoint").count();
    Ok(native::TurnRecords{path,metadata,events,checkpoints,incomplete:!read.issues.is_empty()})
}
fn source(store:&Store,chosen:&Path,roster:&[crate::engine::Teammate],mission:&str)->Result<Source,String>{
    let prior=records(store,mission)?;
    let owners=crate::people::presentation_owners(store)?.0;
    let owner=match owners.get(mission){
        Some(id)=>roster.iter().find(|t|t.id==*id).cloned().ok_or("That teammate is no longer in the team.")?,
        None=>native::nobody(None,None),
    };
    let recorded=prior.metadata["workspaceId"].as_str().filter(|w|!w.is_empty()&&*w!="native")
        .ok_or("The conversation's folder could not be read.")?;
    let folder=match native::run_folder_choice(store,store.electron(),&owner,Some(chosen.to_owned()),Some(recorded))? {
        native::RunFolder::Here(p)=>p.canonicalize().map_err(|_|"The conversation's folder could not be read.")?,
        refused=>return Err(refused.refusal().unwrap_or_default()),
    };
    if installation(&folder){return Err(NO_WORKSPACE.into());}
    if let Some(reason)=caution_refusal(store,&folder)? {return Err(reason["error"]["message"].as_str().unwrap_or(NO_WORKSPACE).to_owned());}
    Ok(Source{prior,owner,folder})
}
fn exact_id(request:&Value)->Option<&str>{request.as_str().filter(|id|crate::ledger::safe_id(id))}
fn words(request:&Value,most:usize)->Option<&str>{
    request.as_str().filter(|s|!s.trim().is_empty()&&!s.contains('\0')&&s.encode_utf16().count()<=most)
}
fn checked_scope<'a>(request:&'a Value,key:&str)->Result<Option<&'a str>,String>{
    match request.get(key){None|Some(Value::Null)=>Ok(None),Some(v)=>exact_id(v).map(Some).ok_or(SOURCE.into())}
}

fn tags(store:&Store,folder:&Path,engine:&dyn EngineApi,request:&Value)->Result<Value,String>{
    let Some(message)=words(&request["message"],native::MAX_PROMPT_LENGTH) else{
        return Ok(say("Nobody was tagged, or there was nothing to send."));
    };
    let mut seen=std::collections::HashSet::new();
    let ids:Vec<_>=request["teammateIds"].as_array().into_iter().flatten().filter_map(exact_id)
        .filter(|id|seen.insert(*id)).take(crate::tagging::MAX_TAGGED).collect();
    if ids.is_empty(){return Ok(say("Nobody was tagged, or there was nothing to send."));}
    let roster=roster(store)?;
    let from_id=checked_scope(request,"fromTeammateId")?;
    let from_mission=checked_scope(request,"fromMissionId")?;
    let (from,answer)=if let Some(mission)=from_mission {
        let src=source(store,folder,&roster,mission)?;
        if from_id.is_some_and(|id|id!=src.owner.id){return Ok(say("That conversation belongs to another teammate."));}
        let name=if native::is_nobody(&src.owner){None}else{Some(src.owner.name)};
        (name,crate::carry_on::latest_final(&src.prior.events))
    } else {
        let name=from_id.map(|id|roster.iter().find(|t|t.id==id).map(|t|t.name.clone()).ok_or("That teammate is no longer in the team.")).transpose()?;
        (name,None)
    };
    let mut started=vec![];
    let mut refused=vec![];
    for id in ids {
        let Some(mate)=roster.iter().find(|t|t.id==id).cloned() else{
            refused.push(json!({"name":id,"message":"No longer on the team."}));continue;
        };
        // A tag uses the saved route, never an override invented by the
        // browser. A saved Auto route must still be acted on on the computer.
        if mate.runs_in=="auto" {
            refused.push(json!({"name":mate.name,"message":crate::desk::WINDOW_ONLY_SAYS}));continue;
        }
        let effective=match mate.folder.as_deref(){
            Some(path)=>Path::new(path).canonicalize().ok().filter(|p|p.is_dir()),
            None=>Some(folder.to_owned()),
        };
        let Some(effective)=effective.filter(|p|!installation(p)) else{
            refused.push(json!({"name":mate.name,"message":NO_WORKSPACE}));continue;
        };
        if let Some(why)=caution_refusal(store,&effective)? {
            refused.push(json!({"name":mate.name,"message":why["error"]["message"]}));continue;
        }
        let name=mate.name.clone();
        let uncertain=std::cell::Cell::new(false);
        let out=crate::tagging::send_tagged(vec![mate],message,from.as_deref(),answer.as_deref(),|job,mut origin|{
            origin.folder=Some(effective.clone());
            origin.mode=Some(native::requested_mode(Some(&job.teammate.runs_in)));
            match engine.send(job,origin) {
                Ok(receipt) if start_receipt(store,receipt.clone(),None,None).is_some()=>Ok(receipt),
                Ok(_)=>{uncertain.set(true);Err(UNCONFIRMED.into())},
                Err(why)=>{if unknown(&why){uncertain.set(true);}Err(why)},
            }
        });
        if uncertain.get(){return Err(format!("A tag to {name} may already have been sent. Check the conversations before sending again."));}
        started.extend(out.started);
        refused.extend(out.refused.into_iter().map(|(name,message)|json!({"name":name,"message":message})));
    }
    Ok(json!({"ok":true,"started":started,"refused":refused}))
}

fn preview(store:&Store,folder:&Path,request:&Value)->Result<DeskValue,String>{
    let Some(id)=exact_id(&request["followUpOf"]) else{return Ok(DeskValue::Undefined)};
    let Some(runtime)=request["runtime"].as_str().filter(|r|crate::mode_facts::runtime_capabilities(r).is_some()) else{return Ok(DeskValue::Undefined)};
    let Some(prompt)=request["prompt"].as_str() else{return Ok(DeskValue::Undefined)};
    let prompt=crate::groups::utf16_prefix(prompt,20_000);
    let tip=crate::auto_compact::tip(store,id).ok_or(SOURCE)?;
    let roster=roster(store)?;
    let src=source(store,folder,&roster,&tip)?;
    let leave=crate::carry_on::chosen_leave_out(&request["leaveOut"]);
    let mut earlier=Vec::new();
    let mut child=src.prior.metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    let mut seen=std::collections::HashSet::new();
    while let Some(id)=child {
        if earlier.len()>=4{break;}
        if !seen.insert(id.clone()){return Err(SOURCE.into());}
        let prior=records(store,&id)?;
        earlier.insert(0,crate::carry_on::EarlierTurn{
            asked:prior.metadata["prompt"].as_str().ok_or(SOURCE)?.to_owned(),
            answered:crate::carry_on::latest_final(&prior.events),
        });
        child=prior.metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    }
    Ok(DeskValue::Json(native::desk_handoff_preview(store,&tip,src.prior,runtime,&prompt,&leave,&earlier)))
}

fn handoff(store:&Store,folder:&Path,engine:&dyn EngineApi,request:&Value)->Result<Value,String>{
    let invalid=||refused("INTERNAL_ERROR","The handoff request was rejected.");
    let Some(run)=request["runId"].as_str() else{return Ok(invalid())};
    let Some(mission)=run.strip_prefix("run_").filter(|id|crate::ledger::safe_id(id)) else{return Ok(invalid())};
    let roster=roster(store)?;
    let src=source(store,folder,&roster,mission)?;
    if src.prior.metadata["runId"]!=run{return Ok(invalid());}
    let anchor=conversation_root(store,mission)?;
    if crate::auto_compact::tip(store,&anchor).as_deref()!=Some(mission){return Ok(invalid());}
    let Some(runtime)=request["runtime"].as_str().filter(|r|crate::mode_facts::runtime_capabilities(r).is_some()) else{return Ok(invalid())};
    let mode=native::requested_mode(request["mode"].as_str());
    if mode==Mode::Auto{return Err(crate::desk::WINDOW_ONLY_SAYS.into());}
    let packet=native::live_handoff::Request{anchor:anchor.clone(),mission:mission.into(),run:run.into(),runtime:runtime.into(),mode:mode.as_str().into(),
        model:text(request,"model").map(str::to_owned),effort:text(request,"effort").map(str::to_owned),account:text(request,"account").map(str::to_owned)};
    let accepted=match engine.handoff(packet){
        Ok(accepted)=>accepted,
        Err(why) if unknown(&why)=>return Err(UNCONFIRMED.into()),
        Err(why)=>return Ok(refused("HANDOFF_REFUSED",&why)),
    };
    if accepted.started.turn.as_deref()!=Some(accepted.mission.as_str()){return Err(UNCONFIRMED.into());}
    let mut answer=start_receipt(store,accepted.started,Some(&anchor),Some(mission)).ok_or(UNCONFIRMED)?;
    let actual=recorded(store,&accepted.mission).map_err(|_|UNCONFIRMED)?;
    let epoch=actual["continuesFrom"]["checkpointEpoch"].as_u64().ok_or(UNCONFIRMED)?;
    let (_,old)=recorded_ledger(store,mission).map_err(|_|UNCONFIRMED)?;
    let checkpoint=old.records.iter().filter_map(|r|r.get("checkpoint")).find(|c|c["epoch"]==epoch).ok_or(UNCONFIRMED)?;
    let safety=checkpoint["resumeSafety"].as_str().filter(|s|matches!(*s,"safe"|"approval-required")).ok_or(UNCONFIRMED)?;
    let unsettled=checkpoint["unsettledActions"].as_array().ok_or(UNCONFIRMED)?.len();
    if actual["switchUnsettledCount"].as_u64()!=Some(unsettled as u64){return Err(UNCONFIRMED.into());}
    answer["data"]["continuesFrom"]=json!({"missionId":mission,"checkpointEpoch":epoch});
    answer["data"]["resumeSafety"]=json!(safety);
    answer["data"]["unsettledCount"]=json!(unsettled);
    answer["data"]["omittedBriefing"]=json!(actual["continuesFrom"]["leftOut"].as_array().cloned().unwrap_or_default());
    Ok(answer)
}

fn side(store:&Store,folder:&Path,engine:&dyn EngineApi,args:&[DeskValue])->Result<Value,String>{
    let [DeskValue::Json(of),DeskValue::Json(question),DeskValue::Json(count)]=args else{return Ok(say(SIDE_BAD))};
    let Some(question)=words(question,native::MAX_PROMPT_LENGTH) else{return Ok(say("Write the question first."))};
    let Some(of)=exact_id(of) else{return Ok(say("That conversation is not in the record."))};
    let count=count.as_u64().filter(|n|*n>=1&&*n<=(1<<53)-1).unwrap_or(1);
    let roster=roster(store)?;
    let src=source(store,folder,&roster,of)?;
    let route=native::recorded_turn_route(&src.prior.metadata).ok_or(SOURCE)?;
    if !crate::side_question::can_fork_runtime(&route.runtime){
        return Ok(say(&format!("{} cannot answer on the side of a conversation: it has no way to copy one.",crate::carry_on::display_name(&route.runtime))));
    }
    let mut owner=src.owner;
    owner.runtime=Some(route.runtime.clone());owner.account=route.account.clone();
    let job=native::Send{teammate:owner,conversation:None,prompt:question.trim().to_owned(),model:route.model,effort:route.effort};
    let origin=native::Origin{folder:Some(src.folder),runtime:Some(route.runtime),mode:Some(Mode::Ask),
        account:Some(route.account),started_by:Some(json!({"kind":"side","of":of,"question":count})),..Default::default()};
    let receipt=match engine.send(job,origin){Ok(s)=>s,Err(why) if unknown(&why)=>return Err(UNCONFIRMED.into()),Err(why)=>return Ok(say(&why))};
    let mission=receipt.turn.as_deref().filter(|id|crate::ledger::safe_id(id)).ok_or(UNCONFIRMED)?;
    if receipt.conversation_id!=mission{return Err(UNCONFIRMED.into());}
    let actual=recorded(store,mission).map_err(|_|UNCONFIRMED)?;
    if actual["startedBy"]["kind"]!="side"||actual["startedBy"]["of"]!=of||actual["mode"]!="ask"{return Err(UNCONFIRMED.into());}
    let run=format!("run_{mission}");
    if actual["runId"]!=run{return Err(UNCONFIRMED.into());}
    Ok(json!({"ok":true,"data":{"runId":run,"missionId":mission}}))
}

pub(super) fn answer(store:&Store,chosen_folder:Option<&Path>,engine:&dyn EngineApi,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    let folder=chosen(chosen_folder)?;
    if channel=="side:ask"{return side(store,&folder,engine,args).map(DeskValue::Json);}
    let [DeskValue::Json(request)]=args else{return Err("That call could not be read.".into())};
    match channel{
        "teammates:tag"=>tags(store,&folder,engine,request).map(DeskValue::Json),
        "mission:hand-off"=>handoff(store,&folder,engine,request).map(DeskValue::Json),
        "mission:handoff-preview"=>preview(store,&folder,request),
        _=>Err("Locust on your computer does not know that call.".into()),
    }
}

pub(super) fn queue_destination(store:&Store, folder:&Path, mission:&str)->Result<(),String>{
    let folder=chosen(Some(folder))?;
    let roster=roster(store)?;
    let src=source(store,&folder,&roster,mission)?;
    if src.prior.metadata["startedBy"]["kind"]=="side" || src.prior.metadata["panelSlot"]==true {return Err(SOURCE.into());}
    // Comparison columns and judges are not ordinary conversation
    // queue destinations, even when their ledger headers name a project.
    for root in [store.root(),store.electron()]{
        let compares=crate::compare::CompareStore::new(root.to_owned(),None)?.list()?;
        if crate::compare::compare_membership(&compares).contains_key(mission)
            || crate::compare::judge_mission_ids(&compares).contains(mission){
            return Err("This queue belongs in the comparison, not a conversation.".into());
        }
    }
    Ok(())
}

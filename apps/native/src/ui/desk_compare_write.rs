//! Browser Compare mutations use the same worker implementations as the
//! window. DeskHost has already admitted an active browser and its one
//! request id. Only a published, locally chosen project may be supplied.
use super::*;
use locust_core::{desk_compare,desk_host::DeskValue,engine_api::EngineApi};
use serde_json::{Value,json};

pub(crate) const CHANNELS:&[&str]=&[
    "compare:start","compare:ask","compare:keep","compare:retry",
    "compare:add-model","compare:judge","compare:draft-points"
];

const MEASUREMENT:&str="A run of your benchmark is a measurement: nothing in it is asked again, kept or added to. Use the comparison it runs again.";
const NO_COMPARE:&str="That comparison is no longer here.";
fn text(v:&Value,k:&str)->Option<String>{v[k].as_str().filter(|s|!s.is_empty()).map(str::to_owned)}
fn object(args:&[DeskValue])->Result<&Value,String>{
    match args{[DeskValue::Json(v)] if v.is_object()=>Ok(v),_=>Err("The request was rejected.".into())}
}
fn pair<'a>(args:&'a [DeskValue])->Result<(&'a str,&'a str),String>{
    match args{[DeskValue::Json(Value::String(a)),DeskValue::Json(Value::String(b))]=>Ok((a,b)),_=>Err(NO_COMPARE.into())}
}
fn route(v:&Value,default_model:bool,why:&str)->Result<CompareRoute,String>{
    CompareRoute::desk_route(v,default_model).ok_or_else(||why.into())
}
fn cmp_store(store:&crate::store::Store)->Result<locust_core::compare::CompareStore,String>{
    store.check(&store.root().join("compares.json")).map_err(|_|"The comparisons could not be read.")?;
    locust_core::compare::CompareStore::from_store(store)
}
/// Acquire before loading the live record or choosing the project. The
/// browser and the desktop worker never load two mutation snapshots.
fn guarded(store:&crate::store::Store,chosen:Option<&Path>,id:&str)
    ->Result<(Compare,PathBuf,locust_core::compare::CompareOperation),String>{
    let operation=locust_core::compare::begin_operation(store,id)?;
    let cmp=cmp_store(store)?.get(id)?.ok_or(NO_COMPARE)?;
    if cmp.rerun_of.is_some(){return Err(MEASUREMENT.into());}
    let folder=desk_compare::checked_project(store,chosen,&cmp)?;
    for col in &cmp.slots{desk_compare::checked_copy(store,&cmp,col)?;}
    Ok((cmp,folder,operation))
}
fn response(compare:&Compare,refused:&[(CompareSlotId,String)])->Value{
    json!({"ok":true,"data":{"compare":desk_compare::public_compare(compare),
        "refused":refused.iter().map(|(slot,message)|json!({"slot":slot.as_str(),"message":message})).collect::<Vec<_>>()}})
}

/// Start/Ask can have admitted some columns even if others lost the reply.
/// Never turn that into Electron's definitive all-refused composer result
/// (App.tsx:5130–5135,5169–5178). Its existing column message is a display
/// projection only: the durable comparison contains no forged refusal.
fn file_response(receipt:FileReceipt)->Value{
    let mut result=response(&receipt.compare,if receipt.uncertain_columns.is_empty()&&receipt.receipt_problems.is_empty(){&receipt.refused_now}else{&[]});
    if !receipt.uncertain_columns.is_empty(){
        if let Some(slots)=result["data"]["compare"]["slots"].as_array_mut(){
            for col in slots{
                if receipt.uncertain_columns.iter().any(|slot|col["slot"]==slot.as_str()){
                    col["refused"]=json!(locust_core::compare::UNKNOWN_COMPARISON);
                }
            }
        }
    }
    result
}
fn start(store:&crate::store::Store,chosen:Option<&Path>,engine:&dyn EngineApi,args:&[DeskValue])->Result<Value,String>{
    let folder=desk_compare::folder(chosen)?;
    let input=object(args)?;
    let prompt=text(input,"prompt").map(|s|s.trim().to_owned()).filter(|s|!s.is_empty())
        .ok_or("There is nothing to compare yet. Write the ask first.")?;
    let owner=text(input,"teammateId");
    if input.get("teammateId").is_some_and(|v|!v.is_null()&&!v.is_string()){return Err("That teammate is no longer on the team.".into());}
    let mut routes=input["routes"].as_array().ok_or("Pick 2 or 3 different models to compare.")?
        .iter().map(|v|route(v,true,"Pick a model to compare.")).collect::<Result<Vec<_>,_>>()?;
    if !(MIN_COMPARE_SLOTS..=MAX_COMPARE_SLOTS).contains(&routes.len()){return Err("Pick 2 or 3 different models to compare.".into());}
    if let Some(why)=locust_core::compare::compare_launch_refusal(owner.as_deref(),&routes){return Err(why)}
    if let Some(why)=locust_core::compare::compare_skill_refusal(&routes){return Err(why)}
    let changes=input["changes"]==true;
    let blind=input["blind"]==true;
    if blind {
        let mut seed=locust_core::invariants::unique_nanos() as usize;
        routes=shuffled_columns(&routes,|upper|{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);(seed>>16)%upper});
    }
    let teammates=routes.iter().map(|r|desk_compare::teammate(store,owner.as_deref(),r)).collect::<Result<Vec<_>,_>>()?;
    let receipt=create_and_start_columns_with_engine(store.clone(),Some(folder),CreateCompareInput{
        teammate_id:owner,prompt,routes,changes,changes_in:None,blind,base:None,rerun_of:None
    },teammates,false,engine)?;
    Ok(file_response(receipt))
}
fn kept(cmp:&Compare)->Result<(),String>{
    if cmp.kept.is_some(){Err("You kept one already; this conversation carries on with it.".into())}else{Ok(())}
}

pub(super) fn judge_spoken(store:&crate::store::Store,cmp:&Compare,engine:&dyn EngineApi)->Result<HashMap<String,(String,Option<ColumnCheck>)>,String>{
    let until=std::time::Instant::now()+Duration::from_secs(30);
    // Electron checkOf waits for the post-turn slot briefly (index.ts:8211–8218).
    // Never infer "no check" from an unanswered engine read.
    let checks=loop{
        let live=engine.running_missions_now()?;
        let check=engine.running_checks_now()?;
        let relevant=cmp.slots.iter().filter_map(|col|col.mission_ids.last());
        if !relevant.into_iter().any(|id|live.contains(id)||check.iter().any(|(m,_)|m==id))||std::time::Instant::now()>=until{
            break check.into_iter().collect::<HashMap<String,String>>();
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let mut spoken=HashMap::new();
    for col in &cmp.slots{
        let Some(id)=col.mission_ids.last() else{continue};
        let snap=desk_compare::snapshot(store,id)?;
        if snap.running||snap.run_end!=Some(locust_core::ledger::RunEnd::Completed){continue;}
        let words=snapshot_final_text(&snap);
        if words.trim().is_empty(){continue;}
        spoken.insert(id.clone(),(words,snapshot_check(&snap,&checks)));
    }
    Ok(spoken)
}
fn draft_answer(store:&crate::store::Store,engine:&dyn EngineApi,receipt:DraftReceipt)->Result<Value,String>{
    let DraftReceipt{mission_id,compare,mut operation}=receipt;
    if compare.is_none(){return Err(locust_core::compare::admitted_receipt_problem(&mission_id));}
    // The Electron IPC resolves with the points, not a started id. Its
    // bounded one-second wait (index.ts:8440–8449) belongs to this worker,
    // and the same comparison guard remains held until it is answered.
    for waited in 0..=240{
        let live=engine.running_missions_now().map_err(|_|locust_core::compare::UNKNOWN_COMPARISON)?;
        if !live.contains(&mission_id){
            // The owner is finished even if its record was removed.
            // Finish the durable draft marker, not another admission.
            operation.finish_send("draft")?;
            let snap=desk_compare::snapshot(store,&mission_id).map_err(|_|DRAFT_UNREADABLE)?;
            if snap.run_end.is_none(){return Err(DRAFT_UNREADABLE.into());}
            let points=drafted_points(&snapshot_final_text(&snap));
            if points.is_empty(){return Err("It wrote no points. Write them yourself, or pick another model.".into());}
            return Ok(json!({"ok":true,"points":points}));
        }
        if waited==240{
            let _=engine.stop_mission(&mission_id);
            return Err("It took too long to draft them. Write the points yourself, or pick another model.".into());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    unreachable!()
}
fn apply(store:&crate::store::Store,chosen:Option<&Path>,engine:&dyn EngineApi,channel:&str,args:&[DeskValue])->Result<Value,String>{
    match channel{
        "compare:start"=>start(store,chosen,engine,args),
        "compare:keep"=>{
            let (id,slot)=pair(args)?;
            let slot=CompareSlotId::parse(slot).ok_or("That comparison has no such column.")?;
            let receipt=keep_files_with_engine(store.clone(),chosen.map(Path::to_owned),id,slot,false,engine,true)?
                .ok_or("That column could not be kept. Nothing changed.")?;
            Ok(file_response(receipt))
        }
        "compare:ask"=>{
            let (id,words)=pair(args)?;
            if words.trim().is_empty(){return Err("There is nothing to ask.".into());}
            let (cmp,folder,operation)=guarded(store,chosen,id)?;kept(&cmp)?;
            let teammates=cmp.slots.iter().map(|col|Ok((col.slot,desk_compare::teammate(store,cmp.teammate_id.as_deref(),&col.route)?))).collect::<Result<Vec<_>,String>>()?;
            let receipt=admit_ask_guarded(store,id,words.trim(),Some(folder),teammates,
                |tm,route,prompt,conversation,origin|send_column_turn_to(engine,tm,route,prompt,conversation,origin),operation,true)?;
            Ok(file_response(receipt))
        }
        "compare:retry"=>{
            let (id,slot)=pair(args)?;
            let slot=CompareSlotId::parse(slot).ok_or("That comparison has no such column.")?;
            let (cmp,folder,operation)=guarded(store,chosen,id)?;kept(&cmp)?;
            let col=cmp.slots.iter().find(|col|col.slot==slot).ok_or("That comparison has no such column.")?;
            let tm=desk_compare::teammate(store,cmp.teammate_id.as_deref(),&col.route)?;
            let receipt=admit_retry_guarded(store,id,slot,Some(folder),tm,engine,operation)?;
            if let Some(why)=receipt.problem{return Err(why);}
            Ok(response(&receipt.compare.ok_or(NO_COMPARE)?,&[]))
        }
        "compare:add-model"=>{
            let input=object(args)?;let id=text(input,"compareId").ok_or(NO_COMPARE)?;
            let (cmp,folder,operation)=guarded(store,chosen,&id)?;
            let route=route(&input["route"],false,"Pick a model to ask.")?;
            // This channel names only a model, not instructions or a skill.
            if route.instructions.is_some()||route.skill.is_some(){return Err("Pick a model to ask.".into());}
            let tm=desk_compare::teammate(store,cmp.teammate_id.as_deref(),&route)?;
            let receipt=admit_model_guarded(store,&id,route,Some(folder),tm,engine,operation)?;
            if let Some(why)=receipt.problem{return Err(why);}
            let compare=receipt.compare.ok_or(NO_COMPARE)?;
            let refused=compare.slots.last().and_then(|col|Some((col.slot,col.refused.clone()?))).into_iter().collect::<Vec<_>>();
            Ok(response(&compare,&refused))
        }
        "compare:judge"=>{
            let input=object(args)?;let id=text(input,"compareId").ok_or(NO_COMPARE)?;
            let (cmp,folder,operation)=guarded(store,chosen,&id)?;
            let mut routes=vec![route(&input["route"],false,"Pick a model to judge.")?];
            if let Some(panel)=input["panel"].as_array(){
                if panel.len()>locust_core::compare::PANEL_JUDGES{return Err("Three judges at most.".into());}
                for member in panel{routes.push(route(member,false,"Pick a model for each judge.")?);}
            }
            if routes.iter().any(|r|r.instructions.is_some()||r.skill.is_some()){return Err("Pick a model to judge.".into());}
            let mut picked=std::collections::HashSet::new();
            if routes.iter().any(|r|!picked.insert((r.runtime.clone(),r.model.clone()))){return Err("Three judges are three different models: pick another for each.".into());}
            let criteria=locust_core::groups::utf16_prefix(input["criteria"].as_str().unwrap_or_default().trim(),locust_core::compare::MAX_JUDGE_CRITERIA);
            if routes.len()>1&&criteria_lines(Some(&criteria)).is_empty(){return Err("Three judges vote on the points you write: say what a good answer does, one point a line.".into());}
            let spoken=judge_spoken(store,&cmp,engine)?;
            let teammates=routes.iter().map(|r|desk_compare::teammate(store,None,r)).collect::<Result<Vec<_>,_>>()?;
            let result=admit_judge_guarded(store,&id,Some(folder),routes,teammates,&criteria,spoken,engine,operation)?;
            Ok(response(&result,&[]))
        }
        "compare:draft-points"=>{
            let input=object(args)?;let id=text(input,"compareId").ok_or(NO_COMPARE)?;
            let (_,folder,operation)=guarded(store,chosen,&id)?;
            let route=route(&input["route"],false,"Pick a model to draft them.")?;
            if route.instructions.is_some()||route.skill.is_some(){return Err("Pick a model to draft them.".into());}
            let tm=desk_compare::teammate(store,None,&route)?;
            let receipt=admit_draft_guarded(store,&id,tm,route,Some(folder),engine,operation)?;
            draft_answer(store,engine,receipt)
        }
        _=>Err("That comparison request was rejected.".into())
    }
}
pub(crate) fn write(store:&crate::store::Store,chosen:Option<&Path>,engine:&dyn EngineApi,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    let value=match apply(store,chosen,engine,channel,args){
        Ok(value)=>value,
        Err(message) if channel=="compare:draft-points"=>json!({"ok":false,"message":message}),
        Err(message)=>json!({"ok":false,"error":{"code":"COMPARE_REFUSED","message":message}}),
    };
    Ok(DeskValue::Json(value))
}

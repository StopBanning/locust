//! The browser's comparison reads (Electron main/index.ts:8451–8476).
//! The desk worker supplies its checked project, never a browser's path.
//! Reading a copy is not permission to start, keep or remove one.
use crate::{compare::{ChangesIn,CompareStore}, compare_copies, desk_host::DeskValue, ledger, store::Store};
use serde_json::{Value,json};
use std::path::{Path,PathBuf};

pub const READ_CHANNELS: &[&str]=&["compare:changes","compare:changes-refusal","compare:in-place"];

fn refused(message:&str)->DeskValue {
    DeskValue::Json(json!({"ok":false,"error":{"code":"COMPARE_REFUSED","message":message}}))
}
pub fn folder(chosen:Option<&Path>)->Result<PathBuf,String> {
    chosen.filter(|p|p.is_absolute()).and_then(|p|p.canonicalize().ok()).filter(|p|p.is_dir()&&!crate::desk_actions::installation(p))
        .ok_or_else(||"Choose the folder your teammates work in first.".into())
}
const WRONG_PROJECT:&str="That comparison's project could not be read. Open it in its own folder.";

fn recorded_workspace(store:&Store,m:&str)->Result<String,String> {
    use std::io::ErrorKind;
    if !ledger::safe_id(m){return Err(WRONG_PROJECT.into());}
    let native=store.check(&store.ledger_dir().map_err(|_|WRONG_PROJECT)?.join(format!("{m}.jsonl"))).map_err(|_|WRONG_PROJECT)?;
    let electron=store.electron().join("mission-ledger").join(format!("{m}.jsonl"));
    for path in [native,electron] {
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind()==ErrorKind::NotFound=>continue,
            Ok(meta) if meta.is_file()=>{},
            _=>return Err(WRONG_PROJECT.into()),
        }
        let read=ledger::read_ledger(&path).map_err(|_|WRONG_PROJECT)?;
        if read.unreadable || read.issues.iter().any(|issue|*issue!=ledger::Issue::TruncatedTail) {
            return Err(WRONG_PROJECT.into());
        }
        let metadata=read.records.first().and_then(|r|r.get("metadata")).filter(|r|r["missionId"]==m).ok_or(WRONG_PROJECT)?;
        return metadata["workspaceId"].as_str().filter(|id|!id.is_empty()&&*id!="native").map(str::to_owned).ok_or_else(||WRONG_PROJECT.into());
    }
    Err(WRONG_PROJECT.into())
}

/// Only the locally recorded roster can supply the owner's identity; model
/// route choices do not supply a teammate, path, or authority by themselves.
pub fn teammate(store:&Store,owner:Option<&str>,route:&crate::compare::CompareRoute)->Result<crate::engine::Teammate,String>{
    let mut tm=if let Some(id)=owner{
        let team=crate::people::team_read_only(store)?;
        crate::native::parse_roster(&team.to_string())?.into_iter().find(|tm|tm.id==id).ok_or("That teammate is no longer on the team.")?
    }else{crate::native::nobody(None,None)};
    tm.runtime=Some(route.runtime.clone());tm.model=Some(route.model.clone());tm.account=route.account.clone();
    Ok(tm)
}
pub fn public_compare(compare:&crate::compare::Compare)->Value{compare.public_json()}

/// Read one saved column at its exact address, not a guessed newer turn.
pub fn snapshot(store:&Store,id:&str)->Result<ledger::Snapshot,String>{
    crate::desk_actions::recorded(store,id)?;
    let mut session=ledger::Session::new(store.electron().join("mission-ledger"),id.to_owned()).also_read(store.ledger_dir().map_err(|_|WRONG_PROJECT)?);
    let snap=session.poll().map_err(|_|WRONG_PROJECT)?;
    if snap.tip!=id{return Err(WRONG_PROJECT.into());}
    Ok(snap)
}

/// A browser's mutation may not redirect a historical comparison to the
/// currently chosen project. All admitted column histories must agree.
pub fn checked_project(store:&Store,chosen:Option<&Path>,cmp:&crate::compare::Compare)->Result<PathBuf,String>{
    let folder=folder(chosen)?;
    let workspace=crate::people::workspace_id(&folder);
    let mut proved=false;
    for id in cmp.slots.iter().flat_map(|col|col.mission_ids.iter().chain(col.retried.iter())){
        if recorded_workspace(store,id)?!=workspace{return Err(WRONG_PROJECT.into());}
        proved=true;
    }
    if !proved{return Err(WRONG_PROJECT.into());}
    Ok(folder)
}
/// The window's own check before a Keep: refused when any column was asked in another folder. One whose record cannot be
/// read says nothing about where it was asked.
pub fn not_another_project(store:&Store,chosen:Option<&Path>,cmp:&crate::compare::Compare)->Result<(),String>{
    let here=chosen.and_then(|chosen|folder(Some(chosen)).ok()).map(|folder|crate::people::workspace_id(&folder));
    let elsewhere=cmp.slots.iter().flat_map(|col|col.mission_ids.iter().chain(col.retried.iter()))
        .any(|id|recorded_workspace(store,id).is_ok_and(|asked_in|Some(asked_in)!=here));
    if elsewhere{return Err("This comparison was asked in another folder. Open that folder, then keep it.".into());}
    Ok(())
}
/// A historical column's own copy must not be a redirected folder. Its
/// admitted working directory and the current computed copy must agree.
pub fn checked_copy(store:&Store,cmp:&crate::compare::Compare,col:&crate::compare::CompareSlot)->Result<(),String>{
    if !cmp.changes||cmp.changes_in==Some(ChangesIn::Folder)||col.mission_ids.is_empty(){return Ok(());}
    let root=compare_copies::compare_root(store);
    let path=root.join(crate::compare::compare_tree_id(&cmp.compare_id,col.slot));
    let meta=std::fs::symlink_metadata(&path).map_err(|_|"That column's copy could not be read.")?;
    if !meta.is_dir(){return Err("That column's copy could not be read.".into());}
    let physical=path.canonicalize().map_err(|_|"That column's copy could not be read.")?;
    if root.canonicalize().ok().as_ref()!=physical.parent().map(Path::to_path_buf).as_ref(){
        return Err("That column's copy could not be read.".into());
    }
    let mission=col.mission_ids.last().ok_or(WRONG_PROJECT)?;
    let record=crate::desk_actions::recorded(store,mission)?;
    let actual=record["command"]["cwd"].as_str().map(Path::new).filter(|p|p.is_absolute()).and_then(|p|p.canonicalize().ok());
    if actual.as_ref()!=Some(&physical){return Err("That column's copy could not be read.".into());}
    Ok(())
}

fn missing_copy_at(path:&Path)->Result<(),String>{
    match std::fs::symlink_metadata(path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
        _=>Err(crate::compare::UNKNOWN_COMPARISON.into()),
    }
}

fn absent_git_worktrees(prefix:&str,list:&str)->Result<bool,String>{
    let unknown=||crate::compare::UNKNOWN_COMPARISON.to_owned();
    if list.len()>=64*1024*1024||list.contains('\u{fffd}')||!list.ends_with("\0\0"){return Err(unknown());}
    let mut found=false;
    for block in list.split_terminator("\0\0"){
        let mut fields=block.split('\0');
        let path=fields.next().and_then(|f|f.strip_prefix("worktree ")).map(Path::new).filter(|p|p.is_absolute()).ok_or_else(unknown)?;
        if fields.any(|f|f.starts_with("worktree ")){return Err(unknown());}
        found=true;
        if path.file_name().is_some_and(|name|name.to_string_lossy().starts_with(prefix)){return Ok(false);}
    }
    if !found{return Err(unknown());}
    Ok(true)
}

fn absent_git_branches(prefix:&str,branches:&str)->Result<bool,String>{
    if branches.len()>=64*1024*1024||branches.contains('\u{fffd}')||(!branches.is_empty()&&!branches.ends_with('\n'))
        ||branches.lines().any(|b|!b.starts_with("refs/heads/locust/")){
        return Err(crate::compare::UNKNOWN_COMPARISON.into());
    }
    let branch_prefix=format!("refs/heads/locust/{prefix}");
    Ok(!branches.lines().any(|branch|branch.starts_with(&branch_prefix)))
}

/// Only for linked-rerun recovery after terminal receipts and a fresh
/// owner answer: the prior cleanup may have succeeded, but its settlement
/// receipt could have failed. An absent tree is not authority to remove a
/// different tree. This shortcut reads only; the caller must not tidy any
/// path when it succeeds.
pub fn checked_recovery_copies_absent(store:&Store,cmp:&crate::compare::Compare,project:Option<&Path>)->Result<bool,String>{
    use std::time::Duration;
    let unknown=||crate::compare::UNKNOWN_COMPARISON.to_owned();
    if !cmp.changes||cmp.changes_in==Some(ChangesIn::Folder)||cmp.slots.iter().all(|c|c.mission_ids.is_empty()){
        return Ok(false);
    }
    let root=compare_copies::compare_root(store);
    let physical_root=root.canonicalize().map_err(|_|unknown())?;
    let prefix=format!("{}-",cmp.compare_id);
    // Do not grant partial cleanup or a replaced path the all-absent
    // shortcut. In particular a dangling symlink or leftover manifest
    // is an entry, not a missing copy.
    for entry in std::fs::read_dir(&root).map_err(|_|unknown())?{
        if entry.map_err(|_|unknown())?.file_name().to_string_lossy().starts_with(&prefix){return Ok(false);}
    }
    for col in &cmp.slots{
        let path=root.join(crate::compare::compare_tree_id(&cmp.compare_id,col.slot));
        missing_copy_at(&path)?;
        let Some(mission)=col.mission_ids.last() else{continue};
        let record=crate::desk_actions::recorded(store,mission).map_err(|_|unknown())?;
        let actual=record["command"]["cwd"].as_str().map(Path::new).filter(|p|p.is_absolute()).ok_or_else(unknown)?;
        // The leaf cannot canonicalize after cleanup. Its recorded exact
        // name and the canonical parent must still match the copy root.
        if actual.file_name()!=path.file_name()||actual.parent().and_then(|p|p.canonicalize().ok()).as_ref()!=Some(&physical_root){
            return Err(unknown());
        }
    }
    if cmp.changes_in.is_none(){
        // A worktree can be missing from disk while git still has a record
        // of it. Only a deliberate press has the checked original project;
        // startup alone must leave that uncertain git receipt held.
        let Some(project)=project else{return Ok(false)};
        let project=checked_project(store,Some(project),cmp)?;
        let list=crate::worktrees::run_git(&["worktree","list","--porcelain","-z"],&project,Duration::from_secs(10)).map_err(|_|unknown())?;
        if !absent_git_worktrees(&prefix,&list)?{return Ok(false);}
        let branches=crate::worktrees::run_git(&["for-each-ref","--format=%(refname)","refs/heads/locust/"],&project,Duration::from_secs(10)).map_err(|_|unknown())?;
        if !absent_git_branches(&prefix,&branches)?{return Ok(false);}
    }
    Ok(true)
}

/// Check the project behind every nonempty column. Compare records predate
/// a stored workspace field; the admitted missions' workspaceId is the
/// existing authoritative receipt. Do not use the selected workspace as a
/// baseline for columns actually recorded in some other project.
fn changes(store:&Store,chosen:Option<&Path>,args:&[DeskValue])->Result<DeskValue,String>{
    let [DeskValue::Json(Value::String(id))]=args else{return Ok(refused("That comparison is no longer here."))};
    store.check(&store.root().join("compares.json")).map_err(|_|"The comparisons could not be read.")?;
    let Some(cmp)=CompareStore::from_store(store)?.get(id)? else{return Ok(refused("That comparison is no longer here."))};
    let mut columns=serde_json::Map::new();
    if cmp.changes&&cmp.kept.is_none()&&cmp.changes_in!=Some(ChangesIn::Folder) {
        let folder=folder(chosen)?;
        let workspace=crate::people::workspace_id(&folder);
        let root=compare_copies::compare_root(store);
        for col in &cmp.slots {
            let Some(m)=col.mission_ids.last() else{continue};
            // A slot with no admissible record of where it ran is not a
            // trustworthy number. A different project is a refusal, not
            // an empty successful comparison.
            if recorded_workspace(store,m)?!=workspace{return Err(WRONG_PROJECT.into());}
            let result=if cmp.changes_in==Some(ChangesIn::Copy){
                compare_copies::copy_line_changes(&folder,id,col.slot,&root)
            }else{
                compare_copies::compare_worktree_changes(id,col.slot,&root,cmp.base.as_deref()).map(|(f,a,r)|(f,Some(a),Some(r)))
            };
            // index.ts:8470–8472: an unreadable copy says no number.
            if let Ok((files,added,removed))=result {
                let mut counts=json!({"files":files});
                if let Some(a)=added{counts["added"]=json!(a);}
                if let Some(r)=removed{counts["removed"]=json!(r);}
                columns.insert(col.slot.as_str().into(),counts);
            }
        }
    }
    Ok(DeskValue::Json(json!({"ok":true,"data":{"columns":columns}})))
}

fn in_place(chosen:Option<&Path>,limits:Option<crate::routine_copy::Limits>)->Result<DeskValue,String>{
    let folder=folder(chosen)?;
    Ok(DeskValue::Json(json!(!compare_copies::is_git_repo(&folder)&&compare_copies::copy_refusal(&folder,limits).is_some())))
}
pub fn read(store:&Store,chosen:Option<&Path>,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    match channel {
        "compare:changes-refusal" if args.is_empty()=>Ok(DeskValue::Undefined),
        "compare:in-place" if args.is_empty()=>in_place(chosen,None),
        "compare:changes"=>Ok(changes(store,chosen,args).unwrap_or_else(|error|refused(&error))),
        _=>Err("That is not a comparison read.".into()),
    }
}

#[cfg(test)]
#[path="desk_compare_tests.rs"]
mod tests;

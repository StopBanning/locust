//! Durable Windows per-file Undo progress. An old claim with no matching
//! pending overwrite remains unknown. A journal authorizes only one exact
//! pending path in the exact recorded operation, not an automatic replay.
use super::{retention,hash,MAX_FILE};
use crate::{store::Store,store_windows_rules::{Identity,known_id}};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::{io::{self,Read},path::{Path,PathBuf}};

fn unreadable()->io::Error{io::Error::other("The interrupted Undo record could not be read.")}
fn is_hash(h:&str)->bool{h.len()==64&&h.bytes().all(|b|b.is_ascii_hexdigit())}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending{
    version:u32,
    operation:String,
    pub(super) path:String,
    pub(super) identity:Identity,
    pub(super) old:String,
    pub(super) wanted:String,
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome{
    version:u32,
    operation:String,
    path:String,
    why:Option<String>,
}

pub(super) struct Journal<'a>{
    store:&'a Store,
    dir:PathBuf,
    operation:String,
}

impl<'a> Journal<'a>{
    pub(super) fn single(store:&'a Store,dir:&Path,id:&str,record:&Value)->io::Result<Self>{
        Ok(Self{
            store,
            dir:dir.join("undo-progress").join(super::valid_id(id)?),
            operation:hash(&serde_json::to_vec(record)?),
        })
    }
    pub(super) fn batch(store:&'a Store,dir:&Path,turns:&[String],plan:&super::PutBackPlan)->io::Result<Self>{
        let files:Vec<_>=plan.steps.iter().map(|s|(&s.path,&s.expected,&s.target_hash)).collect();
        let operation=hash(&serde_json::to_vec(&(turns,files))?);
        Ok(Self{store,dir:dir.join("undo-progress").join(format!("batch-{operation}")),operation})
    }
    pub(super) fn clear_pending(&self,path:&str)->io::Result<()>{
        if let Some(p)=self.pending()?{
            if p.path!=path{return Err(unreadable());}
            self.write("pending.json",&Option::<Pending>::None)?;
        }
        Ok(())
    }
    fn write<T:Serialize>(&self,name:&str,value:&T)->io::Result<()>{
        retention::durable_save(self.store,&self.dir,name,&serde_json::to_vec(value)?)
    }
    pub(super) fn pending(&self)->io::Result<Option<Pending>>{
        let pending=retention::read_json::<Option<Pending>>(self.store,&self.dir.join("pending.json"))?.flatten();
        if pending.as_ref().is_some_and(|p|p.version!=1||p.operation!=self.operation
            ||!known_id(p.identity)||!is_hash(&p.old)||!is_hash(&p.wanted)||p.path.is_empty())
        {return Err(unreadable());}
        Ok(pending)
    }
    pub(super) fn checked_pending(&self,record:&Value)->io::Result<Option<Pending>>{
        let p=self.pending()?;
        if p.as_ref().is_some_and(|p|
            record["after"][&p.path].as_str()!=Some(p.old.as_str())
            ||record["before"][&p.path].as_str()!=Some(p.wanted.as_str())
            ||!super::changed(record).contains(&p.path))
        {return Err(unreadable());}
        Ok(p)
    }
    pub(super) fn begin(&self,path:&str,id:Identity,old:&str,wanted:&str)->io::Result<()>{
        let next=Pending{version:1,operation:self.operation.clone(),path:path.to_owned(),identity:id,old:old.to_owned(),wanted:wanted.to_owned()};
        if self.pending()?.as_ref().is_some_and(|p|*p!=next){return Err(unreadable());}
        self.write("pending.json",&Some(next))
    }
    fn outcome_name(path:&str)->String{format!("{}.json",hash(path.as_bytes()))}
    pub(super) fn outcome(&self,path:&str)->io::Result<Option<Option<String>>>{
        let row=retention::read_json::<Outcome>(self.store,&self.dir.join(Self::outcome_name(path)))?;
        row.map(|r|{
            if r.version!=1||r.operation!=self.operation||r.path!=path{return Err(unreadable());}
            Ok(r.why)
        }).transpose()
    }
    pub(super) fn finish(&self,path:&str,why:Option<String>)->io::Result<()>{
        let row=Outcome{version:1,operation:self.operation.clone(),path:path.to_owned(),why};
        if self.outcome(path)?.as_ref().is_some_and(|old|*old!=row.why){return Err(unreadable());}
        self.write(&Self::outcome_name(path),&row)?;
        #[cfg(test)]
        if self.pending()?.is_some(){super::pause_undo_write("job251-undo-done");}
        self.clear_pending(path)
    }

    // Only AFTER a complete final Undo receipt exists. No pending claim
    // ever loses its journal to this cleanup or to retention. Delete the
    // exact checked objects, never a path followed through a junction.
    pub(super) fn remove_completed(&self,paths:&[String]){
        for name in std::iter::once("pending.json".to_owned()).chain(paths.iter().map(|p|Self::outcome_name(p))){
            if let Ok(file)=crate::store_windows::open_import_source(self.store,&self.dir,&name,true){
                crate::store_windows::cleanup(&file);
            }
        }
    }
}

/// Read exact kept bytes through the existing held no-reparse profile
/// opener, never an unchecked workspace pathname.
pub(super) fn blob(store:&Store,dir:&Path,wanted:&str)->io::Result<Vec<u8>>{
    if !is_hash(wanted){return Err(unreadable());}
    let mut file=crate::store_windows::open_import_source(store,&dir.join("blobs"),wanted,false)?;
    let mut bytes=Vec::new();
    (&mut *file).take(MAX_FILE+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>MAX_FILE||hash(&bytes)!=wanted{return Err(io::Error::other("kept bytes are damaged"));}
    Ok(bytes)
}

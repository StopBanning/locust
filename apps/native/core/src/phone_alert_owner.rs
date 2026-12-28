//! One engine's alert inputs and one window's leased phone receipt. No
//! second PhoneAlerts, no phone transport in the turn-owning process.
//! A merged alert is consumed on a matching presentation receipt, even if
//! that reply is lost. A new link never receives the former link's queue.

use crate::phone_alerts::{AlertKind, PhoneAlert, NewScoutCard};
use crate::scout::{log::ScoutHeldAlert, types::{ScoutQuietHours, HeldWhy, in_quiet_hours}};
use chrono::{Local, TimeZone};
use serde::{Serialize, Deserialize};
use std::{collections::{VecDeque, HashSet}, path::{Path, PathBuf}, sync::Mutex, io::Write};

/// Process-local recipient proof, never part of a portable profile.
pub const PHONE_ALERT_RECIPIENT_FILE: &str = "phone-alert-recipient.lock";
const MAX_PHONE: usize = 32;
const SEEN: usize = 512;

/// The only window holding this data folder's lock can present this value.
/// No token, credential, device, or command from a phone is part of it.
pub struct Recipient {
    _lock: crate::shared_write::Locked,
    token: String,
    #[cfg(windows)]
    root: PathBuf,
}

// Windows locks are mandatory byte-range locks. A second file handle cannot
// read the token while the recipient keeps the lease. Unlike Unix, Windows
// has no separate engine: the owner and recipient are in this process.
// Keep the live proof with the OS-held lease, never use old file bytes.
#[cfg(windows)]
static LOCAL_RECIPIENTS: Mutex<Vec<(PathBuf,String,std::fs::File)>> = Mutex::new(Vec::new());

#[cfg(windows)]
impl Drop for Recipient {
    fn drop(&mut self) {
        // The proof goes away before dropping the actual OS lock.
        crate::invariants::lock(&LOCAL_RECIPIENTS).retain(|(root,token,_)|root!=&self.root || token!=&self.token);
    }
}

impl Recipient {
    pub fn acquire(root: &Path) -> Result<Self, String> {
        #[cfg(windows)]
        let canonical = crate::store_windows::preview_local_spelling(root).map_err(|_|"Could not open the phone alerts lease.")?;
        #[cfg(windows)]
        let held_root = crate::store_windows::open_preview_root(&canonical).map_err(|_|"Could not open the phone alerts lease.")?;
        let mut options=std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Keep the lock's exact file and profile directory from being
            // replaced while owned; never follow a reparse leaf.
            options.share_mode(1|2).custom_flags(0x0020_0000);
        }
        let file=options.open(root.join(PHONE_ALERT_RECIPIENT_FILE)).map_err(|_|"Could not open the phone alerts lease.")?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let actual=crate::store_windows::preview_final_path(&file).map_err(|_|"Could not check the phone alerts lease.")?;
            let meta=file.metadata().map_err(|_|"Could not check the phone alerts lease.")?;
            if !meta.is_file() || meta.file_attributes()&0x400!=0 ||
                !crate::store_windows::preview_path_matches(&canonical.join(PHONE_ALERT_RECIPIENT_FILE),&actual) ||
                !crate::store_windows::preview_root_matches(&canonical,&held_root) {
                return Err("Could not check the phone alerts lease.".into());
            }
        }
        file.try_lock().map_err(|_|"Another window owns this profile's phone alerts.")?;
        let mut file=crate::shared_write::Locked::new(file);
        let token=format!("{:032x}",crate::invariants::unique_nanos());
        file.set_len(0).and_then(|_|file.write_all(token.as_bytes())).map_err(|_|"Could not write the phone alerts receipt.")?;
        #[cfg(windows)]
        {
            crate::invariants::lock(&LOCAL_RECIPIENTS).push((canonical.clone(),token.clone(),held_root));
            return Ok(Self{_lock:file,token,root:canonical});
        }
        #[cfg(not(windows))]
        Ok(Self{_lock:file,token})
    }
    pub fn token(&self) -> &str { &self.token }
}

/// The phone sink never receives the linked chat's approval id or who field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub recipient: String,
    pub kind: AlertKind,
    pub title: String,
    pub body: String,
    pub tag: String,
}
impl Delivery {
    pub fn alert(self)->PhoneAlert {
        PhoneAlert {kind:self.kind,title:self.title,body:self.body,tag:self.tag,approval_id:None,who:None}
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag="kind", rename_all="camelCase")]
pub enum Event {
    RoutineOk { mission: String, step: u64, name: Option<String> },
    ScoutRaised { cards: Vec<NewScoutCard> },
    ScoutState { quiet: Option<[u32;2]>, cards: Vec<String> },
}

#[derive(Default)]
struct Inputs {
    quiet: Option<ScoutQuietHours>,
    cards: HashSet<String>,
    night: bool,
    recipient: Option<String>,
    waiting: VecDeque<Delivery>,
    seen: VecDeque<String>,
}

/// Owned by the same ChatHost as the one rules engine. The receipt file is
/// checked on the engine reader's worker, never in a window look.
pub(crate) struct AlertInputs {
    root: PathBuf,
    state: Mutex<Inputs>,
}
impl AlertInputs {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {root,state:Mutex::new(Inputs::default())}
    }
    /// On engine startup the last saved settings are already known, even
    /// if the window has not yet restored Scout or the phone. A later
    /// live settings receipt replaces this initial read.
    pub(crate) fn bootstrap(&self,electron:&Path){
        let filename=crate::scout::store::SCOUT_FILE;
        let read=std::fs::read_to_string(self.root.join(filename));
        let read=match read {Err(e) if e.kind()==std::io::ErrorKind::NotFound=>std::fs::read_to_string(electron.join(filename)),other=>other};
        if let Some(value)=read.ok().and_then(|s|serde_json::from_str::<serde_json::Value>(&s).ok()){
            let quiet=value["settings"]["quiet"].as_object().and_then(|q|{
                Some([u32::try_from(q.get("from")?.as_u64()?).ok()?,u32::try_from(q.get("to")?.as_u64()?).ok()?])
            });
            let cards=value["cards"].as_array().into_iter().flatten().filter_map(|c|c["cardId"].as_str().map(str::to_owned)).collect();
            self.state(quiet,cards);
        }
        if let Some(v)=std::fs::read_to_string(self.root.join(crate::phone_anywhere::PHONE_ANYWHERE_FILE)).ok()
            .and_then(|s|serde_json::from_str::<serde_json::Value>(&s).ok()){
            crate::invariants::lock(&self.state).night=v["nightApprovals"].as_bool()==Some(true);
        }
    }

    pub(crate) fn quiet(&self, at: i64)->bool {
        let quiet=crate::invariants::lock(&self.state).quiet;
        Local.timestamp_millis_opt(at).single().is_some_and(|at|in_quiet_hours(quiet,at.fixed_offset()))
    }
    pub(crate) fn night(&self)->bool { crate::invariants::lock(&self.state).night }
    pub(crate) fn card_open(&self,id:&str)->bool { crate::invariants::lock(&self.state).cards.contains(id) }
    pub(crate) fn queue(&self, alert:&PhoneAlert) -> bool {
        let mut state=crate::invariants::lock(&self.state);
        let Some(recipient)=state.recipient.clone() else {return false};
        if state.waiting.len()>=MAX_PHONE {state.waiting.pop_front();}
        state.waiting.push_back(Delivery {recipient,kind:alert.kind,title:alert.title.clone(),body:alert.body.clone(),tag:alert.tag.clone()});
        true
    }
    /// Only the currently leased recipient can claim a queue; the read
    /// consumes it once, not a retryable phone action. Stale profile receipts
    /// cannot re-register after the actual lease writes a replacement token.
    pub(crate) fn read_phone(&self,token:&str,night:bool)->Vec<Delivery> {
        if token.len()!=32 || !token.bytes().all(|b|b.is_ascii_hexdigit()) { return vec![]; }
        let mut state=crate::invariants::lock(&self.state);
        #[cfg(not(windows))]
        if std::fs::read_to_string(self.root.join(PHONE_ALERT_RECIPIENT_FILE)).ok().as_deref()!=Some(token) {return vec![];}
        #[cfg(windows)]
        let _live_proof = {
            let held=crate::invariants::lock(&LOCAL_RECIPIENTS);
            if !held.iter().any(|(owner,proof,dir)|proof==token
                && crate::store_windows::preview_path_matches(owner,&self.root)
                && crate::store_windows::preview_root_matches(&self.root,dir)) {
                return vec![];
            }
            // Keep the matching lease proof held until the receipt is consumed.
            held
        };
        if state.recipient.as_deref()!=Some(token) {
            state.recipient=Some(token.to_owned());
            state.waiting.clear();
        }
        state.night=night;
        state.waiting.drain(..).collect()
    }
    /// Link Off and replacement explicitly retire only this receipt. An
    /// earlier worker may finish late, but it cannot clear the new owner's
    /// quiet-hours override or discard its alerts.
    pub(crate) fn retire(&self,token:&str) {
        let mut state=crate::invariants::lock(&self.state);
        if state.recipient.as_deref()!=Some(token){return;}
        state.recipient=None;
        state.waiting.clear();
        state.night=false;
    }
    pub(crate) fn state(&self,quiet:Option<[u32;2]>,cards:Vec<String>) {
        let mut state=crate::invariants::lock(&self.state);
        state.quiet=quiet.filter(|[from,to]|*from<24 && *to<24).map(|[from,to]|ScoutQuietHours{from,to});
        state.cards=cards.into_iter().take(1024).collect();
    }
    pub(crate) fn first(&self,key:String)->bool {
        let mut state=crate::invariants::lock(&self.state);
        if state.seen.contains(&key) {return false;}
        state.seen.push_back(key);
        if state.seen.len()>SEEN {state.seen.pop_front();}
        true
    }
}

pub(crate) fn held_from(values:&serde_json::Value)->Vec<ScoutHeldAlert> {
    values.as_array().into_iter().flatten().filter_map(|v|Some(ScoutHeldAlert {
        at:v["at"].as_i64()?,title:v["title"].as_str()?.to_owned(),
        why:HeldWhy::from_str(v["why"].as_str()?)?,about:v["about"].as_str().map(str::to_owned),
    })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_alerts::{approval_alert, AskKind};
    #[test]
    fn job218_phone_delivery_is_once_and_addressed_to_the_current_lease() {
        let root=std::env::temp_dir().join(format!("locust-alert-{}",crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let io=AlertInputs::new(root.clone());
        let first=Recipient::acquire(&root).unwrap();
        assert!(Recipient::acquire(&root).is_err(),"another recipient cannot acquire the live lease");
        assert!(io.read_phone(first.token(),true).is_empty());
        io.queue(&approval_alert(Some("Fixture"),AskKind::Approval,Some("approval-fixture")));
        let mut answer=io.read_phone(first.token(),true);
        assert_eq!(answer.len(),1);
        assert!(answer.pop().unwrap().alert().approval_id.is_none(),"phone never sees the card's private id");
        assert!(io.read_phone(first.token(),true).is_empty(),"lost read answer is not resent");
        io.queue(&approval_alert(None,AskKind::Question,None));
        let old=first.token().to_owned();
        drop(first);
        let second=Recipient::acquire(&root).unwrap();
        assert!(io.read_phone(&old,true).is_empty(),"stale recipient cannot claim the old queue after replacement");
        assert!(io.read_phone(second.token(),true).is_empty(),"old queue cannot be delivered to replacement");
        io.retire(&old);
        assert!(io.night(),"late old retire cannot clear the new recipient's night setting");
        io.queue(&approval_alert(None,AskKind::Question,None));
        assert_eq!(io.read_phone(second.token(),true).len(),1);
        io.queue(&approval_alert(None,AskKind::Question,None));
        io.retire(second.token());
        assert!(!io.night());
        assert!(io.read_phone(second.token(),false).is_empty(),"retirement consumed no later phone alerts");
        drop(second);
        let _=std::fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn job251_windows_phone_receipts_use_the_live_owner_not_locked_or_stale_file_bytes() {
        static NEXT: std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-phone-proof-{}-{}",std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        let other=root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let io=AlertInputs::new(root.clone());
        let first=Recipient::acquire(&root).unwrap();
        let other_owner=Recipient::acquire(&other).unwrap();
        // A second handle cannot read the mandatory locked bytes. This is
        // the fault that used to discard every Windows phone receipt.
        assert!(std::fs::read_to_string(root.join(PHONE_ALERT_RECIPIENT_FILE)).is_err());
        assert!(std::fs::rename(root.join(PHONE_ALERT_RECIPIENT_FILE),root.join("moved-receipt")).is_err());
        assert!(std::fs::rename(&root,root.with_extension("replaced")).is_err(),
            "the actual held profile root cannot be renamed over this live proof");
        assert!(io.read_phone(other_owner.token(),false).is_empty());
        assert!(io.read_phone(first.token(),true).is_empty());
        assert!(io.queue(&approval_alert(None,AskKind::Approval,None)));
        assert!(io.read_phone(other_owner.token(),true).is_empty());
        assert_eq!(io.read_phone(first.token(),true).len(),1);
        assert!(io.read_phone(first.token(),true).is_empty());
        let old=first.token().to_owned();
        assert!(io.queue(&approval_alert(None,AskKind::Question,None)));
        drop(first);
        // The old token remains on disk but is not an owner.
        assert_eq!(std::fs::read_to_string(root.join(PHONE_ALERT_RECIPIENT_FILE)).unwrap(),old);
        assert!(io.read_phone(&old,true).is_empty());
        let new=Recipient::acquire(&root).unwrap();
        assert!(io.read_phone(new.token(),false).is_empty(), "a new lease must not receive the old buzz");
        assert!(io.queue(&approval_alert(None,AskKind::Question,None)));
        assert_eq!(io.read_phone(new.token(),false).len(),1);
        drop((new,other_owner));
        let _=std::fs::remove_dir_all(root);
    }

    // The engine starts before the window has restored Scout or the phone: what was saved last already counts, from
    // this app's file, or from Electron's while this app has none.
    #[test]
    fn the_engine_knows_the_saved_quiet_hours_cards_and_night_switch_before_any_window_speaks() {
        let root=std::env::temp_dir().join(format!("locust-alert-{}",crate::invariants::unique_nanos()));
        let (own,electron)=(root.join("native"),root.join("electron"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&electron).unwrap();
        let hour=|h|Local.with_ymd_and_hms(2026,1,5,h,30,0).single().unwrap().timestamp_millis();
        let saved=|from:u32,to:u32,card:&str|serde_json::json!({"settings":{"quiet":{"from":from,"to":to}},"cards":[{"cardId":card}]}).to_string();
        let file=crate::scout::store::SCOUT_FILE;
        std::fs::write(electron.join(file),saved(13,15,"card_electron")).unwrap();

        let first=AlertInputs::new(own.clone());
        first.bootstrap(&electron);
        assert!(first.quiet(hour(14)) && !first.quiet(hour(16)),"Electron's saved hours, while this app has no file");
        assert!(first.card_open("card_electron") && !first.card_open("card_own"));
        assert!(!first.night());

        std::fs::write(own.join(file),saved(16,18,"card_own")).unwrap();
        std::fs::write(own.join(crate::phone_anywhere::PHONE_ANYWHERE_FILE),r#"{"nightApprovals":true}"#).unwrap();
        let later=AlertInputs::new(own.clone());
        later.bootstrap(&electron);
        assert!(later.quiet(hour(17)) && !later.quiet(hour(14)),"this app's own hours win");
        assert!(later.card_open("card_own") && !later.card_open("card_electron"));
        assert!(later.night());
        let _=std::fs::remove_dir_all(root);
    }
}

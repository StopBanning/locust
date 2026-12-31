use super::*;
use crate::checkpoints::{self,Turn,UndoState,valid_id};
use serde_json::json;
use std::{io::{BufRead,BufReader},process::{Child,Command,Stdio},sync::mpsc};

struct Fixture{root:PathBuf,store:Store,work:PathBuf,dir:PathBuf,now:SystemTime}
impl Fixture{
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("checkpoint-retention-{}-{}",std::process::id(),crate::invariants::unique_nanos()));
        let work=root.join("work");fs::create_dir_all(&work).unwrap();
        let work=work.canonicalize().unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let dir=base(&store,&work).unwrap();
        Self{root,store,work,dir,now:SystemTime::now()}
    }
    fn age(&self,path:&Path,at:SystemTime){
        File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(at)).unwrap();
    }
    fn old(&self,n:u64)->SystemTime{self.now-YOUNG-Duration::from_secs(600-n)}
    fn born(&self,text:&str)->String{
        let h=super::super::hash(text.as_bytes());
        save_blob(&self.store,&self.dir,&h,text.as_bytes()).unwrap();
        self.age(&self.dir.join("blobs").join(&h),self.old(0));
        self.age(&self.dir.join("managed-blobs").join(&h),self.old(0));
        h
    }
    fn row(&self,id:&str,before:&str,after:&str,at:SystemTime){
        valid_id(id).unwrap();
        durable_save(&self.store,&self.dir.join("turns"),&format!("{id}.json"),
            json!({"workspace":self.work,"before":{"note.txt":before},"after":{"note.txt":after},"notKept":[],"shared":false}).to_string().as_bytes()).unwrap();
        self.age(&self.dir.join("turns").join(format!("{id}.json")),at);
    }
    fn row_path(&self,id:&str)->PathBuf{self.dir.join("turns").join(format!("{id}.json"))}
    fn blob(&self,h:&str)->PathBuf{self.dir.join("blobs").join(h)}
    fn collect(&self)->io::Result<Collected>{collect_at(&self.store,&self.work,self.now)}
    fn seed(&self)->(String,String,String){
        let before=self.born("held before");
        let after=self.born("held after");
        let obsolete=self.born("obsolete");
        let common=self.born("common");
        self.row("old_before",&before,&obsolete,self.old(1));
        self.row("old_after",&after,&obsolete,self.old(2));
        for i in 0..KEPT_TURNS{self.row(&format!("keep_{i:02}"),&common,&common,self.old(3+i as u64));}
        fs::write(self.work.join("note.txt"),"held before").unwrap();
        (before,after,obsolete)
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}}

#[test]
fn job226_retires_only_old_copies_beyond_sixty_and_keeps_every_undo_receipt(){
    let f=Fixture::new();
    let (before,after,obsolete)=f.seed();
    let legacy=super::super::hash(b"legacy orphan");
    save(&f.store,&f.dir.join("blobs"),&legacy,b"legacy orphan").unwrap();
    f.age(&f.blob(&legacy),f.old(0));
    // A newer turn reading an existing legacy blob must not silently
    // adopt its bytes as eligible for collection.
    save_blob(&f.store,&f.dir,&legacy,b"legacy orphan").unwrap();
    assert!(!f.dir.join("managed-blobs").join(&legacy).exists());
    let claimed=f.born("unknown claim before");
    let done=f.born("resolved receipt before");
    f.row("unknown",&claimed,&claimed,f.old(0));
    f.row("done",&done,&done,f.old(0));
    claim(&f.store,&f.dir,"unknown").unwrap();
    claim(&f.store,&f.dir,"done").unwrap();
    let receipt=json!({"at":crate::ledger_write::now(),"restored":["note.txt"],"leftAlone":[]});
    durable_save(&f.store,&f.dir.join("receipts"),"done.json",receipt.to_string().as_bytes()).unwrap();
    // Old receipt from the existing app: the record has no hold and the
    // blob has no birth mark. Its metadata can retire, unknown unowned
    // bytes cannot be collected.
    f.row("legacy",&legacy,&legacy,f.old(0));
    f.age(&f.blob(&after),f.now-Duration::from_secs(60));
    let result=f.collect().unwrap();
    assert_eq!(result.turns,4,"exactly the old unclaimed/answered records retire");
    assert!(f.row_path("unknown").is_file()&&f.blob(&claimed).is_file());
    assert!(!f.row_path("old_before").exists()&&!f.blob(&before).exists()&&!f.blob(&obsolete).exists());
    assert!(f.blob(&after).is_file(),"an unreferenced young blob stays");
    assert!(!f.row_path("legacy").exists()&&f.blob(&legacy).is_file(),"legacy unowned bytes remain");
    assert!(!f.row_path("done").exists()&&!f.blob(&done).exists());
    for id in ["old_before","old_after","legacy","done"]{
        assert!(checkpoints::turn_recorded(&f.store,&f.work,id),"retired still means recorded: {id}");
        assert!(checkpoints::turn_diffs(&f.store,&f.work,id).unwrap().is_empty());
    }
    assert_eq!(checkpoints::undo_state(&f.store,&f.work,"old_before"),UndoState::None);
    assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"unknown"),UndoState::Unknown(why) if why==CLAIMED));
    assert!(checkpoints::undo_state_checked(&f.store,&f.work,"unknown").is_err());
    assert_eq!(checkpoints::undo_state_checked(&f.store,&f.work,"done").unwrap()["kind"],"undone");
    assert_eq!(checkpoints::undo_state(&f.store,&f.work,"done"),UndoState::Undone{restored:vec!["note.txt".into()],left_alone:vec![]});
    assert_eq!(checkpoints::undo_here(&f.store,&f.work,"done").unwrap(),json!({"restored":["note.txt"],"leftAlone":[]}));
    assert_eq!(fs::read_to_string(f.work.join("note.txt")).unwrap(),"held before");
    assert!(checkpoints::plan_put_back(&f.store,&f.work,&["old_before".into()]).unwrap().cannot.len()==1);
    let rows=checkpoints::records(&f.store,&f.work).unwrap();
    assert_eq!(rows.len(),KEPT_TURNS+1);
    assert_eq!(rows.iter().filter(|(id, _)| id.starts_with("keep_")).count(), 60);
    assert_eq!(rows.iter().find(|(id,_)|id=="unknown").unwrap().1["undoUnknown"],true);
    let marked_young=f.born("new birth, old byte timestamp");
    f.row("young_mark",&marked_young,&marked_young,f.old(0));
    f.age(&f.dir.join("managed-blobs").join(&marked_young),f.now-Duration::from_secs(10));
    assert_eq!(f.collect().unwrap().turns,1);
    assert!(f.blob(&marked_young).is_file(),"a young birth mark protects its bytes too");
    // A damaged retirement receipt never masquerades as a known absent undo.
    fs::write(f.dir.join("retired/done.json"),b"broken").unwrap();
    assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"done"),UndoState::Unknown(_)));
    assert!(checkpoints::undo_state_checked(&f.store,&f.work,"done").is_err());
}

#[test]
fn job226_young_rows_and_unreadable_holds_never_authorize_deletion(){
    let f=Fixture::new();
    let (before,_,obsolete)=f.seed();
    for entry in fs::read_dir(f.dir.join("turns")).unwrap(){f.age(&entry.unwrap().path(),f.now-Duration::from_secs(10));}
    assert_eq!(f.collect().unwrap(),Collected::default(),"young turns can exceed sixty");
    assert!(f.row_path("old_before").exists()&&f.blob(&before).exists());
    f.age(&f.row_path("old_before"),f.old(1));
    f.age(&f.row_path("old_after"),f.old(2));
    fs::create_dir_all(f.dir.join("holds")).unwrap();
    fs::write(f.dir.join("holds/unknown.json"),b"not a complete hold").unwrap();
    assert!(f.collect().is_err());
    assert!(f.row_path("old_before").exists()&&f.blob(&obsolete).exists());
    assert!(!f.dir.join("retired").exists(),"no record deletion before every hold was read");
    fs::remove_file(f.dir.join("holds/unknown.json")).unwrap();
    let snapshot=checkpoints::take(&f.store,&f.work).unwrap();
    assert_eq!(snapshot.files["note.txt"],before);
    assert_eq!(f.collect().unwrap(),Collected::default(),"a direct snapshot owns a shared lease through use");
    drop(snapshot);
    fs::write(f.work.join("direct.txt"),"standalone capture").unwrap();
    let snap=checkpoints::take(&f.store,&f.work).unwrap();
    let direct=snap.files["direct.txt"].clone();
    assert!(!f.dir.join("managed-blobs").join(&direct).exists(),"a direct capture has no durable Turn to retire it");
    drop(snap);
    assert_eq!(f.collect().unwrap().turns,2);
    assert!(f.blob(&direct).is_file());
}

#[test]
fn job226_finish_is_the_collection_call_site_and_respects_an_active_before_copy(){
    let f=Fixture::new();
    let (before,_,_)=f.seed();
    let active=Turn::begin(&f.store,&f.work);
    fs::write(f.work.join("note.txt"),"another turn").unwrap();
    let next=Turn::begin(&f.store,&f.work);
    next.finish(&f.store,"newest").unwrap();
    assert!(f.row_path("old_before").exists()&&f.blob(&before).exists(),"a second live capture blocks collection");
    fs::write(f.work.join("note.txt"),"held after").unwrap();
    active.finish(&f.store,"last").unwrap();
    assert!(!f.row_path("old_before").exists(),"ordinary finish collects on its own worker");
    assert!(f.blob(&before).exists(),"the finished record still holds the earlier before bytes");
    assert!(checkpoints::turn_recorded(&f.store,&f.work,"old_before"));
}

struct HeldChild(Child);
impl Drop for HeldChild{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
impl HeldChild{
    fn spawn(f:&Fixture,point:&str)->Self{
        let child=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","checkpoints::retention::tests::job226_checkpoint_child","--nocapture","--test-threads=1"])
            .env("LOCUST_JOB226_CHECKPOINT_ROOT",&f.root)
            .env("LOCUST_JOB226_CHECKPOINT_PAUSE",point)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut child=Self(child);
        let stdout=child.0.stdout.take().unwrap();
        let (tx,rx)=mpsc::channel();
        std::thread::spawn(move||{
            let mut r=BufReader::new(stdout);
            loop{
                let mut line=String::new();
                if r.read_line(&mut line).unwrap_or(0)==0{let _=tx.send(false);break;}
                if line.trim_end().ends_with("checkpoint-held"){let _=tx.send(true);break;}
            }
        });
        assert!(rx.recv_timeout(Duration::from_secs(30)).expect("checkpoint child ready"),"child exited before {point}");
        child
    }
    /// `wait` closes the child's stdin first, and that is what a paused child reads: under load it woke and finished
    /// its write before the kill landed, so nothing had been interrupted. The pipe stays open until the child is gone.
    fn kill(mut self){
        let pipe=self.0.stdin.take();
        self.0.kill().unwrap();let _=self.0.wait().unwrap();
        drop(pipe);
    }
}

#[test]
fn job226_checkpoint_child(){
    let Some(root)=std::env::var_os("LOCUST_JOB226_CHECKPOINT_ROOT").map(PathBuf::from) else{return};
    let point=std::env::var("LOCUST_JOB226_CHECKPOINT_PAUSE").unwrap();
    let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let work=root.join("work").canonicalize().unwrap();
    match point.as_str(){
        p if p.starts_with("collect-")=>{let _=collect(&store,&work).unwrap();}
        p if p.starts_with("job227-")=>{
            fs::write(work.join("note.txt"),"interrupted before only").unwrap();
            let turn=Turn::begin(&store,&work);
            fs::write(work.join("note.txt"),"interrupted after only").unwrap();
            turn.finish(&store,"interrupted_child").unwrap();
        }
        "reader-held"=>{let _=checkpoints::turn_diffs(&store,&work,"old_before").unwrap();}
        "undo-claimed"|"undo-written"=>{let _=checkpoints::undo_here(&store,&work,"old_before").unwrap();}
        #[cfg(windows)]
        "job250-undo-file-written"=>{let _=checkpoints::undo_here(&store,&work,"partial_undo").unwrap();}
        #[cfg(windows)]
        "job251-undo-journal"|"job251-undo-mid-write"|"job251-undo-done"=>{
            let _=checkpoints::undo_here(&store,&work,"resume_undo").unwrap();
        }
        #[cfg(windows)]
        "job250-undo-file-held"|"job251-resume-file-held"=>{
            use std::os::windows::fs::OpenOptionsExt;
            let file=if point=="job251-resume-file-held"{"note"}else{"busy"};
            let locked=OpenOptions::new().read(true).share_mode(0).open(work.join(file)).unwrap();
            pause_at(&point);
            drop(locked);
        }
        "put-back-written"=>{let _=checkpoints::put_back_here(&store,&work,&["old_before".into()]).unwrap();}
        _=>{
            let turn=Turn::begin(&store,&work);
            fs::write(work.join("note.txt"),"held after").unwrap();
            turn.finish(&store,"completed_child").unwrap();
        }
    }
}

#[test]
fn job226_second_process_and_death_respect_each_capture_boundary(){
    for point in ["before-pending","before-held","after-pending","after-held","before-record","record-written"]{
        let f=Fixture::new();let (before,after,obsolete)=f.seed();
        let child=HeldChild::spawn(&f,point);
        assert_eq!(f.collect().unwrap(),Collected::default(),"a live second process owns the checkpoint lease at {point}");
        assert!(f.row_path("old_before").is_file()&&f.blob(&before).is_file());
        child.kill();
        if point.ends_with("pending"){
            // Job227: a dead capture is not an unknown Undo. The exclusive
            // lease proves no capture can publish a missing final record.
            // Age the abandoned receipt, keeping the original in-flight
            // check above unchanged.
            for entry in fs::read_dir(f.dir.join("holds")).unwrap(){f.age(&entry.unwrap().path(),f.old(0));}
            assert!(f.collect().unwrap().turns>=2,"a dead {point} no longer stops unrelated collection");
            assert!(!f.row_path("old_before").exists()&&!f.blob(&obsolete).exists());
            if point=="before-pending"{
                assert!(!f.blob(&before).exists(),"no runtime ever received a pending before");
                assert_eq!(fs::read_dir(f.dir.join("holds")).unwrap().count(),0);
            }else{
                assert!(f.blob(&before).exists(),"the named before of a pending after is retained");
                assert!(!f.blob(&after).exists(),"unpublished after bytes are not an Undo");
                let path=fs::read_dir(f.dir.join("holds")).unwrap().next().unwrap().unwrap().path();
                let hold=read_json::<Held>(&f.store,&path).unwrap().unwrap();
                assert!(hold.phase==Phase::InterruptedAfter);
                assert_eq!(hold.mission.as_deref(),Some("completed_child"));
                assert_eq!(checkpoints::undo_state(&f.store,&f.work,"completed_child"),UndoState::None,"there is no complete Undo row");
            }
        }else{
            assert!(f.collect().unwrap().turns>=2,"a definite hold {point} permits collecting unrelated copies");
            assert!(f.blob(&before).is_file(),"before survived {point}");
            if point!="before-held"{assert!(f.blob(&after).is_file(),"after survived {point}");}
            assert!(!f.blob(&obsolete).exists(),"unrelated old bytes may go");
            if point=="record-written"{
                assert!(f.row_path("completed_child").is_file());
                assert_eq!(fs::read_dir(f.dir.join("holds")).unwrap().count(),0,"matching durable record releases a stale completed hold");
            }else{
                assert_eq!(fs::read_dir(f.dir.join("holds")).unwrap().count(),1);
            }
        }
    }
}

#[test]
fn job226_undo_and_put_back_death_leave_a_durable_unknown_claim(){
    for point in ["undo-claimed","undo-written","put-back-written"]{
        let f=Fixture::new();let (before,_,obsolete)=f.seed();
        fs::write(f.work.join("note.txt"),"obsolete").unwrap();
        let child=HeldChild::spawn(&f,point);
        assert_eq!(f.collect().unwrap(),Collected::default(),"Undo owns the lease");
        assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"old_before"),UndoState::Unknown(_)));
        child.kill();
        assert!(f.collect().unwrap().turns>=1);
        assert!(f.row_path("old_before").is_file()&&f.blob(&before).is_file()&&f.blob(&obsolete).is_file(),"unknown claim pins its original record and bytes");
        assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"old_before"),UndoState::Unknown(why) if why==CLAIMED));
        assert!(checkpoints::undo_state_checked(&f.store,&f.work,"old_before").unwrap_err().to_string().contains("not confirmed"));
        let exact=fs::read_to_string(f.work.join("note.txt")).unwrap();
        assert_eq!(exact,if point=="undo-claimed"{"obsolete"}else{"held before"});
        assert!(checkpoints::undo_here(&f.store,&f.work,"old_before").is_err());
        assert!(!checkpoints::plan_put_back(&f.store,&f.work,&["old_before".into()]).unwrap().cannot.is_empty());
        assert_eq!(fs::read_to_string(f.work.join("note.txt")).unwrap(),exact,"an explicit repeat cannot apply an uncertain undo again");
    }
}

#[test]
fn job226_actual_diff_reader_leases_bytes_until_its_process_dies(){
    let f=Fixture::new();let (before,_,_)=f.seed();
    let reader=HeldChild::spawn(&f,"reader-held");
    assert_eq!(f.collect().unwrap(),Collected::default());
    assert!(f.blob(&before).exists());
    reader.kill();
    assert_eq!(f.collect().unwrap().turns,2);
    assert!(!f.blob(&before).exists());
    assert!(checkpoints::turn_recorded(&f.store,&f.work,"old_before"));
}


#[test]
fn job226_a_lost_checkpoint_read_is_not_cached_as_a_completed_empty_diff(){
    let f=Fixture::new();
    let (before,_,_)=f.seed();
    let mut writer=crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"old_before","Question","model","fixture","codex",&[],None,&json!({})).unwrap();
    writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
    drop(writer);
    let mut session=crate::ledger::Session::new(f.store.ledger_dir().unwrap(),"old_before".into())
        .with_folder(f.work.to_str()).with_checkpoints(f.store.clone(),f.work.clone());
    let copy=f.blob(&before);
    let content=fs::read(&copy).unwrap();
    fs::remove_file(&copy).unwrap();
    assert!(checkpoints::turn_recorded(&f.store,&f.work,"old_before"));
    assert_eq!(session.poll().unwrap().turn_edits.get("old_before"),Some(&None),"an unreadable completed checkpoint is still unknown");
    fs::write(&copy,content).unwrap();
    let snapshot = session.poll().unwrap();
    assert!(snapshot.turn_edits.get("old_before").and_then(Option::as_ref).is_some(),"no new ledger event was needed to recover the real edits");
    let files = snapshot.turn_edits["old_before"].as_ref().unwrap();
    assert_eq!(files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["note.txt"]);
    let rows = &files[0].hunks[0].rows;
    assert!(rows.iter().any(|row| row.kind == '-' && row.text == "held before"));
    assert!(rows.iter().any(|row| row.kind == '+' && row.text == "obsolete"));
}


#[test]
fn job226_collection_budget_refuses_incomplete_authority_before_unlinking(){
    let f=Fixture::new();let (before,_,_)=f.seed();
    let mut exhausted=Budget::new();exhausted.entries=MAX_SCAN_ENTRIES;
    assert!(entries(&f.dir.join("turns"),".json",&mut exhausted).is_err());
    let mut deadline=Budget::new();deadline.deadline=Instant::now();
    assert!(entries(&f.dir.join("turns"),".json",&mut deadline).is_err());
    let mut bytes=Budget::new();
    assert!(bytes.metadata(MAX_SCAN_BYTES+1).is_err());
    assert!(f.row_path("old_before").is_file()&&f.blob(&before).is_file());
}


#[test]
fn job226_completed_holds_wait_for_the_durable_birth_directory(){
    for after in [false,true]{
        let f=Fixture::new();
        fs::write(f.work.join("note.txt"),"new before bytes").unwrap();
        let managed=f.dir.join("managed-blobs");
        if !after{FAIL_DIR_SYNC.with(|slot|*slot.borrow_mut()=Some(managed.clone()));}
        let turn=Turn::begin(&f.store,&f.work);
        if after{
            fs::write(f.work.join("note.txt"),"new after bytes").unwrap();
            FAIL_DIR_SYNC.with(|slot|*slot.borrow_mut()=Some(managed.clone()));
            assert!(turn.finish(&f.store,"failed_sync").is_err());
            assert!(!f.row_path("failed_sync").exists());
        }else{
            assert!(turn.before_text(&f.store,"note.txt").is_none(),"no before copy may be exposed after a failed birth-directory sync");
            drop(turn);
        }
        assert!(FAIL_DIR_SYNC.with(|slot|slot.borrow().is_none()),"the real capture attempted that directory sync");
        let path=fs::read_dir(f.dir.join("holds")).unwrap().next().unwrap().unwrap().path();
        let held=read_json::<Held>(&f.store,&path).unwrap().unwrap();
        assert!(matches!(held.phase,Phase::CapturingBefore|Phase::CapturingAfter),"failed sync is pending/unknown, not a completed durable state");
    }
}

#[test]
fn job226_collection_recovers_after_a_second_process_dies_at_each_unlink_boundary(){
    for point in ["collect-pending","collect-retired","collect-turn-unlinked","collect-turns-synced","collect-blob-unlinked","collect-birth-unlinked","collect-births-synced"]{
        let f=Fixture::new();let (before,after,obsolete)=f.seed();
        let kept=super::super::hash(b"common");
        let claimed=f.born("uncertain Undo bytes");
        let done=f.born("confirmed Undo bytes");
        f.row("unknown",&claimed,&claimed,f.old(0));
        f.row("done",&done,&done,f.old(0));
        claim(&f.store,&f.dir,"unknown").unwrap();
        claim(&f.store,&f.dir,"done").unwrap();
        durable_save(&f.store,&f.dir.join("receipts"),"done.json",
            json!({"at":crate::ledger_write::now(),"restored":["note.txt"],"leftAlone":[]}).to_string().as_bytes()).unwrap();
        let child=HeldChild::spawn(&f,point);
        let pending=f.dir.join("collection-pending");
        let retiring=f.dir.join("retired/old_after.json");
        let discarded=[&before,&after,&obsolete,&done];
        let copies=discarded.iter().filter(|h|f.blob(h).is_file()).count();
        let births=discarded.iter().filter(|h|f.dir.join("managed-blobs").join(*h).is_file()).count();
        assert!(pending.is_file(),"the durable transaction is pending at {point}");
        assert_eq!(f.collect().unwrap(),Collected::default(),"the other process holds the exclusive lease at {point}");
        match point{
            "collect-pending"=>{assert!(!retiring.exists()&&f.row_path("old_after").is_file());assert_eq!((copies,births),(4,4));}
            "collect-retired"=>{assert!(retiring.is_file()&&f.row_path("old_after").is_file());assert_eq!((copies,births),(4,4));}
            "collect-turn-unlinked"=>{assert!(retiring.is_file()&&!f.row_path("old_after").exists()&&f.row_path("old_before").is_file());assert_eq!((copies,births),(4,4));}
            "collect-turns-synced"=>{assert!(!f.row_path("old_after").exists()&&!f.row_path("old_before").exists()&&!f.row_path("done").exists());assert_eq!((copies,births),(4,4));}
            "collect-blob-unlinked"=>assert_eq!((copies,births),(3,4),"birth receipt outlives its bytes"),
            "collect-birth-unlinked"=>assert_eq!((copies,births),(0,3),"all bytes gone before any birth receipt"),
            "collect-births-synced"=>assert_eq!((copies,births),(0,0)),
            _=>unreachable!(),
        }
        child.kill();
        assert!(f.blob(&kept).is_file()&&f.blob(&claimed).is_file(),"kept and unknown copies survived at {point}");
        assert!(checkpoints::undo_state_checked(&f.store,&f.work,"unknown").is_err());
        f.collect().unwrap();
        assert!(!pending.exists(),"a fresh collector finishes the interrupted transaction at {point}");
        for h in discarded{
            assert!(!f.blob(h).exists(),"discardable bytes eventually go at {point}");
            assert!(!f.dir.join("managed-blobs").join(h).exists(),"their birth receipts eventually go too");
        }
        for id in ["old_before","old_after","done"]{
            assert!(!f.row_path(id).exists());
            assert!(checkpoints::turn_recorded(&f.store,&f.work,id),"retired truth survives {point}");
        }
        for i in 0..KEPT_TURNS{assert!(f.row_path(&format!("keep_{i:02}")).is_file());}
        assert!(f.blob(&kept).is_file()&&f.blob(&claimed).is_file()&&f.row_path("unknown").is_file(),"no kept or unknown copy was lost on recovery");
        assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"unknown"),UndoState::Unknown(why) if why==CLAIMED));
        assert_eq!(checkpoints::undo_state_checked(&f.store,&f.work,"done").unwrap()["kind"],"undone","confirmed receipt survives every recovery");
        assert_eq!(fs::read_to_string(f.work.join("note.txt")).unwrap(),"held before","collection never writes the project");
    }
}

/// Forcing every copy through the drive's cache one by one held the first message in a new folder back by seconds.
/// The copies are flushed together, so what a turn waits for does not grow with the files in its folder.
#[test]
fn a_first_copy_does_not_wait_for_the_drive_once_a_file() {
    let forced = || super::super::FORCED_SAVES.with(|n| n.get());
    let forced_for = |files: usize| {
        let f = Fixture::new();
        for n in 0..files { fs::write(f.work.join(format!("{n}.txt")), format!("file {n}")).unwrap(); }
        let before = forced();
        let turn = Turn::begin(&f.store, &f.work);
        let took = forced() - before;
        assert_eq!(turn.before_text(&f.store, "1.txt").as_deref(), Some("file 1"), "every copy is there to undo from");
        took
    };
    assert_eq!(forced_for(3), forced_for(60));
}


fn age_capture_files(f:&Fixture){
    for kind in ["holds","managed-blobs","blobs","turns"]{
        if let Ok(entries)=fs::read_dir(f.dir.join(kind)){
            for entry in entries{f.age(&entry.unwrap().path(),f.old(0));}
        }
    }
}

fn later_turn(f:&Fixture,id:&str){
    fs::write(f.work.join("note.txt"),"later good turn").unwrap();
    Turn::begin(&f.store,&f.work).finish(&f.store,id).unwrap();
    assert!(f.row_path(id).is_file(),"a later real finish recorded its own turn");
}

#[test]
fn job227_interrupted_atomic_copy_recovery_finishes_on_a_later_real_turn(){
    for (point,keep_before,keep_after) in [
        ("job227-before-pending-holds-part",false,false),
        ("job227-before-pending-managed-blobs-part",false,false),
        ("job227-before-pending-blobs-part",false,false),
        ("job227-before-held-holds-part",false,false),
        ("job227-after-pending-holds-part",true,false),
        ("job227-after-pending-managed-blobs-part",true,false),
        ("job227-after-pending-blobs-part",true,false),
        ("job227-after-held-holds-part",true,false),
        ("job227-after-held-turns-part",true,true),
    ]{
        let f=Fixture::new();
        let unrelated=f.born("old unrelated bytes");
        let child=HeldChild::spawn(&f,point);
        assert_eq!(f.collect().unwrap(),Collected::default(),"live child has the lease at {point}");
        assert!(f.blob(&unrelated).is_file());
        child.kill();
        age_capture_files(&f);
        // No sixty-turn threshold is needed to recover this abandoned copy.
        later_turn(&f,"later");
        assert!(!f.blob(&unrelated).exists(),"unrelated bytes released at {point}");
        let before=super::super::hash(b"interrupted before only");
        let after=super::super::hash(b"interrupted after only");
        assert_eq!(f.blob(&before).is_file(),keep_before,"exact before custody at {point}");
        assert_eq!(f.blob(&after).is_file(),keep_after,"exact after custody at {point}");
        assert!(!f.row_path("interrupted_child").exists());
        assert_eq!(checkpoints::undo_state(&f.store,&f.work,"interrupted_child"),UndoState::None);
        for kind in ["holds","managed-blobs","blobs","turns"]{
            if let Ok(entries)=fs::read_dir(f.dir.join(kind)){
                assert!(entries.map(|e|e.unwrap().file_name()).all(|n|!n.to_string_lossy().ends_with(".part")),"atomic scratch gone at {point} in {kind}");
            }
        }
        assert_eq!(fs::read_to_string(f.work.join("note.txt")).unwrap(),"later good turn","collector never changes project files");
        assert!(!f.dir.join("collection-pending").exists(),"completed recovery at {point}");
        let holds=fs::read_dir(f.dir.join("holds")).unwrap().count();
        assert_eq!(holds,usize::from(keep_before),"only exact retained capture receipts remain at {point}");
    }
}

#[test]
fn job227_young_unpublished_bytes_are_collected_at_the_next_finish_after_the_hour(){
    let f=Fixture::new();
    let child=HeldChild::spawn(&f,"job227-after-held-holds-part");
    child.kill();
    // The hold is old, but after data and its temp are still young.
    for e in fs::read_dir(f.dir.join("holds")).unwrap(){let e=e.unwrap();if e.file_name().to_string_lossy().ends_with(".json"){f.age(&e.path(),f.old(0));}}
    let before=super::super::hash(b"interrupted before only");
    let after=super::super::hash(b"interrupted after only");
    later_turn(&f,"first");
    assert!(f.blob(&before).is_file()&&f.blob(&after).is_file(),"young after bytes cannot be removed");
    assert!(f.dir.join("collection-pending").is_file(),"the pending sweep survives age deferral");
    age_capture_files(&f);
    later_turn(&f,"second");
    assert!(f.blob(&before).is_file(),"exact before remains pinned");
    assert!(!f.blob(&after).exists(),"unpublished after bytes have aged out");
    assert!(!f.dir.join("collection-pending").exists());
}

#[test]
fn job227_contradictory_or_unreadable_capture_receipts_never_mean_empty(){
    let f=Fixture::new();let (before,_,obsolete)=f.seed();
    let token="made-up-capture";
    let path=f.dir.join("holds").join(format!("{token}.json"));
    let held=Held{version:HOLD_VERSION,workspace:f.work.clone(),token:token.into(),mission:None,phase:Phase::CapturingBefore,before:BTreeSet::new(),after:BTreeSet::new()};
    durable_save(&f.store,&f.dir.join("holds"),&format!("{token}.json"),&serde_json::to_vec(&held).unwrap()).unwrap();
    f.age(&path,f.old(0));
    let r=f.row_path("old_before");
    let mut row:Value=serde_json::from_slice(&fs::read(&r).unwrap()).unwrap();
    row["holdId"]=json!(token);
    durable_save(&f.store,&f.dir.join("turns"),"old_before.json",&serde_json::to_vec(&row).unwrap()).unwrap();
    f.age(&r,f.old(1));
    assert!(f.collect().is_err(),"a turn naming the supposedly unpublished receipt contradicts proof");
    assert!(f.blob(&before).is_file()&&f.blob(&obsolete).is_file()&&path.is_file());
    let after=Held{phase:Phase::CapturingAfter,mission:Some("other_mission".into()),before:BTreeSet::from([before.clone()]),..held};
    durable_save(&f.store,&f.dir.join("holds"),&format!("{token}.json"),&serde_json::to_vec(&after).unwrap()).unwrap();
    f.age(&path,f.old(0));
    assert!(f.collect().is_err(),"the token's mission must agree with every turn naming it");
    assert!(f.blob(&before).is_file()&&f.blob(&obsolete).is_file()&&path.is_file());
    fs::write(&path,b"incomplete hold").unwrap();
    assert!(f.collect().is_err(),"unreadable is not an empty receipt");
    assert!(f.blob(&before).is_file()&&f.blob(&obsolete).is_file());
    fs::remove_file(&path).unwrap();
    fs::write(f.dir.join("holds/not-a-generated-temp.part"),b"unknown").unwrap();
    assert!(f.collect().is_err(),"unrecognized scratch spelling is not proof of an atomic write");
    assert!(f.blob(&before).is_file()&&f.blob(&obsolete).is_file());
}


#[test]
fn job227_an_unpublished_after_pins_the_named_before_and_any_matching_turn(){
    let f=Fixture::new();let (before,other_after,obsolete)=f.seed();
    let token="after-exact";
    let hold=Held{version:HOLD_VERSION,workspace:f.work.clone(),token:token.into(),mission:Some("old_before".into()),phase:Phase::CapturingAfter,before:BTreeSet::from([before.clone()]),after:BTreeSet::new()};
    durable_save(&f.store,&f.dir.join("holds"),&format!("{token}.json"),&serde_json::to_vec(&hold).unwrap()).unwrap();
    f.age(&f.dir.join("holds").join(format!("{token}.json")),f.old(0));
    let row_path=f.row_path("old_before");
    let mut row:Value=serde_json::from_slice(&fs::read(&row_path).unwrap()).unwrap();
    row["holdId"]=json!(token);
    durable_save(&f.store,&f.dir.join("turns"),"old_before.json",&serde_json::to_vec(&row).unwrap()).unwrap();
    f.age(&row_path,f.old(1));
    f.collect().unwrap();
    assert!(row_path.is_file()&&f.blob(&before).exists()&&f.blob(&obsolete).exists(),"the exact mission and its row remain pinned");
    assert!(!f.row_path("old_after").exists()&&!f.blob(&other_after).exists(),"no unrelated turn is pinned");
}

#[test]
fn job227_each_young_unpublished_part_keeps_the_sweep_due_without_a_timer(){
    for kind in ["managed-blobs","blobs","holds"]{
        let f=Fixture::new();
        let child=HeldChild::spawn(&f,"job227-after-held-holds-part");
        child.kill();
        let hash=super::super::hash(b"interrupted after only");
        let copy=f.blob(&hash);
        let birth=f.dir.join("managed-blobs").join(&hash);
        let temp=fs::read_dir(f.dir.join("holds")).unwrap().map(|e|e.unwrap().path())
            .find(|p|p.extension().and_then(|s|s.to_str())==Some("part")).unwrap();
        age_capture_files(&f);
        let young=match kind{"managed-blobs"=>&birth,"blobs"=>&copy,_=>&temp};
        f.age(young,SystemTime::now());
        later_turn(&f,"first");
        assert!(young.exists(),"a young {kind} is not removed");
        assert!(f.dir.join("collection-pending").is_file(),"its age alone keeps recovery due: {kind}");
        age_capture_files(&f);
        later_turn(&f,"second");
        assert!(!young.exists(),"a later real finish frees that aged item");
        assert!(!f.dir.join("collection-pending").exists());
    }
}

/// A first copy still being taken has a hold with no turn yet. It is let go only once it is old enough to be a
/// capture that died, never while its own program may still be writing it.
#[test]
fn a_first_copy_still_being_taken_keeps_its_hold_until_it_is_an_hour_old() {
    let f = Fixture::new();
    f.seed();
    let held = Held { version: HOLD_VERSION, workspace: f.work.clone(), token: "still-copying".into(), mission: None,
        phase: Phase::CapturingBefore, before: BTreeSet::new(), after: BTreeSet::new() };
    durable_save(&f.store, &f.dir.join("holds"), "still-copying.json", &serde_json::to_vec(&held).unwrap()).unwrap();
    let path = f.dir.join("holds/still-copying.json");
    f.age(&path, f.now - Duration::from_secs(60));
    f.collect().unwrap();
    assert!(path.is_file(), "a minute old: another program may still be copying");
    f.age(&path, f.now - Duration::from_secs(59 * 60));
    f.collect().unwrap();
    assert!(path.is_file(), "a 59-minute hold is still too young to retire");
    f.age(&path, f.old(0));
    f.row("one_more", &super::super::hash(b"common"), &super::super::hash(b"common"), f.old(200));
    f.collect().unwrap();
    assert!(!path.exists(), "over an hour old: whoever was copying is gone");
}

/// A copy that died under a turn's own name keeps that turn, though its row does not say which copy is its.
#[test]
fn an_interrupted_copy_keeps_the_turn_it_names(){
    let f=Fixture::new();
    let (before,_,_)=f.seed();
    let token="interrupted_copy";
    let held=Held{version:HOLD_VERSION,workspace:f.work.clone(),token:token.into(),mission:Some("old_before".into()),
        phase:Phase::InterruptedAfter,before:[before].into(),after:BTreeSet::new()};
    durable_save(&f.store,&f.dir.join("holds"),&format!("{token}.json"),&serde_json::to_vec(&held).unwrap()).unwrap();
    f.age(&f.dir.join("holds").join(format!("{token}.json")),f.old(0));
    f.collect().unwrap();
    assert!(f.row_path("old_before").exists(),"the copy names it");
    assert!(!f.row_path("old_after").exists(),"its neighbour, as old, goes");
}

#[cfg(windows)]
#[test]
fn job250_windows_kill_between_undo_files_leaves_unknown_and_never_repeats(){
    let f=Fixture::new();
    let turn=Turn::begin(&f.store,&f.work);
    fs::write(f.work.join("a-made"),b"first fixture").unwrap();
    fs::write(f.work.join("z-made"),b"second fixture").unwrap();
    turn.finish(&f.store,"partial_undo").unwrap();
    let child=HeldChild::spawn(&f,"job250-undo-file-written");
    assert!(!f.work.join("a-made").exists());
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"second fixture");
    assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"partial_undo"),UndoState::Unknown(_)));
    child.kill();
    assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"partial_undo"),UndoState::Unknown(why) if why==CLAIMED));
    let result=checkpoints::undo_here(&f.store,&f.work,"partial_undo");
    assert!(result.unwrap_err().to_string().contains("not confirmed"));
    assert!(!f.work.join("a-made").exists());
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"second fixture");
}

#[cfg(windows)]
#[test]
fn job250_windows_undo_refuses_a_file_held_by_another_process(){
    let f=Fixture::new();
    fs::write(f.work.join("gone"),b"fixture before").unwrap();
    let turn=Turn::begin(&f.store,&f.work);
    fs::remove_file(f.work.join("gone")).unwrap();
    fs::write(f.work.join("busy"),b"fixture made").unwrap();
    turn.finish(&f.store,"busy_undo").unwrap();
    let child=HeldChild::spawn(&f,"job250-undo-file-held");
    assert!(fs::read(f.work.join("busy")).is_err(),"the second process really excludes other opens");
    let receipt=checkpoints::undo_here(&f.store,&f.work,"busy_undo").unwrap();
    assert_eq!(receipt["restored"],json!(["gone"]));
    let left=receipt["leftAlone"].as_array().unwrap();
    assert_eq!(left.len(),1);
    assert_eq!(left[0]["path"],"busy");
    assert!(!left[0]["why"].as_str().unwrap().is_empty());
    assert_eq!(fs::read(f.work.join("gone")).unwrap(),b"fixture before");
    child.kill();
    assert_eq!(fs::read(f.work.join("busy")).unwrap(),b"fixture made");
    assert_eq!(checkpoints::undo_here(&f.store,&f.work,"busy_undo").unwrap(),receipt);
    assert_eq!(fs::read(f.work.join("busy")).unwrap(),b"fixture made","opening the old receipt does not try the file again");
}

#[cfg(windows)]
fn job251_resume_fixture()->Fixture{
    let f=Fixture::new();
    fs::write(f.work.join("note"),b"abcdefgh").unwrap();
    let turn=Turn::begin(&f.store,&f.work);
    fs::write(f.work.join("note"),b"12345678").unwrap();
    fs::write(f.work.join("z-made"),b"later file").unwrap();
    turn.finish(&f.store,"resume_undo").unwrap();
    f
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_resumes_only_the_journaled_file_after_each_interruption(){
    for (point,then) in [
        ("job251-undo-journal",b"12345678".as_slice()),
        ("job251-undo-mid-write",b"abcd5678".as_slice()),
    ]{
        let f=job251_resume_fixture();
        let child=HeldChild::spawn(&f,point);
        child.kill();
        assert_eq!(fs::read(f.work.join("note")).unwrap(),then);
        assert_eq!(checkpoints::undo_state(&f.store,&f.work,"resume_undo"),UndoState::Resume{path:"note".into()});
        assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
        let result=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
        assert_eq!(result["restored"],json!(["note"]));
        assert_eq!(result["leftAlone"][0]["path"],"z-made");
        assert_eq!(result["leftAlone"][0]["why"],"Undo was interrupted before this file was put back.");
        assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcdefgh");
        assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
        assert_eq!(checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap(),result);
    }
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_will_not_overwrite_a_later_edit_of_the_journaled_file(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-mid-write").kill();
    fs::write(f.work.join("note"),b"a person's edit").unwrap();
    let result=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
    assert_eq!(result["restored"],json!([]));
    assert_eq!(result["leftAlone"][0]["path"],"note");
    assert_eq!(result["leftAlone"][0]["why"],"changed since Undo was interrupted");
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"a person's edit");
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_never_resumes_at_a_different_file_with_the_same_bytes(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-mid-write").kill();
    let note=f.work.join("note");
    fs::rename(&note,f.work.join("kept")).unwrap();
    fs::write(&note,b"abcd5678").unwrap();
    let result=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
    assert_eq!(result["restored"],json!([]));
    assert_eq!(result["leftAlone"][0]["why"],"changed since Undo was interrupted");
    assert_eq!(fs::read(note).unwrap(),b"abcd5678");
    assert_eq!(fs::read(f.work.join("kept")).unwrap(),b"abcd5678");
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_never_writes_a_file_after_its_done_receipt(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-done").kill();
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcdefgh");
    fs::write(f.work.join("note"),b"a later edit").unwrap();
    assert_eq!(checkpoints::undo_state(&f.store,&f.work,"resume_undo"),UndoState::Resume{path:"note".into()});
    let result=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
    assert_eq!(result["restored"],json!(["note"]));
    assert_eq!(result["leftAlone"][0]["path"],"z-made");
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"a later edit");
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_refuses_a_journal_from_a_different_record(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-mid-write").kill();
    let journal=f.dir.join("undo-progress").join("resume_undo").join("pending.json");
    let mut saved:Value=serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    saved["operation"]=json!("another fixture record");
    fs::write(journal,serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(matches!(checkpoints::undo_state(&f.store,&f.work,"resume_undo"),UndoState::Unknown(_)));
    assert!(checkpoints::undo_here(&f.store,&f.work,"resume_undo").is_err());
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcd5678");
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
}

#[cfg(windows)]
#[test]
fn job251_windows_undo_writes_then_cuts_the_exact_held_file_to_saved_length(){
    let f=Fixture::new();
    let file=f.work.join("note");
    fs::write(&file,b"tiny").unwrap();
    let turn=Turn::begin(&f.store,&f.work);
    fs::write(&file,b"long fixture after bytes").unwrap();
    turn.finish(&f.store,"short_undo").unwrap();
    let answer=checkpoints::undo_here(&f.store,&f.work,"short_undo").unwrap();
    assert_eq!(answer["restored"],json!(["note"]));
    assert_eq!(answer["leftAlone"],json!([]));
    assert_eq!(fs::read(file).unwrap(),b"tiny");
}

#[cfg(windows)]
#[test]
fn job251_windows_resume_held_by_another_process_keeps_pending_for_deliberate_retry(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-mid-write").kill();
    let held=HeldChild::spawn(&f,"job251-resume-file-held");
    assert!(checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap_err().to_string().contains("not confirmed"));
    held.kill();
    assert_eq!(checkpoints::undo_state(&f.store,&f.work,"resume_undo"),UndoState::Resume{path:"note".into()});
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcd5678");
    let answer=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
    assert_eq!(answer["restored"],json!(["note"]));
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcdefgh");
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
}

#[cfg(windows)]
#[test]
fn job251_windows_resume_damaged_saved_copy_keeps_pending_for_deliberate_retry(){
    let f=job251_resume_fixture();
    HeldChild::spawn(&f,"job251-undo-mid-write").kill();
    let path=f.dir.join("undo-progress").join("resume_undo").join("pending.json");
    let journal=fs::read(&path).unwrap();
    let data:Value=serde_json::from_slice(&journal).unwrap();
    let blob=f.blob(data["wanted"].as_str().unwrap());
    let saved=fs::read(&blob).unwrap();
    fs::write(&blob,b"lost saved bytes").unwrap();
    assert!(checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap_err().to_string().contains("not confirmed"));
    assert_eq!(fs::read(&path).unwrap(),journal);
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcd5678");
    fs::write(&blob,saved).unwrap();
    assert_eq!(checkpoints::undo_state(&f.store,&f.work,"resume_undo"),UndoState::Resume{path:"note".into()});
    let answer=checkpoints::undo_here(&f.store,&f.work,"resume_undo").unwrap();
    assert_eq!(answer["restored"],json!(["note"]));
    assert_eq!(fs::read(f.work.join("note")).unwrap(),b"abcdefgh");
    assert_eq!(fs::read(f.work.join("z-made")).unwrap(),b"later file");
}

#[test]
fn a_turns_folder_that_cannot_be_read_whole_never_lets_a_pending_collection_remove_a_copy(){
    let f=Fixture::new();let (before,after,obsolete)=f.seed();
    // A sweep was left due, so collection does not stop at "too few turns".
    fs::write(f.dir.join("collection-pending"),b"Checkpoint collection is pending").unwrap();
    // Something in the turns folder that is not a turn: the list cannot be read whole.
    fs::create_dir_all(f.row_path("not_a_turn")).unwrap();
    assert!(f.collect().is_err(),"half a list is no authority to remove anything");
    assert!(f.blob(&before).is_file()&&f.blob(&after).is_file()&&f.blob(&obsolete).is_file());
    assert!(f.row_path("old_before").is_file()&&f.row_path("keep_00").is_file());
}

#[test]
fn turns_dated_after_now_by_an_odd_clock_count_as_young_and_are_kept(){
    let f=Fixture::new();let (before,_,obsolete)=f.seed();
    for entry in fs::read_dir(f.dir.join("turns")).unwrap(){f.age(&entry.unwrap().path(),f.now+Duration::from_secs(3600));}
    assert_eq!(f.collect().unwrap(),Collected::default());
    assert!(f.row_path("old_before").is_file()&&f.row_path("old_after").is_file());
    assert!(f.blob(&before).is_file()&&f.blob(&obsolete).is_file());
}

#[test]
fn a_before_copy_waits_for_the_plain_copies_directory_to_be_on_the_drive_too(){
    let f=Fixture::new();
    fs::write(f.work.join("note.txt"),"new before bytes").unwrap();
    let plain=f.dir.join("blobs");
    FAIL_DIR_SYNC.with(|slot|*slot.borrow_mut()=Some(plain.clone()));
    let turn=Turn::begin(&f.store,&f.work);
    assert!(FAIL_DIR_SYNC.with(|slot|slot.borrow().is_none()),"the capture never synced the plain copies' directory");
    assert!(turn.before_text(&f.store,"note.txt").is_none(),"no before copy may be exposed after a failed directory sync");
    drop(turn);
}

use super::*;
use stat_cache::metrics;
use std::{cell::RefCell,time::{Duration,Instant,SystemTime}};

thread_local!{
    static AFTER_READ:RefCell<Option<Box<dyn FnOnce(&Path)>>> =const{RefCell::new(None)};
    static BEFORE_OPEN:RefCell<Option<Box<dyn FnOnce(&Path)>>> =const{RefCell::new(None)};
}
pub(super) fn before_open(path:&Path){if let Some(f)=BEFORE_OPEN.with(|slot|slot.borrow_mut().take()){f(path);}}
pub(super) fn after_read(path:&Path){if let Some(f)=AFTER_READ.with(|slot|slot.borrow_mut().take()){f(path);}}
fn fixture()->(tests::Temp,Store,PathBuf){
    let (t,s,w)=tests::setup();
    fs::remove_file(w.join("notes")).unwrap();
    fs::remove_file(w.join("gone")).unwrap();
    (t,s,w.canonicalize().unwrap())
}
fn age(path:&Path,at:SystemTime){
    fs::File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(at)).unwrap();
}
fn old()->SystemTime{SystemTime::now()-Duration::from_secs(60)}
fn cache_path(s:&Store,w:&Path)->PathBuf{base(s,w).unwrap().join("locust-kept-native.json")}
fn turn(s:&Store,w:&Path,id:&str){
    let t=Turn::begin(s,w);
    assert!(t.before.as_ref().is_ok());
    t.finish(s,id).unwrap();
}
#[test]
#[cfg(unix)]
fn job227_unchanged_held_copies_read_no_bodies_and_do_not_write_the_cache(){
    let (_t,s,w)=fixture();let path=w.join("file");fs::write(&path,b"first").unwrap();age(&path,old());
    metrics::take();turn(&s,&w,"first");
    let first=metrics::take();assert_eq!((first.files,first.bytes),(1,5));
    let cache=cache_path(&s,&w);let original=fs::read(&cache).unwrap();
    let old_time=old();age(&cache,old_time);let saved=fs::metadata(&cache).unwrap().modified().unwrap();
    let t=Turn::begin(&s,&w);assert_eq!(t.before_text(&s,"file").as_deref(),Some("first"));
    t.finish(&s,"second").unwrap();
    let count=metrics::take();assert_eq!((count.files,count.bytes,count.blob_bytes),(0,0,0));
    assert_eq!(fs::read(&cache).unwrap(),original);
    assert_eq!(fs::metadata(&cache).unwrap().modified().unwrap(),saved,"unchanged cache is not rewritten");
    assert!(turn_recorded(&s,&w,"second"));
}

#[test]
#[cfg(unix)]
fn job227_size_and_time_change_and_racy_mtimes_read_again(){
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    drop(take(&s,&w).unwrap());metrics::take();
    fs::write(&p,b"new size").unwrap();age(&p,old());
    let a=take(&s,&w).unwrap();assert_eq!(a.files["file"],hash(b"new size"));assert_eq!(metrics::take().files,1);drop(a);
    age(&p,SystemTime::now()+Duration::from_secs(120));
    drop(take(&s,&w).unwrap());metrics::take();
    drop(take(&s,&w).unwrap());assert_eq!(metrics::take().files,1,"a future timestamp is racy");
    // Set a timestamp close to when the snapshot was taken, deterministically,
    // and compare the actual persisted kept_at to make no scheduling assumption.
    age(&p,SystemTime::now());
    drop(take(&s,&w).unwrap());
    let cache=cache_path(&s,&w);
    let mut v:Value=serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
    v["file"]["kept_at"]=v["file"]["source"]["modified"].clone();
    fs::write(&cache,serde_json::to_vec(&v).unwrap()).unwrap();
    metrics::take();drop(take(&s,&w).unwrap());
    assert_eq!(metrics::take().files,1,"a timestamp within two seconds of being kept must be read");
}

#[test]
#[cfg(unix)]
fn job227_same_length_restored_mtime_and_replaced_inode_do_not_hide_new_bytes(){
    use std::os::unix::fs::MetadataExt;
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    let m=fs::metadata(&p).unwrap();let time=m.modified().unwrap();
    drop(take(&s,&w).unwrap());metrics::take();
    let deadline=Instant::now()+Duration::from_secs(2);
    loop{
        fs::write(&p,b"later").unwrap();age(&p,time);
        let later=fs::metadata(&p).unwrap();
        if (later.ctime(),later.ctime_nsec())!=(m.ctime(),m.ctime_nsec()){break;}
        assert!(Instant::now()<deadline,"fixture needs a distinguishable ctime");
    }
    let a=take(&s,&w).unwrap();assert_eq!(a.files["file"],hash(b"later"));assert_eq!(metrics::take().files,1);drop(a);
    let replacement=w.join("new");fs::write(&replacement,b"third").unwrap();age(&replacement,time);
    assert_ne!(fs::metadata(&replacement).unwrap().ino(),fs::metadata(&p).unwrap().ino());
    fs::rename(replacement,&p).unwrap();
    let b=take(&s,&w).unwrap();assert_eq!(b.files["file"],hash(b"third"));assert_eq!(metrics::take().files,1);
}

#[test]
#[cfg(unix)]
fn job227_a_copy_changed_during_read_is_not_remembered(){
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    AFTER_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(|p|fs::write(p,b"changed while read").unwrap())));
    let a=take(&s,&w).unwrap();assert_eq!(a.files["file"],hash(b"first"));drop(a);
    assert!(!cache_path(&s,&w).exists(),"unstable observation is not written as a reusable hash");
    age(&p,old());metrics::take();
    let b=take(&s,&w).unwrap();assert_eq!(b.files["file"],hash(b"changed while read"));assert_eq!(metrics::take().files,1);
}

#[test]
#[cfg(unix)]
fn job227_missing_or_damaged_cache_and_blob_cost_a_read_not_a_false_copy(){
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    let a=take(&s,&w).unwrap();drop(a);
    let cache=cache_path(&s,&w);
    fs::write(&cache,b"not valid JSON").unwrap();
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().files,1);
    let h=hash(b"first");let blob=base(&s,&w).unwrap().join("blobs").join(&h);
    let time=fs::metadata(&blob).unwrap().modified().unwrap();
    fs::write(&blob,b"wrong").unwrap();age(&blob,time);
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().files,1);assert_eq!(fs::read(&blob).unwrap(),b"first");
    fs::remove_file(blob).unwrap();metrics::take();
    let copied=take(&s,&w).unwrap();assert_eq!(copied.files["file"],h);assert_eq!(metrics::take().files,1);
    fs::remove_file(p).unwrap();drop(copied);assert!(take(&s,&w).unwrap().files.is_empty());
    assert_eq!(fs::read_to_string(cache).unwrap(),"{}","removed names are forgotten");
}

#[test]
#[cfg(unix)]
fn job227_collected_unchanged_blob_is_read_and_held_again(){
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    turn(&s,&w,"stale");
    let dir=base(&s,&w).unwrap();let h=hash(b"first");
    let then=SystemTime::now()-Duration::from_secs(4000);
    age(&dir.join("turns/stale.json"),then);age(&dir.join("blobs").join(&h),then);age(&dir.join("managed-blobs").join(&h),then);
    for i in 0..60{
        let name=format!("recent_{i}.json");
        retention::durable_save(&s,&dir.join("turns"),&name,
            json!({"workspace":w,"before":{},"after":{},"notKept":[],"shared":false}).to_string().as_bytes()).unwrap();
    }
    retention::collect(&s,&w).unwrap();
    assert!(!dir.join("blobs").join(&h).exists(),"actual collection erased the old unchanged bytes");
    assert!(cache_path(&s,&w).exists(),"cache is deliberately not a retention hold");
    metrics::take();let t=Turn::begin(&s,&w);
    assert_eq!(t.before_text(&s,"file").as_deref(),Some("first"));assert_eq!(metrics::take().files,1);
    assert!(dir.join("blobs").join(&h).is_file());
    t.finish(&s,"replayed").unwrap();
    assert_eq!(before_text_for_test(&s,&w,"replayed","file"),Some("first".into()));
}
fn before_text_for_test(s:&Store,w:&Path,id:&str,rel:&str)->Option<String>{
    let dir=base(s,w).ok()?;
    let row:Value=retention::read_json(s,&dir.join("turns").join(format!("{id}.json"))).ok()??;
    let h=row["before"][rel].as_str()?;
    String::from_utf8(blob(&dir,h).ok()?).ok()
}

#[test]
fn job227_git_listing_initializes_once_and_notices_removed_store(){
    let (_t,s,w)=fixture();fs::write(w.join("file"),b"first").unwrap();
    assert!(stat_cache::git_here(&w),"local Git fixture");
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,3); // init + what git lists + what it ignores
    drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,2); // the two listings
    let dir=base(&s,&w).unwrap().join("listing.git");
    for file in ["HEAD","config","locust-owner"]{
        fs::remove_file(dir.join(file)).unwrap();
        drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,3,"missing {file} reinitializes the private listing");
    }
    for folder in ["objects","refs"]{
        fs::remove_dir_all(dir.join(folder)).unwrap();
        drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,3,"missing {folder} reinitializes the private listing");
    }
    fs::remove_dir_all(dir).unwrap();
    drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,3);
}

/// Measurement-only copy of the old flat-file capture road, on a fixture with
/// no skipped/oversized files. Same real Git listing, metadata checks, source
/// read, digest, save and existing blob equality check. No cache approximation.
fn legacy_copy(s:&Store,w:&Path)->Files{
    let dir=base(s,w).unwrap();let _lease=retention::capture_lease(s,&dir).unwrap();
    assert!(stat_cache::git(w,&["--version"]).is_ok());
    let git_dir=dir.join("listing.git");
    save(s,&git_dir,"locust-owner",b"native").unwrap();
    stat_cache::git(w,&["init","-q","--bare",&crate::child_paths::text(&git_dir).unwrap()]).unwrap();
    let listed=stat_cache::git(w,&[&format!("--git-dir={}",crate::child_paths::text(&git_dir).unwrap()),&format!("--work-tree={}",crate::child_paths::text(w).unwrap()),"ls-files","--others","--exclude-standard","-z"]).unwrap();
    let mut kept=vec![];let mut total=0;
    for name in listed.split('\0').filter(|s|!s.is_empty()){
        let full=safe(w,name).unwrap();let meta=fs::symlink_metadata(&full).unwrap();
        assert!(meta.is_file()&&meta.len()<=MAX_FILE);total+=meta.len();kept.push(name);
    }
    assert!(kept.len()<=MAX_FILES&&total<=MAX_BYTES);
    let mut copied=0;let mut files=Files::new();
    for name in kept{
        let full=safe(w,name).unwrap();let content=bytes(&full).unwrap();
        copied+=content.len() as u64;assert!(copied<=MAX_BYTES);metrics::read(content.len() as u64);
        let h=hash(&content);save(s,&dir.join("blobs"),&h,&content).unwrap();files.insert(name.to_owned(),h);
    }
    files
}

#[test]
#[ignore="explicit checkpoint performance measurement, 5000 real files"]
#[cfg(unix)]
fn job227_measure_old_and_reused_copies_at_5000(){
    let (t,s,w)=fixture();
    let old_store=Store::with_codex(t.0.join("old-native"),t.0.join("old-electron"),vec![]).unwrap();
    let names:Vec<_>=(0..5000).map(|i|format!("file-{i:05}.txt")).collect();
    let stamp=old();
    for (i,name) in names.iter().enumerate(){
        let mut body=vec![b'x';4096];body[..8].copy_from_slice(&(i as u64).to_le_bytes());
        let file=w.join(name);fs::write(&file,body).unwrap();age(&file,stamp);
    }
    let a=legacy_copy(&old_store,&w);let b=take(&s,&w).unwrap();assert_eq!(a,b.files);drop(b);
    for changed in [false,true]{
        let mut before=vec![];let mut after=vec![];
        for i in 0..3{
            if changed{
                let file=w.join(&names[0]);let mut bytes=vec![b'y';4096];bytes[..8].copy_from_slice(&(5001+i as u64).to_le_bytes());
                fs::write(&file,bytes).unwrap();age(&file,stamp);
            }
            metrics::take();let start=Instant::now();let a=legacy_copy(&old_store,&w);let elapsed=start.elapsed();let count=metrics::take();
            before.push((elapsed,count));
            let start=Instant::now();let b=take(&s,&w).unwrap();let elapsed=start.elapsed();let count=metrics::take();
            after.push((elapsed,count));assert_eq!(a,b.files);
            assert_eq!(count.files,if changed{1}else{0});
        }
        before.sort_by_key(|v|v.0);after.sort_by_key(|v|v.0);
        println!("5000 changed={changed} old={:?} {:?} new={:?} {:?}",before[1].0,before[1].1,after[1].0,after[1].1);
    }
    // Same safe path and lstat work as capture's preflight, on the same
    // warmed files, with no fake clock. Compare serial to four bounded workers.
    let mut serial=vec![];let mut parallel=vec![];
    for _ in 0..5{
        let started=Instant::now();
        for name in &names{assert!(fs::symlink_metadata(safe(&w,name).unwrap()).unwrap().is_file());}
        serial.push(started.elapsed());
        let started=Instant::now();
        std::thread::scope(|scope|{
            for chunk in names.chunks(1250){
                let w=&w;
                scope.spawn(move||for name in chunk{assert!(fs::symlink_metadata(safe(w,name).unwrap()).unwrap().is_file());});
            }
        });
        parallel.push(started.elapsed());
    }
    serial.sort();parallel.sort();
    println!("5000 safe+lstat serial median={:?}, four workers median={:?}",serial[2],parallel[2]);
}

#[test]
#[cfg(unix)]
fn job227_a_pipe_replacing_a_listed_file_never_blocks_the_copy(){
    use std::{ffi::CString,os::unix::{ffi::OsStrExt,fs::OpenOptionsExt},sync::mpsc};
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();
    let (ready,at_open)=mpsc::channel();let (answer,done)=mpsc::channel();
    let worker=std::thread::spawn(move||{
        BEFORE_OPEN.with(|slot|*slot.borrow_mut()=Some(Box::new(move|p|{
            fs::remove_file(p).unwrap();
            let fifo=CString::new(p.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe{libc::mkfifo(fifo.as_ptr(),0o600)},0);
            ready.send(()).unwrap();
        })));
        let snapshot=take(&s,&w).unwrap();
        answer.send(snapshot.not_kept.clone()).unwrap();
    });
    at_open.recv_timeout(Duration::from_secs(30)).expect("copy reached substituted pipe");
    let result=done.recv_timeout(Duration::from_secs(30));
    if result.is_err(){
        // Release the old blocking open in the broken build so a failed
        // witness can also exit rather than leaving a hanging test process.
        let _=fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&p);
    }
    let result=result.expect("a pipe without a writer must not hold the copy");
    worker.join().unwrap();
    assert_eq!(result,vec!["file"]);
}

#[test]
#[cfg(unix)]
fn job227_untrusted_cache_hashes_and_sizes_are_not_copy_authority(){
    let (_t,s,w)=fixture();
    let p=w.join("file");let second=w.join("second");
    fs::write(&p,b"first").unwrap();fs::write(&second,b"different sized file").unwrap();age(&p,old());age(&second,old());
    drop(take(&s,&w).unwrap());
    let cache=cache_path(&s,&w);let dir=base(&s,&w).unwrap();
    let digest=hash(b"first");
    // Same inode through a local hard link, outside the blob namespace but
    // still in the isolated checkpoint fixture. Never accept a path as hash.
    fs::hard_link(dir.join("blobs").join(&digest),dir.join("not-a-blob")).unwrap();
    drop(take(&s,&w).unwrap()); // refresh the ctime after linking
    let current:Value=serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
    let mut forged=current.clone();forged["file"]["hash"]=json!("../not-a-blob");
    fs::write(&cache,serde_json::to_vec(&forged).unwrap()).unwrap();
    metrics::take();let a=take(&s,&w).unwrap();
    assert_eq!(a.files["file"],digest);assert_eq!(metrics::take().files,1);
    drop(a);
    let mut forged:Value=serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
    forged["file"]["hash"]=forged["second"]["hash"].clone();
    forged["file"]["blob"]=forged["second"]["blob"].clone();
    fs::write(&cache,serde_json::to_vec(&forged).unwrap()).unwrap();
    metrics::take();let b=take(&s,&w).unwrap();
    assert_eq!(b.files["file"],digest);assert_eq!(metrics::take().files,1,"metadata for a different sized blob is not proof of these bytes");
}

#[test]
#[cfg(unix)]
fn job227_oversized_cache_is_unknown_and_a_new_copy_is_read(){
    let (_t,s,w)=fixture();let p=w.join("file");fs::write(&p,b"first").unwrap();age(&p,old());
    drop(take(&s,&w).unwrap());let cache=cache_path(&s,&w);
    let bytes=fs::read(&cache).unwrap();
    // Valid JSON plus whitespace, but past the bounded read.
    let mut oversized=bytes.clone();oversized.resize(32*1024*1024+1,b' ');
    fs::write(&cache,oversized).unwrap();
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().files,1);
    let old_row:Value=serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
    let row=old_row["file"].clone();
    let mut large=old_row.as_object().unwrap().clone();
    for i in 0..MAX_FILES{large.insert(format!("unused_{i}"),row.clone());}
    fs::write(&cache,serde_json::to_vec(&large).unwrap()).unwrap();
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().files,1);
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&cache).unwrap()).unwrap().as_object().unwrap().len(),1);
}

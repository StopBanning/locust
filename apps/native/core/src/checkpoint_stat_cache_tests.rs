use super::*;
use stat_cache::metrics;
use std::{cell::RefCell,time::{Duration,Instant,SystemTime}};

thread_local!{static AFTER_READ:RefCell<Option<Box<dyn FnOnce(&Path)>>> =const{RefCell::new(None)};}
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
    metrics::take();drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,2); // init+ls
    drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,1); // ls
    fs::remove_dir_all(base(&s,&w).unwrap().join("listing.git")).unwrap();
    drop(take(&s,&w).unwrap());assert_eq!(metrics::take().processes,2);
}

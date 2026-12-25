use super::*;
struct Fixture{root:PathBuf,store:Store}
impl Fixture {
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("compare-operation-{}",crate::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        Self{root,store}
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
fn input()->CreateCompareInput{
    CreateCompareInput{teammate_id:None,prompt:"Compare".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None}
}

// Electron main/index.ts:8004–8015,8068,8104–8109. A visible new
// comparison must already be owned until its admitted columns are recorded.
#[test]
fn job221_new_comparison_is_owned_before_it_can_be_read(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let profile=f.store.clone();
    ON_COMPARE_VISIBLE.with(|hook|*hook.borrow_mut()=Some(Box::new(move|row|{
        let reopened=CompareStore::from_store(&profile).unwrap();
        assert_eq!(reopened.get(&row.compare_id).unwrap().unwrap().compare_id,row.compare_id);
        assert!(matches!(begin_operation(&profile,&row.compare_id),Err(e) if e==OPERATION_BUSY));
    })));
    let (first,guard)=store.create_guarded(input()).unwrap();
    let (second,other)=store.create_guarded(input()).unwrap();
    assert_ne!(first.compare_id,second.compare_id);
    assert!(begin_operation(&f.store,&first.compare_id).is_err());
    drop(guard);
    assert!(begin_operation(&f.store,&first.compare_id).is_ok());
    assert!(begin_operation(&f.store,&second.compare_id).is_err());
    drop(other);
}

#[test]
fn job221_compare_operation_releases_after_panic_and_never_holds_other_comparisons(){
    let f=Fixture::new();
    let panicked=std::panic::catch_unwind(||{
        let _guard=begin_operation(&f.store,"cmp_first").unwrap();
        assert!(begin_operation(&f.store,"cmp_first").is_err());
        let _other=begin_operation(&f.store,"cmp_second").unwrap();
        panic!("fixture operation panicked");
    });
    assert!(panicked.is_err());
    assert!(begin_operation(&f.store,"cmp_first").is_ok());
    assert!(begin_operation(&f.store,"cmp_second").is_ok());
    assert!(begin_operation(&f.store,"../not-a-comparison").is_err());
}

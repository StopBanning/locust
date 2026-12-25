use super::*;
use crate::{compare::{CompareRoute,CompareSlotId,CreateCompareInput},ledger_write::LedgerWriter};
struct Fixture{root:PathBuf,store:Store,folder:PathBuf}
impl Fixture{
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("locust-desk-compare-{}",crate::invariants::unique_nanos()));
        let folder=root.join("project");std::fs::create_dir_all(&folder).unwrap();
        let folder=folder.canonicalize().unwrap();
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        Self{root,store,folder}
    }
    fn create(&self,changes:bool,changes_in:Option<ChangesIn>)->crate::compare::Compare {
        CompareStore::from_store(&self.store).unwrap().create(CreateCompareInput{
            teammate_id:None,prompt:"Compare answers".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
            changes,changes_in,blind:false,base:None,rerun_of:None
        }).unwrap()
    }
    fn admitted(&self,cmp:&crate::compare::Compare,slot:CompareSlotId,id:&str,folder:&Path){
        let mut writer=LedgerWriter::create_runtime_with(&self.store,id,"Question","model","fixture","codex",&[],None,
            &json!({"workspaceId":crate::people::workspace_id(folder),"mode":"accept-edits"})).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
        CompareStore::from_store(&self.store).unwrap().add_turn(&cmp.compare_id,slot,id).unwrap();
    }
    fn counts(&self,cmp:&crate::compare::Compare,folder:&Path)->Value{
        read(&self.store,Some(folder),"compare:changes",&[DeskValue::Json(json!(cmp.compare_id))]).unwrap().to_json_lossy()
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}

// index.ts:8463–8475: separate columns, no guessed count for a missing copy.
#[test]
fn job220_desk_compare_changes_counts_its_real_column_and_omits_an_unreadable_copy(){
    let f=Fixture::new();std::fs::write(f.folder.join("file.txt"),"old\n").unwrap();
    let cmp=f.create(true,Some(ChangesIn::Copy));
    f.admitted(&cmp,CompareSlotId::A,"m_compare_a",&f.folder);
    f.admitted(&cmp,CompareSlotId::B,"m_compare_b",&f.folder);
    let root=compare_copies::compare_root(&f.store);
    let copy=compare_copies::make_compare_copy(&f.folder,&cmp.compare_id,CompareSlotId::A,&root,None).unwrap();
    std::fs::write(copy.join("file.txt"),"new\n").unwrap();
    let v=f.counts(&cmp,&f.folder);
    assert_eq!(v,json!({"ok":true,"data":{"columns":{"a":{"files":1,"added":1,"removed":1}}}}));
}

#[test]
fn job220_desk_compare_never_counts_another_project_or_an_unknown_ledger(){
    let f=Fixture::new();let cmp=f.create(true,Some(ChangesIn::Copy));
    f.admitted(&cmp,CompareSlotId::A,"m_compare_a",&f.folder);
    let other=f.root.join("other");std::fs::create_dir_all(&other).unwrap();
    assert_eq!(f.counts(&cmp,&other)["ok"],false);
    std::fs::write(f.store.ledger_dir().unwrap().join("m_compare_a.jsonl"),"bad").unwrap();
    assert_eq!(f.counts(&cmp,&f.folder)["ok"],false);
}

#[test]
fn job220_desk_compare_non_editing_in_place_or_kept_returns_no_count_but_damaged_store_refuses(){
    let f=Fixture::new();
    for cmp in [f.create(false,None),f.create(true,Some(ChangesIn::Folder))] {
        assert_eq!(f.counts(&cmp,&f.folder),json!({"ok":true,"data":{"columns":{}}}));
    }
    let cmp=f.create(true,Some(ChangesIn::Copy));
    f.admitted(&cmp,CompareSlotId::A,"m_compare_a",&f.folder);
    let copy=compare_copies::make_compare_copy(&f.folder,&cmp.compare_id,CompareSlotId::A,&compare_copies::compare_root(&f.store),None).unwrap();
    std::fs::write(copy.join("left-after-keep.txt"),"still here\n").unwrap();
    // A kept comparison whose copy cleanup has not finished does not count
    // the stale copy. It still records Keep as the person's decision.
    CompareStore::from_store(&f.store).unwrap().keep(&cmp.compare_id,CompareSlotId::A,Some(vec![])).unwrap();
    assert_eq!(f.counts(&cmp,&f.folder),json!({"ok":true,"data":{"columns":{}}}));
    std::fs::write(f.store.root().join("compares.json"),"bad").unwrap();
    assert_eq!(f.counts(&cmp,&f.folder)["ok"],false);
}

#[test]
fn job220_desk_compare_in_place_uses_the_current_folder_and_changes_refusal_is_undefined() {
    let f=Fixture::new();
    assert!(matches!(read(&f.store,Some(&f.folder),"compare:changes-refusal",&[]),Ok(DeskValue::Undefined)));
    assert_eq!(read(&f.store,Some(&f.folder),"compare:in-place",&[]).unwrap().to_json_lossy(),false);
    assert!(read(&f.store,None,"compare:in-place",&[]).is_err());
    // Exercise the actual size probe with tiny limits, rather than writing
    // a 300 MB fixture or contacting any repository service.
    std::fs::write(f.folder.join("too-large.txt"),"12345678").unwrap();
    let limits=crate::routine_copy::Limits{files:1,bytes:2};
    assert_eq!(in_place(Some(&f.folder),Some(limits)).unwrap().to_json_lossy(),true);
    assert!(std::process::Command::new("git").args(["init","-q"]).current_dir(&f.folder).status().unwrap().success());
    assert_eq!(in_place(Some(&f.folder),Some(limits)).unwrap().to_json_lossy(),false);
}

#[test]
fn job225_absent_rerun_copy_receipts_distinguish_no_copy_from_unknown_project(){
    let f=Fixture::new();
    let root=compare_copies::compare_root(&f.store);
    let no_copy=f.create(false,None);
    assert!(!root.exists());
    assert_eq!(checked_recovery_copies_absent(&f.store,&no_copy,None),Ok(false));
    let copies=CompareStore::from_store(&f.store).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    for (n,kind,expected) in [(0,Some(ChangesIn::Copy),true),(1,None,false)]{
        let cmp=f.create(true,kind);
        let id=format!("m_absent_{n}");
        let path=root.join(crate::compare::compare_tree_id(&cmp.compare_id,CompareSlotId::A));
        let mut writer=LedgerWriter::create_runtime_with(&f.store,&id,"Question","model","fixture","codex",&[],None,
            &json!({"workspaceId":crate::people::workspace_id(&f.folder),"cwd":path.to_string_lossy()})).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
        let saved=copies.add_turn(&cmp.compare_id,CompareSlotId::A,&id).unwrap();
        assert_eq!(checked_recovery_copies_absent(&f.store,&saved,None),Ok(expected));
    }
}

#[test]
fn job225_absence_probe_refuses_a_present_or_unreadable_directory_entry(){
    let f=Fixture::new();
    let leaf=f.root.join("missing");
    assert!(missing_copy_at(&leaf).is_ok());
    std::fs::write(&leaf,"not a directory").unwrap();
    assert!(missing_copy_at(&leaf).is_err());
    #[cfg(unix)]
    assert!(missing_copy_at(&leaf.join("child")).is_err(),"an unreadable parent is not ENOENT");
    #[cfg(unix)]{
        std::fs::remove_file(&leaf).unwrap();
        std::os::unix::fs::symlink(f.root.join("gone"),&leaf).unwrap();
        assert!(missing_copy_at(&leaf).is_err(),"a dangling symlink is an entry");
    }
}

#[test]
fn job225_git_absence_parser_refuses_malformed_or_incomplete_receipts(){
    let f=Fixture::new();
    let prefix="cmp_fixture-";
    let good=format!("worktree {}\0HEAD fixture\0detached\0\0",f.folder.display());
    assert_eq!(absent_git_worktrees(prefix,&good),Ok(true));
    let live=format!("{good}worktree {}\0HEAD fixture\0detached\0\0",f.folder.join("cmp_fixture-a").display());
    assert_eq!(absent_git_worktrees(prefix,&live),Ok(false));
    for broken in [String::new(),good.trim_end_matches('\0').to_owned(),format!("bogus\0\0"),
        "worktree relative\0\0".into(),format!("worktree {}\0worktree something\0\0",f.folder.display()),
        format!("worktree {}\u{fffd}\0\0",f.folder.display())]{
        assert!(absent_git_worktrees(prefix,&broken).is_err(),"{broken:?} is not a complete worktree receipt");
    }
    assert_eq!(absent_git_branches(prefix,""),Ok(true));
    assert_eq!(absent_git_branches(prefix,"refs/heads/locust/unrelated\n"),Ok(true));
    assert_eq!(absent_git_branches(prefix,"refs/heads/locust/cmp_fixture-a\n"),Ok(false));
    for broken in ["refs/heads/locust/cmp_fixture-a","bogus\n","refs/heads/locust/\u{fffd}\n"]{
        assert!(absent_git_branches(prefix,broken).is_err(),"{broken:?} is not a complete branch receipt");
    }
}

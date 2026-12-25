// Included in phone_section's real paired-relay witnesses. No engine or
// provider is contacted: the comparison and admitted column are local fixtures.
#[test]
fn job220_desk_comparison_reads_reach_the_registered_worker_and_keep_the_browser_read_only(){
    use locust_core::compare::{ChangesIn,CompareRoute,CompareSlotId,CompareStore,CreateCompareInput};
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-read");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    std::fs::write(project.join("before.txt"),"old\n").unwrap();
    let comparisons=CompareStore::from_store(&store).unwrap();
    let compare=comparisons.create(CreateCompareInput{
        teammate_id:None,prompt:"Compare this".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:true,changes_in:Some(ChangesIn::Copy),blind:false,base:None,rerun_of:None,
    }).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_column","Question","a","fixture","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":"accept-edits"})).unwrap();
    writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();drop(writer);
    comparisons.add_turn(&compare.compare_id,CompareSlotId::A,"m_column").unwrap();
    let copy=locust_core::compare_copies::make_compare_copy(&project,&compare.compare_id,CompareSlotId::A,
        &locust_core::compare_copies::compare_root(&store),None).unwrap();
    std::fs::write(copy.join("before.txt"),"new\n").unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    let browser=pair_desk_browser(&mut rt,&relay);
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());mirror_desk(s);});
    let id=&compare.compare_id;
    desk_frame(&relay,&browser,1,json!([
        {"kind":"call","id":"changes","channel":"compare:changes","args":json!([id]).to_string()},
        {"kind":"call","id":"refusal","channel":"compare:changes-refusal","args":"[]"},
        {"kind":"call","id":"place","channel":"compare:in-place","args":"[]"},
        {"kind":"call","id":"keep","channel":"compare:keep","args":json!([id,"a"]).to_string()}
    ]));
    pump_until(&mut rt,"comparison read receipts",|_|["changes","refusal","place","keep"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"changes"),json!({"ok":true,"data":{"columns":{"a":{"files":1,"added":1,"removed":1}}}}));
    assert_eq!(job219_desk_answer(&relay,&browser,"refusal").unwrap()["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"place"),false);
    assert_eq!(job219_desk_answer(&relay,&browser,"keep").unwrap()["refused"],true);
    assert!(!rt.state.elsewhere_cover.covered);
    assert!(comparisons.get(id).unwrap().unwrap().kept.is_none());
    assert_eq!(std::fs::read_to_string(project.join("before.txt")).unwrap(),"old\n");
}

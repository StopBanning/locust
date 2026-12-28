use super::*;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Temp {
    fn make() -> Self {
        let root=std::env::temp_dir().join(format!("locust-desk-team-{}",crate::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        std::fs::create_dir_all(root.join("project")).unwrap();
        Self(root)
    }
    fn store(&self)->Store{Store::with_codex(self.0.join("native"),self.0.join("electron"),vec![]).unwrap()}
}
impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn asked(store:&Store,folder:Option<&Path>,channel:&str,input:Value)->Value {
    match answer(store,folder,channel,&[DeskValue::Json(input)]).unwrap(){DeskValue::Json(v)=>v,_=>panic!("JSON")}
}

#[test]
fn job220_desk_groups_go_through_checked_writers_and_refuse_auto() {
    let tmp=Temp::make();let store=tmp.store();
    assert_eq!(asked(&store,None,"groups:create",json!("A project")),empty());
    let group=groups::load_groups(&store).unwrap().groups[0].clone();
    let id=&group.group_id;
    assert_eq!(asked(&store,None,"groups:rename",json!({"groupId":id,"name":"Changed"})),empty());
    assert_eq!(asked(&store,None,"groups:instructions",json!({"groupId":id,"instructions":"Run the checks."})),empty());
    let route=json!({"runtime":"codex","model":"account-default","mode":"ask"});
    assert_eq!(asked(&store,None,"groups:route",json!({"groupId":id,"route":route})),empty());
    let held=groups::load_groups(&store).unwrap().groups[0].clone();
    assert_eq!(held.name,"Changed");assert_eq!(held.instructions,"Run the checks.");
    assert_eq!(held.route.as_ref().unwrap().mode,"ask");
    let bad=asked(&store,None,"groups:route",json!({"groupId":id,"route":{"runtime":"not-an-agent","model":"account-default","mode":"ask"}}));
    assert_eq!(bad["ok"],false);
    let denied=asked(&store,None,"groups:route",json!({"groupId":id,"route":{"runtime":"codex","model":"account-default","mode":"auto"}}));
    assert_eq!(denied["ok"],false);assert_eq!(groups::load_groups(&store).unwrap().groups[0],held);
    assert_eq!(asked(&store,None,"groups:route",json!({"groupId":id})),empty());
    assert!(groups::load_groups(&store).unwrap().groups[0].route.is_none());
    assert_eq!(asked(&store,None,"groups:remove",json!(id)),empty());
    assert!(groups::load_groups(&store).unwrap().groups.is_empty());
    std::fs::write(store.root().join("groups.json"),"not JSON").unwrap();
    assert_eq!(asked(&store,None,"groups:create",json!("Not now"))["ok"],false);
    assert_eq!(std::fs::read_to_string(store.root().join("groups.json")).unwrap(),"not JSON");
}

#[test]
fn job220_desk_rooms_require_real_roster_and_keep_their_written_receipt() {
    let tmp=Temp::make();let store=tmp.store();
    let input=json!({"name":"A room","teammateIds":["tm_one"]});
    assert_eq!(asked(&store,None,"rooms:create",input.clone())["ok"],false);
    assert!(room_store::list(&store).unwrap().is_empty());
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_one","name":"One"}],"missionOwners":{},"settings":{}})).unwrap();
    let created=asked(&store,None,"rooms:create",input.clone());
    assert_eq!(created["ok"],true,"{created}");
    let id=created["data"]["room"]["roomId"].as_str().unwrap();
    let renamed=asked(&store,None,"rooms:rename",json!({"roomId":id,"name":"Renamed"}));
    assert_eq!(renamed["data"]["room"]["name"],"Renamed");
    assert_eq!(room_store::get(&store,id).unwrap().unwrap().name,"Renamed");
    assert_eq!(asked(&store,None,"rooms:remove",json!(id)),empty());
    std::fs::write(store.root().join("teammates.json"),"unreadable roster").unwrap();
    assert_eq!(asked(&store,None,"rooms:create",input)["ok"],false);
    assert!(room_store::list(&store).unwrap().is_empty());
}

#[test]
fn job220_desk_memory_uses_host_project_and_checked_history() {
    let tmp=Temp::make();let store=tmp.store();let folder=tmp.0.join("project");
    let input=json!({"text":"Review the checks.","scope":"workspace","workspaceId":"untrusted","by":{"name":"not you"}});
    assert_eq!(asked(&store,None,"memory:add",input.clone())["ok"],false);
    let added=asked(&store,Some(&folder),"memory:add",input);
    assert_eq!(added["ok"],true,"{added}");
    let row=&added["data"]["memories"][0];
    assert_eq!(row["workspaceId"],people::workspace_id(&folder));assert_eq!(row["by"]["name"],"you");
    let id=row["memoryId"].as_str().unwrap();
    for _ in 0..2 {
        let disabled=asked(&store,Some(&folder),"memory:update",json!({"memoryId":id,"enabled":false}));
        assert_eq!(disabled["data"]["memories"][0]["enabled"],false);
    }
    let edited=asked(&store,Some(&folder),"memory:update",json!({"memoryId":id,"text":"Check the plan."}));
    assert_eq!(edited["data"]["memories"][0]["text"],"Check the plan.");
    let refused=asked(&store,Some(&folder),"memory:update",json!({"memoryId":id,"text":"Overwrite","enabled":true}));
    assert_eq!(refused["ok"],false);
    let not_kept=asked(&store,Some(&folder),"memory:update",json!({"memoryId":id,"keep":false}));
    assert_eq!(not_kept["ok"],false);
    let removed=asked(&store,Some(&folder),"memory:remove",json!(id));
    assert_eq!(removed["ok"],true);assert!(removed["data"]["memories"].as_array().unwrap().is_empty());
    let restored=asked(&store,Some(&folder),"memory:restore",json!(id));
    assert_eq!(restored["data"]["memories"][0]["memoryId"],id);
    std::fs::write(store.root().join("memories.json"),"not JSON").unwrap();
    assert_eq!(asked(&store,Some(&folder),"memory:remove",json!(id))["ok"],false);
    assert_eq!(std::fs::read_to_string(store.root().join("memories.json")).unwrap(),"not JSON");
}

#[test]
fn job220_desk_approval_rules_reads_public_shape_not_unknown_empty() {
    let tmp=Temp::make();let store=tmp.store();
    store.save_json("approval-rules.json",&json!({"schemaVersion":1,"rules":[{"ruleId":"rule01","kind":"command","effect":"deny","pattern":"git status","createdAt":"2026-01-01T00:00:00Z","uses":2,"private":"not public"}]})).unwrap();
    let read=||match answer(&store,None,"approval-rules:list",&[]).unwrap(){DeskValue::Json(v)=>v,_=>panic!("JSON")};
    assert_eq!(read(),json!({"ok":true,"rules":[{"ruleId":"rule01","kind":"command","effect":"deny","pattern":"git status","createdAt":"2026-01-01T00:00:00Z","uses":2}]}));
    std::fs::write(store.root().join("approval-rules.json"),"not JSON").unwrap();
    assert_eq!(read()["ok"],false);
    assert!(read()["rules"].is_null());
}

#[test]
fn job220_desk_group_assignment_uses_a_recorded_chain_not_an_invented_id() {
    let tmp=Temp::make();let store=tmp.store();
    let group=groups::create_group(&store,"Project").unwrap();
    assert_eq!(asked(&store,None,"groups:assign",json!({"groupId":group.group_id,"missionId":"m_invented"}))["ok"],false);
    assert!(groups::load_groups(&store).unwrap().members.is_empty());
    let _writer=crate::ledger_write::LedgerWriter::create_runtime_with(&store,"m_fixture","Check","model","fixture","codex",&[],None,&json!({"workspaceId":"ws_fixture"})).unwrap();
    assert_eq!(asked(&store,None,"groups:assign",json!({"groupId":group.group_id,"missionId":"m_fixture"})),empty());
    assert_eq!(groups::load_groups(&store).unwrap().members["m_fixture"].group_id,group.group_id);
    assert_eq!(asked(&store,None,"groups:assign",json!({"missionId":"m_fixture"})),empty());
    assert!(!groups::load_groups(&store).unwrap().members.contains_key("m_fixture"));
}

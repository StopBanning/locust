//! Local browser usage and room-board actions. Called from the checked
//! DeskHost request worker; these two channels start no run or process.
use crate::{desk_host::DeskValue, room_store::{self, RoomTaskRequest}, store::Store,
    usage::{self, UsageDay, UsagePay, UsageRange, UsageSummary, UsageTokens}};
use serde_json::{json,Value};

pub const CHANNELS: &[&str] = &["usage:read","rooms:task"];
pub const USAGE_UNREADABLE: &str = "Usage could not be read from the record on this machine.";

fn tokens(t:&UsageTokens)->Value {
    json!({"prompt":t.prompt,"cached":t.cached,"output":t.output,"cacheCounted":t.cache_counted})
}
fn pay(p:&UsagePay)->Value {
    let mut out=json!({"planTurns":p.plan_turns,"freeTurns":p.free_turns});
    if let Some(usd)=p.usd {out["usd"]=json!(usd);}
    if let Some(n)=p.premium_requests {out["premiumRequests"]=json!(n);}
    out
}
fn day(d:&UsageDay)->Value {
    json!({"date":d.date,"turns":d.turns,"tokens":d.tokens})
}
fn summary(s:&UsageSummary)->Value {
    let models=s.models.iter().map(|model|{
        // UsageModel extends UsagePay; it does NOT have a nested pay.
        let mut row=pay(&model.pay);
        row["runtime"]=json!(model.runtime);row["model"]=json!(model.model);
        row["turns"]=json!(model.turns);row["tokens"]=tokens(&model.tokens);
        row
    }).collect::<Vec<_>>();
    let mut out=json!({"range":s.range.as_str(),"today":s.today,"turns":s.turns,"conversations":s.conversations,
        "tokens":tokens(&s.tokens),"models":models,"pay":pay(&s.pay),
        "days":s.days.iter().map(day).collect::<Vec<_>>(),"heatmap":s.heatmap.iter().map(day).collect::<Vec<_>>(),
        "activeDays":s.active_days,"rangeDays":s.range_days,
        "streak":{"current":s.streak_current,"longest":s.streak_longest}});
    if let Some(ref value)=s.since {out["since"]=json!(value);}
    if let Some(ref value)=s.busiest {out["busiest"]=day(value);}
    if let Some(ref value)=s.first_at {out["firstAt"]=json!(value);}
    out
}

/// main/index.ts:7414–7425; shared/usage.ts UsageSummary. The numbers are
/// exactly the existing local Usage aggregation, never live account data.
pub fn usage_read(store:&Store,args:&[DeskValue])->DeskValue {
    let failed=|| DeskValue::Json(json!({"ok":false,"message":USAGE_UNREADABLE}));
    let [DeskValue::Json(range)]=args else {return failed()};
    let Some(range)=range.as_str().and_then(UsageRange::from_str) else {return failed()};
    let Ok(turns)=crate::usage_ledger::usage_turns_with_carried_readable(store) else {return failed()};
    let answer=summary(&usage::usage_summary(&turns,range,chrono::Local::now()));
    DeskValue::Json(json!({"ok":true,"summary":answer}))
}
fn room_failed(why:&str)->DeskValue {
    DeskValue::Json(json!({"ok":false,"error":{"code":"ROOM_REJECTED","message":why}}))
}

/// main/index.ts:7734–7754. Same room_store::update_task used by Room's
/// own controls. The writer holds the shared rooms file lock. No start.
pub fn room_task(store:&Store,args:&[DeskValue])->(DeskValue,bool) {
    let [DeskValue::Json(input)]=args else {return (room_failed("That is not a way to move a task."),false)};
    let op=input["op"].as_str().unwrap_or("");
    if !matches!(op,"add"|"assign"|"done"|"reopen"|"remove") {
        return (room_failed("That is not a way to move a task."),false);
    }
    let Some(room_id)=input["roomId"].as_str().map(str::to_owned) else {
        return (room_failed("That room could not be found."),false);
    };
    let task_id=input["taskId"].as_str().unwrap_or("").to_owned();
    let owner_id=input["ownerId"].as_str().map(str::to_owned);
    let requested=match op {
        "add"=>RoomTaskRequest::Add{room_id,text:input["text"].as_str().unwrap_or("").to_owned(),owner_id},
        "assign"=>RoomTaskRequest::Assign{room_id,task_id,owner_id},
        "done"=>RoomTaskRequest::Done{room_id,task_id},
        "reopen"=>RoomTaskRequest::Reopen{room_id,task_id},
        "remove"=>RoomTaskRequest::Remove{room_id,task_id},
        _=>unreachable!("checked task operation"),
    };
    match room_store::update_task(store,requested) {
        Ok(room)=>(DeskValue::Json(json!({"ok":true,"data":{"room":room_store::room_to_json(&room)}})),true),
        Err(why)=>(room_failed(&crate::secrets::redact_secrets(&why)),false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    struct Temp(PathBuf);
    impl Drop for Temp {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    fn fixture()->(Temp,Store) {
        let tmp=Temp(std::env::temp_dir().join(format!("locust-desk-local-{}",crate::invariants::unique_nanos())));
        std::fs::create_dir_all(tmp.0.join("native")).unwrap();
        std::fs::create_dir_all(tmp.0.join("electron")).unwrap();
        let store=Store::with_codex(tmp.0.join("native"),tmp.0.join("electron"),vec![]).unwrap();
        (tmp,store)
    }
    #[test]
    fn job220_d3_usage_sums_real_records_in_exact_wire_shape_and_refuses_unknown() {
        let(_tmp,store)=fixture();
        let at=chrono::Utc::now().to_rfc3339();
        let ledger=store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let path=ledger.join("m_usage.jsonl");
        let header=json!({"recordType":"mission.created","metadata":{"runtime":"codex","model":"fixture","createdAt":at}});
        std::fs::write(&path,format!("{header}\n")).unwrap();
        let carried=json!({"at":at,"runtime":"claude","model":"carried-fixture","conversation":"carried","inputTokens":8,"cacheReadTokens":2,"outputTokens":3,"usd":1.5});
        let file=store.electron().join(crate::usage_ledger::USAGE_CARRIED_FILE);
        std::fs::write(&file,format!("{carried}\n")).unwrap();
        let asked=[DeskValue::Json(json!("all"))];
        let reply=usage_read(&store,&asked).to_json_lossy();
        assert_eq!(reply["ok"],true);
        let summary=&reply["summary"];
        assert_eq!(summary["range"],"all");
        assert_eq!(summary["turns"],2);
        assert_eq!(summary["conversations"],2);
        assert_eq!(summary["tokens"],json!({"prompt":10,"cached":2,"output":3,"cacheCounted":10}));
        assert_eq!(summary["pay"],json!({"usd":1.5,"planTurns":0,"freeTurns":0}));
        assert!(summary.get("since").is_none());
        assert!(summary["streak"]["current"].is_number());
        let model=summary["models"].as_array().unwrap().iter().find(|row|row["runtime"]=="claude").unwrap();
        assert_eq!(model["usd"],1.5); assert!(model.get("pay").is_none());
        assert!(usage_read(&store,&[DeskValue::Json(json!("wrong"))]).to_json_lossy()["ok"]==false);
        std::fs::write(&path,b"damaged ledger").unwrap();
        assert_eq!(usage_read(&store,&asked).to_json_lossy(),json!({"ok":false,"message":USAGE_UNREADABLE}));
        std::fs::write(&path,format!("{header}\n")).unwrap();
        std::fs::remove_file(&file).unwrap();std::fs::create_dir(&file).unwrap();
        assert_eq!(usage_read(&store,&asked).to_json_lossy(),json!({"ok":false,"message":USAGE_UNREADABLE}));
    }
    #[test]
    fn job220_d3_room_task_uses_real_board_once_and_refuses_damaged_store() {
        let(_tmp,store)=fixture();
        let room=room_store::create(&store,"Fixture", &["t_first".into()]).unwrap();
        let room_id=room.room_id;
        let press=|op:Value|room_task(&store,&[DeskValue::Json(op)]);
        let add=json!({"roomId":room_id,"op":"add","text":"Read a fixture"});
        let (answer,changed)=press(add.clone());assert!(changed);
        let answer=answer.to_json_lossy();
        assert_eq!(answer["ok"],true);
        let task=answer["data"]["room"]["tasks"][0]["taskId"].as_str().unwrap().to_owned();
        assert_eq!(answer["data"]["room"]["tasks"][0]["text"],"Read a fixture");
        let (_,changed)=press(add);assert!(!changed);
        for (op,extra,state) in [("assign",json!("t_first"),"in-hand"),("done",Value::Null,"done"),("reopen",Value::Null,"in-hand")] {
            let(answer,changed)=press(json!({"roomId":room_id,"op":op,"taskId":task,"ownerId":extra}));assert!(changed);
            assert_eq!(answer.to_json_lossy()["data"]["room"]["tasks"][0]["state"],state);
        }
        let(answer,changed)=press(json!({"roomId":room_id,"op":"assign","taskId":task,"ownerId":"t_other"}));assert!(!changed);
        assert_eq!(answer.to_json_lossy()["error"]["code"],"ROOM_REJECTED");
        let (answer,changed)=press(json!({"roomId":room_id,"op":"remove","taskId":task}));assert!(changed);
        assert_eq!(answer.to_json_lossy()["data"]["room"]["tasks"],json!([]));
        assert!(room_store::get(&store,&room_id).unwrap().unwrap().tasks.is_empty());
        let path=store.rooms_json_path().unwrap();std::fs::write(&path,b"damaged").unwrap();
        let(answer,changed)=press(json!({"roomId":room_id,"op":"add","text":"Do not overwrite"}));assert!(!changed);
        assert_eq!(answer.to_json_lossy()["error"]["message"],room_store::UNREADABLE);
        assert_eq!(std::fs::read(path).unwrap(),b"damaged");
    }
}

//! Pinned Electron's actual adapter recordings + normalized edge shapes,
//! replayed through Transcript and the exact thread piece / line builders.
use crate::{ledger::{Item,Metadata,Transcript},steps_fold::{GroupPosition,Piece},steps_line};
use serde_json::{Value,json};
const RECORDED:&str=include_str!("../../parity/recorded/steps.jsonl");

fn line(items:&[Item],finished:bool,workspace:Option<&str>,open:bool)->Value{
    let line=steps_line::steps_line(items,finished,workspace,open);
    let segments=line.segments.iter().map(|s|{
        let mut v=json!({"key":s.key,"text":s.text});
        if s.amber{v["tone"]=json!("amber");}
        v
    }).collect::<Vec<_>>();
    json!({"segments":segments,"shorter":line.shorter,"title":line.title})
}

fn projection(case:&Value)->Vec<Value>{
    let running=case["running"].as_bool().unwrap();
    let workspace=case["workspace"].as_str();
    let mut t=Transcript::default();
    t.metadata=Some(Metadata{mission_id:"mission_fixture".into(),runtime:case["runtime"].as_str().unwrap().into(),
        cwd:workspace.map(str::to_owned),..Default::default()});
    t.apply(case["events"].as_array().unwrap().iter().map(|e|json!({"event":e})).collect());
    assert_eq!(t.running,running,"fixture running state: {}",case["name"]);
    crate::steps_fold::HistoryRows::cold(&t.items,running).pieces().filter_map(|p|{
        let Piece::Steps{group,..}=p else{return None;};
        let held=group.items.iter().map(|&i|t.items[i].clone()).collect::<Vec<_>>();
        Some(json!({"finished":!running,"live":group.position==GroupPosition::Live,"superseded":group.position==GroupPosition::Superseded,
            "count":held.len(),"closed":line(&held,!running,workspace,false),"open":line(&held,!running,workspace,true)}))
    }).collect()
}

#[test]
fn job230_a_every_recorded_electron_steps_group_and_its_words_match(){
    let mut all=vec![];
    let mut count=0;
    for raw in RECORDED.lines(){
        let case:Value=serde_json::from_str(raw).expect("recorded steps case");count+=1;
        let expected=case["groups"].as_array().unwrap().iter().map(|g|json!({
            "finished":g["finished"],"live":g["live"],"superseded":g["superseded"],
            "count":g["details"].as_array().unwrap().len(),"closed":g["closed"],"open":g["open"]
        })).collect::<Vec<_>>();
        let actual=projection(&case);
        if actual!=expected{all.push(format!("{} running={}: Electron {} | Native {}",case["name"],case["running"],json!(expected),json!(actual)));}
    }
    assert!(count>=76,"the complete runtime and edge corpus ran");
    assert!(all.is_empty(),"{} of {count} recorded cases differ:\n{}",all.len(),all.join("\n"));
}

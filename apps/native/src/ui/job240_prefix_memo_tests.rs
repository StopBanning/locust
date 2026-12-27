//! Defensive boundary witnesses. The real ledger classifier cannot currently
//! emit these deferred/registered prefix builders. Mount a genuine Rune
//! prefix memo with each builder result to prove the fail-closed contract
//! independently (rather than deleting a classifier guard too).
use super::*;
use std::cell::Cell;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Proof { Closed, Cold, FirstRegister, FirstStopped, FirstCarry, LaterRegister, LaterStopped, LaterCarry }
struct Fixture {
    memo: crate::view_memo::ViewMemo,
    proof: Proof,
    builds: Cell<usize>,
    round: usize,
}
fn border(user_index:usize)->ColumnBorder {
    ColumnBorder{column_opened:true,time_marker_painted:false,user_index,memory_next:0,memory_current:None}
}
fn proof_view(s:&Fixture,_:&mut rune::Cx<Fixture>)->El{
    let _open=(s.proof!=Proof::Closed).then(||s.memo.open());
    // A second registration can produce the *same* final register value.
    // The prefix guard must detect every registration, not only value/map size.
    if matches!(s.proof,Proof::FirstRegister|Proof::LaterRegister){s.memo.drew_live_register(true);}
    let (root,_,stopped,carry)=s.memo.finished_prefix((17,23),||{
        let before=s.builds.get();s.builds.set(before+1);
        let first=before==0;
        let when=|a,b|s.proof==if first{a}else{b};
        if when(Proof::FirstRegister,Proof::LaterRegister){s.memo.drew_live_register(true);}
        let stopped=when(Proof::FirstStopped,Proof::LaterStopped).then(||text("Stopped receipt is drawn"));
        let carry=when(Proof::FirstCarry,Proof::LaterCarry).then(||text("Carry receipt is drawn"));
        (col().child(text(format!("prefix round {}",s.round))),border(1),stopped,carry)
    });
    root.children(stopped).children(carry)
}
fn drawn_words<S:'static>(rt:&rune::Runtime<S>,words:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some(words))
}
// This lower-level fixture has no images. Compare the entire real
// Rune scene under both a test-disabled memo and the guarded builder.
fn scene<T:'static>(rt:&rune::Runtime<T>)->(String,String,serde_json::Value,Vec<serde_json::Value>){
    (format!("{:?}",rt.elements()),format!("{:?}",rt.instances),rt.accessibility_json(),rt.keyboard_audit())
}
fn prove_never_reused(proof:Proof) {
    let run=|cold|{
        let fixture=Fixture{memo:Default::default(),proof,builds:Cell::new(0),round:0};
        if cold||proof==Proof::Cold{fixture.memo.column_cold.set(true);}
        let mut rt=rune::Runtime::new(fixture,proof_view,(400.,300.),rune::Env::new(true,1.));
        rt.frame(0.016);
        let mut frames=vec![scene(&rt)];
        for round in 1..=4{
            rt.update(|s,_|s.round=round);
            rt.frame(0.016);
            assert!(drawn_words(&rt,&format!("prefix round {round}")),"{proof:?}: actual prefix is rebuilt");
            if proof==Proof::LaterStopped{assert!(drawn_words(&rt,"Stopped receipt is drawn"),"deferred Stop must survive this build");}
            if proof==Proof::LaterCarry{assert!(drawn_words(&rt,"Carry receipt is drawn"),"deferred carry-on must survive this build");}
            frames.push(scene(&rt));
        }
        assert_eq!(rt.state.memo.prefix_hits.get(),0,"{proof:?}: the actual memo did not reuse");
        frames
    };
    assert!(run(true)==run(false),"{proof:?}: guarded and cold actual scenes differ");
}

#[test]
fn job240_prefix_memo_requires_an_open_non_cold_build(){
    for proof in [Proof::Closed,Proof::Cold]{prove_never_reused(proof);}
}
#[test]
fn job240_first_prefix_build_refuses_each_dynamic_receipt(){
    for proof in [Proof::FirstRegister,Proof::FirstStopped,Proof::FirstCarry]{prove_never_reused(proof);}
}
#[test]
fn job240_later_prefix_build_refuses_each_dynamic_receipt_and_draws_it(){
    for proof in [Proof::LaterRegister,Proof::LaterStopped,Proof::LaterCarry]{prove_never_reused(proof);}
}

struct Borders {
    memo: crate::view_memo::ViewMemo,
    second:bool,
}
fn border_view(s:&Borders,_:&mut rune::Cx<Borders>)->El{
    let _opened=s.memo.open();
    let (root,after,_,_)=s.memo.finished_prefix((1,2),||{
        (col().child(text("First prefix")),border(1),None,None)
    });
    let mut out=root.child(text(format!("Cursor {}",after.user_index)));
    if s.second {
        let (root,_,_,_)=s.memo.finished_prefix((3,4),||{
            (col().child(text("Second prefix")),border(9),None,None)
        });
        out=out.child(root);
    }
    out
}
#[test]
fn job240_prefix_border_can_only_authorize_its_exact_version(){
    // Rune may retain a root from an earlier view build while the plain
    // border is for another version (e.g. a second layout aperture). The
    // two are distinct facts; never append tail children with its cursor.
    let run=|cold|{
        let fixture=Borders{memo:Default::default(),second:false};
        fixture.memo.column_cold.set(cold);
        let mut rt=rune::Runtime::new(fixture,border_view,(400.,300.),rune::Env::new(true,1.));
        rt.frame(0.016);
        let mut frames=vec![scene(&rt)];
        rt.update(|s,_|s.second=false);rt.frame(0.016);frames.push(scene(&rt));
        rt.update(|s,_|s.second=true);rt.frame(0.016);
        assert!(drawn_words(&rt,"Second prefix"));frames.push(scene(&rt));
        rt.update(|s,_|s.second=false);rt.frame(0.016);
        assert!(drawn_words(&rt,"First prefix"));
        assert!(drawn_words(&rt,"Cursor 1"),"tail cursor belongs to the first prefix");
        assert!(!drawn_words(&rt,"Cursor 9"),"another version's border cannot travel with a reused root");
        frames.push(scene(&rt));frames
    };
    assert!(run(true)==run(false),"cursor and retained child tree are the same as cold");
}

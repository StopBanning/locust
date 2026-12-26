use super::*;
use rune::{Env, Runtime};

// case: a copy says it leaves the machine's agents alone, instead of a switch that would not
#[test]
fn settings_agent_updates_explain_the_copy_and_hide_its_switch() {
    let drawn = |held| {
        let mut s = State::default();
        s.settings_panel.agents = Some(Vec::new());
        s.agent_updates.decided = true;
        s.agent_updates.read = true;
        s.agent_updates.held_here = held;
        let mut rt = Runtime::new(
            s,
            |s, _| section(s, &Palette::new(true)),
            (1200.0, 1500.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements()
    };
    let copy = drawn(true);
    assert!(copy.iter().any(|el| el.key.as_deref() == Some("agents-held-here")
        && el.text.as_deref().is_some_and(|t| t.starts_with("This copy is not the installed Locust, so it never updates the agents on this machine on its own."))));
    assert!(
        !copy
            .iter()
            .any(|el| el.key.as_deref() == Some("agents-keep-current"))
    );
    let installed = drawn(false);
    assert!(
        installed
            .iter()
            .any(|el| el.key.as_deref() == Some("agents-keep-current"))
    );
    assert!(
        !installed
            .iter()
            .any(|el| el.key.as_deref() == Some("agents-held-here"))
    );
}

#[test]
fn job231_d_agent_update_receipts_keep_the_flat_setting_row() {
    for dark in [true,false] {
        for held in [true,false] {
            let mut s=State::default();
            s.settings_panel.agents=Some(vec![]);
            s.agent_updates.decided=true;s.agent_updates.read=true;s.agent_updates.held_here=held;
            let mut rt=Runtime::new(s,|s,cx|section(s,&Palette::new(cx.system_dark())),(720.0,1200.0),Env::new(dark,1.0));
            rt.frame(0.0);rt.settle_all();rt.frame(1.0);
            let all=rt.elements();
            let get=|key:&str|all.iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
            let row=get(if held{"agents-held-row"}else{"agents-keep-current-row"});
            let words=get(if held{"agents-held-here"}else{"agents-keep-current-note"});
            let look=crate::look::controls::Look::new(dark);
            let frame=get(if held{"agents-held-row-box"}else{"agents-keep-current-row-box"});
            assert!(row.target[3]>=44.0-0.01,"row {:?} frame {:?}",row.target,frame.target);
            assert!((row.target[0]-frame.target[0]-16.0).abs()<0.5);
            assert!((row.target[1]-frame.target[1]-2.0).abs()<0.5);
            assert!((frame.target[3]-row.target[3]-4.0).abs()<0.5);
            assert!(words.target[1]-row.target[1]>=11.0-0.1);
            assert_eq!(words.text_color,Some(look.c("text-primary")));
            if !held {
                let switch=get("agents-keep-current");
                assert!((switch.target[0]-(words.target[0]+words.target[2])-16.0).abs()<0.5);
            }
        }
    }
}

#[test]
fn job231_d_agent_install_refusal_is_a_settings_row() {
    let mut s=State::default();
    s.settings_panel.agents=Some(vec![]);
    s.agents_install.outcome=Some(("codex".into(),Err(locust_core::agent_install::Failure {
        what:"Not installed.".into(),next:"Try again.".into(),restart:false,command:None
    })));
    let mut rt=Runtime::new(s,|s,_|section(s,&Palette::new(true)),(720.0,1200.0),Env::new(true,1.0));
    rt.frame(0.0);
    let all=rt.elements();
    let row=all.iter().find(|e|e.key.as_deref()==Some("agents-refusal-row")).unwrap();
    let words=all.iter().find(|e|e.key.as_deref()==Some("agents-install-refusal")).unwrap();
    let frame=all.iter().find(|e|e.key.as_deref()==Some("agents-refusal-row-box")).unwrap();
    assert!(row.target[3]>=44.0-0.01,"row {:?} frame {:?}",row.target,frame.target);
    assert!((row.target[0]-frame.target[0]-16.0).abs()<0.5);
    assert!((row.target[1]-frame.target[1]-2.0).abs()<0.5);
    assert!((frame.target[3]-row.target[3]-4.0).abs()<0.5);
    assert!(words.target[1]-row.target[1]>=10.9);
    assert_eq!(words.text_color,Some(crate::look::controls::Look::new(true).c("text-primary")));
}

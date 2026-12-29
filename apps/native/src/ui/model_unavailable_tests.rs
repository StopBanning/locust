//! `a-free-model-that-is-down-offers-the-next.test.ts`, drawn: a free model whose provider is down (or refused by
//! OpenCode's service) offers the next free model with the down-provider sentence, and pressing it switches the route
//! and hands the prompt back to the composer.
use super::*;
use rune::{Env, Runtime};
use serde_json::json;

fn drawn_failure(payload: serde_json::Value) -> Runtime<State> {
    let ev = json!({ "type": "run.failed", "payload": payload });
    let mut s = State::default();
    s.models.insert(
        "tm_1".into(),
        vec![engine::Models {
            runtime: "opencode".into(),
            model: None,
            effort: None,
            teammate: None,
            models: vec![
                engine::Model { id: "opencode/glm-5.3-flash-free".into(), name: "GLM 5.3 Flash Free".into(), efforts: vec![] },
                engine::Model { id: "opencode/beam-free".into(), name: "Beam Free".into(), efforts: vec![] },
            ],
        }],
    );
    let mut snap = ledger::Snapshot::default();
    snap.failed = true;
    snap.next_model = locust_core::failure_words::offers_next_model([&ev], false);
    snap.next_model_down = locust_core::failure_words::offers_next_model_down([&ev], false);
    snap.sign_in = locust_core::failure_words::offers_sign_in([&ev], false);
    snap.model_selection_failure = locust_core::model_lists::model_selection_failure(
        "opencode", "opencode/glm-5.3-flash-free", ev["payload"]["message"].as_str().unwrap_or(""));
    snap.turn_metas.push(ledger::Metadata {
        mission_id: "m1".into(),
        prompt: "Check the build status".into(),
        runtime: "opencode".into(),
        model: "opencode/glm-5.3-flash-free".into(),
        ..Default::default()
    });
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate {
            id: "tm_1".into(),
            name: "Codec".into(),
            role: "Engineer".into(),
            runtime: Some("opencode".into()),
            model: Some("opencode/glm-5.3-flash-free".into()),
            account: None,
            busy: false,
            runs_in: "local".into(),
            folder: None,
        },
        conversation: Conversation::default(),
        items: vec![],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: snap,
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = Runtime::new(
        s,
        |s, _| col().w_full().h_full().children(view(s, &Palette::new(true), 800.0)),
        (800.0, 200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

#[test]
fn a_model_refusal_opens_the_picker_and_brings_back_the_failed_prompt() {
    let mut rt = drawn_failure(json!({ "message": "Model not found: opencode/glm-5.3-flash-free" }));
    rt.state.draft.replace_text("Words already in the box.");
    let (x, y) = rt.find("failed-model-picker").expect("a model refusal offers the picker");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm_1"));
    assert_eq!(rt.state.draft.text, "Check the build status\n\nWords already in the box.");
    assert!(rt.state.flight.is_none() && rt.state.picks.is_empty());
}

fn texts(rt: &Runtime<State>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

// case: reads OpenCode's words for a model or endpoint that is unavailable
#[test]
fn a_down_free_model_draws_the_down_sentence_and_switches_to_the_next_free_model() {
    let mut rt = drawn_failure(json!({ "message": "OpenCode stopped: Upstream request failed: Model is unavailable." }));
    let t = texts(&rt);
    assert!(t.contains(locust_core::failure_words::MODEL_DOWN_SENTENCE), "{t}");
    assert!(!t.contains(locust_core::failure_words::AT_ITS_LIMIT_SENTENCE), "{t}");
    assert!(t.contains("Switch to Beam Free"), "{t}");
    let (x, y) = rt.find("next-model-action").expect("no Switch to next free model button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let pick = rt.state.picks.get("tm_1").expect("route did not switch");
    assert_eq!(pick.runtime.as_deref(), Some("opencode"));
    assert_eq!(pick.model, "opencode/beam-free");
    assert_eq!(rt.state.draft.text, "Check the build status");
}

// case: and nothing else: a retirement, a busy server or a plain failure is not it
#[test]
fn a_non_unavailable_failure_does_not_draw_the_down_model_offer() {
    let rt = drawn_failure(json!({ "message": "OpenCode stopped: Model exo-free has been deprecated." }));
    assert!(rt.find("next-model").is_none());
    let rt_limit = drawn_failure(json!({ "message": "OpenCode stopped.", "process": { "stderr": "rate limit exceeded" } }));
    let t = texts(&rt_limit);
    assert!(t.contains(locust_core::failure_words::AT_ITS_LIMIT_SENTENCE), "{t}");
    assert!(!t.contains(locust_core::failure_words::MODEL_DOWN_SENTENCE), "{t}");
}

// Thread.tsx:2136–2139, SignInButton.tsx:51–74,102–112, and shell.css
// 16494–16511,5820–5842. The sign-in action is the runtime's own
// compact neutral button, not the lime 28-point Continue button.
#[test]
fn job236_signed_out_thread_mounts_the_runtimes_own_sign_in_and_hides_it_during_a_run() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=job236_signed_out_window();
    let l=crate::look::controls::Look::new(true);
    let all=rt.elements();
    let sentence=all.iter().find(|e|e.text.as_deref()==Some("Claude Code is signed out. Sign in again, then send your message.")).expect("measured signed-out sentence");
    let find=|key:&str|all.iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
    let note=find("sign-in");
    let column=find("sign-in-column");
    let press=find("sign-in-action");
    let title=all.iter().find(|e|e.text.as_deref()==Some("Sign in")).unwrap();
    assert_eq!((note.border_width,note.border),(2.0,l.c("green-border")));
    assert!((note.rect[0]-column.rect[0]-60.0).abs()<0.75);
    assert!((sentence.rect[0]-note.rect[0]-12.0).abs()<0.75);
    assert_eq!((sentence.text_style.unwrap().size,sentence.text_color),(13.0,Some(l.c("text-muted"))));
    assert!((title.rect[0]-press.rect[0]-13.0).abs()<0.75);
    assert!((press.rect[3]-title.rect[3]-10.0).abs()<0.75);
    assert!((press.rect[1]+press.rect[3]/2.0-sentence.rect[1]-sentence.rect[3]/2.0).abs()<0.75);
    assert_eq!((press.fill,press.border,press.border_width),(l.c("bg-control"),l.c("border-control"),1.0));
    assert_eq!((press.role,press.label.as_deref(),press.help.as_deref()),("button",Some("Sign in"),Some("Opens a window that runs: claude auth login")));
    eprintln!("signed-out note {:?}, sentence {:?}, Sign in {:?}",note.rect,sentence.rect,press.rect);

    // The test-only built-in opener records the command and settles the same
    // mounted SignInButton state without opening a real terminal or account.
    let (x,y)=rt.find("sign-in-action").expect("actual Sign in");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.1);
    assert_eq!(rt.state.agents_signed_in,vec!["claude auth login".to_owned()]);
    assert!(rt.find("sign-in-action").is_none());
    assert!(rt.find("sign-in-action-opened").is_some());
    rt.update(|s,_|s.ledger.as_mut().unwrap().snapshot.running=true);
    rt.frame(0.1);
    assert!(rt.find("sign-in").is_none());
}

#[inline(never)]
fn job236_signed_out_window()->Box<Runtime<State>> {
    let ev=json!({"type":"run.failed","payload":{"kind":"authentication-failed","message":"Made up sign-in refusal"}});
    let snapshot=ledger::Snapshot { failed:true, sign_in:locust_core::failure_words::offers_sign_in([&ev],false),
        tip:"made-up-auth-turn".into(),turn_metas:vec![ledger::Metadata{
            mission_id:"made-up-auth-turn".into(),runtime:"claude".into(),prompt:"Check".into(),..Default::default()
        }],..Default::default() };
    assert!(snapshot.sign_in);
    let mut s=State::default();
    s.ledger=Some(LedgerPane {
        cold_tip:None, header:Teammate{id:"tm_test".into(),name:"Wren".into(),role:"Engineer".into(),runtime:Some("claude".into()),model:None,account:None,busy:false,runs_in:"local".into(),folder:None},
        conversation:Conversation::default(), items:Vec::new(),dir:std::path::PathBuf::new(),worker:None,snapshot,due:f64::INFINITY,loading:false,
        after_tip:None,after_tip_deadline:None,backoff:0.0,
    });
    let mut rt=Box::new(Runtime::with_text(s,|s,_|col().w_full().h_full().children(view(s,&Palette::new(true),752.0)),
        (800.0,240.0),Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.1);
    rt
}

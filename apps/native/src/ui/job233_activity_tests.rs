//! Real Activity drawer rows, not the fold's summary flag. ActivityCard.tsx:567–702,
//! 848–905,1102–1153; shell.css:2105–2108,2127–2140,2332–2376,12377–12392.
use super::*;

fn tool(id: &str, name: &str, summary: &str, status: ledger::Status, mut detail: ledger::ToolDetail) -> ledger::Item {
    detail.id = id.into();
    ledger::Item::Tool { name: name.into(), summary: summary.into(), status, detail: Box::new(detail) }
}

thread_local! { static FIXTURE_ITEMS: std::cell::RefCell<Vec<ledger::Item>> = const { std::cell::RefCell::new(Vec::new()) }; }

fn mount(items: Vec<ledger::Item>) -> Box<rune::Runtime<State>> {
    FIXTURE_ITEMS.with(|held| *held.borrow_mut() = items);
    let s = State::default();
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| {
        FIXTURE_ITEMS.with(|held| col().w_full().child(activity_group(&held.borrow(), &Palette::new(true), s, "steps")))
    }, (820.0, 640.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}
type Fixture = rune::Runtime<State>;
fn keyed(rt: &Fixture, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}
fn word(rt: &Fixture, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("missing words {words}"))
}
fn click(rt: &mut Fixture, key: &str) {
    let r = keyed(rt, key).rect;
    let (x,y) = (r[0]+r[2]/2.0,r[1]+r[3]/2.0);
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.frame(1.0); rt.frame(2.0);
}
fn gap(a: &rune::ElementInfo, b: &rune::ElementInfo) -> f32 {
    b.rect[0] - a.rect[0] - a.rect[2]
}

#[test]
fn job233_helper_result_has_its_own_mono_cell_and_nested_calls_are_flat() {
    let children = vec![tool("child", "bash", "cargo test", ledger::Status::Failed, ledger::ToolDetail { finished: true, ..Default::default() })];
    let helper = tool("helper", "Agent", "Check tests", ledger::Status::Done,
        ledger::ToolDetail {helper: true, helper_type: "review".into(), output: "**Checked**".into(), children, finished: true, ..Default::default()});
    let mut rt = mount(vec![helper]);
    click(&mut rt, "fold/steps/group/helper");
    let heading = keyed(&rt, "fold/steps/helper");
    let path = keyed(&rt, "helper-path/steps/helper");
    let tag = keyed(&rt, "helper-type/steps/helper");
    let result = keyed(&rt, "helper-result/steps/helper");
    assert_eq!(path.text.as_deref(), Some("Check tests"));
    assert_eq!(tag.text.as_deref(), Some("review subagent"));
    assert_eq!(result.text.as_deref(), Some("reported back · Checked"));
    assert_eq!(tag.text_style.unwrap().size, 10.5);
    assert_eq!(path.text_style.unwrap().size, 11.5);
    assert_eq!(result.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));
    assert!((gap(&path,&tag)-12.0).abs() < 0.5);
    assert!((path.rect[0]-heading.rect[0]-8.0-14.0-12.0).abs() < 0.5);
    assert!(!rt.elements().iter().any(|x| x.key.as_deref() == Some("helper-call-result/child")));
    click(&mut rt, "fold/steps/helper");
    let call = keyed(&rt, "helper-call-result/child");
    assert_eq!(call.text.as_deref(), Some("failed"));
    assert_eq!(call.text_color, Some(crate::look::controls::Look::new(true).c("red-text")));
    assert!(!rt.elements().iter().any(|x| x.key.as_deref() == Some("fold/steps/helper/child")));
    let calls = keyed(&rt, "steps/helper/helper-calls");
    assert!((calls.rect[0]-heading.rect[0]-26.0).abs() < 1.5, "nested {calls:?}, heading {heading:?}");
}

#[test]
fn job233_file_row_uses_separate_name_status_counts_and_fixed_controls() {
    let patch = "--- /dev/null\n+++ b/src/new.rs\n@@ -0,0 +1 @@\n+hello\n";
    let item = tool("create", "write_file", "src/new.rs", ledger::Status::Done, ledger::ToolDetail {
        finished: true, patch: Some(locust_core::activity_entries::Patch { text: patch.into(), added:1, removed:0, truncated:false }), ..Default::default() });
    let mut rt=mount(vec![item]);
    click(&mut rt,"fold/steps/group/create");
    let name=word(&rt,"new.rs"); let status=word(&rt,"new");
    assert!((gap(&name,&status)-12.0).abs()<0.5);
    assert_eq!(name.text_style.unwrap().weight,500.0);
    assert_eq!(status.text_style.unwrap().size,13.0);
    let disclosure=keyed(&rt,"fold/steps/create/file/0");
    assert!(disclosure.expanded.is_some());
    assert!(rt.elements().iter().any(|e| e.text.as_deref()==Some("+1")));
}

#[test]
fn job233_empty_thought_is_a_static_duration_in_mixed_steps() {
    let read=tool("read","Read","a.ts",ledger::Status::Done,ledger::ToolDetail { finished:true,..Default::default() });
    let thought=ledger::Item::Thought { id:"thought".into(),text:String::new(),duration_ms:Some(3000) };
    let mut rt=mount(vec![thought,read]);
    click(&mut rt,"fold/steps/group/thought");
    let duration=word(&rt,"Thought for 3s");
    assert_eq!(duration.text_style.unwrap().size,11.5);
    assert_eq!(duration.text_color,Some(crate::look::controls::Look::new(true).c("text-muted")));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref()==Some("fold/steps/thought")));
}

#[test]
fn job233_helper_result_amber_until_background_ends_and_red_on_failure() {
    let helper = |id, status, background_ended: &str, finished| tool(id,"Agent",id,status,ledger::ToolDetail {
        helper:true, background:true, background_ended:background_ended.into(), finished,
        ..Default::default()
    });
    let mut rt=mount(vec![
        helper("running",ledger::Status::Done,"",false),
        helper("stalled",ledger::Status::Running,"",true),
        helper("failed",ledger::Status::Done,"failed",true),
        helper("ended",ledger::Status::Done,"ended",true),
    ]);
    click(&mut rt,"fold/steps/group/running");
    let l=crate::look::controls::Look::new(true);
    for (id,words,ink) in [
        ("running","working in the background","amber-text"),
        ("stalled","did not report","amber-text"),
        ("failed","failed","red-text"),
        ("ended","ended","amber-text")
    ] {
        let item=keyed(&rt,&format!("helper-result/steps/{id}"));
        assert_eq!(item.text.as_deref(),Some(words));
        assert_eq!(item.text_color,Some(l.c(ink)));
    }
}

#[test]
fn job233_sandbox_receipt_is_an_outline_and_unreported_failure_uses_text_red() {
    let failed=tool("failed","write_file","src/lost.rs",ledger::Status::Failed,ledger::ToolDetail {finished:true,..Default::default()});
    let sandbox=tool("sandbox","shell","node --version",ledger::Status::Failed,ledger::ToolDetail {
        finished:true,output:"Failed to create unified exec process: helper_unknown_error: setup refresh had errors".into(),..Default::default()
    });
    let mut rt=mount(vec![failed,sandbox]);
    click(&mut rt,"fold/steps/group/failed");
    let l=crate::look::controls::Look::new(true);
    let failure = word(&rt,"failed");
    assert_eq!(failure.text_color, Some(l.c("red-text")));
    assert_eq!(word(&rt,"Write").text_style.unwrap().size,10.5);
    let badge = keyed(&rt,"steps/sandbox/sandbox");
    let text = word(&rt,"sandbox did not start");
    assert_eq!(badge.fill,rune::Color::TRANSPARENT);
    assert_eq!(text.text_style.unwrap().size,11.5);
    assert!((badge.rect[2]-text.rect[2]-8.0).abs()<0.5);
}

use super::*;

fn session(id: &str) -> ImportableSession {
    ImportableSession { runtime: ImportRuntime::Claude, session_id: id.into(), title: format!("Session {id}"),
        cwd: "/work/app".into(), folder_name: "app".into(), updated_at: "2026-11-29T14:00:00Z".into(),
        bytes: 10, open_now: false, folder_missing: false }
}
fn runtime() -> rune::Runtime<State> {
    let mut s=State::default();
    s.import_dialog.open=true;
    let mut b = session("b");
    b.runtime = ImportRuntime::Codex;
    s.import_dialog.sessions=Some(vec![session("a"),b]);
    let mut rt=rune::Runtime::new(s, |s,_| view(s,&Palette::new(true)), (800.0,700.0),rune::Env::new(true,1.0));
    rt.frame(0.0);rt
}
fn info(rt:&rune::Runtime<State>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}
fn press(rt:&mut rune::Runtime<State>,key:&str) {
    let(x,y)=rt.find(key).unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
}

#[test]
fn the_import_list_shares_one_frame_and_uses_a_neutral_button_and_runtime_mark() {
    // ImportDialog.tsx:102–118; shell.css:22438–22475.
    let rt=runtime();
    let l=Look::new(true);
    assert_eq!(info(&rt,"import-dialog").radius,14.0);
    assert_eq!(info(&rt,"import-dialog").rect[2],640.0);
    assert_eq!(info(&rt,"import-dialog-list").radius,8.0);
    assert_eq!(info(&rt,"import-dialog-list").border_width,1.0);
    assert_eq!(&info(&rt,"import-dialog-mark-0").rect[2..],&[14.0,14.0]);
    let button=info(&rt,"import-session-a");
    assert_eq!(button.rect[3],30.0);
    assert_eq!(button.fill,l.c("bg-control"));
    assert_eq!(info(&rt,"import-dialog-search").rect[3],34.0);
    assert_eq!(info(&rt,"import-dialog-close").rect[3],30.0);
    assert!(rt.elements().iter().any(|element| {
        element.text.as_deref().is_some_and(|line| line.starts_with("Codex CLI · app ·"))
    }), "ImportDialog.tsx:109 uses the full runtime name");
}

#[test]
fn a_missing_folder_reported_after_the_frame_cannot_start_the_old_import() {
    let mut rt=runtime();
    rt.state.import_dialog.sessions.as_mut().unwrap()[0].folder_missing=true;
    press(&mut rt,"import-session-a");
    assert!(rt.state.import_dialog.problem.is_none() && rt.state.import_dialog.importing.is_none());
}

#[test]
fn a_busy_import_disallows_a_press_from_the_last_enabled_frame() {
    let mut rt=runtime();
    rt.state.import_dialog.importing=Some("b".into());
    press(&mut rt,"import-session-a");
    assert_eq!(rt.state.import_dialog.importing.as_deref(),Some("b"));
    assert!(rt.state.import_dialog.problem.is_none());
}

#[test]
fn an_old_button_cannot_import_from_a_reopened_dialog() {
    let mut rt=runtime();
    rt.state.import_dialog.generation+=1;
    press(&mut rt,"import-session-a");
    assert!(rt.state.import_dialog.problem.is_none());
}
#[test]
fn import_refusal_is_amber_and_close_runs_the_real_handler() {
    let mut rt=runtime();
    // Without a native store the live handler refuses, rather than writing to a real account.
    press(&mut rt,"import-session-a");
    let refusal=info(&rt,"import-dialog-problem");
    assert_eq!(refusal.text.as_deref(),Some("It could not be brought in."));
    assert_eq!(refusal.role,"alert");
    assert_eq!(refusal.text_color,Some(Look::new(true).c("amber")));
    press(&mut rt,"import-dialog-x");
    assert!(!rt.state.import_dialog.open);
}

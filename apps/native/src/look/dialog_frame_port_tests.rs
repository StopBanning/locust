use super::*;
#[derive(Default)]
struct Probe(bool);

fn draw(s: &Probe, _: &mut rune::Cx<Probe>) -> El {
    let l=Look::new(true);
    row().w_full().h_full().center().child(dialog(&l,"A dialog",Some(text("A subtitle")),
        col().w_full().child(text("Body").key("probe-body")),
        row().w_full().child(text("Foot").key("probe-foot")),
        |close| close.key("probe-close").on_press(|s:&mut Probe|s.0=true))
        .key("probe-dialog").label(if s.0 {"Closed"} else {"A dialog"}))
}

fn runtime(w:f32) -> rune::Runtime<Probe> {
    let mut rt=rune::Runtime::new(Probe::default(),draw,(w,600.0),rune::Env::new(true,1.0));
    rt.frame(0.0);rt
}

fn info(rt:&rune::Runtime<Probe>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}

#[test]
fn the_shared_dialog_uses_the_electron_card_and_head_metrics() {
    // shell.css:10705–10753, no Electron test for the shared frame's box.
    let rt=runtime(800.0);let dialog=info(&rt,"probe-dialog");
    assert_eq!(dialog.rect[2],560.0);
    assert_eq!(dialog.radius,14.0);
    assert_eq!(dialog.fill,Look::new(true).c("bg-raised-2"));
    assert_eq!(dialog.border,Look::new(true).c("dialog-edge"));
    assert_eq!(info(&rt,"dialog-head").rect[3],56.0);
    assert_eq!(&info(&rt,"probe-close").rect[2..],&[28.0,28.0]);
    assert_eq!(info(&rt,"dialog-title").text_color,Some(Look::new(true).c("text-name")));
    assert_eq!(info(&runtime(320.0),"probe-dialog").rect[2],288.0);
}

#[test]
fn the_body_and_foot_keep_their_electron_padding_and_different_surfaces() {
    // shell.css:10785–10795,11262–11270.
    let rt=runtime(800.0);
    assert_eq!(info(&rt,"probe-body").rect[0]-info(&rt,"dialog-body").rect[0],18.0);
    assert_eq!(info(&rt,"probe-foot").rect[0]-info(&rt,"dialog-foot").rect[0],20.0);
    assert_eq!(info(&rt,"dialog-foot").fill,Look::new(true).c("bg-raised"));
}
#[test]
fn the_frame_close_uses_the_live_callers_handler() {
    let mut rt=runtime(800.0);let (x,y)=rt.find("probe-close").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
    assert!(rt.state.0);
}


#[test]
fn a_constrained_dialog_scrolls_the_body_without_moving_its_footer() {
    // shell.css:10785–10795; only the body's scroll offset changes.
    let mut rt = rune::Runtime::new(Probe::default(), |_,_| {
        let l=Look::new(true);
        let body=col().w_full().children((0..24).map(|i|text(format!("Row {i}")).h(24.0).key(format!("long-row-{i}"))));
        row().w_full().h_full().center().child(dialog(&l,"Long dialog",None,body,
            row().w_full().child(text("Foot").key("probe-foot")),|close|close).max_h(180.0))
    },(700.0,220.0),rune::Env::new(true,1.0));
    rt.frame(0.0);
    let head=info(&rt,"dialog-head").rect;
    let foot=info(&rt,"probe-foot").rect;
    let first=info(&rt,"long-row-0").rect;
    rt.update(|_,tx|tx.scroll_to_instant("dialog-body",0.0,48.0));
    rt.frame(0.0);
    assert_eq!(info(&rt,"dialog-head").rect,head);
    assert_eq!(info(&rt,"probe-foot").rect,foot);
    assert!(info(&rt,"long-row-0").rect[1]<first[1],"only the body scrolls");
}

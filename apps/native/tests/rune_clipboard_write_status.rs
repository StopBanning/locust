//! A writing app can distinguish its own successful copy from a board that already held the text.
use rune::{Env, Runtime, col};

#[test]
fn a_tracked_write_reports_the_write_result_not_the_previous_clipboard_contents() {
    for refused in [false, true] {
        let board = rune::clipboard::memory();
        board.set_text("ordinary text");
        board.fail_writes(refused.then_some("clipboard write refused"));
        let mut rt = Runtime::new(None::<bool>, |_, _| col(), (800.0, 600.0), Env::new(true, 1.0));
        rt.use_clipboard(&board);
        rt.update(|_, tx| {
            tx.copy_with_status("ordinary text", |s: &mut Option<bool>, ok, _| *s = Some(ok));
        });
        rt.frame(0.0);
        rt.frame(0.0);
        assert_eq!(rt.state, Some(!refused));
        assert_eq!(board.text().as_deref().map(String::as_str), Some("ordinary text"));
    }
}

#[test]
fn a_tracked_write_replaced_before_dispatch_does_not_claim_success() {
    let board = rune::clipboard::memory();
    let mut rt = Runtime::new(None::<bool>, |_, _| col(), (800.0, 600.0), Env::new(true, 1.0));
    rt.use_clipboard(&board);
    rt.update(|_, tx| {
        tx.copy_with_status("first", |s: &mut Option<bool>, ok, _| *s = Some(ok));
        tx.copy("replacement");
    });
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(rt.state, Some(false));
    assert_eq!(board.text().as_deref().map(String::as_str), Some("replacement"));
}

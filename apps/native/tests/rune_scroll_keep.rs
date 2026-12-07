//! Scrolls sent from the same press to different panes are independent.
use rune::{Cx, El, Env, Runtime, ScrollSpec, col, el, row};

fn panes(removed: &bool, _: &mut Cx<bool>) -> El {
    let mut content = col().w_full().child(el().size(100.0, 60.0));
    if !removed { content = content.child(el().key("earlier").size(100.0, 60.0)); }
    row()
        .child(col().key("list").size(100.0, 100.0).scroll(ScrollSpec { stick_bottom: false })
            .child(content.child(el().key("pressed-row").size(100.0, 40.0))
                .child(el().key("later").size(100.0, 400.0))))
        .child(col().key("thread").size(100.0, 100.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().child(el().size(100.0, 400.0)).child(el().key("end").size(100.0, 40.0))))
}

fn rect(rt: &Runtime<bool>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap().rect
}

// case: M11: landing the conversation at its end does not cancel the sidebar's anchor.
#[test]
fn a_bottom_request_only_releases_a_keep_in_its_own_pane() {
    for destination in ["thread", "list"] {
        let mut rt = Runtime::new(false, panes, (200.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|_, tx| tx.scroll_to_instant("list", 0.0, 90.0));
        rt.frame(0.0);
        let before = rect(&rt, "pressed-row");
        assert_eq!(before[1], 30.0, "the pressed row was already visible");
        rt.update(|removed, tx| {
            *removed = true;
            tx.keep_on_screen("pressed-row");
            tx.scroll_to_bottom(destination);
        });
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
            if destination == "thread" {
                assert_eq!(rect(&rt, "pressed-row"), before, "an unrelated bottom request must not move the row");
            }
        }
        if destination == "thread" {
            let r = rect(&rt, "end");
            assert_eq!(r[1] + r[3], 100.0);
        } else {
            let r = rect(&rt, "later");
            assert_eq!(r[1] + r[3], 100.0);
        }
        assert!(!rt.frame(1.0 / 60.0), "both panes are quiet");
    }
}

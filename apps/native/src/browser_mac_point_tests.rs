//! Which scripts pointing runs in a page, seen from a made-up one: the last half of Electron's "the picker request goes
//! through main only" (a-part-of-the-browser-can-be-pointed-at.test.ts:89-95); the first half, with its case line, is
//! core's `browser_point_parity_tests.rs`. Needs no web view.
use super::*;
use locust_core::browser_point::{BROWSER_PICKER_SCRIPT, BROWSER_POINT_PROBE, PointAnswer, Rect};
use serde_json::{Value, json};

/// Electron's `pageFor` (:41-65): it keeps every script it is asked to run, and photographs four bytes.
#[derive(Clone)]
struct Page {
    probe: Value,
    picked: Value,
    ran: Rc<RefCell<Vec<String>>>,
    pictured: Rc<RefCell<Vec<Rect>>>,
    took_keyboard: Rc<std::cell::Cell<bool>>,
}

impl PointView for Page {
    fn take_keyboard(&self) { self.took_keyboard.set(true); }
    fn address(&self) -> Option<String> {
        Some("http://127.0.0.1:9786/".into())
    }

    fn callAsyncJavaScript(&self, body: &str, _: MainThreadMarker, done: impl Fn(Result<Option<Value>, ()>) + 'static) {
        assert!(self.took_keyboard.get(), "the view takes the keyboard before probing the picker");
        self.ran.borrow_mut().push(body.to_owned());
        done(if body.contains(BROWSER_PICKER_SCRIPT) {
            Ok(Some(self.picked.clone()))
        } else if body.contains(BROWSER_POINT_PROBE) {
            Ok(Some(self.probe.clone()))
        } else {
            Err(())
        });
    }

    fn photograph(&self, rect: Rect, _: MainThreadMarker, done: impl Fn(Option<Vec<u8>>) + 'static) {
        self.pictured.borrow_mut().push(rect);
        done(Some(vec![1, 2, 3, 4]));
    }
}

fn pointed(probe: Value, picked: Value) -> (Page, PointAnswer) {
    let page = Page { probe, picked, ran: Rc::default(), pictured: Rc::default(), took_keyboard: Rc::default() };
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    // SAFETY: the marker only says which thread this is, to the web view's calls; this page makes none of them.
    point(&page, reply, unsafe { MainThreadMarker::new_unchecked() });
    let answer = answer.try_recv().expect("the page answered");
    (page, answer)
}

#[test]
fn pointing_runs_only_locusts_own_scripts_in_the_page() {
    // Each is one of the fixed scripts, whole, with nothing round it but what hands its answer back.
    let fixed = [
        format!("return JSON.stringify({BROWSER_POINT_PROBE})"),
        format!("return {BROWSER_PICKER_SCRIPT}.then(function (picked) {{ return JSON.stringify(picked === undefined ? null : picked) }})"),
    ];
    let picked = json!({
        "selector": "button#save", "html": "<button id=\"save\">Save</button>", "htmlLength": 31,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600},
        "styles": {"display": "flex"}
    });
    let (page, answer) = pointed(json!(true), picked);
    assert_eq!(*page.ran.borrow(), fixed);
    let PointAnswer::Picked { point, png } = answer else { panic!("{answer:?}") };
    assert_eq!(point.selector(), "button#save");
    assert_eq!(png, Some(vec![1, 2, 3, 4]));
    assert_eq!(page.pictured.borrow().len(), 1);

    // A page that does not answer the probe is asked nothing more, and is not photographed.
    let (page, answer) = pointed(json!(false), Value::Null);
    assert_eq!(*page.ran.borrow(), fixed[..1]);
    assert!(matches!(answer, PointAnswer::Refused { blocked: true, .. }), "{answer:?}");
    assert!(page.pictured.borrow().is_empty());
}

//! The last step of a quit asked for by Restart and install (Electron main/index.ts:11561-11613). The presses that ask
//! for it are in update_banner_tests.rs and settings_update_actions_tests.rs.
use super::*;
use std::sync::Arc;

fn told() -> (Arc<Mutex<Vec<&'static str>>>, impl Fn(&'static str) -> Finaliser) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let told_in = Arc::clone(&told);
    (told, move |what| {
        let told = Arc::clone(&told_in);
        Box::new(move || told.lock().unwrap().push(what))
    })
}

#[test]
fn the_install_waits_for_the_quit_to_finish_and_is_done_once() {
    let (order, step) = told();
    let last = LastStep::new();
    last.hold(Some(step("install")));
    assert!(order.lock().unwrap().is_empty(), "nothing is installed while the app is still open");
    assert_eq!(last.end(step("waited"), || None), Ok(()));
    assert_eq!(*order.lock().unwrap(), ["waited", "install"]);
    assert_eq!(last.end(|| (), || None), Ok(()));
    assert_eq!(order.lock().unwrap().len(), 2, "once");
}

#[test]
fn a_quit_nobody_asked_for_an_install_with_only_waits() {
    let (order, step) = told();
    assert_eq!(LastStep::new().end(step("waited"), || None), Ok(()));
    assert_eq!(*order.lock().unwrap(), ["waited"]);
}

#[test]
fn a_quit_that_could_not_write_its_checkpoint_installs_nothing_and_says_why() {
    let (order, step) = told();
    let last = LastStep::new();
    last.hold(Some(step("install")));
    assert_eq!(last.end(step("waited"), || Some("The disk is full.".into())), Err("The disk is full.".to_owned()));
    assert_eq!(*order.lock().unwrap(), ["waited"]);
}

/// `main` ends in it, after the window has gone and the door is closed: nothing of the quit is left to do when the
/// installer starts, since that ends the process.
#[test]
fn main_does_it_last() {
    let source = include_str!("../main.rs");
    let body = &source[source.find("\nfn main() {").expect("main")..];
    let body = &body[..body.find("\n}\n").expect("main ends")];
    let at = |what: &str| {
        assert_eq!(body.matches(what).count(), 1, "{what}");
        body.find(what).unwrap()
    };
    let end = at("quit_to_install::LAST_STEP.end(");
    assert!(at("app.run();") < at("door.dispose();") && at("door.dispose();") < end);
    let after = body[end..].split_once("{").expect("its failure").1;
    assert!(after.contains("std::process::exit(1);") && !after.contains("locust_core::") && !after.contains("dispose"), "{after}");
}

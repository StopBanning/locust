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

#[test]
fn job247_a_failed_flush_does_not_leave_an_installer_for_a_later_quit() {
    let (order,step)=told();
    let last=LastStep::new();
    last.hold(Some(step("unsafe install")));
    assert!(last.end(||{},||Some("Could not save.".into())).is_err());
    assert!(last.end(step("ordinary quit"),||None).is_ok());
    assert_eq!(*order.lock().unwrap(),["ordinary quit"]);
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

/// The service the window builds only holds the install for that end, and is given the file the lane is kept in. Read from
/// the source: the service runs its request only with a feed and a downloaded version.
#[test]
fn the_windows_own_service_holds_the_install_and_reads_the_saved_lane() {
    let source = include_str!("settings_panel.rs");
    let body = &source[source.find("\nfn build_update_service(").expect("the service")..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    assert!(body.contains("std::sync::Arc::new(|then| crate::quit_to_install::LAST_STEP.hold(then)),"), "{body}");
    assert!(!body.contains("then()"), "{body}");
    assert!(body.contains("let lane_file = settings_updates_job::lane_file(s.data.as_ref());"), "{body}");
    assert!(body.contains("            feed,\n            lane_file.as_deref(),\n"), "{body}");
}

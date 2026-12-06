use rune::{Latest, Waker};
use std::sync::{Arc, mpsc};

#[test]
fn background_sibling_wakes_the_same_window_without_replacing_the_parent_answer() {
    let (wake_tx, wake_rx) = mpsc::channel();
    let wake: Waker = Arc::new(move || { let _ = wake_tx.send(()); });
    let parent = Latest::<String>::new(wake);
    let child = parent.sibling::<u32>();
    let (release_tx, release_rx) = mpsc::channel();
    parent.request(release_rx, |release| {
        release.recv().unwrap();
        "parent".into()
    });
    child.request(42_u32, |value| value);
    wake_rx.recv().unwrap();
    assert_eq!(child.take(), Some(42));
    assert!(parent.is_pending());
    assert_eq!(parent.take(), None);

    release_tx.send(()).unwrap();
    wake_rx.recv().unwrap();
    assert_eq!(parent.take().as_deref(), Some("parent"));
    assert_eq!(child.take(), None);
}

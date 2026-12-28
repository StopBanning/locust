//! The threads that carry a call's sound have twenty milliseconds for each piece of it. On a computer busy with
//! builds they wait their turn behind them, and the other person is heard in pieces.

/// Asks the system to run the calling thread ahead of ordinary work, for as long as the thread lives. Asked where a
/// Mac takes it; elsewhere the thread stays as it was. A refusal changes nothing: the call goes on.
pub fn thread_comes_first() {
    #[cfg(target_os = "macos")]
    // SAFETY: it takes two plain numbers and changes only the thread that calls it.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn a_thread_that_carries_sound_runs_ahead_of_ordinary_ones_and_only_that_thread() {
        unsafe extern "C" { fn qos_class_self() -> u32; }
        let class = || unsafe { qos_class_self() };
        let first = libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE as u32;
        std::thread::spawn(move || {
            assert_ne!(class(), first);
            super::thread_comes_first();
            assert_eq!(class(), first);
            std::thread::spawn(move || assert_ne!(class(), first)).join().unwrap();
        }).join().unwrap();
    }
}

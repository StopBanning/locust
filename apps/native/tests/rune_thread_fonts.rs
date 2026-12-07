//! `rune/thread-fonts` (on with the window's `tooling` feature, so in every test build): a thread that made its own
//! window measures text in that window's families, whatever windows on other threads switch to meanwhile. Without it,
//! one test's window changed what another test measured (7 Dec: the Mac CI job's model chip test drew "· High" at 37pt
//! and measured it at 38pt+ while another thread's window switched families).
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn window(sans: &str, mono: &str) -> rune::Runtime<()> {
    let mut rt = rune::Runtime::new((), |_, _| rune::col(), (200.0, 100.0), rune::Env::new(true, 1.0));
    rt.set_font_families(sans, mono);
    rt.frame(0.0);
    rt
}

#[test]
fn another_threads_window_switching_families_never_moves_what_this_thread_measures() {
    let style = rune::TextStyle::new(13.0, 400.0);
    let _mine = window("Helvetica", "Menlo");
    let before = rune::text::advance("Mystic Nova Workshop · High", style);
    let stop = Arc::new(AtomicBool::new(false));
    let other = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut flip = false;
            while !stop.load(Ordering::Relaxed) {
                flip = !flip;
                let _theirs = if flip { window("Courier", "Courier") } else { window("Times", "Courier") };
            }
        })
    };
    for _ in 0..400 {
        let now = rune::text::advance("Mystic Nova Workshop · High", style);
        assert_eq!(now, before, "another thread's window moved this thread's measure");
    }
    stop.store(true, Ordering::Relaxed);
    other.join().unwrap();
}

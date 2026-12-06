use super::*;

#[test]
fn the_suggested_tasks_scene_shows_the_same_three_ready_agents_as_electron() {
    // electron-refs.mjs's thread-next uses the three installed runtimes of READY.
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
                let mut state = State::default();
                thread_next_scene(&mut state);
                state.appearance = Some(dark);
                state.browser.initialized = true;
                let _families = rune::text::with_families("Figtree", "Geist Mono");
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = rune::Runtime::with_text(state, crate::view, size, rune::Env::new(dark, 1.0), fonts);
                rt.frame(0.0);
                rt.frame(0.6);
                let words = rt.elements().into_iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-ready-words"))
                    .expect("the sidebar footer draws the agent count");
                assert_eq!(words.text.as_deref(), Some("3 agents ready"), "{size:?}, {dark}, {smoothing:?}");
            }
        }
    }
}

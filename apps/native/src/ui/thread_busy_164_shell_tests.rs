use super::*;

fn words(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting &&
        el.key.as_deref().is_some_and(|actual| actual == key || actual.ends_with(key)))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("not drawn: {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..8 { rt.frame(0.033); }
}

fn gap(a: &rune::ElementInfo, b: &rune::ElementInfo) -> f32 {
    b.rect[0] - a.rect[0] - a.rect[2]
}

// case: ActivityCard.tsx:771–818 and shell.css:2127–2140,2229–2242,2380–2387.
// Draw and press the two-command disclosure in the same saved Codex turn as Electron.
#[test]
fn a_busy_codex_thread_keeps_the_command_and_badge_together_and_the_time_at_the_end() {
    for dark in [true, false] {
        let mut s = State::default();
        crate::scenes::thread_busy_164_scene::dark(&mut s);
        s.appearance = Some(dark);
        let mut rt = Box::new(rune::Runtime::with_text(
            s, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
        ));
        for _ in 0..4 { rt.frame(0.016); }
        rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
        rt.frame(0.016);
        let key = rt.elements().into_iter().find(|el| !el.exiting &&
            el.label.as_deref() == Some("Ran 2 commands") && el.role == "button")
            .and_then(|el| el.key).expect("Job164 Codex command disclosure");
        rt.update(|_, tx| tx.scroll_into_view_in("messages", key.clone()));
        for _ in 0..8 { rt.frame(0.033); }
        press(&mut rt, &key);
        let l = crate::look::controls::Look::new(dark);
        for command in ["pwd", "git-status"] {
            let mark = words(&rt, &format!(":{command}/command-terminal"));
            let title = words(&rt, &format!(":{command}/command"));
            let badge = words(&rt, &format!(":{command}/badge"));
            let timing = words(&rt, &format!(":{command}/took"));
            let row_key = title.key.as_deref().unwrap().strip_suffix("/command").unwrap();
            let open = rt.elements().into_iter().find(|e|
                !e.exiting && e.role == "button" && e.key.as_deref() == Some(row_key)
            ).expect("the command's own disclosure, not the containing fold");
            let px = l.t.px("space-5");
            let near = |a: f32, b: f32| (a - b).abs() < 0.5;
            assert_eq!(mark.rect[2], 14.0, "ActivityCard.tsx:772 terminal size");
            assert!(near(mark.rect[0] - open.rect[0], l.t.px("space-4")), "row padding: {mark:?} {open:?}");
            assert!(near(gap(&mark, &title), px));
            assert!(near(gap(&title, &badge), px), "badge remains near the command");
            assert_eq!(timing.text.as_deref(), Some("1s"));
            assert_eq!(timing.text_color, Some(l.c("text-muted")));
            assert!(gap(&badge, &timing) > px * 4.0, "only the time claims the remainder");
            assert_eq!(open.expanded, Some(false));
            assert!(open.focusable);
        }
        let title = words(&rt, ":pwd/command");
        let key = title.key.as_deref().unwrap().strip_suffix("/command").unwrap();
        press(&mut rt, key);
        assert!(rt.elements().iter().any(|item| item.text.as_deref() == Some("/work/review-fixture")),
            "the real command row opens its recorded output");
    }
}

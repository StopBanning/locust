use super::*;

const ALL: [Screen; 11] = [
    Screen::Thinking, Screen::Command, Screen::Edit, Screen::Read, Screen::Web, Screen::Tool, Screen::Team, Screen::Packing, Screen::Asking, Screen::Stuck, Screen::Done,
];

#[test]
fn every_picture_stays_on_the_screen() {
    for screen in ALL {
        for step in 0..200 {
            for px in picture(screen, step * STEP_MS, 3) {
                assert!(px.x >= 0 && px.y >= 0 && px.w > 0 && px.h > 0 && px.x + px.w <= WIDTH && px.y + px.h <= HEIGHT, "{screen:?} at step {step}: {px:?}");
            }
        }
    }
}

#[test]
fn no_two_screens_look_alike() {
    for (i, a) in ALL.iter().enumerate() {
        for b in &ALL[i + 1..] {
            for step in 0..60 {
                let t = step * STEP_MS;
                assert_ne!(picture(*a, t, 3), picture(*b, t, 3), "{a:?} and {b:?} at step {step}");
                assert_ne!(lines(*a, t, 3), lines(*b, t, 3), "{a:?} and {b:?} in characters at step {step}");
            }
        }
    }
}

#[test]
fn a_screen_is_the_same_for_as_long_as_it_says_it_holds() {
    for screen in ALL {
        let mut t = 0;
        while t < 8_000 {
            let Some(holds) = holds_ms(screen, t) else {
                assert_eq!(picture(screen, t, 3), picture(screen, t + 60_000, 3), "{screen:?} holds for good");
                break;
            };
            assert!(holds > 0, "{screen:?} at {t}");
            assert_eq!((picture(screen, t, 3), lines(screen, t, 3)), (picture(screen, t + holds - 1, 3), lines(screen, t + holds - 1, 3)), "{screen:?} at {t}");
            t += holds;
        }
    }
}

#[test]
fn work_moves_and_a_stuck_screen_does_not() {
    for screen in ALL {
        let moved = (0..60).any(|step| picture(screen, step * STEP_MS, 3) != picture(screen, 0, 3));
        assert_eq!(moved, screen != Screen::Stuck, "{screen:?}");
    }
}

#[test]
fn every_line_is_plain_text_of_one_width() {
    for screen in ALL {
        for step in 0..60 {
            for line in lines(screen, step * STEP_MS, 5) {
                assert!(line.is_ascii() && line.len() == COLUMNS, "{screen:?}: {line:?}");
            }
        }
    }
}

#[test]
fn the_team_screen_has_a_bar_for_each_helper_up_to_five() {
    let bars = |helpers| picture(Screen::Team, 0, helpers).iter().filter(|px| px.w == 2 && px.h == 2).count();
    assert_eq!([bars(1), bars(3), bars(5), bars(12)], [1, 3, 5, 5]);
}

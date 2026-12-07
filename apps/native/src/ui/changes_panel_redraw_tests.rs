use super::*;
use locust_core::walkthrough::{Walkthrough, WalkthroughFile};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn drawn(s: State, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, cx| view(s, &Palette::new(cx.system_dark())),
        (900.0, 600.0), Env::new(dark, 1.0));
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn rendered(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("can't press {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn scene_state() -> State {
    let mut s = State::default();
    scene(&mut s);
    s.browser.initialized = true;
    s
}

fn recorded() -> State {
    let mut s = scene_state();
    // The worker can fail harmlessly after a real press: no repo, process or provider is opened.
    s.changes.folder = PathBuf::from("/no-such-locust-changes-walk-fixture");
    let selected = s.teammates[s.selected].id.clone();
    s.conversations.get_mut(&selected).unwrap().conversation_id = Some("recorded-turn".into());
    s
}

// case: ChangesPanel.tsx:131–136 and App.tsx:11371–11378 — one recorded conversation and a readable file are required.
#[test]
fn walk_button_waits_for_a_recorded_conversation_and_a_read_file() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            assert!(drawn(scene_state(), dark, smoothing).find("changes-walk").is_none());
            let mut s = recorded();
            s.changes.diff.as_mut().unwrap().as_mut().unwrap().files.clear();
            assert!(drawn(s, dark, smoothing).find("changes-walk").is_none());
            let mut rt = drawn(recorded(), dark, smoothing);
            let l = crate::look::controls::Look::new(dark);
            let walk = rendered(&rt, "changes-walk");
            assert!(walk.focusable, "the corresponding HTML button is tabbable");
            assert_eq!(walk.border, l.c("border-control"));
            assert_eq!(walk.border_width, 1.0);
            press(&mut rt, "changes-walk");
            assert!(matches!(rt.state.changes.walk, Some(Walk::Asking)));
        }
    }
}

// case: ChangesPanel.tsx:131–133 — a button from before the conversation was replaced cannot launch a walk for the new one.
#[test]
fn the_old_walk_press_leaves_the_replacement_conversation_alone() {
    let mut rt = drawn(recorded(), true, FontSmoothing::Off);
    let selected = rt.state.teammates[rt.state.selected].id.clone();
    rt.state.conversations.get_mut(&selected).unwrap().conversation_id = Some("replacement".into());
    press(&mut rt, "changes-walk");
    assert!(rt.state.changes.walk.is_none());
}

// case: shell.css:8093–8126 and ChangesPanel.tsx:216–233 — all three phases use the same inset and edge.
#[test]
fn asking_refusal_and_summary_live_in_the_same_walkthrough_card() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let l = crate::look::controls::Look::new(dark);
            for (walk, words) in [
                (Walk::Asking, "changes-walk-said"),
                (Walk::Failed("Could not ask.".into()), "changes-walk-said"),
                (Walk::Shown(Walkthrough { summary: "The total now adds each line.".into(), files: vec![] }),
                    "changes-walk-summary"),
            ] {
                let mut s = recorded();
                s.changes.walk = Some(walk);
                let rt = drawn(s, dark, smoothing);
                let card = rendered(&rt, "changes-walkthrough");
                let diff = rendered(&rt, "changes-diffs");
                let words = rendered(&rt, words);
                assert_eq!(card.rect[0] - diff.rect[0], 12.0, "the card has a 12pt outer margin");
                assert_eq!(card.fill, l.c("bg-raised"));
                assert_eq!(card.border, l.c("border-card"));
                assert_eq!(card.radius, l.t.px("radius-card"));
                assert_eq!(words.rect[0] - card.rect[0], 15.0, "14pt padding inside the 1pt edge");
            }
        }
    }
}

// case: shell.css:25929,25946–25953 — the walkthrough title is a sentence-case UI label, not mono capitals.
#[test]
fn walkthrough_title_uses_the_later_group_heading_rule() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = CSS.rsplit_once(".lc-changes__walkwho,").unwrap().1.split_once('}').unwrap().0;
    for value in ["font-family: var(--lc-font-ui)", "font-size: 12px", "font-weight: 600",
        "letter-spacing: 0", "text-transform: none", "color: var(--lc-text-secondary)"]
    {
        assert!(rule.contains(value), "the referee's group-heading rule is missing {value}");
    }
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let mut s = recorded();
            s.changes.walk = Some(Walk::Shown(Walkthrough { summary: "Recorded.".into(), files: vec![] }));
            let heading = rendered(&drawn(s, dark, smoothing), "changes-walk-who");
            assert!(heading.text.as_deref().is_some_and(|title| title.ends_with("’s walkthrough")));
            assert!((heading.rect[3] - 12.0 * 1.55).abs() < 1.0);
            assert_eq!(heading.text_color, Some(crate::look::tokens(dark).color("text-secondary")));
        }
    }
}

// case: ChangesPanel.tsx:264–275 / shell.css:8128–8158 — the order disc sits a point below the note's first line.
#[test]
fn a_walkthrough_order_disc_sits_one_point_down_from_its_note() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let mut s = recorded();
            s.changes.walk = Some(Walk::Shown(Walkthrough {
                summary: "The total now adds each line.".into(),
                files: vec![WalkthroughFile { path: "src/cart.ts".into(), why: "It adds instead.".into(), check: None }],
            }));
            let rt = drawn(s, dark, smoothing);
            let disc = rendered(&rt, "changes-order-0");
            let note = rendered(&rt, "changes-why-text-0");
            assert_eq!(disc.rect[1] - note.rect[1], 1.0);
        }
    }
}

// case: ChangesPanel.tsx:238–256 — the file section belongs to that path, not the next file at its index.
#[test]
fn a_press_on_a_file_head_cannot_fold_its_replacement() {
    let mut rt = drawn(scene_state(), true, FontSmoothing::Off);
    let file = rendered(&rt, "changes-file-0");
    assert!(file.focusable);
    rt.state.changes.diff.as_mut().unwrap().as_mut().unwrap().files[0].path = "src/new.ts".into();
    press(&mut rt, "changes-file-0");
    assert!(rt.state.changes.folded.is_empty(), "the old path may not fold the new file");
    press(&mut rt, "changes-file-0");
    assert!(rt.state.changes.folded.contains(&0), "the exact live row still folds");
}

// case: ChangesPanel.tsx:184–215 — the window route hosts the split, and the file toggle hides or restores the whole side.
#[test]
fn the_window_changes_route_switches_the_whole_side_column() {
    let mut s = scene_state();
    s.changes.files = true;
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let side = rendered(&rt, "changes-side").rect;
    let tree = rendered(&rt, "changes-tree").rect;
    assert_eq!(side[2], 190.0);
    assert_eq!(tree[2], side[2] - 1.0, "the file tree's width does not include the side's hairline");
    press(&mut rt, "changes-files");
    assert!(rt.find("changes-side").is_none());
    press(&mut rt, "changes-files");
    assert!(rt.find("changes-side").is_some());
}

// case: shell.css:8078–8082 / tokens.css:600 — the walked-through button lights in place and stops asking for frames.
#[test]
fn walkthrough_hover_eases_to_primary_and_goes_idle() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let mut rt = drawn(recorded(), dark, smoothing);
            let l = crate::look::controls::Look::new(dark);
            let ink = |rt: &Runtime<State>| {
                let [x, y, w, h] = rt.elements().into_iter()
                    .find(|e| e.text.as_deref() == Some("Walk me through it")).unwrap().rect;
                // Group tint is applied in Rune's glyph paint, not ElementInfo.text_color.
                rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_GLYPH
                    && i.rect[0] < x + w && i.rect[0] + i.rect[2] > x
                    && i.rect[1] < y + h && i.rect[1] + i.rect[3] > y).unwrap().fill
            };
            let (x, y) = rt.find("changes-walk").unwrap();
            let rests = ink(&rt);
            let close = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (*x - y).abs() < 0.004);
            let primary = l.c("text-primary").premul(1.0);
            assert!(close(rests, l.c("text-secondary").premul(1.0)), "{rests:?}");
            rt.pointer_move(x, y);
            rt.frame(0.0);
            rt.frame(f64::from(crate::look::motion::CONTROL_HOVER_SECONDS) / 2.0);
            let moving = ink(&rt);
            assert!(!close(moving, rests) && !close(moving, primary), "{moving:?}");
            for _ in 0..15 { rt.frame(0.02); }
            assert!(close(ink(&rt), primary));
            assert!(!rt.frame(0.02), "no frames while holding the finished hover");
            rt.pointer_move(1.0, 580.0);
            for _ in 0..35 { rt.frame(0.02); }
            assert!(close(ink(&rt), rests));
            assert!(!rt.frame(0.02), "no frames when back at rest");
        }
    }
}

// case: shell.css:8168–8182 — each file after the first has a one-point divider inside the unpadded diff column.
#[test]
fn a_second_file_starts_after_one_full_width_hairline() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let mut s = scene_state();
            let mut second = s.changes.diff.as_ref().unwrap().as_ref().unwrap().files[0].clone();
            second.path = "src/order.ts".into();
            s.changes.diff.as_mut().unwrap().as_mut().unwrap().files.push(second);
            let rt = drawn(s, dark, smoothing);
            let first = rendered(&rt, "changes-section-0");
            let second = rendered(&rt, "changes-section-1");
            let second_head = rendered(&rt, "changes-file-1");
            let diffs = rendered(&rt, "changes-diffs");
            assert_eq!(second.rect[0], diffs.rect[0]);
            assert_eq!(second.rect[2], diffs.rect[2]);
            assert!((second.rect[1] - (first.rect[1] + first.rect[3])).abs() < 0.05);
            assert!((second_head.rect[1] - (second.rect[1] + 1.0)).abs() < 0.05);
        }
    }
}

// case: ChangesPanel.tsx:238–256 — a file head belongs to the diff it was drawn in: the same path, once the panel shows
// another range, is a different section.
#[test]
fn a_press_on_a_file_head_drawn_for_another_range_cannot_fold_it() {
    let mut rt = drawn(scene_state(), true, FontSmoothing::Off);
    let diff = rt.state.changes.diff.as_mut().unwrap().as_mut().unwrap();
    diff.showing = format!("{} (another range)", diff.showing);
    press(&mut rt, "changes-file-0");
    assert!(rt.state.changes.folded.is_empty(), "the press drawn for the old range may not fold the new one");
    press(&mut rt, "changes-file-0");
    assert!(rt.state.changes.folded.contains(&0), "the head drawn for the range shown still folds");
}

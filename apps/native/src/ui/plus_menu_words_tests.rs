//! the-plus-menu-says-what-each-droplet-does.test.tsx (3 cases), on the gooey + as PlusMenu.tsx draws it: open, the +
//! is a × and two satellites stand at SATELLITES' offsets, each with its words beside it, outside the liquid, on the
//! liquid's own surface. Drawn headless through the conversation view.
use super::*;
use crate::scenes::composer_base_scene;

type Rt = rune::Runtime<State>;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const PLUS_MENU_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/PlusMenu.tsx");

fn drawn(open: bool, light: bool) -> Rt {
    let mut s = State::default();
    composer_base_scene(&mut s, light);
    s.plus_menu = open;
    let mut rt = rune::Runtime::new(s, |s, _| thread_view(s, &Palette::new(s.appearance.unwrap_or(true))), (1200.0, 1000.0), rune::Env::new(!light, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn find(rt: &Rt, key: &str) -> Option<(usize, rune::ElementInfo)> {
    rt.elements().into_iter().enumerate().find(|(_, e)| e.key.as_deref() == Some(key))
}

fn inside(rt: &Rt, child: usize, ancestor: usize) -> bool {
    let all = rt.elements();
    let mut at = all[child].parent;
    while let Some(i) = at {
        if i == ancestor {
            return true;
        }
        at = all[i].parent;
    }
    false
}

/// The px numbers of `property` in the LAST rule of `selector`.
fn px(selector: &str, property: &str) -> Vec<f32> {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let body = &SHELL_CSS[at..at + SHELL_CSS[at..].find('}').unwrap()];
    let line = body.lines().map(str::trim).find(|l| l.starts_with(&format!("{property}:"))).unwrap_or_else(|| panic!("{selector} {property}"));
    line[property.len() + 1..].trim_end_matches(';').split_whitespace().filter_map(|w| w.strip_suffix("px")).map(|n| n.parse().unwrap()).collect()
}

/// PlusMenu.tsx's SATELLITES offset for `key` (`x: 54,\n    y: -34`).
fn satellite(key: &str) -> (f32, f32) {
    let list = PLUS_MENU_TSX.find("const SATELLITES").expect("PlusMenu.tsx's SATELLITES");
    let at = list + PLUS_MENU_TSX[list..].find(&format!("key: '{key}',")).unwrap_or_else(|| panic!("no satellite {key}"));
    let num = |name: &str| -> f32 {
        // At a line's start: `key: ` also ends in "y: ".
        let field = format!("\n    {name}: ");
        let from = at + PLUS_MENU_TSX[at..].find(&field).unwrap() + field.len();
        let end = PLUS_MENU_TSX[from..].find([',', '\n']).unwrap();
        PLUS_MENU_TSX[from..from + end].trim().parse().unwrap()
    };
    (num("x"), num("y"))
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: {got} where Electron's gives {want}");
}

// case: names each droplet in words, after the liquid and outside it
#[test]
fn names_each_droplet_in_words_after_the_liquid_and_outside_it() {
    let rt = drawn(true, false);
    let (plus, p) = find(&rt, "plus").expect("the + droplet");
    let (_, a) = find(&rt, "plus-attach").expect("the Attach files droplet");
    let (_, f) = find(&rt, "plus-folder").expect("the Choose a folder droplet");
    assert_eq!(a.label.as_deref(), Some("Attach files"));
    assert_eq!(f.label.as_deref(), Some("Choose a folder — none is chosen yet"), "no folder yet, as folderMissing says");
    for (key, sat) in [("plus-attach", "attach"), ("plus-folder", "folder")] {
        let (_, d) = find(&rt, key).unwrap();
        let (x, y) = satellite(sat);
        near(d.rect[0], p.rect[0] + x, &format!("{sat}'s droplet left of the +"));
        near(d.rect[1], p.rect[1] + y, &format!("{sat}'s droplet above the +"));
        near(d.rect[2], px(".lc-plusmenu__button", "width")[0], "a droplet's width");
    }
    for (key, said, sat) in [("plus-attach-words", "Attach files", "attach"), ("plus-folder-words", "Choose a folder", "folder")] {
        let (words, w) = find(&rt, key).expect("the words");
        assert!(!inside(&rt, words, plus), "{said}: outside the + droplet");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)), "{said}");
        let rule = format!(".lc-plusmenu__label[data-satellite='{sat}']");
        near(w.rect[0], p.rect[0] + px(&rule, "left")[0], &format!("{said}: left"));
        near(w.rect[1] + w.rect[3] / 2.0, p.rect[1] + px(&rule, "top")[0], &format!("{said}: middle (translateY(-50%))"));
    }
    let all = rt.elements();
    let (_, words) = find(&rt, "plus-attach-words").unwrap();
    let main_at = all.iter().position(|e| e.key.as_deref() == Some("plus")).unwrap();
    let words_at = all.iter().position(|e| e.key.as_deref() == Some("plus-attach-words")).unwrap();
    assert!(words_at > main_at, "the words come after the + itself: {words:?}");
}

// case: shows the words only while the menu is open, and lets a press through only then
#[test]
fn shows_the_words_only_while_the_menu_is_open_and_lets_a_press_through_only_then() {
    let closed = drawn(false, false);
    assert!(find(&closed, "plus").is_some());
    for key in ["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"] {
        assert!(find(&closed, key).is_none(), "{key} closed");
    }
    let open = drawn(true, false);
    let (_, a) = find(&open, "plus-attach").unwrap();
    // PlusMenu.tsx:186–195 uses a native button without a menuitem role override.
    assert_eq!(a.role, "button", "open, a droplet takes a press");
    let (_, plus) = find(&open, "plus").unwrap();
    assert_eq!(plus.label.as_deref(), Some("Close the menu"), "open, the + is the menu's close");
}

// case: draws the words on the liquid’s own surface, in both themes
#[test]
fn draws_the_words_on_the_liquids_own_surface_in_both_themes() {
    let fills: Vec<rune::Color> = [false, true]
        .into_iter()
        .map(|light| {
            let rt = drawn(true, light);
            let l = crate::look::controls::Look::new(!light);
            let surface = l.c("plusmenu-fill");
            let (_, w) = find(&rt, "plus-attach-words").unwrap();
            let (_, d) = find(&rt, "plus-attach").unwrap();
            let (_, p) = find(&rt, "plus").unwrap();
            assert_eq!(w.fill, surface, "the words on --lc-plusmenu-fill, light={light}");
            assert_eq!(d.fill, surface, "the droplet on the same fill");
            assert_eq!(p.fill, surface, "the + on the same fill");
            surface
        })
        .collect();
    assert_ne!(fills[0], fills[1], "each theme draws its own surface");
}

fn plus_info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn click_plus_control(rt: &mut Rt, key: &str, arriving: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "{key} accepts a press");
    arriving(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn active_satellites(rt: &Rt) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| ["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"].contains(&k.as_str()))
        .collect()
}

// case: PlusMenu.tsx:137–155; Composer.tsx:2281–2286 — when a turn begins the menu actually closes, not merely its glyph.
#[test]
fn a_live_turn_dismounts_both_satellites_clears_open_state_and_keeps_the_next_turn_closed() {
    let mut rt = drawn(true, false);
    assert_eq!(active_satellites(&rt), ["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"]);
    rt.update(|s, _| s.opening_teammate = Some("just-started".into()));
    rt.frame(0.016);
    assert!(active_satellites(&rt).is_empty(), "a running turn has no mounted satellites");
    let anchor = plus_info(&rt, "plus");
    assert_eq!(anchor.label.as_deref(), Some("Attach files or choose a folder"));
    assert_eq!(anchor.expanded, Some(false));
    assert!(!anchor.focusable);
    let ax = rt.accessibility_tree();
    assert!(ax.nodes.iter().find(|(_, n)| n.author_id() == Some("plus")).unwrap().1.is_disabled());
    for _ in 0..5 { rt.frame(0.016); }
    assert!(!rt.state.plus_menu, "the run consumes the previous open state");
    rt.update(|s, _| s.opening_teammate = None);
    rt.frame(0.016);
    assert!(active_satellites(&rt).is_empty(), "the stopped turn does not reopen the old menu");
    assert_eq!(plus_info(&rt, "plus").expanded, Some(false));
}

// case: PlusMenu.tsx:186–195,207–215 — the expanded trigger and both opened buttons take Tab; the closed list does not.
#[test]
fn plus_and_both_open_satellites_are_real_tab_stops_with_their_exact_names_and_expanded_state() {
    use std::collections::HashSet;
    let mut rt = drawn(false, false);
    rt.set_tab_visits_controls(true);
    let plus = plus_info(&rt, "plus");
    assert!(plus.focusable);
    assert_eq!((plus.label.as_deref(), plus.expanded), (Some("Attach files or choose a folder"), Some(false)));
    assert!(active_satellites(&rt).is_empty());
    let focused = |rt: &Rt, wanted: &str| rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some(wanted));
    for _ in 0..120 {
        if focused(&rt, "plus") { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.016);
    }
    assert!(focused(&rt, "plus"), "Tab can reach the main +");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.016);
    let plus = plus_info(&rt, "plus");
    assert_eq!((plus.label.as_deref(), plus.expanded), (Some("Close the menu"), Some(true)));
    let expected = [("plus-attach", "Attach files"), ("plus-folder", "Choose a folder — none is chosen yet")];
    for (key, name) in expected {
        let found = plus_info(&rt, key);
        assert_eq!((found.role, found.label.as_deref(), found.focusable), ("button", Some(name), true));
    }
    let mut reached = HashSet::new();
    for _ in 0..120 {
        rt.key(rune::Key::Tab.into());
        rt.frame(0.016);
        for (key, _) in expected {
            if focused(&rt, key) { reached.insert(key); }
        }
        if reached.len() == expected.len() { break; }
    }
    assert_eq!(reached, HashSet::from(["plus-attach", "plus-folder"]), "both opened buttons belong to the real Tab order");
}

// case: PlusMenu.tsx:153–155,161–165; Composer.tsx:2281–2286 — a queued click must not act once disabled.
#[test]
fn a_turn_arriving_before_the_satellites_release_cannot_dispatch_either_picker() {
    for key in ["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"] {
        let mut rt = drawn(true, false);
        click_plus_control(&mut rt, key, |s| s.opening_teammate = Some("just-started".into()));
        assert!(rt.file_dialog().is_none(), "{key} must not pop an OS picker on a running turn");
    }
    let mut rt = drawn(true, false);
    click_plus_control(&mut rt, "plus-attach", |_| {});
    assert_eq!(rt.file_dialog().unwrap().1.title, "Attach a file");
    assert!(active_satellites(&rt).is_empty());
}

// PlusMenu.tsx:137–150: a real outside pointer-down closes immediately,
// even on a disabled button, and the other control keeps its own press.
#[test]
fn job207_plus_outside_press_closes_before_the_other_control_acts() {
    let mut rt = drawn(false, false);
    let click = |rt: &mut Rt, key: &str| {
        let (x, y) = rt.find(key).expect("real control");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    };
    rt.update(|s, _| s.draft.replace_text(""));
    rt.frame(0.016);
    click(&mut rt, "plus");
    assert!(rt.state.plus_menu && !active_satellites(&rt).is_empty());

    let ax = rt.accessibility_tree();
    assert!(ax.nodes.iter().find(|(_, n)| n.author_id() == Some("send")).unwrap().1.is_disabled(),
        "nothing to send");
    let (x, y) = rt.find("send").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.016);
    assert!(!rt.state.plus_menu, "outside pointer-down, not its eventual release, closes Plus");
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.draft.text.is_empty());

    click(&mut rt, "plus");
    assert!(rt.state.plus_menu);
    let (x, y) = rt.find("mode-chip").expect("the actual mode control");
    rt.pointer_down(x, y);
    rt.frame(0.016);
    assert!(!rt.state.plus_menu);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.mode_menu, "the pointer intended for Mode still activates Mode");
}

// PlusMenu.tsx:143–145 treats satellites as inside the trigger's seat.
// A pointer-down on one must not close before its eventual click.
#[test]
fn job207_plus_satellite_press_is_not_an_outside_press() {
    let mut rt = drawn(true, false);
    let (x, y) = rt.find("plus-attach").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.016);
    assert!(rt.state.plus_menu, "an anchored satellite belongs to Plus");
    let (other_x, other_y) = rt.find("send").unwrap();
    rt.pointer_move(other_x, other_y);
    rt.pointer_up(other_x, other_y);
    rt.frame(0.016);
    assert!(rt.state.plus_menu, "a cancelled satellite click did not choose anything");
}


// Composer.tsx:1733–1773,2274: the + is disabled from request through the
// file picker's answer, including cancellation. A press cannot leak into
// the composer's press target.
#[test]
fn job208_attachment_picker_holds_plus_until_its_answer() {
    use std::sync::{Arc,mpsc,atomic::{AtomicU64,Ordering}};
    use std::time::{Duration,Instant};
    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Project(std::path::PathBuf);
    impl Drop for Project { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }
    let project=Project(std::env::temp_dir().join(format!("locust-plus-pick-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))));
    std::fs::create_dir_all(&project.0).unwrap();
    let picked=project.0.join("fixture.png");
    ::image::RgbaImage::from_pixel(4,3,::image::Rgba([210,20,60,255])).save(&picked).unwrap();
    let mut rt = drawn(true, false);
    let (wake,ready)=mpsc::channel();
    rt.update(|s,_| {
        // Electron main/index.ts:7243–7247 returns a workspace-relative
        // name for an existing file in the chosen folder. The real native
        // picture intake now checks that file on its worker as well.
        s.home.folder_path=Some(project.0.to_string_lossy().into_owned());
        s.waiting.set_waker(Arc::new(move || {let _=wake.send(());}));
    });
    rt.frame(0.016);
    click_plus_control(&mut rt, "plus-attach", |_| {});
    assert_eq!(rt.file_dialog().unwrap().1.title, "Attach a file");
    let disabled = |rt: &Rt| rt.accessibility_tree().nodes.iter()
        .find(|(_, n)| n.author_id() == Some("plus")).unwrap().1.is_disabled();
    assert!(disabled(&rt), "an open picker disables the +");
    rt.update(|s, tx| {
        s.draft.replace_text("Keep these words");
        s.draft.set_selection(1, 3);
        tx.blur();
    });
    rt.frame(0.016);
    let (x, y) = rt.find("plus").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(active_satellites(&rt).is_empty(), "the picker still owns the +");
    assert!(rt.file_dialog().is_some(), "the one pending dialog stays open");
    assert!(!plus_info(&rt, "composer").focused, "the disabled + cannot focus the field underneath");
    assert_eq!(rt.cursor(), rune::Cursor::Default);
    assert_eq!((rt.state.draft.anchor, rt.state.draft.focus), (1, 3));

    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.016);
    assert!(!disabled(&rt), "cancelling the picker restores the +");
    click_plus_control(&mut rt, "plus", |_| {});
    click_plus_control(&mut rt, "plus-attach", |_| {});
    rt.resolve_file_dialog(Some(picked.clone())).unwrap();
    rt.frame(0.016);
    let until=Instant::now()+Duration::from_secs(20);
    loop {
        rt.update_if(|s,_|crate::composer_wiring::poll_text_attachments(s));
        rt.frame(0.016);
        if !rt.state.attaching { break; }
        ready.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the checked picture pick answers");
    }
    assert!(rt.state.attached.iter().any(|a| a == "fixture.png"), "an answer for the current draft attaches");
    assert!(picked.is_file(),"the in-project file stays where it was");
    assert!(!project.0.join(".locust/attachments/fixture.png").exists(),"an in-project pick is not copied");
    assert!(!disabled(&rt), "a successful pick also restores the +");
}

// Composer.tsx:1742–1773: a rejected file picker says why, keeps the
// message and its attachments, and re-enables the + in finally.
// A cancelled picker is a silent answer, not a rejected promise.
#[test]
fn a_refused_attach_picker_says_so_and_a_cancel_keeps_the_box_silent() {
    const WORDS: &str = "Those files could not be attached. Your message is untouched.";
    for refusal in [true, false] {
        let mut rt = drawn(false, false);
        rt.update(|s, _| {
            s.draft.replace_text("Keep this draft.");
            s.attached = vec!["fixture.txt".into()];
        });
        if refusal {
            // The host-independent Rune picker seam allows only one dialog at
            // a time. It answers a second request as Err; no actual OS picker.
            rt.update(|_, tx| tx.open_file(rune::FileDialogOptions {
                title: "An already open picker".into(),
                ..Default::default()
            }, |_: &mut State, _, _| {}));
        }
        rt.frame(0.016);
        click_plus_control(&mut rt, "plus", |_| {});
        click_plus_control(&mut rt, "plus-attach", |_| {});
        if refusal {
            assert_eq!(rt.file_dialog().unwrap().1.title, "An already open picker");
        } else {
            assert_eq!(rt.file_dialog().unwrap().1.title, "Attach a file");
            assert!(rt.state.attaching);
            assert!(!plus_info(&rt, "plus").focusable, "pending picker disables the +");
            rt.resolve_file_dialog(None).unwrap();
        }
        // Processing the queued rejection/cancellation does not require a live OS.
        rt.frame(0.016);
        rt.frame(0.016);
        assert!(!rt.state.attaching);
        assert!(plus_info(&rt, "plus").focusable, "every picker answer re-enables the real +");
        assert_eq!(rt.state.draft.text, "Keep this draft.");
        assert_eq!(rt.state.attached, ["fixture.txt"]);
        let shown = rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(WORDS));
        assert_eq!(shown, refusal, "a refusal draws the exact composer notice; cancellation does not");
        if refusal {
            assert_eq!(rt.file_dialog().unwrap().1.title, "An already open picker", "do not close another pick");
            rt.resolve_file_dialog(None).unwrap();
            rt.frame(0.016);
        }
        assert!(rt.file_dialog().is_none());
        click_plus_control(&mut rt, "plus", |_| {});
        assert!(rt.find("plus-attach").is_some(), "the re-enabled + opens its real satellite");
    }
}

// PlusMenu.tsx:124–134,137–155 and shell.css:21968–21969,22105–22133:
// the actual main droplet, not its button's state or the next control, rides
// the 5-point dip after a close, settles at 700ms, and never dips in Reduce
// Motion. Escape, another press and choosing a satellite share that close.
fn anticipation_window(reduced: bool) -> Rt {
    let mut s = State::default();
    composer_base_scene(&mut s, false);
    s.plus_menu = true;
    s.settings_panel.settings.metal = "off".into();
    s.reduced_motion.set(reduced);
    let mut rt = rune::Runtime::new(s, |s, cx| {
        s.reduced_motion.set(cx.is_reduced_motion());
        thread_view(s, &Palette::new(true))
    }, (1200.0, 1000.0), rune::Env::new(true, 1.0));
    rt.set_system_reduced_motion(reduced);
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    for _ in 0..10 { rt.frame(0.016); }
    rt
}

fn center_y(rt: &Rt, key: &str) -> f32 {
    let r = plus_info(rt, key).rect;
    r[1] + r[3] / 2.0
}

fn anticipation_number(token: &str, unit: &str) -> f64 {
    SHELL_CSS.split_once(token).unwrap().1.split_once(unit).unwrap().0.trim().parse().unwrap()
}

#[test]
fn job210_plus_closing_dips_the_mounted_droplet_then_settles_without_moving_the_box() {
    let dip = anticipation_number("--lc-plusmenu-anticip:", "px") as f32;
    let duration = anticipation_number("--lc-plusmenu-anticip-dur:", "ms") / 1_000.0;
    for close in ["plus", "escape", "send", "plus-attach"] {
        let mut rt = anticipation_window(false);
        let rest = center_y(&rt, "plus");
        let box_y = center_y(&rt, "composer");
        assert!(rt.find("plus-attach").is_some());
        if close == "escape" {
            rt.key(rune::Key::Escape.into());
            rt.frame(0.016);
        } else if close == "send" {
            // Disabled Send owns its hit but is not an activating button.
            let (x, y) = rt.find("send").expect("the real empty Send");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
        } else {
            click_plus_control(&mut rt, close, |_| {});
        }
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.find("plus-attach").is_none(), "{close}: the menu closed");
        rt.frame(duration * 0.30);
        near(center_y(&rt, "plus") - rest, dip, &format!("{close}: the drawn peak at 30%"));
        near(center_y(&rt, "composer"), box_y, "the message box is not moved");
        rt.frame(duration * 0.35);
        let returning = center_y(&rt, "plus") - rest;
        assert!(returning >= -0.1 && returning < dip, "{close}: returning to the seat: {returning}");
        rt.frame(duration * 0.36);
        near(center_y(&rt, "plus"), rest, "settled after the authored duration");
        rt.frame(1.0);
        near(center_y(&rt, "plus"), rest, "stays there at rest");
        if close == "plus-attach" {
            assert!(rt.file_dialog().is_some(), "choosing the actual satellite still asks for files");
            rt.resolve_file_dialog(None).unwrap();
        }
    }
}

#[test]
fn job210_plus_has_no_dip_when_motion_is_reduced_or_a_turn_disables_the_menu() {
    for forced in [false, true] {
        let mut rt = anticipation_window(!forced);
        let rest = center_y(&rt, "plus");
        if forced {
            rt.update(|s, _| s.opening_teammate = Some("fixture-started".into()));
        } else {
            click_plus_control(&mut rt, "plus", |_| {});
        }
        rt.frame(0.016);
        rt.frame(0.016);
        assert!(rt.find("plus-attach").is_none());
        for _ in 0..50 {
            rt.frame(0.016);
            near(center_y(&rt, "plus"), rest, "the droplet never dips");
        }
    }
}


// PlusMenu.tsx:177–215, shell.css:21979–22005,22048–22061.
// The actual keyboard focus ring is outside the 36pt disc, including both
// satellites, not merely an accessible focusable flag. The liquid's separate
// animated silhouette is a different implementation, not checked by this.
#[test]
fn job236_d_plus_buttons_show_their_circular_keyboard_outline_and_open_angle() {
    #[inline(never)]
    fn check(light: bool) {
        let mut rt = Box::new(drawn(false, light));
        rt.set_tab_visits_controls(true);
        let focus = |rt: &mut Rt, key: &str| {
            for _ in 0..120 {
                if plus_info(rt, key).focus_visible { break; }
                rt.key(rune::Key::Tab.into());
                rt.frame(0.016);
            }
            let e = plus_info(rt, key);
            assert!(e.focused && e.focus_visible, "keyboard reaches {key}");
            assert_eq!(&e.rect[2..], &[36.0, 36.0]);
            assert_eq!(e.radius, 18.0);
            let [x, y, w, h] = e.rect;
            let bounds = [x.round() - 4.0, y.round() - 4.0, w.round() + 8.0, h.round() + 8.0];
            let ink = crate::look::tokens(!light).color("focus-ring").premul(1.0);
            assert!(rt.instances.iter().any(|i| (i.params[0] - 2.0).abs() < 0.01
                && i.border.iter().zip(ink).all(|(a,b)| (a-b).abs() < 0.001)
                && i.rect.iter().zip(bounds).all(|(a,b)| (a-b).abs() < 1.01)),
                "{key} has its real 2pt outline 2pt outside the disc");
        };
        focus(&mut rt, "plus");
        assert!(rt.presented_pose("plus-mark").unwrap().rotation().abs() < 0.001);
        rt.key(rune::Key::Enter.into());
        rt.frame(0.016);
        rt.settle_all();
        rt.frame(0.0);
        assert!((rt.presented_pose("plus-mark").unwrap().rotation() - std::f32::consts::FRAC_PI_4).abs() < 0.001);
        let main = plus_info(&rt, "plus").rect;
        for (key, at) in [("plus-attach", (0.0, -64.0)), ("plus-folder", (54.0, -34.0))] {
            focus(&mut rt, key);
            let disc = plus_info(&rt, key);
            near(disc.rect[0] - main[0], at.0, key);
            near(disc.rect[1] - main[1], at.1, key);
        }
        // Outside pointer down closes the menu; neither simulated picker is used.
        let (x, y) = rt.find("composer").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        rt.settle_all();
        rt.frame(0.0);
        assert!(active_satellites(&rt).is_empty());
        assert!(rt.presented_pose("plus-mark").unwrap().rotation().abs() < 0.001);
    }
    check(false);
    check(true);
}

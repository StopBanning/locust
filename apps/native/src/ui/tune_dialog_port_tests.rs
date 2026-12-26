use super::*;
use rune::{Env, Runtime};

fn window(card: TuneCardState, store: Option<locust_core::store::Store>) -> Box<Runtime<State>> {
    let mut s = State::default();
    s.tune_card = Some(card);
    s.data = store;
    let mut rt = Box::new(Runtime::new(s, crate::view, (1280.0, 880.0), Env::new(true, 1.0)));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = item(rt, key).visible;
    assert!(w > 0.0 && h > 0.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

// Electron shell.css:10705–10735,11317–11341,25036–25044 measures the local dialog.
#[test]
fn tune_draws_a_wide_ruled_dialog_and_primary_footer() {
    let mut s = State::default();
    s.layout_pref = "compact".into();
    s.tune_card = Some(sample_card("codex"));
    let mut rt = Runtime::new(s, crate::view, (1200.0, 850.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert_eq!(item(&rt, "tune-modal").rect[2], 1040.0);
    assert_eq!(item(&rt, "tune-modal").radius, 14.0);
    assert_eq!(item(&rt, "tune-head").rect[3], 56.0);
    assert_eq!(&item(&rt, "tune-close").rect[2..], &[28.0, 28.0]);
    assert_eq!(item(&rt, "tune-run-all").rect[3], 32.0);
    let ask = item(&rt, "tune-ask").rect;
    let footer = item(&rt, "tune-footer").rect;
    assert!(ask[1] > item(&rt, "tune-head").rect[1]);
    assert!(footer[1] > item(&rt, "tune-current-box").rect[1]);
    assert_eq!(footer[3], 57.0);
    let run = item(&rt, "tune-run-all").rect;
    assert_eq!(footer[0] + footer[2] - run[0] - run[2], 16.0);
    let current = item(&rt, "tune-current-input").rect;
    let work = item(&rt, "tune-work-input").rect;
    let know = item(&rt, "tune-know-input").rect;
    assert_eq!(current[1], work[1]);
    assert_eq!(current[1], know[1]);
    assert_eq!(current[3], 184.0);
    let skill = item(&rt, "tune-skill-toggle").rect;
    let foot = item(&rt, "tune-know-foot").rect;
    assert_eq!(foot[1], skill[1]);
    assert_eq!(foot[0] + foot[2], skill[0] + skill[2]);
}

#[test]
fn tune_close_dismisses_without_running_trials() {
    let mut rt = window(sample_card("codex"), None);
    press(&mut rt, "tune-close");
    assert!(rt.state.tune_card.is_none());
    assert!(rt.state.compare.active_id.is_none());
}

#[test]
fn tune_cancel_dismisses_without_running_trials() {
    let mut rt = window(sample_card("codex"), None);
    press(&mut rt, "tune-cancel");
    assert!(rt.state.tune_card.is_none());
    assert!(rt.state.compare.active_id.is_none());
}

#[test]
fn stale_run_button_does_not_launch_during_a_new_draft() {
    let mut rt = window(sample_card("codex"), None);
    assert!(item(&rt, "tune-run-all").focusable);
    // Press on the old tree after the state changed, before letting the window redraw.
    rt.update(|s, _| s.tune_card.as_mut().unwrap().drafting = true);
    press(&mut rt, "tune-run-all");
    rt.update(|s,_| wait_for_run_check_test(s));
    rt.frame(0.016);
    assert!(rt.state.tune_card.as_ref().unwrap().problem.is_none());
    assert!(rt.state.compare.active_id.is_none());
}

#[test]
fn stale_run_button_does_not_run_new_or_changed_words() {
    for reopened in [false, true] {
        let mut rt = window(sample_card("codex"), None);
        assert!(item(&rt, "tune-run-all").focusable);
        rt.update(|s, _| {
            if reopened {
                // Reopen the exact same teammate and words; the old press is still stale.
                s.tune_card = Some(sample_card("codex"));
            } else {
                s.tune_card.as_mut().unwrap().ask.replace_text("A new request.");
            }
        });
        press(&mut rt, "tune-run-all");
        rt.update(|s,_| wait_for_run_check_test(s));
        rt.frame(0.016);
        let card = rt.state.tune_card.as_ref().unwrap();
        // No store is installed; an accidental start reaches the saved-route error.
        assert!(card.problem.is_none(), "an old press reached a card the person had not reviewed");
        assert!(rt.state.compare.active_id.is_none());
    }
}

#[test]
fn stale_close_and_cancel_buttons_do_not_dismiss_a_reopened_tune() {
    for key in ["tune-close", "tune-cancel"] {
        let mut rt = window(sample_card("codex"), None);
        rt.update(|s, _| s.tune_card = Some(sample_card("codex")));
        let opening = rt.state.tune_card.as_ref().unwrap().opening;
        press(&mut rt, key);
        assert_eq!(rt.state.tune_card.as_ref().map(|c| c.opening), Some(opening));
    }
}

#[test]
fn stale_run_button_rechecks_the_saved_route() {
    let root = std::env::temp_dir().join(format!("locust-tune-stale-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    std::fs::create_dir_all(root.join("native")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    // Prevent a deliberate guard break from attempting any provider launch.
    std::fs::write(store.root().join("compare"), "blocked").unwrap();
    let save = |model| store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId":"tm_1","name":"Codec","role":"Code & Migrations",
            "route":{"runtime":"codex","model":model,"mode":"ask"}}],
        "missionOwners": {}, "settings": {}
    })).unwrap();
    save("sonnet");
    let mut rt = window(sample_card("codex"), Some(store.clone()));
    assert!(item(&rt, "tune-run-all").focusable);
    save("different");
    press(&mut rt, "tune-run-all");
    rt.update(|s,_| wait_for_run_check_test(s));
    rt.frame(0.016);
    let problem = rt.state.tune_card.as_ref().and_then(|c| c.problem.as_deref());
    assert_eq!(problem, Some("That teammate’s model changed. Cancel and open /tune again to review it. Nothing was started."));
    assert!(!store.root().join("compares.json").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_old_skill_switch_does_not_edit_drafts_still_being_written() {
    let mut rt = window(sample_card("claude"), None);
    let _ = item(&rt, "tune-skill-toggle");
    rt.update(|s, _| s.tune_card.as_mut().unwrap().drafting = true);
    press(&mut rt, "tune-skill-toggle");
    assert!(!rt.state.tune_card.as_ref().unwrap().know_skill_mode);
}

fn says(rt: &Runtime<State>, expected: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(expected))
}

// case: marks the repeating draft and says what two runs of one setup show
#[test]
fn tune_marks_the_repeating_draft_and_names_chance() {
    let mut card = sample_card("codex");
    card.work_inst.replace_text("Be concise.");
    let rt = window(card, None);
    assert!(says(&rt, "Same as Current"));
    assert!(says(&rt, "Two of the three setups are the same, so those two runs also show how much one run changes by chance."));
}

// case: says when all three are the same, as when the drafts could not be written
#[test]
fn tune_names_all_three_repeats_and_invites_editing() {
    let mut card = sample_card("codex");
    card.work_inst.replace_text("Be concise.");
    card.know_inst.replace_text("Be concise.");
    let rt = window(card, None);
    assert!(says(&rt, "All three setups are the same, so the runs only show how much one run changes by chance. Edit a draft to try something different."));
}

// case: waits for the drafts: copies shown while they are written are placeholders, not repeats
#[test]
fn tune_omits_repeat_labels_from_drafting_placeholders() {
    let mut card = sample_card("codex");
    card.work_inst.replace_text("Be concise.");
    card.know_inst.replace_text("Be concise.");
    card.drafting = true;
    let rt = window(card, None);
    assert!(!says(&rt, "Same as Current"));
    assert!(rt.find("tune-skill-toggle").is_none());
    assert!(!item(&rt, "tune-run-all").focusable);
}

// case: holds Run all three until the skill reads whole, and says what it needs
#[test]
fn tune_incomplete_skill_keeps_the_run_button_disabled() {
    let mut card = sample_card("claude");
    card.know_skill_mode = true;
    card.skill_name.replace_text("check-");
    card.skill_desc.replace_text("When reviewing");
    card.skill_body.replace_text("Show the evidence.");
    let rt = window(card, None);
    // Electron shared/tune.ts:61.
    assert!(says(&rt, "A skill needs a name of lower-case words joined by hyphens, one sentence on when to use it, and what it says."));
    assert!(!item(&rt, "tune-run-all").focusable);
}

// Electron App.tsx:11709 and shell.css:10661–10717,10785–10794,25050: over the whole window under its title bar, as wide as `min(1040px, calc(100vw - 48px))`, and no taller than the
// room it is centred in less 32, its body scrolling between a head and a foot that keep their size.
#[test]
fn tune_covers_the_window_keeps_its_margins_and_fits_a_short_window() {
    for (layout, size) in [("wide", (1280.0, 880.0)), ("wide", (1120.0, 720.0)), ("compact", (1120.0, 720.0)), ("compact", (1200.0, 320.0))] {
        let mut s = State::default();
        s.layout_pref = layout.into();
        s.tune_card = Some(sample_card("codex"));
        let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
        settle(&mut rt);
        let [bx, by, bw, bh] = item(&rt, "tune-backdrop").rect;
        assert_eq!([bx, by, bw, bh], [0.0, 38.0, size.0, size.1 - 38.0], "{layout} {size:?}: the dim covers the window under its title bar");
        let [x, y, w, h] = item(&rt, "tune-modal").rect;
        assert!((w - (bw - 48.0).min(1040.0)).abs() < 0.5, "{layout} {size:?}: {w} wide in {bw}");
        assert!((x + w / 2.0 - (bx + bw / 2.0)).abs() < 0.5, "{layout} {size:?}: centred across");
        assert!(y >= by + 15.5 && y + h <= by + bh - 15.5, "{layout} {size:?}: {y} and {h} in {by} and {bh}");
        assert_eq!(item(&rt, "tune-head").visible[3], 56.0, "{layout} {size:?}: the head");
        assert_eq!(item(&rt, "tune-footer").visible[3], 57.0, "{layout} {size:?}: the foot");
    }
}


// App.tsx:4968–4983, TuneTeammate.tsx:64–134. The route's real
// fresh read is held on its worker; one reviewed start, no input while
// starting, no second press or Cancel, and a refusal stays on its card.
#[test]
fn job217_tune_run_holds_the_reviewed_route_checks_off_window_and_refuses_a_change() {
    use std::sync::mpsc;
    struct Clean(std::path::PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }
    for changed_card in [0,1,2] {
        let root=std::env::temp_dir().join(format!("locust-tune-held-{}",locust_core::invariants::unique_nanos()));
        let _clean=Clean(root.clone());
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=locust_core::store::Store::new(root.join("native"),root.join("electron")).unwrap();
        let save=|model:&str| store.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,
            "teammates":[{"teammateId":"tm_1","name":"Codec","role":"Code & Migrations","route":{"runtime":"codex","model":model,"mode":"ask"}}],
            "missionOwners":{},"settings":{}})).unwrap();
        save("sonnet");
        let mut rt=window(sample_card("codex"),Some(store.clone()));
        let (wake,woke)=mpsc::channel();
        rt.state.sending.set_waker(Arc::new(move||{let _=wake.send(());}));
        let (began,entered)=mpsc::channel();
        let (release,held)=mpsc::channel();
        let main=std::thread::current().id();
        rt.state.tune_run_hold=Some(Box::new(move||{
            let worker=std::thread::current().id();
            began.send(worker).unwrap();
            if worker!=main {held.recv_timeout(Duration::from_secs(30)).expect("release the route read");}
        }));
        let ask=rt.state.tune_card.as_ref().unwrap().ask.text.clone();
        press(&mut rt,"tune-run-all");
        assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("Run all three reached its route reader"),main);
        assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Starting…")));
        for key in ["tune-ask","tune-current-input","tune-work-input","tune-know-input","tune-cancel","tune-close","tune-run-all"] {
            assert!(!item(&rt,key).focusable,"{key} must be held while starting");
        }
        rt.update(|s,_|s.tune_run_hold=Some(Box::new(||panic!("duplicate route check"))));
        press(&mut rt,"tune-run-all");
        assert!(rt.state.tune_run_hold.is_some());
        rt.update(|s,_|s.tune_run_hold=None);
        press(&mut rt,"tune-cancel");
        press(&mut rt,"tune-close");
        rt.key(rune::Key::Escape.into()); rt.frame(0.016);
        assert!(rt.state.tune_card.is_some(),"a starting card cannot be cancelled");
        press(&mut rt,"tune-ask");
        rt.key(rune::Key::Text("these are not reviewed".into()).into()); rt.frame(0.016);
        assert_eq!(rt.state.tune_card.as_ref().unwrap().ask.text,ask);
        save("different");
        if changed_card == 1 {
            // A stale answer cannot refuse or launch for a replacement card.
            rt.update(|s,_|s.tune_card=Some(sample_card("codex")));
            rt.frame(0.016);
        } else if changed_card == 2 {
            // A state change that overtook the accepted input cannot be
            // treated as a reviewed prompt even if its card identity holds.
            rt.update(|s,_|s.tune_card.as_mut().unwrap().ask.replace_text("Other words"));
            rt.frame(0.016);
        }
        while woke.try_recv().is_ok() {}
        release.send(()).unwrap();
        let until=std::time::Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,_|poll_run_check(s));
            rt.frame(0.016);
            if rt.state.tune_run_check.is_none(){break;}
            woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the route answer woke the modal");
        }
        assert!(rt.state.compare.active_id.is_none()&&!crate::compare_view::file_work_busy(&rt.state));
        assert!(!store.root().join("compares.json").exists(),"no comparison was started");
        let card=rt.state.tune_card.as_ref().unwrap();
        assert!(!card.starting&&item(&rt,"tune-run-all").focusable);
        if changed_card != 0 {assert!(card.problem.is_none());}
        else {assert_eq!(card.problem.as_deref(),Some("That teammate’s model changed. Cancel and open /tune again to review it. Nothing was started."));}
    }
}

// TuneTeammate.tsx:62–64; shell.css:10732–10783. The header uses the
// common title and muted, one-line name, with a real text × in the close seat.
#[test]
fn job233_f_tune_header_uses_dialog_words_and_ink() {
    let mut card=sample_card("claude");
    card.teammate_name="A made-up teammate name ".repeat(24);
    let rt=window(card,None);
    let l=crate::look::controls::Look::new(true);
    let title=item(&rt,"tune-title"); let sub=item(&rt,"tune-subtitle");
    let font=title.text_style.unwrap();
    assert_eq!((font.size,font.weight,font.tracking),(15.0,600.0,-0.15));
    assert_eq!(title.text_color,Some(l.c("text-name")));
    assert_eq!(sub.text_color,Some(l.c("text-muted")));
    assert!(sub.target[3]<22.0 && sub.target[0]+sub.target[2]<=item(&rt,"tune-close").target[0]);
    let mark=item(&rt,"tune-close-mark");
    assert!(mark.text_style.is_some(),"Tune’s close is a text glyph, not the SVG");
    assert_eq!(mark.text_color,Some(l.c("text-muted")));
}

// TuneTeammate.tsx:83–103; shell.css:10838–10844,25051–25061,4031–4036.
#[test]
fn job233_f_tune_skill_form_uses_input_chrome_and_two_point_label_gaps() {
    let mut card=sample_card("claude"); card.know_skill_mode=true;
    card.skill_name.replace_text("sample-skill"); card.skill_desc.replace_text("When checking a sample.");
    card.skill_body.replace_text("Check the sample.");
    let mut rt=window(card,None);
    let l=crate::look::controls::Look::new(true);
    for key in ["tune-skill-name","tune-skill-desc","tune-skill-body"] {
        let field=item(&rt,key);let label=item(&rt,&format!("{key}-label"));
        assert!((field.target[1]-label.target[1]-label.target[3]-2.0).abs()<0.1,"{key} belongs to its own label");
        assert_eq!(label.text_color,Some(l.c("text-secondary")));
        let style=label.text_style.unwrap(); assert_eq!(style.family,l.ty.body.family); assert_eq!(style.size,13.0);
        assert_eq!((field.border,field.fill,field.radius),(l.c("border-card"),l.c("bg-raised"),8.0));
    }
    assert_eq!(item(&rt,"tune-skill-name").target[3],34.0);
    assert_eq!(item(&rt,"tune-skill-desc").target[3],34.0);
    assert_eq!(item(&rt,"tune-skill-body").target[3],120.0);
    let text=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("Use instructions instead")).unwrap();
    assert_eq!(text.text_color,Some(l.c("lime")));
    let counter=rt.elements().into_iter().find(|e|e.path.contains("/tune-know-foot")&&e.text.as_deref().is_some_and(|t|t.contains(" / "))).unwrap();
    assert_eq!(counter.text_style.unwrap().line_height,19.5);
    rt.update(|s,_|s.tune_card.as_mut().unwrap().skill_desc.replace_text("A longer sentence about checking this sample. ".repeat(30)));
    settle(&mut rt);
    let grown=item(&rt,"tune-skill-desc").target[3];
    assert!(grown>34.0 && grown<=88.0,"the description grows to no more than four lines, got {grown}");
    // No trial is launched. Press the actual switch back to instructions.
    rt.update(|_,tx|tx.scroll_into_view_in("tune-body","tune-skill-toggle")); settle(&mut rt);
    press(&mut rt,"tune-skill-toggle");
    assert!(rt.find("tune-know-input").is_some());
    assert!(rt.state.compare.active_id.is_none());
}

// TuneTeammate.tsx:103,120 and shell.css:4029–4037. The old ink
// mutation switched `lime` to `text-primary`, which is pixel-identical in
// both Electron palettes (tokens.css:255,278 and 842,849). Prove this
// redundancy explicitly, then test the actual glyph AND underline paint.
#[test]
fn job234_a3_tune_alternative_paints_a_lime_underlined_link_in_both_themes() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(l.c("lime"), l.c("text-primary"), "the old ink fault is redundant");
        assert_ne!(l.c("lime"), l.c("text-secondary"), "the new wrong-ink fault is visible");
        let mut card = sample_card("claude");
        card.know_skill_mode = true;
        card.skill_name.replace_text("sample-skill");
        card.skill_desc.replace_text("When checking a sample.");
        card.skill_body.replace_text("Check the sample.");
        let mut s = State::default();
        s.tune_card = Some(card);
        s.appearance = Some(dark);
        let mut fonts = rune::text::TextSystem::new(crate::look::BASE_FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(type_::SMOOTHING);
        let mut rt = Box::new(Runtime::with_text(s, crate::view, (1280.0, 1000.0), Env::new(dark, 1.0), fonts));
        settle(&mut rt);
        for words in ["Use instructions instead", "Write a skill instead"] {
            rt.update(|_, tx| tx.scroll_into_view_in("tune-body", "tune-skill-toggle"));
            settle(&mut rt);
            let button = item(&rt, "tune-skill-toggle");
            let drawn = rt.elements().into_iter().find(|e| !e.exiting && e.path.starts_with(&button.path)
                && e.text.as_deref() == Some(words)).expect("actual toggle's words");
            assert_eq!(drawn.visible[2], drawn.rect[2]);
            assert_eq!(drawn.visible[3], drawn.rect[3]);
            let [x,y,w,h] = drawn.rect;
            let ink = l.c("lime").premul(1.0);
            let same = |fill: [f32; 4]| fill.iter().zip(ink).all(|(a,b)| (*a-b).abs()<0.004);
            let glyphs: Vec<_> = rt.instances.iter().filter(|i| {
                let cx=i.rect[0]+i.rect[2]/2.0; let cy=i.rect[1]+i.rect[3]/2.0;
                i.params[1] == rune::render::KIND_GLYPH && cx>=x && cx<x+w && cy>=y && cy<y+h
            }).collect();
            assert!(!glyphs.is_empty(), "{words} paints glyphs, not merely element metadata");
            assert!(glyphs.iter().all(|i| same(i.fill)), "{words} paints the link ink in dark={dark}");
            // Rune emits a one-device-pixel underline rectangle per glyph run
            // at this scale (text/decorations.rs); expect a full word-span rule.
            let underline: f32 = rt.instances.iter().filter(|i| {
                i.params[1] == rune::render::KIND_RECT && same(i.fill)
                    && i.rect[0] >= x-1.0 && i.rect[0]+i.rect[2] <= x+w+1.0
                    && i.rect[1]>=y && i.rect[1] <= y+h+2.0
                    && (i.rect[3]-1.0).abs()<0.1
            }).map(|i|i.rect[2]).sum();
            assert!(underline>=w-2.0 && underline<=w+2.0,"{words} underlines its full text; width {w}, rule {underline}");
            press(&mut rt, "tune-skill-toggle");
            assert!(rt.state.compare.active_id.is_none(),"switching what the draft edits never starts a trial");
        }
    }
}

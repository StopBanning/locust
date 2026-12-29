use super::*;
use locust_core::scout::types::{ScoutSettings, ScoutQuietHours};
use crate::scout_cards::tests::{click_key, collect_rt_text};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn state() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.scout.state = Some(ScoutState {
        settings: ScoutSettings { on: true, quiet: Some(ScoutQuietHours { from: 22, to: 7 }), ..Default::default() },
        cards: vec![], look_ids: vec![], last_look_at: None, model_said: None, today: None, notes: vec![],
    });
    s
}

fn settings(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1240.0, 2800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn px(selector: &str, property: &str) -> f32 {
    let block = CSS.rsplit_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    let value = block.lines().find_map(|line| line.trim().strip_prefix(&format!("{property}: "))).unwrap();
    value.trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

// No Electron test measures this CSS; ScoutSetting.tsx:316–348 mounts the controls on the right.
#[test]
fn scout_settings_show_only_the_chosen_cadence_and_anchor_its_options() {
    let mut rt = settings(state());
    let rows = rt.elements();
    let body = rows.iter().find(|e| e.path.contains("scout-cadence-line") && e.key.as_deref() == Some("scout-subline-copy")).unwrap();
    let control = rows.iter().find(|e| e.key.as_deref() == Some("scout-every")).unwrap();
    let gap = px(".lc-settings__pane .lc-settingline", "gap");
    assert!((control.target[0] - body.target[0] - body.target[2] - gap).abs() <= 0.5);
    assert!(collect_rt_text(&rt).contains("Every 10 minutes"));
    assert!(rt.find("scout-every-30").is_none());
    click_key(&mut rt, "scout-every");
    assert!(rt.find("scout-every-30").is_some());
    assert!(rt.find("scout-every-60").is_some());
}

#[test]
fn scout_quiet_hours_and_notifications_use_the_same_words_on_every_os() {
    let rt = settings(state());
    let words = collect_rt_text(&rt);
    assert!(words.contains("No looks on its own and nothing in Windows. The first look after them catches up on everything."));
    assert!(words.contains("Tell me in Windows"));
    assert!(!words.contains("Desktop notifications"));
}

#[test]
fn scout_away_names_the_first_look_and_quotes_your_private_actions_budget() {
    use locust_core::scout_away::ScoutAwayStatus;
    let mut s = state();
    crate::phone_section::set_scout_away_test_status(&mut s, ScoutAwayStatus::On {
        repo: "org/repo".into(), every: 2, private: true, last_look: None, outdated: false, update: None, message: None,
    });
    let rt = settings(s);
    let words = collect_rt_text(&rt);
    assert!(words.contains("No away look yet: the first comes once your computer is off."));
    assert!(words.contains("2,000 free Actions minutes your private repository gets each month."));
    assert!(words.contains("looks every two hours"));
}

#[test]
fn waiting_scout_names_the_merge_that_starts_its_first_away_look() {
    use locust_core::scout_away::ScoutAwayStatus;
    let mut s = state();
    crate::phone_section::set_scout_away_test_status(&mut s, ScoutAwayStatus::Waiting {
        repo: "org/repo".into(), pr: "https://github.com/org/repo/pull/9".into(), message: None,
    });
    let rt = settings(s);
    let words = collect_rt_text(&rt);
    assert!(words.contains("Merge the pull request in org/repo to start. Locust notices once it is merged."));
    assert!(rt.find("scout-away-open-pr").is_some());
}

#[test]
fn scout_says_when_a_setting_could_not_be_changed() {
    let mut rt = settings(state());
    // No profile is present. The actual press cannot change the on-screen selection.
    click_key(&mut rt, "scout-notify");
    assert!(collect_rt_text(&rt).contains("Scout’s setting was not changed. Try again."));
    assert!(!rt.state.scout.setting_busy);
}


// case: shows the voice, the talk voice, and how often Scout looks
#[test]
fn scout_cadence_select_shows_a_saved_hour_without_opening_it() {
    let mut s = state();
    s.scout.state.as_mut().unwrap().settings.every_minutes = 60;
    let rt = settings(s);
    assert!(collect_rt_text(&rt).contains("Every hour"));
    assert!(rt.find("scout-every").is_some());
    assert!(rt.find("scout-every-60").is_none());
}

// The other half of the test above: with somewhere to save, the press saves and no failure line shows.
#[test]
fn a_scout_setting_with_somewhere_to_save_is_saved_and_says_nothing_went_wrong() {
    let root = std::env::temp_dir().join(format!("locust-scout-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = state();
    s.data = Some(store);
    let before = s.scout.state.as_ref().unwrap().settings.notify;
    let mut rt = settings(s);
    click_key(&mut rt, "scout-notify");
    let started = std::time::Instant::now();
    while rt.state.scout.setting_busy && started.elapsed() < std::time::Duration::from_secs(20) {
        crate::scout_cards::poll(&mut rt.state);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    rt.frame(0.0);
    assert!(!rt.state.scout.setting_busy, "the save never finished");
    assert_eq!(rt.state.scout.setting_message, None);
    assert!(!collect_rt_text(&rt).contains("Scout’s setting was not changed. Try again."));
    assert_eq!(rt.state.scout.state.as_ref().unwrap().settings.notify, !before);
    let _ = std::fs::remove_dir_all(&root);
}

// case: ScoutSetting.tsx:239–246 — Look now keeps its name while the pending look holds the button.
#[test]
fn scout_pending_look_keeps_its_name_and_the_model_receipt_is_a_status() {
    let mut s = state();
    s.scout.looking = true;
    s.scout.state.as_mut().unwrap().model_said = Some("Read the local fixture.".into());
    let rt = settings(s);
    let all = rt.elements();
    let control = all.iter().find(|e| e.key.as_deref() == Some("scout-setting-look-now")).unwrap();
    assert_eq!(control.label.as_deref(), Some("Look now"));
    assert!(!control.focusable);
    let receipt = all.iter().find(|e| e.key.as_deref() == Some("scout-model-said")).unwrap();
    assert_eq!(receipt.role, "status");
    assert_eq!(receipt.text.as_deref(), Some("Last look: Read the local fixture."));
    assert_eq!(receipt.text_color, Some(crate::look::controls::Look::new(true).c("text-secondary")));
}

// case: ScoutSetting.tsx:257–261 — type only 600 UTF-16 units; Ctrl+Enter saves, plain Enter does not.
#[test]
fn scout_goal_caps_live_input_and_saves_on_modified_enter_only() {
    let mut rt = settings(state());
    let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("scout-goal-input")).unwrap();
    assert_eq!(field.label.as_deref(), Some("What Scout keeps watch for"));
    click_key(&mut rt, "scout-goal-input");
    rt.paste(&"🦗".repeat(301));
    rt.frame(0.0);
    assert_eq!(rt.state.scout.goal_draft.as_ref().unwrap().text, "🦗".repeat(300));
    for mods in [rune::Mods { ctrl: true, ..Default::default() }, rune::Mods { cmd: true, ..Default::default() }] {
        // Use a fresh field for the key drive: a maximum-length paste is a separate editing case.
        let mut rt = settings(state());
        click_key(&mut rt, "scout-goal-input");
        rt.paste("Check PRs");
        rt.frame(0.0);
        click_key(&mut rt, "scout-goal-input");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("scout-goal-input") && e.focused));
        rt.key(Key::End.into());
        rt.key(Key::Enter.into());
        rt.frame(0.0);
        assert_eq!(rt.state.scout.goal_draft.as_ref().map(|edit| edit.text.as_str()), Some("Check PRs\n"));
        assert!(rt.state.scout.goal_pending.is_none(), "plain Return does not start a save");
        click_key(&mut rt, "scout-goal-input");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("scout-goal-input") && e.focused));
        rt.key(rune::KeyEvent { key: Key::Enter, mods });
        rt.frame(0.0);
        assert_eq!(rt.state.scout.goal_pending.as_deref(), Some("Check PRs"), "Ctrl or Cmd+Return submits the exact trimmed request");
        assert!(rt.find("scout-goal-save").is_none(), "the submitted text is no longer a dirty edit");
    }
}

// case: ScoutSetting.tsx:134–144 — Refresh is present during its read; loading, failure and empty are statuses.
#[test]
fn scout_disclosure_announces_loading_failure_and_empty_and_offers_refresh() {
    let mut s = state();
    s.scout.log_open = true;
    s.scout.log_loading = true;
    let mut rt = settings(s);
    let status = |rt: &rune::Runtime<State>, key: &str, words: &str| {
        let el = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        assert_eq!(el.role, "status");
        assert_eq!(el.text.as_deref(), Some(words));
    };
    status(&rt, "scout-log-loading", "Reading what Scout saw…");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("scout-saw-refresh") && e.focusable));
    click_key(&mut rt, "scout-saw-refresh");
    status(&rt, "scout-log-refused", "What Scout saw could not be read. Try Refresh.");
    rt.update(|s, _| {
        s.scout.log_loading = false;
        s.scout.log = Some(Ok(locust_core::scout::ScoutLogSnapshot { entries: vec![], held: vec![] }));
    });
    rt.frame(0.0);
    status(&rt, "scout-log-empty", "No looks yet in these 14 days.");
}

// case: ScoutSetting.tsx:257–261 — busy disables the field; a key from the last ready frame cannot save.
#[test]
fn the_scout_goal_cannot_focus_or_save_after_the_request_becomes_pending() {
    let mut s = state();
    s.scout.goal_draft = Some(TextEdit::new("Keep my edit"));
    let mut rt = settings(s);
    click_key(&mut rt, "scout-goal-input");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("scout-goal-input") && e.focused));
    rt.state.scout.setting_busy = true; // change after the key target was drawn
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods { ctrl: true, ..Default::default() } });
    rt.frame(0.0);
    assert_eq!(rt.state.scout.goal_draft.as_ref().map(|draft| draft.text.as_str()), Some("Keep my edit"));
    assert!(rt.state.scout.goal_pending.is_none());
    rt.update(|_, _| {}); // commit the pending form
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    let goal = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("scout-goal-input"))
        .map(|(_, node)| node).expect("the pending textarea stays in the tree");
    assert!(goal.is_disabled());
    let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("scout-goal-input")).unwrap();
    assert!(!field.focusable);
    click_key(&mut rt, "scout-goal-input");
    rt.paste("must not be taken");
    rt.frame(0.0);
    assert_eq!(rt.state.scout.goal_draft.as_ref().unwrap().text, "Keep my edit");
}

#[test]
fn job231_d_scout_save_and_cancel_are_the_boxed_and_quiet_controls() {
    let mut s=state();
    s.scout.goal_draft=Some(TextEdit::new("Check made-up tests"));
    s.scout.notes_draft=Some(TextEdit::new("A made-up note"));
    let mut rt=settings(s);
    // ScoutSetting.tsx:263–264,278–279; shell.css:9095–9156.
    let l=Look::new(true);
    for pair in ["goal","notes"] {
        let all=rt.elements();
        let get=|key:&str|all.iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
        let save=get(&format!("scout-{pair}-save"));
        let cancel=get(&format!("scout-{pair}-cancel"));
        assert_eq!(save.fill,l.c("bg-control"));
        assert_eq!(save.border,l.c("border-control"));
        assert_eq!(save.border_width,1.0);
        assert_eq!(cancel.border_width,0.0);
        assert_eq!(cancel.fill,rune::Color::TRANSPARENT);
        let words=all.iter().find(|e|e.text.as_deref()==Some("Save") && e.path.starts_with(&save.path)).unwrap();
        assert_eq!(words.text_style.unwrap().size,l.ty.control.size);
        assert!((words.target[0]-save.target[0]-7.0).abs()<0.5);
        click_key(&mut rt,&format!("scout-{pair}-cancel"));
        assert!(rt.find(&format!("scout-{pair}-save")).is_none());
    }
}

// ScoutSetting.tsx:92,97,101,133–149,244–247; shell.css:25095,9095–9131.
#[test]
fn job233_scout_settings_controls_use_compact_control_seats() {
    let l = crate::look::controls::Look::new(true);
    let mut s=state();
    s.scout.state.as_mut().unwrap().settings.teammate_id=Some("fixture".into());
    let mut rt=rune::Runtime::with_text(s,|s,_|crate::settings_panel::view(s,&Palette::new(true)),
        (1240.0,2800.0),rune::Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES));
    rt.frame(0.0);
    let control = |rt:&rune::Runtime<State>,key:&str| rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
    let look=control(&rt,"scout-setting-look-now");
    let change=control(&rt,"scout-setting-change-model");
    let expected=l.ty.control.line_px()+10.0;
    for e in [&look,&change] {
        assert!((e.target[3]-expected).abs()<0.6,"{:?}",e.target);
        assert_eq!(e.fill,l.c("bg-control"));
        assert_eq!(e.border,l.c("border-control"));
        let words=rt.elements().into_iter().find(|words|words.path.starts_with(&format!("{}/",e.path)) && words.text.as_deref()==e.label.as_deref()).unwrap();
        assert!((e.target[2]-words.target[2]-14.0).abs()<0.6,"{:?} around {:?}",e.target,words.target);
        assert_eq!(words.text_style,Some(l.ty.control));
        // Compare the actual painted box, not merely the declared control type.
        let painted=rt.instances.iter().find(|i| i.params[1]!=rune::render::KIND_GLYPH
            && i.rect.iter().zip(e.rect).all(|(a,b)| (a-b).abs()<0.75)
            && i.border.iter().zip(l.c("border-control").premul(1.0)).all(|(a,b)| (a-b).abs()<0.001))
            .expect("compact boxed control paints its own edge");
        assert_eq!(painted.params[0],1.0);
        assert!((painted.rect[2]-words.rect[2]-14.0).abs()<0.6,"painted {:?} around {:?}",painted.rect,words.rect);

    }
    assert!((change.target[0]-look.target[0]-look.target[2]-6.0).abs()<0.6);
    click_key(&mut rt,"scout-saw-open");
    let hide=control(&rt,"scout-saw-hide"); let refresh=control(&rt,"scout-saw-refresh");
    assert_eq!(hide.fill,l.c("bg-control"));
    assert_eq!(refresh.fill,rune::Color::TRANSPARENT);
    assert!((refresh.target[0]-hide.target[0]-hide.target[2]-4.0).abs()<0.6);
    assert!((hide.target[3]-expected).abs()<0.6);
}

struct Job247ScoutProfile(std::path::PathBuf);
impl Drop for Job247ScoutProfile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[inline(never)]
fn job247_scout_window(store: &crate::store::Store) -> (
    Box<rune::Runtime<State>>,
    std::sync::Arc<locust_core::scout::scheduler::FakeScheduler>,
    std::sync::mpsc::Receiver<()>,
) {
    job248_scout_window_with_view(store, false)
}

#[inline(never)]
fn job248_scout_window_with_view(store: &crate::store::Store, full: bool) -> (
    Box<rune::Runtime<State>>,
    std::sync::Arc<locust_core::scout::scheduler::FakeScheduler>,
    std::sync::mpsc::Receiver<()>,
) {
    use std::sync::Arc;
    let scheduler = locust_core::scout::scheduler::FakeScheduler::new(0);
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.data = Some(store.clone());
    let host = Arc::new(locust_core::scout::host::ScoutHost::start_with_scheduler(store.clone(), scheduler.clone()));
    s.scout.host = Some(host);
    s.scout.host_root = Some(store.root().to_path_buf());
    let (wake, heard) = std::sync::mpsc::channel();
    let waker: rune::Waker = Arc::new(move || { let _ = wake.send(()); });
    crate::scout_cards::setup_wakers(&mut s, &waker);
    crate::scout_cards::request_refresh_state(&mut s);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while s.scout.state.is_none() {
        crate::scout_cards::poll(&mut s);
        if s.scout.state.is_none() {
            assert!(std::time::Instant::now() < until, "Scout's saved settings were not read");
            let _ = heard.recv_timeout(std::time::Duration::from_millis(20));
        }
    }
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let view: fn(&State, &mut rune::Cx<State>) -> rune::El = if full { crate::view } else {
        |s, _| crate::settings_panel::view(s, &Palette::new(true))
    };
    let size = if full { (1400.0, 1200.0) } else { (1240.0, 4800.0) };
    let mut rt = Box::new(rune::Runtime::with_text(s, view, size, rune::Env::new(true, 1.0), fonts));
    rt.frame(0.0);
    (rt, scheduler, heard)
}

fn job247_scout_answer(rt: &mut rune::Runtime<State>, wake: &std::sync::mpsc::Receiver<()>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.scout.setting_busy {
        rt.update_if(|s, _| crate::scout_cards::poll(s));
        if rt.state.scout.setting_busy {
            assert!(std::time::Instant::now() < until, "Scout's setting receipt did not land");
            let _ = wake.recv_timeout(std::time::Duration::from_millis(20));
        }
    }
    rt.invalidate();
    rt.frame(0.0);
}

fn job247_scout_press(rt: &mut rune::Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key));
    for _ in 0..10 { rt.frame(0.05); }
    click_key(rt, key);
}

// The portalled list is anchored after the trigger's new frame. Wait
// for the real layout/transition, then prove the pointer is over the
// option before clicking it, rather than treating find() as hit testing.
fn job247_scout_choose(rt: &mut rune::Runtime<State>, key: &str) {
    job247_scout_press(rt, "scout-every");
    rt.settle_all();
    for _ in 0..10 { rt.frame(0.05); }
    let option = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .expect("cadence option is mounted");
    let (x, y) = rt.find(key).unwrap();
    let picked = rt.element_at(x, y).expect("cadence option is visible");
    assert!(picked.path() == option.path || picked.path().starts_with(&(option.path.clone()+"/")),
        "cadence hit {:?} instead of {:?} at ({x},{y})", picked.path(), option.path);
    rt.pointer_move(x, y);
    rt.frame(0.016);
    click_key(rt, key);
    rt.frame(0.016);
    assert!(!rt.state.settings_panel.select.is_open("scout-every"), "a real choice closed the menu");
    assert!(rt.state.scout.setting_busy, "the different cadence actually started its worker");
}

// ScoutSetting.tsx:227–279, 316–348. Use a real host with fake time,
// no advancing its timers or looking at a repository. The next scheduled
// look's interval is owned by the same saved setting read on reopening.
#[test]
fn job247_scout_goal_notes_watch_and_cadence_survive_reopen_and_switch_off_clears_timer() {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Job247ScoutProfile(std::env::temp_dir().join(format!("locust-job247-scout-{}-{}", std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    let store = crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("scout.json"), serde_json::json!({
        "settings":{"on":true,"teammateId":"tm_fixture","everyMinutes":10,"watches":{"comments":false,"github":true}}
    }).to_string()).unwrap();
    let (mut rt, timer, wake) = job247_scout_window(&store);
    job247_scout_press(&mut rt, "scout-goal-input");
    rt.paste("Discard this draft");
    rt.frame(0.0);
    job247_scout_press(&mut rt, "scout-goal-cancel");
    assert!(rt.find("scout-goal-save").is_none());
    let kept = || {
        let host = locust_core::scout::host::ScoutHost::start_with_scheduler(store.clone(),
            locust_core::scout::scheduler::FakeScheduler::new(0));
        host.scout.state_checked().unwrap()
    };
    // Read the file directly while this host is mounted rather than register
    // a second active host merely to inspect one saved field.
    let disk = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(store.root().join("scout.json")).unwrap()).unwrap();
    assert!(disk()["settings"]["goal"].is_null());
    job247_scout_press(&mut rt, "scout-goal-input");
    rt.paste("Review the sample");
    rt.frame(0.0);
    job247_scout_press(&mut rt, "scout-goal-save");
    job247_scout_answer(&mut rt, &wake);
    assert_eq!(disk()["settings"]["goal"], "Review the sample");
    job247_scout_press(&mut rt, "scout-notes-input");
    rt.paste("Keep a sample note");
    rt.frame(0.0);
    job247_scout_press(&mut rt, "scout-notes-save");
    job247_scout_answer(&mut rt, &wake);
    assert_eq!(disk()["notes"][0], "Keep a sample note");
    job247_scout_press(&mut rt, "scout-watch-github");
    job247_scout_answer(&mut rt, &wake);
    assert_eq!(disk()["settings"]["watches"]["github"], false);
    job247_scout_choose(&mut rt, "scout-every-60");
    job247_scout_answer(&mut rt, &wake);
    assert_eq!(disk()["settings"]["everyMinutes"], 60);
    assert_eq!(timer.pending_count(), 1, "the actual Scout timer owner scheduled the selected cadence");
    drop(rt);
    assert_eq!(timer.pending_count(), 0, "dropping that owner clears its timer");
    let reopened = kept();
    assert_eq!(reopened.settings.goal.as_deref(), Some("Review the sample"));
    assert_eq!(reopened.notes, ["Keep a sample note"]);
    assert!(!reopened.settings.watches.github);
    assert_eq!(reopened.settings.every_minutes, 60);

    let (mut fresh, timer, wake) = job247_scout_window(&store);
    assert!(collect_rt_text(&fresh).contains("Every hour"));
    job247_scout_choose(&mut fresh, "scout-every-30");
    job247_scout_answer(&mut fresh, &wake);
    assert_eq!(timer.pending_count(), 1);
    job247_scout_press(&mut fresh, "scout-setting-switch");
    job247_scout_answer(&mut fresh, &wake);
    assert_eq!(timer.pending_count(), 0);
    assert_eq!(disk()["settings"]["on"], false);
    drop(fresh);
    let (after, _, _) = job247_scout_window(&store);
    assert!(after.find("scout-setting-switch").is_some());
    assert!(after.find("scout-goal-input").is_none());
}

fn job248_scout_choice(rt:&mut rune::Runtime<State>,trigger:&str,option:&str){
    job247_scout_press(rt,trigger);
    rt.settle_all();for _ in 0..10{rt.frame(0.05);}
    let row=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(option)).expect("real Scout option");
    let (x,y)=rt.find(option).unwrap();
    let hit=rt.element_at(x,y).expect("option visible");
    assert!(hit.path()==row.path||hit.path().starts_with(&(row.path.clone()+"/")));
    rt.pointer_move(x,y);rt.frame(0.016);
    click_key(rt,option);rt.frame(0.016);
    assert!(!rt.state.settings_panel.select.is_open(trigger));
    assert!(rt.state.scout.setting_busy);
}
fn job248_scout_log_landed(rt:&mut rune::Runtime<State>,wake:&std::sync::mpsc::Receiver<()>){
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.scout.log_loading{
        rt.update_if(|s,_|crate::scout_cards::poll(s));
        if rt.state.scout.log_loading{
            assert!(std::time::Instant::now()<until,"Scout log did not land");
            let _=wake.recv_timeout(std::time::Duration::from_millis(20));
        }
    }
    rt.invalidate();rt.frame(0.016);
}

// F1914: Electron shared/scout-log.ts:158–167 names each instant in its
// own historical local offset. Mount the real Settings log, including the
// lazy read and its second page, without changing the test program's TZ.
#[cfg(unix)]
#[test]
fn job255_the_mounted_scout_log_names_both_sides_of_the_clock_change() {
    const TEST: &str = "scout_setting::scout_setting_port_tests::job255_the_mounted_scout_log_names_both_sides_of_the_clock_change";
    if std::env::var_os("LOCUST_JOB255_SCOUT_UI_TIME_CHILD").is_none() {
        let result=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",TEST,"--nocapture"])
            .env("TZ","America/New_York").env("LOCUST_JOB255_SCOUT_UI_TIME_CHILD","1")
            .output().unwrap();
        let output=String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && output.contains("running 1 test"),"{output}{}",String::from_utf8_lossy(&result.stderr));
        return;
    }
    job255_scout_log_clock_change();
}

#[cfg(unix)]
#[inline(never)]
fn job255_scout_log_clock_change() {
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let root=Job247ScoutProfile(std::env::temp_dir().join(format!("locust-job255-scout-clock-{}-{}",
        std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
    let store=crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("scout.json"),serde_json::json!({"settings":{
        "on":true,"teammateId":"tm_fixture","everyMinutes":10,
        "watches":{"comments":false,"github":false,"teammates":false,"check":false}
    }}).to_string()).unwrap();
    let mut entries=Vec::new();
    for i in 0..31 {
        let at=match i {0=>"2026-10-31T16:00:00Z".into(),30=>"2026-11-01T17:00:00Z".into(),
            _=>format!("2026-11-01T16:{i:02}:00Z")};
        entries.push(serde_json::json!({"at":at,"looks":1,"raised":[],"aside":[],"off":[]}));
    }
    std::fs::write(store.root().join(locust_core::scout::store::SCOUT_LOG_FILE),
        serde_json::to_string(&entries).unwrap()).unwrap();
    let (mut rt,_timer,wake)=job247_scout_window(&store);
    rt.state.scout.host.as_ref().unwrap().deps.set_held_hook(std::sync::Arc::new(|_|Ok(vec![])));
    assert!(rt.state.scout.log.is_none(),"the log is read on Show");
    job247_scout_press(&mut rt,"scout-saw-open");
    job248_scout_log_landed(&mut rt,&wake);
    assert!(rt.find("scout-log-date-30").is_none(),"the older look is on page two");
    job255_scout_visible_date(&mut rt,"scout-log-date-0","The look at Sun Nov 1, 12:00 PM");
    rt.update(|_,tx|tx.scroll_key_to("scout-saw-more",0.0));rt.frame(0.016);
    click_key(&mut rt,"scout-saw-more");
    job255_scout_visible_date(&mut rt,"scout-log-date-30","The look at Sat Oct 31, 12:00 PM");
}

#[cfg(unix)]
#[inline(never)]
fn job255_scout_visible_date(rt:&mut rune::Runtime<State>,key:&str,want:&str) {
    rt.update(|_,tx|tx.scroll_into_view(key));
    for _ in 0..10 {rt.frame(0.05);}
    let shown=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).expect("mounted look date");
    assert!(shown.visible[2]>0.0&&shown.visible[3]>0.0,"{} is drawn in the scrolled log",key);
    assert_eq!(shown.text.as_deref(),Some(want));
}

// ScoutSetting.tsx:289–312,321–362,133–149. Real saved config and a
// real read of the kept look log; Look now's work itself is an explicit
// stand-in so no provider/command/network is started.
#[test]
fn job248_scout_other_watches_quiet_brief_and_real_log_pages_survive_fresh_settings(){
    use locust_core::scout::log::{ScoutLogEntry,ScoutLogAside,ScoutAsideWhy};
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let root=Job247ScoutProfile(std::env::temp_dir().join(format!("locust-job248-scout-{}-{}",
        std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
    let store=crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let work=root.0.join("work");std::fs::create_dir_all(&work).unwrap();
    std::fs::write(store.root().join("scout.json"),serde_json::json!({"settings":{
        "on":true,"teammateId":"tm_fixture","everyMinutes":10,
        "watches":{"comments":false,"github":false,"teammates":true,"check":false},
        "notify":true,"waitWhileWorking":true
    }}).to_string()).unwrap();
    let roster=serde_json::json!({"schemaVersion":1,"teammates":[
        {"teammateId":"tm_fixture","name":"Fixture Scout","role":"Custom","roleTitle":"Scout","hue":"teal","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"tm_helper","name":"Fixture helper","role":"Code & Migrations","hue":"coral","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}
    ],"missionOwners":{},"settings":{}});
    store.save_json("teammates.json",&roster).unwrap();
    let workspace=locust_core::workspace_settings::workspace_id_for(&work);
    locust_core::workspace_settings::write_settings(&store,&serde_json::json!({"checkCommands":{(workspace):"fixture-check"}})).unwrap();
    let setup=|rt:&mut rune::Runtime<State>|{
        rt.state.home.folder_path=Some(work.to_string_lossy().into_owned());
        rt.state.settings_panel.settings=locust_core::workspace_settings::load(&store).unwrap();
        rt.state.teammates=locust_core::native::parse_roster(&roster.to_string()).unwrap();
        rt.state.scout.host.as_ref().unwrap().deps.set_held_hook(std::sync::Arc::new(|_|Ok(vec![])));
        rt.invalidate();rt.frame(0.016);
    };
    let (mut rt,_timer,wake)=job247_scout_window(&store);
    setup(&mut rt);
    for (control,want) in [
        ("scout-watch-comments",true),("scout-watch-teammates",false),
        ("scout-watch-check",true),("scout-wait-working",false),("scout-notify",false),
    ]{
        job247_scout_press(&mut rt,control);job247_scout_answer(&mut rt,&wake);
        let node=rt.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some(control)).unwrap().1;
        assert_eq!(node.toggled(),Some(if want{rune::accesskit::Toggled::True}else{rune::accesskit::Toggled::False}),"{control}");
    }
    job248_scout_choice(&mut rt,"scout-quiet","scout-quiet-2");job247_scout_answer(&mut rt,&wake);
    job248_scout_choice(&mut rt,"scout-brief","scout-brief-7");job247_scout_answer(&mut rt,&wake);
    job247_scout_press(&mut rt,"scout-fixes-toggle");job247_scout_answer(&mut rt,&wake);
    job248_scout_choice(&mut rt,"scout-fixes-day","scout-fixes-day-3");job247_scout_answer(&mut rt,&wake);
    let kept=rt.state.scout.host.as_ref().unwrap().scout.state_checked().unwrap().settings;
    assert!(kept.watches.comments&&!kept.watches.teammates&&kept.watches.check);
    assert!(!kept.notify&&!kept.wait_while_working);
    assert_eq!(kept.quiet,Some(ScoutQuietHours{from:22,to:7}));
    assert_eq!(kept.brief_at,Some(7));
    let fixes=kept.fixes.unwrap();
    assert!(fixes.on&&fixes.per_day==3);
    assert_eq!(fixes.teammate_id.as_deref(),Some("tm_helper"));
    drop(rt);
    let (mut fresh,_timer,wake)=job247_scout_window(&store);
    setup(&mut fresh);
    assert!(collect_rt_text(&fresh).contains("10 PM to 7 AM"));
    assert!(collect_rt_text(&fresh).contains("At 7 AM"));
    assert!(collect_rt_text(&fresh).contains("At most 3 a day"));
    assert!(collect_rt_text(&fresh).contains("Fixture helper"));

    let log_path=store.root().join(locust_core::scout::store::SCOUT_LOG_FILE);
    let entries:Vec<_>=(0..35).map(|i|ScoutLogEntry{
        at:"2026-12-01T00:00:00.000Z".into(),until:None,looks:1,
        skipped_quiet_hours:false,raised:vec![],
        aside:if i%2==0{vec![ScoutLogAside{key:format!("fixture:{i}"),said:"A made-up quiet entry".into(),why:ScoutAsideWhy::Told}]}else{vec![]},
        off:vec![],github_unread:false,github:None,away:false,
    }).map(|e|e.to_json()).collect();
    std::fs::write(&log_path,serde_json::to_string(&entries).unwrap()).unwrap();
    assert!(fresh.state.scout.log.is_none(),"no read before Show");
    job247_scout_press(&mut fresh,"scout-saw-open");job248_scout_log_landed(&mut fresh,&wake);
    assert!(fresh.find("scout-saw-entry-29").is_some());
    assert!(fresh.find("scout-saw-entry-30").is_none());
    fresh.update(|_,tx|tx.scroll_key_to("scout-saw-more",0.0));fresh.frame(0.016);
    click_key(&mut fresh,"scout-saw-more");
    assert!(fresh.find("scout-saw-entry-34").is_some());
    job247_scout_press(&mut fresh,"scout-saw-aside-only");
    assert!(fresh.find("scout-saw-entry-17").is_some());
    assert!(fresh.find("scout-saw-entry-18").is_none());
    std::fs::write(&log_path,"{unreadable fixture").unwrap();
    job247_scout_press(&mut fresh,"scout-saw-refresh");job248_scout_log_landed(&mut fresh,&wake);
    assert!(collect_rt_text(&fresh).contains("What Scout saw could not be read. Try Refresh."));
    std::fs::write(&log_path,serde_json::to_string(&entries).unwrap()).unwrap();
    job247_scout_press(&mut fresh,"scout-saw-refresh");job248_scout_log_landed(&mut fresh,&wake);
    assert!(fresh.find("scout-saw-entry-17").is_some());
    job247_scout_press(&mut fresh,"scout-saw-hide");
    assert!(fresh.find("scout-saw-open").is_some());

    let response=fresh.state.scout.host.as_ref().unwrap().scout.state_checked().unwrap();
    let (asked,heard)=std::sync::mpsc::channel();
    fresh.state.scout.look_work_for_test=Some(std::sync::Arc::new(move||{
        asked.send(()).unwrap();let mut st=response.clone();st.model_said=Some("Fixture look answered".into());st
    }));
    job247_scout_press(&mut fresh,"scout-setting-look-now");job247_scout_answer(&mut fresh,&wake);
    heard.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(collect_rt_text(&fresh).contains("Last look: Fixture look answered"));
    assert!(heard.try_recv().is_err(),"one look press");
}

// ScoutSetting.tsx:247 enters the existing teammate editor; :42 saves the
// selected fixes teammate. Exercise both through the real window and reopen
// the profile, not by assigning the resulting in-memory selection.
#[test]
fn job248_scout_change_model_and_choose_different_fixes_teammate_reopen(){
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let root=Job247ScoutProfile(std::env::temp_dir().join(format!("locust-job248-scout-model-{}-{}",
        std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
    let store=crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let work=root.0.join("work");std::fs::create_dir_all(&work).unwrap();
    std::fs::write(store.root().join("scout.json"),serde_json::json!({"settings":{
        "on":true,"teammateId":"tm_fixture","everyMinutes":10,
        "watches":{"comments":false,"github":false,"teammates":false,"check":true},
        "fixes":{"on":true,"teammateId":"tm_helper","perDay":2}
    }}).to_string()).unwrap();
    let roster=serde_json::json!({"schemaVersion":1,"teammates":[
        {"teammateId":"tm_fixture","name":"Fixture Scout","role":"Custom","roleTitle":"Scout","hue":"teal","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"fixture-old","mode":"ask"}},
        {"teammateId":"tm_helper","name":"Fixture helper","role":"Code & Migrations","hue":"coral","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"tm_other","name":"Fixture alternate","role":"Docs & QA","hue":"blue","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}
    ],"missionOwners":{},"settings":{}});
    store.save_json("teammates.json",&roster).unwrap();
    let workspace=locust_core::workspace_settings::workspace_id_for(&work);
    locust_core::workspace_settings::write_settings(&store,&serde_json::json!({"checkCommands":{(workspace):"fixture-check"}})).unwrap();
    let setup=|rt:&mut rune::Runtime<State>|{
        rt.state.engine=Some(locust_core::native::Kind::Native);
        rt.state.home.folder_path=Some(work.to_string_lossy().into_owned());
        rt.state.settings_panel.settings=locust_core::workspace_settings::load(&store).unwrap();
        let saved=locust_core::people::team(&store).unwrap();
        rt.state.teammates=locust_core::native::parse_roster(&saved.to_string()).unwrap();
        assert_eq!(rt.state.teammates.len(),3,"fixture roster is valid");
        rt.state.models.insert(crate::LEDGER_TARGET.into(),vec![locust_core::engine::Models{
            teammate:None,runtime:"codex".into(),model:None,effort:None,
            models:vec![
                locust_core::engine::Model{id:"fixture-old".into(),name:"Fixture old model".into(),efforts:vec![]},
                locust_core::engine::Model{id:"gpt-6-luna".into(),name:"GPT-6 Luna".into(),efforts:vec!["low".into(),"medium".into(),"high".into()]},
            ]
        }]);
        rt.invalidate();rt.frame(0.016);
    };
    let (mut rt,_timer,wake)=job248_scout_window_with_view(&store,true);
    setup(&mut rt);
    assert!(collect_rt_text(&rt).contains("It reads with Fixture Old."));
    job248_scout_choice(&mut rt,"scout-fixes-mate","scout-fixes-mate-tm_other");
    job247_scout_answer(&mut rt,&wake);
    assert_eq!(rt.state.scout.host.as_ref().unwrap().scout.state_checked().unwrap()
        .settings.fixes.unwrap().teammate_id.as_deref(),Some("tm_other"));
    assert!(collect_rt_text(&rt).contains("Fixture alternate"));
    job247_scout_press(&mut rt,"scout-setting-change-model");
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Team));
    // Change model opens via the checked roster worker, not the first frame.
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.0);
    assert!(rt.find("team-model-change").is_some(),"real teammate editor");
    job247_scout_press(&mut rt,"team-model-change");
    rt.settle_all();
    for _ in 0..10 {rt.frame(0.05);}
    job247_scout_press(&mut rt,"model-codex-gpt-6-luna");
    assert!(collect_rt_text(&rt).contains("GPT-6 Luna"));
    job247_scout_press(&mut rt,"team-save");
    crate::people_panel::wait_form_write_test(&mut rt);
    let saved=locust_core::people::team(&store).unwrap();
    let picked=saved["teammates"].as_array().unwrap().iter()
        .find(|entry|entry["teammateId"]=="tm_fixture").unwrap();
    assert_eq!(picked["route"]["model"],"gpt-6-luna");
    assert!(rt.find("team-save").is_none(),"saved editor closes");
    assert!(saved["teammates"].as_array().unwrap().iter().filter(|entry|entry["teammateId"]!="tm_fixture")
        .all(|entry|entry["route"]["model"]=="account-default"),"only Scout's route changed");
    drop(rt);
    let (mut fresh,_timer,_wake)=job248_scout_window_with_view(&store,true);
    setup(&mut fresh);
    assert!(collect_rt_text(&fresh).contains("It reads with GPT-6 Luna."));
    assert!(!collect_rt_text(&fresh).contains("It reads with Fixture Old."));
    assert!(collect_rt_text(&fresh).contains("Fixture alternate"));
    assert_eq!(fresh.state.scout.host.as_ref().unwrap().scout.state_checked().unwrap()
        .settings.fixes.unwrap().teammate_id.as_deref(),Some("tm_other"));
}

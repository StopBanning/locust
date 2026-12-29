//! Mounted routine schedule controls, through the shelf's Edit and Save.
use super::*;
use rune::{ElementInfo, Env, Runtime};

struct Fixture {
    root: PathBuf,
    store: crate::store::Store,
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}
impl Fixture {
    fn new(schedule: Value) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("locust-schedule-editor-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[
            {"teammateId":"codec","name":"Codec","role":"Code","hue":"lime","createdAt":"2026-09-05T05:00:00Z",
             "folder":root,"route":{"runtime":"codex","model":"account-default","mode":"ask"}}
        ]})).unwrap();
        store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[{
            "routineId":"rt_fixture","name":"Schedule fixture","teammateId":"codec",
            "steps":["Read the fixture"],"learnedFrom":[],"runs":0,"createdAt":"2026-09-05T05:00:00Z",
            "route":{"runtime":"codex","mode":"ask"},"schedule":schedule
        }]})).unwrap();
        Self { root, store }
    }
    fn saved(&self) -> Value { crate::routines::list(&self.store).unwrap()["routines"][0]["schedule"].clone() }
}
#[inline(never)]
fn window(f: &Fixture) -> Box<Runtime<State>> {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.data = Some(f.store.clone());
    s.routines.file = crate::routines::list(&f.store).unwrap();
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.reduced_motion.set(true);
    let mut rt = Box::new(Runtime::new(s, crate::view, (1215.0, 1600.0), Env::new(true, 1.0)));
    settle(&mut rt);
    rt
}
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..15 { rt.frame(0.04); }
}
fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}
fn present(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}
fn words(rt: &Runtime<State>, said: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(said))
}
fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing clickable {key}"));
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(rt);
}
fn open(rt: &mut Runtime<State>) {
    press(rt, "routine-edit-rt_fixture");
    assert!(present(rt, "routine-editor"));
}
fn save(rt: &mut Runtime<State>) {
    press(rt, "routine-save");
    rt.update(|s,_| wait_for_write_test(s));
    settle(rt);
    assert!(!present(rt, "routine-editor"), "Save must land: {}", rt.state.routines.error);
}
fn replace(rt: &mut Runtime<State>, key: &str, text: &str) {
    press(rt, key);
    assert!(element(rt, key).focused);
    rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: rune::Mods {
        cmd: true, ctrl: !cfg!(target_os="macos"), ..Default::default()
    }});
    rt.paste(text);
    settle(rt);
    assert!(element(rt, key).focused);
    let actual = if key == "routine-schedule-once-time" { &rt.state.routines.once_time.text }
        else { &rt.state.routines.fields[1].text };
    assert_eq!(actual, text);
}

// RoutineDialog.tsx:610–620, shared/routine-schedule.ts:35,59. A saved
// 3-hour legacy value is allowed although it is not a fresh picker choice.
#[test]
fn job249_every_picker_has_six_choices_and_only_a_deliberate_pick_changes_legacy_hours() {
    let f = Fixture::new(json!({"kind":"every","hours":3}));
    let mut rt = window(&f);
    open(&mut rt);
    let trigger = element(&rt, ROUTINE_EVERY);
    assert_eq!(trigger.role, "combobox");
    assert_eq!(trigger.label.as_deref(), Some("Hours between runs"));
    assert_eq!((trigger.rect[3], trigger.radius, trigger.border_width), (34.0, 8.0, 1.0));
    assert!(words(&rt, "3 hours"), "out-of-list value must still be readable");
    press(&mut rt, "routine-schedule-kind-every");
    press(&mut rt, ROUTINE_EVERY);
    let options: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.role=="option" &&
        e.key.as_deref().is_some_and(|key| key.starts_with("routine-schedule-hours-")))
        .map(|e| e.label.unwrap()).collect();
    assert_eq!(options, ["1 hour","2 hours","4 hours","8 hours","12 hours","24 hours"]);
    assert!(element(&rt, ROUTINE_EVERY).focused);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(!present(&rt, "routine-schedule-value-every-menu"));
    assert!(words(&rt, "3 hours"));
    save(&mut rt);
    assert_eq!(f.saved(), json!({"kind":"every","hours":3}));
    drop(rt);

    let mut rt = window(&f);
    open(&mut rt);
    assert!(words(&rt, "3 hours"));
    press(&mut rt, ROUTINE_EVERY);
    press(&mut rt, "routine-schedule-hours-8");
    assert!(words(&rt, "8 hours"));
    assert!(element(&rt, ROUTINE_EVERY).focused);
    assert!(!present(&rt, "routine-schedule-value-every-menu"));
    save(&mut rt);
    assert_eq!(f.saved(), json!({"kind":"every","hours":8}));
    drop(rt);
    let mut fresh = window(&f);
    open(&mut fresh);
    assert!(words(&fresh, "8 hours"));
    press(&mut fresh, ROUTINE_EVERY);
    fresh.key(rune::Key::Down.into());
    fresh.frame(0.04);
    fresh.key(rune::Key::Enter.into());
    settle(&mut fresh);
    assert!(words(&fresh, "12 hours"));
    assert!(element(&fresh, ROUTINE_EVERY).focused);
    save(&mut fresh);
    assert_eq!(f.saved(), json!({"kind":"every","hours":12}));
}

// RoutineDialog.tsx:622–635, 659–670: only complete valid times are
// adopted; a typed invalid draft must not change the last complete value.
#[test]
fn job249_daily_and_weekly_times_keep_the_last_valid_value_and_real_days() {
    let f = Fixture::new(json!({"kind":"daily","at":"09:00"}));
    let mut rt = window(&f);
    open(&mut rt);
    let key = "routine-schedule-value-daily";
    assert_eq!(element(&rt,key).label.as_deref(), Some("Time of day"));
    replace(&mut rt,key,"17:25");
    replace(&mut rt,key,"25:99");
    // shared/routine-schedule.ts:40: an incomplete hour is not a value
    // even if the generic clock parser happens to accept white space.
    replace(&mut rt,key," 9:00");
    save(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"daily","at":"17:25"}));
    drop(rt);
    let mut rt = window(&f);
    open(&mut rt);
    assert_eq!(rt.state.routines.fields[1].text, "17:25");
    press(&mut rt, "routine-schedule-kind-weekly");
    let key = "routine-schedule-value-weekly";
    assert_eq!(element(&rt,key).label.as_deref(), Some("Time of day"));
    replace(&mut rt,key,"19:35");
    press(&mut rt,"routine-schedule-day-6");
    save(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"weekly","days":[1,2,3,4,5,6],"at":"19:35"}));
}

// RoutineDialog.tsx:673–689, 762–767: the folder's typed draft and the
// saved valid schedule are separate; Save keeps the last valid folder.
#[test]
fn job249_invalid_file_folder_is_said_in_mono_before_save_and_keeps_last_valid() {
    let f = Fixture::new(json!({"kind":"files","folder":"inbox"}));
    let mut rt = window(&f);
    open(&mut rt);
    let key = "routine-schedule-value-files";
    assert_eq!(element(&rt,key).label.as_deref(), Some("The folder it watches"));
    let before = element(&rt,key).path;
    replace(&mut rt,key,"next/box");
    assert!(!present(&rt,"routine-files-invalid"));
    replace(&mut rt,key,"../other");
    let warning = element(&rt,"routine-files-invalid");
    assert_eq!(warning.text.as_deref(),Some("A folder inside the project, by name, such as inbox."));
    assert_eq!(warning.text_style,Some(type_::BODY_INHERITED.mono().lh(type_::BODY_INHERITED.size * 1.55)));
    assert_eq!(warning.text_color,Some(crate::look::controls::Look::new(true).c("text-muted")));
    assert_eq!(element(&rt,key).path,before);
    assert!(element(&rt,key).focused);
    save(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"files","folder":"next/box"}));
    drop(rt);
    let mut fresh = window(&f);
    open(&mut fresh);
    assert!(!present(&fresh,"routine-files-invalid"));
    assert_eq!(fresh.state.routines.fields[1].text,"next/box");
}

// RoutineDialog.tsx:708–725. A passed time is not a disabled Save; the
// message follows the last valid local date and time rather than an invalid draft.
#[test]
fn job249_once_past_notice_follows_the_valid_local_date_and_time() {
    let past = "2001-01-01T09:00";
    let future = (chrono::Local::now().date_naive() + chrono::Duration::days(2))
        .format("%Y-%m-%dT19:25").to_string();
    let f = Fixture::new(json!({"kind":"once","on":past}));
    let mut rt = window(&f);
    open(&mut rt);
    let date = "routine-schedule-value-once";
    let time = "routine-schedule-once-time";
    assert_eq!(element(&rt,"routine-schedule-once-clock").label.as_deref(), Some("Date and time"));
    assert_eq!(element(&rt,date).label.as_deref(), Some("Date"));
    assert_eq!(element(&rt,time).label.as_deref(), Some("Time of day"));
    let date_box = element(&rt,date).rect;
    let time_box = element(&rt,time).rect;
    assert_eq!(date_box[1], time_box[1]);
    assert!(date_box[0]+date_box[2] <= time_box[0]);
    assert_eq!(element(&rt,"routine-once-past").text.as_deref(),
        Some("That time has passed, so it will not run on its own."));
    assert!(element(&rt,"routine-save").focusable);
    press(&mut rt,"routine-schedule-kind-once");
    assert_eq!(rt.state.routines.fields[1].text,&past[..10]);
    assert_eq!(rt.state.routines.once_time.text,&past[11..]);
    replace(&mut rt,date,&future[..10]);
    assert!(!present(&rt,"routine-once-past"));
    replace(&mut rt,time,&future[11..]);
    replace(&mut rt,time,"25:99");
    assert!(!present(&rt,"routine-once-past"));
    save(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"once","on":future}));
    drop(rt);

    let next = (chrono::Local::now().date_naive() + chrono::Duration::days(3))
        .format("%Y-%m-%dT19:25").to_string();
    let mut fresh = window(&f);
    open(&mut fresh);
    assert!(!present(&fresh,"routine-once-past"));
    assert_eq!(fresh.state.routines.fields[1].text,&future[..10]);
    assert_eq!(fresh.state.routines.once_time.text,&future[11..]);
    replace(&mut fresh,date,&next[..10]);
    replace(&mut fresh,date,"2026-02-30");
    // onceMoment's JS Date constructor maps years 0–99 to 1900–1999,
    // and the subsequent exact year check refuses that rollover.
    replace(&mut fresh,date,"0001-01-01");
    assert!(!present(&fresh,"routine-once-past"));
    save(&mut fresh);
    assert_eq!(f.saved(),json!({"kind":"once","on":next}));
    drop(fresh);

    let mut fresh = window(&f);
    open(&mut fresh);
    assert_eq!(fresh.state.routines.fields[1].text,&next[..10]);
    assert_eq!(fresh.state.routines.once_time.text,&next[11..]);
    replace(&mut fresh,date,&past[..10]);
    replace(&mut fresh,time,&past[11..]);
    assert!(present(&fresh,"routine-once-past"));
    save(&mut fresh);
    assert_eq!(f.saved(),json!({"kind":"once","on":past}));
}

// A real assistive client may queue several SetValue requests before the
// next draw. Unlike keyboard/paste routing, Rune does not commit between
// these accessibility requests (frame.rs:568–587). Its focus synchronization
// visits every input accessor at commit, which would otherwise hide the need
// for the focused time seat to retain its own previous complete value.
fn ax_value(rt: &mut Runtime<State>, key: &str, value: &str) {
    assert!(rt.accessibility_action(key, rune::accesskit::Action::SetValue,
        Some(rune::accesskit::ActionData::Value(value.into()))));
}
fn ax_save_in_this_frame(rt: &mut Runtime<State>) {
    assert!(rt.accessibility_action("routine-save", rune::accesskit::Action::Click, None));
    rt.frame(0.04);
    rt.update(|s,_| wait_for_write_test(s));
    settle(rt);
    assert!(!present(rt,"routine-editor"), "Save must land: {}", rt.state.routines.error);
}

#[test]
fn job249_once_accessible_edits_before_a_draw_keep_the_intervening_valid_time() {
    let date = (chrono::Local::now().date_naive() + chrono::Duration::days(2))
        .format("%Y-%m-%d").to_string();
    let f = Fixture::new(json!({"kind":"once","on":format!("{date}T09:00")}));
    let mut rt = window(&f);
    open(&mut rt);
    let time = "routine-schedule-once-time";
    press(&mut rt,time);
    assert!(element(&rt,time).focused);
    // Keep focus on the time; neither AX action requires a focus transition.
    // The next valid parse must survive the very next invalid edit.
    ax_value(&mut rt,time,"18:45");
    ax_value(&mut rt,time,"25:99");
    ax_save_in_this_frame(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"once","on":format!("{date}T18:45")}));
    drop(rt);
    let mut fresh = window(&f);
    open(&mut fresh);
    assert_eq!(fresh.state.routines.once_time.text,"18:45");
}

#[test]
fn job249_accessible_save_before_a_draw_uses_the_current_valid_clock() {
    let f = Fixture::new(json!({"kind":"daily","at":"09:00"}));
    let mut rt = window(&f);
    open(&mut rt);
    let key = "routine-schedule-value-daily";
    press(&mut rt,key);
    assert!(element(&rt,key).focused);
    // AX Click uses the actual Save press handler and does not move focus
    // first (a11y/actions.rs:60; runtime/input/action.rs:450–455).
    ax_value(&mut rt,key,"16:35");
    ax_save_in_this_frame(&mut rt);
    assert_eq!(f.saved(),json!({"kind":"daily","at":"16:35"}));
    drop(rt);
    let mut fresh = window(&f);
    open(&mut fresh);
    assert_eq!(fresh.state.routines.fields[1].text,"16:35");
}

#[test]
fn job253_routine_save_omits_blank_step_seats_and_keeps_the_right_handoff() {
    let f=Fixture::new(Value::Null);
    let mut rt=window(&f);
    open(&mut rt);
    press(&mut rt,"routine-step-add");
    press(&mut rt,"routine-step-add");
    ax_value(&mut rt,"routine-step-2","  Then read the notes  ");
    settle(&mut rt);
    press(&mut rt,"routine-step-ok-2");
    assert!(element(&rt,"routine-save").focusable);
    save(&mut rt);
    let row=crate::routines::list(&f.store).unwrap()["routines"][0].clone();
    assert_eq!(row["steps"],json!(["Read the fixture","Then read the notes"]));
    assert_eq!(row["handOffs"][1]["askFirst"],true);
}


// Electron RoutineDialog.tsx:622–634,659–669,710–720; shell.css:10821–10830
// gives every .lc-input its surface and primary ink. Look at the glyph
// instances inside the real input, not just its value or declared colour.
fn schedule_control_paints_its_words(rt: &Runtime<State>, key: &str, surface: &str, dark: bool) {
    let [x, y, w, h] = element(rt, key).rect;
    let surface_rect = element(rt, surface).rect;
    let look = crate::look::controls::Look::new(dark);
    let close = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a,b)| (*a-b).abs() < 0.005);
    let ink = look.c("text-primary");
    let ground = look.c("bg-raised");
    let painted_surface = rt.instances.iter().find(|i| {
        i.rect.iter().zip(surface_rect).all(|(a,b)| (*a-b).abs() < 0.75)
            && [ground.premul(1.0), ground.premul_srgb(1.0)].iter().any(|c| close(*c, i.fill))
    }).expect("the input's surface is actually painted");
    let mut count = 0;
    for glyph in rt.instances.iter().filter(|i| {
        let [gx, gy, gw, gh] = i.rect;
        i.params[1] == rune::render::KIND_GLYPH && gx >= x - 1.0 && gx + gw <= x+w+1.0
            && gy >= y - 1.0 && gy+gh <= y+h+1.0
    }) {
        count += 1;
        assert!([ink.premul(1.0), ink.premul_srgb(1.0)].iter().any(|c| close(*c, glyph.fill)),
            "{key} dark={dark}: visible glyph paint {:?}, not the primary ink", glyph.fill);
        assert!(glyph.fill[..3].iter().zip(&painted_surface.fill[..3]).any(|(a,b)| (*a-*b).abs() > 0.3),
            "{key} dark={dark}: glyph and its painted background must have contrast");
    }
    assert!(count >= 4, "{key} dark={dark}: date/time glyphs really drawn ({count})");
}

#[test]
fn job259_once_date_and_time_remain_visible_when_picked_and_edited_in_both_themes() {
    for dark in [false, true] {
        let fixture = Fixture::new(json!({"kind":"weekly","days":[1],"at":"09:00"}));
        let mut rt = window(&fixture);
        rt.update(move |s, _| s.appearance = Some(dark));
        settle(&mut rt);
        open(&mut rt);
        for kind in ["weekly", "daily"] {
            if kind == "daily" { press(&mut rt, "routine-schedule-kind-daily"); }
            let key = format!("routine-schedule-value-{kind}");
            schedule_control_paints_its_words(&rt, &key, &key, dark);
        }
        press(&mut rt, "routine-schedule-kind-once");
        let date = "routine-schedule-value-once";
        let time = "routine-schedule-once-time";
        let shell = "routine-schedule-once-clock";
        schedule_control_paints_its_words(&rt, date, shell, dark);
        schedule_control_paints_its_words(&rt, time, shell, dark);

        let tomorrow = (chrono::Local::now().date_naive() + chrono::Duration::days(2))
            .format("%Y-%m-%d").to_string();
        replace(&mut rt, date, &tomorrow);
        replace(&mut rt, time, "19:25");
        assert_eq!(element(&rt, date).text.as_deref(), Some(tomorrow.as_str()));
        assert_eq!(element(&rt, time).text.as_deref(), Some("19:25"));
        schedule_control_paints_its_words(&rt, date, shell, dark);
        schedule_control_paints_its_words(&rt, time, shell, dark);
        assert_eq!(fixture.saved(), json!({"kind":"weekly","days":[1],"at":"09:00"}),
            "all choices and edits were only in the open form");
    }
}

// RoutineDialog.tsx:491–505: open Select before choosing a hand-off; opening
// alone must not alter the draft. A cancellation is not a save.
#[test]
fn job259_step_owner_opens_before_it_changes_and_cancel_keeps_saved_bytes() {
    let f = Fixture::new(Value::Null);
    let mut record = crate::routines::list(&f.store).unwrap();
    record["routines"][0]["handOffs"] = json!([{"check": true}]);
    f.store.save_json("routines.json", &record).unwrap();
    let path = f.store.root().join("routines.json");
    let before = std::fs::read(&path).unwrap();

    let mut rt = window(&f);
    open(&mut rt);
    let owner = rt.state.routines.entry["teammateId"].as_str().unwrap().to_owned();
    let first_other = rt.state.teammates.iter().find(|mate| mate.id != owner).expect("another teammate");
    let (other_id, other_name) = (first_other.id.clone(), first_other.name.clone());
    let hand_offs = rt.state.routines.entry["handOffs"].clone();
    let key = "routine-step-who-0";
    press(&mut rt, key);
    assert_eq!(rt.state.routines.entry["handOffs"], hand_offs,
        "merely opening the step owner's picker cannot reassign the step");
    assert_eq!(element(&rt, key).role, "combobox");
    assert_eq!(element(&rt, key).expanded, Some(true));

    let options: Vec<_> = rt.elements().into_iter().filter(|e|
        !e.exiting && e.role == "option").collect();
    let option = options.iter().find(|e| e.label.as_deref() == Some(other_name.as_str()))
        .expect("the first other teammate is offered");
    assert!(options.first().unwrap().rect[1] < option.rect[1],
        "the routine's usual runner is offered before another teammate");
    assert!(options.first().unwrap().item_selected);
    press(&mut rt, option.key.as_deref().expect("the option has a pointer seat"));
    assert_eq!(rt.state.routines.entry["handOffs"][0]["teammateId"], other_id.as_str());
    assert_eq!(rt.state.routines.entry["handOffs"][0]["check"], true);
    assert_eq!(element(&rt, key).expanded, Some(false));

    press(&mut rt, "routine-editor-cancel");
    assert!(!present(&rt, "routine-editor"));
    assert_eq!(std::fs::read(&path).unwrap(), before, "Cancel does not write the routine");
    drop(rt);

    let mut fresh = window(&f);
    open(&mut fresh);
    assert_eq!(fresh.state.routines.entry["handOffs"], hand_offs);
}

/// A pick from a list drawn before a step was taken out or added belongs to a step that has moved: nobody is changed.
#[test]
fn a_step_owner_picked_from_a_list_drawn_before_the_steps_moved_changes_nobody() {
    let f = Fixture::new(Value::Null);
    let mut rt = window(&f);
    open(&mut rt);
    for _ in 0..2 { press(&mut rt, "routine-step-add"); }
    let (_, drawn) = step_owner_options(&rt.state, 1);
    let before = rt.state.routines.entry["handOffs"].clone();
    press(&mut rt, "routine-step-remove-0");
    assert_eq!(rt.state.routines.steps.len(), 2, "step 2 is there still, and is another step");
    rt.update(|s, _| drawn.choose(s, 1));
    assert_eq!(rt.state.routines.entry["handOffs"][1]["teammateId"], before[1]["teammateId"]);
    let (_, drawn) = step_owner_options(&rt.state, 1);
    rt.update(|s, _| drawn.choose(s, 1));
    assert!(rt.state.routines.entry["handOffs"][1]["teammateId"].is_string(), "a list drawn now is followed");
}

// A Save receipt can close the real editor while the person has a select
// open. Opening it was not a draft edit, but no open picker may outlive the
// editor. Deliberate Save here writes only the fixture's own routine.
#[test]
fn job259_pending_routine_save_closes_its_open_owner_picker() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let f = Fixture::new(Value::Null);
    let mut rt = window(&f);
    open(&mut rt);

    let (entered, started) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    rt.state.routines.write_gate = Some(Arc::new(move || {
        entered.send(()).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    assert!(element(&rt, "routine-save").focusable);
    press(&mut rt, "routine-save");
    started.recv_timeout(Duration::from_secs(30)).unwrap();

    let key = "routine-step-who-0";
    let original = rt.state.routines.entry["handOffs"].clone();
    press(&mut rt, key);
    assert_eq!(element(&rt, key).expanded, Some(true));
    assert!(present(&rt, "routine-step-who-0-menu"));
    assert_eq!(rt.state.routines.entry["handOffs"], original);

    release.send(()).unwrap();
    rt.update(|s, _| wait_for_write_test(s));
    settle(&mut rt);
    assert!(!present(&rt, "routine-editor"));
    assert!(!present(&rt, "routine-step-who-0-menu"));
    assert!(!rt.state.settings_panel.select.is_open(key), "the accepted Save's closing editor returned its picker");
    let written = crate::routines::list(&f.store).unwrap();
    assert_eq!(written["routines"].as_array().unwrap().len(), 1);
    assert_eq!(written["routines"][0]["routineId"], "rt_fixture");
    assert!(written["routines"][0]["handOffs"][0]["teammateId"].is_null());

    open(&mut rt);
    assert_eq!(element(&rt, key).expanded, Some(false));
    assert!(!present(&rt, "routine-step-who-0-menu"));
}

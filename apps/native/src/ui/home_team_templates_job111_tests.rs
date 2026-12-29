use super::*;
use locust_core::bot_rig::FaceActivity;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

fn home(ready: bool) -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    if ready { crate::scenes::seed_picture_agents(&mut s); }
    s.home.splash_open = false;
    s.status = "An existing window receipt.".into();
    s
}

fn render(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1400.0, 2400.0), rune::Env::new(true, 1.0));
    for _ in 0..5 { rt.frame(0.05); }
    rt
}

fn item(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn disabled(rt: &rune::Runtime<State>, key: &str) -> bool {
    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key { return Some(node); }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key).and_then(|node| node["states"].as_array())
        .is_some_and(|states| states.iter().any(|state| state == "disabled"))
}

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn with_store(s: &mut State) -> (Fixture, mpsc::Receiver<()>) {
    let root = std::env::temp_dir().join(format!("locust-job111-template-{}", native::uuid_v4().unwrap()));
    s.data = Some(store::Store::new(root.join("native"), root.join("electron")).unwrap());
    let (wake, ready) = mpsc::channel();
    s.team.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    (Fixture(root), ready)
}

fn settle(rt: &mut rune::Runtime<State>, ready: &mpsc::Receiver<()>) {
    ready.recv_timeout(Duration::from_secs(3)).expect("template worker must wake the window");
    rt.update(|s, _| assert!(poll_templates(s), "the real Home poll must consume the receipt"));
    rt.frame(0.016);
}

// case: FirstLaunch.tsx:309,430–432 — discover agents before offering any team, then show the empty roster's template section.
#[test]
fn draws_templates_only_after_agent_discovery_is_ready() {
    let mut rt = render(home(false));
    assert!(item(&rt, "home-templates").is_none());
    rt.update(|s, _| crate::scenes::seed_picture_agents(s));
    rt.frame(0.016);
    assert_eq!(item(&rt, "home-templates").unwrap().label.as_deref(), Some("Start with a team"));
}

// case: TeamTemplates.tsx:54–82 and team-templates.ts:57–79 — one named button includes the entire cast with their individual bot looks.
#[test]
fn home_template_cards_are_whole_named_buttons_with_the_real_cast() {
    let rt = render(home(true));
    let card = item(&rt, "home-template-software").expect("entire software card");
    assert_eq!(card.role, "button");
    assert_eq!(card.label.as_deref(), Some("Start with the Build software team: Wren, Juno, Atlas"));
    for (name, shape) in [("Wren", "droid"), ("Juno", "cat"), ("Atlas", "hexagon")] {
        let key = format!("home-template-software-{name}");
        let look = crate::look::faces::drawn_look(&key).expect("a real bot rather than an initial");
        assert_eq!(look.0, shape, "{name}");
    }
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Add this team")));
}

// case: TeamTemplates.tsx:48–50 and App.tsx:10090–10093 — the named New teammate chip opens the real create form over Home.
#[test]
fn home_templates_new_teammate_uses_the_create_form() {
    let mut state = home(true);
    let (_store, _ready) = with_store(&mut state);
    let mut rt = render(state);
    assert_eq!(item(&rt, "home-templates-new-teammate").unwrap().label.as_deref(), Some("New teammate"));
    assert!(item(&rt, "home-templates-new-plus").is_some());
    press(&mut rt, "home-templates-new-teammate");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.016);
    assert!(rt.state.people_panel.form_open);
    assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Home);
    assert!(item(&rt, "team-dialog-scrim").is_some(), "the live window mounts the create form");
    assert!(item(&rt, "home-templates").is_some(), "Home remains behind the dialog");
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    rt.frame(0.016);
    assert!(item(&rt, "team-dialog-scrim").is_some(), "keeping the same page keeps the active dialog");
}

// case: TeamTemplates.tsx:54–84 and App.tsx:6643–6676 — one pending call, selected bots work, all choices disabled, refusal stays below the cards.
#[test]
fn template_press_waits_off_frame_and_its_refusal_stays_in_section() {
    let mut s = home(true);
    let (_store, ready) = with_store(&mut s);
    let (entered, start) = mpsc::channel();
    let (finish, released) = mpsc::channel();
    let released = Mutex::new(released);
    s.home.template_test_save = Some(Arc::new(move |_, entry| {
        entered.send((std::thread::current().id(), entry["name"].as_str().unwrap().to_owned())).unwrap();
        released.lock().unwrap().recv_timeout(Duration::from_secs(3)).unwrap();
        Err("The fixture refused Wren.".into())
    }));
    let mut rt = render(s);
    // TeamTemplates.tsx:54–61: only the chosen card reports aria-busy while
    // all three are disabled. Test what the mounted OS accessibility tree sees.
    assert!(!template_is_busy(&rt, "software"), "no busy card before choosing");
    press(&mut rt, "home-template-software");
    let (worker, first) = start.recv_timeout(Duration::from_secs(3)).expect("full-card press must reach the save");
    assert_ne!(worker, std::thread::current().id());
    assert_eq!(first, "Wren");
    assert_eq!(item(&rt, "home-template-title-software").unwrap().text.as_deref(), Some("Adding the team…"));
    assert_eq!(item(&rt, "home-template-title-money").unwrap().text.as_deref(), Some("Research & money"));
    for id in ["software", "money", "writing"] {
        assert!(disabled(&rt, &format!("home-template-{id}")), "{id} is disabled during the write");
        assert_eq!(template_is_busy(&rt, id), id == "software", "{id}: only the chosen card is busy");
    }
    assert_eq!(rt.state.bot_stage.desired_activity("home-template-software-Wren"), Some(FaceActivity::Working));
    assert_eq!(rt.state.bot_stage.desired_activity("home-template-money-Sable"), Some(FaceActivity::Idle));
    rt.update(|s, _| apply_template(s, "money"));
    assert_eq!(rt.state.home.template_job.as_ref().unwrap().0, "software", "a stale second press cannot take the job");
    finish.send(()).unwrap();
    settle(&mut rt, &ready);
    let problem = item(&rt, "home-templates-problem").expect("section-local refusal");
    assert_eq!(problem.role, "alert");
    assert_eq!(problem.text.as_deref(), Some("The fixture refused Wren."));
    let card = item(&rt, "home-template-software").unwrap().rect;
    assert!(problem.rect[1] >= card[1] + card[3], "refusal belongs below the template cards");
    assert_eq!(rt.state.status, "An existing window receipt.");
    assert!(rt.state.teammates.is_empty());
    assert!(!disabled(&rt, "home-template-software"));
    assert!(!template_is_busy(&rt, "software"), "the refusal clears busy");
}

fn template_is_busy(rt: &rune::Runtime<State>, id: &str) -> bool {
    let key = format!("home-template-{id}");
    rt.accessibility_tree().nodes.iter()
        .find(|(_, node)| node.author_id() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("the window must report {key} to assistive technology"))
        .1.is_busy()
}

// case: App.tsx:6656–6676 — ordinary teammates saved in order replace the chooser, with no separate success toast.
#[test]
fn successful_template_press_uses_saved_team_and_no_invented_receipt() {
    let mut s = home(true);
    let (_store, ready) = with_store(&mut s);
    let mut rt = render(s);
    press(&mut rt, "home-template-software");
    settle(&mut rt, &ready);
    let roster = people::team(rt.state.data.as_ref().unwrap()).unwrap();
    let records = roster["teammates"].as_array().unwrap();
    let names: Vec<_> = records.iter().map(|entry| entry["name"].as_str().unwrap()).collect();
    // Roster wire format is the authority; distinct avatars reach the persisted team.
    assert_eq!(names, ["Wren", "Juno", "Atlas"]);
    for (name, shape) in [("Wren", "droid"), ("Juno", "cat"), ("Atlas", "hexagon")] {
        let entry = records.iter().find(|entry| entry["name"] == name).unwrap();
        assert_eq!(entry["avatar"]["bot"]["shape"], shape, "{name}");
    }
    assert_eq!(rt.state.teammates.len(), 3);
    assert!(item(&rt, "home-templates").is_none());
    assert_eq!(rt.state.status, "An existing window receipt.");
}

// case: TeamTemplates.tsx:54–69 — a template activates once per
// Enter press, not on repeats after a refusal re-enables the choice.
#[test]
fn held_enter_does_not_apply_a_template_again_after_its_first_receipt() {
    let mut s = home(true);
    let (_store, ready) = with_store(&mut s);
    let (saves, saved) = mpsc::channel::<String>();
    s.home.template_test_save = Some(Arc::new(move |_, entry| {
        saves.send(entry["name"].as_str().unwrap().to_owned()).unwrap();
        Err("The fixture refused Wren.".into())
    }));
    let mut rt = render(s);
    let focus_template = |rt: &mut rune::Runtime<State>| {
        for _ in 0..80 {
            if item(rt, "home-template-software").is_some_and(|card| card.focused) {
                return;
            }
            rt.key(rune::Key::Tab.into());
            rt.frame(0.016);
        }
        panic!("Tab did not reach the Build software template");
    };
    focus_template(&mut rt);
    rt.key(rune::Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(saved.recv_timeout(Duration::from_secs(3)).unwrap(), "Wren");
    settle(&mut rt, &ready);
    assert_eq!(item(&rt, "home-templates-problem").unwrap().text.as_deref(), Some("The fixture refused Wren."));
    assert!(!disabled(&rt, "home-template-software"));
    // Rune may drop focus while the button is disabled. Once it is eligible
    // again, a repeat delivered to that exact button still is not a new press.
    focus_template(&mut rt);
    rt.repeat_key(rune::Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.state.home.template_job.is_none(), "a repeat after the refusal must not start another template job");
    assert_eq!(item(&rt, "home-templates-problem").unwrap().text.as_deref(), Some("The fixture refused Wren."));
    assert!(matches!(saved.try_recv(), Err(mpsc::TryRecvError::Empty)));

    // Same focus and state, but a new press is allowed to retry.
    rt.key(rune::Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(saved.recv_timeout(Duration::from_secs(3)).unwrap(), "Wren");
    settle(&mut rt, &ready);
}

// case: TeamTemplates.tsx:62–70 and App.tsx:6713–6724 — a mid-template refusal refreshes the actual roster.
#[test]
fn template_refusal_after_one_save_refreshes_the_partial_team_without_a_receipt() {
    let mut s = home(true);
    let (_store, ready) = with_store(&mut s);
    let (wrote, writes) = mpsc::channel();
    s.home.template_test_save = Some(Arc::new(move |store, entry| {
        let name = entry["name"].as_str().unwrap();
        wrote.send(name.to_owned()).unwrap();
        if name == "Wren" {
            people::save_teammate(store, entry)
        } else {
            Err("The fixture refused Juno.".into())
        }
    }));
    let mut rt = render(s);
    press(&mut rt, "home-template-software");
    settle(&mut rt, &ready);
    assert_eq!(writes.try_iter().collect::<Vec<_>>(), ["Wren", "Juno"], "stop after the first refusal");
    assert_eq!(rt.state.teammates.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Wren"]);
    assert!(item(&rt, "home-templates").is_none(), "the saved teammate replaces the chooser");
    assert_eq!(rt.state.home.template_problem.as_deref(), Some("The fixture refused Juno."));
    assert_eq!(rt.state.status, "An existing window receipt.", "the partial roster is not a new toast");
}

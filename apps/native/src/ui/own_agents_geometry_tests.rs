//! Geometry and real presses for the AcpAgentsSettings.tsx rows. Electron has no component-specific geometry test.
use super::*;

fn drawn(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn saved_agents_are_clear_rows_and_the_add_form_has_its_own_border() {
    // AcpAgentsSettings.tsx:40–44,71–99. shell.css:12665–12673,12945–12970,25775–25794.
    let (_dirs, _data, rt) = window(Some(goose()));
    let l = crate::look::controls::Look::new(true);
    let kept = drawn(&rt, "acp-agent-kept");
    assert_eq!(kept.fill, rune::Color::TRANSPARENT);
    assert_eq!(kept.border_width, 0.0);
    let row = drawn(&rt, "acp-agent-acp_goose");
    assert!(row.rect[3] >= 44.0);
    assert_eq!(row.fill, rune::Color::TRANSPARENT);
    let meta = drawn(&rt, "acp-agent-meta-acp_goose");
    assert_eq!(meta.text_color, Some(l.c("text-muted")));
    let form = drawn(&rt, "acp-agent-form");
    // Electron shell.css:12665–12672 paints the form itself; the saved rows above stay clear.
    assert_eq!(form.fill, l.c("bg-raised"));
    assert_eq!(form.border, l.c("border-card"));
    assert_eq!(form.border_width, 1.0);
    assert_eq!(form.radius, l.t.px("radius-card"));
}

#[test]
fn command_spans_the_form_and_actions_end_at_its_right_edge() {
    // AcpAgentsSettings.tsx:95–128 and shell.css:10815–10830,12665–12687,12703–12707.
    let (_dirs, _data, rt) = window(None);
    let l = crate::look::controls::Look::new(true);
    let [x, y, w, _] = drawn(&rt, "acp-agent-form").rect;
    let name = drawn(&rt, "acp-agent-name");
    let command = drawn(&rt, "acp-agent-command");
    let test = drawn(&rt, "acp-agent-test");
    let add = drawn(&rt, "acp-agent-add");
    assert!(name.rect[2] < command.rect[2] * 0.51);
    assert!((name.rect[0] - command.rect[0]).abs() < 1.0);
    assert!(name.rect[1] > y && command.rect[1] > name.rect[1] + name.rect[3]);
    assert!((name.rect[0] - x - (1.0 + l.t.px("space-5"))).abs() < 1.0);
    assert_eq!(name.rect[3], 34.0);
    assert_eq!(command.rect[3], 34.0);
    assert_eq!((command.border, command.fill), (l.c("border-card"), l.c("bg-raised")));
    assert!((add.rect[0] - test.rect[0] - test.rect[2] - l.t.px("space-3")).abs() < 1.0);
    assert!((x + w - add.rect[0] - add.rect[2] - (1.0 + l.t.px("space-5"))).abs() < 1.0);
}

#[test]
fn escape_disarms_remove_without_changing_the_saved_list() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    // Arm at a fixed earlier time rather than sleep. Escape must cancel even a settled confirmation.
    rt.update(|s, _| {
        if let Some((_, at)) = &mut s.own_agents.armed {
            *at -= Duration::from_secs(1);
        }
    });
    rt.key(Key::Escape.into());
    rt.frame(0.016);
    assert!(!text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"), "the next press must ask again");
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists(), "neither press removed anything");
}

#[cfg(unix)]
#[test]
fn a_failed_add_does_not_clear_or_replace_the_list() {
    use std::os::unix::fs::PermissionsExt;
    // AcpAgentsSettings.tsx:91; main/acp-agents.ts:128–132,162. A persistence failure rejects the call.
    let (dirs, data, mut rt) = window(Some(goose()));
    let file = data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE);
    // The list can be read and its lock taken; nothing new can be written beside it.
    std::fs::write(file.with_extension("json.lock"), "").unwrap();
    let writable = std::fs::metadata(data.root()).unwrap().permissions();
    std::fs::set_permissions(data.root(), std::fs::Permissions::from_mode(0o555)).unwrap();
    type_into(&mut rt, "acp-agent-name", "Stub");
    type_into(&mut rt, "acp-agent-command", &stub_command(&dirs));
    click(&mut rt, "acp-agent-add");
    pump(&mut rt, settled);
    assert_eq!(said(&rt), "That agent could not be added. Your list is as it was.");
    assert_eq!(rt.state.own_agents.name.text, "Stub");
    assert!(rt.find("acp-agent-acp_goose").is_some());
    assert!(rt.find("acp-agent-acp_stub").is_none());
    std::fs::set_permissions(data.root(), writable).unwrap();
    assert!(!file.exists(), "nothing was saved");
}

#[test]
fn a_list_that_does_not_read_says_so_and_is_not_shown_as_an_empty_one() {
    let (_dirs, data, mut rt) = window(Some(goose()));
    std::fs::write(data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE), "{\"agents\":[{\"id\":").unwrap();
    rt.update(|s, _| s.own_agents.agents = None); // The list is read again.
    pump(&mut rt, settled);
    assert_eq!(said(&rt), "The list of your own agents could not be read, so nothing was changed.");
}

#[test]
fn job47_render_acp_agents() {
    let Some(dir) = std::env::var_os("JOB47_RENDER_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let fixture = rune::tooling::AppSpec {
        scenes: &[("acp-agents", |s: &mut State| {
            s.own_agents.agents = Some(locust_core::acp_agents::parsed_acp_agents(&goose()));
        })],
        fonts: crate::look::FONTS,
        families: crate::look::families_for("geist"),
        ..rune::tooling::AppSpec::new("Your own agents", (642.0, 420.0), State::default, |s, _| {
            let p = Palette::new(true);
            col().w_full().h_full().fill(crate::look::tokens(true).color("bg-app"))
                .child(rows(s, &crate::look::controls::Look::new(p.dark)))
        })
    };
    let args = vec![
        "--scene".to_owned(), "acp-agents".to_owned(), "--scale".to_owned(), "1".to_owned(),
        "--snap".to_owned(), dir.join("acp-agents.png").to_string_lossy().into_owned(),
        "--crop".to_owned(), "acp-agent-fields".to_owned(),
    ];
    rune::tooling::headless(rune::App::new(fixture), rune::tooling::Args::parse_from(args));
}

#[test]
fn remove_asks_and_requires_a_settled_second_press_on_that_agent() {
    // AcpAgentsSettings.tsx:53–65, ArmedButton.tsx:17,54–68. Inject time, not a sleep.
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
    rt.update(|s, _| {
        // The press reads the armed time, not whether the button still happens to be there.
        if let Some((_, at)) = &mut s.own_agents.armed {
            *at -= Duration::from_secs(1);
        }
    });
    click(&mut rt, key);
    let kept = locust_core::acp_agents::read_saved_agents(data.root());
    assert_eq!(kept.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["acp_kimi"]);
    assert!(rt.find("acp-agent-acp_goose").is_none());
    assert!(rt.find("acp-agent-acp_kimi").is_some());
}

#[test]
fn moving_focus_away_disarms_remove() {
    // ArmedButton.tsx:48–58. Moving into a different control is a blur, not confirmation.
    let (_dirs, data, mut rt) = window(Some(goose()));
    let key = "acp-agent-remove-acp_goose";
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    click(&mut rt, "acp-agent-name");
    assert!(!text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"));
    click(&mut rt, key);
    assert!(text_in(&rt, "acp-agent-acp_goose").contains("Remove Goose?"), "the next press asks again");
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}


#[path = "own_agents_job76_tests.rs"]
mod job76;

fn reject_the_press_at_the_host_boundary(rt: &mut Runtime<State>, press: impl FnOnce(&mut Runtime<State>)) {
    let (changed, wake) = std::sync::mpsc::sync_channel(1);
    rt.update(move |s, _| {
        s.own_agents.test_scratch = Some(|| panic!("fixture scratch provider lost its reply"));
        s.own_agents.job.set_waker(std::sync::Arc::new(move || { let _ = changed.try_send(()); }));
    });
    press(rt);
    rt.frame(0.016);
    assert!(rt.state.own_agents.busy, "the real control starts an ACP request");
    assert_eq!(said(rt), TESTING);
    wake.recv_timeout(Duration::from_secs(10)).expect("a rejected ACP request must wake the pane with a receipt");
    rt.update(|s, _| { assert!(poll(s)); });
    for _ in 0..36 { rt.frame(0.016); }
    assert!(!rt.state.own_agents.busy, "a rejected ACP request releases the form");
    let receipt = drawn(rt, "acp-agent-said");
    assert_eq!(receipt.role, "status");
    assert_eq!(receipt.text_color, Some(crate::look::controls::Look::new(true).c("amber-text")));
}

fn press_without_poll(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn a_rejected_test_call_says_nothing_was_added_and_releases_the_form() {
    // case: AcpAgentsSettings.tsx:111–133 — That agent could not be tested. Nothing was added.
    let (dirs, data, mut rt) = window(Some(goose()));
    let command = stub_command(&dirs);
    type_into(&mut rt, "acp-agent-command", &command);
    reject_the_press_at_the_host_boundary(&mut rt, |rt| press_without_poll(rt, "acp-agent-test"));
    assert_eq!(said(&rt), "That agent could not be tested. Nothing was added.");
    assert_eq!(rt.state.own_agents.command_line.text, command);
    assert_eq!(rt.state.own_agents.agents.as_ref().unwrap().len(), 2);
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn a_rejected_add_call_keeps_the_draft_and_every_saved_agent() {
    // case: AcpAgentsSettings.tsx:71–92 — That agent could not be added. Your list is as it was.
    let (dirs, data, mut rt) = window(Some(goose()));
    let command = stub_command(&dirs);
    type_into(&mut rt, "acp-agent-name", "Stub");
    type_into(&mut rt, "acp-agent-command", &command);
    reject_the_press_at_the_host_boundary(&mut rt, |rt| press_without_poll(rt, "acp-agent-add"));
    assert_eq!(said(&rt), "That agent could not be added. Your list is as it was.");
    assert_eq!(rt.state.own_agents.name.text, "Stub");
    assert_eq!(rt.state.own_agents.command_line.text, command);
    assert_eq!(rt.state.own_agents.agents.as_ref().unwrap().len(), 2);
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

#[test]
fn enter_in_the_acp_command_field_submits_the_add_form() {
    // case: AcpAgentsSettings.tsx:71–92,99–110 — Command is a single-line input inside the Add form.
    let (dirs, data, mut rt) = window(Some(goose()));
    type_into(&mut rt, "acp-agent-name", "Stub");
    type_into(&mut rt, "acp-agent-command", &stub_command(&dirs));
    reject_the_press_at_the_host_boundary(&mut rt, |rt| rt.key(Key::Enter.into()));
    assert_eq!(said(&rt), "That agent could not be added. Your list is as it was.");
    assert!(!data.root().join(locust_core::acp_agents::ACP_AGENTS_FILE).exists());
}

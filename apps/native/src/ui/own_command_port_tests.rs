//! CSS-only tests for OwnCommand.tsx. The three named Electron cases already live in command_mode_tests and
//! own_commands_ui_tests. Draw conversation entries and a project prompt through the app's mounted thread.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    SHELL.split_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap()
}

fn value<'a>(source: &'a str, name: &str) -> &'a str {
    source.split(';').flat_map(str::lines).map(str::trim)
        .find_map(|l| l.strip_prefix(&format!("{name}:"))).unwrap_or_else(|| panic!("missing {name}")).trim()
}

fn resolved(v: &str) -> &str {
    v.strip_prefix("var(").and_then(|token| token.strip_suffix(')')).map_or(v, |token| value(TOKENS, token))
}

fn px(raw: &str) -> f32 {
    resolved(raw).trim_end_matches("px").parse().unwrap()
}

fn paint(rule: &str, property: &str) -> rune::Color {
    crate::look::parse_color(resolved(value(rule, property))).expect("Electron CSS colour")
}

fn drawing(ask: bool, result: Option<own_command::ResultRow>) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.browser.initialized = true;
    s.flight = None;
    s.ledger.as_mut().unwrap().snapshot.running = false;
    if ask {
        s.own_commands.ask = Some(crate::own_commands_ui::Ask {
            name: "project".into(),
            source: locust_core::own_commands::Source::Project,
            args: String::new(),
            lines: vec!["echo project-bang".into(), "git status".into()],
            target: None,
            at_press: String::new(),
            context: None,
        });
    } else {
        s.terminal.commands.push(Entry { key: key(&s), command: "echo hello".into(), running: None, result, carried: false });
    }
    let mut rt = Runtime::new(s, crate::view, (1280.0, 1000.0), Env::new(true, 1.0));
    rt.settle_all();
    for _ in 0..12 { rt.frame(0.05); }
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.35, "{a} vs {b}");
}

#[test]
fn a_project_command_asks_in_a_token_card_with_an_indented_list() {
    let rt = drawing(true, None);
    let ask = element(&rt, "command-ask");
    let css = rule(".lc-commandask");
    let border = value(css, "border").split_whitespace().collect::<Vec<_>>();
    assert_eq!(ask.role, "dialog");
    near(ask.radius, px(value(css, "border-radius")));
    near(ask.border_width, px(border[0]));
    assert_eq!(ask.border.hex(), crate::look::parse_color(resolved(border[2])).unwrap().hex());
    assert_eq!(ask.fill.hex(), paint(css, "background").hex());
    let all = rt.elements();
    let lede = all.iter().find(|e| e.text.as_deref().is_some_and(|s| s.starts_with("This folder's commands have not been allowed"))).unwrap();
    near(lede.rect[0] - ask.rect[0], px(value(css, "padding")) + px(border[0]));
    let list = element(&rt, "command-ask-lines");
    assert_eq!(list.role, "list");
    let bullet = all.iter().find(|e| !e.exiting && e.text.as_deref() == Some("•") && e.path.starts_with(&list.path)).unwrap();
    near(bullet.rect[0] - list.rect[0], px(value(rule(".lc-commandask__lines"), "padding-left")));
    assert_eq!(all.iter().filter(|e| !e.exiting && e.role == "listitem" && e.path.starts_with(&list.path)).count(), 2);
    let allow = element(&rt, "command-ask-allow");
    let not_now = element(&rt, "command-ask-not-now");
    near(not_now.rect[0] - allow.rect[0] - allow.rect[2], px(value(rule(".lc-commandask__actions"), "gap")));
}

#[test]
fn finished_commands_draw_in_a_right_aligned_bubble_and_output_card_without_a_duration() {
    let rt = drawing(false, Some(own_command::ResultRow {
        output: "hello".into(), omitted: Some("1 line omitted.".into()), exit: Some(0), stopped: false, elapsed: 12,
    }));
    let entry = element(&rt, "command-entry-0");
    let width = element(&rt, "command-width-0");
    let all = rt.elements();
    let full = &all[width.parent.unwrap()];
    let cap = value(rule(".lc-command"), "max-width").trim_end_matches('%').parse::<f32>().unwrap() / 100.0;
    near(width.rect[2], cap * full.rect[2]);
    near(entry.rect[0] + entry.rect[2], full.rect[0] + full.rect[2]);
    let log = element(&rt, "command-log");
    near(entry.rect[0] + entry.rect[2], log.rect[0] + log.rect[2]);
    assert!(entry.rect[2] < width.rect[2], "a short command hugs its contents");
    let bubble = element(&rt, "command-bubble-0");
    let bubble_css = rule(".lc-bubble");
    assert_eq!(bubble.fill.hex(), paint(bubble_css, "background").hex());
    near(bubble.radius, px(value(bubble_css, "border-radius")));
    let output = element(&rt, "command-output-0");
    let output_css = rule(".lc-command__output");
    assert_eq!(output.fill.hex(), paint(output_css, "background").hex());
    near(output.radius, px(value(output_css, "border-radius")));
    near(output.border_width, px(value(output_css, "border").split_whitespace().next().unwrap()));
    let output_text = all.iter().find(|e| e.text.as_deref() == Some("hello") && e.path.starts_with(&output.path)).unwrap();
    let output_edge = px(value(output_css, "border").split_whitespace().next().unwrap());
    near(output_text.rect[0] - output.rect[0], px(value(output_css, "padding")) + output_edge);
    assert_eq!(output_text.text_color.unwrap().hex(), paint(output_css, "color").hex());
    let note = element(&rt, "command-omitted-0");
    assert_eq!(note.text.as_deref(), Some("1 line omitted."));
    assert_eq!(note.text_color.unwrap().hex(), paint(rule(".lc-command__note"), "color").hex());
    let status = element(&rt, "command-status-0");
    assert_eq!(status.text.as_deref(), Some("Exit 0"));
    assert_eq!(status.text_color.unwrap().hex(), paint(rule(".lc-command__bar"), "color").hex());
    assert!(rt.presented("command-stop-0").is_none());
}

#[test]
fn while_running_the_status_is_muted_and_stop_is_a_boxed_button() {
    let rt = drawing(false, None);
    let status = element(&rt, "command-status-0");
    let stop = element(&rt, "command-stop-0");
    assert_eq!(status.text.as_deref(), Some("Running"));
    assert_eq!(status.text_color.unwrap().hex(), paint(rule(".lc-command__bar"), "color").hex());
    assert_eq!(stop.role, "button");
    assert_eq!(stop.label.as_deref(), Some("Stop this command"));
    near(stop.border_width, px(value(rule(".lc-button"), "border").split_whitespace().next().unwrap()));
    near(stop.rect[0] - status.rect[0] - status.rect[2], px(value(rule(".lc-command__bar"), "gap")));
    assert!(rt.presented("command-output-0").is_none());
}

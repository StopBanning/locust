//! Inline AddConnector in Settings, measured with Electron's shell.css and pressed with a per-form fake host.
use super::*;
use rune::{ElementInfo, Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
struct Fake(Mutex<Vec<Vec<String>>>);
impl Agents for Fake {
    fn launch(&self, agent: &str) -> Option<Launch> {
        (agent == "codex").then(|| Launch { executable: PathBuf::from("/bin/codex"), prefix_args: Vec::new() })
    }
    fn runner(&self) -> &dyn connector_add::Runner { self }
}
impl connector_add::Runner for Fake {
    fn run(&self, _: &Path, args: &[String], _: std::time::Duration) -> Result<connector_add::Ran, ()> {
        self.0.lock().unwrap().push(args.to_vec());
        Ok(connector_add::Ran { exit: Some(if args.iter().any(|arg| arg == "get") { 1 } else { 0 }), ..Default::default() })
    }
}

fn mounted(
    open: bool,
    rows: Option<(String, Vec<Row>)>,
) -> (Arc<Fake>, Runtime<State>, mpsc::Receiver<()>) {
    let fake = Arc::new(Fake(Mutex::new(Vec::new())));
    let mut s = State::default();
    let form = &mut s.connectors.add;
    form.open = open;
    form.name.replace_text("rea");
    form.value.replace_text("npx -y rea-agents@6.3.0 mcp");
    form.installed = Some(vec!["codex".into(), "claude".into()]);
    form.left = vec!["claude".into()];
    form.results = rows;
    form.test_agents = Some(fake.clone());
    let (send, receive) = mpsc::channel();
    form.job.set_waker(Arc::new(move || { let _ = send.send(()); }));
    let mut rt = Runtime::new(s, |s, _| section(s, &Palette::new(true)), (720.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    (fake, rt, receive)
}

fn keyed<'a>(els: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 1.0, "{actual} differs from {expected}");
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn result(name: &str) -> (String, Vec<Row>) {
    let row = |agent: &str, outcome| Row { result: AgentResult { agent: agent.into(), outcome, said: None }, undo: false };
    (name.into(), vec![row("codex", Outcome::Added), row("claude", Outcome::Had)])
}

// Electron CSS, not a distinct Electron case: measured in the real inline connector form.
#[test]
fn connector_form_aligns_the_fields_tracks_and_actions_in_the_settings_card() {
    assert!(CSS.contains("grid-template-columns: minmax(0, 1fr) auto"));
    let (_, rt, _) = mounted(true, None);
    let els = rt.elements();
    let get = |k| keyed(&els, k);
    let form = get("add-connector-form");
    let name = get("add-connector-name");
    let track = get("add-connector-track");
    let choice = get("add-connector-command");
    let address = get("add-connector-value");
    let agents = get("add-connector-agent-codex");
    let off = get("add-connector-agent-claude");
    let action = get("add-connector-add");
    let tokens = crate::look::tokens(true);
    assert_eq!(form.fill, tokens.color("bg-raised"));
    assert_eq!(form.border, tokens.color("border-card"));
    close(form.radius, 10.0);
    close(name.rect[0] - form.rect[0], 13.0);
    close(track.rect[0] - name.rect[0] - name.rect[2], 12.0);
    close(name.rect[1], track.rect[1]);
    close(name.rect[3], 34.0);
    assert_eq!(name.border, tokens.color("border-card"));
    close(choice.rect[3], 32.0);
    assert_eq!(track.fill, tokens.color("segment-track"));
    assert_eq!(choice.fill, tokens.color("segment-thumb"));
    close(address.rect[0], name.rect[0]);
    close(address.rect[0] + address.rect[2], form.rect[0] + form.rect[2] - 13.0);
    close(agents.rect[3], 28.0);
    close(agents.radius, 7.0);
    assert_eq!(agents.fill, tokens.color("lime-tint"));
    assert!(els.iter().any(|element| element.text.as_deref() == Some("Codex CLI")));
    assert_eq!(agents.border, tokens.color("lime-border"));
    assert_eq!(off.fill, Color::TRANSPARENT);
    assert_eq!(off.opacity, 1.0);
    close(off.rect[0] + off.rect[2] + 4.0, agents.rect[0]);
    close(action.rect[0] + action.rect[2], form.rect[0] + form.rect[2] - 13.0);
}

#[test]
fn connector_results_say_sentence_case_at_the_112_point_column_with_an_unboxed_rule() {
    let (_, rt, _) = mounted(false, Some(result("rea")));
    let els = rt.elements();
    let row = keyed(&els, "add-connector-result-codex");
    let list = keyed(&els, "add-connector-result-list");
    let after = keyed(&els, "add-connector-after");
    // shell.css:8561–8579, a 4px gap and the footer's own 4px top margin.
    close(after.rect[1] - (list.rect[1] + list.rect[3]), 8.0);
    let state = keyed(&els, "add-connector-state-codex");
    let who = keyed(&els, "add-connector-who-codex");
    assert!(els.iter().any(|element| element.text.as_deref() == Some("Codex CLI")));
    assert_eq!(row.fill, Color::TRANSPARENT);
    assert_eq!(row.border, crate::look::tokens(true).color("border-hairline"));
    close(state.rect[2], 112.0);
    close(who.rect[0] - state.rect[0] - state.rect[2], 8.0);
    let added = els.iter().find(|e| e.text.as_deref() == Some("Added")).unwrap();
    close(added.rect[0] - state.rect[0], 12.0);
    assert_eq!(added.text_color, Some(crate::look::tokens(true).color("green-text")));
    assert!(els.iter().any(|e| e.text.as_deref() == Some("It already has a connector by this name, and keeps its own.")));
    assert!(!els.iter().any(|e| e.text.as_deref() == Some("ADDED")));
}

#[test]
fn connector_add_dispatches_its_real_button_once_before_its_next_frame() {
    let (fake, mut rt, landed) = mounted(true, None);
    press(&mut rt, "add-connector-add");
    press(&mut rt, "add-connector-add");
    rt.frame(0.0);
    assert_eq!(rt.state.connectors.add.busy, Some(Busy::Adding));
    landed.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(poll(&mut rt.state));
    assert!(!rt.state.connectors.add.open);
    assert_eq!(
        *fake.0.lock().unwrap(),
        [["mcp", "get", "rea"].to_vec(), ["mcp", "add", "rea", "--", "npx", "-y", "rea-agents@6.3.0", "mcp"].to_vec()],
    );
}

#[test]
fn connector_add_does_not_start_from_an_old_frame_that_has_closed_or_become_busy() {
    for busy in [false, true] {
        let (fake, mut rt, _) = mounted(true, None);
        if busy {
            rt.state.connectors.add.busy = Some(Busy::Undoing);
        } else {
            rt.state.connectors.add.open = false;
        }
        press(&mut rt, "add-connector-add");
        rt.frame(0.0);
        assert_eq!(rt.state.connectors.add.busy, if busy { Some(Busy::Undoing) } else { None });
        assert!(fake.0.lock().unwrap().is_empty());
    }
}

#[test]
fn connector_undo_dispatches_only_the_added_commands() {
    let (fake, mut rt, landed) = mounted(false, Some(result("rea")));
    press(&mut rt, "add-connector-undo");
    rt.frame(0.0);
    assert_eq!(rt.state.connectors.add.busy, Some(Busy::Undoing));
    landed.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(poll(&mut rt.state));
    assert_eq!(*fake.0.lock().unwrap(), [["mcp", "remove", "rea"].to_vec()]);
}

#[test]
fn connector_undo_removes_once_when_pressed_twice_or_while_it_is_busy() {
    // Two presses before the next frame: the second finds the form busy and starts nothing.
    let (fake, mut rt, landed) = mounted(false, Some(result("rea")));
    press(&mut rt, "add-connector-undo");
    press(&mut rt, "add-connector-undo");
    rt.frame(0.0);
    landed.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(poll(&mut rt.state));
    assert_eq!(*fake.0.lock().unwrap(), [["mcp", "remove", "rea"].to_vec()]);
    // A form already busy adding: Undo starts nothing and leaves the add's busy mark.
    let (fake, mut rt, _) = mounted(false, Some(result("rea")));
    rt.state.connectors.add.busy = Some(Busy::Adding);
    press(&mut rt, "add-connector-undo");
    rt.frame(0.0);
    assert_eq!(rt.state.connectors.add.busy, Some(Busy::Adding));
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn connector_undo_does_not_remove_the_new_receipt_from_an_old_frame() {
    let (fake, mut rt, _) = mounted(false, Some(result("rea")));
    rt.state.connectors.add.results = Some(result("replacement"));
    press(&mut rt, "add-connector-undo");
    rt.frame(0.0);
    assert!(rt.state.connectors.add.busy.is_none());
    assert!(fake.0.lock().unwrap().is_empty());
}


// AddConnector.tsx:149,174; measure textarea replacement through the input, using the same UTF-16 limit as HTML.
#[test]
fn connector_fields_clip_pasted_input_at_electrons_utf16_limits() {
    let (_, mut rt, _) = mounted(true, None);
    for (key, cap) in [("add-connector-name", 64), ("add-connector-value", 2000)] {
        press(&mut rt, key);
        rt.paste(&"x".repeat(cap + 10));
        rt.frame(0.016);
        let form = &rt.state.connectors.add;
        let text = if cap == 64 { &form.name.text } else { &form.value.text };
        assert_eq!(text.encode_utf16().count(), cap);
    }
}

// case: AddConnector.tsx:132,252 and shell.css:25730–25736, the action notes use the Settings note face and ink.
#[test]
fn connector_inline_notes_match_the_settings_note() {
    let (_, mut rt, _) = mounted(false, None);
    rt.update(|s, _| s.connectors.add.installed = Some(vec![]));
    rt.frame(0.0);
    let tokens = crate::look::tokens(true);
    let assert_note = |els: &[ElementInfo], key| {
        let note = keyed(els, key);
        assert_eq!(note.text_color, Some(tokens.color("text-secondary")));
        let px = CSS.rsplit_once(".lc-settings__pane .lc-settings__note {").unwrap().1.split_once('}').unwrap().0;
        assert!(px.contains("font-size: 12px;\n  line-height: 1.42;"));
        assert!(note.rect[3] >= 12.0 && note.rect[3] <= 12.0 * 1.42 + 0.5, "{note:?}");
    };
    assert_note(&rt.elements(), "add-connector-none");
    let (_, rt, _) = mounted(false, Some(result("rea")));
    assert_note(&rt.elements(), "add-connector-after-note");
}

// case: AddConnector.tsx:239–245, shell.css:7790–7794,13254–13259,26171–26174: the shared status seats its dot,
// and a receipt's explanatory words begin a separate line under the agent.
#[test]
fn the_added_connector_receipt_draws_the_health_status_grid() {
    let mut s = State::default();
    s.connectors.add.results = Some(result("rea"));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| section(s, &Palette::new(true)),
        (720.0, 800.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let tree = rt.elements();
    let status = keyed(&tree, "add-connector-claude-state-word");
    let dot = keyed(&tree, "add-connector-claude-dot");
    let who = keyed(&tree, "add-connector-who-claude");
    let detail = keyed(&tree, "add-connector-detail-claude");
    assert_eq!(status.text.as_deref(), Some("Had one"));
    assert_eq!(dot.fill, crate::look::tokens(true).color("text-muted"));
    close(dot.rect[1] + 3.0, status.rect[1] + status.rect[3] * 0.55);
    close(who.rect[0], detail.rect[0]);
    let first_track = keyed(&tree, "add-connector-receipt-head-claude");
    close(first_track.rect[1] + first_track.rect[3] + 2.0, detail.rect[1]);
    // Both are in the first grid track vertically, not centered against the taller two-line receipt.
    assert!((status.rect[1] - who.rect[1]).abs() < 4.0, "{status:?}\n{who:?}");
}

// case: AddConnector.tsx:160–167,194–203,210–220: the real mode, agent and Cancel presses change only the form.
#[test]
fn the_inline_connector_choices_and_cancel_press_never_call_the_agent() {
    let (fake, mut rt, _) = mounted(true, None);
    press(&mut rt, "add-connector-url");
    rt.frame(0.016);
    assert_eq!(rt.state.connectors.add.kind, Kind::Url);
    let tree = rt.elements();
    assert_eq!(keyed(&tree, "add-connector-value").label.as_deref(), Some("Address"));
    press(&mut rt, "add-connector-agent-claude");
    rt.frame(0.016);
    assert!(!rt.state.connectors.add.left.iter().any(|agent| agent == "claude"));
    press(&mut rt, "add-connector-cancel");
    rt.frame(0.016);
    assert!(!rt.state.connectors.add.open);
    assert!(rt.find("add-connector-start").is_some());
    assert!(fake.0.lock().unwrap().is_empty());
}

// case: shell.css:3614–3634,8524–8548; only an unselected segment or agent takes the hover wash.
#[test]
fn connector_choice_hover_moves_only_the_unpicked_control_then_goes_idle() {
    let (_, mut rt, _) = mounted(true, None);
    let key = "add-connector-agent-claude";
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    assert!(rt.frame(0.04));
    let phases = [0, 1, 2].map(|_| {
        let hover = keyed(&rt.elements(), key).hover;
        rt.frame(0.04);
        hover
    });
    assert!(phases.into_iter().any(|hover| 0.0 < hover && hover < 1.0), "hover phases {phases:?}");
    for _ in 0..2 { rt.frame(0.04); }
    assert_eq!(keyed(&rt.elements(), key).hover, 1.0);
    assert!(!rt.frame(0.04), "the hover is at rest");
    let key_on = "add-connector-agent-codex";
    let (x, y) = rt.find(key_on).unwrap();
    rt.pointer_move(x, y);
    assert!(rt.frame(0.04));
    for _ in 0..5 { rt.frame(0.04); }
    assert_eq!(keyed(&rt.elements(), key).hover, 0.0);
    assert_eq!(keyed(&rt.elements(), key_on).fill, crate::look::tokens(true).color("lime-tint"));
    assert!(!rt.frame(0.04), "nothing keeps asking for frames");
}

#[test]
#[ignore = "optional review proof; run alone with LOCUST_CONNECTOR_FORM_SNAP"]
fn capture_add_connector_and_its_receipt_for_review() {
    let Ok(path) = std::env::var("LOCUST_CONNECTOR_FORM_SNAP") else { return };
    let theme = std::env::var("LOCUST_CONNECTOR_FORM_THEME").unwrap_or_else(|_| "dark".into());
    let mut s = State::default();
    if std::env::var_os("LOCUST_CONNECTOR_RECEIPT").is_some() {
        added_scene(&mut s);
    } else {
        scene(&mut s);
    }
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Connector form", (720.0, 800.0), State::default, |s, cx| {
            let p = Palette::new(cx.system_dark());
            col().w_full().h_full().fill(p.bg).child(section(s, &p))
        })
    };
    let tree = Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--scale", "1", "--theme", &theme];
    let app = rune::App::new(spec).init(move || s).srgb_blend(true)
        .font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// case: shell.css:686–698 and 8550–8554, the right-aligned Cancel button counts its edge outside the 12px inset.
#[test]
fn the_connector_cancel_button_keeps_both_borders_outside_its_content_inset() {
    let (_, rt, _) = mounted(true, None);
    let tree = rt.elements();
    let button = keyed(&tree, "add-connector-cancel");
    let words = tree.iter().find(|e| e.text.as_deref() == Some("Cancel")).expect("visible Cancel words");
    assert!(CSS.contains("padding: 0 var(--lc-space-5);\n  display: inline-flex;"));
    let token = crate::look::tokens(true);
    let inset = token.px("space-5") + 1.0;
    let leading = words.rect[0] - button.rect[0];
    let trailing = button.rect[0] + button.rect[2] - words.rect[0] - words.rect[2];
    assert!((leading - inset).abs() < 0.1 && (trailing - inset).abs() < 0.1, "{leading}/{trailing}, CSS {inset}");
}

// case: AddConnector.tsx:144–154,169–179 and shell.css:10821–10829; these are centered single-line inputs.
#[test]
fn connector_name_and_address_center_the_editable_line_in_the_input() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = State::default();
            s.connectors.add.open = true;
            s.connectors.add.installed = Some(vec!["codex".into()]);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut rt = Runtime::with_text(s, |s, cx| section(s, &Palette::new(cx.system_dark())),
                (720.0, 800.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            for key in ["add-connector-name", "add-connector-value"] {
                press(&mut rt, key);
                rt.paste("example");
                rt.frame(0.016);
                let tree = rt.elements();
                let entry = keyed(&tree, key);
                let [_, y, _, height] = entry.rect;
                let [_, caret_y, _, caret_height] = entry.caret.expect("the field takes focus");
                assert_eq!(height, 34.0);
                assert!((caret_y + caret_height * 0.5 - (y + height * 0.5)).abs() < 2.0, "{entry:?}");
            }
        }
    }
}

#[test]
fn connector_kind_uses_the_segment_track_and_draws_the_pressed_scale() {
    let track = CSS.split_once("\n.lc-segmented {").unwrap().1.split_once('}').unwrap().0;
    assert!(track.contains("border: 0;") && track.contains("box-shadow: inset 0 0 0 1px"));
    assert!(CSS.contains(".lc-addconnector__field > .lc-segmented > .lc-button {\n  height: 32px;"));
    let active = CSS.split_once(".lc-button:active:not(:disabled) {").unwrap().1;
    let scale: f32 = active.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse().unwrap();
    let (_, mut rt, _) = mounted(true, None);
    let nodes = rt.elements();
    let track = keyed(&nodes, "add-connector-track");
    let choice = keyed(&nodes, "add-connector-command");
    close(track.rect[3], 36.0);
    close(choice.rect[3], 32.0);
    assert_eq!(track.border_width, 0.0);
    assert!(rt.presented_pose("add-connector-track").unwrap().shadows().iter()
        .any(|shadow| shadow.inset && shadow.spread == 1.0));
    let (x, y) = rt.find("add-connector-url").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.0);
    let nodes = rt.elements();
    assert!((keyed(&nodes, "add-connector-url").scale - scale).abs() < 0.001);
    assert_eq!(rt.state.connectors.add.kind, Kind::Command);
}

#[test]
fn the_connector_busy_submit_dims_more_than_cancel_in_settings() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("connectors");
    s.connectors.add.open = true;
    s.connectors.add.installed = Some(vec!["codex".into()]);
    s.connectors.add.busy = Some(Busy::Adding);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0; // tokens.css --lc-sidebar-width
    let mut rt = Runtime::with_text(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (width, 1800.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let nodes = rt.elements();
    let submit = keyed(&nodes, "add-connector-add");
    let cancel = keyed(&nodes, "add-connector-cancel");
    assert_eq!(submit.label.as_deref(), Some("Adding…"));
    assert!(!submit.focusable && !cancel.focusable);
    assert!((submit.opacity - 0.38).abs() < 0.01);
    assert!((cancel.opacity - 0.5).abs() < 0.01);
}

#[test]
fn connector_receipt_detail_wraps_in_the_second_track_at_minimum_width() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("connectors");
    let mut receipt = result("rea");
    receipt.1[1].result.said = Some("It already has a connector by this name, and keeps its own. ".repeat(5));
    s.connectors.add.results = Some(receipt);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0;
    let mut rt = Runtime::with_text(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (width, 1800.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    let row = keyed(&nodes, "add-connector-result-claude");
    let detail = keyed(&nodes, "add-connector-detail-claude");
    close(detail.rect[0] - row.rect[0], 112.0 + 8.0);
    assert!(detail.rect[0] + detail.rect[2] <= row.rect[0] + row.rect[2] + 0.25);
    assert!(detail.rect[3] > 13.0 * 1.55);
}

#[test]
fn connector_input_glows_after_a_pointer_press_and_submit_keeps_the_css_inset() {
    let (_, mut rt, _) = mounted(true, None);
    press(&mut rt, "add-connector-name");
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    let field = keyed(&nodes, "add-connector-name");
    let look = crate::look::controls::Look::new(true);
    assert!(field.focused);
    assert_eq!(field.border, look.c("focus-edge"));
    assert!(rt.instances.iter().any(|i| i.params[0] == 3.0
        && i.fill == [0.0; 4] && i.border == look.c("focus-glow").premul(1.0)));
    let (index, submit) = nodes.iter().enumerate().find(|(_, n)| n.key.as_deref() == Some("add-connector-add")).unwrap();
    let words = nodes.iter().find(|n| n.parent == Some(index) && n.text.is_some()).unwrap();
    assert_eq!(submit.border_width, 1.0);
    assert!((words.rect[0] - submit.rect[0] - 17.0).abs() < 0.25);
}

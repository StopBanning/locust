//! a-remote-control-switch-shows-claudes-own-words.test.tsx, drawn headless through `remote_control_card::section`:
//! the off switch says its lifetime and what account it needs; off is one switch with its state opening its line and
//! nothing under it; running shows Claude Code's output and errors exactly as printed; a trust handoff stays off and
//! asks for setup; stopping is disabled and says when output was left out; and Settings search finds it.
use super::*;
use rune::{Cx, Env, Runtime};

fn view(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().children(section(s, &Palette::new(true)))
}

struct Drawn {
    texts: Vec<String>,
    status: Option<String>,
    checked: Option<bool>,
    pressable: Option<bool>,
    keys: Vec<String>,
}

fn drawn(state: RemoteControlState) -> Drawn {
    let mut s = State::default();
    s.remote_control = Some(state);
    let mut rt = Runtime::new(s, view, (900.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let all = rt.elements();
    let look = crate::look::controls::Look::new(true);
    let switch = all.iter().find(|e| e.key.as_deref() == Some("remote-control-switch"));
    Drawn {
        texts: all.iter().filter_map(|e| e.text.clone()).collect(),
        status: all.iter().find(|e| e.role == "status").and_then(|e| e.text.clone()),
        checked: switch.map(|e| crate::look::controls::switch_track_is_on(&all, e, &look)),
        pressable: switch.map(|e| e.focusable),
        keys: all.iter().filter_map(|e| e.key.clone()).collect(),
    }
}

fn off() -> RemoteControlState {
    RemoteControlState::default()
}

// case: The off switch explains its lifetime and account requirements.
#[test]
fn the_off_switch_explains_its_lifetime_and_account_requirements() {
    let d = drawn(off());
    let all = d.texts.join("\n");
    assert!(all.contains("Let me start sessions on this computer from claude.ai"), "{all}");
    assert_eq!(d.checked, Some(false));
    for words in ["quit Locust", "API keys do not work", "Team and Enterprise owners"] {
        assert!(all.contains(words), "{words} in {all}");
    }
}

// case: Off, it reads as one switch: its state opens its own line, and nothing sits under it.
#[test]
fn off_it_reads_as_one_switch_its_state_opens_its_own_line_and_nothing_sits_under_it() {
    let d = drawn(off());
    // Electron RemoteControlSetting.tsx:66–74 and its off-line case render .lc-settings__lede with a status first.
    let line = d.status.as_deref().expect("the one visible status line");
    assert!(line.starts_with("Off. When on, you can start Claude Code sessions in this folder from claude.ai"), "{line}");
    assert!(line.ends_with(NEEDS_SIGN_IN), "{line}");
    assert!(!d.keys.iter().any(|k| k == "more-remote-control"));
    for under in ["remote-control-output", "remote-control-errors", "remote-control-problem"] {
        assert!(!d.keys.iter().any(|k| k == under), "{under} drawn while off");
    }
    assert!(!d.texts.iter().any(|t| t == "Off."), "no Off line of its own");
}

// case: A running switch shows Claude output and errors without summarizing or trimming them.
#[test]
fn a_running_switch_shows_claude_output_and_errors_without_summarizing_or_trimming_them() {
    let d = drawn(RemoteControlState {
        enabled: true,
        phase: Phase::Running,
        stdout: "  first\r\nhttps://claude.ai/code/session_fake\n".into(),
        stderr: " exact error\r\n".into(),
        error: Some("spawn ENOENT: exact".into()),
        ..off()
    });
    assert_eq!(d.checked, Some(true));
    for exact in ["  first\r\nhttps://claude.ai/code/session_fake\n", " exact error\r\n", "spawn ENOENT: exact"] {
        assert!(d.texts.iter().any(|t| t == exact), "{exact:?} verbatim in {:?}", d.texts);
    }
}

// case: A trust handoff stays off and asks the person to finish setup and deliberately enable again.
#[test]
fn a_trust_handoff_stays_off_and_asks_the_person_to_finish_setup_and_deliberately_enable_again() {
    let d = drawn(RemoteControlState { phase: Phase::NeedsPerson, ..off() });
    assert_eq!(d.checked, Some(false));
    assert!(d.texts.join("\n").contains("Complete setup in the Claude Code terminal, then enable this switch again."));
}

// case: The switch is disabled while ending and states when later output was omitted.
#[test]
fn the_switch_is_disabled_while_ending_and_states_when_later_output_was_omitted() {
    let d = drawn(RemoteControlState { phase: Phase::Stopping, truncated: true, ..off() });
    assert_eq!(d.pressable, Some(false));
    let all = d.texts.join("\n");
    assert!(all.contains("Waiting for Claude Code to end"), "{all}");
    assert!(all.contains("the rest was left out"), "{all}");
    assert_eq!(drawn(off()).pressable, Some(true), "the control: an off switch takes a press");
}

// case: Settings search finds Remote Control and claude.ai under AI agents, and phone at Your phone (0.775).
#[test]
fn settings_search_finds_remote_control_and_claude_ai_under_ai_agents_and_phone_at_your_phone_0_775() {
    use crate::settings_pages::{SettingsPageId, page_by_id, page_matches};
    for word in ["remote control", "claude.ai"] {
        assert!(page_matches(page_by_id(SettingsPageId::Runtimes), word), "{word}");
    }
    assert!(page_matches(page_by_id(SettingsPageId::App), "phone"));
}

// RemoteControlSetting.tsx:81; shell.css:25730–25745, ordinary settings note.
#[test]
fn job233_f_remote_control_truncation_uses_settings_note_style() {
    let mut s=State::default();s.remote_control=Some(RemoteControlState{phase:Phase::Stopping,truncated:true,..off()});
    let mut rt=Box::new(Runtime::new(s,view,(900.0,900.0),Env::new(true,1.0)));
    rt.frame(0.0);rt.settle_all();rt.frame(0.0);
    let words=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("remote-control-truncated")).unwrap();
    let l=crate::look::controls::Look::new(true);let style=words.text_style.unwrap();
    assert_eq!(style.size,12.0);assert!((style.line_height-12.0*1.42).abs()<0.01);
    assert_eq!(words.text_color,Some(l.c("text-secondary")));
}

// The actual AI agents settings page at real 200% has a narrow text column.
// RemoteControlSetting.tsx:65–75 gives its title an ordinary div in the
// min-width:0 text column (shell.css:13025–13030). The words must wrap, not
// draw past the card and over the switch.
#[inline(never)]
fn job259_remote_label_state(dark:bool,zoom:f32)->State{
    let mut s=State::default();
    let (_,seed)=crate::SCENES.iter().find(|(name,_)|*name=="settings-accounts-light").expect("the real accounts Settings page");
    seed(&mut s);
    s.appearance=Some(dark);s.demo=true;s.browser.initialized=true;
    s.settings_panel.view_zoom.set(f64::from(zoom).ln()/1.2f64.ln());
    s
}
#[inline(never)]
fn job259_remote_label_window(dark:bool,zoom:f32)->Box<Runtime<State>> {
    let mut rt=Box::new(Runtime::with_text(job259_remote_label_state(dark,zoom),crate::view,(1120.,720.),
        Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
    rt.set_view_zoom(zoom);
    rt.set_system_reduced_motion(true);
    for _ in 0..12{rt.frame(0.05);}
    rt
}
#[inline(never)]
fn job259_remote_label_check(dark:bool){
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let rt=job259_remote_label_window(dark,2.);
    assert_eq!(rt.window_viewport(),(1120.,720.));assert_eq!(rt.view_zoom(),2.);
    let els=rt.elements();
    let label=els.iter().find(|e|e.text.as_deref()==Some(REMOTE_CONTROL_LABEL)).expect("real label");
    let card=els.iter().find(|e|e.key.as_deref()==Some("remote-control")).expect("actual card");
    let switch=els.iter().find(|e|e.key.as_deref()==Some("remote-control-switch")).expect("actual switch");
    assert!(card.visible[2]>0.&&label.visible[2]>0.&&switch.visible[2]>0.);
    let probe=rt.layout_audit().into_iter().find(|p|p.path==label.path).expect("real retained text line");
    let (line,space)=probe.text_width.expect("measured text line");
    assert!(line<=space+1.0,"real Remote Control label line {line:.2} exceeds its box {space:.2}");
    assert!(label.rect[2]>0.&&label.rect[0]+label.rect[2]<=switch.rect[0]+0.5);
    assert!(label.rect[0]+label.rect[2]<=card.rect[0]+card.rect[2]+0.5);
}
#[test]
fn job259_remote_control_label_wraps_in_real_zoomed_settings(){
    let _engine=locust_core::native::hooks::no_saved_rules();
    crate::SCENE_RUN.store(true,std::sync::atomic::Ordering::Relaxed);
    job259_remote_label_check(true);
    job259_remote_label_check(false);
}

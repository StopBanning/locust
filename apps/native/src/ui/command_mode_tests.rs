//! a-bang-in-the-box-is-command-mode.test.tsx through the window: the message box's command mode (`!` in the box), the
//! note it shows (`terminal_panel::commands`), Escape in the box (`composer_input_key`), and the person's command as
//! it runs and once it has ended, with its Stop. Expected words are Electron's (OwnCommand.tsx's test).
use super::*;
use rune::{Env, Runtime};

fn drawn(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| commands(s, &Palette::new(true)), (700.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn stop_button(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Stop this command") && !e.exiting)
}

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// case: shows command mode in the box, and Escape leaves it
#[test]
fn shows_command_mode_in_the_box_and_escape_leaves_it() {
    let mut s = State::default();
    s.draft.replace_text("!echo hello");
    let rt = drawn(s);
    let note = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("Command mode")))
        .expect("the command-mode note under the box");
    let said = note.text.clone().unwrap();
    assert!(said.contains("Escape leaves it"), "{said}");
    assert_eq!(note.role, "status", "said to a screen reader as a status, as Electron's role=\"status\"");

    // Escape in the box leaves command mode: the mark goes, the command stays to edit, nothing runs.
    let mut s = rt.state;
    let escape = KeyEvent { key: Key::Escape, mods: Default::default() };
    assert!(composer_input_key(&mut s, &escape, &mut Tx::default()));
    assert_eq!(s.draft.text, "echo hello");
    assert!(s.terminal.commands.is_empty(), "leaving command mode runs nothing");
    let rt = drawn(s);
    assert!(!words(&rt).iter().any(|w| w.contains("Command mode")), "the note goes with the mark");
}

// case: shows the person's command, its output and its exit code, and Stop only while it runs
#[test]
fn shows_the_persons_command_its_output_and_its_exit_code_and_stop_only_while_it_runs() {
    let dir = Dir(std::env::temp_dir().join(format!("locust-command-mode-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let mut s = State::default();
    let running = own_command::Running::start("echo hello; sleep 30", &dir.0).expect("the command starts");
    s.terminal.commands.push(Entry { key: key(&s), command: "echo hello; sleep 30".into(), running: Some(running), result: None, carried: false });
    let mut rt = drawn(s);
    let said = words(&rt);
    assert!(said.iter().any(|w| w.starts_with("!echo hello")), "{said:?}");
    assert!(said.iter().any(|w| w == "Running"), "{said:?}");
    let stop = stop_button(&rt).expect("Stop, while it runs");
    assert_eq!(stop.role, "button");

    // Stop ends it, and the entry says it was stopped, with no Stop left.
    for _ in 0..6 {
        rt.frame(0.016);
    }
    let (x, y) = rt.find("command-stop-0").expect("Stop on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 {
        rt.frame(0.016);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !rt.state.terminal.command_jobs.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the Stop worker did not answer");
        rt.update_if(|s, _| poll_command_jobs(s));
        std::thread::yield_now();
    }
    assert!(rt.state.terminal.commands[0].running.as_ref().is_some_and(|r| r.stopped), "the press reached Stop");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while rt.state.terminal.commands[0].result.is_none() {
        assert!(std::time::Instant::now() < until, "the stopped command never ended");
        rt.update(|s, _| {
            poll(s);
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for _ in 0..30 {
        rt.frame(0.05);
    }
    assert!(words(&rt).iter().any(|w| w.starts_with("Stopped")), "{:?}", words(&rt));
    assert!(stop_button(&rt).is_none(), "no Stop once it has ended");

    // One that finished: its output and its exit code, and no Stop.
    let mut s = State::default();
    s.terminal.commands.push(Entry {
        key: key(&s),
        command: "echo hello".into(),
        running: None,
        result: Some(own_command::ResultRow { output: "hello".into(), omitted: None, exit: Some(0), stopped: false, elapsed: 12 }),
        carried: false,
    });
    let rt = drawn(s);
    let said = words(&rt);
    assert!(said.iter().any(|w| w == "!echo hello"), "{said:?}");
    assert!(said.iter().any(|w| w == "hello"), "{said:?}");
    assert!(said.iter().any(|w| w.starts_with("Exit 0")), "{said:?}");
    assert!(stop_button(&rt).is_none(), "{said:?}");
}

// Job 259: OwnCommand.tsx:5–10, shell.css:24853–24859. The mode
// explanation is ordinary muted text, not the amber mark's colour.
#[test]
fn command_mode_explanation_has_readable_drawn_light_ink_after_typing_bang() {
    fn light_thread(s: &mut State) {
        crate::scenes::thread_end_scene(s);
        s.appearance = Some(false);
    }
    const SCENES: &[(&str, fn(&mut State))] = &[("command-mode-contrast",light_thread)];
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let n=NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
    let dir=Dir(std::env::temp_dir().join(format!("locust-command-contrast-{}-{n}",std::process::id())));
    std::fs::create_dir(&dir.0).unwrap();
    let png=dir.0.join("screen.png");let tree=dir.0.join("tree.json");let script=dir.0.join("keys.json");
    // No Enter: this is only a person writing the next command in the box.
    std::fs::write(&script,serde_json::to_vec(&serde_json::json!([
        {"t":0.25,"type":"tap","key":"composer"},{"t":0.6,"type":"type","text":"!printf sample"}
    ])).unwrap()).unwrap();
    crate::picture_render(SCENES,vec![
        "--scene".into(),"command-mode-contrast".into(),"--theme".into(),"light".into(),
        "--size".into(),"1240x860".into(),"--scale".into(),"1".into(),"--at".into(),"1.25".into(),
        "--snap".into(),png.to_string_lossy().into_owned(),"--tree".into(),tree.to_string_lossy().into_owned(),
        "--script".into(),script.to_string_lossy().into_owned()
    ]);
    let tree:serde_json::Value=serde_json::from_slice(&std::fs::read(tree).unwrap()).unwrap();
    let all=tree["elements"].as_array().unwrap();
    let draft=all.iter().find(|e| e["key"]=="composer").unwrap();
    assert_eq!(draft["text"],"!printf sample");assert_eq!(draft["focused"],true);
    let note=all.iter().find(|e| e["text"]==own_command::MODE_NOTE).expect("actual mode explanation");
    assert_eq!(note["role"],"status");
    assert!(!all.iter().any(|e|e["key"].as_str().is_some_and(|k|k.starts_with("command-stop-"))),"no command was started");
    let image=rune::text::pixel_compare::Image::read_png(&png).expect("actual drawn command mode");
    let rect:[f64;4]=std::array::from_fn(|i|note["rect"][i].as_f64().unwrap());
    let (x0,y0)=(rect[0].ceil().max(0.0) as usize,rect[1].ceil().max(0.0) as usize);
    let x1=(rect[0]+rect[2]).floor().min(image.width as f64) as usize;
    let y1=(rect[1]+rect[3]).floor().min(image.height as f64) as usize;
    assert!(x1>x0&&y1>y0);
    let mut colors=std::collections::HashMap::<[u8;3],usize>::new();
    for y in y0..y1{for x in x0..x1{
        let at=(y*image.width as usize+x)*3;
        *colors.entry([image.rgb[at],image.rgb[at+1],image.rgb[at+2]]).or_default()+=1;
    }}
    let lum=|rgb:[u8;3]|{let d=rgb.map(|v|{let v=f64::from(v)/255.0;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}});
        0.2126*d[0]+0.7152*d[1]+0.0722*d[2]};
    let bg=*colors.iter().max_by_key(|(_,n)|**n).unwrap().0;
    let fg=*colors.keys().min_by(|a,b|lum(**a).total_cmp(&lum(**b))).unwrap();
    let contrast=(lum(bg)+0.05)/(lum(fg)+0.05);
    assert!(contrast>=4.5&&fg.iter().zip([95,101,99]).all(|(&a,b)|a.abs_diff(b)<=12),
        "actual command-mode explanation {fg:?} against {bg:?}: {contrast:.3}:1, must be readable muted text");
}

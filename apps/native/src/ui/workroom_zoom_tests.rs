//! Mount the real window, without a provider or a real account. The real
//! app key handler and the menu callbacks share exactly the same owner.
use super::*;
use rune::{Env, Mods, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Profile { root: std::path::PathBuf, store: store::Store }
impl Profile {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("locust-job245-zoom-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        Self { root, store }
    }
}
impl Drop for Profile { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

#[inline(never)]
fn state(profile: &Profile) -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.demo = true;
    s.data = Some(profile.store.clone());
    s.browser.initialized = true;
    s.layout_pref = "auto".into();
    crate::composer_wiring::load_startup_appearance(&mut s, &profile.store, "darwin");
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s
}

#[inline(never)]
fn window(profile: &Profile) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::with_text(state(profile), crate::view, (1120.,720.), Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key = Some(crate::on_key);
    // The startup poll applies the already-read profile zoom. No services
    // are configured in this demo window.
    rt.update(|s,tx| sync(s,tx));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) { for _ in 0..12 { rt.frame(0.05); } }
fn mods() -> Mods {
    Mods { cmd: true, ctrl: !cfg!(target_os="macos"), logo: cfg!(target_os="macos"), ..Default::default() }
}
fn command(rt: &mut Runtime<State>, c: char, shift: bool) {
    rt.key(KeyEvent { key: Key::Command(c), mods: Mods { shift, ..mods() } });
    settle(rt);
}
fn drawn(rt: &Runtime<State>, key: &str) -> [f32;4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref()==Some(key))
        .unwrap_or_else(|| panic!("missing {key}")).rect
}
fn near(a: f32,b: f32) { assert!((a-b).abs()<0.03,"{a} vs {b}"); }
fn focus(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.focused).and_then(|e| e.key)
}
fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref()==Some(key))
}

#[test]
fn job245_b_zoom_reflows_real_small_workroom_and_keeps_the_draft() {
    let p = Profile::new();
    let mut rt = window(&p);
    assert!(has(&rt,"rail"), "1120 points starts as the compact rail");
    let old = drawn(&rt,"app-body");
    let (x,y) = rt.find("composer").expect("real composer");
    let point = rt.logical_to_window([x,y,0.,0.]);
    let (x,y) = rt.window_to_logical((point[0],point[1]));
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.key(KeyEvent::from(Key::Text("A draft".into())));
    settle(&mut rt);
    assert_eq!(rt.state.draft.text,"A draft");
    let focused = focus(&rt);
    assert_eq!(focused.as_deref(),Some("composer"));
    command(&mut rt,'-',false);
    let wanted = 1.2_f32.powf(-0.5);
    near(rt.view_zoom(), wanted);
    assert_eq!(rt.window_viewport(),(1120.,720.));
    assert!(has(&rt,"sidebar"), "zoomed-out logical width now exceeds Electron's 1199 rail cutoff");
    let new = drawn(&rt,"app-body");
    assert!(new[2] > old[2], "layout gets more logical room, not a picture shrink");
    assert_eq!(focus(&rt),focused);
    command(&mut rt,'=',false);
    near(rt.view_zoom(),1.);
    assert!(has(&rt,"rail"));
    command(&mut rt,'+',true);
    near(rt.view_zoom(),1.2_f32.powf(0.5));
    assert_eq!(rt.state.draft.text,"A draft","zoom key is never typed into the field");
    rt.key(KeyEvent::from(Key::Text(" still here".into())));
    settle(&mut rt);
    assert_eq!(rt.state.draft.text,"A draft still here");
    command(&mut rt,'0',false);
    near(rt.view_zoom(),1.);
    let restored = drawn(&rt,"app-body");
    near(restored[2],old[2]);
}

#[test]
fn job245_b_zoom_bounds_half_steps_and_menu_callbacks_survive_restart() {
    let p=Profile::new();
    let mut rt=window(&p);
    // Run the callbacks actually registered in tray_window.rs, on the
    // mounted window's transaction path. GUI AppKit menu activation is a Mac gate.
    rt.update(larger); settle(&mut rt);
    near(rt.view_zoom(),1.2_f32.powf(0.5));
    for _ in 0..20 {rt.update(larger);}
    settle(&mut rt); near(rt.view_zoom(),5.0);
    // Report the actual clipped controls at the maximum; never conflate the
    // clamp and a usable 224x144 layout. The existing minimum workroom width
    // is 380 logical points; only the real mounted rectangles can tell what
    // remains accessible in this state.
    assert_eq!(rt.window_viewport(),(1120.,720.));
    for key in ["rail","composer","send","mode-chip","model-chip","plus"] {
        let element=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key));
        if let Some(e)=element {
            let rect=rt.logical_to_window(e.rect);
            let visible=rt.logical_to_window(e.visible);
            eprintln!("job245 maximum zoom {key}: drawn {rect:?}, visible {visible:?}");
        } else { eprintln!("job245 maximum zoom {key}: not drawn"); }
    }
    rt.update(smaller); settle(&mut rt); near(rt.view_zoom(),5.0/1.2_f32.sqrt());
    for _ in 0..40 {rt.update(smaller);}
    settle(&mut rt); near(rt.view_zoom(),0.25);
    rt.update(larger); settle(&mut rt); near(rt.view_zoom(),0.25*1.2_f32.sqrt());
    // Persist through the ordinary ordered writer; not a fixture assigning
    // a chosen view scale to the next runtime.
    crate::settings_panel::finish_io_test(&mut rt.state);
    let expected=rt.view_zoom();
    let level=rt.state.settings_panel.view_zoom.level();
    assert!((workspace_settings::load_view_zoom(&p.store)-level).abs()<1e-12);
    assert_eq!(workspace_settings::load(&p.store).unwrap().reply_size,"standard");
    drop(rt);
    let mut fresh=window(&p);
    near(fresh.view_zoom(),expected);
    rt_reset(&mut fresh);
    assert!(has(&fresh,"composer")&&has(&fresh,"rail"),"Actual Size makes the normal controls reachable again");
    crate::settings_panel::finish_io_test(&mut fresh.state);
    assert_eq!(workspace_settings::load_view_zoom(&p.store),0.);
}
fn rt_reset(rt: &mut Runtime<State>) { rt.update(reset);settle(rt);near(rt.view_zoom(),1.); }

#[test]
fn job245_b_zoom_keys_use_primary_modifier_and_numpad_only() {
    use rune::PhysicalKeyCode as Code;
    for mac in [false,true] {
        let primary = Mods {cmd:true,ctrl:!mac,logo:mac,..Default::default()};
        let key = |c,mods| KeyEvent {key:Key::Command(c),mods};
        for (code,c,expected) in [(Code::NumpadAdd,'+',Action::Larger),(Code::NumpadSubtract,'-',Action::Smaller),(Code::Numpad0,'0',Action::Reset)] {
            assert_eq!(action(&key(c,primary),Some(code),mac),Some(expected));
            // Physical identity is retained by the OS boundary; a scripted
            // bridge may supply the symbol as Text instead of Command.
            let text=KeyEvent { key:Key::Text(c.to_string()),mods:primary };
            assert_eq!(action(&text,Some(code),mac),Some(expected));
            assert_eq!(action(&key(c,Mods{alt:true,..primary}),Some(code),mac),None);
        }
        assert_eq!(action(&key('=',primary),None,mac),Some(Action::Larger));
        assert_eq!(action(&key('+',Mods{shift:true,..primary}),None,mac),Some(Action::Larger));
        assert_eq!(action(&key('-',Mods{shift:true,..primary}),None,mac),None);
        assert_eq!(action(&key('0',Mods{shift:true,..primary}),None,mac),None);
        let other=if mac {Mods{ctrl:true,..primary}} else {Mods{logo:true,..primary}};
        assert_eq!(action(&key('=',other),None,mac),None);
        assert_eq!(action(&key('=',Mods::default()),None,mac),None);
    }
}

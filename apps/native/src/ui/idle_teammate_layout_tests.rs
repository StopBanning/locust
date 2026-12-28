//! The rendered window, not the layout builder. Electron's idle-teammate tests pin the words,
//! not the CSS; the expected measurements here come from IdleTeammate.tsx and shell.css.
use super::*;
use rune::{ElementInfo, Env, Runtime, TextStyle, text::TextSystem};

fn drawn(width: f32, height: f32) -> Vec<ElementInfo> {
    drawn_with_mono(width, height, "Geist Mono")
}

fn drawn_with_mono(width: f32, height: f32, mono: &str) -> Vec<ElementInfo> {
    let mut s = State::default();
    s.demo = true;
    s.selected = 0;
    s.teammates = vec![Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: None,
    }];
    s.conversations.insert("tm_codec".into(), Conversation::default());

    let text = TextSystem::new(crate::look::FONTS, ("Figtree", mono));
    let mut rt = Runtime::with_text(s, crate::view, (width, height), Env::new(true, 2.0), text);
    rt.frame(0.0);
    // The real window reads its width from the first layout.
    for _ in 0..16 {
        rt.frame(0.05);
    }
    rt.elements()
}

fn only(key: &str, all: &[ElementInfo]) -> ElementInfo {
    all.iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.visible[3] > 0.0)
        .unwrap_or_else(|| panic!("no visible {key}"))
        .clone()
}

fn near(actual: f32, expected: f32) {
    // Coordinates are snapped to half-point device pixels at the fixture's scale.
    assert!((actual - expected).abs() <= 0.5, "{actual} instead of {expected}");
}

fn rendered_words_match(found: &ElementInfo, words: &str, style: TextStyle) {
    assert_eq!(found.text.as_deref(), Some(words));
    let mut typesetter = TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let (width, height) = typesetter.measure(words, style, 2.0);
    near(found.rect[2], width);
    near(found.rect[3], height);
}

#[test]
fn the_empty_thread_puts_a_large_bold_name_under_the_face() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let all = drawn(1440.0, 1000.0);
    let title = only("idle-name", &all);
    let face = only("bot-idle-teammate", &all);
    // IdleTeammate.tsx:164-165: 56px face, then an h1.
    // Chromium's plain h1 is 2em bold; tokens.css:500,570 gives the body 13.5px and 1.55 leading.
    assert_eq!((face.rect[2], face.rect[3]), (56.0, 56.0));
    assert_eq!(title.role, "heading");
    rendered_words_match(&title, "Codec", TextStyle { size: 27.0, weight: 700.0, line_height: 41.85, ..type_::BODY });
    // h1's block margin (.67em) adds to the parent's 12px gap (shell.css:5010).
    near(title.rect[1] - (face.rect[1] + 56.0), 12.0 + 0.67 * 27.0);
}

#[test]
fn the_face_name_and_role_start_at_the_same_left_edge_as_the_starters() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let all = drawn(1440.0, 1000.0);
    let column = only("idle-column", &all).rect;
    let pane = only("idle-teammate-scroll", &all).rect;
    // shell.css:4987-5012: one centred 840px column, with its contents aligned left.
    near(column[0] + column[2] / 2.0, pane[0] + pane[2] / 2.0);
    near(column[1] + column[3] / 2.0, pane[1] + pane[3] / 2.0);
    near(column[2], 840.0);
    for key in ["bot-idle-teammate", "idle-name", "idle-description", "idle-starters"] {
        near(only(key, &all).rect[0], column[0]);
    }
}

#[test]
fn the_three_starter_buttons_fill_the_column_and_leave_eight_points_between_them() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let all = drawn(1130.0, 1000.0);
    let starter_list = only("idle-starters", &all).rect;
    // tokens.css:679 supplies 68vw between 760px and 840px, not a fraction of the workroom.
    near(starter_list[2], 768.4);
    for i in 0..3 {
        let button = only(&format!("idle-starter-{i}"), &all);
        assert_eq!(button.role, "button");
        near(button.rect[0], starter_list[0]);
        near(button.rect[2], starter_list[2]);
        if i > 0 {
            let prev = only(&format!("idle-starter-{}", i - 1), &all).rect;
            // shell.css:15349-15364 and tokens.css:576: all full width, with an 8px grid gap.
            near(button.rect[1] - (prev[1] + prev[3]), 8.0);
        }
    }
}

#[test]
fn the_hint_is_centred_in_geist_even_with_paper_mono_for_code() {
    // Electron's footnote uses --lc-font-mono, not the code font preference.
    let _fonts = rune::text::with_families("Figtree", "Paper Mono, Geist Mono");
    let all = drawn_with_mono(1440.0, 1000.0, "Paper Mono, Geist Mono");
    let hint = only("idle-hint", &all);
    let column = only("idle-column", &all).rect;
    near(hint.rect[0] + hint.rect[2] / 2.0, column[0] + column[2] / 2.0);
    // shell.css:8613-8620: mono, with tracking 0.02em; .lc-empty p at :5776-5781
    // wins on size (13px beats the class's 10.5px), but does not set family or tracking.
    rendered_words_match(
        &hint,
        "Pick one, or say what you need below.",
        TextStyle { size: 13.0, weight: 400.0, line_height: 20.15, tracking: 0.26, ..type_::BODY }.mono(),
    );
}

fn window_with_turns(turns: Vec<(String, String)>) -> Vec<ElementInfo> {
    let mut s = State::default();
    s.demo = true;
    s.selected = 0;
    s.teammates = vec![Teammate {
        id: "tm_codec".into(), name: "Codec".into(), role: "Code & Migrations".into(), runtime: Some("codex".into()),
        model: None, account: None, busy: false, runs_in: "accept-edits".into(), folder: None,
    }];
    s.conversations.insert("tm_codec".into(), Conversation { conversation_id: None, turns });
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    for _ in 0..8 { rt.frame(0.05); }
    rt.elements()
}

// App.tsx:10088-10144: the start screen takes the whole workroom, with no header; TitleBar.tsx:36-38 then carries the
// browser and terminal buttons, each a 30 square `.lc-headicon` (shell.css:15965-15975).
#[test]
fn the_start_screen_has_no_workroom_header_and_its_browser_and_terminal_sit_in_the_title_bar() {
    let start = window_with_turns(vec![]);
    let shown = |all: &[ElementInfo], pick: &dyn Fn(&ElementInfo) -> bool| all.iter().find(|e| !e.exiting && pick(e)).cloned();
    assert!(shown(&start, &|e| e.key.as_deref() == Some("thread-header")).is_none(), "a header over the start screen");
    let terminal = shown(&start, &|e| e.key.as_deref() == Some("terminal-toggle")).expect("the terminal button");
    let browser = shown(&start, &|e| e.label.as_deref() == Some("Browser")).expect("the browser button");
    for button in [&terminal, &browser] {
        assert!(button.rect[1] + button.rect[3] <= 38.0, "in the 38px title bar: {:?}", button.rect);
        assert_eq!((button.rect[2], button.rect[3]), (30.0, 30.0), "{:?}", button.rect);
    }
    assert!(browser.rect[0] < terminal.rect[0], "Browser, then Terminal (TitleBar.tsx:37-38)");
    // App.tsx:3030,9379–9380 (3f8b2e0b2): a saved turn is not itself
    // runs.get(shownKey). Before the shown run is held, Terminal stays up top.
    let history_only = window_with_turns(vec![("You".into(), "hello".into())]);
    let terminal = shown(&history_only, &|e| e.key.as_deref() == Some("terminal-toggle"))
        .expect("Terminal while there are saved turns but no held run");
    assert!(terminal.path.contains("/titlebar/"), "saved turns do not move Terminal: {}", terminal.path);

    // App.tsx:10383 mounts the other Terminal in the workroom header for
    // a run the window holds. Use the real approval ledger fixture here.
    let mut s = State::default();
    crate::scenes::approval_scene_dark(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    assert!(s.ledger.is_some(), "the workroom checks a mounted ledger");
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0),
        TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for _ in 0..8 { rt.frame(0.05); }
    let talked = rt.elements();
    assert!(shown(&talked, &|e| e.key.as_deref() == Some("thread-header")).is_some());
    let terminal = shown(&talked, &|e| e.key.as_deref() == Some("terminal-toggle")).expect("the terminal button");
    assert!(terminal.path.contains("/thread-header-actions/"), "the held run owns Terminal: {}", terminal.path);
    assert!(terminal.rect[1] >= 38.0, "back in the workroom header: {:?}", terminal.rect);
}

// IdleTeammate.tsx:161–182; shell.css:3342–3379,4987–5012,18074–18085.
// Native draws the real idle workroom beside Terminal, whose narrow seat
// exercises stable horizontal gutters, not the unconstrained max width.
#[test]
fn job235_idle_teammate_beside_terminal_keeps_the_same_stable_insets() {
    let mut rt=idle_narrow_window();
    assert!(rt.find("terminal-panel").is_some());
    let all=rt.elements();
    let pane=only("idle-teammate-scroll",&all).rect;
    let column=only("idle-column",&all).rect;
    assert!(pane[2]<760.0+52.0,"Terminal did not constrain the workroom");
    assert!((column[0]-pane[0]-26.0).abs()<0.75,"idle column {column:?} pane {pane:?}");
    assert!((pane[0]+pane[2]-column[0]-column[2]-26.0).abs()<0.75);
    for key in ["bot-idle-teammate","idle-name"] { near(only(key,&all).rect[0],column[0]); }
    rt.set_viewport((1120.0,1240.0),1.0);
    for _ in 0..20 {rt.frame(0.1);}
    let tall=rt.elements();
    let tall_pane=only("idle-teammate-scroll",&tall).rect;
    let tall_column=only("idle-column",&tall).rect;
    assert!((tall_column[0]-tall_pane[0]-26.0).abs()<0.75);
    assert!((tall_pane[0]+tall_pane[2]-tall_column[0]-tall_column[2]-26.0).abs()<0.75);
    assert!((tall_column[2]-column[2]).abs()<0.75,"the stable seat changed with height");
    for key in ["bot-idle-teammate","idle-name","idle-description","idle-starters"] { near(only(key,&tall).rect[0],tall_column[0]); }
    eprintln!("Idle beside terminal: short {column:?} in {pane:?}; tall {tall_column:?} in {tall_pane:?}");
}

#[inline(never)]
fn idle_narrow_window()->Box<Runtime<State>> {
    let mut s=State::default();
    s.demo=true;
    s.browser.initialized=true;
    s.selected=0;
    s.teammates=vec![Teammate {
        id:"tm_idle".into(),name:"A teammate with a long name".into(),role:"Code & Migrations".into(),
        runtime:Some("codex".into()),model:None,account:None,busy:false,runs_in:"accept-edits".into(),folder:None,
    }];
    s.conversations.insert("tm_idle".into(),Conversation::default());
    s.terminal.preview=Some(crate::terminal::parser(6,40));
    s.terminal.open=true;
    let fonts=TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1120.0,720.0),Env::new(true,1.0),fonts));
    for _ in 0..20 {rt.frame(0.1);}
    rt
}

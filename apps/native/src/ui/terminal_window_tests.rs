//! The terminal in the whole window (main.rs `view`), as App.tsx places it: on the workroom only
//! (`visible={terminalOpen && screen === 'workroom'}`, App.tsx:11144), at 42% of the window clamped 520-900
//! (shell.css:7885-7887), and in the compact layout floating over the right edge with the conversation kept clear of
//! it (shell.css:9816 `.lc-shell.is-compact.has-viewer .lc-workroom { padding-right: var(--lc-viewer-width) }`).
use super::*;
use rune::{Env, Runtime};

fn window(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}
fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
}
fn open() -> State {
    let mut s = State::default();
    s.terminal.open = true;
    s
}

#[test]
fn the_terminal_takes_its_share_of_the_window_on_the_conversation() {
    let rt = window(open(), 1600.0);
    let panel = rect(&rt, "terminal-panel").expect("open on the conversation, the terminal is drawn");
    assert!((panel[2] - 1600.0 * 0.42).abs() < 1.0, "42% of a 1600 window: {panel:?}");
    let wide = window(open(), 2400.0);
    assert!((rect(&wide, "terminal-panel").unwrap()[2] - 900.0).abs() < 1.0, "never wider than 900");
}

#[test]
fn the_terminal_shows_on_the_workroom_only_not_over_another_page() {
    let mut s = open();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    let rt = window(s, 1600.0);
    assert!(rect(&rt, "terminal-panel").is_none(), "Settings is open: the terminal waits for the workroom");
}

#[test]
fn in_the_compact_layout_the_conversation_keeps_clear_of_the_terminal() {
    let mut s = open();
    s.layout_pref = "compact".into();
    // A conversation open, so its message box is drawn (the seam tests' pane, terminal_thread_tests.rs).
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("mission_1".into()), turns: Vec::new() },
        items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
        snapshot: Default::default(),
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let rt = window(s, 1400.0);
    let panel = rect(&rt, "terminal-panel").expect("drawn in the compact layout too");
    let composer = rect(&rt, "composer").expect("the message box is drawn");
    assert!(composer[0] + composer[2] <= panel[0] + 1.0, "the message box ends where the terminal begins: {composer:?} {panel:?}");
}


fn terminal_key(rt: &mut Runtime<State>) {
    rt.on_key = Some(crate::on_key);
    rt.key(KeyEvent { key: Key::Command('`'), mods: rune::Mods { ctrl: true, ..Default::default() } });
    for _ in 0..4 { rt.frame(0.05); }
}

// case: App.tsx:2093–2111,9450,11250–11255: the title button returns Settings to the workroom; Changes also gives way.
// Closing Browser hides its view, not its already-open tab.
#[test]
fn terminal_opening_shows_the_workroom_and_hides_competing_panes_without_discarding_tabs() {
    for page in [pages::Page::Settings, pages::Page::Changes] {
        let mut s = State::default();
        pages::show(&mut s, page);
        s.terminal.preview = Some(terminal::parser(6, 40));
        let tab = {
            let mut host = crate::invariants::lock(&s.browser.host);
            let tab = host.add(crate::browser::Profile(None)).unwrap();
            host.open = true;
            tab
        };
        s.inspector_open = true;
        s.cloud.open = true;
        s.background_runs.open = true;
        s.review = Some(review_changes::Review {
            teammate_id: "old".into(), name: "Other".into(), folder: Default::default(), review: None,
            preview: None, problem: None, showing: None, turn_text: None, note: None, editing: false,
            message: TextEdit::default(), working: false, was_running: false,
        });
        s.beside = Some(beside::BesideState {
            mission_id: "another".into(), title: "Another conversation".into(), owner_name: None,
            items: vec![ledger::Item::User("First message".into())], ..Default::default()
        });
        s.file_view = Some((reply_actions::FileTarget {
            path: "elsewhere.txt".into(), start: 1, end: 1,
        }, Err("A former viewer refusal.".into())));
        let mut rt = window(s, 1600.0);
        if page == pages::Page::Settings {
            let (x, y) = rt.find("terminal-toggle").expect("the title bar offers Terminal in Settings");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..4 { rt.frame(0.05); }
        } else {
            terminal_key(&mut rt);
        }
        assert_eq!(rt.state.page, pages::Page::Conversation);
        assert!(rt.find("terminal-panel").is_some());
        assert!(rt.find("settings-shell").is_none());
        assert!(rt.find("changes-panel").is_none());
        assert!(rt.find("browser-panel").is_none());
        let host = crate::invariants::lock(&rt.state.browser.host);
        assert!(!host.open);
        assert_eq!(host.active, Some(tab));
        assert_eq!(host.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [tab]);
        assert!(!rt.state.inspector_open, "Activity closed");
        assert!(rt.state.review.is_none(), "Review changes closed");
        assert!(rt.state.beside.is_none(), "conversation beside closed");
        assert!(rt.state.file_view.is_none(), "the viewer and its refusal closed");
        assert!(!rt.state.cloud.open, "Cloud Tasks closed");
        assert!(!rt.state.background_runs.open, "Background Runs closed");
    }
}

// case: App.tsx:2097–2111,9939–9944,11250–11252: Compare stays in the workroom when Terminal opens or hides.
#[test]
fn terminal_opens_and_hides_beside_the_comparison_without_closing_it() {
    let mut s = State::default();
    pages::show(&mut s, pages::Page::Compare);
    s.compare.active_id = Some("compare-in-the-workroom".into());
    s.terminal.preview = Some(terminal::parser(6, 40));
    let mut rt = window(s, 1600.0);
    for open in [true, false] {
        terminal_key(&mut rt);
        assert_eq!(rt.state.page, pages::Page::Compare, "Terminal is beside Compare, not instead of it");
        assert_eq!(rt.state.compare.active_id.as_deref(), Some("compare-in-the-workroom"));
        assert_eq!(rt.find("terminal-panel").is_some(), open);
    }
}

// case: App.tsx:2097–2111,9550–9557,10024–10033,10084,11250: Home already is the workroom; keep it beside Terminal.
#[test]
fn terminal_opens_beside_home_without_replacing_its_cover() {
    let mut s = State::default();
    pages::show(&mut s, pages::Page::Home);
    s.terminal.preview = Some(terminal::parser(6, 40));
    let mut rt = window(s, 1600.0);
    terminal_key(&mut rt);
    assert_eq!(rt.state.page, pages::Page::Home);
    assert!(rt.find("terminal-panel").is_some());
}

// Electron App.tsx:9366–9371; shell.css:7885–7894,9785–9842.
// Build a single window in each non-inlined test; no real process/browser.
#[derive(Clone, Copy)]
enum CompactPanel { File, Changes, Terminal, Browser, Inspector }

#[inline(never)]
fn compact_panel_window(which: CompactPanel, width:f32) -> Box<Runtime<State>> {
    let mut s=State::default();
    crate::scenes::ledger_scene(&mut s,false,false);
    let pane=s.ledger.as_mut().unwrap();
    pane.items=vec![
        ledger::Item::User("A fixture question.".into()),
        ledger::Item::Assistant{item_id:"compact-fixture-answer".into(),text:"A quiet reply with enough words to measure the remaining reading width.".into(),r#final:true},
    ];
    pane.snapshot.items=pane.items.clone();
    let folder=std::path::PathBuf::from("/tmp/locust-compact-panel-fixture");
    pane.header.folder=Some(folder.to_string_lossy().into_owned());
    s.home.folder_path=Some(folder.to_string_lossy().into_owned());
    s.commit.changes=Some((folder.clone(),locust_core::folder_commit::FolderChanges::Changes{
        branch:"main".into(),files:vec![locust_core::folder_commit::ChangedFile{path:"fixture.txt".into(),status:locust_core::folder_commit::ChangeStatus::Modified}],remote:None
    }));
    match which {
        CompactPanel::File=>s.file_view=Some((reply_actions::FileTarget{path:"fixture.txt".into(),start:0,end:0},Ok("A local fixture, not a live file.".into()))),
        CompactPanel::Changes=>{
            s.changes.open=true;s.changes.folder=folder.clone();
            s.changes.diff=Some(Err("Fixture reading refused.".into()));
            s.changes_repo=Some((folder,true));
        }
        CompactPanel::Terminal=>s.terminal.open=true,
        CompactPanel::Browser=>{
            crate::invariants::lock(&s.browser.host).open=true;
            s.browser.initialized=true;
        }
        CompactPanel::Inspector=>s.inspector_open=true,
    }
    let fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(width,720.0),Env::new(true,1.0),fonts));
    for _ in 0..12 {rt.frame(0.05);}
    rt.settle_all();rt.frame(0.0);
    rt
}

#[inline(never)]
fn check_compact_panel(which:CompactPanel,key:&str,expected:f32,wide:bool) {
    let rt=compact_panel_window(which,1120.0);
    let all=rt.elements();
    let get=|key:&str|all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"));
    let panel=get(key);
    let header=get("thread-header");
    let messages=get("messages");
    let composer=get("composer-box");
    let rail=get("rail");
    let near=|a:f32,b:f32| assert!((a-b).abs()<1.1,"{key}: {a} != {b}");
    near(panel.rect[2],expected);
    near(panel.rect[0]+panel.rect[2],1120.0);
    near(rail.rect[2],64.0);
    near(messages.rect[0],rail.rect[0]+rail.rect[2]);
    near(messages.rect[0]+messages.rect[2],panel.rect[0]);
    near(header.rect[0]+header.rect[2],panel.rect[0]);
    let word=all.iter().find(|e|!e.exiting&&e.text.as_deref().is_some_and(|word|word.contains("A quiet reply with enough words"))).expect("drawn reply");
    assert!(word.rect[0]>=messages.rect[0]&&word.rect[0]+word.rect[2]<=panel.rect[0]+1.0,"word {word:?}");
    assert!(composer.rect[0]>=messages.rect[0]&&composer.rect[0]+composer.rect[2]<=panel.rect[0]+1.0,"composer {composer:?}");
    assert!(composer.rect[2]>messages.rect[2]-140.0,"a second inset did not take another panel out of the box");
    assert!(rt.layout_audit().iter().find(|p|p.path==panel.path).unwrap().absolute,"compact {key} floats, not a row sibling");
    if wide {
        let commit=get("commit-header");
        assert_eq!(commit.label.as_deref(),Some("Commit"));
        assert!(commit.help.is_some()&&commit.focusable);
        assert!(!all.iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Commit")&&e.path.starts_with(&commit.path)),"icon keeps its name, not the visible word");
    }
    println!("{key}\tpanel={:?}\tthread={:?}\twords={:?}\tcomposer={:?}",panel.rect,messages.rect,word.rect,composer.rect);
}

#[test] fn job235_compact_file_has_one_inset(){check_compact_panel(CompactPanel::File,"file-reader",492.8,false)}
#[test] fn job235_compact_changes_has_one_inset(){check_compact_panel(CompactPanel::Changes,"changes-panel",520.0,true)}
#[test] fn job235_compact_terminal_has_one_inset(){check_compact_panel(CompactPanel::Terminal,"terminal-panel",520.0,true)}
#[test] fn job235_compact_browser_has_one_inset(){check_compact_panel(CompactPanel::Browser,"browser-panel",520.0,true)}
#[test] fn job235_compact_inspector_has_one_inset(){check_compact_panel(CompactPanel::Inspector,"inspector-panel",344.0,false)}

#[test]
fn job235_changes_icon_only_header_even_in_a_wide_workroom() {
    let rt=compact_panel_window(CompactPanel::Changes,1800.0);
    let all=rt.elements();
    let commit=all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("commit-header")).unwrap();
    assert_eq!(commit.label.as_deref(),Some("Commit"));
    assert!(commit.help.is_some()&&commit.focusable);
    assert!(!all.iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Commit")&&e.path.starts_with(&commit.path)));
    let panel=all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("changes-panel")).unwrap();
    assert!((panel.rect[2]-756.0).abs()<1.0);
    assert!(!rt.layout_audit().iter().find(|p|p.path==panel.path).unwrap().absolute);
}


#[test]
fn job235_browser_waits_for_the_workroom_without_closing_its_tabs(){
    let mut rt=compact_panel_window(CompactPanel::Browser,1120.0);
    let tab=crate::invariants::lock(&rt.state.browser.host).add(crate::browser::Profile(None)).unwrap();
    assert!(rt.find("browser-panel").is_some());
    rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Settings));
    for _ in 0..8 {rt.frame(0.05);}
    rt.settle_all();rt.frame(0.0);
    assert!(rt.find("browser-panel").is_none());
    {
        let host=crate::invariants::lock(&rt.state.browser.host);
        assert!(host.open&&host.tabs.iter().any(|t|t.id==tab));
    }
    rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Conversation));
    for _ in 0..8 {rt.frame(0.05);}
    rt.settle_all();rt.frame(0.0);
    assert!(rt.find("browser-panel").is_some());
}

//! Electron `FirstLaunch.tsx` `teamAndFolder`, seen in live hour 1 (fault 12): with a folder open, Home still drew
//! the folder strip ("Pick it before the first conversation", Choose folder). Electron keeps the strip for the two cases
//! that need it, no folder chosen and a folder Locust made itself; an open folder shows in the composer's foot.
use super::*;

const LEDE: &str = "Every teammate works inside one project folder. Pick it before the first conversation.";

fn home(folder: Option<&str>, invented: bool) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    s.home.folder_path = folder.map(Into::into);
    s.home.folder_invented = invented;
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1215.0, 4000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

fn said(all: &[rune::ElementInfo]) -> Vec<String> {
    all.iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect()
}

fn strip_drawn(all: &[rune::ElementInfo]) -> bool {
    all.iter().any(|e| e.key.as_deref() == Some("home-folder-strip"))
}

#[test]
fn with_a_folder_open_home_draws_no_folder_strip() {
    let all = home(Some("/Users/locust/work/locust"), false);
    let words = said(&all);
    assert!(!strip_drawn(&all), "{words:?}");
    assert!(!words.iter().any(|w| w == LEDE || w == "No folder chosen" || w == "Choose folder"), "{words:?}");
    // The folder is not said on Home either: the composer's foot says it.
    assert!(!words.iter().any(|w| w.contains("/Users/locust/work/locust")), "{words:?}");
}

#[test]
fn with_no_folder_chosen_home_asks_for_one_before_the_first_conversation() {
    let all = home(None, false);
    let words = said(&all);
    assert!(strip_drawn(&all));
    assert!(words.iter().any(|w| w == "No folder chosen"), "{words:?}");
    assert!(words.iter().any(|w| w == LEDE), "{words:?}");
    assert!(words.iter().any(|w| w == "Choose folder"), "{words:?}");
}

#[test]
fn a_folder_locust_made_is_said_with_its_path_and_can_be_changed() {
    let all = home(Some("/Users/someone/Documents/Locust"), true);
    let words = said(&all);
    assert!(strip_drawn(&all));
    assert!(words.iter().any(|w| w == "Locust made a folder to work in"), "{words:?}");
    assert!(
        words.iter().any(|w| w == "Teammates will work in /Users/someone/Documents/Locust — it is new and empty. Point them at your own project instead."),
        "{words:?}"
    );
    assert!(words.iter().any(|w| w == "Choose folder"), "{words:?}");
    assert!(!words.iter().any(|w| w == LEDE), "{words:?}");
}


#[inline(never)]
fn job259_ready_home(dark: bool, store: &store::Store) -> Box<rune::Runtime<State>> {
    let mut s=State::default();
    crate::scenes::job232_scenes::first_ready(&mut s);
    s.data=Some(store.clone());
    s.restore_scan_home=Some(store.root().parent().unwrap().to_owned());
    s.appearance=Some(dark);
    let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1240.,860.),rune::Env::new(dark,1.0)));
    for _ in 0..16 {rt.frame(0.05);}
    rt
}

#[test]
fn job259_ready_missing_folder_precedes_templates_until_a_folder_is_chosen() {
    for dark in [true,false] {
        let (_temp,store)=crate::org::tests::temp_store();
        let chosen=store.root().parent().unwrap().join("made-up-project");
        std::fs::create_dir_all(&chosen).unwrap();
        let mut rt=job259_ready_home(dark,&store);
        let rect=|rt:&rune::Runtime<State>,key:&str|rt.elements().into_iter()
          .find(|e|!e.exiting && e.key.as_deref()==Some(key)).expect(key).rect;
        let templates=rect(&rt,"home-templates");
        let folder=rect(&rt,"home-folder-strip");
        assert!(folder[1]+folder[3]<=templates[1],"the ready missing-folder action comes first");
        assert!(rt.find("home-choose-folder").is_some());
        assert_eq!(rt.elements().iter().filter(|e|!e.exiting&&e.key.as_deref()==Some("home-folder-strip")).count(),1);
        // The restored-folder owner supplies this post-selection state. A real
        // chooser sequence is separately exercised in restored_folders_card_tests.
        rt.update(|s,_|{s.home.folder_path=Some("/tmp/made-up-locust-project".into());s.home.folder_invented=true;});
        for _ in 0..16 {rt.frame(0.05);}
        let templates=rect(&rt,"home-templates");
        let folder=rect(&rt,"home-folder-strip");
        assert!(templates[1]+templates[3]<=folder[1],"a suggested folder has the old order");
        rt.update(|s,_|{s.home.folder_path=None;s.home.folder_invented=false;});
        for _ in 0..16 {rt.frame(0.05);}
        let (x,y)=rt.find("home-choose-folder").expect("real chooser");
        assert!(rt.element_at(x,y).is_some_and(|hit|hit.path().split('/').any(|k|k=="home-choose-folder")));
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(Some(chosen.clone())).unwrap();
        for _ in 0..16 {rt.frame(0.05);}
        assert!(rt.find("home-templates").is_some());
        assert!(rt.find("composer").is_some());
        assert_eq!(rt.state.workspace_notice,None,"the choice was taken");
        assert!(rt.find("home-folder-strip").is_none(),"chosen folder is shown in the ordinary composer, not a warning");
        assert_eq!(std::fs::canonicalize(rt.state.home.folder_path.as_deref().unwrap()).unwrap(),chosen.canonicalize().unwrap());
        rt.update(|s,_|{
            s.home.folder_path=None;
            if let Some(agents)=s.settings_panel.agents.as_mut(){
              for agent in agents {agent.ready=false;agent.status=locust_core::agents::Probe::Missing;}
            }
        });
        for _ in 0..16 {rt.frame(0.05);}
        let templates=rect(&rt,"home-templates");
        let folder=rect(&rt,"home-folder-strip");
        assert!(templates[1]+templates[3]<=folder[1],"without a ready agent the old order remains");
        rt.update(|s,_|{
            let agent=s.settings_panel.agents.as_mut().unwrap().first_mut().unwrap();
            agent.ready=true;agent.status=locust_core::agents::Probe::Ready;
            s.teammates=vec![Teammate{id:"tm_fixture".into(),name:"Mira".into(),role:"Code".into(),
                runtime:Some("codex".into()),model:None,account:None,busy:false,runs_in:"ask".into(),folder:None}];
        });
        for _ in 0..16 {rt.frame(0.05);}
        let team=rect(&rt,"home-team");
        let folder=rect(&rt,"home-folder-strip");
        assert!(team[1]+team[3]<=folder[1],"a real team has the old order, not the template-only proposal");
    }
}

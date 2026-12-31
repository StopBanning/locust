//! renderer/src/popular-skills-wait-for-keep.test.tsx, drawn headless on Settings › Teammates. Electron's cases also
//! grep its .tsx source for a string (the tile calls `look(pack.source, true)`, never `installSkillLibrary`); a Rust
//! source has no such lines to read, so the same behaviour is pressed instead: a tile looks, and nothing is kept until
//! Keep. A fake GitHub answers; nothing reaches the network.
use super::*;
use locust_core::chat_http::{HttpRequest, HttpResponse};
use locust_core::skill_library::{KeptSkill, git_blob_id};
use crate::settings_pages::SettingsPageId;
use rune::{Env, Runtime};
use serde_json::json;

pub(super) struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";

/// A pack with one skill that runs a script and one GitHub would not let Claude Code take.
pub(super) struct Pack;
impl HttpClient for Pack {
    fn send(&self, req: HttpRequest) -> Result<HttpResponse, String> {
        let files = [("skills/review/SKILL.md", "---\ndescription: Review it.\n---\n"), ("skills/review/scripts/check.py", "print(1)"), ("skills/bad name/SKILL.md", "held")];
        let ok = |body: String| Ok(HttpResponse { status: 200, headers: vec![], body: body.into_bytes() });
        let url = req.url;
        if url.ends_with("/repos/mattpocock/skills") {
            return ok(json!({"full_name": "mattpocock/skills", "default_branch": "main"}).to_string());
        }
        if url.ends_with("/commits/main") {
            return ok(json!({"sha": SHA}).to_string());
        }
        if url.contains("/git/trees/") {
            let tree: Vec<_> = files.iter().map(|(p, t)| json!({"path": p, "mode": "100644", "type": "blob", "sha": git_blob_id(t.as_bytes()), "size": t.len()})).collect();
            return ok(json!({"tree": tree}).to_string());
        }
        match files.iter().find(|(p, _)| url.ends_with(&p.replace(' ', "%20"))) {
            Some((_, t)) => ok(t.to_string()),
            None => Ok(HttpResponse { status: 404, headers: vec![], body: vec![] }),
        }
    }
}

pub(super) fn page(s: State) -> Runtime<State> {
    let mut s = s;
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Teammates);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (1400.0, 6000.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt
}
pub(super) fn words(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
}
pub(super) fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}
pub(super) fn settle(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut answered = false;
    while !answered {
        assert!(std::time::Instant::now() < deadline, "the look never answered");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.update(|s, _| answered = poll(s));
        rt.frame(0.016);
    }
}
pub(super) fn with_store() -> (Temp, State) {
    let root = std::env::temp_dir().join(format!("locust-skills-shelf-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    (Temp(root), s)
}

// case: a kept pack says how many of its files run, in a sentence that agrees
#[test]
fn a_kept_pack_says_how_many_of_its_files_run_in_a_sentence_that_agrees() {
    assert_eq!(files_that_run(1), "1 file that runs");
    assert_eq!(files_that_run(3), "3 files that run");
    let kept = |runs: Vec<&str>| KeptSource {
        source: "t3dotgg/tstack".into(),
        reference: "main".into(),
        sha: SHA.into(),
        kept_at: "2026-11-01T10:00:00.000Z".into(),
        skills: vec![KeptSkill { name: "review".into(), files: 3, bytes: 10, runs: runs.into_iter().map(Into::into).collect() }],
    };
    // The trending drive's kept tstack row (2026-11-01) read "9 skills · 1 file that run".
    assert!(kept_meta(&kept(vec!["a.sh"])).ends_with("1 skill · 1 file that runs"), "{}", kept_meta(&kept(vec!["a.sh"])));
    assert!(kept_meta(&kept(vec!["a.sh", "b.py", "c.js"])).ends_with(" · 3 files that run"));
    assert!(!kept_meta(&kept(vec![])).contains("that run"));
    // And the row on the page says it.
    let mut s = State::default();
    s.skills_from_github.kept = vec![kept(vec!["a.sh"])];
    assert!(words(&page(s)).contains("1 skill · 1 file that runs"));
}

// case: the popular shelf shows five packs and opens the existing Look before any Keep
#[test]
fn the_popular_shelf_shows_five_packs_and_opens_the_existing_look_before_any_keep() {
    let (_t, s) = with_store();
    let mut rt = page(s);
    let shown = words(&rt);
    assert!(shown.contains("Popular skills"));
    for pack in POPULAR_SKILLS {
        assert!(shown.contains(pack.source) && shown.contains(pack.license) && shown.contains(&stars_text(pack.stars)), "{}", pack.source);
    }
    assert!(shown.contains("Needs its own install to work."));
    assert!(shown.contains("Stars as of 2026-10-30"));
    // The repository opens on GitHub, from its own link under the tile.
    click(&mut rt, "skills-repo-mattpocock/skills");
    assert_eq!(rt.state.skills_from_github.opened, ["https://github.com/mattpocock/skills"]);
    // The tile looks, and only looks: every offered skill is picked, ready for Keep, and nothing is kept.
    rt.update(|s, _| s.skills_from_github.client = Some(Arc::new(Pack)));
    click(&mut rt, "skills-pack-mattpocock/skills");
    settle(&mut rt);
    let preview = rt.state.skills_from_github.preview.clone().expect("a look");
    assert_eq!(preview.source, "mattpocock/skills");
    assert_eq!(rt.state.skills_from_github.picked, ["review"]);
    let store = rt.state.data.clone().unwrap();
    assert!(SkillLibrary::for_store(&store, Box::new(Offline)).list().is_empty(), "a look keeps nothing");
    assert!(!store.root().join("skill-library/skills").exists());
    let shown = words(&rt);
    assert!(shown.contains("Runs: scripts/check.py"), "{shown}");
    assert!(shown.contains("Keep 1 skill"));
    // SkillsFromGitHub.tsx:241–243: before Keep, the look says a picked skill carries a file a teammate can run.
    assert!(shown.contains("One of these carries files that run. In Auto, a teammate can run them without asking."), "{shown}");
    // GitHub listed the whole pack, and nothing of it is kept yet (SkillsFromGitHub.tsx:224–232).
    assert!(!shown.contains("GitHub listed only part of this repository."), "{shown}");
    assert!(!shown.contains("since you kept"), "{shown}");
    // Keep is its own press.
    click(&mut rt, "skills-keep");
    settle(&mut rt);
    assert!(store.root().join("skill-library/skills/review/scripts/check.py").is_file());
    assert_eq!(rt.state.skills_from_github.kept.len(), 1);
    assert!(words(&rt).contains("1 skill · 1 file that runs"));
}

// case: the new-this-week row uses the same tile and says how long each pack has been climbing
#[test]
fn the_new_this_week_row_uses_the_same_tile_and_says_how_long_each_pack_has_been_climbing() {
    let shown = words(&page(State::default()));
    assert!(shown.contains("New this week"));
    assert!(shown.contains("Stars as of 2026-11-01"));
    for pack in TRENDING_SKILLS {
        assert!(shown.contains(pack.source));
        assert!(shown.contains(&format!("{} stars since {} · {}", stars_text(pack.stars), since_text(pack.since.unwrap()), pack.license)), "{}", pack.source);
    }
    assert_eq!(since_text("2026-10-24"), "Oct 24");
    // The same tile: each new pack is pressed the same way a popular one is.
    let rt = page(State::default());
    for pack in TRENDING_SKILLS {
        assert!(rt.find(&format!("skills-pack-{}", pack.source)).is_some(), "{}", pack.source);
    }
}

// case: every file that runs is named before keeping even when a skill has more than four scripts
#[test]
fn every_file_that_runs_is_named_before_keeping_even_when_a_skill_has_more_than_four_scripts() {
    assert_eq!(runs_text(&["a.sh", "b.py", "c.js", "d.exe", "e.ps1"]).as_deref(), Some("Runs: a.sh, b.py, c.js, d.exe, e.ps1"));
    assert_eq!(runs_text(&[]), None);
}

// skills-kept-from-github.test.ts's cases are core's (skill_library.rs); these two are where the window holds them:
// the box a repository of the person's own is pasted in (SkillsFromGitHub.tsx `lc-skilllib__look`), and the client
// that lets "follows a redirect only to GitHub's own hosts" hold on the real network.

#[test]
fn a_repository_of_your_own_is_pasted_in_the_box_and_only_looked_at() {
    let (_t, s) = with_store();
    let mut rt = page(s);
    assert!(rt.find("skills-link").is_some(), "the box is drawn");
    assert!(words(&rt).contains("| Look |"), "and its Look");
    // Look does nothing with the box empty.
    click(&mut rt, "skills-look");
    assert_eq!(rt.state.skills_from_github.busy, None);
    rt.update(|s, _| s.skills_from_github.client = Some(Arc::new(Pack)));
    click(&mut rt, "skills-link");
    rt.paste("https://github.com/mattpocock/skills");
    rt.frame(0.0);
    click(&mut rt, "skills-look");
    assert_eq!(rt.state.skills_from_github.busy, Some(LOOKING), "Look asks GitHub");
    settle(&mut rt);
    let preview = rt.state.skills_from_github.preview.clone().expect("a look");
    assert_eq!(preview.source, "mattpocock/skills");
    // A pasted repository is looked at, nothing picked for it and nothing kept.
    assert!(rt.state.skills_from_github.picked.is_empty());
    let store = rt.state.data.clone().unwrap();
    assert!(SkillLibrary::for_store(&store, Box::new(Offline)).list().is_empty(), "a look keeps nothing");
    // Return in the box looks too.
    rt.update(|s, _| s.skills_from_github.preview = None);
    click(&mut rt, "skills-link");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.0);
    settle(&mut rt);
    assert!(rt.state.skills_from_github.preview.is_some(), "Return looked again");
}

#[test]
fn the_shelfs_own_client_hands_a_redirect_back_so_only_githubs_hosts_are_followed() {
    use std::io::{Read as _, Write as _};
    let elsewhere = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = format!("http://{}/payload", elsewhere.local_addr().unwrap());
    elsewhere.set_nonblocking(true).unwrap();
    let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/repos/acme/skills", first.local_addr().unwrap());
    let answer = format!("HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = first.accept() {
            let _ = stream.read(&mut [0u8; 4096]);
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let got = real_client()
        .send(HttpRequest { method: "GET".into(), url, headers: vec![("User-Agent".into(), "Locust".into())], body: None, timeout_secs: 5 })
        .expect("an answer");
    assert_eq!(got.status, 302, "the redirect comes back to the library, which allows only GitHub's own hosts");
    assert!(elsewhere.accept().is_err(), "where it pointed was never asked");
}

/// The Look button's own words.
fn look_button(rt: &Runtime<State>) -> Option<String> {
    let all = rt.elements();
    let button = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("skills-look"))?.path.clone();
    all.into_iter().find(|e| !e.exiting && e.path != button && e.path.starts_with(&button) && e.text.is_some()).and_then(|e| e.text)
}

// Lane check: SkillsFromGitHub.tsx -- a tile and Look for changes put the pack's name in the box, Look reads Looking…
// while a look is out, and a keep empties the box.
#[test]
fn a_tile_and_look_for_changes_name_the_pack_in_the_box_and_a_keep_empties_it() {
    let (_t, s) = with_store();
    let mut rt = page(s);
    rt.update(|s, _| s.skills_from_github.client = Some(Arc::new(Pack)));
    assert_eq!(look_button(&rt).as_deref(), Some("Look"));
    click(&mut rt, "skills-pack-mattpocock/skills");
    assert_eq!(rt.state.skills_from_github.link.text, "mattpocock/skills", "the tile names its pack in the box");
    assert_eq!(look_button(&rt).as_deref(), Some("Looking…"), "Look reads Looking… while a look is out");
    settle(&mut rt);
    assert_eq!(look_button(&rt).as_deref(), Some("Look"));
    click(&mut rt, "skills-keep");
    settle(&mut rt);
    assert_eq!(rt.state.skills_from_github.link.text, "", "a keep empties the box");
    for _ in 0..20 {
        rt.frame(0.05);
    }
    click(&mut rt, "skills-again-mattpocock/skills");
    assert_eq!(rt.state.skills_from_github.link.text, "mattpocock/skills", "Look for changes names the pack too");
    settle(&mut rt);
}

#[test]
fn while_it_keeps_cancel_is_off_and_words_typed_stay_in_the_box() {
    let (_t, s) = with_store();
    let mut rt = page(s);
    rt.update(|s, _| s.skills_from_github.client = Some(Arc::new(Pack)));
    click(&mut rt, "skills-pack-mattpocock/skills");
    settle(&mut rt);
    click(&mut rt, "skills-keep");
    assert_eq!(rt.state.skills_from_github.busy, Some("keeping"));
    rt.update(|s, _| s.skills_from_github.link = repo_edit("someone/else"));
    rt.frame(0.0);
    click(&mut rt, "skills-cancel");
    assert!(rt.state.skills_from_github.preview.is_some(), "Cancel promises nothing it cannot do");
    settle(&mut rt);
    assert!(rt.state.skills_from_github.preview.is_none());
    assert_eq!(rt.state.skills_from_github.link.text, "someone/else");
}

#[test]
fn a_kept_commit_that_is_no_commit_is_shown_as_it_is() {
    assert_eq!(short(SHA), "ccccccc");
    assert_eq!(short("abc"), "abc");
    assert_eq!(short("aaaaaa\u{e9}b"), "aaaaaa\u{e9}b");
}

// SkillsFromGitHub.tsx:108–113,215–221: pack, repository and bulk pick are
// buttons. The repository opener and transport here are existing local fakes.
#[test]
fn job227_skill_pack_repository_and_pick_all_are_keyboard_controls() {
    let (_temp,mut s)=with_store();
    s.skills_from_github.client=Some(Arc::new(Pack));
    s.reduced_motion.set(true);
    let mut rt=Box::new(page(s));rt.set_tab_visits_controls(true);
    fn tab_to(rt:&mut Runtime<State>,key:&str){
        for _ in 0..400{
            if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.focus_visible&&e.key.as_deref()==Some(key)){return;}
            rt.key(rune::Key::Tab.into());rt.frame(0.016);
        }
        panic!("Tab never reached {key}");
    }
    let repo="skills-repo-mattpocock/skills";
    let pack="skills-pack-mattpocock/skills";
    tab_to(&mut rt,repo);
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    assert_eq!(rt.state.skills_from_github.opened,["https://github.com/mattpocock/skills"]);
    tab_to(&mut rt,pack);
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    settle(&mut rt);
    assert_eq!(rt.state.skills_from_github.preview.as_ref().unwrap().source,"mattpocock/skills");
    // Add a second keepable skill to the fake returned preview; picking
    // changes only the offer, never Keep or any installation.
    rt.update(|s,_|{
        let preview=s.skills_from_github.preview.as_mut().unwrap();
        let mut second=preview.skills.iter().find(|skill|skill.held.is_none()).unwrap().clone();
        second.name="inspect".into();second.folder="skills/inspect".into();
        preview.skills.push(second);
    });rt.frame(0.016);
    tab_to(&mut rt,"skills-pick-all");
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    assert_eq!(rt.state.skills_from_github.picked.len(),2);
    rt.key(rune::Key::Text(" ".into()).into());rt.frame(0.016);
    assert!(rt.state.skills_from_github.picked.is_empty());
    rt.update(|s,_|s.skills_from_github.busy=Some(LOOKING));rt.frame(0.016);
    let button=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(pack)).unwrap();
    assert!(!button.focusable);
    assert!(rt.accessibility_tree().nodes.iter().find(|(_,n)|n.author_id()==Some(pack)).unwrap().1.is_disabled());
    let store=rt.state.data.as_ref().unwrap();
    assert!(SkillLibrary::for_store(store,Box::new(Offline)).list().is_empty());
}

#[test]
fn job231_d_kept_skill_has_the_dot_tag_not_a_code_pill() {
    let skill=PreviewSkill { name:"made-up".into(),folder:"".into(),bytes:0,files:vec![],description:None,held:None,kept_at:Some(SHA.into()) };
    for dark in [true,false] {
        let mut rt=Runtime::new(skill.clone(),|s,cx|col().w_full().child(skill_row(s,SHA,false,&Palette::new(cx.system_dark()))),
            (720.0,300.0),Env::new(dark,1.0));
        rt.frame(0.0);
        let all=rt.elements();
        let get=|key:&str|all.iter().find(|e| e.key.as_deref()==Some(key)).unwrap();
        let dot=get("skill-kept-dot-made-up");
        let words=get("skill-kept-text-made-up");
        assert_eq!(words.text.as_deref(),Some("Kept"));
        let sty=words.text_style.unwrap();
        assert_eq!(sty.size,12.0);
        assert_eq!(sty.weight,500.0);
        assert!((words.target[0]-dot.target[0]-12.0).abs()<0.5);
    }
}

// SkillsFromGitHub.tsx:108–113, 159–172, 215–221, 265–281:
// looking alone does not lend a skill; Keep and a later confirmed Remove
// change the actual copy prepared for the next turn, even after reopening.
#[inline(never)]
fn job247_skills_window(store: &crate::store::Store) -> (Box<Runtime<State>>, std::sync::mpsc::Receiver<()>) {
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.data = Some(store.clone());
    s.skills_from_github.client = Some(Arc::new(Pack));
    s.skills_from_github.remove_clock = Some(std::time::Instant::now());
    let (wake, heard) = std::sync::mpsc::channel();
    s.skills_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    reload(&mut s);
    wait_for_skill_list_test(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Teammates);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1400.0, 6000.0), Env::new(true, 1.0), fonts));
    rt.frame(0.0);
    (rt, heard)
}

fn job247_skills_answer(rt: &mut Runtime<State>, wake: &std::sync::mpsc::Receiver<()>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.skills_from_github.busy.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.skills_from_github.busy.is_some() {
            assert!(std::time::Instant::now() < until, "skill action receipt did not land");
            let _ = wake.recv_timeout(std::time::Duration::from_millis(20));
        }
    }
    wait_for_skill_list_test(&mut rt.state);
    rt.invalidate();
    for _ in 0..20 { rt.frame(0.05); }
}

#[test]
fn job247_skill_look_keep_cancel_remove_and_reopen_change_only_the_next_turns_copies() {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Temp(std::env::temp_dir().join(format!("locust-job247-skill-{}-{}", std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    let store = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let scratch = root.0.join("copies");
    let copies = || locust_core::skills::prepare_run(&scratch, &locust_core::skills::sources_for_store(&store, "tm_fixture"));
    let (mut rt, wake) = job247_skills_window(&store);
    click(&mut rt, "skills-pack-mattpocock/skills");
    job247_skills_answer(&mut rt, &wake);
    assert!(words(&rt).contains("Keep 1 skill"));
    assert!(copies().is_none());
    click(&mut rt, "skills-keep");
    job247_skills_answer(&mut rt, &wake);
    let kept = SkillLibrary::for_store(&store, Box::new(Offline)).list();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].source, "mattpocock/skills");
    let running_copy = copies().expect("the next turn gets the kept skill");
    assert_eq!(running_copy.skills, ["review"]);
    let old_script = running_copy.skills_dir.join("review/scripts/check.py");
    assert_eq!(std::fs::read_to_string(&old_script).unwrap(), "print(1)");
    drop(rt);

    let (mut fresh, wake) = job247_skills_window(&store);
    let remove = "skills-remove-mattpocock/skills";
    assert!(fresh.find(remove).is_some(), "a fresh Settings window shows the durable pack");
    click(&mut fresh, remove);
    assert!(words(&fresh).contains("Remove 1 skill?"));
    fresh.key(rune::Key::Escape.into());
    fresh.frame(0.0);
    assert!(!words(&fresh).contains("Remove 1 skill?"));
    assert!(copies().is_some(), "cancelling does not remove the skill");
    click(&mut fresh, remove);
    *fresh.state.skills_from_github.remove_clock.as_mut().unwrap() += std::time::Duration::from_millis(400);
    click(&mut fresh, remove);
    job247_skills_answer(&mut fresh, &wake);
    assert!(SkillLibrary::for_store(&store, Box::new(Offline)).list().is_empty());
    assert!(copies().is_none(), "the next turn no longer gets the removed skill");
    assert_eq!(std::fs::read_to_string(&old_script).unwrap(), "print(1)", "a run that already has a copy keeps it");
    drop(fresh);
    let (after, _) = job247_skills_window(&store);
    assert!(after.find(remove).is_none());
}

// A custom repository has no implied choices. Look for changes requests
// the new commit, picks only what was kept, and changes next-run copies
// only after another actual Keep (SkillsFromGitHub.tsx:151–172,181–261).
struct Job248Pack(std::sync::atomic::AtomicBool);
const JOB248_NEXT_SHA:&str="dddddddddddddddddddddddddddddddddddddddd";
impl HttpClient for Job248Pack {
    fn send(&self,req:HttpRequest)->Result<HttpResponse,String>{
        let ok=|body:String|Ok(HttpResponse{status:200,headers:vec![],body:body.into_bytes()});
        let url=req.url;
        if url.ends_with("/repos/fixture/skills"){
            return ok(json!({"full_name":"fixture/skills","default_branch":"main"}).to_string())
        }
        if url.ends_with("/commits/main"){
            let sha=if self.0.load(std::sync::atomic::Ordering::Relaxed){JOB248_NEXT_SHA}else{SHA};
            return ok(json!({"sha":sha}).to_string())
        }
        let newer=url.contains(JOB248_NEXT_SHA);
        let review=if newer{"---\ndescription: Review v2.\n---\n"}else{"---\ndescription: Review v1.\n---\n"};
        let files=[("skills/review/SKILL.md",review),("skills/inspect/SKILL.md","---\ndescription: Inspect it.\n---\n")];
        if url.contains("/git/trees/"){
            let tree:Vec<_>=files.iter().map(|(p,t)|json!({"path":p,"mode":"100644","type":"blob","sha":git_blob_id(t.as_bytes()),"size":t.len()})).collect();
            return ok(json!({"tree":tree}).to_string())
        }
        if let Some((_,content))=files.iter().find(|(path,_)|url.ends_with(*path)){
            return ok(content.to_string())
        }
        Ok(HttpResponse{status:404,headers:vec![],body:vec![]})
    }
}
#[test]
fn job248_skill_pasted_repository_individual_choices_and_look_again_reach_fresh_run() {
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let root=Temp(std::env::temp_dir().join(format!("locust-job248-skills-{}-{}",std::process::id(),
        NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
    let store=crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    let copies=||locust_core::skills::prepare_run(&root.0.join("copies"),
        &locust_core::skills::sources_for_store(&store,"tm_fixture"));
    let pack=Arc::new(Job248Pack(std::sync::atomic::AtomicBool::new(false)));
    let (mut rt,wake)=job247_skills_window(&store);
    rt.state.skills_from_github.client=Some(pack.clone());
    click(&mut rt,"skills-link");rt.paste("https://github.com/fixture/skills");rt.frame(0.0);
    click(&mut rt,"skills-look");job247_skills_answer(&mut rt,&wake);
    assert!(rt.find("skills-skill-review").is_some()&&rt.find("skills-skill-inspect").is_some());
    let tree=rt.accessibility_tree();
    assert_eq!(tree.nodes.iter().find(|(_,n)|n.author_id()==Some("skills-skill-review")).unwrap().1.toggled(),Some(rune::accesskit::Toggled::False));
    click(&mut rt,"skills-skill-review");rt.frame(0.0);
    assert!(words(&rt).contains("Keep 1 skill"));
    assert!(copies().is_none());
    click(&mut rt,"skills-keep");job247_skills_answer(&mut rt,&wake);
    let prior=copies().unwrap();
    assert_eq!(prior.skills,["review"]);
    let before=prior.skills_dir.join("review/SKILL.md");
    assert!(std::fs::read_to_string(&before).unwrap().contains("Review v1."));
    drop(rt);
    pack.0.store(true,std::sync::atomic::Ordering::Relaxed);

    let (mut fresh,wake)=job247_skills_window(&store);
    fresh.state.skills_from_github.client=Some(pack);
    click(&mut fresh,"skills-again-fixture/skills");job247_skills_answer(&mut fresh,&wake);
    assert!(words(&fresh).contains("Keep 1 skill"));
    assert!(words(&fresh).contains("Kept at ccccccc"));
    assert_eq!(SkillLibrary::for_store(&store,Box::new(Offline)).list()[0].sha,SHA);
    assert!(std::fs::read_to_string(copies().unwrap().skills_dir.join("review/SKILL.md")).unwrap().contains("Review v1."));
    click(&mut fresh,"skills-skill-inspect");rt_settle_skill_choices(&mut fresh);
    assert!(words(&fresh).contains("Keep 2 skills"));
    click(&mut fresh,"skills-keep");job247_skills_answer(&mut fresh,&wake);
    let kept=SkillLibrary::for_store(&store,Box::new(Offline)).list();
    assert_eq!(kept[0].sha,JOB248_NEXT_SHA);
    let next=copies().unwrap();
    assert_eq!(next.skills.len(),2);
    assert!(next.skills.contains(&"review".into())&&next.skills.contains(&"inspect".into()));
    assert!(std::fs::read_to_string(next.skills_dir.join("review/SKILL.md")).unwrap().contains("Review v2."));
    assert!(std::fs::read_to_string(&before).unwrap().contains("Review v1."),"already prepared run is untouched");
    drop(fresh);
    let (after,_)=job247_skills_window(&store);
    assert!(after.find("skills-kept-fixture/skills").is_some());
    assert!(words(&after).contains("inspect")&&words(&after).contains("review"));
}
fn rt_settle_skill_choices(rt:&mut Runtime<State>){ for _ in 0..10 {rt.frame(0.05);} }

#[test]
fn job253_a_damaged_kept_skill_sha_does_not_take_down_settings() {
    let (_dir, mut s) = with_store();
    let library = s.data.as_ref().unwrap().root().join("skill-library");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("library.json"), json!({
        "version": 1, "sources": [{
            "source": "madeup/sample", "ref": "main", "sha": "abcdef🦀",
            "keptAt": "2026-11-01T10:00:00Z", "skills": []
        }]
    }).to_string()).unwrap();
    // Open the real Settings page, take its ordinary stored-list worker
    // receipt, and draw. A valid JSON but malformed SHA must not panic.
    crate::settings_panel::open(&mut s);
    s.settings_panel.page = Some(SettingsPageId::Teammates);
    wait_for_skill_list_test(&mut s);
    #[inline(never)]
    fn mount(mut s: State) -> Box<Runtime<State>> {
        s.browser.initialized = true;
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(SettingsPageId::Teammates);
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Box::new(Runtime::with_text(s, crate::view, (1400.0, 6000.0), Env::new(true, 1.0), fonts));
        rt.frame(0.0);
        rt
    }
    let mut rt = mount(s);
    rt.frame(0.0);
    assert!(words(&rt).contains("Skills from GitHub"));
    assert!(rt.find("settings-nav-app").is_some(), "Settings stays usable with damaged library metadata");
}

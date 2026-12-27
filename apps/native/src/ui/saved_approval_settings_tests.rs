use super::*;
use locust_core::approval_rules::{ApprovalRule, RuleEffect, RuleKind};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(id: &str, effect: RuleEffect) -> ApprovalRule {
    ApprovalRule {
        rule_id: id.into(), effect, kind: RuleKind::Command, pattern: "echo hello".into(),
        teammate_id: None, folder: None, created_at: "2026-11-29T12:00:00Z".into(),
        uses: None, last_used_at: None,
    }
}

fn settings(mut s: State) -> rune::Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    let mut rt = rune::Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        // Tall enough for the whole Teammates page: the saved approvals sit below the teammates' own sections.
        (1200.0, 2600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    finish_rule_read_test(&mut rt.state);
    rt.invalidate();rt.frame(0.0);
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn css_px(selector: &str, property: &str) -> f32 {
    let block = CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    let value = block.lines().find_map(|line| line.trim().strip_prefix(&format!("{property}: "))).unwrap();
    value.trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

// case: offers to start over, and nothing more, until pressed
#[test]
fn saved_approvals_are_in_settings_without_a_second_open_button() {
    let mut s = State::default();
    s.people_panel.rules = vec![rule("a", RuleEffect::Allow)];
    let rt = settings(s);
    assert!(rt.find("ask-remove-all-rules").is_some());
    assert!(rt.find("confirm-remove-all-rules").is_none());
    assert!(!words(&rt).contains("Open saved approvals"));
    assert!(!words(&rt).contains("Every card asks again"));
}

// case: then says how many go and that every card asks again, with a way back
#[test]
fn saved_approvals_names_the_count_and_uses_the_red_confirmation() {
    let mut s = State::default();
    s.people_panel.rules = (0..3).map(|i| rule(&i.to_string(), RuleEffect::Allow)).collect();
    let mut rt = settings(s);
    press(&mut rt, "ask-remove-all-rules");
    assert!(words(&rt).contains("Remove all 3 saved rules? Every card asks again afterwards."));
    let confirm = element(&rt, "confirm-remove-all-rules");
    assert_eq!(confirm.target[3], css_px(".lc-denybutton", "height"));
    assert_eq!(confirm.border, crate::look::controls::Look::new(true).c("red-border"));
    press(&mut rt, "keep-saved-rules");
    assert!(rt.find("confirm-remove-all-rules").is_none());
    assert_eq!(rt.state.people_panel.rules.len(), 3);
}

// No Electron case measures .lc-tag or .lc-ghostbutton. shell.css supplies geometry.
#[test]
fn saved_approvals_draws_sentence_case_dots_and_ghost_actions() {
    let mut s = State::default();
    s.people_panel.rules = vec![rule("a", RuleEffect::Allow), rule("b", RuleEffect::Deny)];
    let rt = settings(s);
    assert!(words(&rt).lines().any(|line| line == "Allow"));
    assert!(words(&rt).lines().any(|line| line == "Never"));
    let draws = rt.elements();
    let dot = draws.iter().find(|e| e.path.contains("rule-tag-a") && e.key.as_deref() == Some("dot")).unwrap();
    let (_, rule) = CSS.rsplit_once("radial-gradient(circle at 3px 55%, currentColor 0 ").unwrap();
    let radius: f32 = rule.split_once("px").unwrap().0.parse().unwrap();
    assert_eq!(dot.target[2], radius * 2.0);
    assert_eq!(dot.fill, crate::look::controls::Look::new(true).c("lime-text"));
    assert_eq!(element(&rt, "rule-remove-a").target[3], css_px(".lc-ghostbutton", "height"));
    let section = element(&rt, "saved-approvals");
    assert!(section.target[2] <= 680.0);
    assert_eq!(section.radius, css_px(".lc-settings__pane .lc-settings__section--line", "border-radius"));
}

// No Electron renderer test rejects these promises. SavedApprovalRules.tsx:26,55 are the referee.
#[test]
fn saved_approvals_reports_read_and_remove_failures_without_lying_about_rules() {
    let mut read = State::default();
    reload_rules(&mut read);
    finish_rule_read_test(&mut read);
    let rt = settings(read);
    assert!(words(&rt).contains("The saved rules could not be read. Every card asks until they can."));
    assert!(!words(&rt).contains("None yet."));
    let mut remove = State::default();
    remove.people_panel.rules = vec![rule("a", RuleEffect::Allow)];
    let mut rt = settings(remove);
    press(&mut rt, "ask-remove-all-rules");
    press(&mut rt, "confirm-remove-all-rules");
    assert!(words(&rt).contains("The rules could not be removed. They still answer cards; try again."));
    assert_eq!(rt.state.people_panel.rules.len(), 1);
}

// case: then says how many go and that every card asks again, with a way back (the way back removes nothing)
#[test]
fn keep_them_goes_back_without_trying_to_remove_a_rule() {
    // SavedApprovalRules (Electron 3f8b2e0b2): Keep them only closes the confirmation. With no data folder any remove
    // fails and says so, so a Keep that removed would leave the failure words here.
    let mut s = State::default();
    s.people_panel.rules = (0..2).map(|i| rule(&i.to_string(), RuleEffect::Allow)).collect();
    let mut rt = settings(s);
    press(&mut rt, "ask-remove-all-rules");
    press(&mut rt, "keep-saved-rules");
    assert!(rt.state.people_panel.rules_problem.is_none(), "Keep them tried a remove: {:?}", rt.state.people_panel.rules_problem);
    assert!(!words(&rt).contains("could not be removed"));
    assert!(rt.find("ask-remove-all-rules").is_some(), "back to the offer to start over");
}

struct RuleStoreDir(std::path::PathBuf);
impl Drop for RuleStoreDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static NEXT_DIR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn temp_store() -> (RuleStoreDir, RuleStore) {
    let root = std::env::temp_dir().join(format!("locust-saved-rules-{}-{}", std::process::id(),
        NEXT_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let store = RuleStore::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("approval-rules.json", &json!({
        "schemaVersion": 1,
        "rules": [
            {"ruleId": "a", "effect": "allow", "kind": "command", "pattern": "echo one", "createdAt": "2026-11-29T12:00:00Z"},
            {"ruleId": "b", "effect": "allow", "kind": "command", "pattern": "echo two", "createdAt": "2026-11-29T12:00:00Z"}
        ]
    })).unwrap();
    (RuleStoreDir(root), store)
}

fn with_store() -> (RuleStoreDir, RuleStore, State, std::sync::mpsc::Receiver<()>) {
    let (dir, store) = temp_store();
    let (wake, receive) = std::sync::mpsc::channel();
    let mut s = State::default();
    s.people_panel.month_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    s.data = Some(store.clone());
    reload_rules(&mut s);
    finish_rule_read_test(&mut s);
    while receive.try_recv().is_ok(){}
    assert_eq!(s.people_panel.rules.len(), 2);
    (dir, store, s, receive)
}

fn complete(rt: &mut rune::Runtime<State>, wakes: &std::sync::mpsc::Receiver<()>) {
    let until=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        if poll_rule_removals(&mut rt.state){break;}
        wakes.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("saved rule removal answer");
    }
    rt.invalidate();
    rt.frame(0.0);
}

fn paused(s: &mut State) -> (
    std::sync::mpsc::Receiver<String>, std::sync::mpsc::Sender<Result<(), String>>
) {
    let (started, running) = std::sync::mpsc::channel();
    let (release, pause) = std::sync::mpsc::channel();
    let paused = std::sync::Mutex::new(pause);
    s.people_panel.rule_removals.fake = Some(std::sync::Arc::new(move |store, id| {
        started.send(id.to_owned()).unwrap();
        paused.lock().unwrap().recv().unwrap()?;
        crate::approval_rule_store::remove(store, id)?;
        crate::approval_rule_store::list(store)
    }));
    (running, release)
}

// case: removing one rule removes that rule and the list shows what is left
#[test]
fn removing_one_rule_removes_only_it_and_the_list_shows_the_rest() {
    let (_dir, store, s, wake) = with_store();
    let mut rt = settings(s);
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_some(), "the real press starts the job");
    complete(&mut rt, &wake);
    let left = crate::approval_rule_store::list(&store).unwrap();
    assert_eq!(left.iter().map(|r| r.pattern.as_str()).collect::<Vec<_>>(), ["echo two"], "only the pressed rule goes");
    assert_eq!(rt.state.people_panel.rules.iter().map(|r| r.pattern.as_str()).collect::<Vec<_>>(), ["echo two"],
        "the list is read again after the remove");
    assert!(rt.state.people_panel.rules_problem.is_none());
}

#[test]
fn saved_approval_remove_is_pending_only_under_its_own_rule_and_the_neighbour_can_remove() {
    let (_dir, store, mut s, wake) = with_store();
    let (started, release) = paused(&mut s);
    let mut rt = settings(s);
    let (x, y) = rt.find("rule-remove-a").unwrap();
    for _ in 0..2 {
        // Both presses land before a new frame can disable the old element.
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    rt.frame(0.2);
    assert!(rt.state.people_panel.rule_removals.queue.is_empty(), "a second old-frame press must not queue a duplicate");
    assert_eq!(element(&rt, "rule-remove-a").label.as_deref(), Some("Removing…"));
    assert!(!element(&rt, "rule-remove-a").focusable);
    assert_eq!(element(&rt, "rule-remove-b").label.as_deref(), Some("Remove"));
    assert!(element(&rt, "rule-remove-b").focusable);
    assert_eq!(started.recv().unwrap(), "a");
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(), 2, "the worker is paused");
    press(&mut rt, "rule-remove-b");
    assert_eq!(element(&rt, "rule-remove-b").label.as_deref(), Some("Removing…"));
    assert_eq!(rt.state.people_panel.rule_removals.queue.len(), 1);
    release.send(Ok(())).unwrap();
    complete(&mut rt, &wake);
    assert!(rt.find("rule-remove-a").is_none());
    assert_eq!(element(&rt, "rule-remove-b").label.as_deref(), Some("Removing…"));
    assert_eq!(started.recv().unwrap(), "b");
    release.send(Ok(())).unwrap();
    complete(&mut rt, &wake);
    assert!(rt.state.people_panel.rules.is_empty());
    assert!(crate::approval_rule_store::list(&store).unwrap().is_empty());
}

#[test]
fn saved_approval_remove_refusal_appears_in_place_and_the_rule_can_be_tried_again() {
    let (_dir, store, mut s, wake) = with_store();
    let (started, release) = paused(&mut s);
    let mut rt = settings(s);
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_some());
    assert_eq!(started.recv().unwrap(), "a");
    release.send(Err(REMOVE_RULE_FAILED.into())).unwrap();
    complete(&mut rt, &wake);
    assert!(rt.elements().iter().any(|e| e.role == "status" && e.text.as_deref() == Some(REMOVE_RULE_FAILED)));
    assert_eq!(element(&rt, "rule-remove-a").label.as_deref(), Some("Remove"));
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(), 2);
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_some());
    assert_eq!(started.recv().unwrap(), "a");
    release.send(Ok(())).unwrap();
    complete(&mut rt, &wake);
    assert_eq!(rt.state.people_panel.rules.len(), 1);
}

#[test]
fn saved_approval_remove_old_frame_cannot_retarget_a_new_profile_or_a_deleted_rule() {
    let (_dir, store, s, _) = with_store();
    let (_new_dir, new_store) = temp_store();
    let mut rt = settings(s);
    rt.state.data = Some(new_store.clone());
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_none());
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(), 2);
    assert_eq!(crate::approval_rule_store::list(&new_store).unwrap().len(), 2);

    rt.state.people_panel.rules.retain(|rule| rule.rule_id != "a");
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_none());
    assert_eq!(crate::approval_rule_store::list(&new_store).unwrap().len(), 2);
}

#[test]
fn saved_approval_remove_completion_never_brings_rules_back_after_remove_all() {
    let (_dir, store, mut s, wake) = with_store();
    let (started, release) = paused(&mut s);
    let mut rt = settings(s);
    press(&mut rt, "rule-remove-a");
    assert!(rt.state.people_panel.rule_removals.running.is_some());
    assert_eq!(started.recv().unwrap(), "a");
    release.send(Ok(())).unwrap();
    wake.recv().unwrap(); // The worker has already read "b"; its answer hasn't reached the frame.
    press(&mut rt, "ask-remove-all-rules");
    press(&mut rt, "confirm-remove-all-rules");
    assert!(crate::approval_rule_store::list(&store).unwrap().is_empty());
    assert!(poll_rule_removals(&mut rt.state));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.state.people_panel.rules.is_empty());
    assert!(rt.find("rule-remove-b").is_none());
}

/// SavedApprovals.tsx's Remove button goes with the page that draws it (Settings > Teammates, or the Team page's rules
/// tab): a press from the last frame drawn before that page went, landing before the next frame, removes nothing.
fn press_after_the_page_went(rt: &mut rune::Runtime<State>, key: &str, leave: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    leave(&mut rt.state);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
}

#[test]
fn a_remove_press_from_a_frame_drawn_before_settings_closed_removes_nothing() {
    let (_dir, store, s, _) = with_store();
    let mut rt = settings(s);
    press_after_the_page_went(&mut rt, "rule-remove-a", |s| crate::pages::show(s, crate::pages::Page::Conversation));
    assert!(rt.state.people_panel.rule_removals.running.is_none(), "Settings closed: the press is a stale one");
    assert!(rt.state.people_panel.rule_removals.queue.is_empty());
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(), 2);
}

#[test]
fn a_remove_press_with_the_team_rules_tab_left_behind_off_the_team_page_removes_nothing() {
    let (_dir, store, s, _) = with_store();
    let mut rt = settings(s);
    press_after_the_page_went(&mut rt, "rule-remove-a", |s| {
        // The rules tab is still the Team page's chosen tab, but the Team page is not shown.
        s.people_panel.tab = 2;
        crate::pages::show(s, crate::pages::Page::Conversation);
    });
    assert!(rt.state.people_panel.rule_removals.running.is_none(), "the Team page is not shown: nothing removes");
    assert!(rt.state.people_panel.rule_removals.queue.is_empty());
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(), 2);
}

#[test]
fn job225_saved_rule_read_keeps_the_rows_and_never_returns_a_removed_rule(){
    let (_dir,store,mut s,wake)=with_store();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let held=std::sync::Mutex::new(Some(held));
    s.people_panel.rule_removals.read_gate=Some(std::sync::Arc::new(move||{
        if let Some(held)=held.lock().unwrap().take(){
            entered.send(()).unwrap();
            held.recv_timeout(Duration::from_secs(30)).unwrap();
        }
    }));
    let mut rt=settings(s);
    rt.update(|s,_|reload_rules(s));
    seen.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(rt.find("rule-remove-a").is_some() && rt.find("rule-remove-b").is_some());
    // Do not use the usual press helper's read wait: this read is held.
    let (x,y)=rt.find("rule-remove-a").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.2);
    complete(&mut rt,&wake);
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(),1);
    assert!(rt.find("rule-remove-a").is_none());
    release.send(()).unwrap();
    finish_rule_read_test(&mut rt.state);rt.invalidate();rt.frame(0.0);
    assert!(rt.find("rule-remove-a").is_none(),"old read must not recreate the removed rule");
    assert!(rt.find("rule-remove-b").is_some());
}

// SavedApprovalRules.tsx:85,124–134: Remove one, then Remove all's
// Keep and confirmed Remove. The decision reader uses the same durable
// rule list, not whatever the old Settings window happened to draw.
#[inline(never)]
fn job248_rule_window(store: &RuleStore) ->
    (Box<rune::Runtime<State>>, std::sync::mpsc::Receiver<()>) {
    let mut s=State::default();
    s.demo=true;
    s.data=Some(store.clone());
    s.browser.initialized=true;
    crate::pages::show(&mut s,crate::pages::Page::Settings);
    s.settings_panel.page=Some(crate::settings_pages::SettingsPageId::Teammates);
    let (wake,heard)=std::sync::mpsc::channel();
    s.people_panel.month_job.set_waker(std::sync::Arc::new(move||{let _=wake.send(());}));
    reload_rules(&mut s);
    finish_rule_read_test(&mut s);
    let mut rt=Box::new(rune::Runtime::new(s,|s,_|crate::settings_panel::view(s,&Palette::new(true)),
        (1200.,3200.),rune::Env::new(true,1.)));
    rt.frame(0.0);
    (rt,heard)
}

#[test]
fn job248_saved_rule_remove_one_keep_and_remove_all_change_next_decision_and_fresh_window() {
    use locust_core::approval_rules::{RuledAction,RuleContext,RuleVerdict,decide_by_rules};
    let (_dir,store)=temp_store();
    let answer=|command:&str| decide_by_rules(&RuledAction::Command{command:command.into()},
        &crate::approval_rule_store::list(&store).unwrap(),&RuleContext::default());
    assert!(matches!(answer("echo one"),RuleVerdict::Allow{..}));
    assert!(matches!(answer("echo two"),RuleVerdict::Allow{..}));
    let (mut rt,wake)=job248_rule_window(&store);
    press(&mut rt,"rule-remove-a");
    complete(&mut rt,&wake);
    assert!(matches!(answer("echo one"),RuleVerdict::Ask{..}));
    assert!(matches!(answer("echo two"),RuleVerdict::Allow{..}));
    drop(rt);
    let (mut fresh,_)=job248_rule_window(&store);
    assert!(fresh.find("rule-remove-a").is_none());
    assert!(fresh.find("rule-remove-b").is_some());
    press(&mut fresh,"ask-remove-all-rules");
    press(&mut fresh,"keep-saved-rules");
    assert!(matches!(answer("echo two"),RuleVerdict::Allow{..}));
    assert!(fresh.find("rule-remove-b").is_some());
    press(&mut fresh,"ask-remove-all-rules");
    press(&mut fresh,"confirm-remove-all-rules");
    assert!(crate::approval_rule_store::list(&store).unwrap().is_empty());
    assert!(matches!(answer("echo two"),RuleVerdict::Ask{..}));
    drop(fresh);
    let (after,_)=job248_rule_window(&store);
    assert!(after.find("rule-remove-b").is_none());
    assert!(words(&after).contains("None yet."));
}

//! Sequential benchmark rerun runner (`main/compare-reruns.ts`).
//!
//! A scored comparison can be run again once or three times more: each run is a new
//! comparison of the same models (and column instructions) on the same question, from
//! the same commit when it changes files, scored by the same judge(s) on the same points.

use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

use crate::compare::{
    Compare, CompareOperation, CompareRoute, CompareSlotId, CompareStore, CreateCompareInput, RERUN_TIMES,
    RerunProgress, RerunStep, newest_judge_mission_ids, rerun_refusal_of,
};

pub trait CompareRerunsHost: Send + Sync + 'static {
    fn begin(&self, compare: &Compare);
    fn judge(
        &self,
        compare: &Compare,
        route: &CompareRoute,
        criteria: Option<&str>,
        panel: &[CompareRoute],
    ) -> Option<String>;
    fn live(&self, mission_id: &str) -> bool;
    fn phase_of(&self, mission_id: &str) -> Option<String>;
    fn retry(&self, compare: &Compare, slot: CompareSlotId) -> Option<String>;
    fn stop_mission(&self, mission_id: &str);
    fn tidy(&self, compare: &Compare);
    fn tell(&self, compares: Vec<Compare>, progress: Vec<RerunProgress>);
    // The native owner must distinguish a lost answer from an empty
    // running list. Existing in-process stand-ins can say what they own.
    fn live_checked(&self, ids: &[String]) -> Result<Vec<String>, String> {
        Ok(ids.iter().filter(|id| self.live(id)).cloned().collect())
    }
    fn stop_checked(&self, id:&str)->Result<(),String>{ self.stop_mission(id); Ok(()) }
    fn phase_checked(&self,id:&str)->Result<Option<String>,String>{Ok(self.phase_of(id))}
    fn begin_checked(&self, compare:&Compare, _operation:Option<&mut CompareOperation>, _stopped:&dyn Fn()->bool)->Result<(),String>{
        self.begin(compare); Ok(())
    }
    fn retry_checked(&self, compare:&Compare, slot:CompareSlotId, _operation:Option<&mut CompareOperation>)->Result<(),String>{
        let _=self.retry(compare,slot); Ok(())
    }
    fn judge_checked(&self,compare:&Compare,route:&CompareRoute,criteria:Option<&str>,panel:&[CompareRoute],
        _operation:Option<&mut CompareOperation>,_stopped:&dyn Fn()->bool)->Result<Option<String>,String>{
        Ok(self.judge(compare,route,criteria,panel))
    }
    fn tidy_checked(&self, compare:&Compare, _held:bool)->Result<(),String>{self.tidy(compare);Ok(())}
    // Legacy stand-ins retain their earlier recovery contract. The native
    // owner supplies the guarded, fresh receipt road below.
    fn recover_leftover(&self,store:&CompareStore,compare:&Compare)->Result<Option<Compare>,String>{
        let mut ids:Vec<_>=compare.slots.iter().flat_map(|c|c.mission_ids.iter().cloned()).collect();
        if let Some(j)=&compare.judge{
            ids.extend(j.mission_ids.iter().cloned());ids.extend(j.panel_mission_ids.iter().cloned());
        }
        if !self.live_checked(&ids)?.is_empty(){return Ok(None);}
        self.tidy_checked(compare,false)?;
        store.settle(&compare.compare_id).map(Some)
    }
    fn problem(&self, _origin:&str, _why:&str){}
    fn poll_ms(&self) -> u64 {
        3_000
    }
    fn run_timeout_ms(&self) -> u64 {
        45 * 60_000
    }
}

struct Batch {
    progress: RerunProgress,
    stopped: bool,
    wait_for_checks: bool,
    checked: bool,
}

#[derive(Default)]
struct Batches {
    map: Mutex<HashMap<String, Batch>>,
    wake: Condvar,
    #[cfg(test)]
    settled_wakes: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    check_wakes: std::sync::atomic::AtomicUsize,
}

pub struct CompareReruns {
    store: CompareStore,
    host: Arc<dyn CompareRerunsHost>,
    batches: Arc<Batches>,
}

impl CompareReruns {
    pub fn new(store: CompareStore, host: Arc<dyn CompareRerunsHost>) -> Self {
        Self {
            store,
            host,
            batches: Arc::new(Batches::default()),
        }
    }

    pub fn progress(&self) -> Vec<RerunProgress> {
        let guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
        guard.values().map(|b| b.progress.clone()).collect()
    }

    fn tell(&self, compares: Vec<Compare>) {
        let prog = self.progress();
        self.host.tell(compares, prog);
    }

    pub fn start(
        &self,
        origin_id: &str,
        times: usize,
        wait_for_checks: bool,
    ) -> Result<Compare, String> {
        if !RERUN_TIMES.contains(&times) {
            return Err("Run it again once, or three times.".into());
        }
        let origin = self.store.get(origin_id)?
            .ok_or_else(|| "That comparison is no longer here.".to_string())?;
        self.start_using(origin,times,wait_for_checks,Arc::clone(&self.host),None)
    }

    /// The actual desktop/browser worker has already checked the current
    /// project under the same operation used by other comparison writes.
    pub fn start_checked(&self, origin:Compare, times:usize, wait_for_checks:bool,
        host:Arc<dyn CompareRerunsHost>, operation:CompareOperation)->Result<Compare,String>{
        self.start_using(origin,times,wait_for_checks,host,Some(operation))
    }

    fn start_using(&self,origin:Compare,times:usize,wait_for_checks:bool,
        host:Arc<dyn CompareRerunsHost>,operation:Option<CompareOperation>)->Result<Compare,String>{
        if !RERUN_TIMES.contains(&times) { return Err("Run it again once, or three times.".into()); }
        if let Some(why) = rerun_refusal_of(&origin) {
            return Err(why.to_owned());
        }
        struct BatchGuard {
            batches: Arc<Batches>,
            host: Arc<dyn CompareRerunsHost>,
            origin_id: String,
        }
        impl Drop for BatchGuard {
            fn drop(&mut self) {
                let progress = {
                    let mut guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
                    guard.remove(&self.origin_id);
                    self.batches.wake.notify_all();
                    guard.values().map(|b| b.progress.clone()).collect()
                };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    self.host.tell(Vec::new(), progress);
                }));
            }
        }
        {
            let mut guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
            if guard.contains_key(&origin.compare_id) {
                return Err(
                    "It is running again already. Stop it, or wait for it to finish.".into(),
                );
            }
            guard.insert(
                origin.compare_id.clone(),
                Batch {
                    progress: RerunProgress {
                        origin_id: origin.compare_id.clone(),
                        run: 1,
                        of: times,
                        step: RerunStep::Answering,
                        compare_id: None,
                    },
                    stopped: false,
                    wait_for_checks,
                    checked: false,
                },
            );
        }
        let batch_guard = BatchGuard {
            batches: Arc::clone(&self.batches),
            host: Arc::clone(&host),
            origin_id: origin.compare_id.clone(),
        };
        host.tell(Vec::new(),self.progress());

        let store = self.store.clone();
        let batches = Arc::clone(&self.batches);
        let origin_clone = origin.clone();
        thread::spawn(move || {
            let _guard = batch_guard;
            let _origin_operation=operation;
            for run in 1..=times {
                let stopped = batches
                    .map
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&origin_clone.compare_id)
                    .is_none_or(|b| b.stopped);
                if stopped {
                    break;
                }
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_once(&store,&*host,&batches,&origin_clone,run,times,_origin_operation.is_some())
                })) {
                    Ok(Ok(()))=>{},
                    Ok(Err(why))=>{
                        host.problem(&origin_clone.compare_id,&why);
                        stop_what_started(&store,&*host,&batches,&origin_clone.compare_id);
                        break;
                    },
                    Err(_)=>{
                        host.problem(&origin_clone.compare_id,crate::compare::UNKNOWN_COMPARISON);
                        stop_what_started(&store,&*host,&batches,&origin_clone.compare_id);
                        break;
                    },
                }
            }
        });

        Ok(origin)
    }

    pub fn checked(&self, origin_id: &str, compare_id: &str) -> bool {
        let mut guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
        let Some(batch) = guard.get_mut(origin_id) else {
            return false;
        };
        if batch.stopped
            || batch.progress.step != RerunStep::Checking
            || batch.progress.compare_id.as_deref() != Some(compare_id)
            || batch.checked
        {
            return false;
        }
        batch.checked = true;
        self.batches.wake.notify_all();
        true
    }

    pub fn stop(&self, origin_id: &str) {
        let mut guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(batch) = guard.get_mut(origin_id) {
            batch.stopped = true;
            self.batches.wake.notify_all();
        }
    }

    pub fn settle_leftover(&self) {
        let running: std::collections::HashSet<String> = {
            let guard = self.batches.map.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .values()
                .filter_map(|b| b.progress.compare_id.clone())
                .collect()
        };
        let Ok(all) = self.store.list() else { return };
        for compare in all {
            if compare.rerun_of.is_none()
                || compare.settled
                || running.contains(&compare.compare_id)
            {
                continue;
            }
            if let Ok(Some(over))=self.host.recover_leftover(&self.store,&compare){
                self.tell(vec![over]);
            }
        }
    }
}

fn current_progress(batches: &Arc<Batches>) -> Vec<RerunProgress> {
    batches
        .map
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|b| b.progress.clone())
        .collect()
}

fn is_stopped(batches: &Arc<Batches>, origin_id: &str) -> bool {
    batches
        .map
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(origin_id)
        .is_none_or(|b| b.stopped)
}

fn wait_settled_step(batches: &Batches, origin_id: &str, poll: Duration, deadline: Instant) {
    let step_end = (Instant::now() + poll).min(deadline);
    let mut guard = batches.map.lock().unwrap_or_else(|e| e.into_inner());
    while guard.get(origin_id).is_some_and(|b| !b.stopped) {
        let Some(rem) = step_end.checked_duration_since(Instant::now()) else {
            return;
        };
        if rem.is_zero() {
            return;
        }
        #[cfg(test)]
        batches.settled_wakes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (next, _) = batches
            .wake
            .wait_timeout(guard, rem)
            .unwrap_or_else(|e| e.into_inner());
        guard = next;
    }
}

fn wait_for_checks_done(batches: &Batches, origin_id: &str, deadline: Instant) -> bool {
    let mut guard = batches.map.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let (is_checked, stopped) = guard
            .get(origin_id)
            .map_or((false, true), |b| (b.checked, b.stopped));
        if is_checked || stopped || Instant::now() > deadline {
            return is_checked && !stopped && Instant::now() <= deadline;
        }
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        if rem.is_zero() {
            return false;
        }
        #[cfg(test)]
        batches.check_wakes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (next, _) = batches
            .wake
            .wait_timeout(guard, rem)
            .unwrap_or_else(|e| e.into_inner());
        guard = next;
    }
}

/// A run that could not go on: whatever it had begun is stopped, since nothing follows it any more and its models
/// would go on answering, and costing, for nobody.
fn stop_what_started(store:&CompareStore,host:&dyn CompareRerunsHost,batches:&Batches,origin_id:&str){
    let begun=batches.map.lock().unwrap_or_else(|e|e.into_inner())
        .get(origin_id).and_then(|b|b.progress.compare_id.clone());
    let Some(id)=begun else{return};
    let Ok(Some(run))=store.get(&id) else{return};
    let ids:Vec<String>=run.slots.iter().flat_map(|c|c.mission_ids.iter()).cloned()
        .chain(run.judge.as_ref().into_iter().flat_map(|j|j.mission_ids.iter().chain(j.panel_mission_ids.iter())).cloned())
        .collect();
    // Without an answer to which are running, each is told to stop: one that is over is left as it is.
    let live=host.live_checked(&ids).unwrap_or(ids);
    for id in &live{let _=host.stop_checked(id);}
}

/// How long a stopped turn has to end before its copy is left alone.
const STOP_WAIT: Duration = Duration::from_secs(60);

fn settled(
    host: &dyn CompareRerunsHost,
    batches: &Arc<Batches>,
    origin_id: &str,
    ids: impl Fn() -> Result<Vec<String>,String>,
    deadline: Instant,
) -> Result<bool,String> {
    let poll = Duration::from_millis(host.poll_ms().max(1));
    let mut stop_sent:Option<Instant>=None;
    loop {
        let running=host.live_checked(&ids()?)?;
        if running.is_empty(){return Ok(stop_sent.is_none());}
        let stopping=is_stopped(batches,origin_id)||Instant::now()>=deadline;
        if stopping && stop_sent.is_none(){
            for id in &running{host.stop_checked(id)?;}
            stop_sent=Some(Instant::now());
            continue;
        }
        if let Some(sent)=stop_sent {
            // Never remove a copy whose exact child may still write in it.
            // Recheck after Stop; an unanswered fresh read keeps the copy.
            // A run stopped by its own limit has no time left on that clock, so it gets this wait.
            let remaining=deadline.max(sent+STOP_WAIT).checked_duration_since(Instant::now()).unwrap_or_default();
            if remaining.is_zero(){return Err(crate::compare::UNKNOWN_COMPARISON.into());}
            std::thread::sleep(poll.min(remaining));
        }else{wait_settled_step(batches,origin_id,poll,deadline);}
    }
}

fn run_once(
    store: &CompareStore,
    host: &dyn CompareRerunsHost,
    batches: &Arc<Batches>,
    origin: &Compare,
    run: usize,
    times: usize,
    checked:bool,
) -> Result<(),String> {
    let input=CreateCompareInput {
        teammate_id: origin.teammate_id.clone(),
        prompt: origin.prompt.clone(),
        routes: origin.slots.iter().map(|c| c.route.clone()).collect(),
        changes: origin.changes,
        changes_in: origin.changes_in,
        blind: false,
        base: origin.base.clone(),
        rerun_of: Some(origin.compare_id.clone()),
    };
    let (rerun,mut operation)=if checked{let (row,gate)=store.create_guarded(input)?;(row,Some(gate))}
        else{(store.create(input)?,None)};
    // No run starts if its parent link could not be recorded.
    let gathered=store.add_rerun(&origin.compare_id,&rerun.compare_id)?;
    let wait_for_checks = {
        let mut guard = batches.map.lock().unwrap_or_else(|e| e.into_inner());
        let Some(batch) = guard.get_mut(&origin.compare_id) else {
            return Ok(());
        };
        batch.progress = RerunProgress {
            origin_id: origin.compare_id.clone(),
            run,
            of: times,
            step: RerunStep::Answering,
            compare_id: Some(rerun.compare_id.clone()),
        };
        batch.wait_for_checks
    };
    host.tell(vec![gathered, rerun.clone()], current_progress(batches));

    let deadline = Instant::now() + Duration::from_millis(host.run_timeout_ms());
    let current = || store.get(&rerun.compare_id)?.ok_or_else(|| "That comparison is no longer here.".to_owned());
    let stopped=||is_stopped(batches,&origin.compare_id);
    host.begin_checked(&rerun,operation.as_mut(),&stopped)?;
    host.tell(vec![current()?],current_progress(batches));

    let newest = || {
        Ok(current()?.slots.iter().filter_map(|c| c.mission_ids.last().cloned()).collect::<Vec<_>>())
    };
    let mut answered = settled(host, batches, &origin.compare_id, newest, deadline)?;

    if answered && !is_stopped(batches, &origin.compare_id) && !wait_for_checks {
        let cur = current()?;
        let mut failed=Vec::new();
        for col in &cur.slots {
            if let Some(id)=col.mission_ids.last() && host.phase_checked(id)?.as_deref()==Some("failed"){
                failed.push(col.slot);
            }
        }
        for &slot in &failed {
            if stopped(){break;}
            let cur_now = current()?;
            host.retry_checked(&cur_now,slot,operation.as_mut())?;
        }
        if !failed.is_empty() {
            answered = settled(host, batches, &origin.compare_id, newest, deadline)?;
        }
    }

    if answered && !is_stopped(batches, &origin.compare_id) && wait_for_checks {
        {
            let mut guard = batches.map.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(batch) = guard.get_mut(&origin.compare_id) {
                batch.checked = false;
                batch.progress.step = RerunStep::Checking;
            }
        }
        host.tell(vec![current()?], current_progress(batches));
        answered = wait_for_checks_done(batches, &origin.compare_id, deadline);
    }

    if answered
        && !is_stopped(batches, &origin.compare_id)
        && let Some(judge) = &origin.judge
    {
        {
            let mut guard = batches.map.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(batch) = guard.get_mut(&origin.compare_id) {
                batch.progress.step = RerunStep::Judging;
            }
        }
        host.tell(vec![current()?], current_progress(batches));
        let panel_routes: Vec<CompareRoute> =
            judge.panel.iter().map(|m| m.route.clone()).collect();
        let cur_now = current()?;
        let why=host.judge_checked(&cur_now,&judge.route,judge.criteria.as_deref(),&panel_routes,operation.as_mut(),&stopped)?;
        if why.is_none() {
            host.tell(vec![current()?], current_progress(batches));
            let judge_ids = || Ok(newest_judge_mission_ids(current()?.judge.as_ref()));
            settled(host,batches,&origin.compare_id,judge_ids,deadline)?;
        }
    }

    let over=current()?;
    // Check every recorded run, including previous attempts and judges.
    let ids:Vec<_>=over.slots.iter().flat_map(|c|c.mission_ids.iter().chain(c.retried.iter())).cloned()
        .chain(over.judge.as_ref().into_iter().flat_map(|j|j.mission_ids.iter().chain(j.panel_mission_ids.iter())).cloned()).collect();
    if !host.live_checked(&ids)?.is_empty(){return Err(crate::compare::UNKNOWN_COMPARISON.into());}
    for id in &ids{host.phase_checked(id)?;}
    host.tidy_checked(&over,checked)?;
    let settled_cmp=store.settle(&rerun.compare_id)?;
    host.tell(vec![settled_cmp],current_progress(batches));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::JudgePanelMember;
    use std::collections::HashSet;

    fn routes() -> Vec<CompareRoute> {
        vec![
            CompareRoute {
                runtime: "opencode".into(),
                model: "opencode/space-bunny-free".into(),
                label: Some("Space Bunny".into()),
                ..CompareRoute::new("opencode", "opencode/space-bunny-free")
            },
            CompareRoute {
                runtime: "opencode".into(),
                model: "opencode/ling-3.1-flash-free".into(),
                label: Some("Ling 3.1".into()),
                ..CompareRoute::new("opencode", "opencode/ling-3.1-flash-free")
            },
        ]
    }

    fn judge_route() -> CompareRoute {
        CompareRoute {
            runtime: "opencode".into(),
            model: "opencode/muse-spark-1.3-contributor-free".into(),
            label: Some("Muse Spark".into()),
            ..CompareRoute::new("opencode", "opencode/muse-spark-1.3-contributor-free")
        }
    }

    struct FakeHost {
        store: CompareStore,
        calls: Mutex<Vec<String>>,
        live: Mutex<HashSet<String>>,
        looks: Mutex<HashMap<String, usize>>,
        told: Mutex<Vec<(Vec<Compare>, Vec<RerunProgress>)>>,
        missions: Mutex<usize>,
        refuse_judge: Option<String>,
        never_settles: bool,
        fail_first: bool,
        slow_panel: bool,
        retried_attempt_still_live: std::sync::atomic::AtomicBool,
        /// The second column cannot start: the first is answering when the start fails.
        second_column_fails: std::sync::atomic::AtomicBool,
        /// Looks a stopped turn is still seen running for.
        stop_takes_looks: std::sync::atomic::AtomicUsize,
        stopping: Mutex<HashMap<String, usize>>,
        /// 0 is the usual limit.
        timeout_ms: std::sync::atomic::AtomicU64,
        problems: Mutex<Vec<String>>,
    }

    impl FakeHost {
        fn next_id(&self) -> usize {
            let mut m = self.missions.lock().unwrap();
            *m += 1;
            *m
        }
    }

    impl CompareRerunsHost for FakeHost {
        fn begin(&self, compare: &Compare) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("begin:{}", compare.compare_id));
            for col in &compare.slots {
                let id = format!("mission_{}", self.next_id());
                self.store.add_turn(&compare.compare_id, col.slot, &id).unwrap();
                if self.never_settles {
                    self.live.lock().unwrap().insert(id);
                }
            }
        }

        fn judge(
            &self,
            compare: &Compare,
            route: &CompareRoute,
            criteria: Option<&str>,
            panel: &[CompareRoute],
        ) -> Option<String> {
            self.calls.lock().unwrap().push(format!(
                "judge:{}:{}:{}",
                compare.compare_id,
                route.model,
                criteria.unwrap_or("")
            ));
            if !panel.is_empty() {
                let models: Vec<&str> = panel.iter().map(|p| p.model.as_str()).collect();
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("panel:{}:{}", compare.compare_id, models.join(",")));
            }
            if let Some(why) = &self.refuse_judge {
                return Some(why.clone());
            }
            let members: Vec<JudgePanelMember> = panel
                .iter()
                .map(|r| {
                    let mid = format!("mission_panel_{}", self.next_id());
                    if self.slow_panel {
                        self.live.lock().unwrap().insert(mid.clone());
                    }
                    JudgePanelMember {
                        route: r.clone(),
                        mission_id: mid,
                    }
                })
                .collect();
            let jid = format!("mission_judge_{}", self.next_id());
            self.store
                .judge(
                    &compare.compare_id,
                    route.clone(),
                    &jid,
                    criteria,
                    members,
                )
                .unwrap();
            None
        }

        fn live(&self, mission_id: &str) -> bool {
            if self.slow_panel && mission_id.starts_with("mission_panel_") {
                let mut looks = self.looks.lock().unwrap();
                let count = looks.entry(mission_id.to_owned()).or_insert(0);
                *count += 1;
                if *count == 1 {
                    self.calls.lock().unwrap().push(format!("waited:{mission_id}"));
                }
                if *count > 2 {
                    self.live.lock().unwrap().remove(mission_id);
                }
            }
            if let Some(left) = self.stopping.lock().unwrap().get_mut(mission_id) {
                *left = left.saturating_sub(1);
                if *left == 0 {
                    self.live.lock().unwrap().remove(mission_id);
                }
            }
            self.live.lock().unwrap().contains(mission_id)
        }

        fn phase_of(&self, mission_id: &str) -> Option<String> {
            if self.fail_first && mission_id == "mission_1" {
                Some("failed".into())
            } else {
                Some("completed".into())
            }
        }

        fn retry(&self, compare: &Compare, slot: CompareSlotId) -> Option<String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("retry:{}:{}", compare.compare_id, slot.as_str()));
            let mid = format!("mission_retried_{}", self.next_id());
            self.store.retry(&compare.compare_id, slot, &mid).unwrap();
            if self.retried_attempt_still_live.load(std::sync::atomic::Ordering::Acquire) {
                let old = compare.slots.iter().find(|c| c.slot == slot).unwrap().mission_ids.last().unwrap();
                self.live.lock().unwrap().insert(old.clone());
            }
            None
        }

        fn stop_mission(&self, mission_id: &str) {
            self.calls.lock().unwrap().push(format!("stop:{mission_id}"));
            let looks = self.stop_takes_looks.load(std::sync::atomic::Ordering::Acquire);
            if looks > 0 {
                self.stopping.lock().unwrap().insert(mission_id.to_owned(), looks);
            } else {
                self.live.lock().unwrap().remove(mission_id);
            }
        }

        fn begin_checked(
            &self,
            compare: &Compare,
            _operation: Option<&mut CompareOperation>,
            _stopped: &dyn Fn() -> bool,
        ) -> Result<(), String> {
            if self.second_column_fails.load(std::sync::atomic::Ordering::Acquire) {
                let id = format!("mission_{}", self.next_id());
                self.store.add_turn(&compare.compare_id, CompareSlotId::A, &id).unwrap();
                self.live.lock().unwrap().insert(id);
                return Err("That column's copy could not be read.".into());
            }
            self.begin(compare);
            Ok(())
        }

        fn problem(&self, _origin: &str, why: &str) {
            self.problems.lock().unwrap().push(why.to_owned());
        }

        fn run_timeout_ms(&self) -> u64 {
            match self.timeout_ms.load(std::sync::atomic::Ordering::Acquire) {
                0 => 45 * 60_000,
                ms => ms,
            }
        }

        fn tidy(&self, compare: &Compare) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("tidy:{}", compare.compare_id));
        }

        fn tell(&self, compares: Vec<Compare>, progress: Vec<RerunProgress>) {
            self.told.lock().unwrap().push((compares, progress));
        }

        fn poll_ms(&self) -> u64 {
            1
        }
    }

    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Setup {
        _dir: TempDir,
        store: CompareStore,
        origin: Compare,
        host: Arc<FakeHost>,
        reruns: CompareReruns,
    }

    impl Setup {
        fn new(
            changes: bool,
            refuse_judge: Option<&str>,
            never_settles: bool,
            fail_first: bool,
            panel: Vec<CompareRoute>,
            slow_panel: bool,
        ) -> Self {
            let root = std::env::temp_dir().join(format!(
                "locust-compare-reruns-{}-{}",
                std::process::id(),
                crate::invariants::unique_nanos()
            ));
            std::fs::create_dir_all(&root).unwrap();
            let dir = TempDir(root.clone());
            let store = CompareStore::new(root, None).unwrap();
            let base = "c".repeat(40);
            let origin = store
                .create(CreateCompareInput {
                    teammate_id: Some("tm_wren".into()),
                    prompt: "Explain the date bug.".into(),
                    routes: routes(),
                    changes,
                    changes_in: None,
                    blind: false,
                    base: if changes { Some(base) } else { None },
                    rerun_of: None,
                })
                .unwrap();
            store.add_turn(&origin.compare_id, CompareSlotId::A, "mission_a1").unwrap();
            store.add_turn(&origin.compare_id, CompareSlotId::B, "mission_b1").unwrap();
            let members: Vec<JudgePanelMember> = panel
                .into_iter()
                .enumerate()
                .map(|(i, route)| JudgePanelMember {
                    route,
                    mission_id: format!("mission_p1_{i}"),
                })
                .collect();
            let origin = store
                .judge(
                    &origin.compare_id,
                    judge_route(),
                    "mission_j1",
                    Some("Names the cause\nFixes the test".into()),
                    members,
                )
                .unwrap();
            let host = Arc::new(FakeHost {
                store: store.clone(),
                calls: Mutex::new(Vec::new()),
                live: Mutex::new(HashSet::new()),
                looks: Mutex::new(HashMap::new()),
                told: Mutex::new(Vec::new()),
                missions: Mutex::new(0),
                refuse_judge: refuse_judge.map(str::to_owned),
                never_settles,
                fail_first,
                slow_panel,
                retried_attempt_still_live: Default::default(),
                second_column_fails: Default::default(),
                stop_takes_looks: Default::default(),
                stopping: Default::default(),
                timeout_ms: Default::default(),
                problems: Default::default(),
            });
            let reruns = CompareReruns::new(store.clone(), host.clone());
            Self {
                _dir: dir,
                store,
                origin,
                host,
                reruns,
            }
        }

        fn finished(&self) {
            for _ in 0..2_000 {
                if self.reruns.progress().is_empty() {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            panic!("reruns did not finish in time");
        }
    }

    #[test]
    fn holds_measured_run_for_checks_and_skips_auto_retries() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:104
        // case: holds a measured runs copies before judging, accepts only that run once, and skips automatic retries
        let s = Setup::new(false, None, false, true, Vec::new(), false);
        assert!(!s.reruns.checked(&s.origin.compare_id, "cmp_wrong"));
        s.reruns.start(&s.origin.compare_id, 1, true).unwrap();
        for _ in 0..2_000 {
            if s.reruns
                .progress()
                .first()
                .is_some_and(|p| p.step == RerunStep::Checking)
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let waiting = s.reruns.progress()[0].clone();
        assert_eq!(waiting.step, RerunStep::Checking);
        {
            let calls = s.host.calls.lock().unwrap();
            assert!(!calls.iter().any(|c| {
                c.starts_with("judge:") || c.starts_with("tidy:") || c.starts_with("retry:")
            }));
        }
        let cid = waiting.compare_id.as_deref().unwrap();
        assert!(!s.reruns.checked("cmp_wrong", cid));
        assert!(!s.reruns.checked(&s.origin.compare_id, "cmp_wrong"));
        assert!(s.reruns.checked(&s.origin.compare_id, cid));
        assert!(!s.reruns.checked(&s.origin.compare_id, cid));
        s.finished();
        let calls = s.host.calls.lock().unwrap();
        assert!(calls.iter().any(|c| c.starts_with("judge:")));
        assert!(calls.iter().any(|c| c.starts_with("tidy:")));
    }

    #[test]
    fn stops_measured_run_waiting_for_checks() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:121
        // case: stops a measured run waiting for checks without starting its judge or the next run
        let s = Setup::new(false, None, false, false, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 3, true).unwrap();
        for _ in 0..2_000 {
            if s.reruns
                .progress()
                .first()
                .is_some_and(|p| p.step == RerunStep::Checking)
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let id = s.reruns.progress()[0].compare_id.clone().unwrap();
        s.reruns.stop(&s.origin.compare_id);
        assert!(!s.reruns.checked(&s.origin.compare_id, &id));
        s.finished();
        let calls = s.host.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|c| c.starts_with("begin:")).count(), 1);
        assert!(!calls.iter().any(|c| c.starts_with("judge:")));
        assert!(calls.contains(&format!("tidy:{id}")));
    }

    #[test]
    fn job226_rerun_does_not_tidy_while_a_retried_attempt_is_still_live() {
        let s = Setup::new(true, None, false, true, Vec::new(), false);
        s.host.retried_attempt_still_live.store(true, std::sync::atomic::Ordering::Release);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        let origin = s.store.get(&s.origin.compare_id).unwrap().unwrap();
        let first = s.store.get(&origin.reruns[0]).unwrap().unwrap();
        assert!(first.slots.iter().any(|c| c.retried.iter().any(|id| id == "mission_1")));
        assert!(s.host.live.lock().unwrap().contains("mission_1"));
        assert!(!first.settled, "a ledger ending is not permission to tidy an attempt the engine still owns");
        assert_eq!(origin.reruns.len(), 1, "the next measured copy must not start");
        let calls = s.host.calls.lock().unwrap();
        assert!(calls.iter().any(|c| c.starts_with("judge:")));
        assert!(!calls.iter().any(|c| c.starts_with("tidy:")));
    }

    #[test]
    fn a_run_that_fails_while_starting_stops_the_column_it_had_begun() {
        let s = Setup::new(true, None, false, false, Vec::new(), false);
        s.host.second_column_fails.store(true, std::sync::atomic::Ordering::Release);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        let calls = s.host.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|c| c.starts_with("stop:")).collect::<Vec<_>>(), ["stop:mission_1"]);
        assert!(s.host.live.lock().unwrap().is_empty(), "nobody follows that column any more");
        assert!(!calls.iter().any(|c| c.starts_with("tidy:")), "its copy is kept");
        assert_eq!(*s.host.problems.lock().unwrap(), ["That column's copy could not be read."]);
    }

    #[test]
    fn a_run_stopped_at_its_time_limit_is_waited_for_and_the_next_one_begins() {
        let s = Setup::new(true, None, true, false, Vec::new(), false);
        s.host.stop_takes_looks.store(3, std::sync::atomic::Ordering::Release);
        s.host.timeout_ms.store(1, std::sync::atomic::Ordering::Release);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        let origin = s.store.get(&s.origin.compare_id).unwrap().unwrap();
        assert_eq!(origin.reruns.len(), 3);
        for id in &origin.reruns {
            assert!(s.store.get(id).unwrap().unwrap().settled);
        }
        assert!(s.host.problems.lock().unwrap().is_empty());
        let calls = s.host.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|c| c.starts_with("tidy:")).count(), 3);
        assert!(!calls.iter().any(|c| c.starts_with("judge:")), "a run cut short is not judged");
    }

    #[test]
    fn runs_again_sequentially_with_same_models_prompt_and_judge() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:135
        // case: runs it again as new comparisons of the same models and question, each judged by the same judge on the same points
        let s = Setup::new(false, None, false, false, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        let gathered = s.store.get(&s.origin.compare_id).unwrap().unwrap();
        assert_eq!(gathered.reruns.len(), 3);
        let calls = s.host.calls.lock().unwrap();
        for rid in &gathered.reruns {
            let rerun = s.store.get(rid).unwrap().unwrap();
            assert_eq!(rerun.rerun_of.as_deref(), Some(s.origin.compare_id.as_str()));
            assert_eq!(rerun.prompt, "Explain the date bug.");
            assert_eq!(rerun.teammate_id.as_deref(), Some("tm_wren"));
            assert!(rerun.settled);
            assert!(calls.contains(&format!(
                "judge:{rid}:{}:Names the cause\nFixes the test",
                judge_route().model
            )));
            assert!(calls.contains(&format!("tidy:{rid}")));
        }
        let order: Vec<&str> = calls
            .iter()
            .filter(|c| c.starts_with("begin:") || c.starts_with("judge:"))
            .map(|c| c.split(':').next().unwrap())
            .collect();
        assert_eq!(order, vec!["begin", "judge", "begin", "judge", "begin", "judge"]);
    }

    #[test]
    fn judges_each_run_with_three_judges_and_waits_for_all_three() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:154
        // case: judges each run again by the same three judges when three voted, and waits for all three before the next run
        let ling = CompareRoute::new("opencode", "opencode/ling-3.1-flash-free");
        let nemo = CompareRoute::new("opencode", "opencode/nemotron-3-ultra-free");
        let s = Setup::new(false, None, false, false, vec![ling.clone(), nemo.clone()], true);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        let ids = s.store.get(&s.origin.compare_id).unwrap().unwrap().reruns;
        assert_eq!(ids.len(), 3);
        let calls = s.host.calls.lock().unwrap();
        for rid in &ids {
            assert!(calls.contains(&format!("panel:{rid}:{},{}", ling.model, nemo.model)));
        }
        let second_begin = calls
            .iter()
            .enumerate()
            .filter(|(_, c)| c.starts_with("begin:"))
            .nth(1)
            .map(|(i, _)| i)
            .unwrap();
        let first_wait = calls.iter().position(|c| c.starts_with("waited:")).unwrap();
        assert!(first_wait < second_begin);
    }

    #[test]
    fn starts_changes_rerun_from_same_commit() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:173
        // case: starts a run again of a comparison that changes files from the commit the first one started on
        let s = Setup::new(true, None, false, false, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 1, false).unwrap();
        s.finished();
        let rid = &s.store.get(&s.origin.compare_id).unwrap().unwrap().reruns[0];
        let rerun = s.store.get(rid).unwrap().unwrap();
        assert!(rerun.changes);
        assert_eq!(rerun.base.as_deref(), Some("c".repeat(40).as_str()));
    }

    #[test]
    fn tells_progress_while_running_and_empty_when_done() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:183
        // case: says where it is while it runs, and nothing once it is done
        let s = Setup::new(false, None, false, false, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 1, false).unwrap();
        s.finished();
        let told = s.host.told.lock().unwrap();
        assert!(told.iter().any(|(_, prog)| prog
            .iter()
            .any(|p| p.origin_id == s.origin.compare_id && p.step == RerunStep::Judging)));
        assert!(told.last().unwrap().1.is_empty());
    }

    #[test]
    fn stops_current_run_and_begins_no_more() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:191
        // case: stops the run under way where it is, and begins no more
        let s = Setup::new(false, None, true, false, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        for _ in 0..200 {
            if s.host
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("begin:"))
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        s.reruns.stop(&s.origin.compare_id);
        s.finished();
        let calls = s.host.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|c| c.starts_with("begin:")).count(), 1);
        assert_eq!(calls.iter().filter(|c| c.starts_with("stop:")).count(), 2);
        assert!(!calls.iter().any(|c| c.starts_with("judge:")));
        let rid = &s.store.get(&s.origin.compare_id).unwrap().unwrap().reruns[0];
        assert!(calls.contains(&format!("tidy:{rid}")));
        assert!(s.store.get(rid).unwrap().unwrap().settled);
    }

    #[test]
    fn retries_failed_column_once_before_judging() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:206
        // case: asks a model whose answer failed once more, on the same model, before the judge reads
        let s = Setup::new(false, None, false, true, Vec::new(), false);
        s.reruns.start(&s.origin.compare_id, 1, false).unwrap();
        s.finished();
        let rid = s.store.get(&s.origin.compare_id).unwrap().unwrap().reruns[0].clone();
        let calls = s.host.calls.lock().unwrap();
        let retry_pos = calls.iter().position(|c| c == &format!("retry:{rid}:a")).unwrap();
        let judge_pos = calls.iter().position(|c| c.starts_with("judge:")).unwrap();
        assert!(retry_pos < judge_pos);
        assert!(s
            .store
            .get(&rid)
            .unwrap()
            .unwrap()
            .slots[0]
            .mission_ids
            .last()
            .unwrap()
            .starts_with("mission_retried_"));
    }

    #[test]
    fn continues_when_judge_refuses_and_leaves_unscored() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:217
        // case: goes on when a run cannot be judged, and leaves that run unscored
        let s = Setup::new(
            false,
            Some("A judge needs at least two finished answers to read."),
            false,
            false,
            Vec::new(),
            false,
        );
        s.reruns.start(&s.origin.compare_id, 3, false).unwrap();
        s.finished();
        assert_eq!(
            s.host
                .calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.starts_with("begin:"))
                .count(),
            3
        );
        for rid in &s.store.get(&s.origin.compare_id).unwrap().unwrap().reruns {
            assert!(s.store.get(rid).unwrap().unwrap().judge.is_none());
        }
    }

    #[test]
    fn settles_leftover_runs_except_live_ones() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:243
        // case: settles at a start a run Locust closed on, but not one whose turn is still going
        let s = Setup::new(false, None, false, false, Vec::new(), false);
        let left = s
            .store
            .create(CreateCompareInput {
                teammate_id: Some("tm_wren".into()),
                prompt: s.origin.prompt.clone(),
                routes: routes(),
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: Some(s.origin.compare_id.clone()),
            })
            .unwrap();
        let going = s
            .store
            .create(CreateCompareInput {
                teammate_id: Some("tm_wren".into()),
                prompt: s.origin.prompt.clone(),
                routes: routes(),
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: Some(s.origin.compare_id.clone()),
            })
            .unwrap();
        s.store
            .add_turn(&going.compare_id, CompareSlotId::A, "mission_still_going")
            .unwrap();
        s.host
            .live
            .lock()
            .unwrap()
            .insert("mission_still_going".into());

        s.reruns.settle_leftover();
        assert!(s.store.get(&left.compare_id).unwrap().unwrap().settled);
        assert!(!s.store.get(&going.compare_id).unwrap().unwrap().settled);
    }

    #[test]
    fn rerun_missions_are_hidden_and_settled_slots_claim_no_copy() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:257
        // case: keeps its runs again out of the conversation list, and a settled one claims no copies
        let s = Setup::new(true, None, false, false, Vec::new(), false);
        assert!(s.reruns.start(&s.origin.compare_id, 1, false).is_ok());
        s.finished();
        let all = s.store.list().unwrap();
        let rerun = all.iter().find(|c| c.rerun_of.as_deref() == Some(s.origin.compare_id.as_str())).unwrap();
        assert!(rerun.settled);
        let hidden = crate::compare::rerun_mission_ids(&all);
        for id in rerun.slots.iter().flat_map(|slot| slot.mission_ids.iter())
            .chain(rerun.judge.as_ref().unwrap().mission_ids.iter())
        {
            assert!(hidden.contains(id), "rerun mission {id} must stay hidden");
        }
        assert!(!hidden.contains("mission_a1"));
        let shown = crate::compare::with_column_folders(rerun.clone(), std::path::Path::new("/copies"));
        assert!(shown.slots.iter().all(|slot| slot.folder.is_none()));
    }

    #[test]
    fn keeps_each_columns_instructions_when_whole_comparison_runs_again() {
        // apps/desktop/src/main/a-comparison-keeps-each-columns-instructions.test.ts:75
        // case: keeps each replacement when the whole comparison runs again
        let s = Setup::new(false, None, false, false, Vec::new(), false);
        let mut r0 = CompareRoute::new("codex", "same");
        r0.instructions = Some("Saved.".into());
        let mut r1 = CompareRoute::new("codex", "same");
        r1.instructions = Some(String::new());
        let mut r2 = CompareRoute::new("codex", "same");
        r2.instructions = Some("Check twice.".into());
        let cmp = s
            .store
            .create(CreateCompareInput {
                teammate_id: Some("tm_wren".into()),
                prompt: "Explain the cause.".into(),
                routes: vec![r0, r1, r2],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        let cmp = s
            .store
            .judge(&cmp.compare_id, judge_route(), "mj", None, Vec::new())
            .unwrap();
        s.reruns.start(&cmp.compare_id, 1, false).unwrap();
        s.finished();
        let rid = &s.store.get(&cmp.compare_id).unwrap().unwrap().reruns[0];
        let rerun = s.store.get(rid).unwrap().unwrap();
        let got: Vec<Option<&str>> = rerun
            .slots
            .iter()
            .map(|c| c.route.instructions.as_deref())
            .collect();
        assert_eq!(got, vec![Some("Saved."), Some(""), Some("Check twice.")]);
    }

    #[test]
    fn a_panicking_rerun_clears_its_batch_never_retries_on_its_own_and_allows_a_later_start() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct PanickingFirstBegin {
            inner: Arc<FakeHost>,
            begins: Arc<AtomicUsize>,
        }

        impl CompareRerunsHost for PanickingFirstBegin {
            fn begin(&self, compare: &Compare) {
                if self.begins.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("boom starting rerun turn");
                }
                self.inner.begin(compare);
            }
            fn judge(
                &self,
                compare: &Compare,
                route: &CompareRoute,
                criteria: Option<&str>,
                panel: &[CompareRoute],
            ) -> Option<String> {
                self.inner.judge(compare, route, criteria, panel)
            }
            fn live(&self, mission_id: &str) -> bool {
                self.inner.live(mission_id)
            }
            fn phase_of(&self, mission_id: &str) -> Option<String> {
                self.inner.phase_of(mission_id)
            }
            fn retry(&self, compare: &Compare, slot: CompareSlotId) -> Option<String> {
                self.inner.retry(compare, slot)
            }
            fn stop_mission(&self, mission_id: &str) {
                self.inner.stop_mission(mission_id);
            }
            fn tidy(&self, compare: &Compare) {
                self.inner.tidy(compare);
            }
            fn tell(&self, compares: Vec<Compare>, progress: Vec<RerunProgress>) {
                self.inner.tell(compares, progress);
            }
            fn poll_ms(&self) -> u64 {
                self.inner.poll_ms()
            }
        }

        let s = Setup::new(false, None, false, false, Vec::new(), false);
        let begins = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(PanickingFirstBegin {
            inner: Arc::clone(&s.host),
            begins: Arc::clone(&begins),
        });
        let reruns = CompareReruns::new(s.store.clone(), host);

        reruns.start(&s.origin.compare_id, 3, false).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !reruns.progress().is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(reruns.progress().is_empty(), "batch must be cleared after a panicking rerun");
        assert_eq!(begins.load(Ordering::SeqCst), 1, "uncertain rerun must never retry on its own");

        reruns.start(&s.origin.compare_id, 1, false).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !reruns.progress().is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(reruns.progress().is_empty());
        assert_eq!(begins.load(Ordering::SeqCst), 2, "a later explicit rerun must still be allowed");
    }

    #[test]
    fn batch_guard_drop_catches_panicking_tell_and_allows_a_later_start() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct PanickingTellTwice {
            inner: Arc<FakeHost>,
            tells: Arc<AtomicUsize>,
            begins: Arc<AtomicUsize>,
            done_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        }

        impl CompareRerunsHost for PanickingTellTwice {
            fn begin(&self, compare: &Compare) {
                self.begins.fetch_add(1, Ordering::SeqCst);
                self.inner.begin(compare);
            }
            fn judge(
                &self,
                compare: &Compare,
                route: &CompareRoute,
                criteria: Option<&str>,
                panel: &[CompareRoute],
            ) -> Option<String> {
                self.inner.judge(compare, route, criteria, panel)
            }
            fn live(&self, mission_id: &str) -> bool {
                self.inner.live(mission_id)
            }
            fn phase_of(&self, mission_id: &str) -> Option<String> {
                self.inner.phase_of(mission_id)
            }
            fn retry(&self, compare: &Compare, slot: CompareSlotId) -> Option<String> {
                self.inner.retry(compare, slot)
            }
            fn stop_mission(&self, mission_id: &str) {
                self.inner.stop_mission(mission_id);
            }
            fn tidy(&self, compare: &Compare) {
                self.inner.tidy(compare);
            }
            fn tell(&self, compares: Vec<Compare>, progress: Vec<RerunProgress>) {
                let n = self.tells.fetch_add(1, Ordering::SeqCst);
                // First call panics inside start() while batch_guard is live; second call panics inside BatchGuard::drop.
                if n < 2 {
                    panic!("boom telling rerun progress #{n}");
                }
                let empty = progress.is_empty();
                self.inner.tell(compares, progress);
                if empty && self.begins.load(Ordering::SeqCst) > 0 {
                    if let Some(tx) = self.done_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                }
            }
            fn poll_ms(&self) -> u64 {
                self.inner.poll_ms()
            }
        }

        let s = Setup::new(false, None, false, false, Vec::new(), false);
        let tells = Arc::new(AtomicUsize::new(0));
        let begins = Arc::new(AtomicUsize::new(0));
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let host = Arc::new(PanickingTellTwice {
            inner: Arc::clone(&s.host),
            tells: Arc::clone(&tells),
            begins: Arc::clone(&begins),
            done_tx: Mutex::new(Some(done_tx)),
        });
        let reruns = CompareReruns::new(s.store.clone(), host);

        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            reruns.start(&s.origin.compare_id, 1, false)
        }));
        assert!(first.is_err(), "initial tell panic should unwind start cleanly without aborting in Drop");
        assert_eq!(tells.load(Ordering::SeqCst), 2, "BatchGuard::drop should have attempted tell");
        assert!(reruns.progress().is_empty(), "batch should be cleared by BatchGuard::drop");

        reruns.start(&s.origin.compare_id, 1, false).unwrap();
        done_rx.recv_timeout(Duration::from_secs(20)).expect("later rerun should finish cleanly");
        assert_eq!(begins.load(Ordering::SeqCst), 1, "later rerun should have run after Drop recovered");
    }

    struct WaitTestHost {
        inner: Arc<FakeHost>,
        poll: u64,
        done_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    }

    impl CompareRerunsHost for WaitTestHost {
        fn begin(&self, compare: &Compare) {
            self.inner.begin(compare);
        }
        fn judge(
            &self,
            compare: &Compare,
            route: &CompareRoute,
            criteria: Option<&str>,
            panel: &[CompareRoute],
        ) -> Option<String> {
            self.inner.judge(compare, route, criteria, panel)
        }
        fn live(&self, mission_id: &str) -> bool {
            self.inner.live(mission_id)
        }
        fn phase_of(&self, mission_id: &str) -> Option<String> {
            self.inner.phase_of(mission_id)
        }
        fn retry(&self, compare: &Compare, slot: CompareSlotId) -> Option<String> {
            self.inner.retry(compare, slot)
        }
        fn stop_mission(&self, mission_id: &str) {
            self.inner.stop_mission(mission_id);
        }
        fn tidy(&self, compare: &Compare) {
            self.inner.tidy(compare);
        }
        fn tell(&self, compares: Vec<Compare>, progress: Vec<RerunProgress>) {
            let empty = progress.is_empty();
            self.inner.tell(compares, progress);
            if empty {
                if let Some(tx) = self.done_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
            }
        }
        fn poll_ms(&self) -> u64 {
            self.poll
        }
    }

    #[test]
    fn settled_wait_wakes_at_once_on_stop_without_extra_wakeups() {
        use std::sync::atomic::Ordering;

        let s = Setup::new(false, None, true, false, Vec::new(), false);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let host = Arc::new(WaitTestHost {
            inner: Arc::clone(&s.host),
            poll: 5_000,
            done_tx: Mutex::new(Some(done_tx)),
        });
        let reruns = CompareReruns::new(s.store.clone(), host);
        reruns.start(&s.origin.compare_id, 1, false).unwrap();

        // Wait until settled() has entered its wait so zero wake-ups cannot pass.
        let wait_start = Instant::now();
        while reruns.batches.settled_wakes.load(Ordering::SeqCst) == 0
            && wait_start.elapsed() < Duration::from_secs(2)
        {
            thread::sleep(Duration::from_millis(5));
        }
        let entered = reruns.batches.settled_wakes.load(Ordering::SeqCst);
        assert!(entered >= 1, "expected settled() to enter its wait, got {entered} wakes");

        thread::sleep(Duration::from_millis(120));
        let before_stop = reruns.batches.settled_wakes.load(Ordering::SeqCst);
        assert!(before_stop <= 2, "expected no extra wake-ups during poll interval, got {before_stop}");

        reruns.stop(&s.origin.compare_id);
        done_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("stop() must wake settled() at once instead of waiting out poll_ms");
    }

    #[test]
    fn checks_wait_does_not_poll_and_wakes_immediately_on_checked_and_stop() {
        use std::sync::atomic::Ordering;

        let s = Setup::new(false, None, false, false, Vec::new(), false);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let host = Arc::new(WaitTestHost {
            inner: Arc::clone(&s.host),
            poll: 10,
            done_tx: Mutex::new(Some(done_tx)),
        });
        let reruns = CompareReruns::new(s.store.clone(), host.clone());
        reruns.start(&s.origin.compare_id, 1, true).unwrap();

        // Wait until the checking wait has really begun so zero wake-ups cannot pass.
        let wait_start = Instant::now();
        while reruns.batches.check_wakes.load(Ordering::SeqCst) == 0
            && wait_start.elapsed() < Duration::from_secs(2)
        {
            thread::sleep(Duration::from_millis(5));
        }
        let entered = reruns.batches.check_wakes.load(Ordering::SeqCst);
        assert!(entered >= 1, "expected checking wait to enter, got {entered} wakes");

        thread::sleep(Duration::from_millis(150));
        let before_release = reruns.batches.check_wakes.load(Ordering::SeqCst);
        assert!(
            before_release <= 2,
            "expected checking wait to sleep instead of polling every 10 ms, got {before_release} wakes"
        );

        let cid = reruns.progress()[0].compare_id.clone().unwrap();
        assert!(reruns.checked(&s.origin.compare_id, &cid));
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("checked() must wake the checking wait at once");

        // Stopping while waiting for checks must also wake immediately.
        let (done_tx2, done_rx2) = std::sync::mpsc::channel();
        *host.done_tx.lock().unwrap() = Some(done_tx2);
        let baseline = reruns.batches.check_wakes.load(Ordering::SeqCst);
        reruns.start(&s.origin.compare_id, 1, true).unwrap();
        let wait_start2 = Instant::now();
        while reruns.batches.check_wakes.load(Ordering::SeqCst) == baseline
            && wait_start2.elapsed() < Duration::from_secs(2)
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(reruns.batches.check_wakes.load(Ordering::SeqCst) > baseline);
        reruns.stop(&s.origin.compare_id);
        done_rx2
            .recv_timeout(Duration::from_secs(2))
            .expect("stop() must wake the checking wait at once");
    }
}


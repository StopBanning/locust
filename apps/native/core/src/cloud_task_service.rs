//! Codex cloud task service (`apps/desktop/src/main/cloud-task-service.ts`):
//! persists cloud tasks started from Locust and drives start, refresh, diff,
//! and apply through injected `codex` and `git` runners.

use crate::runtime::process::spawn_when_free;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use chrono::Utc;
use regex::Regex;
use serde_json::{Value, json};

use crate::cloud_tasks::{
    CloudEnvironment, CloudStartProblem, CloudState, CloudStatus, CloudTask, FolderOnGitHub, Ran,
    CLOUD_SIGN_IN, CLOUD_START_UNCERTAIN, CLOUD_THREAD_CHANGES, CloudCli, LEGACY_CLOUD_CHANGES,
    CloudExecEvent, StartAnswer, cloud_cli_version, cloud_exec_event, is_cloud_thread,
    environment_of, folder_on_github, refusal_for, start_answer, status_answer,
};

const KEEP: usize = 200;
static TASK_FILE_WRITE: Mutex<()> = Mutex::new(());
// Refresh/diff of the same task across desktop and paired browser must
// not run two provider commands at once. Distinct tasks remain independent.
static TASK_READS: OnceLock<Mutex<std::collections::HashSet<(PathBuf,String)>>> = OnceLock::new();
struct TaskRead((PathBuf,String));
impl Drop for TaskRead {
    fn drop(&mut self) {
        TASK_READS.get_or_init(Default::default).lock().unwrap_or_else(|e|e.into_inner()).remove(&self.0);
    }
}
fn task_read(file:&Path,id:&str)->Result<TaskRead,String>{
    let key=(file.to_path_buf(),id.to_owned());
    let mut active=TASK_READS.get_or_init(Default::default).lock().unwrap_or_else(|e|e.into_inner());
    if !active.insert(key.clone()){return Err("That cloud task is already being read.".into());}
    Ok(TaskRead(key))
}


const CLOUD_STREAM_DISCONNECTED: &str =
    "app-server stream disconnected: Cloud stream ended. Reopen the conversation to reconnect.";
const CLOUD_MAY_STILL_BE_RUNNING: &str =
    "The Cloud task may still be running. Reopen the conversation in Codex to reconnect.";

fn valid_task_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^task_[A-Za-z0-9_]+$").expect("task id regex"))
}

fn config_warn_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)is ignored|unrecognized configuration").expect("config warn regex")
    })
}

pub struct CloudStartInput {
    pub folder: String,
    pub prompt: String,
    pub teammate_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudStartResult {
    Ok { task: CloudTask, notes: Vec<String> },
    /// `no_environment` (27 Nov): the repository Codex Cloud has no environment for, so the window can say so where
    /// the person picks Cloud, before the next send (Electron `CloudStartResult.noEnvironment`).
    Err { message: String, no_environment: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudApplyResult {
    Ok { task: CloudTask },
    Err { message: String },
}

type CloudExecRunner<'a> = dyn Fn(&[&str], &Path, &mut dyn FnMut(&str)) -> Result<Ran, String> + 'a;

pub struct CloudTaskService<'a> {
    file: PathBuf,
    store: Option<crate::store::Store>,
    codex: Box<dyn Fn(&[&str], &Path) -> Result<Ran, String> + 'a>,
    exec: Option<Box<CloudExecRunner<'a>>>,
    git: Box<dyn Fn(&[&str], &Path) -> Result<Ran, String> + 'a>,
    cli: Box<dyn Fn(&Path) -> Option<CloudCli> + 'a>,
    ready: Box<dyn Fn() -> bool + 'a>,
    now: Box<dyn Fn() -> String + 'a>,
}

/// Where the window keeps its Codex cloud tasks (Electron's `userData/cloud-tasks.json`).
pub fn store_path_of(store: &crate::store::Store) -> PathBuf {
    store.root().join("cloud-tasks.json")
}

pub(crate) fn git_here(args: &[&str], cwd: &Path) -> Result<Ran, String> {
    let out = without_window(&mut Command::new("git"))
        // Never the program a folder's own settings name for git to run at each look.
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .current_dir(crate::child_paths::ordinary(cwd).map_err(|e|e.to_string())?)
        .output()
        .map_err(|e| e.to_string())?;
    Ok(Ran::new(
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    ))
}

/// This computer's Codex cloud task service (Electron's `createCloudTaskService` in `index.ts`):
/// keeps tasks in `store_path_of(store)`, runs `codex` wrapped in `leaving_no_log`, and runs `git`.
pub fn on_this_computer(store: &crate::store::Store) -> CloudTaskService<'static> {
    let path = crate::runtime::discovery::find().ok();
    let command = path.clone();
    let cloud_command = path.clone();
    let ready = path.is_some();
    let codex = move |args: &[&str], cwd: &Path| {
        let executable = command.as_deref().ok_or("Codex CLI is not installed.")?;
        run_codex(executable, args, cwd)
    };
    let mut service = CloudTaskService::from_runners(store_path_of(store), codex, git_here)
        .with_cloud_exec(move |args, cwd, line| {
            let executable = cloud_command.as_deref().ok_or("Codex CLI is not installed.")?;
            run_cloud_exec(executable, args, cwd, line)
        })
        .with_ready(move || ready)
        .with_cli_check(move |cwd| installed_cli(path.as_deref()?, cwd));
    service.store = Some(store.clone());
    service
}

/// Windows opens a console window for each program started from an app that has none, unless it is told not to.
fn without_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, crate::runtime::process::WINDOWS_NO_WINDOW);
    command
}

fn run_codex(path: &Path, args: &[&str], cwd: &Path) -> Result<Ran, String> {
    crate::cloud_tasks::run_leaving_no_log(args, cwd, |args, cwd| {
        let out = spawn_when_free(
            without_window(&mut Command::new(path))
                .args(args)
                .current_dir(cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )
        .and_then(|child| child.wait_with_output())
        .map_err(|err| err.to_string())?;
        Ok(Ran::new(
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        ))
    })
}

fn run_cloud_exec(
    path: &Path,
    args: &[&str],
    cwd: &Path,
    on_line: &mut dyn FnMut(&str),
) -> Result<Ran, String> {
    let mut child = spawn_when_free(
        without_window(&mut Command::new(path))
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|err| err.to_string())?;
    let mut stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
    let mut stderr = child.stderr.take().expect("piped stderr");
    let (status, stderr) = std::thread::scope(|scope| {
        let diagnostics = scope.spawn(move || {
            const TAIL_BYTES: usize = 64 * 1024;
            let mut tail = Vec::new();
            let mut chunk = [0; 8192];
            loop {
                let count = match stderr.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => count,
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };
                tail.extend_from_slice(&chunk[..count]);
                let excess = tail.len().saturating_sub(TAIL_BYTES);
                tail.drain(..excess);
            }
            tail
        });
        let mut line = Vec::new();
        loop {
            match stdout.read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) => {
                    on_line(&String::from_utf8_lossy(&line));
                    line.clear();
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        drop(stdout);
        let status = child.wait();
        (status, diagnostics.join().expect("stderr reader"))
    });
    let status = status.map_err(|err| err.to_string())?;
    Ok(Ran::new(status.code().unwrap_or(-1), "", String::from_utf8_lossy(&stderr)))
}

pub(crate) fn installed_cli(path: &Path, cwd: &Path) -> Option<CloudCli> {
    #[derive(PartialEq, Eq)]
    struct Executable {
        modified: SystemTime,
        len: u64,
        #[cfg(unix)]
        inode: u64,
    }

    static CHECKED: OnceLock<Mutex<HashMap<PathBuf, (Executable, Option<CloudCli>)>>> =
        OnceLock::new();
    let metadata = path.metadata().ok()?;
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let version = Executable {
        modified: metadata.modified().ok()?,
        len: metadata.len(),
        #[cfg(unix)]
        inode: metadata.ino(),
    };
    let mut checked = CHECKED.get_or_init(Mutex::default).lock().unwrap_or_else(|err| err.into_inner());
    if let Some((previous, cli)) = checked.get(path)
        && *previous == version
    {
        return *cli;
    }
    let result = run_codex(path, &["--version"], cwd).ok()?;
    let cli = cloud_cli_version(&result);
    if result.code == 0 {
        checked.insert(path.to_path_buf(), (version, cli));
    }
    cli
}

impl<'a> CloudTaskService<'a> {
    pub fn new(
        file: impl Into<PathBuf>,
        codex: &'a dyn Fn(&[&str], &Path) -> Result<Ran, String>,
        git: &'a dyn Fn(&[&str], &Path) -> Result<Ran, String>,
    ) -> Self {
        Self::from_runners(
            file,
            move |args, cwd| codex(args, cwd),
            move |args, cwd| git(args, cwd),
        )
    }

    pub fn from_runners(
        file: impl Into<PathBuf>,
        codex: impl Fn(&[&str], &Path) -> Result<Ran, String> + 'a,
        git: impl Fn(&[&str], &Path) -> Result<Ran, String> + 'a,
    ) -> Self {
        Self {
            file: file.into(),
            store: None,
            codex: Box::new(codex),
            exec: None,
            git: Box::new(git),
            cli: Box::new(|_| Some(CloudCli::Legacy)),
            ready: Box::new(|| true),
            now: Box::new(|| Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        }
    }

    fn with_cloud_exec(
        mut self,
        run: impl Fn(&[&str], &Path, &mut dyn FnMut(&str)) -> Result<Ran, String> + 'a,
    ) -> Self {
        self.exec = Some(Box::new(run));
        self
    }

    fn with_cli_check(mut self, check: impl Fn(&Path) -> Option<CloudCli> + 'a) -> Self {
        self.cli = Box::new(check);
        self
    }

    pub fn supports_legacy_cloud(&self, cwd: &Path) -> bool {
        (self.cli)(cwd) == Some(CloudCli::Legacy)
    }

    /// Only this computer's list of tasks, and where a folder is on GitHub: nothing here runs Codex.
    pub(crate) fn rows_of(store: &crate::store::Store) -> CloudTaskService<'static> {
        CloudTaskService::from_runners(store_path_of(store), |_, _| Err("Codex is not run from here.".into()), git_here)
    }

    pub(crate) fn remember(&self, task: &CloudTask) -> Result<(), String> {
        self.save(task)
    }

    pub(crate) fn row(&self, task_id: &str) -> Option<CloudTask> {
        self.find(task_id)
    }

    pub fn with_ready(mut self, ready: impl Fn() -> bool + 'a) -> Self {
        self.ready = Box::new(ready);
        self
    }

    pub fn with_now(mut self, now: impl Fn() -> String + 'a) -> Self {
        self.now = Box::new(now);
        self
    }

    pub fn codex_ready(&self) -> bool {
        (self.ready)()
    }

    pub fn environment(&self, repo: &str, folder: &Path) -> CloudEnvironment {
        if self.supports_legacy_cloud(folder) {
            environment_of(&*self.codex, repo, folder)
        } else {
            CloudEnvironment::Unknown
        }
    }

    fn read(&self) -> Vec<CloudTask> {
        let Ok(text) = fs::read_to_string(&self.file) else {
            return Vec::new();
        };
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else {
            return Vec::new();
        };
        items.iter().filter_map(task_from_json).collect()
    }

    /// The saved tasks, to be changed and written back: a file that is there and cannot be read is never taken for none.
    fn read_to_change(&self) -> Result<Vec<CloudTask>, String> {
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.to_string()),
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Array(items)) => Ok(items.iter().filter_map(task_from_json).collect()),
            _ => Err("The saved cloud tasks could not be read.".into()),
        }
    }

    /// One writer at a time, in this program and in any other Locust on this folder. The file is let go first.
    fn writing(&self) -> Result<(crate::shared_write::Locked, std::sync::MutexGuard<'static, ()>), String> {
        let here = TASK_FILE_WRITE.lock().unwrap_or_else(|err| err.into_inner());
        let folder = self.file.parent().ok_or("The saved cloud tasks have no folder.")?;
        let others = crate::shared_write::hold(folder, "cloud-tasks")?;
        Ok((others, here))
    }

    fn write(&self, tasks: &[CloudTask]) -> Result<(), String> {
        let start = tasks.len().saturating_sub(KEEP);
        let kept: Vec<Value> = tasks[start..].iter().map(task_to_json).collect();
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string(&kept).map_err(|e| e.to_string())?;
        let staged = self.file.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&staged, body).map_err(|err| err.to_string())?;
        fs::rename(&staged, &self.file).map_err(|err| err.to_string())
    }

    fn replace(&self, task: &CloudTask) -> Result<(), String> {
        let _guard = self.writing()?;
        let mut tasks = self.read_to_change()?;
        for entry in &mut tasks {
            if entry.task_id == task.task_id {
                *entry = task.clone();
            }
        }
        self.write(&tasks)
    }

    fn save(&self, task: &CloudTask) -> Result<(), String> {
        let _guard = self.writing()?;
        let mut tasks = self.read_to_change()?;
        if let Some(entry) = tasks.iter_mut().find(|entry| entry.task_id == task.task_id) {
            *entry = task.clone();
        } else {
            tasks.push(task.clone());
        }
        self.write(&tasks)
    }

    fn find(&self, task_id: &str) -> Option<CloudTask> {
        self.read().into_iter().find(|t| t.task_id == task_id)
    }

    fn desk_rows(&self) -> Result<Vec<CloudTask>,String> {
        let Some(v)=crate::desk_reads::read_json(&self.file)? else{return Ok(vec![]);};
        let rows=v.as_array().ok_or("The saved cloud tasks could not be read.")?;
        if rows.len()>KEEP{return Err("The saved cloud tasks could not be read.".into());}
        let mut ids=std::collections::HashSet::new();
        rows.iter().map(|row|{
            if ["taskId","url","runtime","repo","prompt","folder","createdAt"].iter().any(|key|!row[*key].is_string())
                || !row["status"]["state"].as_str().and_then(CloudState::from_str_opt).is_some() {
                return Err("The saved cloud tasks could not be read.".into());
            }
            let task=task_from_json(row).filter(|t|t.runtime=="codex"&&!t.folder.is_empty()&&!t.created_at.is_empty())
                .ok_or("The saved cloud tasks could not be read.")?;
            if !ids.insert(task.task_id.clone()){return Err("The saved cloud tasks could not be read.".into());}
            Ok(task)
        }).collect()
    }

    /// Read the exact workspace, never case-fold paths from other projects.
    pub(crate) fn desk_list(&self,folder:&Path)->Result<Vec<CloudTask>,String>{
        Ok(self.desk_rows()?.into_iter().filter(|t|Path::new(&t.folder)==folder).collect())
    }
    fn desk_task(&self,folder:&Path,id:&str)->Result<Option<CloudTask>,String>{
        Ok(self.desk_list(folder)?.into_iter().find(|t|t.task_id==id))
    }

    // Explicit read requests only. Scope and record are checked before
    // touching the existing maker runner; no start or land belongs here.
    pub(crate) fn desk_refresh(&self,folder:&Path,id:&str)->Result<Option<CloudTask>,String>{
        let _read=task_read(&self.file,id)?;
        let Some(task)=self.desk_task(folder,id)? else{return Ok(None);};
        let next=self.refresh_task(&task);
        if next!=task {
            let _guard=self.writing()?;
            let mut rows=self.desk_rows()?;
            let Some(row)=rows.iter_mut().find(|t|**t==task) else{return Err("That cloud task changed while it was being read.".into());};
            *row=next.clone();
            self.write(&rows)?;
        }
        if self.desk_task(folder,id)?.as_ref()!=Some(&next){return Err("That cloud task changed while it was being read.".into());}
        Ok(Some(next))
    }
    pub(crate) fn desk_diff(&self,folder:&Path,id:&str)->Result<Option<String>,String>{
        let _read=task_read(&self.file,id)?;
        let Some(task)=self.desk_task(folder,id)? else{return Ok(None);};
        let result=self.diff_task(&task);
        if self.desk_task(folder,id)?.as_ref()!=Some(&task){return Err("That cloud task changed while it was being read.".into());}
        Ok(result)
    }

    pub fn list(&self, folder: Option<&str>) -> Vec<CloudTask> {
        let tasks = self.read();
        match folder {
            None => tasks,
            Some(target) => {
                let want = target.to_ascii_lowercase();
                tasks
                    .into_iter()
                    .filter(|t| t.folder.to_ascii_lowercase() == want)
                    .collect()
            }
        }
    }

    pub(crate) fn desk_repo(&self,folder:&Path)->Result<Option<String>,String>{
        let ran=(self.git)(&["remote","get-url","origin"],folder).map_err(|_|"The project repository could not be read.")?;
        Ok((ran.code==0).then(||crate::cloud_tasks::github_repo_of(&ran.stdout)).flatten())
    }
    pub(crate) fn desk_where(&self,folder:&Path)->Result<FolderOnGitHub,String>{
        let failed=std::cell::Cell::new(false);
        let where_=folder_on_github(folder,&|args,cwd|{
            let ran=(self.git)(args,cwd);
            if ran.is_err(){failed.set(true);}
            ran
        });
        if failed.get(){return Err("The project repository could not be read.".into());}
        Ok(where_)
    }
    pub fn where_folder(&self, folder: &Path) -> FolderOnGitHub {
        folder_on_github(folder, &*self.git)
    }

    pub fn start(&self, input: CloudStartInput) -> CloudStartResult {
        self.start_with_receipt(input, |_, _| {})
    }

    /// A task as the list keeps it, before Codex has named it, and what the cloud will not have of this folder.
    pub(crate) fn new_row(&self, folder: &Path, prompt: &str) -> Result<(CloudTask, Vec<String>), String> {
        let where_gh = folder_on_github(folder, &*self.git);
        let Some(repo) = where_gh.repo else {
            return Err("A cloud task works on a GitHub repository, and this folder has none. Push it to GitHub first, or send it here instead.".into());
        };

        let mut notes = Vec::new();
        if let Some(unpushed) = where_gh.unpushed
            && unpushed > 0
        {
            let branch = where_gh.branch.as_deref().unwrap_or("this branch");
            let (noun, verb, pron) = if unpushed == 1 {
                ("commit", "is", "it")
            } else {
                ("commits", "are", "them")
            };
            notes.push(format!(
                "{unpushed} {noun} on {branch} {verb} not on GitHub, so the cloud works without {pron}."
            ));
        }
        if where_gh.dirty {
            notes.push(
                "Uncommitted changes in this folder stay here: the cloud works from what GitHub has."
                    .into(),
            );
        }

        Ok((CloudTask {
            task_id: String::new(),
            url: String::new(),
            runtime: "codex".into(),
            repo,
            branch: where_gh.branch,
            prompt: prompt.to_owned(),
            folder: folder.to_string_lossy().into_owned(),
            created_at: (self.now)(),
            teammate_id: None,
            status: CloudStatus {
                state: CloudState::Pending,
                title: None,
                added: None,
                removed: None,
                files: None,
            },
            applied_at: None,
        }, notes))
    }

    pub fn start_with_receipt(
        &self,
        input: CloudStartInput,
        on_receipt: impl FnMut(&CloudTask, &[String]),
    ) -> CloudStartResult {
        let policy = crate::org_policy::current();
        // Like Electron's CLOUD_START_CHANNEL, check the model this launch actually uses. The cloud
        // chooses its own model; a picked local model cannot satisfy a restricted model policy.
        if let Some(message) =
            crate::org_policy::unmetered_refusal(Some(&policy), "codex", None, "auto", true, false)
        {
            return CloudStartResult::Err { message, no_environment: None };
        }
        if let Some(store) = &self.store
            && let Some(message) =
                crate::claude_background::launch_spend_refusal(store, &policy, input.teammate_id.as_deref())
        {
            return CloudStartResult::Err { message, no_environment: None };
        }
        if crate::model_lists::free_routes_only_now() {
            return CloudStartResult::Err {
                message: crate::model_lists::FREE_ONLY_REFUSAL.into(),
                no_environment: None,
            };
        }
        let prompt = input.prompt.trim().to_string();
        if prompt.is_empty() {
            return CloudStartResult::Err {
                message: "Say what the cloud task should do.".into(),
                no_environment: None,
            };
        }
        let folder_path = Path::new(&input.folder);
        let (mut task, mut notes) = match self.new_row(folder_path, &prompt) {
            Ok(made) => made,
            Err(message) => return CloudStartResult::Err { message, no_environment: None },
        };
        task.teammate_id = input.teammate_id;
        let Some(cli) = (self.cli)(folder_path) else {
            return CloudStartResult::Err {
                message: "Locust could not check the installed Codex CLI version.".into(),
                no_environment: None,
            };
        };
        match cli {
            CloudCli::Exec => return self.start_exec(task, notes, on_receipt),
            CloudCli::Legacy => {
                let mut args = vec!["cloud", "exec", "--env", &task.repo];
                if let Some(branch) = task.branch.as_deref() {
                    args.extend(["--branch", branch]);
                }
                if task.prompt.starts_with('-') {
                    args.push("--");
                }
                args.push(&task.prompt);
                let ran = match (self.codex)(&args, Path::new(&task.folder)) {
                    Ok(ran) => ran,
                    Err(_) => return uncertain_start(),
                };
                match start_answer(&ran, &task.repo) {
                    StartAnswer::Ok { task_id, url } => {
                        task.task_id = task_id;
                        task.url = url;
                    }
                    StartAnswer::Err(CloudStartProblem::Other { .. })
                        if ran.code <= 0 || ran.code >= 124
                            || (ran.stdout.trim().is_empty() && ran.stderr.trim().is_empty()) =>
                    {
                        return uncertain_start();
                    }
                    StartAnswer::Err(problem) => {
                        let no_environment = match &problem {
                            CloudStartProblem::NoEnvironment { repo } => Some(repo.clone()),
                            CloudStartProblem::Other { .. } => None,
                        };
                        return CloudStartResult::Err {
                            message: refusal_for(&problem),
                            no_environment,
                        };
                    }
                }
            }
        }

        if self.save(&task).is_err() {
            notes.push("Locust could not save this Cloud task to its history.".into());
        }
        CloudStartResult::Ok { task, notes }
    }

    fn start_exec(
        &self,
        mut task: CloudTask,
        mut notes: Vec<String>,
        mut on_receipt: impl FnMut(&CloudTask, &[String]),
    ) -> CloudStartResult {
        task.branch = None;
        notes.push("Codex Cloud chooses the starting branch.".into());
        // Codex treats a bare dash as stdin even after the option terminator.
        let prompt = if task.prompt == "-" { "-\n".into() } else { task.prompt.clone() };
        let folder = PathBuf::from(&task.folder);
        let args = ["exec", "--cloud", "--json", "--", &prompt];
        let mut state = CloudState::Unknown;
        let mut on_line = |line: &str| match cloud_exec_event(line) {
            Some(CloudExecEvent::ThreadStarted(id)) if task.task_id.is_empty() => {
                task.task_id = id;
                if self.save(&task).is_err() {
                    notes.push("Locust could not save this Cloud task to its history.".into());
                }
                on_receipt(&task, &notes);
            }
            Some(CloudExecEvent::Finished) if !task.task_id.is_empty() => state = CloudState::Ready,
            Some(CloudExecEvent::Failed(_)) if !task.task_id.is_empty() => state = CloudState::Failed,
            _ => {}
        };
        let ran = if let Some(run) = &self.exec {
            run(&args, &folder, &mut on_line)
        } else {
            (self.codex)(&args, &folder).map(|ran| {
                ran.stdout.lines().for_each(&mut on_line);
                ran
            })
        };
        let (code, stderr) = ran.map_or((-1, String::new()), |ran| (ran.code, ran.stderr));
        let diagnostic = |message| stderr.lines().any(|line| {
            let line = line.trim();
            line.strip_prefix("Error: ").unwrap_or(line) == message
        });
        let disconnected = diagnostic(CLOUD_STREAM_DISCONNECTED);
        if task.task_id.is_empty() {
            if disconnected {
                return CloudStartResult::Err {
                    message: "The Cloud task may have started and may still be running. Check your Cloud threads in Codex before sending again.".into(),
                    no_environment: None,
                };
            }
            if code != 0 && diagnostic(CLOUD_SIGN_IN) {
                return CloudStartResult::Err { message: CLOUD_SIGN_IN.into(), no_environment: None };
            }
            return uncertain_start();
        }

        task.status.state = state;
        if state == CloudState::Unknown {
            let approval = format!(
                "Cloud thread {} is waiting for approval or user input. Open it in an interactive client to continue.",
                task.task_id
            );
            if stderr.contains(&approval) && !disconnected {
                notes.push(approval);
            } else {
                notes.push(CLOUD_MAY_STILL_BE_RUNNING.into());
            }
        }
        if self.save(&task).is_err() {
            notes.push("Locust could not save the final Cloud task status.".into());
        }
        CloudStartResult::Ok { task, notes }
    }

    pub fn refresh(&self, task_id: &str) -> Option<CloudTask> {
        let _read=task_read(&self.file,task_id).ok()?;
        let task = self.find(task_id)?;
        let next=self.refresh_task(&task);
        if next!=task {let _=self.replace(&next);}
        Some(next)
    }

    fn refresh_task(&self, task:&CloudTask) -> CloudTask {
        if task.applied_at.is_some() || task.is_cloud_thread()
            || !self.supports_legacy_cloud(Path::new(&task.folder))
        {
            return task.clone();
        }
        let Ok(ran) = (self.codex)(&["cloud", "status", &task.task_id], Path::new(&task.folder)) else {
            return task.clone();
        };
        let status = status_answer(&format!("{}\n{}", ran.stdout, ran.stderr));
        if status.state == CloudState::Unknown {
            return task.clone();
        }
        CloudTask { status, ..task.clone() }
    }

    pub fn diff(&self, task_id: &str) -> Option<String> {
        let _read=task_read(&self.file,task_id).ok()?;
        let task = self.find(task_id)?;
        self.diff_task(&task)
    }

    fn diff_task(&self,task:&CloudTask)->Option<String>{
        if task.is_cloud_thread() || !self.supports_legacy_cloud(Path::new(&task.folder)) {
            return None;
        }
        let ran = (self.codex)(&["cloud", "diff", &task.task_id], Path::new(&task.folder)).ok()?;
        let has_diff = ran.stdout.lines().any(|l| l.starts_with("diff --git "));
        if ran.code == 0 && has_diff {
            Some(ran.stdout)
        } else {
            None
        }
    }

    /// The folder's uncommitted changes, whole, to tell whether a failed apply left something there.
    /// Read by git alone: a folder's own settings can name another program to show them.
    fn folder_reading(&self, folder: &Path) -> Option<(String, String)> {
        let status = (self.git)(&["status", "--porcelain"], folder).ok().filter(|ran| ran.code == 0)?;
        let diff = (self.git)(&["diff", "--no-ext-diff", "--no-textconv", "HEAD"], folder).ok().filter(|ran| ran.code == 0)?;
        Some((status.stdout, diff.stdout))
    }

    pub fn apply(&self, task_id: &str) -> CloudApplyResult {
        let Some(task) = self.find(task_id) else {
            return CloudApplyResult::Err {
                message: "That cloud task is not one Locust started.".into(),
            };
        };
        if task.applied_at.is_some() {
            return CloudApplyResult::Err {
                message: "Its change is already in this folder.".into(),
            };
        }
        if task.is_cloud_thread() || !self.supports_legacy_cloud(Path::new(&task.folder)) {
            let message = if task.is_cloud_thread() {
                CLOUD_THREAD_CHANGES
            } else {
                LEGACY_CLOUD_CHANGES
            };
            return CloudApplyResult::Err { message: message.into() };
        }
        let before = self.folder_reading(Path::new(&task.folder));
        let ran = (self.codex)(&["cloud", "apply", task_id], Path::new(&task.folder))
            .unwrap_or_else(|err| Ran::new(1, "", err));
        if ran.code != 0 {
            let combined = format!("{}\n{}", ran.stderr, ran.stdout);
            let said = combined
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !config_warn_re().is_match(line))
                .last()
                .unwrap_or("Codex did not say why");
            let folder = if before.is_some() && before == self.folder_reading(Path::new(&task.folder)) {
                "Nothing in the folder was changed by Locust."
            } else {
                "Part of it may be in the folder: look at the folder's changes before you try again."
            };
            return CloudApplyResult::Err {
                message: format!("The change could not be applied here: {said}. {folder}"),
            };
        }
        let mut status = task.status.clone();
        status.state = CloudState::Applied;
        let next = CloudTask {
            applied_at: Some((self.now)()),
            status,
            ..task
        };
        let _ = self.replace(&next);
        CloudApplyResult::Ok { task: next }
    }
}

fn uncertain_start() -> CloudStartResult {
    CloudStartResult::Err {
        message: CLOUD_START_UNCERTAIN.into(),
        no_environment: None,
    }
}

pub(crate) fn task_to_json(task: &CloudTask) -> Value {
    let mut status = serde_json::Map::new();
    status.insert("state".into(), json!(task.status.state.as_str()));
    if let Some(title) = &task.status.title {
        status.insert("title".into(), json!(title));
    }
    if let Some(added) = task.status.added {
        status.insert("added".into(), json!(added));
    }
    if let Some(removed) = task.status.removed {
        status.insert("removed".into(), json!(removed));
    }
    if let Some(files) = task.status.files {
        status.insert("files".into(), json!(files));
    }

    let mut obj = serde_json::Map::new();
    obj.insert("taskId".into(), json!(task.task_id));
    obj.insert("url".into(), json!(task.url));
    obj.insert("runtime".into(), json!(task.runtime));
    obj.insert("repo".into(), json!(task.repo));
    if let Some(branch) = &task.branch {
        obj.insert("branch".into(), json!(branch));
    }
    obj.insert("prompt".into(), json!(task.prompt));
    obj.insert("folder".into(), json!(task.folder));
    obj.insert("createdAt".into(), json!(task.created_at));
    if let Some(tm) = &task.teammate_id {
        obj.insert("teammateId".into(), json!(tm));
    }
    obj.insert("status".into(), Value::Object(status));
    if let Some(applied_at) = &task.applied_at {
        obj.insert("appliedAt".into(), json!(applied_at));
    }
    Value::Object(obj)
}

fn task_from_json(value: &Value) -> Option<CloudTask> {
    let obj = value.as_object()?;
    let task_id = obj.get("taskId")?.as_str()?;
    if !valid_task_id_re().is_match(task_id) && !is_cloud_thread(task_id) {
        return None;
    }
    let status_obj = obj.get("status").and_then(Value::as_object);
    let state = status_obj
        .and_then(|s| s.get("state"))
        .and_then(Value::as_str)
        .and_then(CloudState::from_str_opt)
        .unwrap_or(CloudState::Unknown);
    let status = CloudStatus {
        state,
        title: status_obj
            .and_then(|s| s.get("title"))
            .and_then(Value::as_str)
            .map(str::to_string),
        added: status_obj.and_then(|s| s.get("added")).and_then(Value::as_u64),
        removed: status_obj
            .and_then(|s| s.get("removed"))
            .and_then(Value::as_u64),
        files: status_obj.and_then(|s| s.get("files")).and_then(Value::as_u64),
    };
    Some(CloudTask {
        task_id: task_id.to_string(),
        url: obj
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        runtime: obj
            .get("runtime")
            .and_then(Value::as_str)
            .unwrap_or("codex")
            .to_string(),
        repo: obj
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        branch: obj
            .get("branch")
            .and_then(Value::as_str)
            .map(str::to_string),
        prompt: obj
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        folder: obj
            .get("folder")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        created_at: obj
            .get("createdAt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teammate_id: obj
            .get("teammateId")
            .and_then(Value::as_str)
            .map(str::to_string),
        status,
        applied_at: obj
            .get("appliedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

#[cfg(test)]
#[path = "cloud_task_service_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cloud_task_service_policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
#[path = "cloud_task_launch_guard_tests.rs"]
mod launch_guard_tests;

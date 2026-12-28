//! A GitHub cloud-computer provider, with no application caller and no live transports here.
//! The GitHub CLI and git are explicit ports. Only Locust operations can request a login
//! shell. Agent launch goes through the guarded plain-shell builders in `lines`.

mod lines;
mod reconcile;
#[cfg(unix)]
pub mod transport;
#[cfg(unix)]
pub mod runner;

pub use lines::{
    AGENT_GUARD, CLOUD_OPENCODE, CLOUD_TOOLS, agent_line, bring_steps, carry_script,
    change_files_of, change_line, env_assignment, needs_codespace_permission,
    open_code_install_line, own_line, pull_request_steps, shell_word,
};

use crate::cloud_turns::{
    AgentInstalled, CarriedFile, CloudAgent, CloudChange, CloudChangeFile, CloudComputerError,
    CloudComputers, Codespace, OpenedPullRequest, PullRequestTarget, PushedBranch, SettleTarget,
    cloud_task_dir, safe_branch_name,
};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_BUNDLE_BYTES: usize = 100 * 1024 * 1024;
pub(crate) const MAX_CARRY_BYTES: usize = 50 * 1024 * 1024;
pub(crate) const MISSING_PERMISSION: &str = "GitHub has not let Locust make codespaces yet. Allow it once in your browser, then send again.";

pub struct GhRequest<'a> {
    pub args: &'a [String],
    pub input: Option<&'a [u8]>,
    pub timeout: Duration,
}

pub struct GitRequest<'a> {
    pub args: &'a [String],
    pub folder: &'a Path,
    pub env: &'a [(&'static str, &'a Path)],
}

/// Do not derive Debug: a transport reply can contain a credential in its own words.
/// Only typed, validated answers and safe refusal strings leave the provider.
pub struct CommandAnswer {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl CommandAnswer {
    fn stdout(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    fn says(&self, predicate: impl Fn(&str) -> bool) -> bool {
        predicate(&self.stdout()) || predicate(&String::from_utf8_lossy(&self.stderr))
    }
}

pub type GhRun<'a> = dyn Fn(GhRequest<'_>) -> CommandAnswer + Send + Sync + 'a;
pub type GitRun<'a> = dyn Fn(GitRequest<'_>) -> CommandAnswer + Send + Sync + 'a;

pub struct CloudComputerHost<'a> {
    gh: &'a GhRun<'a>,
    git: &'a GitRun<'a>,
    receipts: Mutex<BTreeMap<String, String>>,
    receipt_file: Option<receipts::ReceiptFile>,
    receipt_cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl<'a> CloudComputerHost<'a> {
    /// In-memory constructor for transport seams. Application wiring must use
    /// open_receipts, not infer ownership from a user-editable display name.
    pub fn new(
        gh: &'a GhRun<'a>,
        git: &'a GitRun<'a>,
        receipts: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        Self {
            gh,
            git,
            receipt_file: None,
            receipt_cancelled: &|| false,
            receipts: Mutex::new(
                receipts
                    .into_iter()
                    .filter(|(name, repo)| valid_name(name) && valid_repo(repo))
                    .map(|(name, repo)| (name, repo.to_ascii_lowercase()))
                    .collect(),
            ),
        }
    }

    /// Read local ownership, or seed it once from Electron's read-only cloud-turns.json.
    /// Does not call either transport. Use a receipt path in Native's own data folder.
    pub fn open_receipts(
        gh: &'a GhRun<'a>,
        git: &'a GitRun<'a>,
        local: &Path,
        electron: &Path,
    ) -> Result<Self, String> {
        let (receipt_file, owned) = receipts::ReceiptFile::open(local, electron)?;
        let mut host = Self::new(gh, git, owned);
        host.receipt_file = Some(receipt_file);
        Ok(host)
    }

    pub(crate) fn with_receipt_cancellation(mut self, cancelled: &'a (dyn Fn() -> bool + Sync)) -> Self {
        self.receipt_cancelled = cancelled;
        self
    }

    /// Only provider-owned machine names and repository identities, not CLI output.
    pub fn creation_receipts(&self) -> BTreeMap<String, String> {
        self.receipts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn reload_receipts(&self) -> Result<(), String> {
        if let Some(file) = &self.receipt_file {
            let (owned, _, _) = file.read().map_err(|_| reconcile::UNCLEAR.to_owned())?;
            *self.receipts.lock().unwrap_or_else(|e| e.into_inner()) = owned;
        }
        Ok(())
    }

    pub(crate) fn require_owned(&self, name: &str, repo: Option<&str>) -> Result<(), String> {
        if valid_name(name)
            && self
                .receipts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(name)
                .is_some_and(|held| repo.is_none_or(|wanted| held.eq_ignore_ascii_case(wanted)))
        {
            Ok(())
        } else {
            Err("That is not a cloud computer Locust made for this repository.".into())
        }
    }

    fn gh(&self, args: Vec<String>, input: Option<&[u8]>, seconds: u64) -> CommandAnswer {
        (self.gh)(GhRequest {
            args: &args,
            input,
            timeout: Duration::from_secs(seconds),
        })
    }

    fn there(
        &self,
        name: &str,
        line: String,
        input: Option<&[u8]>,
        seconds: u64,
    ) -> Result<CommandAnswer, String> {
        self.require_owned(name, None)?;
        Ok(self.gh(
            vec![
                "codespace".into(),
                "ssh".into(),
                "-c".into(),
                name.into(),
                "--".into(),
                line,
            ],
            input,
            seconds,
        ))
    }

    fn listed(&self, repo: Option<&str>) -> Result<Vec<Codespace>, CloudComputerError> {
        let mut args = words(&["codespace", "list"]);
        if let Some(repo) = repo {
            check_repo(repo).map_err(CloudComputerError::Other)?;
            args.extend(words(&["--repo", repo]));
        }
        args.extend(words(&[
            "--json",
            "name,displayName,state,repository,lastUsedAt",
            "--limit",
            "100",
        ]));
        let answer = self.gh(args, None, 30);
        if answer.code != 0 {
            return Err(refusal(&answer, "GitHub did not list your codespaces"));
        }
        let out = answer.stdout();
        if out.trim().is_empty() && self.receipt_file.is_none() {
            return Ok(Vec::new());
        }
        let value: serde_json::Value = serde_json::from_str(&out).map_err(|_| {
            CloudComputerError::Other(
                "GitHub did not list your codespaces: The reply was not readable.".into(),
            )
        })?;
        let snapshot = if let Some(file) = &self.receipt_file {
            let items = value.as_array().ok_or_else(|| {
                CloudComputerError::Other(
                    "GitHub did not list your codespaces: The reply was not readable.".into(),
                )
            })?;
            // Take ownership and pending markers from the same atomic file read
            // after GitHub lists; a receipt may have published during the call.
            if items.is_empty() {
                None
            } else {
                let snapshot = file
                    .list_receipts(repo)
                    .map_err(|_| CloudComputerError::Other(reconcile::UNCLEAR.into()))?;
                *self.receipts.lock().unwrap_or_else(|e| e.into_inner()) = snapshot.0.clone();
                Some(snapshot)
            }
        } else {
            None
        };
        let owns = |name: &str, repo: &str| {
            snapshot.as_ref().map_or_else(
                || self.require_owned(name, Some(repo)).is_ok(),
                |(owned, _)| {
                    valid_name(name)
                        && owned
                            .get(name)
                            .is_some_and(|known| known.eq_ignore_ascii_case(repo))
                },
            )
        };
        if let Some((_, false)) = &snapshot
            && let Some(repo) = repo
            && value.as_array().into_iter().flatten().any(|item| {
                item["repository"]
                    .as_str()
                    .is_some_and(|held| held.eq_ignore_ascii_case(repo))
                    && item["displayName"].as_str() == Some(&cloud_display_name(repo))
                    && item["name"].as_str().is_none_or(|name| !owns(name, repo))
            })
        {
            // An unknown matching name may only be ignored while the same
            // snapshot shows an in-flight claim. Never adopt the unknown row.
            return Err(CloudComputerError::Other(
                "GitHub lists an existing Locust cloud computer without a confirmed receipt. No new computer was started.".into()
            ));
        }
        Ok(value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let name = item["name"].as_str()?;
                let repository = item["repository"].as_str()?;
                let display_name = item["displayName"].as_str()?;
                let state = item["state"].as_str().unwrap_or("other");
                if !valid_repo(repository)
                    || display_name != cloud_display_name(repository)
                    || repo.is_some_and(|repo| !repository.eq_ignore_ascii_case(repo))
                    || !owns(name, repository)
                {
                    return None;
                }
                Some(Codespace {
                    name: name.into(),
                    display_name: display_name.into(),
                    repository: repository.into(),
                    state: safe_state(state).into(),
                    last_used_at: item["lastUsedAt"]
                        .as_str()
                        .filter(|time| chrono::DateTime::parse_from_rfc3339(time).is_ok())
                        .map(str::to_owned),
                })
            })
            .collect())
    }

    pub fn list(&self) -> Result<Vec<Codespace>, CloudComputerError> {
        self.listed(None)
    }

    pub fn stop(&self, name: &str) -> Result<(), String> {
        self.require_owned(name, None)?;
        checked(
            self.gh(words(&["codespace", "stop", "-c", name]), None, 120),
            "Your cloud computer did not stop",
        )?;
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        let durable = if let Some(file) = &self.receipt_file {
            let (owned, _, _) = file.read().map_err(|_| reconcile::REMOVE_UNCLEAR)?;
            let Some(repo) = owned.get(name).cloned() else {
                self.reload_receipts()?;
                self.require_owned(name, None)?;
                return Err(reconcile::REMOVE_UNCLEAR.into());
            };
            let operation = file.operation_until_cancelled(&repo, self.receipt_cancelled)?;
            let (owned, _, accounts) = file.read().map_err(|_| reconcile::REMOVE_UNCLEAR)?;
            if owned.get(name) != Some(&repo) {
                return Err(reconcile::REMOVE_UNCLEAR.into());
            }
            Some((file, operation, repo, accounts.get(name).copied()))
        } else {
            self.require_owned(name, None)?;
            None
        };
        let delete = || {
            checked(
                self.gh(
                    words(&["codespace", "delete", "-c", name, "--force"]),
                    None,
                    120,
                ),
                "Your cloud computer was not deleted",
            )
        };
        if let Some((file, _operation, repo, previous)) = durable {
            let mut expected = previous;
            match self.named_status(name, &repo, previous) {
                reconcile::Named::Gone => {}
                reconcile::Named::Present(account) => {
                    if previous.is_none() {
                        let mut held = file.update_to_publish()?;
                        if held.owned.get(name) != Some(&repo) || held.accounts.contains_key(name) {
                            return Err(reconcile::REMOVE_UNCLEAR.into());
                        }
                        held.accounts.insert(name.into(), account);
                        held.save()?;
                        expected = Some(account);
                    }
                    if let Err(reason) = delete() {
                        if !matches!(
                            self.named_status(name, &repo, Some(account)),
                            reconcile::Named::Gone
                        ) {
                            return Err(reason);
                        }
                    } else if self.signed_cloud_account() != Some(account) {
                        return Err(reconcile::REMOVE_UNCLEAR.into());
                    }
                }
                reconcile::Named::Unclear => return Err(reconcile::REMOVE_UNCLEAR.into()),
            }
            let mut held = file.update_to_publish()?;
            if held.owned.get(name) != Some(&repo) || held.accounts.get(name).copied() != expected {
                return Err(reconcile::REMOVE_UNCLEAR.into());
            }
            held.owned.remove(name);
            held.accounts.remove(name);
            held.save()?;
            *self.receipts.lock().unwrap_or_else(|e| e.into_inner()) = held.owned.clone();
            return Ok(());
        }
        delete()?;
        self.receipts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(name);
        Ok(())
    }

    /// Only a trusted host should supply the start port. In particular, it must not
    /// return raw stdout/stderr as an error. Electron: cloud-computer.ts:485–499.
    pub fn serve<T>(
        &self,
        name: &str,
        task_id: &str,
        port: u16,
        args: &[String],
        env: &[(String, String)],
        start: impl FnOnce(&[String]) -> Option<T>,
    ) -> Result<T, String> {
        self.require_owned(name, None)?;
        let args = lines::cloud_serve_args(name, &cloud_task_dir(task_id)?, port, args, env)?;
        start(&args).ok_or_else(|| "The cloud computer did not start OpenCode.".into())
    }

    pub fn when_ready_with(
        &self,
        name: &str,
        elapsed: impl Fn() -> Duration,
        sleep: impl Fn(Duration),
    ) -> Result<(), String> {
        loop {
            let answer = self.there(name, READY_LINE.into(), None, 300)?;
            if answer.code == 0
                && answer
                    .stdout()
                    .to_ascii_lowercase()
                    .contains("finished configuring codespace")
            {
                return Ok(());
            }
            if answer.code != 0 && answer.says(needs_codespace_permission) {
                return Err(MISSING_PERMISSION.into());
            }
            if elapsed() >= Duration::from_secs(360) {
                return Err(
                    "Your cloud computer did not finish setting itself up. Try again in a minute."
                        .into(),
                );
            }
            sleep(Duration::from_secs(5));
        }
    }

    fn git(
        &self,
        folder: &Path,
        args: Vec<String>,
        env: &[(&'static str, &Path)],
    ) -> CommandAnswer {
        (self.git)(GitRequest {
            args: &args,
            folder,
            env,
        })
    }

    fn bring_bundle(&self, folder: &Path, task: &str) -> Result<(String, Vec<u8>), String> {
        let scratch = ScratchIndex::new()?;
        let index = scratch.0.join("index");
        let env = [("GIT_INDEX_FILE", index.as_path())];
        let reference = format!("refs/locust/{task}");
        let error = "This folder could not be sent.";
        let step = |args: &[&str], env: &[(&'static str, &Path)]| {
            let answer = self.git(folder, words(args), env);
            if answer.code != 0 {
                Err(explained_refusal(
                    &answer,
                    "This folder could not be sent",
                    false,
                ))
            } else {
                Ok(answer)
            }
        };
        step(&["read-tree", "HEAD"], &env)?;
        step(&["add", "-A"], &env)?;
        let tree = step(&["write-tree"], &env)?.stdout().trim().to_owned();
        if !commit_id(&tree) {
            return Err(error.into());
        }
        let base = step(
            &[
                "-c",
                "user.name=Locust",
                "-c",
                "user.email=cloud@locust.invalid",
                "commit-tree",
                &tree,
                "-p",
                "HEAD",
                "-m",
                "This folder as it was when the cloud turn began",
            ],
            &[],
        )?
        .stdout()
        .trim()
        .to_owned();
        if !commit_id(&base) {
            return Err(error.into());
        }
        // Electron's temporary ref (cloud-computer.ts:805–808) needs a
        // crash-safe owner. Lock the common directory so linked worktrees
        // cannot reclaim one another's live bundle. The OS releases on exit.
        let common = step(
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            &[],
        )?;
        let common = common.stdout();
        let common = Path::new(common.trim_end_matches(['\r', '\n']));
        if !common.is_absolute() {
            return Err(error.into());
        }
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(common.join("locust-cloud-bundle.lock"))
            .map_err(|_| error.to_owned())?;
        lock.try_lock()
            .map_err(|_| "Another cloud send is preparing this repository.".to_owned())?;
        let _lock = crate::shared_write::Locked::new(lock);
        const CLAIM: &str = "Locust cloud bundle: temporary ref";
        let found = self.git(
            folder,
            words(&["rev-parse", "--verify", "--quiet", &reference]),
            &[],
        );
        match found.code {
            0 => {
                let previous = found.stdout();
                let previous = previous.trim();
                let subject = step(
                    &["reflog", "show", "-1", "--format=%H%x09%gs", &reference],
                    &[],
                )?;
                // No marker on pre-188 refs: leave them alone rather than
                // guessing from the task name, commit author, or object ID.
                if self
                    .git(folder, words(&["symbolic-ref", "--quiet", &reference]), &[])
                    .code
                    != 1
                    || !commit_id(previous)
                    || subject.stdout().trim_end() != format!("{previous}\t{CLAIM}")
                {
                    return Err("This folder could not be sent: its cloud bundle ref already exists and was not marked as temporary by Locust.".into());
                }
                step(
                    &["update-ref", "--no-deref", "-d", &reference, previous],
                    &[],
                )?;
            }
            1 => {}
            _ => return Err(error.into()),
        }
        step(
            &[
                "update-ref",
                "--no-deref",
                "--create-reflog",
                "-m",
                CLAIM,
                &reference,
                &base,
                "0000000000000000000000000000000000000000",
            ],
            &[],
        )?;
        const TOO_BIG: &str = "This folder is too big to send in one go: more than 100 MB that GitHub does not have yet.";
        let bundle = self.git(
            folder,
            words(&[
                "bundle",
                "create",
                "-",
                &reference,
                "--not",
                "--remotes=origin",
            ]),
            &[],
        );
        let removed = step(&["update-ref", "--no-deref", "-d", &reference, &base], &[]);
        // `runner::once` stops an answer past its limit with 125, and hands none of it over.
        if bundle.code == 125 {
            return Err(TOO_BIG.into());
        }
        if bundle.code != 0 {
            return Err(explained_refusal(&bundle, "This folder could not be sent", false));
        }
        let bytes = bundle.stdout;
        removed?;
        if bytes.len() > MAX_BUNDLE_BYTES {
            return Err(TOO_BIG.into());
        }
        Ok((base, bytes))
    }
}

const READY_LINE: &str =
    "tail -n 1 /workspaces/.codespaces/.persistedshare/creation.log 2>/dev/null || true";

impl CloudComputers for CloudComputerHost<'_> {
    fn find(&self, repo: &str) -> Result<Option<Codespace>, CloudComputerError> {
        let Some(file) = &self.receipt_file else {
            return Ok(self.listed(Some(repo))?.into_iter().next());
        };
        let (at_start, _, accounts_at_start) = file
            .read()
            .map_err(|_| CloudComputerError::Other(reconcile::UNCLEAR.into()))?;
        let found = self.listed(Some(repo))?.into_iter().next();
        if let Some(space) = &found {
            let (owned, _, accounts) = file
                .read()
                .map_err(|_| CloudComputerError::Other(reconcile::UNCLEAR.into()))?;
            if !owned
                .get(&space.name)
                .is_some_and(|held| held.eq_ignore_ascii_case(repo))
            {
                return Err(CloudComputerError::Other(reconcile::UNCLEAR.into()));
            }
            // gh codespace list without --org returns the authenticated
            // user's own Codespaces (cli/cli pkg/cmd/codespace/list.go:25–44,
            // 77–87). Exact locally recorded name+repo needs no extra /user
            // call on this read. Clears and deletes still prove the account.
            //
            // Old Electron/native receipts can be bound once, but only
            // after a positive exact named lookup verifies their owner.
            if !accounts.contains_key(&space.name)
                && let reconcile::Named::Present(account) =
                    self.named_status(&space.name, repo, None)
                && let Some(_operation) = file.operation_if_free(repo)
                && let Ok(mut update) = file.update()
            {
                if update
                    .owned
                    .get(&space.name)
                    .is_some_and(|held| held.eq_ignore_ascii_case(repo))
                    && !update.accounts.contains_key(&space.name)
                {
                    update.accounts.insert(space.name.clone(), account);
                    update.save().map_err(CloudComputerError::Other)?;
                }
            }
            return Ok(found);
        }

        // A mere list miss is not permission to buy. Clear only an
        // account-bound finding for the exact recorded name, not the list.
        if !at_start
            .values()
            .any(|held| held.eq_ignore_ascii_case(repo))
        {
            return Ok(None);
        }
        // This branch may change the receipts. Wait only now, then read
        // the current receipt and prove absence while no matching mutation
        // (paid create or delete) can proceed.
        let _operation = file.operation_until_cancelled(repo, self.receipt_cancelled).map_err(CloudComputerError::Other)?;
        let (owned, _, accounts) = file
            .read()
            .map_err(|_| CloudComputerError::Other(reconcile::UNCLEAR.into()))?;
        let stale: Vec<_> = owned
            .iter()
            .filter(|(_, held)| held.eq_ignore_ascii_case(repo))
            .collect();
        if stale.iter().any(|(name, held)| {
            at_start.get(*name) != Some(*held)
                || accounts_at_start.get(*name) != accounts.get(*name)
        }) {
            // A different receipt (or newly bound account) was published
            // while the list was in flight. This miss cannot dispose of it.
            return Err(CloudComputerError::Other(reconcile::UNCLEAR.into()));
        }
        if stale.is_empty() {
            return Err(CloudComputerError::Other(reconcile::CLEARED.into()));
        }
        let mut gone = Vec::new();
        for (name, held) in stale {
            let account = accounts.get(name).copied();
            match self.named_status(name, held, account) {
                reconcile::Named::Gone => gone.push((name, held, account)),
                reconcile::Named::Present(_) | reconcile::Named::Unclear => {
                    return Err(CloudComputerError::Other(
                        if account.is_none() {
                            reconcile::UNBOUND
                        } else {
                            reconcile::UNCLEAR
                        }
                        .into(),
                    ));
                }
            }
        }
        let mut update = file.update_wait().map_err(CloudComputerError::Other)?;
        for (name, held, account) in &gone {
            if let Some(current) = update.owned.get(*name)
                && (current != *held || update.accounts.get(*name).copied() != *account)
            {
                return Err(CloudComputerError::Other(reconcile::UNCLEAR.into()));
            }
        }
        let mut changed = false;
        for (name, _, _) in gone {
            changed |= update.owned.remove(name).is_some();
            update.accounts.remove(name);
        }
        if changed {
            update.save().map_err(CloudComputerError::Other)?;
        }
        *self.receipts.lock().unwrap_or_else(|e| e.into_inner()) = update.owned.clone();
        // Even a confirmed stale result never buys a replacement as part of
        // this same press. The next paid Set up press is a distinct request.
        Err(CloudComputerError::Other(reconcile::CLEARED.into()))
    }

    fn make(&self, repo: &str, branch: Option<&str>) -> Result<String, CloudComputerError> {
        check_repo(repo).map_err(CloudComputerError::Other)?;
        let mut args = words(&["codespace", "create", "--repo", repo]);
        if let Some(branch) = branch {
            check_branch(branch).map_err(CloudComputerError::Other)?;
            args.extend(words(&["--branch", branch]));
        }
        args.extend(words(&[
            "--machine",
            "basicLinux32gb",
            "--idle-timeout",
            "10m",
            "--retention-period",
            "168h",
            "--display-name",
            &cloud_display_name(repo),
            "--default-permissions",
        ]));
        let durable = if let Some(file) = &self.receipt_file {
            let operation = file.operation_until_cancelled(repo, self.receipt_cancelled).map_err(CloudComputerError::Other)?;
            self.reload_receipts().map_err(CloudComputerError::Other)?;
            if let Some(existing) = self.listed(Some(repo))?.into_iter().next() {
                return Ok(existing.name);
            }
            {
                let mut held = file
                    .update_to_publish()
                    .map_err(CloudComputerError::Other)?;
                if held.pending(repo) {
                    return Err(CloudComputerError::Other(receipts::PENDING.into()));
                }
                if held
                    .owned
                    .values()
                    .any(|known| known.eq_ignore_ascii_case(repo))
                {
                    // A list miss cannot authorize a second purchase.
                    return Err(CloudComputerError::Other(
                        "Locust has a receipt for this repository’s cloud computer, but GitHub did not list it. No new computer was started.".into(),
                    ));
                }
                held.claim(repo).map_err(CloudComputerError::Other)?;
            }
            Some((file, operation))
        } else {
            None
        };
        let account_before = durable.as_ref().and_then(|_| self.signed_cloud_account());
        let answer = self.gh(args, None, 300);
        let out = answer.stdout();
        // gh create prints a machine identifier of its own. Account/provider tokens
        // and arbitrary diagnostic sentences are not machine identifiers.
        let name = out.lines().map(str::trim).find(|name| valid_name(name));
        let Some(name) = name.filter(|_| answer.code == 0) else {
            // GitHub's own "no", or a program that never ran, made nothing: this repository may try again. Anything
            // else (no answer, a dropped line, GitHub's own trouble) may have made one, and stays marked.
            if let Some((file, _)) = &durable
                && (matches!(answer.code, 126 | 127) || (answer.code == 1 && refused_by_github(&answer)))
            {
                let _ = file.update_to_publish().and_then(|mut held| held.complete(repo));
            }
            return Err(refusal(&answer, "GitHub did not make the cloud computer"));
        };
        if let Some((file, _operation)) = durable {
            let confirmed =
                account_before.and_then(|owner| match self.named_status(name, repo, Some(owner)) {
                    reconcile::Named::Present(confirmed) => Some(confirmed),
                    _ => None,
                });
            // Merge only our receipt and marker into the newest snapshot.
            let mut held = file
                .update_to_publish()
                .map_err(CloudComputerError::Other)?;
            if held.owned.contains_key(name) {
                return Err(CloudComputerError::Other(
                    "GitHub did not make the cloud computer: The name is already in use.".into(),
                ));
            }
            held.owned.insert(name.into(), repo.to_ascii_lowercase());
            if let Some(account) = confirmed {
                held.accounts.insert(name.into(), account);
            }
            held.complete(repo).map_err(CloudComputerError::Other)?;
            *self.receipts.lock().unwrap_or_else(|e| e.into_inner()) = held.owned.clone();
        } else {
            let mut receipts = self.receipts.lock().unwrap_or_else(|e| e.into_inner());
            if receipts
                .get(name)
                .is_some_and(|old| !old.eq_ignore_ascii_case(repo))
            {
                return Err(CloudComputerError::Other(
                    "GitHub did not make the cloud computer: The name is already in use.".into(),
                ));
            }
            receipts.insert(name.into(), repo.to_ascii_lowercase());
        }
        Ok(name.into())
    }

    fn when_ready(&self, name: &str) -> Result<(), String> {
        let started = Instant::now();
        self.when_ready_with(name, || started.elapsed(), std::thread::sleep)
    }

    fn ensure_open_code(&self, name: &str, version: &str) -> Result<String, String> {
        let what = "OpenCode could not be installed on your cloud computer";
        let answer = checked(
            self.there(name, guarded_open_code_install_line(version)?, None, 300)?,
            what,
        )?;
        if last_line(&answer.stdout()) == version {
            Ok(version.into())
        } else {
            Err(generic(what))
        }
    }

    fn ensure_agent(
        &self,
        name: &str,
        agent: CloudAgent,
        version: &str,
    ) -> Result<AgentInstalled, String> {
        let what = format!(
            "{} could not be installed on your cloud computer",
            agent.display_name()
        );
        let answer = checked(
            self.there(name, agent_install_line(agent, version)?, None, 480)?,
            &what,
        )?;
        let out = answer.stdout();
        let (reply, home) = out
            .rsplit_once("\nLOCUST_HOME=")
            .ok_or_else(|| generic(&what))?;
        let home = home.trim();
        // Restrict the remote path to the shape of a home directory, not free-form
        // diagnostics that an arbitrary reply could turn into a command.
        if !home.starts_with('/')
            || !home.bytes().all(path_byte)
            || !last_line(reply)
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .any(|v| v == version)
        {
            return Err(generic(&what));
        }
        Ok(AgentInstalled {
            version: version.into(),
            bin: format!(
                "{}/.locust/npm/bin/{}",
                home.trim_end_matches('/'),
                agent.as_str()
            ),
        })
    }

    fn agent_signed_in(&self, name: &str, agent: CloudAgent) -> Result<bool, String> {
        let what = format!(
            "Your cloud computer did not say whether {} is signed in",
            agent.display_name()
        );
        let answer = checked(self.there(name, agent_status_line(agent), None, 60)?, &what)?;
        let out = answer.stdout();
        let (said, status) = out
            .rsplit_once("\nLOCUST_STATUS=")
            .ok_or_else(|| generic(&what))?;
        let status = status.trim().parse::<u32>().map_err(|_| generic(&what))?;
        Ok(match agent {
            CloudAgent::Claude => {
                status == 0
                    && serde_json::from_str::<serde_json::Value>(said)
                        .ok()
                        .and_then(|doc| doc["loggedIn"].as_bool())
                        == Some(true)
            }
            CloudAgent::Codex => {
                status == 0
                    && answer.says(|words| words.to_ascii_lowercase().contains("logged in"))
                    && !answer.says(|words| words.to_ascii_lowercase().contains("not logged in"))
            }
        })
    }

    fn bring(
        &self,
        name: &str,
        repo: &str,
        folder: &Path,
        task_id: &str,
    ) -> Result<String, String> {
        self.require_owned(name, Some(repo))?;
        cloud_task_dir(task_id)?;
        let repo_dir = cloud_repo_dir(repo)?;
        let (base, bundle) = self.bring_bundle(folder, task_id)?;
        let line = own_line(&bring_steps(&repo_dir, task_id, &base)?)?;
        checked(
            self.there(name, line, Some(&bundle), 300)?,
            "This folder could not be set up on your cloud computer",
        )?;
        Ok(base)
    }

    fn counts(
        &self,
        name: &str,
        task_id: &str,
        base: &str,
    ) -> Result<Vec<CloudChangeFile>, String> {
        let answer = checked(
            self.there(name, change_line(task_id, base, false)?, None, 120)?,
            "The change could not be read",
        )?;
        Ok(change_files_of(&answer.stdout()))
    }

    fn change(&self, name: &str, task_id: &str, base: &str) -> Result<CloudChange, String> {
        let files = self.counts(name, task_id, base)?;
        let answer = checked(
            self.there(name, change_line(task_id, base, true)?, None, 120)?,
            "The change could not be read",
        )?;
        Ok(CloudChange { patch: answer.stdout, files })
    }

    fn settle(&self, name: &str, task_id: &str, target: SettleTarget) -> Result<String, String> {
        let what = "Your cloud computer could not mark the change as brought home";
        let input = match target {
            SettleTarget::Here => {
                b"The change so far, applied to the folder on your computer by Locust\n".as_slice()
            }
            SettleTarget::PullRequest => {
                b"The change so far, sent to a pull request on GitHub by Locust\n".as_slice()
            }
        };
        let answer = checked(
            self.there(name, settle_line(task_id)?, Some(input), 60)?,
            what,
        )?;
        let out = answer.stdout();
        let head = last_line(&out);
        if commit_id(head) {
            Ok(head.into())
        } else {
            Err(generic(what))
        }
    }

    fn discard(&self, name: &str, task_id: &str, base: &str) -> Result<(), String> {
        checked(
            self.there(name, discard_line(task_id, base)?, None, 60)?,
            "The change could not be put back",
        )?;
        Ok(())
    }

    fn carry(&self, name: &str, task_id: &str, files: &[CarriedFile]) -> Result<(), String> {
        if files.is_empty() {
            return Ok(());
        }
        if files
            .iter()
            .fold(0usize, |sum, file| sum.saturating_add(file.bytes.len()))
            > MAX_CARRY_BYTES
        {
            return Err("The files this message attached come to more than 50 MB, too much to send to your cloud computer.".into());
        }
        let what = "The files this message attached could not be sent to your cloud computer";
        let script = carry_script(files)?;
        let answer = checked(
            self.there(name, carry_line(task_id)?, Some(script.as_bytes()), 300)?,
            what,
        )?;
        if answer
            .stdout()
            .lines()
            .any(|line| line.trim() == "LOCUST_CARRIED")
        {
            Ok(())
        } else {
            Err(generic(what))
        }
    }

    fn push_change(
        &self,
        name: &str,
        repo: &str,
        task_id: &str,
        base: &str,
        target: &PullRequestTarget,
        message: &str,
    ) -> Result<PushedBranch, String> {
        self.require_owned(name, Some(repo))?;
        let line = own_line(&pull_request_steps(
            &cloud_repo_dir(repo)?,
            task_id,
            base,
            target,
        )?)?;
        let mut bytes = message.as_bytes().to_vec();
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        let answer = self.there(name, line, Some(&bytes), 300)?;
        let out = answer.stdout();
        let said = |key: &str| -> Option<&str> {
            out.lines()
                .find_map(|l| l.strip_prefix(key))
                .map(str::trim)
                .filter(|name| safe_branch_name(name))
        };
        if let Some((branch, into)) = said("LOCUST_BRANCH=")
            .zip(said("LOCUST_INTO="))
            .filter(|_| answer.code == 0)
        {
            return Ok(PushedBranch {
                branch: branch.into(),
                into: into.into(),
            });
        }
        if answer.says(|said| {
            [
                "patch does not apply",
                "patch failed",
                "with conflicts",
                "does not exist in index",
                "already exists in index",
                "already exists in working directory",
            ]
            .iter()
            .any(|needle| said.to_ascii_lowercase().contains(needle))
        }) {
            return Err("The change builds on edits in this folder that GitHub does not have, so it cannot go to GitHub on its own. Apply it here instead, then commit and push.".into());
        }
        Err(error_text(refusal(
            &answer,
            "The change could not be pushed to GitHub",
        )))
    }

    fn open_pull_request(
        &self,
        repo: &str,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<OpenedPullRequest, String> {
        check_repo(repo)?;
        check_branch(head)?;
        check_branch(base)?;
        let mut args = words(&["pr", "create", "--repo", repo]);
        args.extend([
            format!("--head={head}"),
            format!("--base={base}"),
            format!("--title={title}"),
            format!("--body={body}"),
        ]);
        let what = "GitHub did not open the pull request";
        let answer = checked_elsewhere(self.gh(args, None, 60), what)?;
        let prefix = format!("https://github.com/{repo}/pull/");
        answer
            .stdout()
            .split_whitespace()
            .find_map(|url| {
                let (root, digits) = url.rsplit_once("/pull/")?;
                if !(format!("{root}/pull/").eq_ignore_ascii_case(&prefix)
                    && digits.bytes().all(|b| b.is_ascii_digit()))
                {
                    return None;
                }
                Some(OpenedPullRequest {
                    number: digits.parse().ok()?,
                    url: url.into(),
                })
            })
            .ok_or_else(|| generic(what))
    }

    fn pull_request_open(&self, repo: &str, number: u64) -> Result<bool, String> {
        check_repo(repo)?;
        let answer = checked_elsewhere(
            self.gh(
                words(&[
                    "pr",
                    "view",
                    &number.to_string(),
                    "--repo",
                    repo,
                    "--json",
                    "state",
                ]),
                None,
                30,
            ),
            "GitHub did not say whether the pull request is open",
        )?;
        Ok(serde_json::from_slice::<serde_json::Value>(&answer.stdout)
            .ok()
            .is_some_and(|doc| doc["state"] == "OPEN"))
    }

    fn drop_branch(&self, repo: &str, branch: &str) -> Result<(), String> {
        if !safe_branch_name(branch) || !branch.starts_with("locust/") {
            return Ok(());
        }
        check_repo(repo)?;
        let _ = self.gh(
            words(&[
                "api",
                "-X",
                "DELETE",
                &format!("repos/{repo}/git/refs/heads/{branch}"),
            ]),
            None,
            30,
        );
        Ok(())
    }
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|word| (*word).to_owned()).collect()
}

fn path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'/' | b'-')
}

fn valid_repo(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    [owner, name].into_iter().all(|part| {
        !part.is_empty()
            && part.len() <= 100
            && !part.starts_with('-')
            && part != "."
            && part != ".."
            && part.bytes().all(|b| path_byte(b) && b != b'/')
    })
}

fn valid_name(name: &str) -> bool {
    (8..=128).contains(&name.len())
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn check_repo(repo: &str) -> Result<(), String> {
    valid_repo(repo)
        .then_some(())
        .ok_or_else(|| "That is not a repository name Locust can use there.".into())
}

fn check_branch(name: &str) -> Result<(), String> {
    safe_branch_name(name)
        .then_some(())
        .ok_or_else(|| "That is not a branch name Locust will pass to git.".into())
}

pub fn cloud_display_name(repo: &str) -> String {
    format!("locust-{}", repo.rsplit('/').next().unwrap_or(repo))
        .chars()
        .take(48)
        .collect()
}

pub fn cloud_repo_dir(repo: &str) -> Result<String, String> {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    if name.is_empty()
        || name == "."
        || name == ".."
        || !name.bytes().all(|b| path_byte(b) && b != b'/')
    {
        return Err("That is not a repository name Locust can use there.".into());
    }
    Ok(format!("/workspaces/{name}"))
}

fn safe_state(state: &str) -> &str {
    match state.to_ascii_lowercase().as_str() {
        "available" | "shutdown" | "shuttingdown" | "archived" | "starting" | "provisioning"
        | "queued" | "created" | "rebuilding" => state,
        _ => "other",
    }
}

fn generic(what: &str) -> String {
    format!("{what}: It did not say why.")
}

/// A 4xx answer to the asking itself. The same number said while gh reads a computer it has already made
/// ("failed to get codespace") is not a no; nor is a time-out (408).
fn refused_by_github(answer: &CommandAnswer) -> bool {
    answer.says(|said| crate::static_regex!(r"HTTP 4(?:0[0-7]|09|[1-9][0-9])\b").is_match(said))
        && !answer.says(|said| said.contains("failed to get codespace"))
}

fn refusal(answer: &CommandAnswer, what: &str) -> CloudComputerError {
    if answer.says(needs_codespace_permission) {
        CloudComputerError::Permission(MISSING_PERMISSION.into())
    } else {
        CloudComputerError::Other(explained_refusal(answer, what, true))
    }
}

/// Select the last useful line, as Electron's lastWord does (cloud-computer.ts:568–571).
/// Keep unfamiliar prose only where the shared scrubber and the additional
/// provider-specific credential checks find nothing to remove.
fn explained_refusal(answer: &CommandAnswer, what: &str, text_stdout: bool) -> String {
    let last = [
        if text_stdout {
            answer.stdout.as_slice()
        } else {
            &[]
        },
        &answer.stderr,
    ]
    .into_iter()
    .rev()
    .flat_map(|stream| stream.rsplit(|&byte| byte == b'\n'))
    .map(<[u8]>::trim_ascii)
    .find(|line| {
        !line.is_empty()
            && !line
                .get(..b"shell closed: exit status".len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"shell closed: exit status"))
    });
    if let Some(reason) = last
        .filter(|line| line.len() <= 300 * 4)
        .and_then(|line| std::str::from_utf8(line).ok())
        .and_then(safe_provider_reason)
    {
        return format!("{what}: {reason}");
    }
    generic(what)
}

/// Electron shows the last refusal line (cloud-computer.ts:568–571,654–659).
/// Show unfamiliar prose only if none of the scrubbers would remove anything.
pub(crate) fn safe_provider_reason(line: &str) -> Option<&str> {
    if line.trim().is_empty() || line.chars().count() > 300 || line.chars().any(char::is_control) {
        return None;
    }
    if crate::secrets::redact_secrets(line) != line {
        return None;
    }
    let lower = line.to_ascii_lowercase();
    if ["ghp_", "gho_", "ghs_", "ghu_", "ghr_", "github_pat_"]
        .iter()
        .any(|prefix| lower.contains(prefix))
    {
        return None;
    }
    if lower.contains("://")
        || lower.contains("www.")
        || lower.contains('@')
        || [
            "mailto:",
            "data:",
            "file:",
            "javascript:",
            "blob:",
            "tel:",
            "urn:",
        ]
        .iter()
        .any(|scheme| lower.contains(scheme))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| {
                matches!(
                    word,
                    "token"
                        | "password"
                        | "authorization"
                        | "bearer"
                        | "code"
                        | "secret"
                        | "credential"
                        | "credentials"
                        | "cookie"
                )
            })
    {
        return None;
    }
    for field in line.split_whitespace() {
        let field = field.trim_matches(|c: char| matches!(c, '\'' | '"' | '(' | ')' | ',' | '.'));
        let device_code = |part: &str| {
            part.len() == 9
                && part.as_bytes()[4] == b'-'
                && part.bytes().enumerate().all(|(index, byte)| {
                    index == 4 || byte.is_ascii_uppercase() || byte.is_ascii_digit()
                })
        };
        if field.contains(['/', '+'])
            && field
                .bytes()
                .any(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            && field.len() >= 40
            && field
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/+=".contains(&byte))
        {
            return None;
        }
        if field
            .split_once(':')
            .is_some_and(|(_, tail)| !tail.is_empty())
            && field
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b':')
            && field
                .bytes()
                .filter(|byte| byte.is_ascii_alphanumeric())
                .count()
                >= 20
        {
            return None;
        }
        let host = field.split(['/', '?', '#', ':']).next().unwrap_or_default();
        if host.rsplit_once('.').is_some_and(|(name, suffix)| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
                && suffix.len() >= 2
                && suffix.bytes().all(|b| b.is_ascii_alphabetic())
        }) {
            return None;
        }
        // A path can be long; its individual components still cannot be opaque credentials.
        for part in field.split(['/', '\\']) {
            if device_code(part)
                || part.split(|c: char| !c.is_alphanumeric()).any(|word| {
                    word.chars().count() >= 20 && !dictionary_prose(&word.to_ascii_lowercase())
                })
            {
                return None;
            }
        }
    }
    Some(line)
}

// Keep this tiny and explicit: a long string's spelling is not proof it is public prose.
fn dictionary_prose(word: &str) -> bool {
    matches!(
        word,
        "internationalization"
            | "institutionalization"
            | "mischaracterization"
            | "uncharacteristically"
            | "counterrevolutionary"
            | "electroencephalogram"
    )
}

fn error_text(error: CloudComputerError) -> String {
    error.words()
}

fn checked(answer: CommandAnswer, what: &str) -> Result<CommandAnswer, String> {
    if answer.code == 0 {
        Ok(answer)
    } else {
        Err(error_text(refusal(&answer, what)))
    }
}

/// The same for a call that has nothing to do with codespaces: a 403 there is not that permission missing.
fn checked_elsewhere(answer: CommandAnswer, what: &str) -> Result<CommandAnswer, String> {
    if answer.code == 0 { Ok(answer) } else { Err(explained_refusal(&answer, what, true)) }
}

fn commit_id(id: &str) -> bool {
    id.len() == 40
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn last_line(out: &str) -> &str {
    out.trim().lines().next_back().unwrap_or_default().trim()
}

pub(super) fn settle_line(task: &str) -> Result<String, String> {
    Ok(format!(
        "cd {} && git add -A && git -c user.name=Locust -c user.email=cloud@locust.invalid commit -q --allow-empty -F - && git rev-parse HEAD",
        shell_word(&cloud_task_dir(task)?)?
    ))
}

pub(super) fn discard_line(task: &str, base: &str) -> Result<String, String> {
    if !commit_id(base) {
        return Err("That is not a commit Locust made.".into());
    }
    Ok(format!(
        "cd {} && git reset -q --hard {base} && git clean -q -fd",
        shell_word(&cloud_task_dir(task)?)?
    ))
}

pub(super) fn carry_line(task: &str) -> Result<String, String> {
    Ok(format!(
        "cd {} && bash -s",
        shell_word(&cloud_task_dir(task)?)?
    ))
}

fn guarded_open_code_install_line(version: &str) -> Result<String, String> {
    // The pure Electron line is retained as a byte reference. In the provider the
    // version probes and npm's installer hooks also run behind the agent guard.
    Ok(open_code_install_line(version)?
        .replace(CLOUD_OPENCODE, &format!("{AGENT_GUARD} {CLOUD_OPENCODE}"))
        .replace("npm i -g", &format!("{AGENT_GUARD} npm i -g")))
}

fn agent_install_line(agent: CloudAgent, version: &str) -> Result<String, String> {
    let parts: Vec<_> = version.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(format!("That is not a {} version.", agent.display_name()));
    }
    let id = agent.as_str();
    let bin = format!("{CLOUD_TOOLS}/bin/{id}");
    let npm = match agent {
        CloudAgent::Claude => "@anthropic-ai/claude-code",
        CloudAgent::Codex => "@openai/codex",
    };
    Ok(format!(
        "test \"$({AGENT_GUARD} {bin} --version 2>/dev/null | grep -oE '[0-9]+[.][0-9]+[.][0-9]+' | head -n 1)\" = {version} || {{ mkdir -p {CLOUD_TOOLS} && {AGENT_GUARD} npm i -g --prefix {CLOUD_TOOLS} {npm}@{version} > /tmp/locust-{id}-install.log 2>&1; }}; {AGENT_GUARD} {bin} --version; echo \"LOCUST_HOME=$HOME\""
    ))
}

fn agent_status_line(agent: CloudAgent) -> String {
    let status = match agent {
        CloudAgent::Claude => "auth status --json",
        CloudAgent::Codex => "login status",
    };
    format!(
        "{AGENT_GUARD} {CLOUD_TOOLS}/bin/{} {status}; echo \"LOCUST_STATUS=$?\"",
        agent.as_str()
    )
}

struct ScratchIndex(PathBuf);
impl ScratchIndex {
    #[cfg(unix)]
    fn new() -> Result<Self, String> {
        use std::os::unix::fs::DirBuilderExt;
        for _ in 0..8 {
            let mut entropy = [0u8; 8];
            getrandom::fill(&mut entropy)
                .map_err(|_| "This folder could not be sent.".to_owned())?;
            let id = u64::from_ne_bytes(entropy);
            let path = std::env::temp_dir().join(format!("locust-cloud-index-{id:016x}"));
            let mut make = std::fs::DirBuilder::new();
            make.mode(0o700);
            match make.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
        Err("This folder could not be sent.".into())
    }
    #[cfg(not(unix))]
    fn new() -> Result<Self, String> {
        Err("Cloud computers are unavailable on this platform.".into())
    }
}

impl Drop for ScratchIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
#[path = "cloud_computer_provider_tests.rs"]
mod provider_tests;

#[cfg(test)]
#[path = "cloud_computer/host_oracle_tests.rs"]
mod host_oracle_tests;

mod sign_in;
pub use sign_in::{
    SignInEvent, SignInIo, SignInPage, cloud_launch_of, script_line, sign_in_page, sign_in_script,
};

#[cfg(test)]
#[path = "cloud_computer/sign_in_route_tests.rs"]
mod sign_in_route_tests;

pub(crate) mod receipts;
#[cfg(test)]
pub(crate) fn receipt_operation_waiting(local: &Path, repo: &str) -> bool {
    receipts::ReceiptFile::operation_waiting(local, repo)
}

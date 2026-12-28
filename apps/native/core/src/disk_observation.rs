//! What a run changed on disk, observed rather than reported — port of `main/disk-observation.ts`.

use crate::approval_patch::{FileChangeKind, FileChangeRecord, unified_patch_text};
use crate::mission_export::{by_helper, reports_a_change};
use crate::runtime::cursor_events::tool_patch_from;
use crate::secrets::scrub_secrets;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_COMPARED_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_OBSERVED_FILE_BYTES: usize = 64 * 1024;
pub const MAX_UNTRACKED_TEXTS: usize = 400;
pub const MAX_UNTRACKED_TEXT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_UNTRACKED_LOOKED_AT: usize = 5_000;
pub const MAX_FOLDER_DEPTH: usize = 8;
pub const WRITTEN_SLACK_MS: u64 = 2_000;

const UNTRACKED: &str = "??";
const TEXT_MARK: char = '\x01';
const STAMP_MARK: char = '\x02';

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSnapshot {
    pub entries: BTreeMap<String, String>,
    pub partial: bool,
    pub taken_at: Option<u64>,
    pub written_at: BTreeMap<String, u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStat {
    pub size: u64,
    pub mtime_ms: u64,
    pub ctime_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Link,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEntry {
    pub name: String,
    pub kind: EntryKind,
}

#[derive(Clone, Debug)]
pub struct GitOutputError {
    pub stdout: String,
    pub message: String,
}

pub trait DiskObservationHost {
    fn run_git(&self, args: &[&str], cwd: &Path) -> Result<String, GitOutputError>;
    fn stat_of(&self, path: &Path) -> Option<FileStat>;
    fn read_text(&self, path: &Path) -> Option<String>;
    fn read_text_up_to(&self, path: &Path, max: usize) -> Option<String>;
    fn list_directory(&self, dir: &Path) -> io::Result<Vec<FolderEntry>>;
    fn now_ms(&self) -> u64;
    fn before_text(&self, _rel: &str) -> Option<String> {
        None
    }
}

pub struct DefaultDiskHost<'a> {
    before_lookup: Option<&'a dyn Fn(&str) -> Option<String>>,
}

impl<'a> DefaultDiskHost<'a> {
    pub fn new() -> Self {
        Self { before_lookup: None }
    }

    pub fn with_before_text(before_lookup: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            before_lookup: Some(before_lookup),
        }
    }
}

impl Default for DefaultDiskHost<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl DiskObservationHost for DefaultDiskHost<'_> {
    fn run_git(&self, args: &[&str], cwd: &Path) -> Result<String, GitOutputError> {
        git_counts::note(cwd, args.first().copied().unwrap_or_default());
        let mut cmd = Command::new("git");
        cmd.args([
            "-c",
            "core.quotePath=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ]);
        cmd.args(args);
        cmd.current_dir(crate::child_paths::ordinary(cwd).map_err(|e|GitOutputError{stdout:String::new(),message:e.to_string()})?);
        let out = cmd.output().map_err(|e| GitOutputError {
            stdout: String::new(),
            message: e.to_string(),
        })?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if out.status.success() {
            Ok(stdout)
        } else {
            Err(GitOutputError {
                stdout,
                message: String::from_utf8_lossy(&out.stderr).into_owned(),
            })
        }
    }

    fn stat_of(&self, path: &Path) -> Option<FileStat> {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        #[cfg(unix)]
        let ctime_ms = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.ctime() as u64).saturating_mul(1000).saturating_add((meta.ctime_nsec() as u64) / 1_000_000))
        };
        #[cfg(not(unix))]
        let ctime_ms = None;
        Some(FileStat {
            size: meta.len(),
            mtime_ms,
            ctime_ms,
        })
    }

    fn read_text(&self, path: &Path) -> Option<String> {
        self.read_text_up_to(path, MAX_OBSERVED_FILE_BYTES)
    }

    fn read_text_up_to(&self, path: &Path, max: usize) -> Option<String> {
        // Never through a link: one inside the project can point anywhere (a key file), and its text would land in the
        // conversation's record. Electron's readFile follows it; this port does not (handoff: never follow a link out).
        if fs::symlink_metadata(path).ok()?.file_type().is_symlink() {
            return None;
        }
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > max as u64 {
            return None;
        }
        let file = fs::File::open(path).ok()?;
        let mut buf = Vec::new();
        file.take((max + 1) as u64).read_to_end(&mut buf).ok()?;
        if buf.len() > max || buf.contains(&0) {
            return None;
        }
        String::from_utf8(buf).ok()
    }

    fn list_directory(&self, dir: &Path) -> io::Result<Vec<FolderEntry>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            let kind = if ft.is_symlink() {
                EntryKind::Link
            } else if ft.is_dir() {
                EntryKind::Dir
            } else if ft.is_file() {
                EntryKind::File
            } else {
                EntryKind::Other
            };
            entries.push(FolderEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
            });
        }
        Ok(entries)
    }

    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn before_text(&self, rel: &str) -> Option<String> {
        self.before_lookup.and_then(|f| f(rel))
    }
}

fn last_touched(seen: FileStat) -> u64 {
    seen.mtime_ms.max(seen.ctime_ms.unwrap_or(0))
}

pub fn holds_secrets(path: &str) -> bool {
    static PART_RE: OnceLock<Regex> = OnceLock::new();
    static EXT_RE: OnceLock<Regex> = OnceLock::new();
    static KEY_RE: OnceLock<Regex> = OnceLock::new();
    let part_re = PART_RE.get_or_init(|| {
        Regex::new(r"(?i)credential|secret|token|auth|cookie|session|password|passwd|private[-_]?key|keychain|keystore|wallet").unwrap()
    });
    let ext_re = EXT_RE.get_or_init(|| {
        Regex::new(r"(?i)\.(key|pem|p12|pfx|jks|kdbx|gpg|asc|crt|cer|der|ovpn|ppk)$").unwrap()
    });
    let key_re = KEY_RE.get_or_init(|| Regex::new(r"(?i)^id_(rsa|dsa|ecdsa|ed25519)").unwrap());
    path.split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .any(|part| {
            part.starts_with('.')
                || part_re.is_match(part)
                || ext_re.is_match(part)
                || key_re.is_match(part)
        })
}

fn is_skipped_folder(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules" | "__pycache__" | "venv" | "site-packages"
        )
}

fn is_skipped_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with("~$")
        || matches!(lower.as_str(), "desktop.ini" | "thumbs.db" | ".ds_store")
}

pub fn status_of(entry: Option<&str>) -> Option<&str> {
    entry.and_then(|s| s.get(..2))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EntryDataKind {
    Text,
    Stamp,
    Status,
}

fn kind_of(entry: &str) -> EntryDataKind {
    if entry.contains(TEXT_MARK) {
        EntryDataKind::Text
    } else if entry.contains(STAMP_MARK) {
        EntryDataKind::Stamp
    } else {
        EntryDataKind::Status
    }
}

pub fn text_of(entry: Option<&str>) -> Option<&str> {
    entry.and_then(|s| s.find(TEXT_MARK).map(|at| &s[at + 1..]))
}

pub fn parse_porcelain(output: &str) -> WorkspaceSnapshot {
    parse_porcelain_ordered(output).0
}

fn parse_porcelain_ordered(output: &str) -> (WorkspaceSnapshot, Vec<String>) {
    let mut entries = BTreeMap::new();
    let mut order = Vec::new();
    let fields: Vec<&str> = output.split('\0').collect();
    let mut i = 0;
    while i < fields.len() {
        let entry = fields[i];
        i += 1;
        if entry.len() < 4 {
            continue;
        }
        let status = &entry[..2];
        let path = &entry[3..];
        if !entries.contains_key(path) {
            order.push(path.to_owned());
        }
        entries.insert(path.to_owned(), status.to_owned());
        if status.starts_with('R') || status.starts_with('C') {
            i += 1;
        }
    }
    (
        WorkspaceSnapshot {
            entries,
            ..Default::default()
        },
        order,
    )
}

fn carry_untracked(
    snapshot: &mut BTreeMap<String, String>,
    order: &[String],
    workspace_path: &Path,
    host: &dyn DiskObservationHost,
    mut written_at: Option<&mut BTreeMap<String, u64>>,
) {
    let paths: Vec<String> = order
        .iter()
        .filter(|p| snapshot.get(*p).is_some_and(|s| s.as_str() == UNTRACKED))
        .cloned()
        .collect();
    let mut looked_at = 0usize;
    let mut texts = 0usize;
    let mut text_bytes = 0usize;
    for path in paths {
        let absolute = workspace_path.join(&path);
        if holds_secrets(&path) {
            if let Some(seen) = host.stat_of(&absolute) {
                snapshot.insert(
                    path.clone(),
                    format!("{UNTRACKED}{STAMP_MARK}{}:{}", seen.size, seen.mtime_ms),
                );
                if let Some(w) = written_at.as_deref_mut() {
                    w.insert(path, last_touched(seen));
                }
            }
            continue;
        }
        if looked_at >= MAX_UNTRACKED_LOOKED_AT {
            break;
        }
        looked_at += 1;
        let seen = host.stat_of(&absolute);
        if let Some(seen) = seen
            && let Some(w) = written_at.as_deref_mut()
        {
            w.insert(path.clone(), last_touched(seen));
        }
        let size = seen.map(|s| s.size as usize).unwrap_or(0);
        if size <= MAX_OBSERVED_FILE_BYTES
            && texts < MAX_UNTRACKED_TEXTS
            && text_bytes + size <= MAX_UNTRACKED_TEXT_BYTES
            && let Some(text) = host.read_text(&absolute)
        {
            texts += 1;
            text_bytes += text.len();
            snapshot.insert(path, format!("{UNTRACKED}{TEXT_MARK}{text}"));
            continue;
        }
        if let Some(seen) = seen {
            snapshot.insert(
                path,
                format!("{UNTRACKED}{STAMP_MARK}{}:{}", seen.size, seen.mtime_ms),
            );
        }
    }
}

/// Where a folder inside a repository sits in it (`apps/web/`), empty for the repository's own top. Looked up on the
/// drive, not asked of git: it is needed at both ends of every turn.
fn place_in_repository(folder: &Path) -> String {
    let is_top = |dir: &Path| dir.join(".git").is_file() || dir.join(".git").join("HEAD").exists();
    let Ok(folder) = folder.canonicalize() else { return String::new() };
    let Some(inside) = folder.ancestors().find(|dir| is_top(dir)).and_then(|top| folder.strip_prefix(top).ok()) else {
        return String::new();
    };
    inside.components().map(|part| format!("{}/", part.as_os_str().to_string_lossy())).collect()
}

pub fn snapshot_workspace(
    workspace_path: &Path,
    host: &dyn DiskObservationHost,
) -> Option<WorkspaceSnapshot> {
    // git names files from the top of the repository and lists all of it: a project that is a folder inside one keeps
    // to its own files, named from itself.
    let place = place_in_repository(workspace_path);
    let mut args = vec!["status", "--porcelain", "-z", "--untracked-files=all"];
    if !place.is_empty() {
        args.extend(["--", "."]);
    }
    let output = match host.run_git(&args, workspace_path) {
        Ok(out) => out,
        Err(_) => return snapshot_folder(workspace_path, host),
    };
    let (mut snapshot, mut order) = parse_porcelain_ordered(&output);
    if !place.is_empty() {
        let own = |path: &String| path.strip_prefix(&place).map(str::to_owned);
        snapshot.entries = snapshot.entries.iter().filter_map(|(path, status)| Some((own(path)?, status.clone()))).collect();
        order = order.iter().filter_map(own).collect();
    }
    carry_untracked(&mut snapshot.entries, &order, workspace_path, host, None);
    let keys: Vec<(String, String)> = snapshot
        .entries
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut stamped = 0usize;
    for (path, status) in keys {
        if status == UNTRACKED || status.starts_with(UNTRACKED) || status.chars().take(2).any(|c| c == 'D') {
            continue;
        }
        if stamped >= MAX_UNTRACKED_LOOKED_AT {
            break;
        }
        stamped += 1;
        if let Some(seen) = host.stat_of(&workspace_path.join(&path)) {
            snapshot.entries.insert(
                path,
                format!("{status}{STAMP_MARK}{}:{}", seen.size, seen.mtime_ms),
            );
        }
    }
    Some(snapshot)
}

pub fn snapshot_folder(
    workspace_path: &Path,
    host: &dyn DiskObservationHost,
) -> Option<WorkspaceSnapshot> {
    let taken_at = host.now_ms();
    let mut found = Vec::new();
    let mut partial = false;
    let mut queue = VecDeque::new();
    queue.push_back((workspace_path.to_path_buf(), String::new(), 0usize));

    'walk: while let Some((dir, relative, depth)) = queue.pop_front() {
        let entries = match host.list_directory(&dir) {
            Ok(list) => list,
            Err(_) => {
                if depth == 0 {
                    return None;
                }
                partial = true;
                continue;
            }
        };
        for entry in entries {
            let rel = if relative.is_empty() {
                entry.name.clone()
            } else {
                format!("{relative}/{}", entry.name)
            };
            match entry.kind {
                EntryKind::Dir => {
                    if is_skipped_folder(&entry.name) {
                        continue;
                    }
                    if depth + 1 > MAX_FOLDER_DEPTH {
                        partial = true;
                        continue;
                    }
                    queue.push_back((dir.join(&entry.name), rel, depth + 1));
                }
                EntryKind::File if !is_skipped_file(&entry.name) => {
                    if found.len() >= MAX_UNTRACKED_LOOKED_AT {
                        partial = true;
                        break 'walk;
                    }
                    found.push(rel);
                }
                _ => {}
            }
        }
    }

    let mut entries: BTreeMap<String, String> =
        found.iter().map(|p| (p.clone(), UNTRACKED.to_owned())).collect();
    let mut written_at = BTreeMap::new();
    carry_untracked(&mut entries, &found, workspace_path, host, Some(&mut written_at));
    Some(WorkspaceSnapshot {
        entries,
        partial,
        taken_at: Some(taken_at),
        written_at,
    })
}

pub fn changed_paths(before: &WorkspaceSnapshot, after: &WorkspaceSnapshot) -> Vec<String> {
    let mut paths = BTreeSet::new();
    let shifted = |path: &str, was: Option<&str>, now: &str| -> bool {
        let is_shifted = match was {
            None => before.partial,
            Some(w) => (before.partial || after.partial) && kind_of(w) != kind_of(now),
        };
        if !is_shifted {
            return false;
        }
        let Some(written) = after.written_at.get(path).copied() else {
            return false;
        };
        let Some(taken_at) = before.taken_at else {
            return false;
        };
        written < taken_at.saturating_sub(WRITTEN_SLACK_MS)
    };

    for (path, status) in &after.entries {
        let was = before.entries.get(path).map(String::as_str);
        if was != Some(status.as_str()) && !shifted(path, was, status) {
            paths.insert(path.clone());
        }
    }
    let whole = !before.partial && !after.partial;
    if whole {
        for path in before.entries.keys() {
            if !after.entries.contains_key(path) {
                paths.insert(path.clone());
            }
        }
    }
    paths.into_iter().collect()
}

/// What changed between the two that is a change of a file: one that is, byte for byte or by its size and time, the file
/// that was there before was only committed, staged, or taken into a new repository.
pub fn changed_files(before: &WorkspaceSnapshot, after: &WorkspaceSnapshot, folder: &Path, host: &dyn DiskObservationHost) -> Vec<String> {
    let same_file = |path: &String| {
        let Some(was) = before.entries.get(path) else { return false };
        let regarded = after.entries.get(path).map(String::as_str);
        if status_of(regarded) == status_of(Some(was)) {
            return false;
        }
        let there = folder.join(path);
        if let Some(text) = text_of(Some(was)) {
            return host.read_text(&there).is_some_and(|now| now == text);
        }
        was.split_once(STAMP_MARK).is_some_and(|(_, stamp)| {
            host.stat_of(&there).is_some_and(|seen| stamp == format!("{}:{}", seen.size, seen.mtime_ms))
        })
    };
    changed_paths(before, after).into_iter().filter(|path| !same_file(path)).collect()
}

pub fn unreported_paths(changed: &[String], events: &[Value]) -> Vec<String> {
    let mut named = Vec::new();
    let mut began = std::collections::HashSet::new();
    let mut ended = false;
    for event in events {
        let ty = event["type"].as_str().unwrap_or_default();
        match ty {
            "run.started" => { ended = false; began.clear(); }
            "run.completed" | "run.failed" | "run.cancelled" => { ended = true; }
            "tool.started" | "tool.completed" | "tool.failed" => {}
            _ => {}
        }
        if !matches!(ty, "tool.started" | "tool.completed" | "tool.failed") {
            continue;
        }
        let payload = &event["payload"];
        let id = payload["itemId"].as_str().filter(|id| !id.is_empty());
        // A completion can carry the path that its in-turn start had not yet reported.
        // Another tool cannot be born in a turn that is already over.
        if ended && (ty == "tool.started" || !id.is_some_and(|id| began.contains(id))) {
            continue;
        }
        if let Some(id) = id {
            began.insert(id);
        }
        let name = payload["name"].as_str().unwrap_or_default();
        let tool_kind = payload["toolKind"].as_str();
        let command = payload["command"].as_str();
        if !reports_a_change(name, tool_kind, command) || by_helper(payload) {
            continue;
        }
        named.push(name.to_lowercase());
        if let Some(cmd) = command {
            named.push(cmd.to_lowercase());
        }
    }
    changed
        .iter()
        .filter(|path| {
            let tail = path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(path.as_str())
                .to_lowercase();
            !named.iter().any(|text| text.contains(&tail))
        })
        .cloned()
        .collect()
}

fn diff_texts(
    host: &dyn DiskObservationHost,
    workspace_path: &Path,
    path: &str,
    earlier: &str,
    later: &str,
) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("locust-observed-{}-{stamp}", std::process::id()));
    if fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let a = dir.join("a");
    let b = dir.join("b");
    let out = if fs::write(&a, earlier).is_ok() && fs::write(&b, later).is_ok() {
        let a_s = a.to_string_lossy().into_owned();
        let b_s = b.to_string_lossy().into_owned();
        match host.run_git(
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-index",
                "--",
                &a_s,
                &b_s,
            ],
            workspace_path,
        ) {
            Ok(s) => s,
            Err(e) => e.stdout,
        }
    } else {
        String::new()
    };
    let _ = fs::remove_dir_all(&dir);
    let Some(hunk_at) = out.find("\n@@") else {
        return String::new();
    };
    format!("--- a/{path}\n+++ b/{path}{}", &out[hunk_at..])
}

pub fn observed_patches(
    workspace_path: &Path,
    after: &WorkspaceSnapshot,
    paths: &[String],
    host: &dyn DiskObservationHost,
    before: Option<&WorkspaceSnapshot>,
) -> BTreeMap<String, Value> {
    let mut patches = BTreeMap::new();
    let mut tracked = Vec::new();
    let mut given = 0;
    for path in paths {
        if holds_secrets(path) {
            continue;
        }
        if given == MAX_OBSERVED_PATCHES {
            break;
        }
        given += 1;
        let entry = after.entries.get(path).map(String::as_str);
        if status_of(entry) == Some(UNTRACKED) {
            let mut read = text_of(entry)
                .map(str::to_owned)
                .or_else(|| host.read_text(&workspace_path.join(path)));
            let mut found = text_of(before.and_then(|b| b.entries.get(path).map(String::as_str)))
                .map(str::to_owned);
            let before_untracked =
                status_of(before.and_then(|b| b.entries.get(path).map(String::as_str)))
                    == Some(UNTRACKED);
            if found.is_none()
                && before_untracked
                && let Some(kept) = host.before_text(path)
            {
                found = Some(kept);
                if read.is_none() {
                    read = host.read_text_up_to(&workspace_path.join(path), MAX_COMPARED_FILE_BYTES);
                }
            }
            let Some(read) = read.filter(|r| !r.is_empty()) else {
                continue;
            };
            let text = scrub_secrets(&read).0;
            let earlier = found.map(|f| scrub_secrets(&f).0);
            if earlier.is_none() && before_untracked {
                continue;
            }
            let unified = match earlier {
                None => unified_patch_text(
                    &[FileChangeRecord {
                        path: path.clone(),
                        kind: FileChangeKind::Add,
                        move_path: None,
                        diff: text,
                    }],
                    None,
                ),
                Some(earlier) => diff_texts(host, workspace_path, path, &earlier, &text),
            };
            if let Some(patch) = tool_patch_from(&unified) {
                patches.insert(path.clone(), patch);
            }
            continue;
        }
        tracked.push(path.as_str());
    }
    for (path, unified) in tracked_diffs(host, workspace_path, &tracked) {
        let scrubbed = scrub_secrets(&unified).0;
        if let Some(patch) = tool_patch_from(&scrubbed) {
            patches.insert(path, patch);
        }
    }
    patches
}

/// The most changed files a turn's end gives a patch (the 13 Dec sweep's O240): every changed file keeps its row, and
/// past these the row says the file changed on disk, as it says for a file whose diff cannot be read.
pub const MAX_OBSERVED_PATCHES: usize = 50;

const DIFF: [&str; 7] = ["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--src-prefix=a/", "--dst-prefix=b/"];

/// Each tracked path's diff as `git diff -- <path>` prints it alone (the worktree's, else the index's), from one
/// `git diff` for them all and one `--cached` for those it left empty. A path whose section cannot be told apart (a
/// name git quotes) or a batch git refused is diffed alone, as every path was before.
fn tracked_diffs(host: &dyn DiskObservationHost, workspace_path: &Path, paths: &[&str]) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    if paths.is_empty() {
        return found;
    }
    let mut alone = Vec::new();
    let mut empty = Vec::new();
    match diffs_by_file(host, workspace_path, paths, false) {
        None => alone.extend_from_slice(paths),
        Some((sections, unmatched)) => {
            for path in paths {
                match sections.get(*path) {
                    Some(text) if !text.trim().is_empty() => {
                        found.insert((*path).to_owned(), text.clone());
                    }
                    _ if unmatched => alone.push(*path),
                    _ => empty.push(*path),
                }
            }
        }
    }
    if !empty.is_empty() {
        match diffs_by_file(host, workspace_path, &empty, true) {
            None => alone.extend(empty),
            Some((sections, unmatched)) => {
                for path in empty {
                    match sections.get(path) {
                        Some(text) => {
                            found.insert(path.to_owned(), text.clone());
                        }
                        None if unmatched => alone.push(path),
                        None => {}
                    }
                }
            }
        }
    }
    for path in alone {
        if let Some(text) = diff_alone(host, workspace_path, path) {
            found.insert(path.to_owned(), text);
        }
    }
    found
}

/// One path's diff on its own: the worktree's, else the index's (the way every path was diffed before O240).
fn diff_alone(host: &dyn DiskObservationHost, workspace_path: &Path, path: &str) -> Option<String> {
    let run = |cached: bool| {
        let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
        if !place_in_repository(workspace_path).is_empty() {
            args.push("--relative");
        }
        if cached {
            args.push("--cached");
        }
        args.extend(["--", path]);
        host.run_git(&args, workspace_path).ok()
    };
    let unified = run(false)?;
    if unified.trim().is_empty() { run(true) } else { Some(unified) }
}

/// One `git diff` for these paths, split into each path's sections, and whether any section named a path that is not
/// one of them as written (git quoted it, or names it from elsewhere). `None` when git refused.
fn diffs_by_file(
    host: &dyn DiskObservationHost,
    workspace_path: &Path,
    paths: &[&str],
    cached: bool,
) -> Option<(BTreeMap<String, String>, bool)> {
    let mut args = DIFF.to_vec();
    if !place_in_repository(workspace_path).is_empty() {
        args.push("--relative");
    }
    if cached {
        args.push("--cached");
    }
    args.push("--");
    args.extend_from_slice(paths);
    let out = host.run_git(&args, workspace_path).ok()?;
    let wanted: BTreeSet<&str> = paths.iter().copied().collect();
    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    let mut unmatched = false;
    for section in diff_sections(&out) {
        match section_path(section).filter(|path| wanted.contains(path)) {
            Some(path) => sections.entry(path.to_owned()).or_default().push_str(section),
            None => unmatched = true,
        }
    }
    Some((sections, unmatched))
}

/// A `git diff`'s output cut where each file's section starts (`diff --git ` at the start of a line; no line of a
/// hunk can start so, every one starting with a space, `+`, `-` or `\`).
fn diff_sections(out: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = out.match_indices("\ndiff --git ").map(|(at, _)| at + 1).collect();
    if out.starts_with("diff --git ") {
        starts.insert(0, 0);
    }
    starts.iter().enumerate().map(|(i, &at)| &out[at..starts.get(i + 1).copied().unwrap_or(out.len())]).collect()
}

/// The path a section is about, from its `diff --git a/<path> b/<path>` line (no renames, so both are the same);
/// `None` for a name git quoted.
fn section_path(section: &str) -> Option<&str> {
    let header = section.lines().next()?.strip_prefix("diff --git ")?;
    let bytes = header.as_bytes();
    if bytes.len() < 5 || (bytes.len() - 5) % 2 != 0 {
        return None;
    }
    let half = (bytes.len() - 5) / 2;
    let (old, new) = (&bytes[2..2 + half], &bytes[half + 5..]);
    (bytes.starts_with(b"a/") && &bytes[2 + half..half + 5] == b" b/" && old == new).then(|| std::str::from_utf8(old).ok()).flatten()
}

pub fn shared_tree_notice(
    run_id: &str,
    mission_id: &str,
    source_adapter: &str,
    next_sequence: u64,
    at: &str,
    paths: &[String],
) -> Value {
    let count = paths.len();
    let msg = format!(
        "Another teammate was working in this folder at the same time, so what changed on disk cannot be told apart. {count} {} in the folder {} different from before this run; {}",
        if count == 1 { "file" } else { "files" },
        if count == 1 { "is" } else { "are" },
        if count == 1 {
            "it is not counted as this run's work."
        } else {
            "none of them are counted as this run's work."
        }
    );
    json!({
        "runId": run_id,
        "missionId": mission_id,
        "occurredAt": at,
        "sourceAdapter": source_adapter,
        "id": format!("{run_id}:disk:shared:{next_sequence}"),
        "sequence": next_sequence,
        "type": "adapter.diagnostic",
        "payload": {
            "level": "info",
            "code": "host.shared_workspace",
            "message": msg,
            "terminal": false,
            "evidence": { "redacted": true }
        }
    })
}

pub fn observed_edit_events(
    run_id: &str,
    mission_id: &str,
    source_adapter: &str,
    next_sequence: u64,
    paths: &[String],
    at: &str,
    patches: &BTreeMap<String, Value>,
    reported: &BTreeSet<String>,
) -> Vec<Value> {
    let mut events = Vec::with_capacity(paths.len() * 2);
    let mut sequence = next_sequence;
    for (index, path) in paths.iter().enumerate() {
        let item_id = format!("disk-observed-{}", index + 1);
        let status = if !reported.contains(path) {
            "observed on disk"
        } else if patches.contains_key(path) {
            "reported by the runtime, read from disk"
        } else {
            "reported by the runtime, changed on disk"
        };
        let started_payload = json!({
            "itemId": item_id,
            "toolKind": "observed_edit",
            "name": "edit",
            "command": path,
            "status": status,
            "phase": "started",
            "evidence": { "redacted": true }
        });
        events.push(json!({
            "runId": run_id,
            "missionId": mission_id,
            "occurredAt": at,
            "sourceAdapter": source_adapter,
            "id": format!("{run_id}:disk:{sequence}"),
            "sequence": sequence,
            "type": "tool.started",
            "payload": started_payload
        }));
        sequence += 1;
        let mut completed_payload = json!({
            "itemId": item_id,
            "toolKind": "observed_edit",
            "name": "edit",
            "command": path,
            "status": status,
            "phase": "completed",
            "evidence": { "redacted": true }
        });
        if let Some(patch) = patches.get(path) {
            completed_payload["patch"] = patch.clone();
        }
        events.push(json!({
            "runId": run_id,
            "missionId": mission_id,
            "occurredAt": at,
            "sourceAdapter": source_adapter,
            "id": format!("{run_id}:disk:{sequence}"),
            "sequence": sequence,
            "type": "tool.completed",
            "payload": completed_payload
        }));
        sequence += 1;
    }
    events
}

/// What a test counts of the git a turn runs (the 13 Dec sweep's O240): processes by folder and subcommand, and those
/// run while a ledger's turn was held. Counting only.
pub mod git_counts {
    #[inline]
    pub fn note(_folder: &std::path::Path, _command: &str) {
        #[cfg(any(test, feature = "test-hooks"))]
        counted::note(_folder, _command);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    pub use counted::runs;

    #[cfg(any(test, feature = "test-hooks"))]
    mod counted {
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};
        static RUNS: std::sync::Mutex<Option<HashMap<(PathBuf, String), u64>>> = std::sync::Mutex::new(None);

        fn key(folder: &Path) -> PathBuf {
            std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
        }
        pub(super) fn note(folder: &Path, command: &str) {
            let mut runs = crate::invariants::lock(&RUNS);
            let runs = runs.get_or_insert_with(HashMap::new);
            *runs.entry((key(folder), command.to_owned())).or_default() += 1;
            if crate::ledger_write::counts::in_ledger_turn() {
                *runs.entry((key(folder), "<in a ledger's turn>".to_owned())).or_default() += 1;
            }
        }
        /// `git <command>` processes run in this folder; `"<in a ledger's turn>"` counts any run while one was held.
        pub fn runs(folder: &Path, command: &str) -> u64 {
            crate::invariants::lock(&RUNS).as_ref().and_then(|r| r.get(&(key(folder), command.to_owned())).copied()).unwrap_or(0)
        }
    }
}

#[cfg(test)]
#[path = "observed_patches_tests.rs"]
mod observed_patches_tests;

#[cfg(test)]
#[path = "credential_file_tests.rs"]
mod credential_file_tests;

//! COMPARISON COPIES & WORKTREES (Electron `main/compare-copies.ts`).
//!
//! Reuses `routine_copy.rs` for tree measuring, copying, and hashing.

use crate::compare::{CompareSlotId, compare_tree_id, is_commit_sha};
use crate::routine_copy::{
    BringIn, CopyChanges, LIMITS, Limits, MAX_COPIED_FILE_BYTES, copy_tree, hash_of, hash_tree,
    hash_tree_opts, measure, too_big,
};
use crate::store::Store;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const COMPARE_ROOT_ENV: &str = "LOCUST_COMPARE_ROOT";
pub const COPY_DIFF_CHARS: usize = 6_000;
pub const COPY_DIFF_CUT: &str = "[Changes cut here; the rest of this column's diff is not shown.]";

/// Git's empty-file operand (compare-copies.ts:291, 325), not an ordinary project path.
const fn empty_file(windows: bool) -> &'static str {
    if windows { "NUL" } else { "/dev/null" }
}
const EMPTY_FILE: &str = empty_file(cfg!(windows));

pub fn compare_root_from(default_root: &Path, env_val: Option<&str>) -> PathBuf {
    match env_val.map(str::trim).filter(|s| !s.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => default_root.join("compare"),
    }
}

pub fn compare_root(store: &Store) -> PathBuf {
    let env_val = std::env::var(COMPARE_ROOT_ENV).ok();
    compare_root_from(store.root(), env_val.as_deref())
}

fn safe_name(compare_id: &str, slot: CompareSlotId) -> Result<String, String> {
    let valid = compare_id
        .strip_prefix("cmp_")
        .is_some_and(|rest| (1..=40).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric()));
    if !valid {
        return Err("That comparison cannot name a copy.".into());
    }
    Ok(compare_tree_id(compare_id, slot))
}

fn manifest_path(root: &Path, compare_id: &str, slot: CompareSlotId) -> Result<PathBuf, String> {
    Ok(root.join(format!("{}.manifest.json", safe_name(compare_id, slot)?)))
}

pub fn copy_refusal(folder: &Path, limits: Option<Limits>) -> Option<String> {
    let limits = limits.unwrap_or(LIMITS);
    let ok = folder
        .canonicalize()
        .ok()
        .and_then(|src| measure(&src, limits).ok())
        .unwrap_or(false);
    if ok {
        None
    } else {
        Some(format!(
            "This folder is too big to give each model its own copy ({}).",
            too_big(limits)
        ))
    }
}

pub fn make_compare_copy(
    folder: &Path,
    compare_id: &str,
    slot: CompareSlotId,
    root: &Path,
    limits: Option<Limits>,
) -> Result<PathBuf, String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(&name);
    if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
        return Ok(target);
    }
    let source = folder
        .canonicalize()
        .map_err(|_| "The folder to copy could not be read.".to_string())?;
    let limits = limits.unwrap_or(LIMITS);
    if !measure(&source, limits).map_err(|e| crate::routine_copy::could_not_measure(&e))? {
        return Err(format!(
            "It answers in a copy of the folder, and this folder is too big to copy ({}).",
            too_big(limits)
        ));
    }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let record = manifest_path(root, compare_id, slot)?;
    let made = copy_tree(&source, &target).map_err(|e| format!("A copy of the folder could not be made: {e}")).and_then(|()| {
        let manifest = hash_tree(&target).map_err(|e| e.to_string())?;
        fs::write(&record, serde_json::to_string(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    });
    // Half a copy looks like a whole one to the next try, which would work in it and could never keep the answer.
    if let Err(why) = made {
        let _ = fs::remove_dir_all(&target);
        let _ = fs::remove_file(&record);
        return Err(why);
    }
    Ok(target)
}

pub fn copy_changes(compare_id: &str, slot: CompareSlotId, root: &Path) -> Result<CopyChanges, String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(name);
    let before: BTreeMap<String, String> = serde_json::from_str(
        &fs::read_to_string(manifest_path(root, compare_id, slot)?)
            .map_err(|_| "The copy's record could not be read.".to_string())?,
    )
    .map_err(|e| e.to_string())?;
    crate::routine_copy::changes_since(&before, &target)
}

fn in_folder(folder: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let parts: Vec<&str> = rel_path.split('/').collect();
    // `\` and `:` name another place only on Windows; elsewhere they are letters in a file's own name, and Electron's
    // `inFolder` (compare-copies.ts:227) lets them through.
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == ".." || (cfg!(windows) && p.contains(['\\', ':'])))
    {
        return Err("A copy named a file outside the folder.".into());
    }
    Ok(parts.iter().fold(folder.to_path_buf(), |at, p| at.join(p)))
}

pub fn bring_in_copy(
    folder: &Path,
    compare_id: &str,
    slot: CompareSlotId,
    root: &Path,
) -> Result<BringIn, String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(name);
    let before: BTreeMap<String, String> = serde_json::from_str(
        &fs::read_to_string(manifest_path(root, compare_id, slot)?)
            .map_err(|_| "The copy's record could not be read.".to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let changes = copy_changes(compare_id, slot, root)?;
    let mut touched: Vec<String> = changes.changed.iter().chain(&changes.deleted).cloned().collect();
    if touched.is_empty() {
        return Ok(BringIn::Nothing);
    }
    // Reading a column's changes names the same files, and may: only the writing stops at a link.
    let place = |path: &str| -> Result<PathBuf, String> {
        let full = in_folder(folder, path)?;
        let mut at = folder.to_path_buf();
        for part in path.split('/') {
            at.push(part);
            if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(crate::routine_copy::through_a_link(path));
            }
        }
        Ok(full)
    };
    let yours = crate::routine_copy::changed_by_the_person(&before, &changes, &target, &place)?;
    if !yours.is_empty() {
        return Ok(BringIn::YourChanges(yours));
    }
    crate::routine_copy::put_in(&target, &changes, &target.with_extension("before"), &place, None)?;
    touched.sort();
    Ok(BringIn::Brought(touched))
}

pub fn remove_compare_copies(compare_id: &str, root: &Path) -> Result<(), String> {
    let valid = compare_id
        .strip_prefix("cmp_")
        .is_some_and(|rest| (1..=40).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric()));
    if !valid {
        return Ok(());
    }
    let prefix = format!("{compare_id}-");
    let Ok(entries) = fs::read_dir(root) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else { continue };
        // What a Keep that could not finish set aside can be the only copy of the person's files.
        let set_aside = name_str.ends_with(".before") || name_str.contains(".before-");
        if name_str.starts_with(&prefix) && !set_aside {
            let path = entry.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(())
}

/// Counted as Electron counts it (compare-copies.ts:307, a JavaScript string's length), so a judge reads as much of a
/// change in Japanese as of one in English.
pub fn bounded_copy_diff(text: &str) -> String {
    if text.encode_utf16().count() <= COPY_DIFF_CHARS {
        text.to_owned()
    } else {
        format!("{}\n{COPY_DIFF_CUT}", crate::groups::utf16_prefix(text, COPY_DIFF_CHARS))
    }
}

#[cfg(test)]
thread_local! { static GIT_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) }; }

/// How long one git call may take: a filter of the project's own that never answers would hold up every Keep behind it.
/// One that reads or writes the files themselves gets Electron's 15 minutes (worktrees.ts:57).
fn git_limit(args: &[&str]) -> Duration {
    #[cfg(test)]
    if let Some(limit) = GIT_LIMIT.get() { return limit; }
    let works_on_the_files = matches!(args.first(), Some(&("add" | "apply" | "status"))) || args.starts_with(&["worktree", "add"])
        || args.iter().any(|arg| arg.starts_with("--output="));
    Duration::from_secs(if works_on_the_files { 15 * 60 } else { 2 * 60 })
}

fn run_git_output(args: &[&str], cwd: &Path) -> Result<(i32, Vec<u8>, String), String> {
    let (lock_key, lock_value) = crate::git_quiet::NO_OPTIONAL_LOCKS;
    let limit = git_limit(args);
    let mut command = Command::new("git");
    command.args(["-c", "core.fsmonitor=false"]).args(args).env(lock_key, lock_value)
        .current_dir(crate::child_paths::ordinary(cwd).map_err(|e|e.to_string())?);
    let out = crate::session_import::output_within(&mut command, limit).map_err(|e| if e.kind() == std::io::ErrorKind::TimedOut {
        format!("git {}: took longer than {} s and was stopped.", args.first().unwrap_or(&""), limit.as_secs())
    } else {
        format!("git could not run: {e}")
    })?;
    let code = out.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    Ok((code, out.stdout, stderr))
}

fn run_git_text(args: &[&str], cwd: &Path) -> Result<String, String> {
    let (code, stdout, stderr) = run_git_output(args, cwd)?;
    if code != 0 {
        return Err(if stderr.trim().is_empty() {
            format!("git exited with {code}")
        } else {
            stderr.trim().to_owned()
        });
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

pub fn count_copy_line_changes_with(
    folder: &Path,
    target: &Path,
    root: &Path,
    changes: &CopyChanges,
    mut run_git: impl FnMut(&[&str], &Path) -> Result<String, String>,
) -> Result<(usize, Option<usize>, Option<usize>), String> {
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut counted = false;

    let mut count = |from: &str, to: &str| {
        if let Ok(printed) = run_git(
            &["diff", "--no-index", "--numstat", "--no-color", "--no-ext-diff", "--", from, to],
            root,
        ) {
            for line in printed.split('\n') {
                let mut parts = line.split('\t');
                let (Some(plus), Some(minus)) = (parts.next(), parts.next()) else {
                    continue;
                };
                counted = true;
                if let Ok(n) = plus.trim().parse::<usize>() {
                    added += n;
                }
                if let Ok(n) = minus.trim().parse::<usize>() {
                    removed += n;
                }
            }
        }
    };

    for path in &changes.changed {
        let mine = in_folder(folder, path)?;
        let from_str = if mine.exists() {
            crate::child_paths::text(&mine).map_err(|e|e.to_string())?
        } else {
            EMPTY_FILE.to_owned()
        };
        let to = in_folder(target, path)?;
        count(&from_str, &crate::child_paths::text(&to).map_err(|e|e.to_string())?);
    }
    for path in &changes.deleted {
        let mine = in_folder(folder, path)?;
        count(&crate::child_paths::text(&mine).map_err(|e|e.to_string())?, EMPTY_FILE);
    }

    let files = changes.changed.len() + changes.deleted.len();
    if counted {
        Ok((files, Some(added), Some(removed)))
    } else {
        Ok((files, None, None))
    }
}

pub fn copy_line_changes(
    folder: &Path,
    compare_id: &str,
    slot: CompareSlotId,
    root: &Path,
) -> Result<(usize, Option<usize>, Option<usize>), String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(name);
    let changes = copy_changes(compare_id, slot, root)?;
    count_copy_line_changes_with(folder, &target, root, &changes, |args, cwd| {
        let (_, stdout, _) = run_git_output(args, cwd)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    })
}

fn local_file(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let parts: Vec<&str> = rel_path.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains('\\') || p.contains(':'))
    {
        return Err("A change names a file outside the copy.".into());
    }
    let mut full = root.to_path_buf();
    for part in parts {
        full = full.join(part);
        if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("A changed file is a link, not a local file.".into());
        }
    }
    Ok(full)
}

pub fn copy_diff(
    folder: &Path,
    compare_id: &str,
    slot: CompareSlotId,
    root: &Path,
    base: Option<&str>,
) -> Result<String, String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(name);
    if !fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
        return Err("The column's copy is no longer here.".into());
    }
    if let Some(b) = base
        && !is_commit_sha(b)
    {
        return Err("The comparison's starting point is missing.".into());
    }

    let before: Option<BTreeMap<String, String>> = if base.is_none() {
        let raw = fs::read_to_string(manifest_path(root, compare_id, slot)?)
            .map_err(|_| "The copy's record could not be read.".to_string())?;
        Some(serde_json::from_str(&raw).map_err(|e| e.to_string())?)
    } else {
        None
    };

    // (added, deleted)
    let mut files: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    let flags = ["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-relative"];

    if let Some(b) = base {
        let mut args = vec!["diff"];
        args.extend_from_slice(&flags);
        args.extend_from_slice(&["--name-status", "-z", b, "--"]);
        let out = run_git_text(&args, &target)?;
        let entries: Vec<&[u8]> = out.as_bytes().split(|&byte| byte == 0).collect();
        let mut i = 0;
        while i + 1 < entries.len() {
            let kind = String::from_utf8_lossy(entries[i]);
            let path = String::from_utf8_lossy(entries[i + 1]);
            if !matches!(kind.as_ref(), "A" | "M" | "D" | "T") || path.is_empty() {
                return Err("The column's changes could not be read.".into());
            }
            files.insert(path.into_owned(), (kind == "A", kind == "D"));
            i += 2;
        }
        let untracked = run_git_text(&["ls-files", "--others", "--exclude-standard", "-z"], &target)?;
        for entry in untracked.as_bytes().split(|&byte| byte == 0) {
            if entry.is_empty() {
                continue;
            }
            let path = String::from_utf8_lossy(entry).into_owned();
            files.insert(path, (true, false));
        }
    } else {
        let before = before.as_ref().unwrap();
        let now = hash_tree_opts(&target, true).map_err(|e| e.to_string())?;
        for (path, h) in &now {
            if before.get(path) != Some(h) {
                files.insert(path.clone(), (!before.contains_key(path), false));
            }
        }
        for path in before.keys() {
            if !now.contains_key(path) {
                files.insert(path.clone(), (false, true));
            }
        }
    }

    let mut text = String::new();
    for (path, (added, deleted)) in files {
        if text.encode_utf16().count() > COPY_DIFF_CHARS {
            break;
        }
        let file = local_file(&target, &path)?;
        let source = if before.is_none() || added {
            PathBuf::from(EMPTY_FILE)
        } else {
            local_file(folder, &path)?
        };
        let check_source = || -> Result<(), String> {
            if let Some(b) = &before
                && !added
                && hash_of(&source).ok().as_ref() != b.get(&path)
            {
                return Err("The source changed after the column was copied, so its original diff cannot be read.".into());
            }
            Ok(())
        };
        check_source()?;

        let too_big_file = fs::metadata(&file).is_ok_and(|m| m.len() > MAX_COPIED_FILE_BYTES);
        let patch = if too_big_file {
            "File too large; contents not shown.".to_owned()
        } else if let Some(b) = base
            && !added
        {
            let literal = format!(":(literal){path}");
            let mut args = vec!["diff"];
            args.extend_from_slice(&flags);
            args.extend_from_slice(&[b, "--", &literal]);
            run_git_text(&args, &target)?
        } else {
            let from_arg = if added {
                EMPTY_FILE.to_owned()
            } else {
                crate::child_paths::text(&source).map_err(|e|e.to_string())?
            };
            let to_arg = if deleted {
                EMPTY_FILE.to_owned()
            } else {
                crate::child_paths::text(&file).map_err(|e|e.to_string())?
            };
            let mut args = vec!["-c", "core.autocrlf=false", "-c", "core.safecrlf=false", "diff"];
            args.extend_from_slice(&flags);
            args.extend_from_slice(&["--no-index", "--", &from_arg, &to_arg]);
            let (code, stdout, stderr) = run_git_output(&args, &target)?;
            let out_str = String::from_utf8_lossy(&stdout).into_owned();
            if code == 0 {
                out_str
            } else if code == 1 && !out_str.is_empty() && stderr.trim().is_empty() {
                out_str
            } else {
                return Err(if stderr.trim().is_empty() {
                    format!("git diff exited with {code}")
                } else {
                    stderr.trim().to_owned()
                });
            }
        };
        check_source()?;

        let is_binary = patch.contains('\0')
            || patch.lines().any(|l| {
                l.starts_with("Binary files ") || l.starts_with("GIT binary patch") || l.starts_with("Binary file;")
            });
        let body = if is_binary {
            "Binary file; contents not shown.".to_owned()
        } else if patch == "File too large; contents not shown." {
            patch
        } else {
            let modes: Vec<&str> = patch
                .lines()
                .filter(|l| {
                    l.starts_with("old mode ")
                        || l.starts_with("new mode ")
                        || l.starts_with("new file mode ")
                        || l.starts_with("deleted file mode ")
                })
                .collect();
            let hunk = patch
                .lines()
                .position(|l| l.starts_with("@@ "))
                .map(|idx| patch.lines().skip(idx).collect::<Vec<_>>().join("\n"))
                .unwrap_or_default();
            let mut parts = Vec::new();
            if !modes.is_empty() {
                parts.push(modes.join("\n"));
            }
            if !hunk.is_empty() {
                parts.push(hunk);
            }
            parts.join("\n")
        };

        let tag = if added {
            " (added)"
        } else if deleted {
            " (deleted)"
        } else {
            ""
        };
        let quoted_path = serde_json::to_string(&path).unwrap_or_else(|_| format!("\"{path}\""));
        text.push_str(&format!("File {quoted_path}{tag}:\n{body}\n\n"));
    }

    Ok(bounded_copy_diff(text.trim()))
}

// ---- Git worktrees for compare columns (outside the project folder) ------------------------------------------------

/// Whether the folder is a repository's top, as Electron asks it (`probe`). One inside a repository is copied instead: a
/// column in a worktree works at the top of the whole repository, and its answer can land where the person has not looked.
pub fn is_git_repo(folder: &Path) -> bool {
    crate::changes::repository(folder) == Some(true)
}

pub fn git_head(folder: &Path) -> Option<String> {
    let sha = run_git_text(&["rev-parse", "HEAD"], folder).ok()?;
    let trimmed = sha.trim().to_owned();
    is_commit_sha(&trimmed).then_some(trimmed)
}

pub fn ensure_compare_worktree(
    folder: &Path,
    compare_id: &str,
    slot: CompareSlotId,
    root: &Path,
    base: Option<&str>,
) -> Result<PathBuf, String> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(name);
    if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
        return Ok(target);
    }
    let target_str=crate::child_paths::text(&target).map_err(|e|e.to_string())?;
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut args = vec!["worktree", "add", "--detach", &target_str];
    if let Some(b) = base {
        args.push(b);
    }
    run_git_text(&args, folder)?;
    Ok(target)
}

pub fn discard_compare_worktrees(
    folder: &Path,
    compare_id: &str,
    slots: &[CompareSlotId],
    root: &Path,
) {
    // Special case (a-kept-comparison-leaves-no-branches): read git's worktree record before pruning/removing
    // so the `locust/compare-*` branch is still deleted even if the worktree folder was already removed.
    let porcelain = run_git_text(&["worktree", "list", "--porcelain"], folder).unwrap_or_default();
    let mut branches = Vec::new();
    for &slot in slots {
        if let Ok(name) = safe_name(compare_id, slot) {
            let target = root.join(&name);
            let Ok(target_str)=crate::child_paths::text(&target) else{continue;};
            let recorded = crate::worktrees::recorded_branch_of(&porcelain, &target);
            // Only the names a column's branch is ever given are its own: `locust/<id>-<slot>`, and Electron's two
            // (worktree-name.ts `branchNameFor`, `distinctBranchNameFor`). A column starts on no branch, so any other
            // `locust/` one it was switched to is the person's, one that begins with the column's name included. So is
            // one with such a name that git does not record this column on: none is ever guessed at.
            let id = name.to_lowercase();
            let own = [format!("locust/{name}"), format!("locust/compare-{id}"), format!("locust/compare-{id}-{id}")];
            if own.contains(&recorded) {
                branches.push(recorded);
            }
            let _ = run_git_text(&["worktree", "remove", "--force", &target_str], folder);
        }
    }
    let _ = run_git_text(&["worktree", "prune"], folder);
    for branch in branches {
        let _ = run_git_text(&["branch", "-D", &branch], folder);
    }
}

/// The same where the project's folder is not at hand (Trash emptied): a column's own copy says which repository it is
/// a worktree of. Plain copies belong to none, and nothing is done for them.
pub fn discard_compare_worktrees_of(compare_id: &str, slots: &[CompareSlotId], root: &Path) {
    let repository = slots.iter().find_map(|&slot| {
        let target = root.join(safe_name(compare_id, slot).ok()?);
        // Only a worktree of its own has a `.git` file: a plain copy could stand inside someone else's repository.
        if !target.join(".git").is_file() {
            return None;
        }
        let said = run_git_text(&["rev-parse", "--path-format=absolute", "--git-common-dir"], &target).ok()?;
        Some(PathBuf::from(said.trim())).filter(|dir| dir.is_dir())
    });
    if let Some(repository) = repository {
        discard_compare_worktrees(&repository, compare_id, slots, root);
    }
}

/// The page name that can be read in this column's copy, then in the folder after Keep (`compare-page-path.ts`).
pub fn compare_page_path(requested: &str, copy: &Path) -> Option<String> {
    let req_path = Path::new(requested);
    if !req_path.is_absolute() {
        return Some(requested.to_owned());
    }
    let rel = req_path.strip_prefix(copy).ok()?;
    if rel.as_os_str().is_empty() {
        return None;
    }
    if rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return None;
    }
    Some(rel.to_string_lossy().into_owned())
}

/// Resolves a column's HTML page for preview: checks its copy first, refuses non-kept columns after Keep,
/// and falls back to the workspace folder for the kept column alone (`main/index.ts:6948`).
pub fn resolve_compare_page_path(
    requested: &str,
    folder: &Path,
    compare: &crate::compare::Compare,
    slot: CompareSlotId,
    copy_root: &Path,
) -> Result<PathBuf, String> {
    let name = safe_name(&compare.compare_id, slot)?;
    let modern_copy = copy_root.join(&name);
    let legacy_copy = folder.join(".locust").join("compare").join(&name);
    let copy = if compare.changes_in == Some(crate::compare::ChangesIn::Copy) || modern_copy.exists() {
        modern_copy.clone()
    } else {
        legacy_copy
    };
    let Some(column_path) = compare_page_path(requested, &modern_copy)
        .or_else(|| compare_page_path(requested, &copy))
    else {
        return Ok(PathBuf::from(requested));
    };
    let in_copy = copy.join(&column_path);
    if in_copy.is_file() {
        return Ok(in_copy);
    }
    if compare.kept.as_ref().is_some_and(|k| k.slot != slot) {
        return Err(
            "Its copy was removed when you kept another model, so this page is no longer on this computer."
                .into(),
        );
    }
    Ok(folder.join(column_path))
}

/// What a comparison's copy counts and brings in: everything but what a tool made (Electron's NOT_BYPRODUCTS, 0.451).
/// In Auto a column runs its code, and a one-line fix counted a second file, its `__pycache__`, which Keep would have
/// put in the person's folder. Narrow on purpose: `dist/` or `build/` can be real source.
pub const NOT_BYPRODUCTS: [&str; 7] = [
    ".",
    ":(exclude,glob)**/__pycache__/**",
    ":(exclude,glob)**/*.pyc",
    ":(exclude,glob)**/.pytest_cache/**",
    ":(exclude,glob)**/.mypy_cache/**",
    ":(exclude,glob)**/.ruff_cache/**",
    ":(exclude,glob)**/node_modules/**",
];

/// Never runs a program the repository's config names to draw a diff.
/// The prefixes are said out loud: with the person's `diff.noprefix` on, `git apply` took the first folder's name for one
/// and put `src/new.ts` in the top folder.
const PLAIN_DIFF: [&str; 5] = ["--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/"];

/// "+12 -3 in 2 files" from `git diff --numstat`; a binary file ("-") counts as a file with no lines (treeChangesOf).
pub fn tree_changes_of(numstat: &str) -> (usize, usize, usize) {
    let (mut files, mut added, mut removed) = (0, 0, 0);
    for line in numstat.lines() {
        let mut parts = line.split('\t');
        let (plus, minus, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
        if path.is_none_or(str::is_empty) {
            continue;
        }
        files += 1;
        added += plus.parse::<usize>().unwrap_or(0);
        removed += minus.parse::<usize>().unwrap_or(0);
    }
    (files, added, removed)
}

/// Where a worktree column was cut from: the comparison's recorded base, a commit.
fn worktree_base(base: Option<&str>) -> Result<&str, String> {
    base.filter(|b| is_commit_sha(b)).ok_or_else(|| "The comparison's starting point is missing.".to_string())
}

/// What a worktree column changed, saved or not, new files included, and nothing a tool made (Electron's
/// `changes`). Staging everything in the column's own index is what lets new files count.
pub fn compare_worktree_changes(compare_id: &str, slot: CompareSlotId, root: &Path, base: Option<&str>) -> Result<(usize, usize, usize), String> {
    let target = root.join(safe_name(compare_id, slot)?);
    let base = worktree_base(base)?;
    run_git_text(&["add", "-A"], &target)?;
    let mut args = vec!["diff"];
    args.extend_from_slice(&PLAIN_DIFF);
    args.extend_from_slice(&["--cached", "--numstat", base, "--"]);
    args.extend_from_slice(&NOT_BYPRODUCTS);
    Ok(tree_changes_of(&run_git_text(&args, &target)?))
}

/// Both gone, or both the same file: the same bytes, and to be run or not alike.
fn same_file(mine: &Path, theirs: &Path) -> bool {
    match (fs::symlink_metadata(mine), fs::symlink_metadata(theirs)) {
        (Ok(a), Ok(b)) if a.is_file() && b.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if (a.permissions().mode() ^ b.permissions().mode()) & 0o100 != 0 {
                    return false;
                }
            }
            a.len() == b.len() && matches!((crate::routine_copy::hash_of(mine), crate::routine_copy::hash_of(theirs)), (Ok(a), Ok(b)) if a == b)
        }
        (Ok(a), Ok(b)) if a.is_symlink() && b.is_symlink() => matches!((fs::read_link(mine), fs::read_link(theirs)), (Ok(a), Ok(b)) if a == b),
        (Err(a), Err(b)) => a.kind() == std::io::ErrorKind::NotFound && b.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Whether `rel` is there under exactly these names, its folders' too: a disk that takes `Docs/Notes.md` for
/// `docs/notes.md` answers for both.
fn spelled_so(root: &Path, rel: &str) -> bool {
    let mut at = root.to_path_buf();
    rel.split('/').all(|name| {
        let listed = fs::read_dir(&at).is_ok_and(|entries| entries.flatten().any(|entry| entry.file_name() == name));
        at.push(name);
        listed
    })
}

/// Why a column's changes were not put into the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotBrought {
    /// The folder has moved on, so they no longer apply: git's reason. Nothing was put in.
    NoLongerFits(String),
    /// They could not be read or compared. Nothing was put in.
    Failed(String),
    /// Putting them in was cut short, and some of them are in the folder.
    PartlyIn(String),
}

impl From<String> for NotBrought {
    fn from(why: String) -> Self { Self::Failed(why) }
}

impl std::fmt::Display for NotBrought {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::NoLongerFits(why) | Self::Failed(why) | Self::PartlyIn(why)) = self;
        f.write_str(why)
    }
}

/// A name git gives that is not text. Read as if it were, it names a file that is nowhere, in the copy or the folder:
/// Keep would take it for one already brought in, and remove the only copy there is.
pub const UNREADABLE_NAME: &str = "One of its files has a name that cannot be read as text.";

/// The files git names between NUL bytes.
fn names_of(listed: &[u8]) -> Result<Vec<String>, String> {
    listed.split(|&b| b == 0).filter(|name| !name.is_empty())
        .map(|name| std::str::from_utf8(name).map(str::to_owned).map_err(|_| UNREADABLE_NAME.to_owned())).collect()
}

/// Keep this one, for a column that worked in a git worktree (Electron's `bringIn`): its changes from where it was cut
/// go into the folder uncommitted, as a teammate editing the folder leaves them. It refuses, touching nothing, when the
/// person has changed a file it changes (`YourChanges`), or when the folder has moved on so the change no longer
/// applies (an error carrying git's reason). Never a file copied over the person's own: `git apply --check` first.
pub fn bring_in_compare_worktree(folder: &Path, compare_id: &str, slot: CompareSlotId, root: &Path, base: Option<&str>) -> Result<BringIn, NotBrought> {
    let name = safe_name(compare_id, slot)?;
    let target = root.join(&name);
    let base = worktree_base(base)?;
    run_git_text(&["add", "-A"], &target)?;
    // Both names of a file it moved: the person may have changed the one it moved away.
    let mut changed = vec!["diff", "--cached", "--name-only", "--no-renames", "-z", base, "--"];
    changed.extend_from_slice(&NOT_BYPRODUCTS);
    // A diff git could not make is a refusal, never "nothing changed": Keep would remove the column's work.
    let (code, out, stderr) = run_git_output(&changed, &target)?;
    if code != 0 {
        return Err(NotBrought::Failed(if stderr.trim().is_empty() { format!("git exited with {code}") } else { stderr.trim().to_owned() }));
    }
    let files = names_of(&out)?;
    if files.is_empty() {
        return Ok(BringIn::Nothing);
    }
    // Already as the copy has it: an earlier Keep wrote it, and Locust ended before it could record that it had.
    // Two names that differ only in their capitals are one file to such a disk, so there the names are read as they are
    // written. Git cannot bring that change in on it, and says so: nothing is marked kept, and the copy stays.
    // Git's names are from the repository's top, and the folder may be one inside it. From there too: from a folder
    // inside, `git apply` skips every file outside that folder and says it is done.
    let top = PathBuf::from(run_git_text(&["rev-parse", "--show-toplevel"], folder)?.trim_end_matches(['\r', '\n']));
    let mut names = std::collections::HashMap::<String, usize>::new();
    for path in &files { *names.entry(path.to_lowercase()).or_default() += 1; }
    let (there, coming): (Vec<&String>, Vec<&String>) = files.iter().partition(|path| {
        matches!((in_folder(&top, path), in_folder(&target, path)), (Ok(mine), Ok(theirs))
            if (names[&path.to_lowercase()] == 1 || spelled_so(&top, path) == spelled_so(&target, path)) && same_file(&mine, &theirs))
    });
    if coming.is_empty() {
        return Ok(BringIn::Brought(files));
    }
    let changed_there = || -> Result<Vec<String>, String> {
        let status = run_git_text(&["status", "--porcelain", "-z", "--untracked-files=all"], folder)?;
        Ok(crate::worktrees::status_entries_of(&status).into_iter().map(|(_, path)| path).filter(|p| coming.contains(&p)).collect())
    };
    let yours = changed_there()?;
    if !yours.is_empty() {
        return Ok(BringIn::YourChanges(yours));
    }
    // A patch file, not a pipe: a big change must not meet a buffer limit.
    let git_dir = PathBuf::from(run_git_text(&["rev-parse", "--absolute-git-dir"], folder)?.trim());
    let patch = git_dir.join(format!("locust-bring-in-{name}.patch"));
    let patch_str=crate::child_paths::text(&patch).map_err(|e|e.to_string())?;
    let output = format!("--output={patch_str}");
    let left_out: Vec<String> = there.iter().map(|path| format!(":(top,exclude,literal){path}")).collect();
    let result = (|| -> Result<(), NotBrought> {
        let mut diff = vec!["diff"];
        diff.extend_from_slice(&PLAIN_DIFF);
        diff.extend_from_slice(&["--cached", "--binary", "--no-renames", output.as_str(), base, "--"]);
        diff.extend_from_slice(&NOT_BYPRODUCTS);
        diff.extend(left_out.iter().map(String::as_str));
        run_git_text(&diff, &target)?;
        let (code, _, stderr) = run_git_output(&["apply", "--check", &patch_str], &top)?;
        if code != 0 {
            return Err(NotBrought::NoLongerFits(if stderr.trim().is_empty() { format!("git exited with {code}") } else { stderr.trim().to_owned() }));
        }
        // Git writes file by file: one that ends part-way has put some in. None of them was changed here before.
        run_git_text(&["apply", &patch_str], &top).map(|_| ()).map_err(|why| match changed_there() {
            Ok(now) if now.is_empty() => NotBrought::Failed(why),
            _ => NotBrought::PartlyIn(why),
        })
    })();
    let _ = fs::remove_file(&patch);
    result?;
    Ok(BringIn::Brought(files))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "locust-cmp-copy-{name}-{}-{}",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_column_is_never_brought_in_through_a_link() {
        let (folder, root, away) = (temp_dir("link-src"), temp_dir("link-root"), temp_dir("link-away"));
        std::os::unix::fs::symlink(&away, folder.join("notes")).unwrap();
        let copy = make_compare_copy(&folder, "cmp_link1", CompareSlotId::A, &root, None).unwrap();
        let _ = fs::remove_file(copy.join("notes"));
        fs::create_dir_all(copy.join("notes")).unwrap();
        fs::write(copy.join("notes/a.txt"), "planted\n").unwrap();
        let refused = bring_in_copy(&folder, "cmp_link1", CompareSlotId::A, &root).unwrap_err();
        assert!(refused.starts_with("notes/a.txt goes through a link in your folder"), "{refused}");
        assert_eq!(fs::read_dir(&away).unwrap().count(), 0);
        for dir in [&folder, &root, &away] {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn closing_a_comparison_leaves_what_an_unfinished_keep_set_aside() {
        let root = temp_dir("aside-root");
        for name in ["cmp_aside1-a", "cmp_aside1-a.before", "cmp_aside1-b.before-12"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("0"), "words\n").unwrap();
        }
        remove_compare_copies("cmp_aside1", &root).unwrap();
        assert!(!root.join("cmp_aside1-a").exists());
        assert!(root.join("cmp_aside1-a.before/0").is_file() && root.join("cmp_aside1-b.before-12/0").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn job250_git_empty_operand_is_platform_specific() {
        assert_eq!(empty_file(true), "NUL");
        assert_eq!(empty_file(false), "/dev/null");
        assert_eq!(EMPTY_FILE, if cfg!(windows) { "NUL" } else { "/dev/null" });
    }

    #[test]
    fn job250_added_and_deleted_copy_files_are_read_by_real_git() {
        let folder = temp_dir("empty-operand-src");
        let root = temp_dir("empty-operand-copy");
        fs::write(folder.join("gone.txt"), "first\nsecond\n").unwrap();
        let copy = make_compare_copy(&folder, "cmp_empty1", CompareSlotId::B, &root, None).unwrap();
        fs::remove_file(copy.join("gone.txt")).unwrap();
        fs::write(copy.join("new.txt"), "one\ntwo\nthree\n").unwrap();

        let patch = copy_diff(&folder, "cmp_empty1", CompareSlotId::B, &root, None).unwrap();
        assert!(patch.contains("-first") && patch.contains("-second"));
        assert!(patch.contains("+one") && patch.contains("+two") && patch.contains("+three"));
        assert_eq!(copy_line_changes(&folder, "cmp_empty1", CompareSlotId::B, &root).unwrap(),
                   (2, Some(3), Some(2)));
        assert_eq!(fs::read_to_string(folder.join("gone.txt")).unwrap(), "first\nsecond\n");
        assert!(!folder.join("new.txt").exists());

        let _ = fs::remove_dir_all(&folder);
        let _ = fs::remove_dir_all(&root);
    }

    /// The folder a comparison's copies really go to, asked in a process of its own: the environment is the whole process's.
    #[test]
    fn the_folder_for_copies_is_read_from_the_environment() {
        const CHILD: &str = "LOCUST_TEST_COMPARE_ROOT_CHILD";
        let dir = temp_dir("env-real");
        let named = dir.join("elsewhere");
        if std::env::var_os(CHILD).is_some() {
            println!("ROOT={}", compare_root(&Store::new(dir.join("native"), dir.join("electron")).unwrap()).display());
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let asked = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "compare_copies::tests::the_folder_for_copies_is_read_from_the_environment", "--nocapture"])
            .env(CHILD, "1").env(COMPARE_ROOT_ENV, &named).output().unwrap();
        let said = String::from_utf8_lossy(&asked.stdout);
        assert!(asked.status.success() && said.contains(&format!("ROOT={}", named.display())), "{said}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_compare_root_follows_the_environment() {
        let def = PathBuf::from("/tmp/native-data");
        assert_eq!(compare_root_from(&def, None), def.join("compare"));
        assert_eq!(compare_root_from(&def, Some("")), def.join("compare"));
        assert_eq!(compare_root_from(&def, Some("  ")), def.join("compare"));
        assert_eq!(
            compare_root_from(&def, Some("  /tmp/drive-scratch/compare  ")),
            PathBuf::from("/tmp/drive-scratch/compare")
        );

        let src = temp_dir("env-src");
        let root = temp_dir("env-root");
        fs::write(src.join("page.html"), "<h1>was</h1>\n").unwrap();
        let copy = make_compare_copy(&src, "cmp_drive1", CompareSlotId::A, &root, None).unwrap();
        assert!(copy.starts_with(&root));
        fs::write(copy.join("page.html"), "<h1>now</h1>\n").unwrap();
        assert_eq!(
            copy_changes("cmp_drive1", CompareSlotId::A, &root).unwrap(),
            CopyChanges { changed: vec!["page.html".into()], deleted: vec![] }
        );
        assert_eq!(
            bring_in_copy(&src, "cmp_drive1", CompareSlotId::A, &root).unwrap(),
            BringIn::Brought(vec!["page.html".into()])
        );
        assert_eq!(fs::read_to_string(src.join("page.html")).unwrap(), "<h1>now</h1>\n");
        remove_compare_copies("cmp_drive1", &root).unwrap();
        assert!(!copy.exists());

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_compare_column_works_outside_the_folder() {
        let project = temp_dir("wt-proj");
        let elsewhere = temp_dir("wt-root");
        run_git_text(&["init", "-q", "-b", "main"], &project).unwrap();
        run_git_text(&["config", "user.email", "smoke@locust.test"], &project).unwrap(); // made-up test address; public-guard: allow
        run_git_text(&["config", "user.name", "Locust smoke"], &project).unwrap();
        fs::write(project.join("index.html"), "<h1>Todo</h1>\n").unwrap();
        run_git_text(&["add", "-A"], &project).unwrap();
        run_git_text(&["commit", "-q", "-m", "first"], &project).unwrap();

        let column = ensure_compare_worktree(&project, "cmp_abc123", CompareSlotId::B, &elsewhere, None).unwrap();
        let project_canon = project.canonicalize().unwrap();
        let column_canon = column.canonicalize().unwrap();
        let elsewhere_canon = elsewhere.canonicalize().unwrap();
        assert!(!column_canon.starts_with(&project_canon));
        assert!(column_canon.starts_with(&elsewhere_canon));
        assert!(fs::read_to_string(column.join("index.html")).unwrap().contains("Todo"));
        let listed = run_git_text(&["worktree", "list", "--porcelain"], &project).unwrap();
        // Git lists its child-program spelling; verify the actual recorded directory,
        // not a raw substring of the retained canonical path.
        assert!(listed.lines().filter_map(|line|line.strip_prefix("worktree ")).any(|path|Path::new(path).canonicalize().ok().as_ref()==Some(&column_canon)));

        discard_compare_worktrees(&project, "cmp_abc123", &[CompareSlotId::B], &elsewhere);
        let _ = fs::remove_dir_all(&project);
        let _ = fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn copy_diff_reads_git_and_plain_copies() {
        // Plain copy + source changed refusal + oversized file + unsafe path
        let folder = temp_dir("diff-plain-src");
        let root = temp_dir("diff-plain-root");
        fs::write(folder.join("sum.js"), "export const sum = (a, b) => a - b\n").unwrap();
        fs::write(folder.join("old.txt"), "remove this\n").unwrap();

        let copy = make_compare_copy(&folder, "cmp_plain1", CompareSlotId::B, &root, None).unwrap();
        assert_eq!(copy_diff(&folder, "cmp_plain1", CompareSlotId::B, &root, None).unwrap(), "");

        fs::write(copy.join("sum.js"), "export const sum = (a, b) => a + b\n").unwrap();
        fs::write(copy.join("new.txt"), "new work\n").unwrap();
        fs::remove_file(copy.join("old.txt")).unwrap();

        let patch = copy_diff(&folder, "cmp_plain1", CompareSlotId::B, &root, None).unwrap();
        assert!(patch.contains("-export const sum = (a, b) => a - b"));
        assert!(patch.contains("+export const sum = (a, b) => a + b"));
        assert!(patch.contains("File \"new.txt\" (added):"));
        assert!(patch.contains("File \"old.txt\" (deleted):"));
        assert!(!patch.contains(&*copy.to_string_lossy()));
        assert!(!patch.contains(&*folder.to_string_lossy()));

        let (files, added, removed) = copy_line_changes(&folder, "cmp_plain1", CompareSlotId::B, &root).unwrap();
        assert_eq!(files, 3);
        assert!(added.is_some() && removed.is_some());

        // Moving source refuses diff
        fs::write(folder.join("sum.js"), "the person's newer code\n").unwrap();
        let err = copy_diff(&folder, "cmp_plain1", CompareSlotId::B, &root, None).unwrap_err();
        assert!(err.contains("source changed"));

        let _ = fs::remove_dir_all(&folder);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn kept_comparison_leaves_no_branches_even_if_folder_removed_first() {
        let folder = temp_dir("kept-branches-repo");
        let root = temp_dir("kept-branches-root");
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(crate::child_paths::ordinary(&folder).unwrap())
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "smoke@locust.test"]);
        git(&["config", "user.name", "Locust smoke"]);
        fs::write(folder.join("NOTES.md"), "# notes\n").unwrap();
        git(&["add", "NOTES.md"]);
        git(&["commit", "-q", "-m", "first"]);

        let base = git_head(&folder).unwrap();
        let wt_a = ensure_compare_worktree(&folder, "cmp_x", CompareSlotId::A, &root, Some(&base)).unwrap();
        let wt_b = ensure_compare_worktree(&folder, "cmp_x", CompareSlotId::B, &root, Some(&base)).unwrap();
        run_git_text(&["checkout", "-q", "-b", "locust/cmp_x-a"], &wt_a).unwrap();
        run_git_text(&["checkout", "-q", "-b", "locust/cmp_x-b"], &wt_b).unwrap();
        let branches_before = run_git_text(&["branch", "--format=%(refname:short)"], &folder).unwrap();
        assert!(branches_before.lines().any(|b| b.starts_with("locust/cmp_x-")));

        // Simulate folder removed before discard
        fs::remove_dir_all(&wt_a).unwrap();
        discard_compare_worktrees(&folder, "cmp_x", &[CompareSlotId::A, CompareSlotId::B], &root);
        let branches_after = run_git_text(&["branch", "--format=%(refname:short)"], &folder).unwrap();
        assert_eq!(branches_after.lines().collect::<Vec<_>>(), vec!["main"]);

        let _ = fs::remove_dir_all(&folder);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kept_page_forgets_its_removed_copy() {
        let root = temp_dir("kept-page");
        let folder = root.join("folder");
        let copy = root.join("copy-a");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("index.html"), "<h1>kept</h1>").unwrap();

        assert_eq!(compare_page_path("site/index.html", &copy), Some("site/index.html".into()));
        assert_eq!(
            compare_page_path(&copy.join("site").join("index.html").to_string_lossy(), &copy),
            // Electron a-kept-page-forgets-its-removed-copy.test.ts:22
            // expects path.join("site", "index.html"), not a URL slash.
            // The first (already-relative) case above must still keep its original words.
            Some(Path::new("site").join("index.html").to_string_lossy().into_owned())
        );
        assert_eq!(compare_page_path(&root.join("index.html").to_string_lossy(), &copy), None);
        assert_eq!(
            compare_page_path(&root.join("copy-a-other").join("index.html").to_string_lossy(), &copy),
            None
        );
        assert_eq!(
            compare_page_path(&copy.join("..notes.html").to_string_lossy(), &copy),
            Some("..notes.html".into())
        );

        let cmp = crate::compare::Compare {
            compare_id: "cmp_page1".into(),
            teammate_id: None,
            prompt: "Build a page".into(),
            created_at: "2026-11-13T00:00:00.000Z".into(),
            slots: vec![
                crate::compare::CompareSlot {
                    slot: CompareSlotId::A,
                    route: crate::compare::CompareRoute::new("codex", "m1"),
                    mission_ids: vec!["m_a".into()],
                    refused: None,
                    retried: Vec::new(),
                    folder: None,
                },
                crate::compare::CompareSlot {
                    slot: CompareSlotId::B,
                    route: crate::compare::CompareRoute::new("claude", "m2"),
                    mission_ids: vec!["m_b".into()],
                    refused: None,
                    retried: Vec::new(),
                    folder: None,
                },
            ],
            changes: true,
            changes_in: Some(crate::compare::ChangesIn::Copy),
            blind: false,
            kept: Some(crate::compare::CompareKept {
                slot: CompareSlotId::A,
                at: "2026-11-13T00:01:00.000Z".into(),
                brought: Some(vec!["index.html".into()]),
            }),
            judge: None,
            base: None,
            rerun_of: None,
            reruns: Vec::new(),
            settled: false,
            point_drafts: Vec::new(),
        };
        let copy_root = root.join("copies");
        let requested_a = copy_root.join("cmp_page1-a").join("index.html");
        let resolved_a = resolve_compare_page_path(
            &requested_a.to_string_lossy(),
            &folder,
            &cmp,
            CompareSlotId::A,
            &copy_root,
        )
        .unwrap();
        assert_eq!(resolved_a, folder.join("index.html"));

        let requested_b = copy_root.join("cmp_page1-b").join("index.html");
        let err_b = resolve_compare_page_path(
            &requested_b.to_string_lossy(),
            &folder,
            &cmp,
            CompareSlotId::B,
            &copy_root,
        )
        .unwrap_err();
        assert!(err_b.contains("removed when you kept another model"));

        let _ = fs::remove_dir_all(&root);
    }
}

/// Electron's a-kept-column-brings-its-changes-in.test.ts, against real git: a comparison that edits gives each column
/// its own worktree, cut from the person's last commit, and Keep this one puts the kept column's changes into the
/// folder uncommitted.
#[cfg(test)]
mod worktree_keep_tests {
    use super::*;

    struct Two {
        root: PathBuf,
        folder: PathBuf,
        copies: PathBuf,
        base: String,
        a: PathBuf,
    }
    impl Drop for Two {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn git(args: &[&str], cwd: &Path) -> String {
        let out = std::process::Command::new("git").args(args).current_dir(crate::child_paths::ordinary(cwd).unwrap()).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A repository and two columns' copies: A fixed cart.py and added notes.md; B rewrote README.md.
    fn two_columns() -> Two {
        let root = std::env::temp_dir().join(format!("locust-bring-in-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let (folder, copies) = (root.join("project"), root.join("compare"));
        fs::create_dir_all(&folder).unwrap();
        git(&["init", "-q", "-b", "main"], &folder);
        // The made-up repository's fixture specifies exact LF bytes.
        // Do not let the host Git's core.autocrlf rewrite them on checkout.
        git(&["config", "core.autocrlf", "false"], &folder);
        git(&["config", "user.email", "person@locust.test"], &folder); // public-guard: allow
        git(&["config", "user.name", "The person"], &folder);
        fs::write(folder.join("cart.py"), "def total(items):\n    return 0\n").unwrap();
        fs::write(folder.join("README.md"), "mine\n").unwrap();
        git(&["add", "."], &folder);
        git(&["commit", "-q", "-m", "first"], &folder);
        let base = git(&["rev-parse", "HEAD"], &folder).trim().to_owned();
        let a = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, Some(&base)).unwrap();
        let b = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::B, &copies, Some(&base)).unwrap();
        fs::write(a.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
        fs::write(a.join("notes.md"), "summed items\n").unwrap();
        fs::write(b.join("README.md"), "rewritten\n").unwrap();
        Two { root, folder, copies, base, a }
    }

    /// Read from the folder, a file at the repository's top was in neither place, so its removal counted as made.
    #[test]
    fn a_column_of_a_folder_inside_a_repository_brings_in_what_it_removed_at_the_top() {
        let t = two_columns();
        let inside = t.folder.join("inside");
        fs::create_dir(&inside).unwrap();
        fs::remove_file(t.a.join("README.md")).unwrap();
        let brought = bring_in_compare_worktree(&inside, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap();
        assert!(matches!(&brought, BringIn::Brought(files) if files.len() == 3), "{brought:?}");
        assert!(!t.folder.join("README.md").exists());
        assert_eq!(fs::read_to_string(t.folder.join("notes.md")).unwrap(), "summed items\n");
        // Asked again after Locust ended there, it is already in.
        assert_eq!(bring_in_compare_worktree(&inside, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), brought);
    }

    fn status(folder: &Path) -> Vec<String> {
        let mut lines: Vec<String> = git(&["status", "--porcelain"], folder).lines().map(str::to_owned).collect();
        lines.sort();
        lines
    }

    #[test]
    fn counts_what_each_copy_changed_saved_or_not_new_files_included() {
        let t = two_columns();
        assert_eq!(compare_worktree_changes("cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), (2, 2, 1));
        assert_eq!(compare_worktree_changes("cmp_1", CompareSlotId::B, &t.copies, Some(&t.base)).unwrap(), (1, 1, 1));
    }

    #[test]
    fn the_persons_own_way_of_showing_a_diff_does_not_move_what_is_kept() {
        for (name, value) in [("diff.noprefix", "true"), ("diff.mnemonicPrefix", "true")] {
            let t = two_columns();
            git(&["config", name, value], &t.folder);
            fs::create_dir_all(t.a.join("docs/deep")).unwrap();
            fs::write(t.a.join("docs/deep/new.md"), "new\n").unwrap();
            assert!(matches!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), BringIn::Brought(_)), "{name}");
            assert_eq!(fs::read_to_string(t.folder.join("docs/deep/new.md")).unwrap(), "new\n", "{name}");
            assert!(!t.folder.join("deep").exists(), "{name}");
        }
    }

    #[test]
    fn puts_the_kept_copys_changes_into_the_folder_uncommitted_and_nothing_of_the_others() {
        let t = two_columns();
        let head = git(&["rev-parse", "HEAD"], &t.folder);
        assert_eq!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), BringIn::Brought(vec!["cart.py".into(), "notes.md".into()]));
        assert_eq!(fs::read_to_string(t.folder.join("cart.py")).unwrap(), "def total(items):\n    return sum(items)\n");
        assert_eq!(fs::read_to_string(t.folder.join("notes.md")).unwrap(), "summed items\n");
        assert_eq!(fs::read_to_string(t.folder.join("README.md")).unwrap(), "mine\n");
        // Nothing committed, nothing staged: as a teammate editing the folder leaves it.
        assert_eq!(git(&["rev-parse", "HEAD"], &t.folder), head);
        assert_eq!(git(&["diff", "--cached", "--name-only"], &t.folder).trim(), "");
        assert_eq!(status(&t.folder), vec![" M cart.py".to_owned(), "?? notes.md".to_owned()]);
    }

    /// Locust ended after the changes went in and before the comparison was marked kept: asked again, Keep finds its own
    /// work there, finishes what is missing, and does not call it the person's.
    #[test]
    fn a_keep_that_was_cut_off_is_finished_by_the_next_one() {
        let t = two_columns();
        fs::remove_file(t.a.join("README.md")).unwrap();
        fs::write(t.a.join("moved.md"), "mine\n").unwrap();
        let keep = || bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap();
        let all = BringIn::Brought(["README.md", "cart.py", "moved.md", "notes.md"].map(String::from).to_vec());
        assert_eq!(keep(), all);
        assert_eq!(keep(), all);
        // Cut off half-way: two files are in, one is not, and the moved one is still where it was.
        fs::write(t.folder.join("README.md"), "mine\n").unwrap();
        fs::remove_file(t.folder.join("notes.md")).unwrap();
        assert_eq!(keep(), all);
        assert_eq!(fs::read_to_string(t.folder.join("notes.md")).unwrap(), "summed items\n");
        assert!(!t.folder.join("README.md").exists());
        // What the person has changed since is theirs, the file it moved away too.
        fs::write(t.folder.join("cart.py"), "my own edit\n").unwrap();
        fs::write(t.folder.join("README.md"), "my own edit\n").unwrap();
        assert_eq!(keep(), BringIn::YourChanges(vec!["README.md".into(), "cart.py".into()]));
    }

    /// A column that only changed a name's capitals: a disk that takes both names for one file must not make it look done.
    #[test]
    fn a_name_whose_capitals_changed_is_brought_in_or_refused_and_never_called_done() {
        let t = two_columns();
        fs::remove_file(t.a.join("notes.md")).unwrap();
        git(&["checkout", "-q", "cart.py"], &t.a);
        git(&["mv", "README.md", "moving.md"], &t.a);
        git(&["mv", "moving.md", "Readme.md"], &t.a);
        let keep = || bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base));
        let one_name = t.folder.join("readme.MD").exists();
        let brought = BringIn::Brought(["README.md", "Readme.md"].map(String::from).to_vec());
        if one_name {
            assert!(keep().is_err(), "git cannot change only the capitals on this disk");
            assert!(spelled_so(&t.folder, "README.md"), "nothing was touched");
            // Renamed by hand, there is nothing left to bring.
            fs::rename(t.folder.join("README.md"), t.folder.join("Readme.md")).unwrap();
        }
        assert_eq!(keep().unwrap(), brought);
        assert!(spelled_so(&t.folder, "Readme.md") && !spelled_so(&t.folder, "README.md"));
    }

    /// The same for a folder's name: the file's own did not change, and its words are the same.
    #[test]
    fn a_folder_whose_capitals_changed_is_brought_in_or_refused_and_never_called_done() {
        let t = two_columns();
        fs::create_dir(t.folder.join("Docs")).unwrap();
        fs::write(t.folder.join("Docs/plan.md"), "the plan\n").unwrap();
        git(&["add", "."], &t.folder);
        git(&["commit", "-q", "-m", "a plan"], &t.folder);
        let base = git(&["rev-parse", "HEAD"], &t.folder).trim().to_owned();
        let copy = ensure_compare_worktree(&t.folder, "cmp_2", CompareSlotId::A, &t.copies, Some(&base)).unwrap();
        git(&["mv", "Docs", "moving"], &copy);
        git(&["mv", "moving", "docs"], &copy);
        let keep = || bring_in_compare_worktree(&t.folder, "cmp_2", CompareSlotId::A, &t.copies, Some(&base));
        if t.folder.join("docs").exists() {
            assert!(keep().is_err(), "git cannot change only the capitals on this disk");
            assert!(spelled_so(&t.folder, "Docs/plan.md"), "nothing was touched");
            fs::rename(t.folder.join("Docs"), t.folder.join("docs")).unwrap();
        }
        assert_eq!(keep().unwrap(), BringIn::Brought(["Docs/plan.md", "docs/plan.md"].map(String::from).to_vec()));
        assert!(spelled_so(&t.folder, "docs/plan.md") && !spelled_so(&t.folder, "Docs/plan.md"));
    }

    /// worktrees.ts:412: a filter of the project's own that never answers is stopped, or every Keep would wait behind it.
    #[cfg(unix)]
    #[test]
    fn a_git_that_never_answers_is_stopped_and_said() {
        let t = two_columns();
        git(&["config", "filter.stuck.clean", "sleep 60"], &t.folder);
        fs::write(t.a.join(".gitattributes"), "*.stuck filter=stuck\n").unwrap();
        fs::write(t.a.join("one.stuck"), "never read\n").unwrap();
        GIT_LIMIT.set(Some(Duration::from_secs(1)));
        let began = std::time::Instant::now();
        let kept = bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base));
        GIT_LIMIT.set(None);
        assert_eq!(kept.unwrap_err(), NotBrought::Failed("git add: took longer than 1 s and was stopped.".into()), "not said of a folder that has moved on");
        assert!(began.elapsed() < Duration::from_secs(30));
        assert!(status(&t.folder).is_empty(), "nothing came into the project");
    }

    /// The same words are not the same file when one is to be run and the other is not.
    #[cfg(unix)]
    #[test]
    fn a_file_with_the_same_words_that_cannot_be_run_is_not_already_there() {
        use std::os::unix::fs::PermissionsExt;
        let t = two_columns();
        let can_run = |file: PathBuf, mode: u32| fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
        can_run(t.a.join("notes.md"), 0o755);
        let keep = || bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap();
        assert!(matches!(keep(), BringIn::Brought(_)));
        assert!(fs::metadata(t.folder.join("notes.md")).unwrap().permissions().mode() & 0o100 != 0);
        can_run(t.folder.join("notes.md"), 0o644);
        assert_eq!(keep(), BringIn::YourChanges(vec!["notes.md".into()]));
    }

    #[test]
    fn refuses_touching_nothing_when_the_person_has_changed_a_file_it_changes() {
        let t = two_columns();
        fs::write(t.folder.join("README.md"), "my own edit\n").unwrap();
        assert_eq!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::B, &t.copies, Some(&t.base)).unwrap(), BringIn::YourChanges(vec!["README.md".into()]));
        assert_eq!(fs::read_to_string(t.folder.join("README.md")).unwrap(), "my own edit\n");
    }

    #[test]
    fn refuses_touching_nothing_when_the_folder_moved_on_and_it_no_longer_applies() {
        let t = two_columns();
        fs::write(t.folder.join("cart.py"), "def total(items):\n    return len(items)\n").unwrap();
        git(&["commit", "-q", "-am", "mine moved on"], &t.folder);
        assert!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).is_err());
        assert_eq!(fs::read_to_string(t.folder.join("cart.py")).unwrap(), "def total(items):\n    return len(items)\n");
        assert!(!t.folder.join("notes.md").exists());
        assert!(status(&t.folder).is_empty());
    }

    #[test]
    fn neither_counts_nor_brings_in_what_a_tool_made_like_a_python_cache() {
        let t = two_columns();
        fs::create_dir_all(t.a.join("__pycache__")).unwrap();
        fs::write(t.a.join("__pycache__").join("cart.cpython-314.pyc"), "bytes").unwrap();
        fs::create_dir_all(t.a.join("node_modules").join("left-pad")).unwrap();
        fs::write(t.a.join("node_modules").join("left-pad").join("index.js"), "x").unwrap();
        assert_eq!(compare_worktree_changes("cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), (2, 2, 1));
        assert_eq!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)).unwrap(), BringIn::Brought(vec!["cart.py".into(), "notes.md".into()]));
        assert!(!t.folder.join("__pycache__").exists());
        assert!(!t.folder.join("node_modules").exists());
    }

    #[test]
    fn looking_through_a_big_project_for_the_persons_changes_has_the_long_limit() {
        assert_eq!(git_limit(&["status", "--porcelain"]), Duration::from_secs(15 * 60));
        assert_eq!(git_limit(&["rev-parse", "HEAD"]), Duration::from_secs(2 * 60));
    }

    #[test]
    fn a_change_that_no_longer_applies_is_told_from_one_that_failed() {
        let t = two_columns();
        fs::write(t.folder.join("cart.py"), "a different program\n").unwrap();
        git(&["commit", "-qam", "moved on"], &t.folder);
        let kept = bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base));
        assert!(matches!(&kept, Err(NotBrought::NoLongerFits(why)) if why.contains("cart.py")), "{kept:?}");
    }

    /// Git checks the whole change first, then writes file by file: a folder that cannot be written stops it part-way.
    #[cfg(unix)]
    #[test]
    fn a_change_that_went_in_part_way_is_never_said_not_to_have_gone_in() {
        use std::os::unix::fs::PermissionsExt;
        let t = two_columns();
        let locked = t.folder.join("locked");
        for dir in [&locked, &t.a.join("locked")] { fs::create_dir_all(dir).unwrap(); }
        fs::write(t.a.join("locked/z.md"), "new\n").unwrap();
        let lock = |mode: u32| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
        lock(0o555);
        if fs::write(locked.join("probe"), "").is_ok() { return; } // Run as root: nothing is locked to it.
        let kept = bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base));
        lock(0o755);
        assert!(matches!(kept, Err(NotBrought::PartlyIn(_))), "{kept:?}: {:?}", status(&t.folder));
        assert_eq!(fs::read_to_string(t.folder.join("cart.py")).unwrap(), "def total(items):\n    return sum(items)\n");
        // Kept again, it finishes what is missing.
        assert!(matches!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(&t.base)), Ok(BringIn::Brought(_))));
        assert_eq!(fs::read_to_string(locked.join("z.md")).unwrap(), "new\n");
    }

    /// Read as text it is `new-\u{FFFD}`, which is nowhere: Keep called it brought in, and the only copy went.
    #[cfg(unix)]
    #[test]
    fn a_file_whose_name_is_not_text_is_never_called_kept() {
        use std::os::unix::ffi::OsStrExt;
        let t = two_columns();
        // A commit that has the file, made without the disk: a Mac's refuses such a name. The column has not.
        let blob = git(&["rev-parse", "HEAD:README.md"], &t.folder);
        let entry = [format!("100644,{},", blob.trim()).as_bytes(), b"new-\xFF"].concat();
        let index = t.root.join("other-index");
        let with_it = |args: &[&std::ffi::OsStr]| {
            let out = std::process::Command::new("git").args(args).env("GIT_INDEX_FILE", &index).current_dir(&t.folder).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        with_it(&["read-tree".as_ref(), "HEAD".as_ref()]);
        with_it(&["update-index".as_ref(), "--add".as_ref(), "--cacheinfo".as_ref(), std::ffi::OsStr::from_bytes(&entry)]);
        let tree = with_it(&["write-tree".as_ref()]);
        let base = git(&["commit-tree", &tree, "-m", "with it"], &t.folder);
        let kept = bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::A, &t.copies, Some(base.trim()));
        assert_eq!(kept, Err(NotBrought::Failed(UNREADABLE_NAME.into())));
        assert!(status(&t.folder).is_empty(), "nothing came into the project");
    }

    #[test]
    fn says_so_when_a_copy_changed_nothing() {
        let t = two_columns();
        ensure_compare_worktree(&t.folder, "cmp_1", CompareSlotId::C, &t.copies, Some(&t.base)).unwrap();
        assert_eq!(bring_in_compare_worktree(&t.folder, "cmp_1", CompareSlotId::C, &t.copies, Some(&t.base)).unwrap(), BringIn::Nothing);
        assert!(status(&t.folder).is_empty());
    }

    #[test]
    fn discards_a_copy_whatever_is_in_it_and_leaves_the_others() {
        let t = two_columns();
        discard_compare_worktrees(&t.folder, "cmp_1", &[CompareSlotId::A], &t.copies);
        assert!(!t.a.exists());
        assert!(t.copies.join(safe_name("cmp_1", CompareSlotId::B).unwrap()).exists());
        // Discarding what is already gone is not an error.
        discard_compare_worktrees(&t.folder, "cmp_1", &[CompareSlotId::A], &t.copies);
    }

    #[test]
    fn reads_numstat_a_binary_file_counting_as_a_file_with_no_lines() {
        assert_eq!(tree_changes_of("3\t1\tcart.py\n-\t-\tlogo.png\n1\t0\tnotes.md\n"), (3, 4, 1));
        assert_eq!(tree_changes_of(""), (0, 0, 0));
    }

    #[test]
    fn refuses_bring_in_copy_over_own_edits_or_same_name_file_and_checks_lines_and_upfront_limit() {
        let mk = |name: &str| {
            let d = std::env::temp_dir().join(format!(
                "locust-cmp-more-{name}-{}-{}",
                std::process::id(),
                crate::invariants::unique_nanos()
            ));
            fs::create_dir_all(&d).unwrap();
            d
        };
        // 1) Refusal over the person's own edits in plain copy
        let folder = mk("own-edits-src");
        let root = mk("own-edits-root");
        fs::write(folder.join("page.html"), "<h1>before</h1>\n").unwrap();
        let copy = make_compare_copy(&folder, "cmp_own1", CompareSlotId::A, &root, None).unwrap();
        fs::write(copy.join("page.html"), "<h1>from-copy</h1>\n").unwrap();
        fs::write(folder.join("page.html"), "<h1>person-edited</h1>\n").unwrap();
        assert_eq!(
            bring_in_copy(&folder, "cmp_own1", CompareSlotId::A, &root).unwrap(),
            BringIn::YourChanges(vec!["page.html".into()])
        );
        assert_eq!(fs::read_to_string(folder.join("page.html")).unwrap(), "<h1>person-edited</h1>\n");

        // 2) Refusal when a same-name file was created in source meanwhile
        fs::write(copy.join("added.txt"), "copy added\n").unwrap();
        fs::write(folder.join("added.txt"), "person added meanwhile\n").unwrap();
        assert_eq!(
            bring_in_copy(&folder, "cmp_own1", CompareSlotId::A, &root).unwrap(),
            BringIn::YourChanges(vec!["added.txt".into(), "page.html".into()])
        );

        // 3) Git line counting via copy_line_changes
        let line_src = mk("line-src");
        let line_root = mk("line-root");
        fs::write(line_src.join("notes.txt"), "one\ntwo\n").unwrap();
        let line_copy = make_compare_copy(&line_src, "cmp_lines1", CompareSlotId::A, &line_root, None).unwrap();
        fs::write(line_copy.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(line_copy.join("brand_new.txt"), "alpha\nbeta\n").unwrap();
        let (files, added, removed) = copy_line_changes(&line_src, "cmp_lines1", CompareSlotId::A, &line_root).unwrap();
        assert_eq!(files, 2);
        assert_eq!(added, Some(3));
        assert_eq!(removed, Some(0));

        // 4) Up-front refusal when source exceeds copy limit
        let tight = Limits { files: 1, bytes: 1_000_000 };
        assert_eq!(copy_refusal(&line_src, Some(tight)), None);
        fs::write(line_src.join("second.txt"), "more\n").unwrap();
        let refusal = copy_refusal(&line_src, Some(tight));
        assert!(refusal.as_deref().is_some_and(|s| s.contains("too big to give each model its own copy")));

        let _ = fs::remove_dir_all(&folder);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&line_src);
        let _ = fs::remove_dir_all(&line_root);
    }
}

#[cfg(test)]
#[path = "compare_copies_column_tests.rs"]
mod compare_copies_column_tests;

#[cfg(test)]
#[path = "compare_copy_parity_named_tests.rs"]
mod compare_copy_parity_named_tests;

// Separate Electron cases; the older combined assertions above remain intact.
#[cfg(test)]
mod removed_page_cases {
    use super::*;

    // apps/desktop/src/main/a-kept-page-forgets-its-removed-copy.test.ts:17
    // case: keeps a relative page name as it was
    #[test]
    fn a_relative_page_name_is_not_rewritten_to_the_copy() {
        let copy = std::env::temp_dir().join("comparison-copy-a");
        assert_eq!(compare_page_path("site/index.html", &copy).as_deref(), Some("site/index.html"));
    }

    // apps/desktop/src/main/a-kept-page-forgets-its-removed-copy.test.ts:21
    // case: makes an absolute page inside this copy relative, without needing the copy to exist
    #[test]
    fn an_absolute_page_of_a_missing_copy_becomes_relative() {
        let copy = std::env::temp_dir().join(format!("removed-cmp-{}", crate::invariants::unique_nanos()));
        assert!(!copy.exists());
        let wanted = Path::new("site").join("index.html");
        let page = copy.join(&wanted);
        assert_eq!(compare_page_path(&page.to_string_lossy(), &copy).as_deref(), wanted.to_str());
    }

    // apps/desktop/src/main/a-kept-page-forgets-its-removed-copy.test.ts:25
    // case: does not reinterpret an absolute page outside this copy or in a similarly named sibling
    #[test]
    fn absolute_pages_beyond_this_copy_do_not_become_local() {
        let root = std::env::temp_dir();
        let copy = root.join("comparison-copy-a");
        for page in [
            root.join("index.html"), root.join("comparison-copy-a-other").join("index.html"),
            copy.join("..").join("index.html"),
        ] {
            assert_eq!(compare_page_path(&page.to_string_lossy(), &copy), None, "a page outside the copy must not be mapped to the workspace");
        }
    }

    // apps/desktop/src/main/a-kept-page-forgets-its-removed-copy.test.ts:31
    // case: does not mistake an inside file beginning with two dots for a parent path
    #[test]
    fn a_double_dot_prefix_is_a_filename_not_a_parent_component() {
        let copy = std::env::temp_dir().join("comparison-copy-a");
        let page = copy.join("..notes.html");
        assert_eq!(compare_page_path(&page.to_string_lossy(), &copy).as_deref(), Some("..notes.html"));
    }

    // apps/desktop/src/main/a-kept-page-forgets-its-removed-copy.test.ts:39
    // case: serves the kept page from the folder when the recorded tool path names a removed copy
    #[test]
    fn removed_copy_page_is_served_from_the_kept_workspace_bytes() {
        use crate::browser::{Command, Host, Profile};
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let root = std::env::temp_dir().join(format!(
            "locust-kept-page-{}-{}", std::process::id(), crate::invariants::unique_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let _cleanup = Cleanup(root.clone());
        let folder = root.join("folder");
        let copies = root.join("copies");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("index.html"), "<h1>kept</h1>").unwrap();
        let compare = crate::compare::Compare {
            compare_id: "cmp_kept".into(), teammate_id: None, prompt: "Build a page".into(),
            created_at: "2026-11-13T00:00:00.000Z".into(), slots: Vec::new(),
            changes: true, changes_in: Some(crate::compare::ChangesIn::Copy), blind: false,
            kept: Some(crate::compare::CompareKept {
                slot: CompareSlotId::A, at: "2026-11-13T00:01:00.000Z".into(),
                brought: Some(vec!["index.html".into()]),
            }),
            judge: None, base: None, rerun_of: None, reruns: Vec::new(),
            settled: false, point_drafts: Vec::new(),
        };
        let request = copies.join("cmp_kept-a").join("index.html");
        assert!(!request.exists());
        let page = resolve_compare_page_path(&request.to_string_lossy(), &folder, &compare, CompareSlotId::A, &copies).unwrap();
        assert_eq!(page, folder.join("index.html"), "the retained page resolves to the workspace, not the removed copy");
        let mut host = Host { workspace: Some(folder.clone()), ..Default::default() };
        let tab = host.add(Profile(None)).unwrap();
        host.open_page(tab, &page, &folder).unwrap();
        let Command::Load(address) = host.tabs[0].commands.pop_back().unwrap() else {
            panic!("the browser must load the safe local preview");
        };
        let seen = host.read_preview(tab, &address, &address);
        assert_eq!(seen.status, 200);
        assert_eq!(seen.body, b"<h1>kept</h1>");

        // Browser preview is a URL; native path.join may contain a
        // backslash on Windows, but the visible URL path uses slashes.
        fs::create_dir(folder.join("site")).unwrap();
        fs::write(folder.join("site").join("index.html"),"<h1>nested kept</h1>").unwrap();
        let member=copies.join("cmp_kept-a").join("site").join("index.html");
        let page=resolve_compare_page_path(&member.to_string_lossy(),&folder,&compare,CompareSlotId::A,&copies).unwrap();
        assert_eq!(page,folder.join("site").join("index.html"));
        host.open_page(tab,&page,&folder).unwrap();
        let Command::Load(address)=host.tabs[0].commands.pop_back().unwrap() else { panic!("the nested page must load"); };
        // page-preview.ts:131 tokens the parent, then the URL contains
        // only the basename even for a nested file.
        assert!(address.ends_with("/index.html"),"{address}");
        assert!(!address.contains('\\'),"{address}");
        let seen=host.read_preview(tab,&address,&address);
        assert_eq!(seen.status,200);
        assert_eq!(seen.body,b"<h1>nested kept</h1>");
    }
}

#[cfg(test)]
#[path = "compare_branches_126_cases.rs"]
mod compare_branches_126_cases;

#[cfg(test)]
#[path = "compare_copies_127_cases.rs"]
mod compare_copies_127_cases;

#[cfg(test)]
#[path = "compare_keep_git_fails_tests.rs"]
mod compare_keep_git_fails_tests;

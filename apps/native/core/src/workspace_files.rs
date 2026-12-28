//! Read-only workspace listing for @ and calls, following main/workspace-files.ts.
use std::{fs, path::Path, process::Command, time::Duration};
pub const MAX: usize = 50_000;
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "dist",
    "out",
    "build",
    "release",
    ".next",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    ".locust",
    ".cache",
    "coverage",
];

/// What git listed, as the box offers it: forward slashes, never a path that climbs out, a whole path, a drive path or
/// Locust's own folder, and at most `MAX` (said as truncated).
pub fn from_git<'a>(listed: impl Iterator<Item = &'a str>) -> (Vec<String>, bool) {
    let mut paths: Vec<_> = listed
        .map(|p| p.replace('\\', "/"))
        .filter(|p| {
            !p.is_empty()
                && !p.starts_with('/')
                && !p.split('/').any(|v| v == ".." || v == ".locust")
                && !(p.as_bytes().get(1) == Some(&b':'))
        })
        .collect();
    let truncated = paths.len() > MAX;
    paths.truncate(MAX);
    (paths, truncated)
}

pub fn list(root: &Path) -> (Vec<String>, bool) {
    list_with(root, Path::new("git"), Duration::from_secs(5))
}

/// A git that has not answered by `limit` (a drive that is gone, a stuck file watcher) is stopped, and the folder walked
/// instead.
fn list_with(root: &Path, git: &Path, limit: Duration) -> (Vec<String>, bool) {
    if let Ok(cwd) = crate::child_paths::ordinary(root) {
        let mut command = Command::new(git);
        command
            .args(["-c", "core.fsmonitor=false", "ls-files", "-z", "--cached", "--others", "--exclude-standard"])
            .current_dir(cwd);
        if let Ok(output) = crate::session_import::output_within(&mut command, limit)
            && output.status.success()
        {
            return from_git(String::from_utf8_lossy(&output.stdout).split('\0'));
        }
    }
    list_without_git(root)
}

/// The read-only walk used when no external command should run.
pub fn list_without_git(root: &Path) -> (Vec<String>, bool) {
    fn walk(
        root: &Path,
        relative: &str,
        depth: usize,
        paths: &mut Vec<String>,
        truncated: &mut bool,
    ) {
        if depth > 8 || *truncated {
            return;
        }
        let Ok(entries) = fs::read_dir(root.join(relative)) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && !SKIP.contains(&name.as_str()) {
                walk(root, &path, depth + 1, paths, truncated);
            } else if kind.is_file() {
                if paths.len() == MAX {
                    *truncated = true;
                    return;
                }
                paths.push(path);
            }
            if *truncated {
                return;
            }
        }
    }
    let mut paths = vec![];
    let mut truncated = false;
    walk(root, "", 0, &mut paths, &mut truncated);
    (paths, truncated)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_git_that_never_answers_does_not_hold_the_list() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("locust-slow-git-{}", crate::invariants::unique_nanos()));
        let root = dir.join("project");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("notes.md"), "x").unwrap();
        let git = dir.join("slow-git");
        fs::write(&git, "#!/bin/sh\nsleep 60\n").unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let begun = std::time::Instant::now();
        assert_eq!(list_with(&root, &git, Duration::from_millis(200)), (vec!["notes.md".to_owned()], false));
        assert!(begun.elapsed() < Duration::from_secs(30), "{:?}", begun.elapsed());
        let _ = fs::remove_dir_all(&dir);
    }
}

//! A ROUTINE THAT WORKS IN A COPY (main/routine-copy.ts, 0.533, with the named-copy half of main/compare-copies.ts).
//!
//! Its steps run in a copy of the folder, and when it finishes what it changed waits for the person to Keep (written
//! into the folder, refused if they have since changed the same files) or Discard. Nothing lands in the folder before
//! that. The copy is the folder as it is, uncommitted work included, without what is rebuilt or fetched
//! (dependencies, build output, git's own store), and refused for a folder too big to copy. One copy per routine,
//! made fresh for each run; beside it, the folder it came from, so Keep knows where to write after a restart.
//!
//! Electron keeps these under `~/.locust/routines`. The native app writes only its own data folder, so here they live
//! in `<native data>/routine-copies`.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const MAX_COPY_FILES: u64 = 20_000;
pub const MAX_COPY_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_COPIED_FILE_BYTES: u64 = 20 * 1024 * 1024;
pub(crate) const LEFT_OUT: &[&str] = &[".git", ".locust", "node_modules", ".venv", "venv", "__pycache__", "dist", "build", ".next", "target", ".cache", ".turbo"];
/// The folder's dependencies, linked rather than copied, so a check can run in the copy (0.534).
pub const LINKED_DEPENDENCIES: &[&str] = &["node_modules", ".venv", "venv"];

/// What a run changed in its copy: new or changed files, and files it deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyChanges {
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
}

/// What Keep did (`CopyBringIn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BringIn {
    Brought(Vec<String>),
    Nothing,
    /// The person has since changed these files themselves, so nothing was written.
    YourChanges(Vec<String>),
}

/// How much a copy may hold; a test passes smaller ones rather than writing 20,000 files.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub files: u64,
    pub bytes: u64,
}
pub(crate) const LIMITS: Limits = Limits { files: MAX_COPY_FILES, bytes: MAX_COPY_BYTES };

pub(crate) fn too_big(limits: Limits) -> String {
    let files = limits.files.to_string();
    let mut grouped = String::new();
    for (i, c) in files.chars().enumerate() {
        if i > 0 && (files.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("more than {grouped} files or {} MB", (limits.bytes as f64 / (1024.0 * 1024.0)).round() as u64)
}

/// A folder that could not be read is not one that is too big.
pub(crate) fn could_not_measure(error: &std::io::Error) -> String {
    format!("It answers in a copy of the folder, and part of this folder could not be read: {error}.")
}

/// `nameFor`: `rt_` and letters or digits, so a copy can never climb out of its root.
fn name_for(routine_id: &str) -> Result<&str, String> {
    let ok = routine_id.strip_prefix("rt_").is_some_and(|rest| (1..=40).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric()));
    if ok { Ok(routine_id) } else { Err("That routine cannot name a copy.".into()) }
}

pub(crate) fn measure(folder: &Path, limits: Limits) -> std::io::Result<bool> {
    fn walk(dir: &Path, files: &mut u64, bytes: &mut u64, limits: Limits) -> std::io::Result<bool> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if LEFT_OUT.iter().any(|l| name == *l) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if !walk(&entry.path(), files, bytes, limits)? {
                    return Ok(false);
                }
            } else if kind.is_file() {
                let size = entry.metadata()?.len();
                if size > MAX_COPIED_FILE_BYTES {
                    continue;
                }
                *files += 1;
                *bytes += size;
                if *files > limits.files || *bytes > limits.bytes {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    let (mut files, mut bytes) = (0, 0);
    walk(folder, &mut files, &mut bytes, limits)
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    copy_tree_in(&from.canonicalize()?, Path::new(""), to)
}

/// The folder `inside` of `root`, copied to `to`.
fn copy_tree_in(root: &Path, inside: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(root.join(inside))? {
        let entry = entry?;
        let name = entry.file_name();
        if LEFT_OUT.iter().any(|l| name == *l) {
            continue;
        }
        let (source, target) = (entry.path(), to.join(&name));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree_in(root, &inside.join(&name), &target)?;
        } else if kind.is_file() {
            if entry.metadata()?.len() <= MAX_COPIED_FILE_BYTES {
                fs::copy(&source, &target)?;
            }
        } else if kind.is_symlink() {
            // Copied as the link it is, as Node's `cp` does, when it leads to a place the copy has too. Any other would
            // lead a run in the copy to the person's real files, and is left out.
            #[cfg(unix)]
            {
                let aim = fs::read_link(&source)?;
                if stays_inside(inside, &aim) && source.canonicalize().is_ok_and(|real| real.starts_with(root)) {
                    std::os::unix::fs::symlink(aim, &target)?;
                }
            }
        }
    }
    Ok(())
}

/// Whether a link in the folder `inside` of a tree, read step by step, never leaves the tree. One that climbs out and
/// comes back by the project's own name (`../project/a.md`) leads somewhere else from a copy.
#[cfg(unix)]
fn stays_inside(inside: &Path, aim: &Path) -> bool {
    use std::path::Component;
    let mut depth = inside.components().count();
    for part in aim.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

pub(crate) fn hash_of(path: &Path) -> std::io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}

/// Every file under a tree, by its path inside it (forward slashes), with its content's hash (`hashTree`).
pub(crate) fn hash_tree(tree: &Path) -> std::io::Result<BTreeMap<String, String>> {
    hash_tree_opts(tree, false)
}

pub(crate) fn hash_tree_opts(tree: &Path, name_large_files: bool) -> std::io::Result<BTreeMap<String, String>> {
    fn walk(root: &Path, dir: &Path, name_large: bool, out: &mut BTreeMap<String, String>) -> std::io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if LEFT_OUT.iter().any(|l| name == *l) {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(root, &path, name_large, out)?;
            } else if kind.is_file() {
                let len = entry.metadata()?.len();
                let inside = path.strip_prefix(root).unwrap_or(&path);
                let key = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                if len <= MAX_COPIED_FILE_BYTES {
                    out.insert(key, hash_of(&path)?);
                } else if name_large {
                    out.insert(key, "too-large-to-inline".to_owned());
                }
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(tree, tree, name_large_files, &mut out)?;
    Ok(out)
}

/// A path inside a tree, from its name with forward slashes.
fn at(tree: &Path, path: &str) -> PathBuf {
    path.split('/').fold(tree.to_path_buf(), |at, part| at.join(part))
}

/// Why a copy's file is not brought in: its place in the person's folder is a link, or behind one, and can be anywhere.
pub(crate) fn through_a_link(path: &str) -> String {
    format!("{path} goes through a link in your folder, and Locust does not write through links. Nothing was changed.")
}

/// The left-out folders a program's own files can be moved into. The others hold what a tool downloads.
const MADE_BY_A_BUILD: &[&str] = &["dist", "build", ".next", "target", ".cache", ".turbo"];

/// What was changed in `copy` since it was made with the files in `before`. A file is deleted only when nothing is left
/// under its name: one that grew past what a copy is given is brought like any other, one that moved into a folder a
/// copy leaves out is brought from there, and one that became a link is named and refused. Taken for deleted, each of
/// these cost the person their own file and the new one with it.
pub(crate) fn changes_since(before: &BTreeMap<String, String>, copy: &Path) -> Result<CopyChanges, String> {
    let now = hash_tree_opts(copy, true).map_err(|e| e.to_string())?;
    let mut changed: Vec<String> = now.iter().filter(|(p, h)| before.get(*p) != Some(h)).map(|(p, _)| p.clone()).collect();
    let mut deleted = Vec::new();
    for path in before.keys().filter(|p| !now.contains_key(*p)) {
        match fs::symlink_metadata(at(copy, path)) {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => deleted.push(path.clone()),
            // A folder has taken its name.
            Ok(there) if there.is_dir() => deleted.push(path.clone()),
            // The same file spelled another way, on a drive that reads capitals and small letters alike.
            Ok(there) if there.is_file() && now.keys().any(|p| p != path && p.to_lowercase() == path.to_lowercase()) => deleted.push(path.clone()),
            Ok(_) => return Err(format!("{path} is a link there now, and Locust does not bring links in.")),
            Err(e) => return Err(format!("{path} could not be read: {e}")),
        }
    }
    if !deleted.is_empty() {
        moved_out_of_sight(copy, copy, false, &deleted.iter().map(|p| (name_of(p), before[p].as_str())).collect(), &mut changed).map_err(|e| e.to_string())?;
        changed.sort();
    }
    Ok(CopyChanges { changed, deleted })
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The files of `gone` (name and content) that now stand in a folder `hash_tree` does not look into.
fn moved_out_of_sight(copy: &Path, dir: &Path, inside: bool, gone: &std::collections::BTreeSet<(&str, &str)>, found: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let (name, kind) = (entry.file_name(), entry.file_type()?);
        let built = MADE_BY_A_BUILD.iter().any(|l| name == *l);
        if kind.is_dir() && (built || !LEFT_OUT.iter().any(|l| name == *l)) {
            moved_out_of_sight(copy, &entry.path(), inside || built, gone, found)?;
        } else if inside && kind.is_file() && name.to_str().is_some_and(|name| gone.range((name, "")..).next().is_some_and(|(n, _)| *n == name)) {
            let hash = hash_of(&entry.path())?;
            if gone.contains(&(name.to_str().unwrap_or_default(), hash.as_str())) {
                let path = entry.path();
                let within = path.strip_prefix(copy).unwrap_or(&path);
                found.push(within.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
    }
    Ok(())
}

/// Whether two spellings find one file.
fn same_file(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((fs::metadata(one), fs::metadata(other)), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
    }
    #[cfg(not(unix))]
    matches!((one.canonicalize(), other.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Which of a copy's changes the person has since made differently in the folder.
pub(crate) fn changed_by_the_person(before: &BTreeMap<String, String>, changes: &CopyChanges, copy: &Path, place: &dyn Fn(&str) -> Result<PathBuf, String>) -> Result<Vec<String>, String> {
    let mut yours = Vec::new();
    for path in changes.changed.iter().chain(&changes.deleted) {
        let mine = place(path)?;
        let holds = hash_of(&mine).ok();
        if holds.as_ref() == before.get(path) {
            continue;
        }
        // Already as the copy has it: an earlier Keep wrote it, and could not record that it had.
        let theirs = at(copy, path);
        if holds == hash_of(&theirs).ok() && mine.exists() == theirs.exists() {
            continue;
        }
        // A new spelling of a file that goes finds that file, on a drive that reads capitals and small letters alike.
        // The old spelling is asked about by itself.
        // Where a drive keeps the two apart, what stands under the new spelling is the person's own file.
        let mut respelled = false;
        if !before.contains_key(path) {
            for gone in changes.deleted.iter().filter(|gone| gone.to_lowercase() == path.to_lowercase()) {
                respelled |= same_file(&place(gone)?, &mine);
            }
        }
        if !respelled {
            yours.push(path.clone());
        }
    }
    Ok(yours)
}

#[cfg(test)]
thread_local! {
    pub(crate) static BEFORE_WRITING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// Puts a copy's changes into the folder, all of them or none: what they replace is set aside in `aside` first, and put
/// back when a step fails. What goes is removed before what comes is written, so a file can become a folder.
pub(crate) fn put_in(copy: &Path, changes: &CopyChanges, aside: &Path, place: &dyn Fn(&str) -> Result<PathBuf, String>, synced: Option<&Path>) -> Result<(), String> {
    // Only a Keep that could not finish leaves this folder, and it can hold the only copy of the person's files.
    if fs::symlink_metadata(aside).is_ok() {
        let held = aside.with_extension(format!("before-{}", crate::invariants::unique_nanos()));
        fs::rename(aside, &held).map_err(|e| format!("Files from an earlier Keep are in {} and could not be set aside: {e}", aside.display()))?;
    }
    let (mut kept, mut made) = (Vec::new(), Vec::new());
    let mut put = || -> Result<(), String> {
        for path in changes.deleted.iter().chain(&changes.changed) {
            let from = place(path)?;
            if fs::metadata(&from).is_ok_and(|m| m.is_file()) {
                fs::create_dir_all(aside).map_err(|e| e.to_string())?;
                let to = aside.join(kept.len().to_string());
                fs::copy(&from, &to).map_err(|e| format!("{path}: {e}"))?;
                kept.push((from, to));
            }
        }
        for path in &changes.deleted {
            match fs::remove_file(place(path)?) {
                Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Err(format!("{path}: {e}")),
                _ => {}
            }
        }
        for path in &changes.changed {
            let to = place(path)?;
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("{path}: {e}"))?;
            }
            remove_if_empty(&to).map_err(|e| format!("{path}: {e}"))?;
            if !kept.iter().any(|(from, _)| *from == to) {
                made.push(to.clone());
            }
            fs::copy(at(copy, path), &to).map_err(|e| format!("{path}: {e}"))?;
        }
        // Before the person's own files are let go: a folder that cannot be synced is put back as it was.
        synced.map_or(Ok(()), |folder| sync_kept_files(folder, changes.deleted.iter().chain(&changes.changed)))
            .map_err(|err| format!("The changes could not be synced to disk: {err}. The routine copy was kept"))
    };
    let Err(why) = put() else {
        let _ = fs::remove_dir_all(aside);
        return Ok(());
    };
    for new in &made {
        let _ = fs::remove_file(new);
    }
    let mut lost = false;
    for (from, to) in &kept {
        if let Some(parent) = from.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = remove_if_empty(from);
        lost |= fs::copy(to, from).is_err();
    }
    if lost {
        return Err(format!("{why}. Some of your files could not be put back; they are in {}", aside.display()));
    }
    let _ = fs::remove_dir_all(aside);
    Err(why)
}

/// A folder with nothing but empty folders in it makes way for a file. One that holds a file stays, and is an error.
fn remove_if_empty(path: &Path) -> std::io::Result<()> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_if_empty(&entry.path())?;
        }
    }
    fs::remove_dir(path)
}

/// `createRoutineCopies(root)`.
#[derive(Clone)]
pub struct RoutineCopies {
    root: PathBuf,
    /// Whose folders a Keep takes turns over (`Store::hold_folders`).
    store: Option<crate::store::Store>,
    limits: Limits,
    /// Where Electron keeps its copies. A routine brought over from it can have changes waiting there: Keep reads them,
    /// and nothing here ever changes or removes them.
    electrons: Option<PathBuf>,
    /// Where a Keep sets aside what it replaces, when that is not beside the copy.
    aside: Option<PathBuf>,
}

/// `ROUTINE_COPY_ROOT` (main/routine-copy.ts); in tests a folder in the made-up Electron profile, never the person's own.
fn electrons_copies(store: &crate::store::Store) -> Option<PathBuf> {
    if cfg!(any(test, feature = "test-hooks")) {
        return Some(store.electron().join("routine-copies"));
    }
    crate::home_folder::path().map(|home| home.join(".locust").join("routines"))
}

impl RoutineCopies {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), store: None, limits: LIMITS, electrons: None, aside: None }
    }

    /// The copies of this data folder: `<native data>/routine-copies`.
    pub fn in_store(store: &crate::store::Store) -> Self {
        Self { store: Some(store.clone()), electrons: electrons_copies(store), ..Self::new(store.root().join("routine-copies")) }
    }

    /// Copies kept outside a data folder, whose Keep takes turns with that data folder's others.
    pub(crate) fn taking_turns_in(mut self, store: &crate::store::Store) -> Self {
        self.store = Some(store.clone());
        self
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    fn source_file(&self, routine_id: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(format!("{}.source.json", name_for(routine_id)?)))
    }

    fn manifest(&self, routine_id: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(format!("{}.manifest.json", name_for(routine_id)?)))
    }

    /// Where this routine's copy is.
    pub fn path(&self, routine_id: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(name_for(routine_id)?))
    }

    #[cfg(not(windows))]
    fn unlink_dependencies(copy: &Path) -> std::io::Result<()> {
        for name in LINKED_DEPENDENCIES {
            let link = copy.join(name);
            if fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) {
                let _ = fs::remove_file(&link);
            }
        }
        Ok(())
    }

    fn remove_named(&self, routine_id: &str) -> Result<(), String> {
        let path = self.path(routine_id)?;
        #[cfg(windows)]
        crate::store_windows::routine_links::remove_copy(&path)
            .map_err(|e| format!("The routine's copy could not be removed: {e}"))?;
        #[cfg(not(windows))]
        {
            Self::unlink_dependencies(&path).map_err(|e| format!("The routine's dependency links could not be removed: {e}"))?;
            if path.exists() {
                fs::remove_dir_all(&path).map_err(|e| format!("The routine's copy could not be removed: {e}"))?;
            }
        }
        let _ = fs::remove_file(self.manifest(routine_id)?);
        Ok(())
    }

    /// A fresh copy of `folder` for this routine's run; any earlier one is removed first.
    pub fn make(&self, routine_id: &str, folder: &Path) -> Result<PathBuf, String> {
        self.make_copy(routine_id, folder, None)
    }

    pub(crate) fn make_for_run(&self, routine_id: &str, folder: &Path) -> Result<String, String> {
        let copy_id = crate::native::uuid_v4().map_err(|err| err.to_string())?;
        self.make_copy(routine_id, folder, Some(&copy_id))?;
        Ok(copy_id)
    }

    fn make_copy(&self, routine_id: &str, folder: &Path, copy_id: Option<&str>) -> Result<PathBuf, String> {
        let target = self.path(routine_id)?;
        self.remove_named(routine_id)?;
        let source = folder.canonicalize().map_err(|_| "The folder to copy could not be read.".to_string())?;
        if !measure(&source, self.limits).map_err(|e| could_not_measure(&e))? {
            return Err(format!("It answers in a copy of the folder, and this folder is too big to copy ({}).", too_big(self.limits)));
        }
        fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        copy_tree(&source, &target).map_err(|e| format!("A copy of the folder could not be made: {e}"))?;
        let manifest = hash_tree(&target).map_err(|e| e.to_string())?;
        fs::write(self.manifest(routine_id)?, serde_json::to_string(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        for dependency in LINKED_DEPENDENCIES {
            #[cfg(windows)]
            crate::store_windows::routine_links::link(&source, &target, dependency)
                .map_err(|e| format!("The routine's dependency folder could not be linked: {e}"))?;
            #[cfg(not(windows))]
            {
            let there = source.join(dependency);
            if fs::symlink_metadata(&there).is_ok_and(|m| m.is_dir()) {
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(&there, target.join(dependency));
            }
            }
        }
        let mut receipt = serde_json::json!({"folder": source.to_string_lossy()});
        if let Some(copy_id) = copy_id {
            receipt["copyId"] = serde_json::json!(copy_id);
        }
        {
            use std::io::Write;
            let mut file = fs::File::create(self.source_file(routine_id)?).map_err(|err| err.to_string())?;
            file.write_all(receipt.to_string().as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|err| err.to_string())?;
        }
        Ok(target)
    }

    fn source_receipt(&self, routine_id: &str) -> Option<serde_json::Value> {
        let text = fs::read_to_string(self.source_file(routine_id).ok()?).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// The folder the copy was made from.
    pub fn source(&self, routine_id: &str) -> Option<PathBuf> {
        let value = self.source_receipt(routine_id)?;
        value["folder"].as_str().filter(|f| !f.is_empty()).map(PathBuf::from)
    }

    /// New copies carry a generation. For a legacy receipt only a legacy
    /// copy can match, and a staged decision also checks its recorded folder.
    pub(crate) fn source_for(&self, routine_id: &str, receipt: &serde_json::Value) -> Result<PathBuf, String> {
        let source = self.source_receipt(routine_id).ok_or("Where this copy came from is not recorded.")?;
        let folder = source["folder"].as_str().filter(|f| !f.is_empty())
            .map(PathBuf::from).ok_or("Where this copy came from is not recorded.")?;
        if source.get("copyId") != receipt.get("copyId")
            || receipt["folder"].as_str().is_some_and(|path| crate::store::resolved(Path::new(path)).ok().as_ref() != Some(&folder))
        {
            return Err("That copy no longer matches the saved run. Nothing was kept.".into());
        }
        Ok(folder)
    }

    /// What the run changed in its copy.
    pub fn changes(&self, routine_id: &str) -> Result<CopyChanges, String> {
        let before: BTreeMap<String, String> = serde_json::from_str(
            &fs::read_to_string(self.manifest(routine_id)?).map_err(|_| "The copy's record could not be read.".to_string())?,
        )
        .map_err(|e| e.to_string())?;
        changes_since(&before, &self.path(routine_id)?)
    }

    /// Keep: the changed files written into the folder and the deleted ones removed -- nothing at all when the person
    /// has since changed any of those same files (`bringInCopy`).
    pub fn keep(&self, routine_id: &str) -> Result<BringIn, String> {
        let folder = self.source(routine_id).ok_or("Where this copy came from is not recorded, so it cannot be kept.")?;
        self.keep_at(routine_id,folder,false,true,false)
    }

    pub(crate) fn keep_staged(&self, routine_id: &str, staged: &serde_json::Value) -> Result<BringIn, String> {
        match self.source_for(routine_id, staged) {
            Ok(folder) => self.keep_at(routine_id, folder, false, true, true),
            Err(why) => match self.electrons_for(routine_id, staged) {
                Some((copies, folder)) => {
                    let still = || self.electrons_for(routine_id, staged).is_some_and(|(_, now)| now == folder);
                    copies.keep_while(routine_id, folder.clone(), false, true, true, &still)
                }
                None if self.path(routine_id)?.exists() => Err(why),
                None => Err("The copy with these changes is not on this computer, or a later run took its place. Nothing was kept. Discard lets the routine run again.".into()),
            },
        }
    }

    /// Where the waiting changes can be looked at.
    pub fn staged_path(&self, routine_id: &str, staged: &serde_json::Value) -> Result<PathBuf, String> {
        if self.source_for(routine_id, staged).is_err() && let Some((copies, _)) = self.electrons_for(routine_id, staged) {
            return copies.path(routine_id);
        }
        self.path(routine_id)
    }

    /// Electron's copy for a run it left waiting. Its notes carry no copy id, so the folder and the very files the note
    /// lists have to be the copy's own, and the copy made before that run finished: a later run there replaces it, under
    /// the same name and perhaps with the same files.
    fn electrons_for(&self, routine_id: &str, staged: &serde_json::Value) -> Option<(Self, PathBuf)> {
        if staged.get("copyId").is_some() {
            return None;
        }
        let copies = Self { root: self.electrons.clone()?, electrons: None, aside: Some(self.root.clone()), ..self.clone() };
        let finished = chrono::DateTime::parse_from_rfc3339(staged["finishedAt"].as_str()?).ok()?;
        let made = fs::metadata(copies.manifest(routine_id).ok()?).ok()?.modified().ok()?;
        if chrono::DateTime::<chrono::Utc>::from(made) > finished {
            return None;
        }
        let folder = copies.source(routine_id)?.canonicalize().ok()?;
        if crate::store::resolved(Path::new(staged["folder"].as_str()?)).ok()? != folder {
            return None;
        }
        let listed = |key: &str| {
            let mut names: Vec<String> = staged[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
            names.sort();
            names
        };
        let mut now = copies.changes(routine_id).ok()?;
        now.changed.sort();
        now.deleted.sort();
        (now.changed == listed("changed") && now.deleted == listed("deleted")).then_some((copies, folder))
    }

    pub(crate) fn checked_source(&self,routine_id:&str,expected:&Path)->Result<PathBuf,String>{
        let folder=expected.canonicalize().map_err(|_|"The folder could not be read.")?;
        let recorded=self.source(routine_id).ok_or("Where this copy came from is not recorded, so it cannot be kept.")?;
        // The receipt names the exact canonical source when make() runs.
        // A replaced symlink or a different project does not grant writes.
        if recorded!=folder||!folder.is_dir(){return Err("That fix was prepared for another folder. Nothing was changed.".into());}
        Ok(folder)
    }

    pub(crate) fn keep_in(&self,routine_id:&str,expected:&Path)->Result<BringIn,String>{
        self.keep_at(routine_id,self.checked_source(routine_id,expected)?,true,true,false)
    }

    /// Everything `keep_in` refuses before it writes, asked without writing anything.
    pub(crate) fn ready_to_keep(&self,routine_id:&str,expected:&Path)->Result<(),String>{
        self.keep_at(routine_id,self.checked_source(routine_id,expected)?,true,false,false).map(drop)
    }

    fn keep_at(&self,routine_id:&str,folder:PathBuf,checked:bool,write:bool,synced:bool)->Result<BringIn,String>{
        self.keep_while(routine_id,folder,checked,write,synced,&||true)
    }

    /// `still` is asked right before the first write: Electron makes its copies under no lock of ours.
    fn keep_while(&self,routine_id:&str,folder:PathBuf,checked:bool,write:bool,synced:bool,still:&dyn Fn()->bool)->Result<BringIn,String>{
        let _turn = match &self.store {
            Some(store) if write => Some(store.hold_folders()?),
            _ => None,
        };
        let before: BTreeMap<String, String> =
            serde_json::from_str(&fs::read_to_string(self.manifest(routine_id)?).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let changes = self.changes(routine_id)?;
        let mut touched: Vec<String> = changes.changed.iter().chain(&changes.deleted).cloned().collect();
        if touched.is_empty() {
            return Ok(BringIn::Nothing);
        }
        let in_folder = |path: &str| -> Result<PathBuf, String> {
            let parts: Vec<&str> = path.split('/').collect();
            if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
                return Err("A copy named a file outside the folder.".into());
            }
            let mut joined=folder.clone();
            for part in parts{
                joined.push(part);
                if std::fs::symlink_metadata(&joined).is_ok_and(|m|m.file_type().is_symlink()){
                    return Err(if checked{"The fix named a link outside the checked folder. Nothing was changed.".into()}else{through_a_link(path)});
                }
            }
            Ok(joined)
        };
        let copy = self.path(routine_id)?;
        let yours = changed_by_the_person(&before, &changes, &copy, &in_folder)?;
        if !yours.is_empty() {
            return Ok(BringIn::YourChanges(yours));
        }
        if write {
            #[cfg(test)]
            if let Some(f) = BEFORE_WRITING.with(|hook| hook.borrow_mut().take()) { f(); }
            if !still() {
                return Err("This copy changed just now, probably because a later run took its place. Nothing was kept. Discard lets the routine run again.".into());
            }
            let aside = match &self.aside {
                Some(root) => root.join(copy.file_name().ok_or("The copy could not be read.")?),
                None => copy.clone(),
            };
            put_in(&copy, &changes, &aside.with_extension("before"), &in_folder, synced.then_some(folder.as_path()))?;
        }
        touched.sort();
        Ok(BringIn::Brought(touched))
    }

    /// Discard: the copy, its record and where it came from, gone. A dependency link is unlinked first, so removing
    /// the copy never reaches through it into the folder's own.
    pub fn discard(&self, routine_id: &str) -> Result<(), String> {
        self.remove_named(routine_id)?;
        let _ = fs::remove_file(self.source_file(routine_id)?);
        Ok(())
    }
}

fn sync_kept_files<'a>(folder: &Path, files: impl Iterator<Item = &'a String>) -> std::io::Result<()> {
    #[cfg(unix)]
    let mut dirs = std::collections::BTreeSet::from([folder.to_path_buf()]);
    for name in files {
        let path = at(folder, name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                #[cfg(windows)]
                let file = fs::OpenOptions::new().write(true).open(&path)?;
                #[cfg(not(windows))]
                let file = fs::File::open(&path)?;
                file.sync_all()?;
            }
            Ok(_) => {}
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(err) => return Err(err),
        }
        #[cfg(unix)]
        dirs.extend(path.ancestors().skip(1).take_while(|dir| dir.starts_with(folder))
            .filter(|dir| dir.is_dir()).map(Path::to_path_buf));
    }
    #[cfg(unix)]
    for dir in dirs.into_iter().rev() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    //! a-routine-works-in-a-copy.test.ts, "a routine's copy".
    use super::*;

    pub(crate) struct Temp(pub PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    pub(crate) fn temp(prefix: &str) -> Temp {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "{prefix}{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Temp(root.canonicalize().unwrap())
    }

    /// Another Keep is putting its changes into the same folder: this one waits, and then finds what the first wrote.
    #[test]
    fn two_keeps_into_one_folder_take_turns_and_the_second_sees_the_first() {
        let (folder, data) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-data-"));
        let store = crate::store::Store::new(data.0.join("native"), data.0.join("electron")).unwrap();
        fs::write(folder.0.join("policy.md"), "Cutoff is 4 pm.\n").unwrap();
        let copies = RoutineCopies::in_store(&store);
        let copy = copies.make("rt_abc", &folder.0).unwrap();
        fs::write(copy.join("policy.md"), "Cutoff is 3 pm.\n").unwrap();
        // The other Keep is one of the folder around this one, which writes the same file.
        fs::create_dir_all(folder.0.join("docs")).unwrap();
        fs::write(folder.0.join("docs/rates.md"), "12%\n").unwrap();
        let inside = copies.make("rt_docs", &folder.0.join("docs")).unwrap();
        fs::write(inside.join("rates.md"), "13%\n").unwrap();
        let first = store.hold_folders().unwrap();
        let second = std::thread::spawn({ let copies = copies.clone(); move || copies.keep("rt_abc") });
        let third = std::thread::spawn({ let copies = copies.clone(); move || copies.keep("rt_docs") });
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!second.is_finished() && !third.is_finished());
        fs::write(folder.0.join("policy.md"), "Cutoff is 5 pm.\n").unwrap();
        drop(first);
        assert_eq!(third.join().unwrap().unwrap(), BringIn::Brought(vec!["rates.md".into()]));
        assert_eq!(second.join().unwrap().unwrap(), BringIn::YourChanges(vec!["policy.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("policy.md")).unwrap(), "Cutoff is 5 pm.\n");
    }

    #[test]
    fn is_the_folder_as_it_is_keep_writes_its_changes_in_and_remembers_where_from_after_a_restart() {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        fs::write(folder.0.join("policy.md"), "Cutoff is 4 pm.\n").unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_abc", &folder.0).unwrap();
        assert_eq!(fs::read_to_string(copy.join("policy.md")).unwrap(), "Cutoff is 4 pm.\n");
        fs::write(copy.join("policy.md"), "Cutoff is 3 pm.\n").unwrap();
        fs::write(copy.join("receipt.md"), "Received.\n").unwrap();
        assert_eq!(copies.changes("rt_abc").unwrap(), CopyChanges { changed: vec!["policy.md".into(), "receipt.md".into()], deleted: vec![] });
        // The folder is untouched until Keep.
        assert_eq!(fs::read_to_string(folder.0.join("policy.md")).unwrap(), "Cutoff is 4 pm.\n");
        let again = RoutineCopies::new(&root.0);
        assert_eq!(again.source("rt_abc"), Some(folder.0.clone()));
        assert_eq!(again.keep("rt_abc").unwrap(), BringIn::Brought(vec!["policy.md".into(), "receipt.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("policy.md")).unwrap(), "Cutoff is 3 pm.\n");
        assert_eq!(fs::read_to_string(folder.0.join("receipt.md")).unwrap(), "Received.\n");
    }

    #[test]
    fn refuses_to_keep_over_a_file_the_person_changed_since_and_discard_leaves_no_copy_behind() {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        fs::write(folder.0.join("policy.md"), "Cutoff is 4 pm.\n").unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_abc", &folder.0).unwrap();
        fs::write(copy.join("policy.md"), "Cutoff is 3 pm.\n").unwrap();
        fs::write(folder.0.join("policy.md"), "Cutoff is 5 pm, said the person.\n").unwrap();
        assert_eq!(copies.keep("rt_abc").unwrap(), BringIn::YourChanges(vec!["policy.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("policy.md")).unwrap(), "Cutoff is 5 pm, said the person.\n");
        copies.discard("rt_abc").unwrap();
        assert!(!copy.exists());
        assert_eq!(copies.source("rt_abc"), None);
    }

    #[test]
    fn links_the_folders_dependencies_so_a_check_can_run_in_it_and_discarding_never_reaches_through_the_link() {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        fs::create_dir_all(folder.0.join("node_modules/pkg")).unwrap();
        fs::write(folder.0.join("node_modules/pkg/index.js"), "the real dependency").unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_deps", &folder.0).unwrap();
        assert_eq!(fs::read_to_string(copy.join("node_modules/pkg/index.js")).unwrap(), "the real dependency");
        // Not counted as a change the routine made.
        assert_eq!(copies.changes("rt_deps").unwrap(), CopyChanges::default());
        copies.discard("rt_deps").unwrap();
        assert!(!copy.exists());
        assert_eq!(fs::read_to_string(folder.0.join("node_modules/pkg/index.js")).unwrap(), "the real dependency");
        // And a fresh copy over an old one unlinks first, too.
        copies.make("rt_deps", &folder.0).unwrap();
        copies.make("rt_deps", &folder.0).unwrap();
        assert_eq!(fs::read_to_string(folder.0.join("node_modules/pkg/index.js")).unwrap(), "the real dependency");
    }

    /// A folder with one file in it, and its copy.
    fn one_file(name: &str, text: &str) -> (Temp, Temp, RoutineCopies, PathBuf) {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        fs::create_dir_all(folder.0.join(name).parent().unwrap()).unwrap();
        fs::write(folder.0.join(name), text).unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_abc", &folder.0).unwrap();
        (folder, root, copies, copy)
    }

    /// A folder that lets a known file be written but cannot be opened, so what was put in it cannot be synced.
    #[cfg(unix)]
    #[test]
    fn a_keep_that_cannot_be_synced_puts_the_persons_files_back() {
        use std::os::unix::fs::PermissionsExt;
        let (folder, _root, copies, copy) = one_file("notes/plan.md", "the person's\n");
        fs::write(copy.join("notes/plan.md"), "the routine's\n").unwrap();
        fs::write(copy.join("notes/new.md"), "new\n").unwrap();
        let source = copies.source_receipt("rt_abc").unwrap();
        let mode = |mode| fs::set_permissions(folder.0.join("notes"), fs::Permissions::from_mode(mode)).unwrap();
        mode(0o300);
        let kept = copies.keep_staged("rt_abc", &source);
        mode(0o700);
        let why = kept.unwrap_err();
        assert!(why.starts_with("The changes could not be synced to disk: ") && why.ends_with("The routine copy was kept"), "{why}");
        assert_eq!(fs::read_to_string(folder.0.join("notes/plan.md")).unwrap(), "the person's\n");
        assert!(!folder.0.join("notes/new.md").exists() && copy.join("notes/new.md").exists());
        assert_eq!(copies.keep_staged("rt_abc", &source).unwrap(), BringIn::Brought(vec!["notes/new.md".into(), "notes/plan.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("notes/plan.md")).unwrap(), "the routine's\n");
    }

    #[test]
    fn a_file_that_grew_past_what_a_copy_is_given_is_kept_grown_and_not_deleted() {
        let (folder, _root, copies, copy) = one_file("log.csv", "small\n");
        fs::File::create(copy.join("log.csv")).unwrap().set_len(MAX_COPIED_FILE_BYTES + 1).unwrap();
        fs::File::create(copy.join("video.mov")).unwrap().set_len(MAX_COPIED_FILE_BYTES + 2).unwrap();
        assert_eq!(copies.changes("rt_abc").unwrap(), CopyChanges { changed: vec!["log.csv".into(), "video.mov".into()], deleted: vec![] });
        assert!(matches!(copies.keep("rt_abc").unwrap(), BringIn::Brought(_)));
        assert_eq!(fs::metadata(folder.0.join("log.csv")).unwrap().len(), MAX_COPIED_FILE_BYTES + 1);
        assert_eq!(fs::metadata(folder.0.join("video.mov")).unwrap().len(), MAX_COPIED_FILE_BYTES + 2);
    }

    #[test]
    fn a_file_moved_into_a_folder_copies_leave_out_arrives_there() {
        let (folder, _root, copies, copy) = one_file("page.html", "<p>words</p>\n");
        fs::create_dir_all(copy.join("dist")).unwrap();
        fs::rename(copy.join("page.html"), copy.join("dist/page.html")).unwrap();
        fs::write(copy.join("dist/made-by-the-build.js"), "1").unwrap();
        assert_eq!(copies.changes("rt_abc").unwrap(), CopyChanges { changed: vec!["dist/page.html".into()], deleted: vec!["page.html".into()] });
        copies.keep("rt_abc").unwrap();
        assert_eq!(fs::read_to_string(folder.0.join("dist/page.html")).unwrap(), "<p>words</p>\n");
        assert!(!folder.0.join("page.html").exists() && !folder.0.join("dist/made-by-the-build.js").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_became_a_link_is_refused_by_name_and_the_persons_stays() {
        let (folder, _root, copies, copy) = one_file("notes.md", "mine\n");
        fs::remove_file(copy.join("notes.md")).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", copy.join("notes.md")).unwrap();
        assert!(copies.changes("rt_abc").unwrap_err().contains("notes.md is a link"));
        assert!(copies.keep("rt_abc").is_err());
        assert_eq!(fs::read_to_string(folder.0.join("notes.md")).unwrap(), "mine\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_holds_no_link_that_leads_out_of_it() {
        use std::os::unix::fs::symlink;
        let (folder, root, away) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"), temp("locust-rtcopy-away-"));
        fs::write(away.0.join("real.md"), "mine\n").unwrap();
        fs::create_dir_all(folder.0.join("notes")).unwrap();
        fs::write(folder.0.join("a.md"), "a\n").unwrap();
        symlink(&away.0, folder.0.join("docs")).unwrap();
        symlink(folder.0.join("a.md"), folder.0.join("full.md")).unwrap();
        let own_name = Path::new("..").join(folder.0.file_name().unwrap()).join("a.md");
        symlink(own_name, folder.0.join("around.md")).unwrap();
        symlink("a.md", folder.0.join("b.md")).unwrap();
        symlink("../a.md", folder.0.join("notes/up.md")).unwrap();
        let copy = RoutineCopies::new(&root.0).make("rt_abc", &folder.0).unwrap();
        for out in ["docs", "full.md", "around.md"] {
            assert!(fs::symlink_metadata(copy.join(out)).is_err(), "{out}");
        }
        // What leads to the copy's own files stays a link, and changing it changes the copy only.
        assert_eq!(fs::read_link(copy.join("b.md")).unwrap(), Path::new("a.md"));
        fs::write(copy.join("notes/up.md"), "changed\n").unwrap();
        assert_eq!(fs::read_to_string(copy.join("a.md")).unwrap(), "changed\n");
        assert_eq!(fs::read_to_string(folder.0.join("a.md")).unwrap(), "a\n");
    }

    #[cfg(unix)]
    #[test]
    fn keep_never_writes_through_a_link_the_folder_holds() {
        let (folder, root, away) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"), temp("locust-rtcopy-away-"));
        // One names a file that is not there yet, the other a folder outside.
        std::os::unix::fs::symlink(away.0.join("new-file"), folder.0.join("config")).unwrap();
        std::os::unix::fs::symlink(&away.0, folder.0.join("notes")).unwrap();
        let copies = RoutineCopies::new(&root.0);
        for (link, file) in [("config", "config"), ("notes", "notes/a.txt")] {
            let copy = copies.make("rt_abc", &folder.0).unwrap();
            // The run puts a file of its own where the link was.
            let _ = fs::remove_file(copy.join(link));
            fs::create_dir_all(copy.join(file).parent().unwrap()).unwrap();
            fs::write(copy.join(file), "planted\n").unwrap();
            let refused = copies.keep("rt_abc").unwrap_err();
            assert!(refused.starts_with(&format!("{file} goes through a link in your folder")), "{refused}");
        }
        assert_eq!(fs::read_dir(&away.0).unwrap().count(), 0);
    }

    #[test]
    fn a_file_that_became_a_folder_and_a_folder_that_became_a_file_are_both_kept() {
        let (folder, _root, copies, copy) = one_file("guide", "one page\n");
        fs::remove_file(copy.join("guide")).unwrap();
        fs::create_dir_all(copy.join("guide")).unwrap();
        fs::write(copy.join("guide/first.md"), "many pages\n").unwrap();
        copies.keep("rt_abc").unwrap();
        assert_eq!(fs::read_to_string(folder.0.join("guide/first.md")).unwrap(), "many pages\n");
        let copy = copies.make("rt_abc", &folder.0).unwrap();
        fs::remove_dir_all(copy.join("guide")).unwrap();
        fs::write(copy.join("guide"), "one page again\n").unwrap();
        copies.keep("rt_abc").unwrap();
        assert_eq!(fs::read_to_string(folder.0.join("guide")).unwrap(), "one page again\n");
    }

    #[test]
    fn a_keep_that_fails_part_way_leaves_the_folder_as_it_was_and_can_be_pressed_again() {
        let (folder, _root, copies, copy) = one_file("a.md", "a, mine\n");
        fs::write(copy.join("a.md"), "a, new\n").unwrap();
        fs::create_dir_all(copy.join("made")).unwrap();
        fs::write(copy.join("made/b.md"), "b, new\n").unwrap();
        // The person's own file stands where the copy made a folder.
        fs::write(folder.0.join("made"), "in the way\n").unwrap();
        assert!(copies.keep("rt_abc").is_err());
        assert_eq!(fs::read_to_string(folder.0.join("a.md")).unwrap(), "a, mine\n");
        assert_eq!(fs::read_to_string(folder.0.join("made")).unwrap(), "in the way\n");
        fs::remove_file(folder.0.join("made")).unwrap();
        assert_eq!(copies.keep("rt_abc").unwrap(), BringIn::Brought(vec!["a.md".into(), "made/b.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("made/b.md")).unwrap(), "b, new\n");
        assert!(!copy.with_extension("before").exists());
    }

    #[test]
    fn a_keep_that_wrote_everything_and_could_not_be_recorded_can_be_pressed_again() {
        let (folder, _root, copies, copy) = one_file("a.md", "a, mine\n");
        fs::write(folder.0.join("gone.md"), "old\n").unwrap();
        let copy_again = copies.make("rt_abc", &folder.0).unwrap();
        assert_eq!(copy, copy_again);
        fs::write(copy.join("a.md"), "a, new\n").unwrap();
        fs::remove_file(copy.join("gone.md")).unwrap();
        fs::write(copy.join("b.md"), "b, new\n").unwrap();
        let all = BringIn::Brought(vec!["a.md".into(), "b.md".into(), "gone.md".into()]);
        assert_eq!(copies.keep("rt_abc").unwrap(), all);
        assert_eq!(copies.keep("rt_abc").unwrap(), all);
        // An edit of the person's own after that is still theirs.
        fs::write(folder.0.join("b.md"), "b, and a word of mine\n").unwrap();
        assert_eq!(copies.keep("rt_abc").unwrap(), BringIn::YourChanges(vec!["b.md".into()]));
        assert_eq!(fs::read_to_string(folder.0.join("b.md")).unwrap(), "b, and a word of mine\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_read_is_not_called_too_big() {
        use std::os::unix::fs::PermissionsExt;
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        let shut = folder.0.join("shut");
        fs::create_dir_all(&shut).unwrap();
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        let refused = RoutineCopies::new(&root.0).make("rt_abc", &folder.0);
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).unwrap();
        let refused = refused.unwrap_err();
        assert!(refused.contains("could not be read") && !refused.contains("too big"), "{refused}");
    }

    #[test]
    fn files_left_by_a_keep_that_could_not_finish_outlive_the_next_keep() {
        let (_folder, root, copies, copy) = one_file("a.md", "a\n");
        let aside = copy.with_extension("before");
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("0"), "the only copy\n").unwrap();
        fs::write(copy.join("a.md"), "b\n").unwrap();
        assert!(matches!(copies.keep("rt_abc").unwrap(), BringIn::Brought(_)));
        assert!(fs::read_dir(&root.0).unwrap().flatten().any(|e| fs::read_to_string(e.path().join("0")).is_ok_and(|t| t == "the only copy\n")));
    }

    #[test]
    fn a_case_only_rename_does_not_overwrite_a_distinct_new_file() {
        let (folder, _root, copies, copy) = one_file("report.txt", "routine input");
        if folder.0.join("Report.txt").exists() {
            return;
        }
        fs::rename(copy.join("report.txt"), copy.join("Report.txt")).unwrap();
        let yours = folder.0.join("Report.txt");
        fs::write(&yours, "the person's new report").unwrap();
        let receipt = copies.source_receipt("rt_abc").unwrap();
        let outcome = copies.keep_staged("rt_abc", &receipt).unwrap();
        assert_eq!(fs::read_to_string(yours).unwrap(), "the person's new report");
        assert_eq!(outcome, BringIn::YourChanges(vec!["Report.txt".into()]));
        assert!(folder.0.join("report.txt").exists());
    }

    #[test]
    fn a_name_respelled_in_capitals_only_is_kept_whatever_the_drive_makes_of_capitals() {
        let (folder, _root, copies, copy) = one_file("Readme.md", "words\n");
        fs::rename(copy.join("Readme.md"), copy.join("README.md")).unwrap();
        assert!(matches!(copies.keep("rt_abc").unwrap(), BringIn::Brought(_)));
        let names: Vec<_> = fs::read_dir(&folder.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names, vec!["README.md"]);
        assert_eq!(fs::read_to_string(folder.0.join("README.md")).unwrap(), "words\n");
    }

    #[cfg(windows)]
    #[test]
    fn job252_windows_routine_unlinks_dependencies_before_a_contended_copy_is_discarded() {
        use std::os::windows::fs::OpenOptionsExt;
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        for dependency in LINKED_DEPENDENCIES {
            fs::create_dir(folder.0.join(dependency)).unwrap();
            fs::write(folder.0.join(dependency).join("kept.txt"), dependency).unwrap();
        }
        fs::write(folder.0.join("held.txt"), b"original").unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_deps", &folder.0).unwrap();
        for dependency in LINKED_DEPENDENCIES {
            assert_eq!(fs::read_to_string(copy.join(dependency).join("kept.txt")).unwrap(), *dependency);
        }
        let before = copy.clone();
        crate::store_windows::routine_links::before_copy_remove(move || {
            for dependency in LINKED_DEPENDENCIES {
                assert_eq!(fs::symlink_metadata(before.join(dependency)).unwrap_err().kind(),
                    std::io::ErrorKind::NotFound, "links go before any ordinary child can be removed");
            }
        });
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(copy.join("held.txt")).unwrap();
        assert!(copies.discard("rt_deps").is_err());
        for dependency in LINKED_DEPENDENCIES {
            assert!(fs::symlink_metadata(copy.join(dependency)).is_err(), "links go before ordinary files");
            assert_eq!(fs::read_to_string(folder.0.join(dependency).join("kept.txt")).unwrap(), *dependency);
        }
        assert_eq!(copies.source("rt_deps"), Some(folder.0.clone()));
        drop(held);
        copies.discard("rt_deps").unwrap();
        assert!(!copy.exists());
    }

    #[cfg(windows)]
    #[test]
    fn job252_windows_routine_refuses_a_substituted_copy_root() {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        fs::write(folder.0.join("keep.txt"), b"original").unwrap();
        let copies = RoutineCopies::new(&root.0);
        let copy = copies.make("rt_deps", &folder.0).unwrap();
        fs::remove_dir_all(&copy).unwrap();
        crate::store_windows_tests::junction(&copy, &folder.0);
        assert!(copies.discard("rt_deps").is_err());
        assert_eq!(fs::read(folder.0.join("keep.txt")).unwrap(), b"original");
        assert_eq!(copies.source("rt_deps"), Some(folder.0.clone()));
        fs::remove_dir(&copy).unwrap();
    }

    #[test]
    fn cannot_be_named_so_as_to_climb_out_of_its_root() {
        let root = temp("locust-rtcopy-root-");
        let copies = RoutineCopies::new(&root.0);
        assert!(copies.path("../rt_x").is_err());
        assert!(copies.path("rt_a/../../b").is_err());
    }

    #[test]
    fn a_folder_too_big_to_copy_says_so_and_copies_nothing() {
        let (folder, root) = (temp("locust-rtcopy-folder-"), temp("locust-rtcopy-root-"));
        for n in 0..3 {
            fs::write(folder.0.join(format!("f{n}.txt")), "x").unwrap();
        }
        let copies = RoutineCopies::new(&root.0).with_limits(Limits { files: 2, bytes: MAX_COPY_BYTES });
        assert_eq!(
            copies.make("rt_big", &folder.0).unwrap_err(),
            "It answers in a copy of the folder, and this folder is too big to copy (more than 2 files or 1024 MB)."
        );
        assert!(!copies.path("rt_big").unwrap().exists());
        assert_eq!(too_big(LIMITS), "more than 20,000 files or 1024 MB");
    }
}

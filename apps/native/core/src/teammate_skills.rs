//! Per-teammate store of skills saved from tunes (Electron `main/teammate-skills.ts`).
//! Persisted under `<native>/teammate-skills/` (reading `<electron>/teammate-skills/` if native has none).

use crate::store::Store;
use crate::tune::{
    PublicTeammateSkill, TuneSkill, is_valid_skill_name, skill_markdown, tune_skill_of,
};
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_SKILLS_PER_TEAMMATE: usize = 20;
const SCHEMA_VERSION: u64 = 1;
const STORE_DIR: &str = "teammate-skills";
const INDEX_FILE: &str = "skills.json";
const UNREADABLE: &str = "The teammate skills record on disk could not be read.";
const INCOMPLETE: &str = "That skill could not be saved: it did not read whole. The teammate is unchanged.";
const NOT_SAVED: &str = "That skill could not be saved. The teammate is unchanged.";

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredTeammateSkill {
    pub skill_id: String,
    pub teammate_id: String,
    pub name: String,
    pub description: String,
    pub added_at: String,
    pub compare_id: Option<String>,
}

impl StoredTeammateSkill {
    fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("skillId".into(), json!(self.skill_id));
        obj.insert("teammateId".into(), json!(self.teammate_id));
        obj.insert("name".into(), json!(self.name));
        obj.insert("description".into(), json!(self.description));
        obj.insert("addedAt".into(), json!(self.added_at));
        if let Some(c) = &self.compare_id {
            obj.insert("compareId".into(), json!(c));
        }
        Value::Object(obj)
    }

    fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let teammate_id = obj.get("teammateId")?.as_str()?;
        let name = obj.get("name")?.as_str()?;
        let description = obj.get("description")?.as_str()?;
        let added_at = obj.get("addedAt").or_else(|| obj.get("createdAt"))?.as_str()?;
        if !is_safe_segment(teammate_id) || !is_valid_skill_name(name) || description.is_empty()
            || description.encode_utf16().count() > crate::tune::MAX_SKILL_DESCRIPTION
            || added_at.encode_utf16().count() > 40 {
            return None;
        }
        Some(Self {
            skill_id: obj.get("skillId").and_then(Value::as_str).map(str::to_owned)
                .unwrap_or_else(|| format!("legacy:{teammate_id}:{name}")),
            teammate_id: teammate_id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            added_at: added_at.to_owned(),
            compare_id: obj
                .get("compareId")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }
}

fn new_skill_id() -> String {
    format!("tsk_{}", crate::invariants::unique_nanos())
}

fn is_safe_segment(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80
        && !s.contains('/')
        && !s.contains('\\')
        && !s.contains("..")
        && !s.contains('\0')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An OS may say NotFound for a lookup through a regular file (Windows
/// ERROR_PATH_NOT_FOUND). Walk back to the first existing parent before
/// believing the index is absent. A broken link at the name is also a
/// refusal, not an invitation to use the old profile.
fn index_present(base: &Path) -> Result<bool, String> {
    let index = base.join(INDEX_FILE);
    match fs::symlink_metadata(&index) {
        Ok(_) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(_) => return Err(UNREADABLE.into()),
    }
    for parent in index.ancestors().skip(1) {
        match fs::symlink_metadata(parent) {
            // A directory link may be followed by this ordinary local
            // reader. Verify the followed parent really is a directory;
            // a broken reparse point is neither a directory nor absence.
            Ok(_) => return if fs::metadata(parent).is_ok_and(|m| m.is_dir()) {
                Ok(false)
            } else {
                Err(UNREADABLE.into())
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(UNREADABLE.into()),
        }
    }
    Err(UNREADABLE.into())
}

fn active_base_dir(store: &Store) -> Result<PathBuf, String> {
    let native_dir = store.root().join(STORE_DIR);
    if index_present(&native_dir)? {
        return Ok(native_dir);
    }
    let electron_dir = store.electron().join(STORE_DIR);
    if index_present(&electron_dir)? { Ok(electron_dir) } else { Ok(native_dir) }
}

/// Ensures native `teammate-skills/` holds any pre-existing Electron skills before we mutate it,
/// so Electron's folder remains untouched and read-only.
fn ensure_native_seed(store: &Store) -> Result<PathBuf, String> {
    let native_dir = store.root().join(STORE_DIR);
    if index_present(&native_dir)? {
        return Ok(native_dir);
    }
    let electron_dir = store.electron().join(STORE_DIR);
    let had_electron = index_present(&electron_dir)?;
    fs::create_dir_all(&native_dir).map_err(|e| e.to_string())?;
    if had_electron {
        let skills = read_index_at(&electron_dir)?;
        for sk in &skills {
            if is_safe_segment(&sk.teammate_id) && is_valid_skill_name(&sk.name) {
                let src = electron_dir
                    .join(&sk.teammate_id)
                    .join(&sk.name)
                    .join("SKILL.md");
                if let Ok(content) = fs::read_to_string(&src) {
                    let dst_dir = native_dir.join(&sk.teammate_id).join(&sk.name);
                    let _ = fs::create_dir_all(&dst_dir);
                    let _ = fs::write(dst_dir.join("SKILL.md"), content);
                }
            }
        }
        save_index_at(&native_dir, &skills)?;
    }
    Ok(native_dir)
}

fn read_index_at(base: &Path) -> Result<Vec<StoredTeammateSkill>, String> {
    let raw = match fs::read_to_string(base.join(INDEX_FILE)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !index_present(base)? => return Ok(Vec::new()),
        Err(_) => return Err(UNREADABLE.into()),
    };
    let v: Value = serde_json::from_str(&raw).map_err(|_| UNREADABLE.to_owned())?;
    if v.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION) {
        return Err(UNREADABLE.into());
    }
    let arr = v.get("skills").and_then(Value::as_array).ok_or_else(|| UNREADABLE.to_owned())?;
    Ok(arr.iter().filter_map(StoredTeammateSkill::from_json).collect())
}

fn save_index_at(base: &Path, skills: &[StoredTeammateSkill]) -> Result<(), String> {
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    let payload = json!({
        "schemaVersion": SCHEMA_VERSION,
        "skills": skills.iter().map(StoredTeammateSkill::to_json).collect::<Vec<_>>(),
    });
    let data = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    let tmp = base.join(format!("{INDEX_FILE}.{}.tmp", crate::invariants::unique_nanos()));
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, base.join(INDEX_FILE)).map_err(|e| e.to_string())
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static SKILL_BODY_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn take_skill_body_reads() -> usize { SKILL_BODY_READS.with(|reads| reads.replace(0)) }

fn read_skill_body_at(base: &Path, teammate_id: &str, name: &str) -> Option<String> {
    if !is_safe_segment(teammate_id) || !is_valid_skill_name(name) {
        return None;
    }
    let path = base.join(teammate_id).join(name).join("SKILL.md");
    #[cfg(any(test, feature = "test-hooks"))]
    SKILL_BODY_READS.with(|reads| reads.set(reads.get() + 1));
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix("---\n")
        && let Some(end) = after_open.find("\n---")
    {
        let body = after_open[end + 4..].trim();
        return (!body.is_empty()).then(|| body.to_owned());
    }
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn write_skill_dir_atomic(base: &Path, teammate_id: &str, skill: &TuneSkill, index: &[StoredTeammateSkill]) -> Result<(), String> {
    if !is_safe_segment(teammate_id) || !is_valid_skill_name(&skill.name) {
        return Err("That teammate or skill name is not safe for a folder.".into());
    }
    let tm_dir = base.join(teammate_id);
    fs::create_dir_all(&tm_dir).map_err(|e| e.to_string())?;
    let final_dir = tm_dir.join(&skill.name);
    let tmp_dir = tm_dir.join(format!(".{}.tmp-{}", skill.name, crate::invariants::unique_nanos()));
    let old_dir = tm_dir.join(format!(".{}.old-{}", skill.name, crate::invariants::unique_nanos()));

    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    if let Err(e) = fs::write(tmp_dir.join("SKILL.md"), skill_markdown(skill)) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(e.to_string());
    }
    let had_old = final_dir.exists();
    if had_old && let Err(e) = fs::rename(&final_dir, &old_dir) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(e.to_string());
    }
    if let Err(e) = fs::rename(&tmp_dir, &final_dir) {
        if had_old {
            let _ = fs::rename(&old_dir, &final_dir);
        }
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(e.to_string());
    }
    if let Err(error) = save_index_at(base, index) {
        let _ = fs::remove_dir_all(&final_dir);
        if had_old { let _ = fs::rename(&old_dir, &final_dir); }
        return Err(error);
    }
    if had_old {
        let _ = fs::remove_dir_all(&old_dir);
    }
    Ok(())
}

fn to_public(base: &Path, sk: StoredTeammateSkill) -> PublicTeammateSkill {
    let file_path = base.join(&sk.teammate_id).join(&sk.name).join("SKILL.md");
    let body = read_skill_body_at(base, &sk.teammate_id, &sk.name);
    PublicTeammateSkill {
        skill_id: sk.skill_id,
        teammate_id: sk.teammate_id,
        name: sk.name,
        description: sk.description,
        body,
        added_at: sk.added_at,
        compare_id: sk.compare_id,
        file: file_path.exists().then(|| file_path.to_string_lossy().into_owned()),
    }
}

/// Resolved, validated index rows for the edit dialog's stamped drawing cache.
pub struct EditIndex {
    base: PathBuf,
    skills: Vec<StoredTeammateSkill>,
}

impl EditIndex {
    pub fn body_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.skills.iter().map(|skill| self.base.join(&skill.teammate_id).join(&skill.name).join("SKILL.md"))
    }

    pub fn read(&self) -> Vec<PublicTeammateSkill> {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.skills.iter().cloned().map(|skill| to_public(&self.base, skill)).collect()
    }
}

pub const EDIT_INDEX_PATH: &str = "teammate-skills/skills.json";

pub fn edit_index(store: &Store, teammate_id: &str) -> Result<EditIndex, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Presentation cannot substitute the older Electron list on a refusal:
    // only an absent index may fall back. NotADirectory, permission denied,
    // an index which is itself a directory, and other failures are unknown.
    let base = active_base_dir(store)?;
    let skills = read_index_at(&base)?.into_iter().filter(|skill| skill.teammate_id == teammate_id).collect();
    Ok(EditIndex { base, skills })
}

pub fn list_checked(store: &Store, teammate_id: Option<&str>) -> Result<Vec<PublicTeammateSkill>, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = active_base_dir(store)?;
    Ok(read_index_at(&base)?
        .into_iter()
        .filter(|s| teammate_id.is_none_or(|id| s.teammate_id == id))
        .map(|s| to_public(&base, s))
        .collect())
}

/// Electron's PublicTeammateSkill is the index row, not SKILL.md or its path.
pub(crate) fn desk_index(store: &Store) -> Result<Vec<StoredTeammateSkill>, String> {
    // Do not let the checked browser reader treat a non-directory
    // ancestor as a simply missing index on Windows.
    active_base_dir(store)?;
    let Some(value) = crate::desk_reads::profile_json(store, EDIT_INDEX_PATH)? else {
        return Ok(Vec::new());
    };
    if value["schemaVersion"] != SCHEMA_VERSION {
        return Err(UNREADABLE.into());
    }
    let rows = value["skills"].as_array().ok_or(UNREADABLE)?;
    Ok(rows.iter().filter_map(StoredTeammateSkill::from_json).collect())
}

pub fn list(store: &Store, teammate_id: Option<&str>) -> Vec<PublicTeammateSkill> {
    list_checked(store, teammate_id).unwrap_or_default()
}

pub fn folder_of(store: &Store, teammate_id: &str) -> Option<PathBuf> {
    if !is_safe_segment(teammate_id) {
        return None;
    }
    let dir = active_base_dir(store).ok()?.join(teammate_id);
    dir.is_dir().then_some(dir)
}

pub fn skill_names_for(store: &Store, teammate_id: &str) -> Vec<String> {
    list(store, Some(teammate_id))
        .into_iter()
        .map(|s| s.name)
        .collect()
}

pub fn kept_skill_text(store: &Store, teammate_id: &str, name: &str) -> Option<String> {
    if !is_safe_segment(teammate_id) || !is_valid_skill_name(name) {
        return None;
    }
    let base = active_base_dir(store).ok()?;
    let path = base.join(teammate_id).join(name).join("SKILL.md");
    fs::read_to_string(path).ok()
}

pub fn add(
    store: &Store,
    teammate_id: &str,
    skill: &TuneSkill,
    compare_id: Option<&str>,
) -> Result<PublicTeammateSkill, String> {
    add_at(store, teammate_id, skill, compare_id, || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn add_at(
    store: &Store,
    teammate_id: &str,
    skill: &TuneSkill,
    compare_id: Option<&str>,
    now: impl FnOnce() -> String,
) -> Result<PublicTeammateSkill, String> {
    let clean = tune_skill_of(&skill.to_json()).filter(|_| is_safe_segment(teammate_id))
        .ok_or_else(|| INCOMPLETE.to_owned())?;
    // The person reads what this answers: a lock's or the disk's own words are not for them.
    let _g = LOCK.lock().map_err(|_| NOT_SAVED.to_owned())?;
    let _others = crate::shared_write::hold(store.root(), "teammate-skills").map_err(|_| NOT_SAVED.to_owned())?;
    let base = ensure_native_seed(store).map_err(|why| if why == UNREADABLE { why } else { NOT_SAVED.to_owned() })?;
    let mut skills = read_index_at(&base)?;
    skills.retain(|row| row.teammate_id != teammate_id || row.name != clean.name);
    if skills.iter().filter(|s| s.teammate_id == teammate_id).count() >= MAX_SKILLS_PER_TEAMMATE {
        return Err(format!("A teammate keeps at most {MAX_SKILLS_PER_TEAMMATE} skills. Remove one in Edit teammate first."));
    }
    let entry = StoredTeammateSkill {
        skill_id: new_skill_id(),
        teammate_id: teammate_id.to_owned(),
        name: clean.name.clone(),
        description: clean.description.clone(),
        added_at: now(),
        compare_id: compare_id.filter(|id| !id.is_empty() && id.encode_utf16().count() <= 80).map(str::to_owned),
    };
    skills.push(entry.clone());
    write_skill_dir_atomic(&base, teammate_id, &clean, &skills).map_err(|_| NOT_SAVED.to_owned())?;
    Ok(to_public(&base, entry))
}

pub fn remove(store: &Store, skill_id: &str) -> Result<bool, String> {
    let _g = LOCK.lock().map_err(|e| e.to_string())?;
    let _others = crate::shared_write::hold(store.root(), "teammate-skills")?;
    let base = ensure_native_seed(store)?;
    let mut skills = read_index_at(&base)?;
    let Some(pos) = skills.iter().position(|s| s.skill_id == skill_id) else {
        return Ok(false);
    };
    let removed = skills.remove(pos);
    save_index_at(&base, &skills)?;
    if is_safe_segment(&removed.teammate_id) && is_valid_skill_name(&removed.name) {
        let _ = fs::remove_dir_all(base.join(&removed.teammate_id).join(&removed.name));
    }
    Ok(true)
}

pub fn remove_for_teammate(store: &Store, teammate_id: &str) -> Result<usize, String> {
    if !is_safe_segment(teammate_id) {
        return Ok(0);
    }
    let _g = LOCK.lock().map_err(|e| e.to_string())?;
    let _others = crate::shared_write::hold(store.root(), "teammate-skills")?;
    let base = ensure_native_seed(store)?;
    let mut skills = read_index_at(&base)?;
    let before = skills.len();
    skills.retain(|s| s.teammate_id != teammate_id);
    let removed = before - skills.len();
    if removed > 0 {
        save_index_at(&base, &skills)?;
    }
    let _ = fs::remove_dir_all(base.join(teammate_id));
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempRoot(PathBuf);
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_store(name: &str) -> (TempRoot, Store) {
        let dir = std::env::temp_dir().join(format!(
            "locust-teammate-skills-{name}-{}-{}",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        let native = dir.join("native");
        let electron = dir.join("electron");
        fs::create_dir_all(&native).unwrap();
        fs::create_dir_all(&electron).unwrap();
        (TempRoot(dir), Store::new(native, electron).unwrap())
    }

    #[test]
    fn saves_replaces_same_name_caps_at_20_and_removes() {
        let (_tmp, store) = test_store("cap");
        for i in 0..23 {
            let result = add(
                &store,
                "tm_1",
                &TuneSkill {
                    name: format!("skill-{i}"),
                    description: format!("Use for {i}"),
                    body: format!("Step {i}"),
                },
                Some(&format!("cmp_{i}")),
            );
            if i < MAX_SKILLS_PER_TEAMMATE {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err(), "A teammate keeps at most 20 skills. Remove one in Edit teammate first.");
                assert!(kept_skill_text(&store, "tm_1", &format!("skill-{i}")).is_none());
            }
        }
        add(
            &store,
            "tm_1",
            &TuneSkill {
                name: "skill-19".into(),
                description: "Updated desc".into(),
                body: "Updated body".into(),
            },
            Some("cmp_new"),
        )
        .unwrap();

        let listed = list(&store, Some("tm_1"));
        assert_eq!(listed.len(), MAX_SKILLS_PER_TEAMMATE);
        let newest = listed.last().unwrap();
        assert_eq!(newest.name, "skill-19");
        assert_eq!(newest.description, "Updated desc");
        assert_eq!(newest.body.as_deref(), Some("Updated body"));
        assert!(store.root().join(STORE_DIR).join("tm_1").join("skill-0").is_dir(), "refusing the twenty-first does not evict the first");

        let md = kept_skill_text(&store, "tm_1", "skill-19").unwrap();
        assert!(md.contains(r#"description: "Updated desc""#));
        assert!(md.contains("Updated body"));

        remove(&store, &newest.skill_id).unwrap();
        assert!(!store.root().join(STORE_DIR).join("tm_1").join("skill-19").exists());

        remove_for_teammate(&store, "tm_1").unwrap();
        assert!(list(&store, Some("tm_1")).is_empty());
        assert!(!store.root().join(STORE_DIR).join("tm_1").exists());
    }
    fn check_cause() -> TuneSkill {
        TuneSkill { name: "check-the-cause".into(), description: "Use when a cause is asked for.".into(), body: "Quote the line that shows the failure.".into() }
    }

    // a-tune-can-give-a-claude-teammate-a-skill.test.ts:155–178
    // case: are kept as Claude Code’s own shape, one a name, with the tune each came from
    #[test]
    fn a_teammate_skill_keeps_its_claude_shape_provenance_and_owner_across_replacement() {
        let (_tmp, store) = test_store("whole");
        let skill = check_cause();
        let clock = || "2026-10-21T12:00:00.000Z".into();
        assert!(list_checked(&store, None).unwrap().is_empty());
        let entry = add_at(&store, "tm_wren", &skill, Some("cmp_skill"), clock).unwrap();
        assert_eq!((&*entry.teammate_id, &*entry.name, &*entry.description, entry.compare_id.as_deref(), &*entry.added_at),
            ("tm_wren", &*skill.name, &*skill.description, Some("cmp_skill"), "2026-10-21T12:00:00.000Z"));
        assert_eq!(kept_skill_text(&store, "tm_wren", &skill.name), Some(skill_markdown(&skill)));
        let updated = TuneSkill { description: "When explaining the evidence.".into(), ..skill.clone() };
        let replacement = add_at(&store, "tm_wren", &updated, None, clock).unwrap();
        assert_eq!(list_checked(&store, Some("tm_wren")).unwrap(), [replacement.clone()]);
        assert_eq!((&*replacement.name, &*replacement.description, replacement.compare_id), (&*updated.name, &*updated.description, None));
        let folder = folder_of(&store, "tm_wren").unwrap();
        let filenames = || fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        assert_eq!(filenames(), [std::ffi::OsString::from(&skill.name)]);
        assert_eq!(kept_skill_text(&store, "tm_wren", &skill.name), Some(skill_markdown(&updated)));
        add_at(&store, "tm_ada", &TuneSkill { name: "other-skill".into(), ..skill.clone() }, None, clock).unwrap();
        assert_eq!(list(&store, None).into_iter().map(|s| s.teammate_id).collect::<Vec<_>>(), ["tm_wren", "tm_ada"]);
        assert_eq!(list(&store, Some("tm_ada")).into_iter().map(|s| s.name).collect::<Vec<_>>(), ["other-skill"]);
        assert!(remove(&store, &replacement.skill_id).unwrap());
        assert!(list(&store, Some("tm_wren")).is_empty());
        assert_eq!(kept_skill_text(&store, "tm_wren", &skill.name), None);
        assert_eq!(remove_for_teammate(&store, "tm_ada").unwrap(), 1);
        assert!(list(&store, None).is_empty());
        let mut names: Vec<_> = fs::read_dir(store.root().join(STORE_DIR)).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["skills.json", "tm_wren"].map(std::ffi::OsString::from));
        assert!(filenames().is_empty());
    }

    #[test]
    fn job217_edit_index_falls_back_only_when_the_native_index_is_absent() {
        let (_tmp, store) = test_store("edit-index-authority");
        let native = store.root().join(STORE_DIR);
        let electron = store.electron().join(STORE_DIR);
        let skill = add(&store, "tm_wren", &check_cause(), None).unwrap();
        // A valid previous Electron profile exists. It is a fallback only when
        // there is genuinely no native index, not when we cannot read it.
        fs::rename(&native, &electron).unwrap();
        let got = edit_index(&store, "tm_wren").unwrap().read();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].skill_id, skill.skill_id);
        fs::create_dir_all(native.join(INDEX_FILE)).unwrap();
        assert!(matches!(edit_index(&store, "tm_wren"), Err(error) if error == UNREADABLE));
        fs::remove_dir_all(&native).unwrap();
        fs::write(&native, b"not a directory").unwrap();
        assert!(matches!(edit_index(&store, "tm_wren"), Err(error) if error == UNREADABLE),
            "a lookup through a non-directory must not read the older Electron list");
        fs::remove_file(&native).unwrap();
        assert_eq!(edit_index(&store, "tm_wren").unwrap().read()[0].skill_id, skill.skill_id);
    }

    #[test]
    fn job252_non_directory_skill_ancestor_never_substitutes_older_skills() {
        let (_tmp, store) = test_store("blocked-ancestor");
        let native = store.root().join(STORE_DIR);
        let electron = store.electron().join(STORE_DIR);
        let skill = add(&store, "tm_wren", &check_cause(), None).unwrap();
        fs::rename(&native, &electron).unwrap();
        let older = fs::read(electron.join(INDEX_FILE)).unwrap();
        // A genuinely absent folder still allows the companion.
        assert_eq!(list_checked(&store, Some("tm_wren")).unwrap()[0].skill_id, skill.skill_id);
        assert!(folder_of(&store, "tm_wren").is_some());
        assert!(kept_skill_text(&store, "tm_wren", &skill.name).is_some());
        // A regular file at the native directory name is not absence;
        // neither a list nor the run's own skill-folder lookup may fall back.
        fs::write(&native, b"not a folder").unwrap();
        assert!(matches!(edit_index(&store, "tm_wren"), Err(error) if error == UNREADABLE));
        assert!(matches!(list_checked(&store, Some("tm_wren")), Err(error) if error == UNREADABLE));
        assert!(folder_of(&store, "tm_wren").is_none());
        assert!(kept_skill_text(&store, "tm_wren", &skill.name).is_none());
        assert!(desk_index(&store).is_err());
        assert!(add(&store, "tm_wren", &check_cause(), None).is_err());
        assert_eq!(fs::read(&native).unwrap(), b"not a folder");
        assert_eq!(fs::read(electron.join(INDEX_FILE)).unwrap(), older);
        fs::remove_file(&native).unwrap();
        fs::create_dir(&native).unwrap();
        assert_eq!(list_checked(&store, Some("tm_wren")).unwrap()[0].skill_id, skill.skill_id);
        // The ancestor may also be the profile root itself.
        fs::remove_dir(&native).unwrap();
        // The file programs take turns on (`shared_write`) stays in the profile.
        fs::remove_dir_all(store.root()).unwrap();
        fs::write(store.root(), b"not a profile").unwrap();
        assert!(matches!(edit_index(&store, "tm_wren"), Err(error) if error == UNREADABLE));
        assert!(matches!(list_checked(&store, Some("tm_wren")), Err(error) if error == UNREADABLE));
        assert_eq!(fs::read(electron.join(INDEX_FILE)).unwrap(), older);
    }

    // a-tune-can-give-a-claude-teammate-a-skill.test.ts:180–191
    // case: refuse what will not read whole, past twenty, and a record that cannot be read
    #[test]
    fn a_teammate_skill_refuses_an_invalid_name_or_owner_over_cap_or_corrupt_index() {
        let (_tmp, store) = test_store("refuse");
        let skill = check_cause();
        let clock = || "2026-10-21T12:00:00.000Z".into();
        let add = |owner: &str, skill: &TuneSkill| add_at(&store, owner, skill, None, clock);
        let bad = TuneSkill { name: "Bad Name".into(), ..skill.clone() };
        assert_eq!(add("tm_wren", &bad).unwrap_err(), INCOMPLETE);
        assert_eq!(add("../escape", &skill).unwrap_err(), INCOMPLETE);
        for i in 0..MAX_SKILLS_PER_TEAMMATE {
            add("tm_wren", &TuneSkill { name: format!("skill-{i}"), ..skill.clone() }).unwrap();
        }
        let kept = list_checked(&store, Some("tm_wren")).unwrap();
        assert_eq!(kept.len(), 20);
        assert_eq!(add("tm_wren", &skill).unwrap_err(), "A teammate keeps at most 20 skills. Remove one in Edit teammate first.");
        assert_eq!(list_checked(&store, Some("tm_wren")).unwrap(), kept, "full must refuse without displacing any skill");
        assert!(kept_skill_text(&store, "tm_wren", &skill.name).is_none());
        let replacement = TuneSkill { name: "skill-3".into(), body: "New words.".into(), ..skill.clone() };
        assert_eq!(add("tm_wren", &replacement).unwrap().name, "skill-3");
        let index = store.root().join(STORE_DIR).join(INDEX_FILE);
        fs::write(&index, "{ not json").unwrap();
        assert_eq!(list_checked(&store, Some("tm_wren")).unwrap_err(), UNREADABLE);
        assert_eq!(add("tm_wren", &replacement).unwrap_err(), UNREADABLE);
        assert_eq!(fs::read_to_string(index).unwrap(), "{ not json");
        assert_eq!(kept_skill_text(&store, "tm_wren", "skill-3"), Some(skill_markdown(&replacement)));
    }

}

#[cfg(test)]
mod added_at_tests {
    use super::*;

    // Electron apps/desktop/src/main/teammate-skills.ts:47 (af9822642): a record's date is read only up to 40
    // characters; a longer one makes the record unreadable, so it is skipped.
    #[test]
    fn a_record_whose_date_runs_past_forty_characters_is_skipped() {
        let dir = std::env::temp_dir().join(format!("locust-skill-dates-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let (native, electron) = (dir.join("native"), dir.join("electron"));
        fs::create_dir_all(native.join(STORE_DIR)).unwrap();
        fs::create_dir_all(&electron).unwrap();
        let store = Store::new(native.clone(), electron).unwrap();
        let row = |name: &str, at: String| json!({"teammateId": "tm_1", "name": name, "description": "Use it.", "addedAt": at});
        let index = json!({"schemaVersion": SCHEMA_VERSION, "skills": [row("forty", "x".repeat(40)), row("forty-one", "x".repeat(41))]});
        fs::write(native.join(STORE_DIR).join(INDEX_FILE), index.to_string()).unwrap();
        let names: Vec<String> = list(&store, Some("tm_1")).into_iter().map(|s| s.name).collect();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(names, ["forty"]);
    }
}

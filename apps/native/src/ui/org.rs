//! Conversation organization persistence.
//!
//! Electron keeps titles, pins and settled marks in `teammates.json`, and projects in
//! `groups.json` (`main/teammate-store.ts`, `main/group-store.ts`). Native reads those
//! files from Electron's data folder read-only, and writes only under the native data
//! folder via `store::Store` — same field shapes so existing pins/names show.

use crate::settled::SettledEntry;
use crate::store::Store;
pub use locust_core::groups::{Group, GroupMembership, GroupRoute, LeftMembership};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_MISSION_PINS: usize = 50;
pub const MAX_MISSION_TITLES: usize = 1_000;
pub const MAX_MISSION_TITLE_LENGTH: usize = 120;
pub const MAX_MISSION_SETTLED: usize = 1_000;
const MAX_FILE_BYTES: u64 = 1_000_000;
/// The teammates file names the teammate of every turn there ever was; the store reads as much of it (`most_bytes`).
const MAX_TEAMMATES_BYTES: u64 = 64 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrgState {
    pub titles: HashMap<String, String>,
    pub pins: Vec<String>,
    pub settled: HashMap<String, SettledEntry>,
    pub groups: Vec<Group>,
    pub members: HashMap<String, GroupMembership>,
    pub left: HashMap<String, Vec<LeftMembership>>,
    pub groups_unreadable: bool,
    pub teammates_org_unreadable: bool,
    /// The routines file is there and would not read (Sidebar.tsx's `unreadable` names it beside the roster).
    pub routines_unreadable: bool,
    /// The saved routines, by id, name and how many steps (Sidebar.tsx's `routines`), so a run says whose it is.
    pub routines: Vec<RoutineName>,
}

/// One saved routine as the sidebar and the header name it (PublicRoutine's `routineId`, `name`, `steps.length`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutineName {
    pub id: String,
    pub name: String,
    pub steps: usize,
    /// The teammate who runs it (`teammateId`), for the face its waiting card wears.
    pub teammate: Option<String>,
    /// Its copy's changes waiting for Keep or Discard (`staged`): how many files, changed and deleted.
    pub staged_files: Option<usize>,
}

fn safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn read_capped(path: &Path, max: u64) -> Result<Option<String>, String> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("unreadable".into()),
    };
    let mut text = String::new();
    file.take(max + 1)
        .read_to_string(&mut text)
        .map_err(|_| "unreadable".to_string())?;
    if text.len() as u64 > max {
        return Err("unreadable".into());
    }
    Ok(Some(text))
}

fn utf16_prefix(value: &str, max: usize) -> String {
    let mut count = 0;
    value
        .chars()
        .take_while(|c| {
            count += c.len_utf16();
            count <= max
        })
        .collect()
}

fn parse_titles(record: &Value) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    let Some(obj) = record.get("missionTitles").and_then(|v| v.as_object()) else {
        return titles;
    };
    for (mission_id, title) in obj {
        if titles.len() >= MAX_MISSION_TITLES {
            break;
        }
        if !safe_id(mission_id) {
            continue;
        }
        let Some(raw) = title.as_str() else {
            continue;
        };
        let trimmed = utf16_prefix(raw.trim(), MAX_MISSION_TITLE_LENGTH);
        // Electron uses UTF-16 length; ASCII titles match. Cap by chars for parity tests.
        let utf16 = trimmed.encode_utf16().count();
        if utf16 == 0 || utf16 > MAX_MISSION_TITLE_LENGTH {
            continue;
        }
        titles.insert(mission_id.clone(), trimmed);
    }
    titles
}

fn parse_pins(record: &Value) -> Vec<String> {
    let mut pins = Vec::new();
    let Some(arr) = record.get("missionPins").and_then(|v| v.as_array()) else {
        return pins;
    };
    for mission_id in arr {
        if pins.len() >= MAX_MISSION_PINS {
            break;
        }
        let Some(id) = mission_id.as_str() else {
            continue;
        };
        if safe_id(id) && !pins.iter().any(|p| p == id) {
            pins.push(id.to_owned());
        }
    }
    pins
}

fn parse_settled(record: &Value) -> HashMap<String, SettledEntry> {
    let mut settled = HashMap::new();
    let Some(obj) = record.get("missionSettled").and_then(|v| v.as_object()) else {
        return settled;
    };
    for (mission_id, entry) in obj {
        if settled.len() >= MAX_MISSION_SETTLED {
            break;
        }
        if !safe_id(mission_id) || !entry.is_object() {
            continue;
        }
        let Some(at) = entry.get("at").and_then(|v| v.as_str()) else {
            continue;
        };
        if chrono::DateTime::parse_from_rfc3339(at).is_err() {
            continue;
        }
        let until = entry.get("until").and_then(|v| v.as_str()).and_then(|u| {
            chrono::DateTime::parse_from_rfc3339(u)
                .ok()
                .map(|_| u.to_owned())
        });
        settled.insert(
            mission_id.clone(),
            SettledEntry {
                at: at.to_owned(),
                until,
            },
        );
    }
    settled
}

type TeammatesOrg = (
    HashMap<String, String>,
    Vec<String>,
    HashMap<String, SettledEntry>,
);
fn parse_teammates_org(text: &str) -> Result<TeammatesOrg, String> {
    let file: Value = serde_json::from_str(text).map_err(|_| "unreadable".to_string())?;
    if !file.is_object() || file.get("schemaVersion") != Some(&json!(1)) {
        return Err("unreadable".into());
    }
    Ok((parse_titles(&file), parse_pins(&file), parse_settled(&file)))
}

/// Load organization state: Electron (read-only) as base, native overlay on top.
pub fn load_org(store: &Store) -> OrgState {
    let mut state = OrgState::default();
    let electron = store.electron();

    match read_capped(&electron.join("teammates.json"), MAX_TEAMMATES_BYTES) {
        Ok(Some(text)) => match parse_teammates_org(&text) {
            Ok((titles, pins, settled)) => {
                state.titles = titles;
                state.pins = pins;
                state.settled = settled;
            }
            Err(_) => state.teammates_org_unreadable = true,
        },
        Ok(None) => {}
        Err(_) => state.teammates_org_unreadable = true,
    }

    if let Ok(path) = store.teammates_json_path() {
        match read_capped(&path, MAX_TEAMMATES_BYTES) {
            Ok(None) => {}
            Ok(Some(text)) => match parse_teammates_org(&text) {
                Ok((titles, pins, settled)) => {
                    state.titles = titles;
                    state.pins = pins;
                    state.settled = settled;
                    state.teammates_org_unreadable = false;
                }
                Err(_) => state.teammates_org_unreadable = true,
            },
            Err(_) => state.teammates_org_unreadable = true,
        }
    }

    match locust_core::groups::load_groups(store) {
        Ok(listed) => {
            state.groups = listed.groups;
            state.members = listed.members;
            state.left = listed.left;
        }
        Err(_) => state.groups_unreadable = true,
    }
    state.routines_unreadable = routines_unreadable(store);
    state.routines = routine_names(store);
    state
}

/// Every change the window makes to names, pins and put-away marks: under teammates.json's own lock, and made to the
/// file as it is now, so a name or a teammate the engine saved meanwhile (a relayed turn is named there) is kept.
/// A refused change leaves what is on screen as it was. `make` takes no lock of its own.
pub fn change(
    store: &Store,
    state: &mut OrgState,
    make: impl FnOnce(&Store, &mut OrgState) -> Result<(), String>,
) -> Result<(), String> {
    let _gate = locust_core::people::hold_writes_for(store)?;
    let now = load_org(store);
    state.teammates_org_unreadable = now.teammates_org_unreadable;
    if now.teammates_org_unreadable {
        // What is on screen stays; there is no file to add to.
        return Err("Teammates could not be read".into());
    }
    let mut next = state.clone();
    next.titles = now.titles;
    next.pins = now.pins;
    next.settled = now.settled;
    make(store, &mut next)?;
    *state = next;
    Ok(())
}

/// The saved routines from the same file, read only; none when it is missing or unreadable.
pub fn routine_names(store: &Store) -> Vec<RoutineName> {
    let own = store.root().join("routines.json");
    let path = if own.exists() { own } else { store.electron().join("routines.json") };
    let Ok(Some(text)) = read_capped(&path, MAX_FILE_BYTES) else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    value["routines"].as_array().into_iter().flatten()
        .filter_map(|r| Some(RoutineName {
            id: r["routineId"].as_str()?.to_owned(),
            name: r["name"].as_str().unwrap_or("").to_owned(),
            steps: r["steps"].as_array().map_or(0, Vec::len),
            teammate: r["teammateId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
            staged_files: r.get("staged").filter(|v| v.is_object()).map(|staged| {
                ["changed", "deleted"].iter().map(|k| staged[*k].as_array().map_or(0, Vec::len)).sum()
            }),
        }))
        .collect()
}

/// The routines file the routines list reads -- this profile's own, else the one Electron kept -- is there and would
/// not read as routines. Read only: nothing is seeded or written while the sidebar asks.
fn routines_unreadable(store: &Store) -> bool {
    let own = store.root().join("routines.json");
    let path = if own.exists() { own } else { store.electron().join("routines.json") };
    match read_capped(&path, MAX_FILE_BYTES) {
        Ok(None) => false,
        Ok(Some(text)) => serde_json::from_str::<serde_json::Value>(&text)
            .map(|value| value["schemaVersion"] != 1 || !value["routines"].is_array())
            .unwrap_or(true),
        Err(_) => true,
    }
}

fn now_iso() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Approximate RFC3339 UTC; sufficient for settle `at` and tests that check parseability.
    let secs = (ms / 1000) as i64;
    let millis = (ms % 1000) as u32;
    chrono::DateTime::from_timestamp(secs, millis * 1_000_000)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".into())
}

fn write_atomic(store: &Store, path: &Path, body: &str) -> io::Result<()> {
    let path = store.check(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid org path"))?;
    std::fs::create_dir_all(parent)?;
    // Refuse if create_dir somehow pointed at Electron/Codex (check the resolved parent).
    let _ = store.check(parent)?;
    let temporary = path.with_extension(format!(
        "{}.tmp",
        crate::invariants::unique_nanos()
    ));
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| -> io::Result<()> {
        let mut file = options.open(&temporary)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    std::fs::rename(&temporary, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

fn teammates_body(state: &OrgState) -> String {
    let titles = Value::Object(
        state
            .titles
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect(),
    );
    let settled = Value::Object(
        state
            .settled
            .iter()
            .map(|(k, v)| {
                let mut obj = serde_json::Map::new();
                obj.insert("at".into(), json!(v.at));
                if let Some(until) = &v.until {
                    obj.insert("until".into(), json!(until));
                }
                (k.clone(), Value::Object(obj))
            })
            .collect(),
    );
    serde_json::to_string_pretty(&json!({
        "schemaVersion": 1,
        "teammates": [],
        "missionOwners": {},
        "missionTitles": titles,
        "missionPins": state.pins,
        "missionSettled": settled,
        "settings": {}
    }))
    .unwrap_or_else(|_| "{\"schemaVersion\":1}\n".into())
        + "\n"
}

fn source_file(store: &Store, path: &Path, name: &str, max: u64) -> Result<Value, String> {
    let text = match read_capped(path, max)? {
        Some(text) => Some(text),
        None => read_capped(&store.electron().join(name), max)?,
    };
    match text {
        None => Ok(json!({"schemaVersion": 1})),
        Some(text) => {
            let value: Value = serde_json::from_str(&text).map_err(|_| "unreadable".to_owned())?;
            if !value.is_object() {
                return Err("unreadable".into());
            }
            Ok(value)
        }
    }
}

fn persist_teammates(store: &Store, state: &OrgState) -> Result<(), String> {
    if state.teammates_org_unreadable {
        return Err("Teammates could not be read".into());
    }
    let path = store.teammates_json_path().map_err(|e| e.to_string())?;
    let mut body = source_file(store, &path, "teammates.json", MAX_TEAMMATES_BYTES)?;
    let org: Value = serde_json::from_str(&teammates_body(state)).map_err(|e| e.to_string())?;
    for key in ["missionTitles", "missionPins", "missionSettled"] {
        body[key] = org[key].clone();
    }
    let text = serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?;
    write_atomic(store, &path, &text).map_err(|e| e.to_string())
}

fn pin_mission_inner(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    pinned: bool,
) -> Result<(), String> {
    if !safe_id(mission_id) {
        return Err("Mission id is invalid".into());
    }
    let others: Vec<String> = state
        .pins
        .iter()
        .filter(|id| id.as_str() != mission_id)
        .cloned()
        .collect();
    if !pinned {
        if others.len() == state.pins.len() {
            return Ok(());
        }
        state.pins = others;
        return persist_teammates(store, state);
    }
    if others.len() >= MAX_MISSION_PINS {
        return Err(format!(
            "At most {MAX_MISSION_PINS} conversations can be pinned"
        ));
    }
    state.pins = std::iter::once(mission_id.to_owned())
        .chain(others)
        .collect();
    persist_teammates(store, state)
}

fn rename_mission_inner(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    title: &str,
) -> Result<(), String> {
    if !safe_id(mission_id) {
        return Err("Mission id is invalid".into());
    }
    let trimmed = utf16_prefix(title.trim(), MAX_MISSION_TITLE_LENGTH);
    if trimmed.is_empty() {
        if !state.titles.contains_key(mission_id) {
            return Ok(());
        }
        state.titles.remove(mission_id);
        return persist_teammates(store, state);
    }
    if state.titles.len() >= MAX_MISSION_TITLES && !state.titles.contains_key(mission_id) {
        return Err("Too many renamed conversations".into());
    }
    state.titles.insert(mission_id.to_owned(), trimmed);
    persist_teammates(store, state)
}

fn settle_mission_inner(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    settled: Option<Option<String>>,
) -> Result<(), String> {
    if !safe_id(mission_id) {
        return Err("Mission id is invalid".into());
    }
    match settled {
        None => {
            if !state.settled.contains_key(mission_id) {
                return Ok(());
            }
            state.settled.remove(mission_id);
            persist_teammates(store, state)
        }
        Some(until) => {
            if let Some(ref until) = until
                && chrono::DateTime::parse_from_rfc3339(until).is_err()
            {
                return Err("Snooze time is invalid".into());
            }
            if !state.settled.contains_key(mission_id) && state.settled.len() >= MAX_MISSION_SETTLED
            {
                return Err("Too many settled conversations".into());
            }
            state.settled.insert(
                mission_id.to_owned(),
                SettledEntry {
                    at: now_iso(),
                    until,
                },
            );
            persist_teammates(store, state)
        }
    }
}

fn refresh_groups(store: &Store, state: &mut OrgState) -> Result<(), String> {
    let listed = locust_core::groups::load_groups(store)?;
    state.groups = listed.groups;
    state.members = listed.members;
    state.left = listed.left;
    state.groups_unreadable = false;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TICK: AtomicU64 = AtomicU64::new(0);

    pub(crate) struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let n = TICK.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "locust-org-{}-{}-{}",
                std::process::id(),
                n,
                crate::invariants::unique_nanos()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        pub(super) fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn temp_store() -> (Temp, Store) {
        let dir = Temp::new();
        let electron = dir.path().join("electron");
        let native = dir.path().join("native");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::create_dir_all(&native).unwrap();
        let store = Store::new(native, electron).unwrap();
        (dir, store)
    }

    // Electron: apps/desktop/src/main/a-conversation-can-be-pinned.test.ts:24
    // case: is kept, newest pin first, and still there after Locust opens again
    #[test]
    fn a_conversation_can_be_pinned_persists() {
        let (_dir, store) = temp_store();
        let mut window = crate::State::default();
        window.data = Some(store.clone());
        crate::sidebar::apply_org_action(&mut window, "m_1", "pin");
        assert_eq!(window.org.pins, vec!["m_1"], "Sidebar Pin writes the selected conversation");
        crate::sidebar::apply_org_action(&mut window, "m_2", "pin");
        assert_eq!(window.org.pins, vec!["m_2", "m_1"], "the newest pin comes first");
        // A store request can set `true` for an already pinned ID (a window press toggles).
        pin_mission(&store, &mut window.org, "m_1", true).unwrap();
        assert_eq!(window.org.pins, vec!["m_1", "m_2"]);
        crate::sidebar::apply_org_action(&mut window, "m_2", "pin");
        let again = load_org(&store);
        assert_eq!(again.pins, vec!["m_1".to_string()]);
    }

    // Electron: apps/desktop/src/main/a-conversation-can-be-pinned.test.ts:35
    // case: takes no id it would not take for a name, and stops at the cap with a reason
    #[test]
    fn pin_rejects_bad_id_and_caps_at_fifty() {
        let (_dir, store) = temp_store();
        let mut state = OrgState::default();
        assert!(pin_mission(&store, &mut state, "../escape", true).is_err());
        for at in 0..MAX_MISSION_PINS {
            pin_mission(&store, &mut state, &format!("m_{at}"), true).unwrap();
        }
        let err = pin_mission(&store, &mut state, "m_one_more", true).unwrap_err();
        assert!(err.contains("At most 50"));
        pin_mission(&store, &mut state, "m_0", false).unwrap();
        pin_mission(&store, &mut state, "m_one_more", true).unwrap();
        assert_eq!(state.pins[0], "m_one_more");
    }

    // Electron: apps/desktop/src/main/a-conversation-can-be-put-away.test.ts:24
    // case: keeps a settle and a snooze, after Locust opens again, until it is brought back
    #[test]
    fn keeps_a_settle_and_a_snooze_after_locust_opens_again_until_it_is_brought_back() {
        let (_dir, store) = temp_store();
        let mut window = crate::State::default();
        window.data = Some(store.clone());
        crate::sidebar::apply_org_action(&mut window, "m_1", "settle");
        assert!(window.org.settled.contains_key("m_1"), "Sidebar Settle puts its conversation away");
        crate::sidebar::apply_org_action(&mut window, "m_2", "snooze:2026-10-11T13:00:00.000Z");
        let again = load_org(&store);
        let mut keys: Vec<_> = again.settled.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, vec!["m_1", "m_2"]);
        assert!(again.settled["m_1"].until.is_none());
        assert_eq!(
            again.settled["m_2"].until.as_deref(),
            Some("2026-10-11T13:00:00.000Z")
        );
        assert!(chrono::DateTime::parse_from_rfc3339(&again.settled["m_1"].at).is_ok());
        let mut reopened = crate::State::default();
        reopened.data = Some(store.clone());
        reopened.org = again;
        crate::sidebar::apply_org_action(&mut reopened, "m_1", "settle");
        assert_eq!(
            load_org(&store).settled.keys().collect::<Vec<_>>(),
            vec!["m_2"],
            "Bring back clears only the selected mark after reopening"
        );
    }

    // Electron: apps/desktop/src/main/a-conversation-can-be-put-away.test.ts:38
    // case: takes no id it would not take for a name, and no time that is not one
    #[test]
    fn takes_no_id_it_would_not_take_for_a_name_and_no_time_that_is_not_one() {
        let (_dir, store) = temp_store();
        let mut state = OrgState::default();
        assert_eq!(settle_mission(&store, &mut state, "../escape", Some(None)), Err("Mission id is invalid".into()));
        assert_eq!(
            settle_mission(&store, &mut state, "m_1", Some(Some("tomorrow-ish".into()))),
            Err("Snooze time is invalid".into())
        );
        assert!(state.settled.is_empty() && load_org(&store).settled.is_empty());
        let mut window = crate::State::default();
        window.data = Some(store.clone());
        crate::sidebar::apply_org_action(&mut window, "../escape", "settle");
        assert_eq!(window.status, "Mission id is invalid");
        crate::sidebar::apply_org_action(&mut window, "m_1", "snooze:tomorrow-ish");
        assert_eq!(window.status, "Snooze time is invalid");
        assert!(window.org.settled.is_empty() && load_org(&store).settled.is_empty());
    }

    #[test]
    fn electron_pins_show_until_native_writes() {
        let (dir, store) = temp_store();
        let electron_file = dir.path().join("electron").join("teammates.json");
        std::fs::write(
            &electron_file,
            r#"{"schemaVersion":1,"teammates":[],"missionOwners":{},"missionTitles":{"m_e":"From Electron"},"missionPins":["m_e"],"missionSettled":{},"settings":{}}"#,
        )
        .unwrap();
        let loaded = load_org(&store);
        assert_eq!(loaded.pins, vec!["m_e".to_string()]);
        assert_eq!(
            loaded.titles.get("m_e").map(String::as_str),
            Some("From Electron")
        );
        // Native write must not touch Electron's file.
        let before = std::fs::read(&electron_file).unwrap();
        let mut state = loaded;
        pin_mission(&store, &mut state, "m_n", true).unwrap();
        let after = std::fs::read(&electron_file).unwrap();
        assert_eq!(before, after);
        assert!(store.teammates_json_path().unwrap().is_file());
    }
}

pub fn pin_mission(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    pinned: bool,
) -> Result<(), String> {
    let mut next = state.clone();
    pin_mission_inner(store, &mut next, mission_id, pinned)?;
    *state = next;
    Ok(())
}

pub fn rename_mission(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    title: &str,
) -> Result<(), String> {
    let mut next = state.clone();
    rename_mission_inner(store, &mut next, mission_id, title)?;
    *state = next;
    Ok(())
}

pub fn settle_mission(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    settled: Option<Option<String>>,
) -> Result<(), String> {
    let mut next = state.clone();
    settle_mission_inner(store, &mut next, mission_id, settled)?;
    *state = next;
    Ok(())
}

pub fn assign_to_group(
    store: &Store,
    state: &mut OrgState,
    mission_id: &str,
    group_id: Option<&str>,
) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::assign_to_group(store, mission_id, group_id)?;
    refresh_groups(store, state)
}

pub fn create_group(store: &Store, state: &mut OrgState, name: &str) -> Result<String, String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    let group = locust_core::groups::create_group(store, name)?;
    refresh_groups(store, state)?;
    Ok(group.group_id)
}

pub fn rename_group(
    store: &Store,
    state: &mut OrgState,
    group_id: &str,
    name: &str,
) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::rename_group(store, group_id, name)?;
    refresh_groups(store, state)
}

pub fn remove_group(store: &Store, state: &mut OrgState, group_id: &str) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::remove_group(store, group_id)?;
    refresh_groups(store, state)
}

pub fn set_group_instructions(
    store: &Store,
    state: &mut OrgState,
    group_id: &str,
    instructions: &str,
) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::set_group_instructions(store, group_id, instructions)?;
    refresh_groups(store, state)
}

pub fn set_group_route(
    store: &Store,
    state: &mut OrgState,
    group_id: &str,
    route: Option<GroupRoute>,
) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::set_group_route(store, group_id, route)?;
    refresh_groups(store, state)
}

/// A turn successfully moved to Trash frees its pin and put-away mark. Kept names and ownership
/// still belong to the record if the person restores it.
pub fn clear_org_for_deleted(
    store: &Store,
    state: &mut OrgState,
    deleted: &[&str],
) -> Result<(), String> {
    let mut next = state.clone();
    next.pins.retain(|id| !deleted.contains(&id.as_str()));
    next.settled.retain(|id, _| !deleted.contains(&id.as_str()));
    if next.pins == state.pins && next.settled == state.settled {
        return Ok(());
    }
    persist_teammates(store, &next)?;
    *state = next;
    Ok(())
}

#[cfg(test)]
mod review_tests {
    use super::tests::temp_store;
    use super::*;

    #[test]
    fn clearing_imported_marks_survives_reload_and_preserves_roster() {
        let (dir, store) = temp_store();
        let source = json!({"schemaVersion":1,"teammates":[{"id":"codec"}],"settings":{"theme":"light"},"missionOwners":{"m":"codec"},"missionTitles":{"m":"Named"},"missionPins":["m"],"missionSettled":{"m":{"at":"2026-01-01T00:00:00Z"}}});
        let path = dir.path().join("electron/teammates.json");
        std::fs::write(&path, source.to_string()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut state = load_org(&store);
        rename_mission(&store, &mut state, "m", "").unwrap();
        settle_mission(&store, &mut state, "m", None).unwrap();
        pin_mission(&store, &mut state, "m", false).unwrap();
        let again = load_org(&store);
        assert!(again.titles.is_empty() && again.settled.is_empty() && again.pins.is_empty());
        let native: Value = serde_json::from_str(
            &std::fs::read_to_string(store.teammates_json_path().unwrap()).unwrap(),
        )
        .unwrap();
        for key in ["teammates", "settings", "missionOwners"] {
            assert_eq!(native[key], source[key]);
        }
        assert_eq!(std::fs::read(path).unwrap(), before);
    }

    #[test]
    fn a_pin_is_kept_after_a_very_long_history_of_turns() {
        let (_dir, store) = temp_store();
        let owners: serde_json::Map<String, Value> = (0..30_000).map(|n| (format!("mission_{n:060}"), json!("tm_wren"))).collect();
        std::fs::write(store.teammates_json_path().unwrap(), json!({"schemaVersion":1,"teammates":[],"missionOwners":owners}).to_string()).unwrap();
        let mut state = load_org(&store);
        assert!(!state.teammates_org_unreadable);
        change(&store, &mut state, |store, org| pin_mission(store, org, "m_1", true)).unwrap();
        assert_eq!(load_org(&store).pins, ["m_1"]);
    }

    #[test]
    fn a_pin_keeps_the_name_the_engine_gave_since_the_window_last_read() {
        let (_dir, store) = temp_store();
        std::fs::write(store.teammates_json_path().unwrap(), r#"{"schemaVersion":1,"teammates":[]}"#).unwrap();
        let mut state = load_org(&store);
        locust_core::people::set_mission_title(&store, "m_relay", "Wren's replies").unwrap();
        change(&store, &mut state, |store, org| pin_mission(store, org, "m_other", true)).unwrap();
        let kept = load_org(&store);
        assert_eq!(kept.titles.get("m_relay").map(String::as_str), Some("Wren's replies"));
        assert_eq!(kept.pins, ["m_other"]);
        assert_eq!((state.titles, state.pins), (kept.titles, kept.pins));
    }

    #[test]
    fn a_pin_keeps_the_name_the_engine_saved_after_the_window_last_read() {
        let (_dir, store) = temp_store();
        let mut state = load_org(&store);
        locust_core::people::set_mission_title(&store, "m_relay", "Wren's replies").unwrap();
        change(&store, &mut state, |store, org| toggle_conversation_pin(store, org, "m_other", &["m_other".to_owned()])).unwrap();
        let saved = load_org(&store);
        assert_eq!(saved.titles.get("m_relay").map(String::as_str), Some("Wren's replies"));
        assert_eq!(saved.pins, ["m_other"]);
        assert_eq!(state.titles, saved.titles, "the window shows the name as well");
        // The lock is let go: a second change goes through.
        change(&store, &mut state, |store, org| settle_mission(store, org, "m_other", Some(None))).unwrap();
        assert!(load_org(&store).titles.contains_key("m_relay"));
    }

    #[test]
    fn a_change_to_a_file_that_will_not_read_keeps_what_is_on_screen() {
        let (_dir, store) = temp_store();
        let mut state = load_org(&store);
        rename_mission(&store, &mut state, "m", "Named").unwrap();
        let path = store.teammates_json_path().unwrap();
        std::fs::write(&path, "{broken").unwrap();
        assert!(change(&store, &mut state, |store, org| pin_mission(store, org, "m", true)).is_err());
        assert_eq!(state.titles.get("m").map(String::as_str), Some("Named"));
        assert!(state.pins.is_empty());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{broken");
    }

    #[test]
    fn unreadable_native_files_refuse_writes_without_mutating_state() {
        let (_dir, store) = temp_store();
        let path = store.teammates_json_path().unwrap();
        std::fs::write(&path, "{broken").unwrap();
        let mut state = load_org(&store);
        assert!(state.teammates_org_unreadable);
        let before = state.clone();
        assert!(pin_mission(&store, &mut state, "m", true).is_err());
        assert_eq!(state, before);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{broken");
        let path = store.groups_json_path().unwrap();
        std::fs::write(&path, "{broken").unwrap();
        let mut state = load_org(&store);
        let before = state.clone();
        assert!(create_group(&store, &mut state, "Project").is_err());
        assert_eq!(state, before);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{broken");
    }

    #[test]
    fn group_move_preserves_routes_moments_history_and_stays_ungrouped() {
        let (dir, store) = temp_store();
        let source = json!({"schemaVersion":1,"groups":[{"groupId":"g","name":"Project","createdAt":"old","instructions":"Be careful","route":{"runtime":"codex"}}],"members":{"m":{"groupId":"g","at":"joined"}},"left":{"other":[{"groupId":"old","name":"Past","instructions":"Old","until":"then"}]}});
        let path = dir.path().join("electron/groups.json");
        std::fs::write(&path, source.to_string()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut state = load_org(&store);
        rename_group(&store, &mut state, "g", "  New\n name  ").unwrap();
        let read = || -> Value {
            serde_json::from_str(
                &std::fs::read_to_string(store.groups_json_path().unwrap()).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(read()["members"]["m"]["at"], "joined");
        assert_eq!(read()["groups"][0]["route"], source["groups"][0]["route"]);
        assign_to_group(&store, &mut state, "m", None).unwrap();
        assert!(load_org(&store).members.is_empty());
        let native = read();
        assert_eq!(native["left"]["m"][0]["name"], "New name");
        assert_eq!(native["left"]["m"][0]["instructions"], "Be careful");
        assert_eq!(native["left"]["m"][0]["at"], "joined");
        assert_eq!(native["left"]["other"], source["left"]["other"]);
        assert_eq!(std::fs::read(path).unwrap(), before);
    }

    #[test]
    fn names_bound_utf16_and_ids_and_refusals_match_electron() {
        let (_dir, store) = temp_store();
        let mut state = OrgState::default();
        let id = "a".repeat(128);
        rename_mission(&store, &mut state, &id, &"😀".repeat(100)).unwrap();
        assert_eq!(load_org(&store).titles[&id].encode_utf16().count(), 120);
        assert_eq!(
            pin_mission(&store, &mut state, "../bad", true).unwrap_err(),
            "Mission id is invalid"
        );
        state.pins = (0..50).map(|i| format!("m{i}")).collect();
        assert_eq!(
            pin_mission(&store, &mut state, "extra", true).unwrap_err(),
            "At most 50 conversations can be pinned"
        );
        let listed =
            locust_core::groups::parse_groups_str(r#"{"schemaVersion":1,"groups":[],"members":{"m":"gone"}}"#).unwrap();
        assert!(listed.members.is_empty());
    }
}

/// Toggle once for a conversation, clearing pins saved under older turn identities.
pub fn toggle_conversation_pin(
    store: &Store,
    state: &mut OrgState,
    root: &str,
    keys: &[String],
) -> Result<(), String> {
    let mut next = state.clone();
    let pinned = next.pins.iter().any(|key| keys.contains(key));
    next.pins.retain(|key| !keys.contains(key));
    if !pinned {
        return pin_mission(store, state, root, true);
    }
    if next.pins.len() > MAX_MISSION_PINS {
        return Err("At most 50 conversations can be pinned".into());
    }
    persist_teammates(store, &next)?;
    *state = next;
    Ok(())
}

pub fn toggle_conversation_settled(
    store: &Store,
    state: &mut OrgState,
    root: &str,
    keys: &[String],
) -> Result<(), String> {
    let mut next = state.clone();
    let settled = keys.iter().any(|key| next.settled.contains_key(key));
    for key in keys {
        next.settled.remove(key);
    }
    if !settled {
        return settle_mission(store, state, root, Some(None));
    }
    persist_teammates(store, &next)?;
    *state = next;
    Ok(())
}

pub fn rename_conversation(
    store: &Store,
    state: &mut OrgState,
    root: &str,
    keys: &[String],
    title: &str,
) -> Result<(), String> {
    if keys.iter().all(|key| key == root) {
        return rename_mission(store, state, root, title);
    }
    if !safe_id(root) {
        return Err("Mission id is invalid".into());
    }
    let mut next = state.clone();
    for key in keys {
        next.titles.remove(key);
    }
    let title = utf16_prefix(title.trim(), MAX_MISSION_TITLE_LENGTH);
    if !title.is_empty() {
        if next.titles.len() >= MAX_MISSION_TITLES {
            return Err("Too many renamed conversations".into());
        }
        next.titles.insert(root.into(), title);
    }
    persist_teammates(store, &next)?;
    *state = next;
    Ok(())
}

pub fn assign_conversation(
    store: &Store,
    state: &mut OrgState,
    root: &str,
    keys: &[String],
    group: Option<&str>,
) -> Result<(), String> {
    if state.groups_unreadable {
        return Err("Projects could not be read".into());
    }
    locust_core::groups::assign_conversation(store, root, keys, group)?;
    refresh_groups(store, state)
}

#[cfg(test)]
mod identity_review_tests {
    use super::*;
    // Electron main/group-store.ts records the words and join date before dropping membership.
    // apps/desktop/src/main/groups-remember-leaving.test.ts:32–44
    #[test]
    fn the_sidebar_leave_writes_the_standing_words_to_the_conversation_root() {
        let (_dir, store) = super::tests::temp_store();
        let mut state = OrgState::default();
        let group = create_group(&store, &mut state, "Trading").unwrap();
        locust_core::groups::set_group_instructions(&store, &group, "Analysis only.").unwrap();
        // An existing membership under a turn's key is still part of this conversation.
        assign_to_group(&store, &mut state, "leaf", Some(&group)).unwrap();
        let joined = state.members["leaf"].at.clone();
        assert!(joined.is_some());
        let keys = vec!["leaf".into(), "root".into()];
        assign_conversation(&store, &mut state, "root", &keys, None).unwrap();

        let listed = locust_core::groups::load_groups(&store).unwrap();
        assert!(listed.members.is_empty(), "leaving in the sidebar removes the existing membership");
        let [left] = &listed.left["root"][..] else { panic!("expected exactly one leave under the root") };
        assert_eq!((left.group_id.as_str(), left.name.as_str(), left.instructions.as_str(), &left.at),
            (group.as_str(), "Trading", "Analysis only.", &joined));
        assert!(!listed.left.contains_key("leaf"));
    }

    #[test]
    fn clearing_names_groups_pins_and_settled_marks_clears_old_turn_keys() {
        let (_dir, store) = super::tests::temp_store();
        let mut state = OrgState::default();
        let keys = vec!["root".into(), "leaf".into()];
        rename_mission(&store, &mut state, "leaf", "Saved on a turn").unwrap();
        pin_mission(&store, &mut state, "leaf", true).unwrap();
        settle_mission(&store, &mut state, "leaf", Some(None)).unwrap();
        let group = create_group(&store, &mut state, "Project").unwrap();
        assign_to_group(&store, &mut state, "leaf", Some(&group)).unwrap();
        rename_conversation(&store, &mut state, "root", &keys, "").unwrap();
        toggle_conversation_pin(&store, &mut state, "root", &keys).unwrap();
        toggle_conversation_settled(&store, &mut state, "root", &keys).unwrap();
        assign_conversation(&store, &mut state, "root", &keys, None).unwrap();
        let again = load_org(&store);
        assert!(
            again.titles.is_empty()
                && again.pins.is_empty()
                && again.settled.is_empty()
                && again.members.is_empty()
        );
    }

    /// The sidebar's own Pin, as a person presses it: a name the engine saved after the window last read the file stays
    /// (F3904). Writing from the window's older copy lost it.
    #[test]
    fn a_pin_pressed_in_the_sidebar_keeps_a_name_the_engine_saved_meanwhile() {
        let (_dir, store) = super::tests::temp_store();
        let mut window = crate::State::default();
        window.data = Some(store.clone());
        window.org = load_org(&store);
        locust_core::people::set_mission_title(&store, "m_relay", "Wren's replies").unwrap();
        crate::sidebar::apply_org_action(&mut window, "m_other", "pin");
        let saved = load_org(&store);
        assert_eq!(saved.pins, ["m_other"]);
        assert_eq!(saved.titles.get("m_relay").map(String::as_str), Some("Wren's replies"), "the engine's name is kept");
        assert_eq!(window.org.titles, saved.titles, "and the window shows it");
    }
}

#[cfg(test)]
#[path = "conversation_naming_tests.rs"]
mod conversation_naming_tests;

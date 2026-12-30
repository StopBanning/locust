//! Made-up saved files: each JSON file the profile keeps, read back half written, empty, with wrong types, with an
//! unknown field, from a newer version and very large. Whatever the file holds, the read does not panic, and a change
//! the person makes afterwards either keeps everything the file held or is refused with words that say so, leaving
//! the file byte for byte as it was. Every case goes through the calls the window makes.
use crate::approval_rules::{ApprovalRuleDraft, RuleEffect, RuleKind};
use crate::store::Store;
use crate::workspace_settings::{self, LookChoice, ThemeChoice};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Profile {
    base: PathBuf,
    store: Store,
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn profile() -> Profile {
    let base = std::env::temp_dir().join(format!("locust-saved-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(base.join("native")).unwrap();
    std::fs::create_dir_all(base.join("electron")).unwrap();
    std::fs::create_dir_all(base.join("work")).unwrap();
    std::fs::create_dir_all(base.join("other")).unwrap();
    let store = Store::new(base.join("native"), base.join("electron")).unwrap();
    Profile { base, store }
}

impl Profile {
    fn put(&self, name: &str, body: &[u8]) -> PathBuf {
        let path = self.base.join("native").join(name);
        std::fs::write(&path, body).unwrap();
        path
    }
}

/// Whether `after` holds everything `before` held: every key of an object with what it held, every member of an
/// array somewhere in the array. A value the change itself set is named in `changed` and left out of the check.
fn holds(before: &Value, after: &Value, changed: &[&str]) -> bool {
    match (before, after) {
        (Value::Object(b), Value::Object(a)) => b.iter().all(|(key, value)| {
            changed.contains(&key.as_str()) || a.get(key).is_some_and(|kept| holds(value, kept, changed))
        }),
        (Value::Array(b), Value::Array(a)) => b.iter().all(|value| a.iter().any(|kept| holds(value, kept, changed))),
        (b, a) => b == a,
    }
}

/// The change was refused with words for the person and the file is as it was, or it kept all the file held.
fn kept_or_refused(path: &Path, before: &[u8], result: Result<(), String>, changed: &[&str]) {
    let after = std::fs::read(path).unwrap();
    match result {
        Err(words) => {
            assert!(!words.trim().is_empty(), "a refusal says why");
            assert_eq!(after, before, "a refused change leaves the file as it was");
        }
        Ok(()) => {
            let before: Value = serde_json::from_slice(before).expect("only a file that read is changed");
            let after: Value = serde_json::from_slice(&after).unwrap();
            assert!(holds(&before, &after, changed), "the change kept all the file held:\nbefore {before}\nafter  {after}");
        }
    }
}

fn half(body: &Value) -> Vec<u8> {
    let text = body.to_string();
    text.as_bytes()[..text.len() / 2].to_vec()
}

fn too_large(body: &Value, key: &str) -> Vec<u8> {
    let mut big = body.clone();
    big[key] = json!("x".repeat(3 << 20));
    big.to_string().into_bytes()
}

// ---- folders.json: the folders conversations were started in -------------------------------------------------------

fn a_folder(p: &Profile, name: &str) -> Value {
    let path = p.base.join(name).to_string_lossy().into_owned();
    json!({"id": crate::people::workspace_id(Path::new(&path)), "path": path, "name": name, "lastUsedAt": "2026-12-01T00:00:00.000Z"})
}

fn use_other_folder(p: &Profile) -> Result<(), String> {
    crate::folders::use_folder_without_probe(&p.store, &p.base.join("other"), "2026-12-30T00:00:00.000Z").map(|_| ())
}

fn folders_case(body: &[u8]) {
    let p = profile();
    let path = p.put(crate::folders::FOLDERS_FILE, body);
    let _ = crate::folders::list(&p.store);
    let result = use_other_folder(&p);
    kept_or_refused(&path, body, result, &[]);
}

#[test]
fn folders_half_written_empty_or_too_large_are_kept_or_refused() {
    let p = profile();
    let whole = json!({"schemaVersion": 1, "folders": [a_folder(&p, "work")]});
    folders_case(&half(&whole));
    folders_case(&too_large(&whole, "note"));
    // A file of no bytes held nothing: it is seeded again and the folder is kept.
    let p = profile();
    p.put(crate::folders::FOLDERS_FILE, b"");
    use_other_folder(&p).unwrap();
    assert_eq!(crate::folders::list(&p.store).unwrap().len(), 1);
}

#[test]
fn folders_with_an_unknown_field_keep_it_when_another_folder_is_used() {
    let p = profile();
    let mut row = a_folder(&p, "work");
    row["pinned"] = json!(true);
    folders_case(json!({"schemaVersion": 1, "folders": [row], "order": ["work"]}).to_string().as_bytes());
}

#[test]
fn folders_of_the_wrong_type_are_not_written_over() {
    let p = profile();
    let row = a_folder(&p, "work");
    folders_case(json!({"schemaVersion": 1, "folders": {"work": row}}).to_string().as_bytes());
    folders_case(json!({"schemaVersion": 1, "folders": [{"id": "f1", "path": 42}, row]}).to_string().as_bytes());
    folders_case(json!([row]).to_string().as_bytes());
}

#[test]
fn folders_from_a_newer_version_are_not_written_over() {
    let p = profile();
    let mut row = a_folder(&p, "work");
    row["colour"] = json!("teal");
    folders_case(json!({"schemaVersion": 2, "folders": [row], "views": {"work": "grid"}}).to_string().as_bytes());
}

// ---- appearance.json: theme, look and glass ground ------------------------------------------------------------------

fn appearance_case(body: &[u8], changed: &[&str]) {
    let p = profile();
    let path = p.put("appearance.json", body);
    // The window starts whatever the file holds.
    let _ = workspace_settings::load_appearance(&p.store);
    let _ = workspace_settings::load_theme(&p.store);
    let result = workspace_settings::change_appearance(&p.store, |prefs| prefs.theme = ThemeChoice::Light).map(|_| ());
    kept_or_refused(&path, body, result, changed);
    let result = workspace_settings::save_theme(&p.store, ThemeChoice::Light);
    let now = std::fs::read(&path).unwrap();
    kept_or_refused(&path, &now, result, changed);
}

#[test]
fn appearance_half_written_or_too_large_is_kept_or_refused() {
    let whole = json!({"theme": "dark", "look": "standard", "glassGround": "desktop"});
    appearance_case(&half(&whole), &["theme"]);
    appearance_case(&too_large(&whole, "note"), &["theme"]);
}

#[test]
fn appearance_with_an_unknown_field_keeps_it() {
    appearance_case(json!({"theme": "dark", "look": "liquid", "glassGround": "desktop", "accent": "teal"}).to_string().as_bytes(), &["theme"]);
}

#[test]
fn appearance_of_the_wrong_type_is_refused_without_a_panic() {
    appearance_case(json!(["dark"]).to_string().as_bytes(), &["theme"]);
    appearance_case(json!("dark").to_string().as_bytes(), &["theme"]);
}

#[test]
fn appearance_from_a_newer_version_keeps_what_this_one_does_not_know() {
    // A look this version does not know reads as Standard; changing the theme must not write Standard over it.
    let p = profile();
    p.put("appearance.json", json!({"schemaVersion": 2, "theme": "dark", "look": "frosted", "glassGround": "aurora"}).to_string().as_bytes());
    assert_eq!(workspace_settings::load_appearance(&p.store).look, LookChoice::Standard);
    appearance_case(json!({"schemaVersion": 2, "theme": "dark", "look": "frosted", "glassGround": "aurora"}).to_string().as_bytes(), &["theme"]);
}

// ---- approval-rules.json: saved approvals ---------------------------------------------------------------------------

fn a_rule(id: &str) -> Value {
    json!({"ruleId": id, "effect": "deny", "kind": "command", "pattern": "rm -rf build", "createdAt": "2026-10-04T00:00:00.000Z"})
}

fn approval_case(body: &[u8]) {
    let p = profile();
    let path = p.put("approval-rules.json", body);
    let _ = crate::approval_rule_store::list(&p.store);
    let draft = ApprovalRuleDraft { effect: RuleEffect::Deny, kind: RuleKind::Command, pattern: "git push --force".into(), teammate_id: None, folder: None };
    let result = crate::approval_rule_store::add(&p.store, draft).map(|_| ());
    kept_or_refused(&path, body, result, &[]);
}

#[test]
fn approval_rules_half_written_wrong_typed_newer_or_too_large_are_refused() {
    let whole = json!({"schemaVersion": 1, "rules": [a_rule("rule_1")]});
    approval_case(&half(&whole));
    approval_case(&too_large(&whole, "note"));
    approval_case(json!({"schemaVersion": 1, "rules": {"rule_1": a_rule("rule_1")}}).to_string().as_bytes());
    approval_case(json!({"schemaVersion": 1, "rules": [{"ruleId": 7}]}).to_string().as_bytes());
    approval_case(json!({"schemaVersion": 2, "rules": [a_rule("rule_1")]}).to_string().as_bytes());
}

#[test]
fn approval_rules_with_an_unknown_field_keep_it_when_a_rule_is_added() {
    let mut rule = a_rule("rule_1");
    rule["note"] = json!("from the release checklist");
    approval_case(json!({"schemaVersion": 1, "rules": [rule], "sortedBy": "pattern"}).to_string().as_bytes());
}

// ---- teammates.json: the roster and the workspace settings ----------------------------------------------------------

fn teammates_case(body: &[u8]) {
    let p = profile();
    let path = p.put("teammates.json", body);
    let _ = crate::people::team(&p.store);
    let result = crate::people::save_teammate(&p.store, json!({"name": "Atlas", "hue": "lime", "role": "Code & Migrations"}));
    kept_or_refused(&path, body, result, &[]);
}

fn a_teammate(p: &Profile) -> Value {
    json!({"teammateId": "tm_wren", "name": "Wren", "role": "Code & Migrations", "hue": "lime", "createdAt": "2026-09-16T00:00:00.000Z", "folder": p.base.join("work")})
}

#[test]
fn teammates_half_written_wrong_typed_newer_or_too_large_are_refused() {
    let p = profile();
    let whole = json!({"schemaVersion": 1, "teammates": [a_teammate(&p)], "missionOwners": {}, "settings": {}});
    teammates_case(&half(&whole));
    teammates_case(&too_large(&whole, "note"));
    teammates_case(json!({"schemaVersion": 1, "teammates": {"tm_wren": a_teammate(&p)}, "missionOwners": {}, "settings": {}}).to_string().as_bytes());
    teammates_case(json!({"schemaVersion": 2, "teammates": [a_teammate(&p)], "missionOwners": {}, "settings": {}}).to_string().as_bytes());
}

#[test]
fn teammates_with_an_unknown_field_keep_it_when_one_is_added() {
    let p = profile();
    let mut wren = a_teammate(&p);
    wren["badge"] = json!("night shift");
    teammates_case(json!({"schemaVersion": 1, "teammates": [wren], "missionOwners": {}, "settings": {"layout": "wide"}, "pins": ["tm_wren"]}).to_string().as_bytes());
}

// ---- memories.json: what teammates remember -------------------------------------------------------------------------

fn a_memory(id: &str) -> Value {
    json!({"memoryId": id, "text": "The build runs on Linux only", "scope": "global", "workspaceId": "", "createdAt": "2026-10-01T00:00:00.000Z"})
}

fn memories_case(body: &[u8]) {
    let p = profile();
    let path = p.put("memories.json", body);
    let _ = crate::people::memories(&p.store);
    let result = crate::people::add_memory(&p.store, "Tests run in one process", None, "global", "", json!({"kind": "person"}), "kept");
    kept_or_refused(&path, body, result, &[]);
}

#[test]
fn memories_half_written_wrong_typed_newer_or_too_large_are_refused() {
    let whole = json!({"schemaVersion": 1, "memories": [a_memory("mem_1")]});
    memories_case(&half(&whole));
    memories_case(&too_large(&whole, "note"));
    memories_case(json!({"schemaVersion": 1, "memories": {"mem_1": a_memory("mem_1")}}).to_string().as_bytes());
    memories_case(json!({"schemaVersion": 2, "memories": [a_memory("mem_1")]}).to_string().as_bytes());
}

#[test]
fn memories_with_an_unknown_field_or_an_unread_row_keep_them_when_one_is_added() {
    let mut first = a_memory("mem_1");
    first["pinned"] = json!(true);
    memories_case(json!({"schemaVersion": 1, "memories": [first]}).to_string().as_bytes());
    memories_case(json!({"schemaVersion": 1, "memories": [a_memory("mem_1"), {"memoryId": "mem_2", "text": 42, "scope": "global"}]}).to_string().as_bytes());
}

// ---- groups.json: projects ------------------------------------------------------------------------------------------

fn groups_case(body: &[u8]) {
    let p = profile();
    let path = p.put("groups.json", body);
    let _ = crate::groups::load_groups(&p.store);
    let result = crate::groups::create_group(&p.store, "Launch").map(|_| ());
    kept_or_refused(&path, body, result, &[]);
}

#[test]
fn groups_half_written_wrong_typed_unknown_newer_or_too_large_are_kept_or_refused() {
    let group = json!({"groupId": "grp_aaaaaaaaaaaa", "name": "Site", "createdAt": "2026-10-01T00:00:00.000Z", "instructions": "", "colour": "teal"});
    let whole = json!({"schemaVersion": 1, "groups": [group], "assignments": {}});
    groups_case(&half(&whole));
    groups_case(&too_large(&whole, "note"));
    groups_case(json!({"schemaVersion": 1, "groups": {"grp_aaaaaaaaaaaa": group}, "assignments": {}}).to_string().as_bytes());
    groups_case(json!({"schemaVersion": 2, "groups": [group], "assignments": {}}).to_string().as_bytes());
    groups_case(json!({"schemaVersion": 1, "groups": [group], "assignments": {}, "order": ["grp_aaaaaaaaaaaa"]}).to_string().as_bytes());
}

// ---- appearance.json: the view zoom, written on its own ------------------------------------------------------------

#[test]
fn the_view_zoom_keeps_or_refuses_whatever_the_appearance_file_holds() {
    for body in [
        json!({"theme": "light", "look": "frosted", "accent": "teal"}).to_string().into_bytes(),
        json!(["light"]).to_string().into_bytes(),
        half(&json!({"theme": "light", "look": "liquid"})),
    ] {
        let p = profile();
        let path = p.put("appearance.json", &body);
        assert_eq!(workspace_settings::load_view_zoom(&p.store), 0.0);
        let result = workspace_settings::save_view_zoom(&p.store, 1.0);
        kept_or_refused(&path, &body, result, &["nativeViewZoom"]);
    }
}

// ---- own-models.json: models of the person's own ---------------------------------------------------------------------

struct NoKeys;
impl crate::own_models::SecretBox for NoKeys {
    fn available(&self) -> bool {
        false
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        Err("no keys here".into())
    }
    fn open(&self, _: &str) -> Result<String, String> {
        Err("no keys here".into())
    }
}

fn a_model(id: &str, name: &str) -> Value {
    json!({"ownId": id, "name": name, "baseUrl": "https://llm.example.com/v1", "model": "acme-70b", "createdAt": "2026-11-01T00:00:00.000Z", "key": "sealed-elsewhere"})
}

fn own_models_case(body: &[u8]) {
    let p = profile();
    let path = p.put(crate::own_models::FILE, body);
    let models = crate::own_models::OwnModels::with(
        &p.base.join("native"),
        std::sync::Arc::new(NoKeys),
        Box::new(|| "2026-12-30T00:00:00.000Z".to_owned()),
        Box::new(|| "5de807e6".to_owned()),
    );
    let _ = models.list();
    let result = models.add("Local", "https://local.example.com/v1", "llama3:8b", None, false).map(|_| ());
    kept_or_refused(&path, body, result, &[]);
}

#[test]
fn own_models_half_written_wrong_typed_or_newer_are_refused() {
    let whole = json!({"schemaVersion": 1, "models": [a_model("0a1b2c3d", "Acme")]});
    own_models_case(&half(&whole));
    own_models_case(json!({"schemaVersion": 1, "models": {"0a1b2c3d": a_model("0a1b2c3d", "Acme")}}).to_string().as_bytes());
    own_models_case(json!({"schemaVersion": 2, "models": [a_model("0a1b2c3d", "Acme")]}).to_string().as_bytes());
}

#[test]
fn own_models_keep_an_unknown_field_and_a_model_they_do_not_read_when_one_is_added() {
    let mut acme = a_model("0a1b2c3d", "Acme");
    acme["contextWindow"] = json!(128000);
    own_models_case(json!({"schemaVersion": 1, "models": [acme]}).to_string().as_bytes());
    // A model whose time does not read, with a key kept for it: the next add must not drop it.
    let mut odd = a_model("1a2b3c4d", "Odd");
    odd["createdAt"] = json!("yesterday");
    own_models_case(json!({"schemaVersion": 1, "models": [a_model("0a1b2c3d", "Acme"), odd]}).to_string().as_bytes());
}

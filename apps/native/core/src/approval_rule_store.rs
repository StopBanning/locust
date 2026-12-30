//! Saved approval rules — port of `main/approval-rule-store.ts`.
//!
//! `approval-rules.json` in the native data folder (seeded once from Electron). A file that
//! cannot be read is UNREADABLE — never empty. Electron's folder stays read-only via Store checks.

use crate::approval_rules::{ApprovalRule, ApprovalRuleDraft, RuleEffect, RuleKind};
use crate::secrets::{rule_secret_refusal, secret_in};
use crate::store::Store;
use serde_json::{Value, json};
use std::path::Path;

const SCHEMA_VERSION: u64 = 1;
const MAX_FILE_BYTES: usize = 1024 * 1024;
const FILE_NAME: &str = "approval-rules.json";

pub const MAX_RULES: usize = 200;
pub const UNREADABLE: &str =
    "The saved approval rules could not be read. Every card asks until they can.";

/// Electron `StoredRule` — same shape as [`ApprovalRule`] (uses / lastUsedAt included).
pub type StoredRule = ApprovalRule;

/// Saved approvals panel — exact UI strings from Settings > Teammates.
pub const SAVED_APPROVALS_HEADING: &str = "Saved approvals";
pub const SAVED_APPROVALS_LEDE: &str = "What a teammate may do without asking, or may never do, as you said on an approval card. Each holds for that teammate in that folder.";
pub const SAVED_APPROVALS_NOTE: &str = "A rule answers what a teammate asks you about. Some AI agents run what they judge safe without asking, and a rule cannot stop that: for a hard stop, use Ask mode.";
pub const SAVED_APPROVALS_EMPTY: &str = "None yet. On an approval card, \u{201C}Yes, and don\u{2019}t ask again\u{201D} saves one, and so does \u{201C}Never allow this\u{201D} beside Deny.";
pub const SAVED_APPROVALS_REMOVE: &str = "Remove";
pub const SAVED_APPROVALS_REMOVE_ALL_RULES: &str = "Remove all rules";
pub const SAVED_APPROVALS_REMOVE_ALL: &str = "Remove all";
pub const SAVED_APPROVALS_KEEP_THEM: &str = "Keep them";
pub const SAVED_APPROVALS_START_OVER: &str = "Start over: take every rule back at once.";


fn empty_file() -> Value {
    json!({ "schemaVersion": SCHEMA_VERSION, "rules": [] })
}

fn text(value: &Value, max: usize) -> Option<String> {
    let s = value.as_str()?;
    if s.is_empty() || s.encode_utf16().count() > max {
        None
    } else {
        Some(s.to_owned())
    }
}

fn parse_rule(value: &Value) -> Option<StoredRule> {
    let rule_id = text(&value["ruleId"], 80)?;
    let pattern = text(&value["pattern"], 400)?;
    let created_at = text(&value["createdAt"], 40)?;
    let effect = RuleEffect::parse(value["effect"].as_str()?)?;
    let kind = RuleKind::parse(value["kind"].as_str()?)?;
    let teammate_id = if value.get("teammateId").is_some() {
        Some(text(&value["teammateId"], 200)?)
    } else {
        None
    };
    let folder = if value.get("folder").is_some() {
        let folder = text(&value["folder"], 1_024)?;
        if !Path::new(&folder).is_absolute() {
            return None;
        }
        Some(folder)
    } else {
        None
    };
    // Invalid uses are omitted (Electron), never make the whole rule unreadable.
    let uses = value.get("uses").and_then(|v| {
        let n = v.as_u64()?;
        (n <= 9_007_199_254_740_991).then_some(n)
    });
    // Mirror Electron: invalid optional lastUsedAt is omitted, not fatal — unless the key is
    // present and text() fails when we require a string; Electron uses text() the same way and
    // simply leaves it off. Keep that behaviour.
    let last_used_at = value.get("lastUsedAt").and_then(|v| text(v, 40));
    Some(StoredRule {
        rule_id,
        effect,
        kind,
        pattern,
        teammate_id,
        folder,
        created_at,
        uses,
        last_used_at,
    })
}

/// Parse a raw approval-rules.json body. Unreadable → exact Electron words.
pub fn parsed_rule_file(raw: &str) -> Result<Vec<StoredRule>, String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| UNREADABLE.to_owned())?;
    if value.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION)
        || !value.get("rules").is_some_and(Value::is_array)
    {
        return Err(UNREADABLE.to_owned());
    }
    let mut rules = Vec::new();
    for row in value["rules"]
        .as_array()
        .ok_or_else(|| UNREADABLE.to_owned())?
    {
        // A rule that does not read is refused for the whole file, never half-applied.
        rules.push(parse_rule(row).ok_or_else(|| UNREADABLE.to_owned())?);
    }
    Ok(rules)
}

pub(crate) fn to_json(rules: &[StoredRule]) -> Value {
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "rules": rules.iter().map(|r| {
            let mut row = json!({
                "ruleId": r.rule_id,
                "effect": r.effect.as_str(),
                "kind": r.kind.as_str(),
                "pattern": r.pattern,
                "createdAt": r.created_at,
            });
            if let Some(id) = &r.teammate_id {
                row["teammateId"] = json!(id);
            }
            if let Some(folder) = &r.folder {
                row["folder"] = json!(folder);
            }
            if let Some(uses) = r.uses {
                row["uses"] = json!(uses);
            }
            if let Some(at) = &r.last_used_at {
                row["lastUsedAt"] = json!(at);
            }
            row
        }).collect::<Vec<_>>()
    })
}

#[cfg(test)]
thread_local! {
    static TEST_READ: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(crate) fn observe_reads_for_test(hook: impl Fn() + 'static) {
    TEST_READ.with(|slot| *slot.borrow_mut()=Some(Box::new(hook)));
}

fn load_from(store: &Store, locked: bool) -> Result<Vec<StoredRule>, String> {
    #[cfg(test)]
    TEST_READ.with(|slot| if let Some(hook)=slot.borrow().as_ref(){hook();});
    let file = if locked { store.seeded_json_locked(FILE_NAME, empty_file()) } else { store.seeded_json(FILE_NAME, empty_file()) }
        .map_err(|_| UNREADABLE.to_owned())?;
    let raw = serde_json::to_string(&file).map_err(|_| UNREADABLE.to_owned())?;
    if raw.len() > MAX_FILE_BYTES {
        return Err(UNREADABLE.to_owned());
    }
    parsed_rule_file(&raw)
}

/// The fields a rule is written with; any other a saved rule holds is kept as it was.
const RULE_FIELDS: [&str; 9] = ["ruleId", "effect", "kind", "pattern", "teammateId", "folder", "createdAt", "uses", "lastUsedAt"];

fn save(store: &Store, rules: &[StoredRule]) -> Result<(), String> {
    let mut file = to_json(rules);
    // Every write follows a whole read of the file under the same gate, so what it holds is known to read; a field
    // this version does not know, on the file or on a rule still saved, is kept.
    if let Ok(before) = store.seeded_json_locked(FILE_NAME, empty_file()) {
        let old_rules = before["rules"].as_array().cloned().unwrap_or_default();
        for row in file["rules"].as_array_mut().into_iter().flatten() {
            let old = old_rules.iter().find(|r| r.get("ruleId").is_some() && r.get("ruleId") == row.get("ruleId"));
            for (key, value) in old.and_then(Value::as_object).into_iter().flatten() {
                if !RULE_FIELDS.contains(&key.as_str()) {
                    row[key] = value.clone();
                }
            }
        }
        for (key, value) in before.as_object().into_iter().flatten() {
            if file.get(key).is_none() {
                file[key] = value.clone();
            }
        }
    }
    store.save_json(FILE_NAME, &file)
}

pub fn list(store: &Store) -> Result<Vec<StoredRule>, String> {
    load_from(store, false)
}

pub fn add(store: &Store, draft: ApprovalRuleDraft) -> Result<StoredRule, String> {
    let _lock = crate::shared_write::lock(store, "approval-rules.json")?;
    add_locked(store,draft)
}

/// Caller owns the same rule writer gate for this transaction.
pub(crate) fn add_locked(store: &Store, draft: ApprovalRuleDraft) -> Result<StoredRule, String> {
    // Validate the draft the way Electron re-parses a candidate before saving.
    let provisional = json!({
        "ruleId": "rule_validation",
        "effect": draft.effect.as_str(),
        "kind": draft.kind.as_str(),
        "pattern": draft.pattern,
        "createdAt": "2026-01-01T00:00:00.000Z",
        "teammateId": draft.teammate_id,
        "folder": draft.folder,
    });
    // Drop null optional keys so parse_rule treats them as absent.
    let mut provisional = provisional;
    if provisional["teammateId"].is_null()
        && let Some(object) = provisional.as_object_mut()
    {
        object.remove("teammateId");
    }
    if provisional["folder"].is_null()
        && let Some(object) = provisional.as_object_mut()
    {
        object.remove("folder");
    }
    if parse_rule(&provisional).is_none() {
        return Err("That rule could not be saved.".into());
    }

    // A rule is the command as written, kept for good (0.870).
    if let Some(kind) = secret_in(&draft.pattern) {
        return Err(rule_secret_refusal(kind));
    }

    let mut rules = load_from(store, true)?;
    if let Some(same) = rules.iter().find(|r| {
        r.effect == draft.effect
            && r.kind == draft.kind
            && r.pattern == draft.pattern
            && r.teammate_id == draft.teammate_id
            && r.folder == draft.folder
    }) {
        return Ok(same.clone());
    }
    if rules.len() >= MAX_RULES {
        return Err(format!(
            "{MAX_RULES} rules is the most Locust keeps; remove one first."
        ));
    }
    let id = format!(
        "rule_{}",
        crate::native::uuid_v4()
            .map_err(|e| e.to_string())?
            .replace('-', "")
            .chars()
            .take(16)
            .collect::<String>()
    );
    let rule = StoredRule {
        rule_id: id,
        effect: draft.effect,
        kind: draft.kind,
        pattern: draft.pattern,
        teammate_id: draft.teammate_id,
        folder: draft.folder,
        created_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        uses: None,
        last_used_at: None,
    };
    rules.push(rule.clone());
    save(store, &rules)?;
    Ok(rule)
}

pub fn remove(store: &Store, rule_id: &str) -> Result<(), String> {
    let _lock = crate::shared_write::lock(store, "approval-rules.json")?;
    let rules = load_from(store, true)?;
    let next: Vec<_> = rules.into_iter().filter(|r| r.rule_id != rule_id).collect();
    save(store, &next)
}

/// Every rule at once: the file is left readable and empty. Returns how many went.
pub fn remove_all(store: &Store) -> Result<usize, String> {
    let _lock = crate::shared_write::lock(store, "approval-rules.json")?;
    let rules = load_from(store, true)?;
    let count = rules.len();
    save(store, &[])?;
    Ok(count)
}

/// A card was answered by this rule.
pub fn used(store: &Store, rule_id: &str) -> Result<(), String> {
    let _lock = crate::shared_write::lock(store, "approval-rules.json")?;
    let rules = load_from(store, true)?;
    used_locked(store,rule_id,rules)
}

pub(crate) fn list_locked(store:&Store)->Result<Vec<StoredRule>,String>{load_from(store,true)}

/// Reuse the full parsed snapshot inside the same writer transaction.
/// Keep uses and lastUsedAt durable without a second read of the file.
pub(crate) fn used_locked(store:&Store,rule_id:&str,rules:Vec<StoredRule>)->Result<(),String>{
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let next: Vec<_> = rules
        .into_iter()
        .map(|rule| {
            if rule.rule_id == rule_id {
                StoredRule {
                    uses: Some(rule.uses.unwrap_or(0) + 1),
                    last_used_at: Some(now.clone()),
                    ..rule
                }
            } else {
                rule
            }
        })
        .collect();
    save(store, &next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> (Temp, Store) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "locust-rules-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
            crate::native::uuid_v4().unwrap_or_else(|_| "x".into())
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("electron")).unwrap();
        let store = Store::new(path.join("native"), path.join("electron")).unwrap();
        (Temp(path), store)
    }

    fn draft(
        effect: RuleEffect,
        kind: RuleKind,
        pattern: &str,
        teammate_id: Option<&str>,
    ) -> ApprovalRuleDraft {
        ApprovalRuleDraft {
            effect,
            kind,
            pattern: pattern.into(),
            teammate_id: teammate_id.map(str::to_owned),
            folder: None,
        }
    }

    // Electron approval-rule-store.ts:49–59 validates the folder's
    // absolute scope before writing. Windows also needs a drive/UNC
    // address, not a path rooted on whichever drive happens to be current.
    #[test]
    fn job250_saved_rule_keeps_its_actual_absolute_folder_and_refuses_an_ambiguous_scope() {
        let (dir,store)=fixture();
        let folder=dir.0.join("workspace");
        fs::create_dir(&folder).unwrap();
        let folder=folder.canonicalize().unwrap().to_string_lossy().into_owned();
        let mut rule=draft(RuleEffect::Allow,RuleKind::Command,"git status",Some("tm_fixture"));
        rule.folder=Some(folder.clone());
        let kept=add(&store,rule).unwrap();
        assert_eq!(kept.folder.as_deref(),Some(folder.as_str()));
        assert_eq!(list(&store).unwrap(),vec![kept]);
        let before=fs::read(store.root().join(FILE_NAME)).unwrap();
        let ambiguous=if cfg!(windows) {"/workspace"} else {"workspace"};
        for path in [ambiguous,"C:workspace"] {
            let mut rule=draft(RuleEffect::Deny,RuleKind::Command,"git status",Some("tm_fixture"));
            rule.folder=Some(path.into());
            assert_eq!(add(&store,rule).unwrap_err(),"That rule could not be saved.");
            assert_eq!(fs::read(store.root().join(FILE_NAME)).unwrap(),before);
        }
        assert!(!store.electron().join(FILE_NAME).exists());
    }

    /// Built from pieces so this file holds no key-shaped literal (0.870).
    fn anthropic_key() -> String {
        ["sk", "ant", "api03", "Zq9xR2mT7vLp4WcN8bYd3KfH6sJ1gQe5"].join("-")
    }

    // case: is refused by the store, in words, and nothing is written
    #[test]
    fn a_command_with_a_key_is_never_saved_as_a_rule() {
        let (dir, store) = fixture();
        let key = anthropic_key();
        let err = add(
            &store,
            draft(
                RuleEffect::Allow,
                RuleKind::Command,
                &format!("curl -H \"Authorization: Bearer {key}\" https://x.test"),
                None,
            ),
        )
        .unwrap_err();
        assert_eq!(err, "That command holds an Anthropic API key, so it isn't saved as a rule: a rule keeps the command as written. Allow it once instead.");
        let file = dir.0.join("native").join("approval-rules.json");
        assert!(!file.exists(), "rejecting the secret does not touch disk");
        assert!(list(&store).unwrap().is_empty());

        add(
            &store,
            draft(RuleEffect::Allow, RuleKind::Command, "npm test", None),
        )
        .unwrap();
        let saved = fs::read_to_string(dir.0.join("native").join(FILE_NAME)).unwrap();
        assert!(saved.contains("npm test"));
        assert!(!saved.contains(&key));
        assert!(!dir.0.join("electron").join(FILE_NAME).exists());
    }

    // case: leaves zero rules, a readable file, and room for the next one
    #[test]
    fn every_saved_rule_can_go_at_once() {
        let (dir, store) = fixture();
        add(
            &store,
            draft(RuleEffect::Allow, RuleKind::Command, "git status", None),
        )
        .unwrap();
        add(
            &store,
            draft(
                RuleEffect::Deny,
                RuleKind::Edit,
                "package.json",
                Some("tm_wren"),
            ),
        )
        .unwrap();
        assert_eq!(list(&store).unwrap().len(), 2);

        assert_eq!(remove_all(&store).unwrap(), 2);
        assert!(list(&store).unwrap().is_empty());
        let raw = fs::read_to_string(dir.0.join("native").join(FILE_NAME)).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), json!({"schemaVersion": 1, "rules": []}));
        assert!(parsed_rule_file(&raw).unwrap().is_empty());

        let next = add(
            &store,
            draft(RuleEffect::Allow, RuleKind::Read, "README.md", None),
        )
        .unwrap();
        assert_eq!(
            list(&store)
                .unwrap()
                .iter()
                .map(|r| r.rule_id.as_str())
                .collect::<Vec<_>>(),
            vec![next.rule_id.as_str()]
        );
    }

    // case: is nothing to do on an empty store (control)
    #[test]
    fn remove_all_on_empty_store_is_zero() {
        let (dir, store) = fixture();
        assert_eq!(remove_all(&store).unwrap(), 0);
        assert!(list(&store).unwrap().is_empty());
        let raw = fs::read_to_string(dir.0.join("native").join("approval-rules.json")).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), json!({"schemaVersion": 1, "rules": []}));
    }

    fn seed_rules(native: &Path, count: usize) -> Vec<StoredRule> {
        let rules: Vec<StoredRule> = (0..count)
            .map(|i| StoredRule {
                rule_id: format!("rule_{i}"),
                effect: RuleEffect::Deny,
                kind: RuleKind::Command,
                pattern: format!("command_{i}"),
                teammate_id: None,
                folder: None,
                created_at: "2026-10-04T00:00:00.000Z".into(),
                uses: None,
                last_used_at: None,
            })
            .collect();
        fs::create_dir_all(native).unwrap();
        // Electron's persisted schema, not the serializer under test.
        let raw_rules: Vec<Value> = (0..count).map(|i| json!({
            "ruleId": format!("rule_{i}"), "effect": "deny", "kind": "command",
            "pattern": format!("command_{i}"), "createdAt": "2026-10-04T00:00:00.000Z"
        })).collect();
        fs::write(native.join("approval-rules.json"), json!({
            "schemaVersion": 1, "rules": raw_rules
        }).to_string()).unwrap();
        rules
    }

    // case: refuses the 201st rule with the reason and keeps the first rule and the file intact
    #[test]
    fn full_store_refuses_the_201st_and_keeps_file_intact() {
        let (dir, store) = fixture();
        let native = dir.0.join("native");
        let rules = seed_rules(&native, 200);
        let path = native.join(FILE_NAME);
        let before = fs::read_to_string(&path).unwrap();

        let err = add(
            &store,
            draft(RuleEffect::Allow, RuleKind::Read, "new-file", None),
        )
        .unwrap_err();
        assert_eq!(err, "200 rules is the most Locust keeps; remove one first.");
        assert_eq!(list(&store).unwrap(), rules);
        assert_eq!(list(&store).unwrap()[0], rules[0]);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    // case: returns the existing rule for a duplicate even when the store is full
    #[test]
    fn duplicate_returns_existing_even_when_full() {
        let (dir, store) = fixture();
        let native = dir.0.join("native");
        let rules = seed_rules(&native, 200);
        let path = native.join(FILE_NAME);
        let before = fs::read_to_string(&path).unwrap();

        let same = add(
            &store,
            draft(RuleEffect::Deny, RuleKind::Command, "command_0", None),
        )
        .unwrap();
        assert_eq!(same, rules[0]);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    // case: reads all 201 rules already on disk without dropping the first one
    #[test]
    fn reads_all_rules_already_on_disk_past_the_cap() {
        let (dir, store) = fixture();
        let native = dir.0.join("native");
        let rules = seed_rules(&native, 201);
        let path = native.join("approval-rules.json");
        let before = fs::read(&path).unwrap();
        assert_eq!(list(&store).unwrap(), rules);
        assert_eq!(fs::read(&path).unwrap(), before, "reading must not trim a rule on disk");
    }

    #[test]
    fn unreadable_file_is_never_treated_as_empty() {
        let (dir, store) = fixture();
        let path = dir.0.join("native").join(FILE_NAME);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{broken").unwrap();
        assert_eq!(list(&store).unwrap_err(), UNREADABLE);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
    }

    /// Removing a rule takes that one rule away, and every other saved rule stays as it was.
    #[test]
    fn removing_one_rule_keeps_every_other() {
        let (_dir, store) = fixture();
        let allow = add(&store, draft(RuleEffect::Allow, RuleKind::Command, "git status", None)).unwrap();
        let never = add(&store, draft(RuleEffect::Deny, RuleKind::Command, "rm:*", None)).unwrap();
        let read = add(&store, draft(RuleEffect::Allow, RuleKind::Read, "README.md", Some("tm_wren"))).unwrap();
        remove(&store, &allow.rule_id).unwrap();
        assert_eq!(list(&store).unwrap(), vec![never, read]);
    }

    /// One saved rule that does not read makes the whole file unreadable: nothing is half-applied, and an add leaves the
    /// file as it was rather than writing back only the rules that did read.
    #[test]
    fn a_file_with_one_rule_that_does_not_read_is_refused_whole_and_kept() {
        let (dir, store) = fixture();
        let native = dir.0.join("native");
        let mut file = to_json(&seed_rules(&native, 2));
        file["rules"].as_array_mut().unwrap().push(json!({"ruleId": "rule_strange", "effect": "maybe"}));
        let path = native.join(FILE_NAME);
        fs::write(&path, file.to_string()).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(list(&store).unwrap_err(), UNREADABLE);
        assert!(add(&store, draft(RuleEffect::Allow, RuleKind::Command, "git status", None)).is_err());
        assert_eq!(fs::read(&path).unwrap(), before, "the rule that did not read is still there");
    }
}

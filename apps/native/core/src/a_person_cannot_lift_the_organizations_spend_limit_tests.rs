//! Electron's `main/a-person-cannot-lift-the-organizations-spend-limit.test.ts` (main 3dd0bca), the three cases on the
//! teammate store under the organization's policy {monthlyLimitUsd: 10, highestMode: plan}: the limit a teammate
//! shows, the limit a person may write, and Auto kept off.
use super::*;
use crate::org_policy::{PolicyState, use_policy_on_this_thread};

struct Root(std::path::PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        use_policy_on_this_thread(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (Root, Store) {
    let path = std::env::temp_dir().join(format!("locust-managed-spend-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(path.join("electron")).unwrap();
    let store = Store::new(path.join("native"), path.join("electron")).unwrap();
    (Root(path), store)
}

fn policy() -> PolicyState {
    let mut settings = serde_json::Map::new();
    settings.insert("monthlyLimitUsd".into(), json!(10));
    settings.insert("highestMode".into(), json!("plan"));
    PolicyState { path: "/admin/policy.json".into(), present: true, policy: settings, error: None }
}

/// The person's own store, with no organization (`personal` in Electron's fixture).
fn personal() {
    use_policy_on_this_thread(Some(PolicyState { path: "/admin/policy.json".into(), present: false, policy: serde_json::Map::new(), error: None }));
}
/// The store under the organization's policy (`managed`).
fn managed() {
    use_policy_on_this_thread(Some(policy()));
}

fn base(name: &str) -> Value {
    json!({"teammateId": "", "name": name, "hue": "lime", "role": "Code & Migrations"})
}

// case: overlays existing unlimited and higher limits, keeps lower ones, and leaves personal preferences alone
#[test]
fn overlays_existing_unlimited_and_higher_limits_keeps_lower_ones_and_leaves_personal_preferences_alone() {
    // :32-41
    let (root, store) = fixture();
    personal();
    save_teammate_id(&store, base("Wren")).unwrap();
    save_teammate_id(&store, json!({"teammateId": "", "name": "Higher", "hue": "lime", "role": "Code & Migrations", "monthlyLimitUsd": 20})).unwrap();
    save_teammate_id(&store, json!({"teammateId": "", "name": "Lower", "hue": "lime", "role": "Code & Migrations", "monthlyLimitUsd": 5})).unwrap();
    let file = store.root().join("teammates.json");
    let before = std::fs::read_to_string(&file).unwrap();
    managed();
    let shown: Vec<Option<f64>> = managed_teammates(&store).unwrap().iter().map(|t| t["monthlyLimitUsd"].as_f64()).collect();
    assert_eq!(shown, vec![Some(10.0), Some(10.0), Some(5.0)]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "the file keeps what the person wrote");
    personal();
    let own: Vec<Option<f64>> = managed_teammates(&store).unwrap().iter().map(|t| t["monthlyLimitUsd"].as_f64()).collect();
    assert_eq!(own, vec![None, Some(20.0), Some(5.0)], "with no organization, each shows its own");
    drop(root);
}

// case: refuses a higher limit or no limit and permits a lower personal amount
#[test]
fn refuses_a_higher_limit_or_no_limit_and_permits_a_lower_personal_amount() {
    // :43-52
    let (root, store) = fixture();
    managed();
    let mut higher = base("Wren");
    higher["monthlyLimitUsd"] = json!(11);
    let refused = save_teammate_id(&store, higher).unwrap_err();
    assert!(refused.contains("monthlyLimitUsd"), "{refused}");
    assert!(refused.contains("/admin/policy.json"), "{refused}");
    let id = save_teammate_id(&store, base("Wren")).unwrap();
    let shown = managed_teammates(&store).unwrap();
    assert_eq!(shown[0]["monthlyLimitUsd"].as_f64(), Some(10.0));
    let avatar = team(&store).unwrap()["teammates"][0]["avatar"].clone();
    let update = |limit: Value| {
        let mut patch = base("Wren");
        patch["teammateId"] = json!(id);
        patch["avatar"] = avatar.clone();
        patch["monthlyLimitUsd"] = limit;
        update_teammate(&store, patch)
    };
    assert!(update(Value::Null).unwrap_err().contains("monthlyLimitUsd"), "no limit is refused");
    assert!(update(json!(50)).unwrap_err().contains("monthlyLimitUsd"), "a higher limit is refused");
    assert_eq!(update(json!(3)).unwrap()["monthlyLimitUsd"].as_f64(), Some(3.0));
    drop(root);
}

// case: keeps Auto off for old preferences and forged writes without changing other switches
#[test]
fn keeps_auto_off_for_old_preferences_and_forged_writes_without_changing_other_switches() {
    // :54-60
    let (root, store) = fixture();
    personal();
    crate::workspace_settings::write_settings(&store, &json!({"autoMode": true, "relay": false})).unwrap();
    managed();
    let read = crate::workspace_settings::load(&store).unwrap();
    assert!(!read.auto_mode);
    assert!(!read.relay);
    let written = crate::workspace_settings::write_settings(&store, &json!({"autoMode": true})).unwrap();
    assert!(!written.auto_mode);
    assert!(!written.relay);
    personal();
    let own = crate::workspace_settings::load(&store).unwrap();
    assert!(!own.auto_mode, "the forged write was kept off on disk too");
    assert!(!own.relay);
    drop(root);
}

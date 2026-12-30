//! Native-owned routine definitions. Unknown runtime state is preserved and blocks removal/replay.
use crate::store::Store;
use serde_json::{Value, json};
pub mod progress;
pub mod schedule;
pub const UNREADABLE: &str = "ROUTINES_UNREADABLE";
pub const MAX_ROUTINES: usize = 64;
pub const MAX_STEPS: usize = 12;
const MAX_STEP_LENGTH: usize = 20_000;
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn control(s: &str, multiline: bool) -> bool {
    s.chars().any(|c| {
        (c <= '\u{1f}' || c == '\u{7f}') && !(multiline && (c == '\n' || c == '\t' || c == '\r'))
    })
}
/// routine-store.ts `validRoutineName`: one line of printable text, 1..=80 UTF-16 units.
pub fn valid_name(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        let t = s.trim();
        let n = t.encode_utf16().count();
        n > 0 && n <= 80 && !control(t, false)
    })
}
/// routine-store.ts `validSteps`: 1..=12 non-empty steps, newlines/tabs allowed, no control bytes, <= 20,000 UTF-16 units.
pub fn valid_steps(v: &Value) -> bool {
    v.as_array().is_some_and(|steps| {
        !steps.is_empty()
            && steps.len() <= MAX_STEPS
            && steps.iter().all(|s| {
                s.as_str().is_some_and(|s| {
                    !s.trim().is_empty()
                        && s.encode_utf16().count() <= MAX_STEP_LENGTH
                        && !control(s, true)
                })
            })
    })
}
/// routine-store.ts `validWorkspaceId`: `ws_` followed by 1..=64 lowercase alphanumeric chars.
pub fn valid_workspace_id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.strip_prefix("ws_").is_some_and(|rest| {
            (1..=64).contains(&rest.len())
                && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    })
}
/// routine-store.ts `parsedFile`: unreadable on corrupt JSON or foreign schema; drops malformed/duplicate routines.
pub fn parsed_file(text: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| UNREADABLE.to_string())?;
    if !value.is_object() || value["schemaVersion"] != 1 || !value["routines"].is_array() {
        return Err(UNREADABLE.into());
    }
    Ok(json!({"schemaVersion": 1, "routines": parsed_rows(&value["routines"])}))
}

fn parsed_rows(rows: &Value) -> Vec<Value> {
    let mut kept = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in rows.as_array().into_iter().flatten() {
        if let Some(clean) = progress::parsed(entry)
            && let Some(id) = clean["routineId"].as_str()
            && seen.insert(id.to_owned())
        {
            kept.push(clean);
            if kept.len() == MAX_ROUTINES {
                break;
            }
        }
    }
    kept
}

pub fn list(store: &Store) -> Result<Value, String> {
    let mut value = list_from(store, false)?;
    value["routines"] = json!(parsed_rows(&value["routines"]));
    Ok(value)
}

// Writers retain the unparsed rows, including unfamiliar runtime state.
fn list_locked(store: &Store) -> Result<Value, String> {
    list_from(store, true)
}
fn list_from(store: &Store, locked: bool) -> Result<Value, String> {
    let empty = json!({"schemaVersion":1,"routines":[]});
    let value = if locked { store.seeded_json_locked("routines.json", empty) } else { store.seeded_json("routines.json", empty) }
        .map_err(|_| UNREADABLE)?;
    if value["schemaVersion"] != 1 || !value["routines"].is_array() {
        return Err(UNREADABLE.into());
    }
    Ok(value)
}
pub fn awaits_review(r: &Value) -> bool {
    // A raw malformed execution is the same uncertain attempt that the
    // parsed shelf renders as held. Only a confirmed abandoned receipt is
    // safe to remove; a completed staged copy alone is not an attempt.
    r.get("execution")
        .is_some_and(|e| progress::parsed_execution(e, &r["steps"], &r["route"])["status"] != "abandoned")
}
pub fn save(store: &Store, r: Value) -> Result<(), String> {
    save_with_receipt(store, r).map(|_| ())
}

/// The ordinary checked writer also returns precisely its own committed
/// row, while the same shared file lock is held. A browser must not guess
/// the created routine from the last row of a later, concurrent read.
pub fn save_with_receipt(store: &Store, mut r: Value) -> Result<Value, String> {
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let name = r["name"].as_str().unwrap_or("").trim();
    if !valid_name(&r["name"]) {
        return Err("Routine name is invalid".into());
    }
    r["name"] = json!(name);
    if !valid_steps(&r["steps"]) {
        return Err("Routine steps are invalid: 1 to 12 non-empty steps".into());
    }
    let steps = r["steps"]
        .as_array()
        .ok_or("Routine steps are invalid: 1 to 12 non-empty steps")?;
    for (i, step) in steps.iter().enumerate() {
        let n = step.as_str().unwrap_or("").encode_utf16().count();
        if n > 8000 {
            return Err(format!(
                "Step {} is {} characters; a step can be at most 8,000. Shorten it and save again.",
                i + 1,
                comma(n)
            ));
        }
    }
    let step_strings: Vec<String> = steps
        .iter()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect();
    if let Some(s) = r.get("schedule")
        && !s.is_null()
        && !schedule::valid(s)
    {
        return Err("The schedule is not one Locust can keep: every 1 to 168 hours, daily or on set days at HH:MM, once at a date and time, on a new file in a folder inside the project, or when a link is called.".into());
    }
    // Who takes each step, whether it works in a copy, and its standing goal (routine-store.ts create/update).
    let count = steps.len();
    if let Some(h) = r.get("handOffs").filter(|h| !h.is_null())
        && !progress::valid_hand_offs(h, count)
    {
        return Err("Who takes each step does not line up with the steps".into());
    }
    if let Some(g) = r.get("untilCheck").filter(|g| !g.is_null())
        && !progress::valid_goal(g)
    {
        return Err("Routine goal is invalid".into());
    }
    if let Some(m) = r.get("mode")
        && m.as_str().and_then(crate::approval::Mode::parse).is_none()
    {
        return Err("Routine route is invalid".into());
    }
    let mut file = list_locked(store)?;
    let rows = file["routines"].as_array_mut().ok_or(UNREADABLE)?;
    let saved = if let Some(at) = rows
        .iter()
        .position(|held| held["routineId"] == r["routineId"] && r["routineId"].is_string())
    {
        let empty = json!([]);
        let old_steps = rows[at]["steps"].as_array().into_iter().flatten()
            .filter_map(Value::as_str).map(ToOwned::to_owned).collect::<Vec<_>>();
        let old_inputs = rows[at].get("inputs");
        let next_inputs = r.get("inputs").or(old_inputs).filter(|v| !v.is_null()).unwrap_or(&empty);
        if let Some(refusal) = crate::routine_inputs::edit_inputs_refusal(next_inputs, &step_strings, old_inputs, &old_steps) {
            return Err(refusal);
        }
        let next_inputs = crate::routine_inputs::parse_inputs_array(next_inputs)
            .ok_or_else(|| "Routine inputs are invalid".to_string())?;
        // A new time counts from now, as a resumed one does: one that already passed was never this routine's to run
        // or to miss.
        if r.get("schedule").is_some_and(|s| !s.is_null() && *s != rows[at]["schedule"]) {
            rows[at]["resumedAt"] = json!(now());
        }
        // Editor changes only these fields; never accept replacement progress or reset run counts.
        for key in ["name", "steps", "schedule"] {
            if r.get(key).is_none() { continue; }
            if r[key].is_null() {
                rows[at].as_object_mut().ok_or(UNREADABLE)?.remove(key);
            } else {
                rows[at][key] = r[key].clone();
            }
        }
        let owner = rows[at]["teammateId"].as_str().unwrap_or("").to_owned();
        let held = rows[at].as_object_mut().ok_or(UNREADABLE)?;
        if next_inputs.is_empty() {
            held.remove("inputs");
        } else {
            held.insert("inputs".into(), crate::routine_inputs::kept_inputs_value(&next_inputs));
        }
        // Hand-offs not named are kept only while they still line up with the steps.
        let hand_offs = match r.get("handOffs") {
            Some(h) if !h.is_null() => progress::kept_hand_offs(h, &owner),
            Some(_) => None,
            None => held.get("handOffs").filter(|h| h.as_array().is_some_and(|h| h.len() == count)).cloned(),
        };
        match hand_offs {
            Some(h) => held.insert("handOffs".into(), h),
            None => held.remove("handOffs"),
        };
        if let Some(c) = r.get("inCopy") {
            if c == true { held.insert("inCopy".into(), json!(true)) } else { held.remove("inCopy") };
        }
        match r.get("untilCheck") {
            Some(g) if !g.is_null() => { held.insert("untilCheck".into(), json!({"tries": g["tries"]})); }
            Some(_) => { held.remove("untilCheck"); }
            None => {}
        }
        if let Some(m) = r.get("mode") {
            held.entry("route").or_insert_with(|| json!({}))["mode"] = m.clone();
        }
        rows[at].clone()
    } else if r.get("routineId").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
        return Err("Routine not found".into());
    } else {
        if rows.len() >= MAX_ROUTINES {
            return Err("Too many routines".into());
        }
        if let Some(route) = r.get("route").filter(|v| !v.is_null())
            && !crate::people::is_teammate_route(route)
        {
            return Err("Routine route is invalid".into());
        }
        let empty = json!([]);
        let inputs = r.get("inputs").filter(|v| !v.is_null()).unwrap_or(&empty);
        if let Some(refusal) = crate::routine_inputs::inputs_refusal(inputs, Some(&step_strings)) {
            return Err(refusal);
        }
        let parsed = crate::routine_inputs::parse_inputs_array(inputs)
            .ok_or_else(|| "Routine inputs are invalid".to_string())?;
        if parsed.is_empty() {
            if let Some(o) = r.as_object_mut() { o.remove("inputs"); }
        } else {
            r["inputs"] = crate::routine_inputs::kept_inputs_value(&parsed);
        }
        if !progress::safe_id(&r["teammateId"]) {
            return Err("Teammate id is invalid".into());
        }
        let team = crate::people::team(store)?;
        let owner = team["teammates"]
            .as_array()
            .and_then(|ts| ts.iter().find(|t| t["teammateId"] == r["teammateId"]))
            .ok_or("Teammate id is invalid")?;
        let teammate = crate::native::parse_roster(&team.to_string())?
            .into_iter()
            .find(|t| r["teammateId"] == t.id)
            .ok_or("Teammate id is invalid")?;
        match r.get("workspaceId").cloned() {
            Some(ws) if valid_workspace_id(&ws) => {}
            Some(_) => {
                if let Some(o) = r.as_object_mut() {
                    o.remove("workspaceId");
                }
            }
            None => {
                let folder = crate::native::folder_for(&teammate, store.electron())?;
                r["workspaceId"] = json!(crate::people::workspace_id(&folder));
            }
        }
        if r.get("route").is_none_or(Value::is_null) {
            // A teammate who has worked on nothing yet has none: Codex on the account's own model, reading only.
            r["route"] = owner.get("route").filter(|own| crate::people::is_teammate_route(own)).cloned()
                .unwrap_or_else(|| json!({"runtime": "codex", "model": "account-default", "mode": "ask"}));
        }
        r["routineId"] = json!(format!(
            "rt_{}",
            crate::native::uuid_v4()
                .map_err(|e| e.to_string())?
                .replace('-', "")
                .chars()
                .take(24)
                .collect::<String>()
        ));
        r["createdAt"] = json!(now());
        r["runs"] = json!(0);
        // Where a routine saved from a conversation came from (routine-store.ts validLearnedFrom): at most 64 safe ids.
        let learned = match r.get("learnedFrom").filter(|v| !v.is_null()) {
            None => json!([]),
            Some(v) => match v.as_array() {
                Some(ids) if ids.len() <= 64 && ids.iter().all(|id| id.as_str().is_some_and(crate::ledger::safe_id)) => v.clone(),
                _ => return Err("Routine provenance is invalid".into()),
            },
        };
        r["learnedFrom"] = learned;
        let o = r.as_object_mut().ok_or(UNREADABLE)?;
        // Only admitted progress can supply the door’s last-step receipt.
        o.remove("lastStepMissionId");
        match o.remove("handOffs").filter(|h| !h.is_null()).and_then(|h| progress::kept_hand_offs(&h, teammate.id.as_str())) {
            Some(h) => { o.insert("handOffs".into(), h); }
            None => {}
        }
        if o.get("inCopy").is_some_and(|c| c != true) { o.remove("inCopy"); }
        if o.get("untilCheck").is_some_and(Value::is_null) { o.remove("untilCheck"); }
        if let Some(m) = o.remove("mode") { o.entry("route").or_insert_with(|| json!({}))["mode"] = m; }
        rows.push(r.clone());
        r
    };
    store.save_json("routines.json", &file)?;
    Ok(saved)
}
fn comma(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", n / 1000, n % 1000)
    }
}
/// Pause or resume. On resume, `at` (RFC3339) becomes `resumedAt` so the clock counts from then.
pub fn pause(store: &Store, id: &str, paused: bool, at: &str) -> Result<(), String> {
    pause_with_receipt(store, id, paused, at).map(|_| ())
}

pub fn pause_with_receipt(store: &Store, id: &str, paused: bool, at: &str) -> Result<Value, String> {
    if !paused
        && chrono::DateTime::parse_from_rfc3339(at).is_err()
    {
        return Err("Resume time is invalid".into());
    }
    mutate_with_receipt(store, id, |r| {
        if paused {
            r["paused"] = json!(true);
        } else {
            r.as_object_mut().ok_or(UNREADABLE)?.remove("paused");
            r["resumedAt"] = json!(at);
        }
        Ok(())
    })
}
pub fn remove(store: &Store, id: &str) -> Result<(), String> {
    // Not across a Keep or a start: a Keep reads the copy this deletes. The same order of locks as theirs.
    let _run = progress::safe_id(&json!(id)).then(|| progress::try_run_gate(store, id)).transpose()?;
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let mut file = list_locked(store)?;
    let rows = file["routines"].as_array_mut().ok_or(UNREADABLE)?;
    if rows
        .iter()
        .any(|r| r["routineId"] == id && awaits_review(r))
    {
        return Err("That routine is waiting for your review. Check what its last attempt did and abandon it first.".into());
    }
    let before = rows.len();
    rows.retain(|r| r["routineId"] != id);
    let removed = rows.len() != before;
    store.save_json("routines.json", &file)?;
    drop(_guard);
    // index.ts:9084: the copy belongs to the removed routine; deletion is best effort.
    if removed {
        let _ = crate::routine_copy::RoutineCopies::in_store(store).discard(id);
    }
    Ok(())
}
/// How long removing a teammate waits for a Keep of theirs that is under way.
const KEEP_FINISHES: std::time::Duration = std::time::Duration::from_secs(3);

/// Drop every routine of a teammate who is gone, and only theirs (routine-store.ts `removeForTeammate`).
pub fn remove_for_teammate(store: &Store, teammate_id: &str) -> Result<(), String> {
    if !progress::safe_id(&json!(teammate_id)) {
        return Err("Teammate id is invalid".into());
    }
    // A Keep that is writing one of their copies into its project finishes first, and is told so while its row is there.
    // Not for ever: after that they go anyway, and what is being read is left behind.
    let theirs = list(store)?["routines"].as_array().into_iter().flatten()
        .filter(|r| r["teammateId"] == teammate_id)
        .filter_map(|r| r["routineId"].as_str().map(str::to_owned)).collect::<Vec<_>>();
    let until = std::time::Instant::now() + KEEP_FINISHES;
    let mut held = std::collections::BTreeMap::new();
    for id in theirs {
        loop {
            match progress::try_run_gate(store, &id) {
                Ok(gate) => { held.insert(id, gate); break }
                Err(_) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(_) => break,
            }
        }
    }
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let mut file = list_locked(store)?;
    let rows = file["routines"].as_array_mut().ok_or(UNREADABLE)?;
    let gone: Vec<String> = rows
        .iter()
        .filter(|r| r["teammateId"] == teammate_id)
        .filter_map(|r| r["routineId"].as_str().map(str::to_owned))
        .collect();
    let before = rows.len();
    rows.retain(|r| r["teammateId"] != teammate_id);
    if rows.len() != before {
        store.save_json("routines.json", &file)?;
    }
    drop(_guard);
    // As when one routine is removed: its copy goes with it, and deletion is best effort.
    for id in gone {
        let Some(_run) = held.remove(&id).or_else(|| progress::try_run_gate(store, &id).ok()) else { continue };
        let _ = crate::routine_copy::RoutineCopies::in_store(store).discard(&id);
    }
    Ok(())
}
fn mutate(
    store: &Store,
    id: &str,
    f: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<(), String> {
    mutate_with_receipt(store, id, f).map(|_| ())
}

fn mutate_with_receipt(
    store: &Store,
    id: &str,
    f: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<Value, String> {
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let mut file = list_locked(store)?;
    let r = file["routines"]
        .as_array_mut()
        .and_then(|rs| rs.iter_mut().find(|r| r["routineId"] == id))
        .ok_or("Routine not found")?;
    f(r)?;
    let receipt = r.clone();
    store.save_json("routines.json", &file)?;
    Ok(receipt)
}
/// Record calls a private routine link could not run (expired or dropped past 200 letters).
pub fn record_hook_loss(store: &Store, id: &str, count: u64, at: &str) -> Result<(), String> {
    if !progress::safe_id(&json!(id)) || count == 0 || chrono::DateTime::parse_from_rfc3339(at).is_err() {
        return Ok(());
    }
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let mut file = list_locked(store)?;
    let Some(r) = file["routines"].as_array_mut().and_then(|rs| rs.iter_mut().find(|r| r["routineId"] == id)) else {
        return Ok(());
    };
    let mut history = r["history"].as_array().cloned().unwrap_or_default();
    history.push(json!({"kind": "missed", "dueAt": at, "recordedAt": at, "hookCalls": count}));
    if history.len() > 30 {
        history.drain(..history.len() - 30);
    }
    r["history"] = json!(history);
    store.save_json("routines.json", &file)
}
#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "routines/removing_and_long_steps_tests.rs"]
mod removing_and_long_steps_tests;
#[cfg(test)]
#[path = "routines/routine_store_tests.rs"]
mod routine_store_tests;
#[cfg(test)]
#[path = "routines/routine_schedule_tests.rs"]
mod routine_schedule_tests;
/// Abandon a held attempt and remove its schedule. Never retries work.
pub fn acknowledge(store: &Store, id: &str, attempt: &str) -> Result<(), String> {
    mutate(store, id, |r| {
        if r["execution"]["attemptId"] != attempt || r["execution"]["status"] != "held" {
            return Err("Routine execution changed; reload before continuing.".into());
        }
        if r["execution"]["missionId"]
            .as_str()
            .is_some_and(|m| crate::engine_api::api().owns(m))
        {
            return Err("Stop the running turn before abandoning this attempt.".into());
        }
        r["execution"]["status"] = json!("abandoned");
        r["execution"]["canContinue"] = json!(false);
        r["execution"]["updatedAt"] = json!(now());
        r["execution"]["reason"] = json!(
            "Abandoned by you; schedule removed. This does not stop an external runtime or undo its work."
        );
        r.as_object_mut().ok_or(UNREADABLE)?.remove("schedule");
        Ok(())
    })
}
/// Keep the routine and its schedule; clear the held attempt. Clock starts at `kept_at` (decision).
pub fn keep(store: &Store, id: &str, attempt: &str, kept_at: &str) -> Result<(), String> {
    if chrono::DateTime::parse_from_rfc3339(kept_at).is_err() {
        return Err("Keep time is invalid".into());
    }
    mutate(store, id, |r| {
        if r["execution"]["attemptId"] != attempt || r["execution"]["status"] != "held" {
            return Err("Routine execution changed; reload before continuing.".into());
        }
        if r["execution"]["missionId"]
            .as_str()
            .is_some_and(|m| crate::engine_api::api().owns(m))
        {
            return Err("Stop the running turn before keeping this attempt.".into());
        }
        r.as_object_mut().ok_or(UNREADABLE)?.remove("execution");
        r["lastRunAt"] = json!(kept_at);
        Ok(())
    })
}
/// Record missed time slots without dispatch. Scheduled execution remains unavailable until
/// completion reconciliation can prove both the terminal result and question receipts.
pub fn record_misses(
    store: &Store,
    opened: chrono::DateTime<chrono::Local>,
) -> Result<bool, String> {
    let _guard = crate::shared_write::lock(store, "routines.json")?;
    let mut file = list_locked(store)?;
    let mut changed = false;
    for r in file["routines"].as_array_mut().ok_or(UNREADABLE)? {
        if ["dispatching", "running"].iter().any(|status|r["execution"]["status"]==*status) {
            r["execution"]["status"]=json!("held");
            r["execution"]["canContinue"]=json!(false);
            r["execution"]["reason"]=json!("The previous dispatch needs review. Its result is uncertain; this step will not be retried.");
            changed=true;
        }
        if r["paused"] == true || awaits_review(r) || r.get("staged").is_some() {
            continue;
        }
        if let Some(last) = schedule::base(r)
            && let Some(due) = schedule::missed(&r["schedule"], last, opened, chrono::Local::now())
        {
            let due = due.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            r["lastRunAt"] = json!(due);
            r["missedAt"] = json!(due);
            let mut history = r["history"].as_array().cloned().unwrap_or_default();
            history.push(json!({"kind":"missed","dueAt":due,"recordedAt":now()}));
            if history.len() > 30 {
                history.drain(..history.len() - 30);
            }
            r["history"] = json!(history);
            changed = true;
        }
    }
    if changed {
        store.save_json("routines.json", &file)?;
    }
    Ok(changed)
}

/// A teammate and the model their routine steps run on now: "Wren (Grok 4.7 High)" (`routineRunner`).
pub fn routine_runner(teammate_id: &str, team: &[crate::engine::Teammate]) -> String {
    let Some(mate) = team.iter().find(|m| m.id == teammate_id) else { return "someone removed".into() };
    match (mate.runtime.as_deref(), mate.model.as_deref()) {
        (Some(runtime), Some(model)) => format!("{} ({})", mate.name, model_said(runtime, model)),
        _ => mate.name.clone(),
    }
}

fn model_said(runtime: &str, model: &str) -> String {
    if model == "account-default" {
        format!("{} default", crate::inspector::runtime_display_name(runtime))
    } else {
        crate::teammate_tooltip::route_model_name(runtime, model)
    }
}

/// The routine row's chain with each teammate's model (`routineChain(routine, team, true)`, 0.493): one teammate's
/// routine names it with its model; a chain names each, except that one shared route is named once, after the chain,
/// "both on" or "all on" it (0.636), so "(checks)" stays on the line. The same model through two tools is two routes.
pub fn routine_chain_with_models(routine: &Value, team: &[crate::engine::Teammate]) -> String {
    let owner = routine["teammateId"].as_str().unwrap_or("");
    let handoffs = routine["handOffs"].as_array();
    if !handoffs.is_some_and(|h| h.iter().any(|e| e["teammateId"].is_string() || e["check"] == true)) {
        return routine_runner(owner, team);
    }
    let handoffs = handoffs.unwrap();
    let mut steps: Vec<(&str, bool)> = Vec::new();
    let mut last: Option<&str> = None;
    for (i, _) in routine["steps"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
        let entry = handoffs.get(i).unwrap_or(&Value::Null);
        let runner = entry["teammateId"].as_str().unwrap_or(owner);
        let check = entry["check"] == true;
        if last == Some(runner) && !check {
            continue;
        }
        steps.push((runner, check));
        last = Some(runner);
    }
    let link = |check: bool, label: String| if check { format!("{label} (checks)") } else { label };
    let name = |id: &str| team.iter().find(|m| m.id == id).map_or("someone removed".to_owned(), |m| m.name.clone());
    let routes: Vec<Option<(&str, &str)>> = steps
        .iter()
        .map(|(id, _)| team.iter().find(|m| m.id == *id).and_then(|m| Some((m.runtime.as_deref()?, m.model.as_deref()?))))
        .collect();
    let shared = routes.first().copied().flatten().filter(|first| routes.iter().all(|r| r.as_ref() == Some(first)));
    if let Some((runtime, model)) = shared
        && steps.len() > 1
    {
        let chain = steps.iter().map(|(id, check)| link(*check, name(id))).collect::<Vec<_>>().join(" → ");
        return format!("{chain}, {} on {}", if steps.len() == 2 { "both" } else { "all" }, model_said(runtime, model));
    }
    steps.iter().map(|(id, check)| link(*check, routine_runner(id, team))).collect::<Vec<_>>().join(" → ")
}

/// A hand-off chain in step order; adjacent repeated runners collapse unless checking.
pub fn routine_chain(routine: &Value, team: &[crate::engine::Teammate]) -> Option<String> {
    let handoffs = routine["handOffs"].as_array()?;
    if !handoffs.iter().any(|h| h["teammateId"].is_string() || h["check"] == true) { return None; }
    let owner = routine["teammateId"].as_str().unwrap_or("");
    let mut last = None;
    let mut links = Vec::new();
    for (i, _) in routine["steps"].as_array()?.iter().enumerate() {
        let entry = handoffs.get(i).unwrap_or(&Value::Null);
        let runner = entry["teammateId"].as_str().unwrap_or(owner);
        let check = entry["check"] == true;
        if last == Some(runner) && !check { continue; }
        let name = team.iter().find(|m| m.id == runner).map(|m| m.name.as_str()).unwrap_or("someone removed");
        links.push(if check { format!("{name} (checks)") } else { name.to_owned() });
        last = Some(runner);
    }
    Some(links.join(" → "))
}

/// The folder a routine runs in, among the folders Locust knows (AutomationsScreen, 0.512): its name and its whole
/// path. A routine keeps the folder only as an id (`workspaceId`, the folder's path hashed), so a folder Locust does not
/// know is not guessed at: None, and the card says nothing.
pub fn routine_folder(routine: &Value, known: &[std::path::PathBuf]) -> Option<(String, String)> {
    let id = routine["workspaceId"].as_str()?;
    let path = known.iter().find(|p| crate::people::workspace_id(p) == id)?;
    let whole = path.to_string_lossy().into_owned();
    let name = path.file_name().map_or_else(|| whole.clone(), |n| n.to_string_lossy().into_owned());
    Some((name, whole))
}

/// `routineRunSummary`: how many steps, then where a run of it stands -- in progress, waiting for your OK, waiting for
/// review, or its last attempt abandoned, with its completed runs -- else how often it has run.
pub fn run_summary(routine: &Value) -> String {
    let count = routine["steps"].as_array().map_or(0, Vec::len);
    let steps = format!("{count} step{}", if count == 1 { "" } else { "s" });
    let runs = routine["runs"].as_u64().unwrap_or(0);
    if let Some(e) = routine.get("execution").filter(|e| e.is_object()) {
        let state = if e["status"] == "abandoned" {
            "last attempt abandoned"
        } else if e["status"] == "running" {
            "in progress"
        } else if e["waitsForOk"] == true {
            "waiting for your OK"
        } else {
            "waiting for review"
        };
        return format!("{steps} · {state} · {runs} completed runs");
    }
    if runs == 0 {
        return format!("{steps} · not run yet");
    }
    format!("{steps} · run {runs} time{}", if runs == 1 { "" } else { "s" })
}

/// `routineStepLabel`: what the sidebar says under a teammate replaying a routine.
pub fn step_label(step: u64, of: u64) -> String {
    format!("routine · step {step} of {of}")
}

/// `routineWaitsForYou` (0.591): a scheduled routine on a teammate in Approve each, fired while nobody is at the
/// window, stops on its first card and waits there. Said where the schedule is set; None for every other mode and for
/// a routine that only runs when pressed (someone is there).
pub fn waits_for_you(routine: &Value) -> Option<&'static str> {
    if routine.get("schedule").is_none_or(Value::is_null) || routine["route"]["mode"] != "approve-each" {
        return None;
    }
    Some("Runs in Approve each: fired while you are away, it waits for you on its first card. Ask or Accept edits runs through.")
}

//! COMPARE (Electron `shared/compare.ts` + `main/compare-store.ts`):
//! one ask, two or three models side by side; the person keeps one.

use crate::store::Store;
use crate::groups::utf16_prefix;
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read,Seek,SeekFrom,Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_COMPARE_SLOTS: usize = 3;
pub const MIN_COMPARE_SLOTS: usize = 2;
pub const COMPARE_SLOTS: [CompareSlotId; 3] = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C];
pub const MAX_JUDGE_CRITERIA: usize = 1_000;
pub const PANEL_JUDGES: usize = 2;
pub const COMPARE_TREES_DIRECTORY: &str = ".locust/compare";

// Compare launches and Keeps now write from a worker; judges, retries, and reruns can
// write concurrently. A record edit replaces the same file even for different IDs,
// so serialize the read/modify/atomic-write transaction, never the git/engine work.
// Electron main/compare-store.ts:220–228,260–269,281–282,390–394.
static COMPARE_WRITES: Mutex<()> = Mutex::new(());

const SCHEMA_VERSION: u64 = 1;
const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_COMPARES: usize = 200;
const MAX_PROMPT: usize = 8_000;
const MAX_TURNS_PER_SLOT: usize = 200;
const MAX_RETRIED_PER_SLOT: usize = 50;
const MAX_BROUGHT: usize = 200;
const MAX_JUDGES: usize = 20;
const MAX_RERUNS: usize = 30;
pub const UNREADABLE: &str = "The saved comparisons could not be read. Nothing was changed.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CompareSlotId {
    A,
    B,
    C,
}

impl CompareSlotId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::C => "c",
        }
    }

    pub fn upper(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "a" | "A" => Some(Self::A),
            "b" | "B" => Some(Self::B),
            "c" | "C" => Some(Self::C),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangesIn {
    Copy,
    Folder,
}

impl ChangesIn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Folder => "folder",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "copy" => Some(Self::Copy),
            "folder" => Some(Self::Folder),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareRoute {
    pub runtime: String,
    pub model: String,
    pub account: Option<String>,
    pub effort: Option<String>,
    pub label: Option<String>,
    /// Only `"auto"` is kept; anything else is `None`.
    pub mode: Option<String>,
    pub instructions: Option<String>,
    pub why: Option<String>,
    pub skill: Option<crate::tune::TuneSkill>,
}

impl CompareRoute {
    pub fn new(runtime: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            runtime: runtime.into(),
            model: model.into(),
            account: None,
            effort: None,
            label: None,
            mode: None,
            instructions: None,
            why: None,
            skill: None,
        }
    }

    fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("runtime".into(), json!(self.runtime));
        obj.insert("model".into(), json!(self.model));
        if let Some(v) = &self.account {
            obj.insert("account".into(), json!(v));
        }
        if let Some(v) = &self.effort {
            obj.insert("effort".into(), json!(v));
        }
        if let Some(v) = &self.label {
            obj.insert("label".into(), json!(v));
        }
        if self.mode.as_deref() == Some("auto") {
            obj.insert("mode".into(), json!("auto"));
        }
        if let Some(v) = &self.instructions {
            obj.insert("instructions".into(), json!(v));
        }
        if let Some(v) = &self.why {
            obj.insert("why".into(), json!(v));
        }
        if let Some(sk) = &self.skill {
            obj.insert("skill".into(), sk.to_json());
        }
        Value::Object(obj)
    }

    /// The browser's Compare IPC supplies a model identity, never a
    /// command or copy path. Use the saved-format's existing validation.
    pub fn desk_route(val:&Value,default_model:bool)->Option<Self>{
        let mut request=val.as_object()?.clone();
        let runtime=request.get("runtime")?.as_str()?;
        if !crate::route_at_start::is_mission_runtime(runtime){return None;}
        if default_model && request.get("model").and_then(Value::as_str).is_none_or(str::is_empty){
            request.insert("model".into(),json!("account-default"));
        }
        let route=Self::from_json(&Value::Object(request))?;
        if val.get("skill").is_some_and(|s|!s.is_null()) && route.skill.is_none(){return None;}
        Some(route)
    }

    fn from_json(val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let runtime = text_field(obj.get("runtime"), 40)?;
        let model = text_field(obj.get("model"), 200)?;
        let account = obj
            .get("account")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && units(s) <= 80)
            .map(str::to_owned);
        let effort = text_field(obj.get("effort"), 40);
        let label = text_field(obj.get("label"), 120);
        // Special case (compare-store.ts:101): only `mode === 'auto'` is kept.
        let mode = match obj.get("mode").and_then(Value::as_str) {
            Some("auto") => Some("auto".to_owned()),
            _ => None,
        };
        let instructions = match obj.get("instructions") {
            None => None,
            Some(v) => {
                let s = v.as_str()?;
                let trimmed = s.trim();
                if trimmed.contains('\0') || trimmed.encode_utf16().count() > crate::interview::MAX_TEAMMATE_INSTRUCTIONS {
                    return None;
                }
                Some(trimmed.to_owned())
            }
        };
        let why = text_field(obj.get("why"), 400);
        let skill = obj
            .get("skill")
            .filter(|s| !s.is_null())
            .and_then(crate::tune::tune_skill_of);
        Some(Self {
            runtime,
            model,
            account,
            effort,
            label,
            mode,
            instructions,
            why,
            skill,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareSlot {
    pub slot: CompareSlotId,
    pub route: CompareRoute,
    pub mission_ids: Vec<String>,
    pub refused: Option<String>,
    pub retried: Vec<String>,
    /// Computed by `with_column_folders`; never stored.
    pub folder: Option<String>,
}

impl CompareSlot {
    fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("slot".into(), json!(self.slot.as_str()));
        obj.insert("route".into(), self.route.to_json());
        obj.insert("missionIds".into(), json!(self.mission_ids));
        if let Some(v) = &self.refused {
            obj.insert("refused".into(), json!(v));
        }
        if !self.retried.is_empty() {
            obj.insert("retried".into(), json!(self.retried));
        }
        Value::Object(obj)
    }

    fn from_json(val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let slot = obj.get("slot").and_then(Value::as_str).and_then(CompareSlotId::parse)?;
        let route = obj.get("route").and_then(CompareRoute::from_json)?;
        let mission_ids = string_list(obj.get("missionIds"), 200, MAX_TURNS_PER_SLOT);
        let refused = text_field(obj.get("refused"), 1_000);
        let retried = string_list(obj.get("retried"), 200, MAX_RETRIED_PER_SLOT);
        Some(Self {
            slot,
            route,
            mission_ids,
            refused,
            retried,
            folder: None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareKept {
    pub slot: CompareSlotId,
    pub at: String,
    pub brought: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JudgePanelMember {
    pub route: CompareRoute,
    pub mission_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareJudge {
    pub route: CompareRoute,
    pub mission_ids: Vec<String>,
    pub criteria: Option<String>,
    pub panel: Vec<JudgePanelMember>,
    pub panel_mission_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compare {
    pub compare_id: String,
    pub teammate_id: Option<String>,
    pub prompt: String,
    pub created_at: String,
    pub slots: Vec<CompareSlot>,
    pub changes: bool,
    pub changes_in: Option<ChangesIn>,
    pub blind: bool,
    pub kept: Option<CompareKept>,
    pub judge: Option<CompareJudge>,
    pub base: Option<String>,
    pub rerun_of: Option<String>,
    pub reruns: Vec<String>,
    pub settled: bool,
    pub point_drafts: Vec<String>,
}

impl Compare {
    fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("compareId".into(), json!(self.compare_id));
        if let Some(v) = &self.teammate_id {
            obj.insert("teammateId".into(), json!(v));
        }
        obj.insert("prompt".into(), json!(self.prompt));
        obj.insert("createdAt".into(), json!(self.created_at));
        obj.insert(
            "slots".into(),
            Value::Array(self.slots.iter().map(CompareSlot::to_json).collect()),
        );
        if self.changes {
            obj.insert("changes".into(), json!(true));
            if let Some(ci) = self.changes_in {
                obj.insert("changesIn".into(), json!(ci.as_str()));
            }
        }
        if self.blind {
            obj.insert("blind".into(), json!(true));
        }
        if let Some(kept) = &self.kept {
            let mut k = serde_json::Map::new();
            k.insert("slot".into(), json!(kept.slot.as_str()));
            k.insert("at".into(), json!(kept.at));
            if let Some(brought) = &kept.brought {
                k.insert("brought".into(), json!(brought));
            }
            obj.insert("kept".into(), Value::Object(k));
        }
        if let Some(judge) = &self.judge {
            let mut j = serde_json::Map::new();
            j.insert("route".into(), judge.route.to_json());
            j.insert("missionIds".into(), json!(judge.mission_ids));
            if let Some(c) = &judge.criteria {
                j.insert("criteria".into(), json!(c));
            }
            if !judge.panel.is_empty() {
                j.insert(
                    "panel".into(),
                    Value::Array(
                        judge
                            .panel
                            .iter()
                            .map(|m| json!({"route": m.route.to_json(), "missionId": m.mission_id}))
                            .collect(),
                    ),
                );
            }
            if !judge.panel_mission_ids.is_empty() {
                j.insert("panelMissionIds".into(), json!(judge.panel_mission_ids));
            }
            obj.insert("judge".into(), Value::Object(j));
        }
        if let Some(v) = &self.base {
            obj.insert("base".into(), json!(v));
        }
        if let Some(v) = &self.rerun_of {
            obj.insert("rerunOf".into(), json!(v));
        }
        if !self.reruns.is_empty() {
            obj.insert("reruns".into(), json!(self.reruns));
        }
        if self.settled {
            obj.insert("settled".into(), json!(true));
        }
        if !self.point_drafts.is_empty() {
            obj.insert("pointDrafts".into(), json!(self.point_drafts));
        }
        Value::Object(obj)
    }

    /// The public comparison, including calculated column folders as Electron's list does.
    pub(crate) fn public_json(&self) -> Value {
        let mut shown = self.to_json();
        if let Some(slots) = shown["slots"].as_array_mut() {
            for (slot, column) in slots.iter_mut().zip(&self.slots) {
                if let Some(folder) = &column.folder {
                    slot["folder"] = json!(folder);
                }
            }
        }
        shown
    }

    fn from_json(val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let compare_id = text_field(obj.get("compareId"), 80)?;
        let teammate_id = match obj.get("teammateId") {
            None | Some(Value::Null) => None,
            Some(v) => Some(text_field(Some(v), 200)?),
        };
        let prompt = text_field(obj.get("prompt"), MAX_PROMPT)?;
        let created_at = text_field(obj.get("createdAt"), 40)?;
        let raw_slots = obj.get("slots")?.as_array()?;
        let slots: Vec<CompareSlot> = raw_slots.iter().filter_map(CompareSlot::from_json).collect();
        if teammate_id.is_none() && slots.iter().any(|s| s.route.instructions.is_some()) {
            return None;
        }
        let unique_slots: HashSet<_> = slots.iter().map(|s| s.slot).collect();
        if !(MIN_COMPARE_SLOTS..=MAX_COMPARE_SLOTS).contains(&slots.len()) || unique_slots.len() != slots.len() {
            return None;
        }
        let changes = obj.get("changes").and_then(Value::as_bool) == Some(true);
        let changes_in = if changes {
            obj.get("changesIn").and_then(Value::as_str).and_then(ChangesIn::parse)
        } else {
            None
        };
        let blind = obj.get("blind").and_then(Value::as_bool) == Some(true);
        let kept = obj.get("kept").and_then(Value::as_object).and_then(|k| {
            let slot = k.get("slot").and_then(Value::as_str).and_then(CompareSlotId::parse)?;
            let at = text_field(k.get("at"), 40)?;
            if !slots.iter().any(|s| s.slot == slot) {
                return None;
            }
            let brought = k.get("brought").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && units(s) <= 500)
                    .take(MAX_BROUGHT)
                    .map(str::to_owned)
                    .collect()
            });
            Some(CompareKept { slot, at, brought })
        });
        let judge = obj.get("judge").and_then(Value::as_object).and_then(|j| {
            let route = j.get("route").and_then(CompareRoute::from_json)?;
            let mission_ids = string_list(j.get("missionIds"), 200, MAX_JUDGES);
            if mission_ids.is_empty() {
                return None;
            }
            let criteria = text_field(j.get("criteria"), MAX_JUDGE_CRITERIA);
            let panel: Vec<JudgePanelMember> = j
                .get("panel")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| {
                            let m_obj = m.as_object()?;
                            let r = m_obj.get("route").and_then(CompareRoute::from_json)?;
                            let id = text_field(m_obj.get("missionId"), 200)?;
                            Some(JudgePanelMember { route: r, mission_id: id })
                        })
                        .take(PANEL_JUDGES)
                        .collect()
                })
                .unwrap_or_default();
            let panel_mission_ids =
                string_list(j.get("panelMissionIds"), 200, MAX_JUDGES * PANEL_JUDGES);
            Some(CompareJudge {
                route,
                mission_ids,
                criteria,
                panel,
                panel_mission_ids,
            })
        });
        let base = obj
            .get("base")
            .and_then(Value::as_str)
            .filter(|s| is_commit_sha(s))
            .map(str::to_owned);
        let rerun_of = text_field(obj.get("rerunOf"), 80);
        let reruns = string_list(obj.get("reruns"), 80, MAX_RERUNS);
        let settled = obj.get("settled").and_then(Value::as_bool) == Some(true);
        let point_drafts = string_list(obj.get("pointDrafts"), 200, MAX_JUDGES);

        Some(Self {
            compare_id,
            teammate_id,
            prompt,
            created_at,
            slots,
            changes,
            changes_in,
            blind,
            kept,
            judge,
            base,
            rerun_of,
            reruns,
            settled,
            point_drafts,
        })
    }
}

/// A length as Electron measures it (a JavaScript string's length): UTF-16 units, not bytes.
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

fn text_field(val: Option<&Value>, max: usize) -> Option<String> {
    val.and_then(Value::as_str)
        .filter(|s| !s.is_empty() && units(s) <= max)
        .map(str::to_owned)
}

fn string_list(val: Option<&Value>, max_item_len: usize, max_items: usize) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut items: Vec<String> = arr
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty() && units(s) <= max_item_len)
        .map(str::to_owned)
        .collect();
    if items.len() > max_items {
        items.drain(0..items.len() - max_items);
    }
    items
}

pub fn is_commit_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// ---- Shared helpers (`shared/compare.ts`) --------------------------------------------------------------------------

pub fn compare_slot_key(teammate_id: Option<&str>, compare_id: &str, slot: CompareSlotId) -> String {
    format!("{}#{compare_id}/{}", teammate_id.unwrap_or("nobody"), slot.as_str())
}

pub fn compare_tree_id(compare_id: &str, slot: CompareSlotId) -> String {
    format!("{compare_id}-{}", slot.as_str())
}

pub fn changes_line(files: usize, added: Option<usize>, removed: Option<usize>) -> String {
    if files == 0 {
        return "no changes".into();
    }
    let noun = if files == 1 { "file" } else { "files" };
    match (added, removed) {
        (Some(a), Some(r)) => format!("+{a} \u{2212}{r} in {files} {noun}"),
        _ => format!("{files} {noun} changed"),
    }
}

pub fn compares_gone_with(compares: &[Compare], gone: &HashSet<String>) -> Vec<Compare> {
    compares
        .iter()
        .filter(|c| {
            let mut has_any = false;
            for slot in &c.slots {
                for id in slot.mission_ids.iter().chain(slot.retried.iter()) {
                    has_any = true;
                    if !gone.contains(id) {
                        return false;
                    }
                }
            }
            has_any
        })
        .cloned()
        .collect()
}

pub fn compare_membership(compares: &[Compare]) -> HashMap<String, (String, CompareSlotId)> {
    let mut by_mission = HashMap::new();
    for c in compares {
        for slot in &c.slots {
            for id in slot.retried.iter().chain(slot.mission_ids.iter()) {
                by_mission.insert(id.clone(), (c.compare_id.clone(), slot.slot));
            }
        }
    }
    by_mission
}

pub fn newest_judge_mission_ids(judge: Option<&CompareJudge>) -> Vec<String> {
    let Some(j) = judge else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(last) = j.mission_ids.last() {
        out.push(last.clone());
    }
    for m in &j.panel {
        out.push(m.mission_id.clone());
    }
    out
}

pub fn judge_mission_ids(compares: &[Compare]) -> HashSet<String> {
    let mut out = HashSet::new();
    for c in compares {
        if let Some(j) = &c.judge {
            out.extend(j.mission_ids.iter().cloned());
            out.extend(j.panel_mission_ids.iter().cloned());
        }
        out.extend(c.point_drafts.iter().cloned());
    }
    out
}

pub fn rerun_mission_ids(compares: &[Compare]) -> HashSet<String> {
    let mut out = HashSet::new();
    for c in compares.iter().filter(|c| c.rerun_of.is_some()) {
        for slot in &c.slots {
            out.extend(slot.mission_ids.iter().cloned());
            out.extend(slot.retried.iter().cloned());
        }
        if let Some(j) = &c.judge {
            out.extend(j.mission_ids.iter().cloned());
            out.extend(j.panel_mission_ids.iter().cloned());
        }
    }
    out
}

pub fn compare_needs_copy(_runtime: &str) -> bool {
    false
}

/// Special case (`shared/compare.ts:262`): Antigravity without CLI cannot answer in a comparison.
pub fn compare_refusal_of(runtime: &str, antigravity_cli: bool) -> Option<&'static str> {
    if runtime == "antigravity" && !antigravity_cli {
        return Some(
            "Through its app, Antigravity answers only in the folder it has open, so it cannot answer in a comparison. Install Antigravity CLI and it can.",
        );
    }
    None
}

pub fn has_column_instructions(compare: &Compare) -> bool {
    compare.slots.iter().any(|s| s.route.instructions.is_some())
}

/// Resolves the instructions a comparison column uses for a turn (`compare-instructions.ts:columnInstructions`).
/// `None` keeps the teammate's own standing instructions; `Some("")` removes them; `Some(text)` replaces them.
pub fn column_instructions(own: Option<&str>, slot: Option<&str>) -> String {
    match slot {
        None => own.unwrap_or("").trim().to_owned(),
        Some(s) => s.trim().to_owned(),
    }
}

/// shared/compare.ts:303–306. A model/effort chip does not name a Tune setup.
pub fn named_setup(route: &CompareRoute) -> Option<&str> {
    route.instructions.as_ref()?;
    let label = route.label.as_deref()?;
    let (_, angle) = label.rsplit_once(" · ")?;
    Some(angle.trim()).filter(|angle| !angle.is_empty())
}

pub fn setup_name(slot: &CompareSlot) -> String {
    let label = slot.route.label.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let angle = label.and_then(|label| label.rsplit_once(" · ")).map(|(_, angle)| angle);
    let label = match angle {
        Some("Current" | "How it works" | "What it knows") if slot.route.instructions.is_some() => angle,
        _ => label,
    };
    label.map(str::to_owned).unwrap_or_else(|| format!("Column {}", slot.slot.upper()))
}

pub fn compare_instructions_refusal(
    teammate_id: Option<&str>,
    routes: &[CompareRoute],
) -> Option<String> {
    if routes.iter().any(|route| route.instructions.as_deref().is_some_and(|text| {
        text.contains('\0') || text.trim().encode_utf16().count() > crate::interview::MAX_TEAMMATE_INSTRUCTIONS
    })) {
        return Some("Column instructions must be text of at most 4,000 characters, without a null character. Nothing was started.".into());
    }
    if teammate_id.is_none() && routes.iter().any(|r| r.instructions.is_some()) {
        return Some("Choose a teammate: column instructions replace that teammate’s own instructions. Nothing was started.".into());
    }
    None
}

/// Validate ordinary picker duplicates at launch, without treating explicit trial repeats as duplicate picks.
/// The store also reads historical records and separately validates each route's instruction payload.
pub fn compare_launch_refusal(teammate_id: Option<&str>, routes: &[CompareRoute]) -> Option<String> {
    if let Some(reason) = compare_instructions_refusal(teammate_id, routes) {
        return Some(reason);
    }
    let mut seen = HashSet::new();
    for route in routes {
        if route.instructions.is_none() && !seen.insert((&route.runtime, &route.model, &route.account)) {
            return Some("Pick different models, or give each column its own teammate instructions. Nothing was started.".into());
        }
    }
    None
}

pub fn compare_skill_refusal(routes: &[CompareRoute]) -> Option<String> {
    for route in routes {
        let Some(sk) = &route.skill else { continue };
        if !crate::skill_runtimes::takes_skills(Some(&route.runtime)) {
            return Some(format!(
                "A skill reaches only a {} teammate for now. Nothing was started.",
                crate::skill_runtimes::SKILL_RUNTIME_NAMES
            ));
        }
        if route.instructions.is_none() {
            return Some(
                "A skill goes with a tune’s column, beside its instructions. Nothing was started."
                    .into(),
            );
        }
        if crate::tune::validate_tune_skill(sk).is_none() {
            return Some(
                "A skill goes with a tune’s column, whole and valid. Nothing was started.".into(),
            );
        }
    }
    None
}

pub const RERUN_TIMES: [usize; 2] = [1, 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RerunStep {
    Answering,
    Checking,
    Judging,
}

impl RerunStep {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answering => "answering",
            Self::Checking => "checking",
            Self::Judging => "judging",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RerunProgress {
    pub origin_id: String,
    pub run: usize,
    pub of: usize,
    pub step: RerunStep,
    pub compare_id: Option<String>,
}

/// Why a comparison cannot be run again as it is, or `None` when it can (`shared/compare.ts:163`).
pub fn rerun_refusal_of(compare: &Compare) -> Option<&'static str> {
    if compare.rerun_of.is_some() {
        return Some("This is a run of another comparison. Run that one again instead.");
    }
    if compare.judge.is_none() {
        return Some("Ask a judge first: each run again is scored by the same judge, on the same points.");
    }
    if compare.blind && compare.kept.is_none() && !has_column_instructions(compare) {
        return Some("Keep one first: the names stay hidden until you do, and a benchmark shows them.");
    }
    if compare.slots.iter().any(|c| c.mission_ids.len() > 1) {
        return Some(
            "This comparison went on past its first question, so it cannot be run again as one task. Start a new comparison with the question you want to measure.",
        );
    }
    if compare.changes && compare.base.is_none() {
        return Some("A comparison that changes files can be run again only in a git project, from the commit it started on.");
    }
    None
}

pub fn blind_name(slot: CompareSlotId, setups: bool) -> String {
    format!("{} {}", if setups { "Setup" } else { "Model" }, slot.upper())
}

pub fn versus_label(names: &[&str]) -> String {
    names.join(" vs ")
}

/// Local leaderboard: `runtime:model` -> `(kept, compared)`.
pub fn compare_record(compares: &[Compare]) -> BTreeMap<String, (usize, usize)> {
    let mut record = BTreeMap::new();
    for c in compares {
        let Some(kept) = &c.kept else { continue };
        if has_column_instructions(c) {
            continue;
        }
        for col in &c.slots {
            if col.mission_ids.is_empty() {
                continue;
            }
            let key = format!("{}:{}", col.route.runtime, col.route.model);
            let entry = record.entry(key).or_insert((0, 0));
            entry.1 += 1;
            if col.slot == kept.slot {
                entry.0 += 1;
            }
        }
    }
    record
}

/// The last "keep Answer X" counts; undefined when negated or not in `slots`.
pub fn judge_pick_of(text: &str, slots: &[CompareSlotId]) -> Option<CompareSlotId> {
    // "would not want to keep", "wouldn’t keep": the words between, and the curly mark, still turn it down.
    let re = crate::invariants::regex(
        r"(?i)((?:\bnot|\bnever|n['’]t)(?:\s+(?:want|wish|choose|like|recommend|advise|be|able|inclined|to))*\s+)?\bkeep:?[\s*_]*answer\s+([a-c])\b",
    );
    let last = re.captures_iter(text).last()?;
    if last.get(1).is_some() {
        return None;
    }
    let letter = last.get(2)?.as_str();
    let slot = CompareSlotId::parse(letter)?;
    slots.contains(&slot).then_some(slot)
}

pub fn with_column_folders(mut compare: Compare, copy_root: &Path) -> Compare {
    if !compare.changes || compare.changes_in == Some(ChangesIn::Folder) || compare.kept.is_some() || compare.settled {
        return compare;
    }
    for col in &mut compare.slots {
        col.folder = Some(
            copy_root
                .join(compare_tree_id(&compare.compare_id, col.slot))
                .to_string_lossy()
                .into_owned(),
        );
    }
    compare
}

pub fn shuffled_columns<T: Clone>(items: &[T], mut rand_below: impl FnMut(usize) -> usize) -> Vec<T> {
    let mut out = items.to_vec();
    for i in (1..out.len()).rev() {
        let j = rand_below(i + 1) % (i + 1);
        out.swap(i, j);
    }
    out
}

// ---- Store (`main/compare-store.ts`) --------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct CreateCompareInput {
    pub teammate_id: Option<String>,
    pub prompt: String,
    pub routes: Vec<CompareRoute>,
    pub changes: bool,
    pub changes_in: Option<ChangesIn>,
    pub blind: bool,
    pub base: Option<String>,
    pub rerun_of: Option<String>,
}

#[derive(Clone)]
pub struct CompareStore {
    root_dir: PathBuf,
    copy_root: Option<PathBuf>,
    profile: Option<Store>,
}

/// The worker's operation gate is distinct from the brief index write
/// gate below. It includes Stop, all copy/engine work and its receipt,
/// and is shared across browser and desktop windows in this profile.
pub struct CompareOperation {
    gate:crate::shared_write::Locked,
    pending:HashMap<String,String>,
    store:Store,
    id:String,
}
pub const UNKNOWN_COMPARISON: &str = "Send not confirmed. Check the comparison's conversations before sending again.";
pub const NEVER_STARTED: &str = "The earlier ask never started. Ask again if you still want it.";
/// v2 markers grant one admission under a separate, stable OS lock.
/// The engine must consume this permission before doing anything that could
/// admit a run. A recovering window can revoke a never-used permission
/// while holding the same lock, so no delayed engine request can start
/// after it. Wall time and a missing ledger are not authority on their own.
const ADMISSION_PREFIX:&str="compare_send_v2_";
pub(crate) fn comparison_marker(marker:&str)->bool{marker.starts_with(ADMISSION_PREFIX)}
fn marker_compare(marker:&str)->Option<&str>{
    let (id,nonce)=marker.strip_prefix(ADMISSION_PREFIX)?.rsplit_once('_')?;
    (valid_compare_id(id)&&!nonce.is_empty()&&nonce.bytes().all(|b|b.is_ascii_hexdigit())).then_some(id)
}
fn valid_compare_id(id:&str)->bool{
    id.strip_prefix("cmp_").is_some_and(|s|(1..=40).contains(&s.len())&&s.bytes().all(|b|b.is_ascii_alphanumeric()))
}
#[derive(Clone,Debug,PartialEq,Eq)]
enum AdmissionState{Permitted,Entered,Refused,Started(String)}
struct AdmissionGate{file:crate::shared_write::Locked,states:HashMap<String,AdmissionState>}
impl AdmissionGate{
    fn open(store:&Store,id:&str)->Result<Self,String>{
        if !valid_compare_id(id){return Err(UNKNOWN_COMPARISON.into());}
        let mut file=crate::shared_write::try_lock_at(store,&store.root().join(OPERATIONS),&format!("admit-{id}"))
            .map_err(|_|UNKNOWN_COMPARISON)?;
        let mut text=String::new();
        file.seek(SeekFrom::Start(0)).and_then(|_|(&mut *file).take(16_385).read_to_string(&mut text)).map_err(|_|UNKNOWN_COMPARISON)?;
        if text.len()>16_384||(!text.is_empty()&&!text.ends_with('\n')){return Err(UNKNOWN_COMPARISON.into());}
        let mut states=HashMap::new();
        for line in text.lines(){
            let words=line.split(' ').collect::<Vec<_>>();
            let (marker,state)=match words.as_slice(){
                ["permit",marker]=>(*marker,AdmissionState::Permitted),
                ["entered",marker]=>(*marker,AdmissionState::Entered),
                ["refused",marker]=>(*marker,AdmissionState::Refused),
                ["started",marker,mission] if crate::ledger::safe_id(mission)=>(*marker,AdmissionState::Started((*mission).to_owned())),
                _=>return Err(UNKNOWN_COMPARISON.into()),
            };
            if marker_compare(marker)!=Some(id)||states.insert(marker.to_owned(),state).is_some(){return Err(UNKNOWN_COMPARISON.into());}
        }
        Ok(Self{file,states})
    }
    fn save(&mut self)->Result<(),String>{
        let mut markers=self.states.iter().collect::<Vec<_>>();markers.sort_by_key(|(marker,_)|*marker);
        let mut text=String::new();
        for (marker,state) in markers{
            use std::fmt::Write as _;
            match state{
                AdmissionState::Permitted=>writeln!(&mut text,"permit {marker}"),
                AdmissionState::Entered=>writeln!(&mut text,"entered {marker}"),
                AdmissionState::Refused=>writeln!(&mut text,"refused {marker}"),
                AdmissionState::Started(mission)=>writeln!(&mut text,"started {marker} {mission}"),
            }.map_err(|_|UNKNOWN_COMPARISON)?;
        }
        if text.len()>16_384{return Err(UNKNOWN_COMPARISON.into());}
        self.file.seek(SeekFrom::Start(0)).and_then(|_|self.file.write_all(text.as_bytes()))
            .and_then(|_|self.file.set_len(text.len() as u64)).and_then(|_|self.file.sync_all()).map_err(|_|UNKNOWN_COMPARISON.into())
    }
    fn set(&mut self,marker:&str,state:AdmissionState)->Result<(),String>{
        self.states.insert(marker.to_owned(),state);self.save()
    }
    fn revoke(&mut self,marker:&str)->Result<(),String>{
        if self.states.remove(marker).is_some(){self.save()?;}Ok(())
    }
}
/// Called by the real engine admission (including in-process mode).
/// Before doing anything that could create a run, persist entered and hold
/// the OS lock all the way through admission. A crash leaves entered, NOT
/// an authorization; the absence of a ledger may be due to later deletion.
pub(crate) fn with_marked_admission(store:&Store,marker:&str,send:impl FnOnce()->Result<crate::engine::Started,String>)->Result<crate::engine::Started,String>{
    let id=marker_compare(marker).ok_or(UNKNOWN_COMPARISON)?;
    let mut gate=AdmissionGate::open(store,id)?;
    if gate.states.get(marker)!=Some(&AdmissionState::Permitted){return Err(UNKNOWN_COMPARISON.into());}
    gate.set(marker,AdmissionState::Entered)?;
    let answer=send();
    match &answer{
        Ok(started)=>{
            let mission=started.turn.as_deref().filter(|id|crate::ledger::safe_id(id)).ok_or(UNKNOWN_COMPARISON)?;
            gate.set(marker,AdmissionState::Started(mission.to_owned()))?;
        }
        Err(why) if why!=UNKNOWN_COMPARISON&&!crate::desk_actions::unknown(why)=>gate.set(marker,AdmissionState::Refused)?,
        Err(_)=>{},
    }
    answer
}
// The mounted fake engine uses the same durable guard as InProcess::send;
// a lost reply after admission must not leave an unused permit in tests.
#[cfg(any(test, feature="test-hooks"))]
pub fn test_marked_admission(store:&Store, marker:&str,
    send:impl FnOnce()->Result<crate::engine::Started,String>)->Result<crate::engine::Started,String>{
    with_marked_admission(store,marker,send)
}
enum Settled { Found, FoundElsewhere, FoundMissing, NeverStarted }

/// A pending send marker lives in its own stable operation-lock inode.
/// Append and fsync before the non-idempotent call. An unknown result,
/// missing receipt or killed worker leaves the marker. Truncation is
/// permitted only once every recorded operation has a definite result.
impl CompareOperation {
    fn opened(mut gate:crate::shared_write::Locked,store:&Store,id:&str)->Result<Self,String>{
        let mut text=String::new();
        gate.seek(SeekFrom::Start(0)).map_err(|_|UNKNOWN_COMPARISON)?;
        (&mut *gate).take(16_385).read_to_string(&mut text).map_err(|_|UNKNOWN_COMPARISON)?;
        let mut pending=HashMap::new();
        if text.len()>16_384{return Err(UNKNOWN_COMPARISON.into());}
        // A line cut short by a crash says nothing: a send waits for its whole line to be on disk, and a "done" that
        // was not written leaves its "begin" pending.
        let whole=text.rfind('\n').map_or(0,|at|at+1);
        if whole<text.len(){
            let torn=&text[whole..];
            if !["begin ","done "].iter().any(|word|word.starts_with(torn)||torn.starts_with(word)){return Err(UNKNOWN_COMPARISON.into());}
            gate.set_len(whole as u64).and_then(|()|gate.sync_all()).map_err(|_|UNKNOWN_COMPARISON)?;
            text.truncate(whole);
        }
        for line in text.lines(){
            let words:Vec<&str>=line.split(' ').collect();
            match words.as_slice(){
                ["begin",key,marker] if Self::key_ok(key)&&crate::ledger::safe_id(marker)&&marker.starts_with("compare_send_")=>{
                    if pending.insert((*key).to_owned(),(*marker).to_owned()).is_some(){return Err(UNKNOWN_COMPARISON.into());}
                }
                ["done",key] if Self::key_ok(key)&&pending.remove(*key).is_some()=>{},
                _=>return Err(UNKNOWN_COMPARISON.into()),
            }
        }
        Ok(Self{gate,pending,store:store.clone(),id:id.to_owned()})
    }
    fn key_ok(key:&str)->bool{
        !key.is_empty()&&key.len()<=80&&key.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')
    }
    fn mark(&mut self,event:&str,key:&str,marker:Option<&str>)->Result<(),String>{
        self.gate.seek(SeekFrom::End(0)).map_err(|_|UNKNOWN_COMPARISON)?;
        if let Some(marker)=marker{writeln!(self.gate,"{event} {key} {marker}")}
        else{writeln!(self.gate,"{event} {key}")}.map_err(|_|UNKNOWN_COMPARISON)?;
        self.gate.sync_all().map_err(|_|UNKNOWN_COMPARISON.into())
    }
    /// Never start a command until its marker is on disk.
    pub fn begin_send(&mut self,key:&str)->Result<String,String>{
        if !Self::key_ok(key)||self.pending.contains_key(key){return Err(UNKNOWN_COMPARISON.into());}
        let marker=format!("{ADMISSION_PREFIX}{}_{:x}",self.id,crate::invariants::unique_nanos());
        // The operation journal precedes authorization; a worker killed
        // before authorization was saved cannot have sent the request.
        self.mark("begin",key,Some(&marker))?;
        self.pending.insert(key.to_owned(),marker.clone());
        let mut admission=AdmissionGate::open(&self.store,&self.id)?;
        admission.set(&marker,AdmissionState::Permitted)?;
        Ok(marker)
    }
    /// Only after a known reply and its compare receipt have been written.
    pub fn finish_send(&mut self,key:&str)->Result<(),String>{
        let marker=self.pending.get(key).ok_or(UNKNOWN_COMPARISON)?;
        if comparison_marker(marker){
            if marker_compare(marker)!=Some(&self.id){return Err(UNKNOWN_COMPARISON.into());}
            AdmissionGate::open(&self.store,&self.id)?.revoke(marker)?;
        }
        self.mark("done",key,None)?;
        self.pending.remove(key);
        if self.pending.is_empty(){
            self.gate.set_len(0).map_err(|_|UNKNOWN_COMPARISON)?;
            self.gate.sync_all().map_err(|_|UNKNOWN_COMPARISON)?;
        }
        Ok(())
    }
    pub fn has_uncertain(&self)->bool{!self.pending.is_empty()}

    /// Reopen only on what the ledgers say, never a guessed missing process. An exact column receipt repairs a lost
    /// reply and a lost index write. A judge's or a draft's run is not put in the comparison (its criteria and panel
    /// are not known here): it is only known to have started. A new marker
    /// can prove no admission under its engine's gate; legacy unknown marks
    /// cannot acquire that proof and remain held, with no automatic retry.
    fn reconcile(&mut self,store:&Store,id:&str)->Result<Option<Settled>,String>{
        if self.pending.is_empty(){return Ok(None);}
        let mut settled=None;
        let pending=self.pending.clone();
        let comparisons=CompareStore::from_store(store)?;
        // A benchmark child is not an ordinary comparison mutation. Its
        // own v2 column admission can be repaired only when the durable
        // parent still names this exact child.
        let measurement=comparisons.get(id)?.filter(|row|row.rerun_of.is_some());
        if let Some(child)=&measurement {
            let parent=comparisons.get(child.rerun_of.as_deref().unwrap())?.ok_or(UNKNOWN_COMPARISON)?;
            if child.settled||child.kept.is_some()||parent.rerun_of.is_some()||!parent.reruns.iter().any(|r|r==id){
                return Err(UNKNOWN_COMPARISON.into());
            }
        }
        for (key,marker) in pending {
            let column=key.split_once('-').filter(|(kind,_)|matches!(*kind,"start"|"ask"|"retry"|"add"))
                .and_then(|(kind,slot)|Some((kind,CompareSlotId::parse(slot)?)));
            // If the engine is still admitting, even a long-held or
            // clock-shifted request stays unknown. Revoke while holding the
            // same gate; a delayed request can no longer enter afterward.
            let mut admission=if comparison_marker(&marker){
                if marker_compare(&marker)!=Some(id){return Err(UNKNOWN_COMPARISON.into());}
                Some(AdmissionGate::open(store,id)?)
            }else{None};
            let state=admission.as_ref().and_then(|gate|gate.states.get(&marker)).cloned();
            let never_entered=matches!(state,Some(AdmissionState::Permitted|AdmissionState::Refused));
            let exact=exact_sent_mission(store,&marker,never_entered,false);
            // A rubric draft is a read-only run, but its whole wait owns
            // the comparison. If a window closes mid-draft, the durable
            // marker must not allow another window to Keep or ask while
            // the owner is still running that exact mission.
            if key=="draft"{
                let known=match (&state,&exact){
                    (Some(AdmissionState::Started(mission)),_)=>Some(mission.as_str()),
                    (_,Ok(Some((mission,_))))=>Some(mission.as_str()),
                    _=>None,
                };
                if let Some(mission)=known{
                    if draft_mission_live(mission)?{return Err(OPERATION_BUSY.into());}
                }
            }
            if measurement.is_some() {
                // A judge's aggregate result cannot be inferred: an
                // admitted but unrecorded run is not authority to delete
                // the child's copies. Missing/trashed started history also
                // stays held. Only a known never-entered permission clears.
                let exact_column=comparison_marker(&marker)&&column.is_some_and(|(kind,_)|matches!(kind,"start"|"retry"));
                let known_exact=match (&state,&exact){
                    (Some(AdmissionState::Started(recorded)),Ok(Some((mission,true))))=>recorded==mission,
                    (_,Ok(Some((_,true))))=>true,
                    _=>false,
                };
                let positive=matches!(state,Some(AdmissionState::Started(_)))||matches!(&exact,Ok(Some(_)));
                if positive&&!(exact_column&&known_exact){return Err(UNKNOWN_COMPARISON.into());}
            }
            // A durable Started answer is positive admission evidence even
            // if the person later erased or trashed its ledger. Do NOT put
            // a missing history back in a comparison by guessing.
            if let Some(AdmissionState::Started(mission))=&state{
                if !matches!(&exact,Ok(Some((id,true))) if id==mission){
                    drop(admission);
                    self.finish_send(&key)?;
                    if !matches!(settled,Some(Settled::Found)){settled=Some(Settled::FoundMissing);}
                    continue;
                }
            }
            let exact=exact?;
            let Some((mission,live))=exact else{
                if !never_entered{continue;}
                // A permission that never entered, or a durable refusal,
                // is all that can prove the ask never started. Revoke it
                // while locked before showing that another press is safe.
                if let Some(gate)=admission.as_mut(){gate.revoke(&marker)?;}
                drop(admission);
                if let Some((_,slot))=column{let _=comparisons.refuse(id,slot,NEVER_STARTED);}
                self.finish_send(&key)?;
                if settled.is_none(){settled=Some(Settled::NeverStarted);}
                continue;
            };
            if let Some(gate)=admission.as_mut(){gate.revoke(&marker)?;}
            drop(admission);
            if !live{
                self.finish_send(&key)?;
                if !matches!(settled,Some(Settled::Found)){settled=Some(Settled::FoundMissing);}
                continue;
            }
            let Some((kind,slot))=column else{
                self.finish_send(&key)?;
                if !matches!(settled,Some(Settled::Found)){settled=Some(Settled::FoundElsewhere);}
                continue;
            };
            let cmp=comparisons.get(id)?.ok_or(UNKNOWN_COMPARISON)?;
            if cmp.kept.is_some() || cmp.rerun_of.is_some() && measurement.as_ref().is_none_or(|child|child.rerun_of!=cmp.rerun_of){
                return Err(UNKNOWN_COMPARISON.into());
            }
            let col=cmp.slots.iter().find(|c|c.slot==slot).ok_or(UNKNOWN_COMPARISON)?;
            if !col.mission_ids.contains(&mission){
                if kind=="retry"{comparisons.retry(id,slot,&mission)?;}
                else{comparisons.add_turn(id,slot,&mission)?;}
            }
            self.finish_send(&key)?;
            settled=Some(Settled::Found);
        }
        if self.pending.is_empty(){Ok(settled)}else{Err(UNKNOWN_COMPARISON.into())}
    }
}
fn draft_mission_live(mission:&str)->Result<bool,String>{
    #[cfg(test)]
    if let Some(answer)=DRAFT_LIVE_FOR_TEST.with(|hook|hook.borrow().as_ref().map(|f|f(mission))){
        return answer.map_err(|_|UNKNOWN_COMPARISON.into());
    }
    crate::engine_api::api().running_missions_now().map(|ids|ids.iter().any(|id|id==mission))
        .map_err(|_|UNKNOWN_COMPARISON.into())
}
#[cfg(test)]
thread_local!{static DRAFT_LIVE_FOR_TEST:std::cell::RefCell<Option<Box<dyn Fn(&str)->Result<bool,String>>>>=std::cell::RefCell::new(None);}

/// `past_damage`: a record that cannot be read is passed over, for the person's own word only. Sending stays closed on it.
fn exact_sent_mission(store:&Store,marker:&str,never_entered:bool,past_damage:bool)->Result<Option<(String,bool)>,String>{
    let mut found:Option<(String,bool)>=None;
    let dir=store.ledger_dir().map_err(|_|UNKNOWN_COMPARISON)?;
    for (folder,live) in [(dir.clone(),true),(dir.join(".trash"),false)]{
        let entries=match std::fs::read_dir(&folder){
            Ok(entries)=>entries,
            Err(error) if (!live||never_entered)&&error.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(_)=>return Err(UNKNOWN_COMPARISON.into()),
        };
        let carries=|entry:std::io::Result<fs::DirEntry>|->Result<Option<(String,bool)>,String>{
            let entry=entry.map_err(|_|UNKNOWN_COMPARISON)?;
            let path=entry.path();
            if path.extension().is_none_or(|e|e!="jsonl"){return Ok(None);}
            if !entry.file_type().map_err(|_|UNKNOWN_COMPARISON)?.is_file(){return Err(UNKNOWN_COMPARISON.into());}
            let id=path.file_stem().and_then(|s|s.to_str()).filter(|s|crate::ledger::safe_id(s)).ok_or(UNKNOWN_COMPARISON)?;
            use std::io::BufRead;
            let file=fs::File::open(&path).map_err(|_|UNKNOWN_COMPARISON)?;
            let mut first=Vec::new();
            std::io::BufReader::new(file).take(crate::ledger::MAX_RECORD_BYTES as u64+2)
                .read_until(b'\n',&mut first).map_err(|_|UNKNOWN_COMPARISON)?;
            if first.last()!=Some(&b'\n')||first.len()>crate::ledger::MAX_RECORD_BYTES+1{return Err(UNKNOWN_COMPARISON.into());}
            let row:Value=serde_json::from_slice(&first).map_err(|_|UNKNOWN_COMPARISON)?;
            if row["recordType"]!="mission.created"||row["metadata"]["missionId"]!=id{return Err(UNKNOWN_COMPARISON.into());}
            let metadata=&row["metadata"];
            if metadata.get("windowSendId").is_some_and(|m|!m.is_null()&&!m.is_string()){return Err(UNKNOWN_COMPARISON.into());}
            Ok((metadata["windowSendId"]==marker).then(||(id.to_owned(),live)))
        };
        for entry in entries{
            match carries(entry){
                Ok(None)=>{},
                Ok(Some(_)) if found.is_some()=>return Err(UNKNOWN_COMPARISON.into()),
                Ok(hit)=>found=hit,
                Err(_) if past_damage=>{},
                Err(why)=>return Err(why),
            }
        }
    }
    Ok(found)
}

const OPERATIONS: &str = "compare-operations";
pub const OPERATION_BUSY: &str = "This comparison is busy with another request. Try again when it has finished.";

pub fn begin_operation(store:&Store,id:&str)->Result<CompareOperation,String> {
    if !valid_compare_id(id){
        return Err("That comparison is no longer here.".into());
    }
    let dir=store.root().join(OPERATIONS);
    let gate=crate::shared_write::try_lock_at(store,&dir,id).map_err(|_|OPERATION_BUSY.to_owned())?;
    let mut operation=CompareOperation::opened(gate,store,id)?;
    // The press that found the earlier admission is not another send.
    // Return to the refreshed comparison before allowing a deliberate retry.
    match operation.reconcile(store,id)?{
        None=>Ok(operation),
        Some(Settled::Found)=>Err("The earlier send was found in this comparison. Open it again before sending.".into()),
        Some(Settled::FoundElsewhere)=>Err("The model asked earlier did start; its answer is in its own conversation. Ask again if you still want one.".into()),
        Some(Settled::FoundMissing)=>Err("The earlier ask did start, but its history is no longer available here. Ask again only if you want a new answer.".into()),
        Some(Settled::NeverStarted)=>Err(NEVER_STARTED.into()),
    }
}


/// Only a person's deliberate acknowledgement may reopen a historic or
/// interrupted unknown operation with no exact ledger receipt. This is not
/// evidence it never started, does not send anything, and never runs from
/// a timer or a read. A current engine admission remains protected.
pub const ACKNOWLEDGED_UNKNOWN:&str="The earlier ask may already have been sent. No ask was sent again. The comparison is open.";
pub fn acknowledge_unknown(store:&Store,id:&str)->Result<Compare,String>{
    if !valid_compare_id(id){return Err("That comparison is no longer here.".into());}
    let comparisons=CompareStore::from_store(store)?;
    comparisons.get(id)?.ok_or(UNKNOWN_COMPARISON)?;
    let gate=crate::shared_write::try_lock_at(store,&store.root().join(OPERATIONS),id).map_err(|_|OPERATION_BUSY.to_owned())?;
    let mut operation=CompareOperation::opened(gate,store,id)?;
    // Known outcomes always go through the same repair first.
    match operation.reconcile(store,id){
        Ok(_)=>return comparisons.get(id)?.ok_or_else(||UNKNOWN_COMPARISON.into()),
        Err(why) if why==UNKNOWN_COMPARISON=>{},
        Err(why)=>return Err(why),
    }
    #[cfg(test)]
    ON_ACK_RECONCILED.with(|hook|{if let Some(hook)=hook.borrow_mut().take(){hook();}});
    let pending=operation.pending.clone();
    // Establish every pending item is truly unresolved before dropping any.
    // Even the person's choice cannot interrupt a live gated engine call.
    let mut admission=AdmissionGate::open(store,id)?;
    for marker in pending.values(){
        if matches!(admission.states.get(marker),Some(AdmissionState::Started(_))){
            return Err(UNKNOWN_COMPARISON.into());
        }
        // One damaged record, even of another conversation, would keep it closed for good.
        if exact_sent_mission(store,marker,true,true)?.is_some(){
            return Err(UNKNOWN_COMPARISON.into());
        }
    }
    // Keep the preflight gate through ALL revocations. If a delayed
    // request arrives between this scan and journal completion, its
    // permission is already gone.
    for marker in pending.values(){admission.revoke(marker)?;}
    drop(admission);
    #[cfg(test)]
    ON_ACK_REVOKED.with(|hook|{if let Some(hook)=hook.borrow_mut().take(){hook();}});
    for key in pending.keys(){operation.finish_send(key)?;}
    comparisons.get(id)?.ok_or_else(||UNKNOWN_COMPARISON.into())
}

#[cfg(test)]
thread_local!{
    static ON_ACK_RECONCILED:std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None);
    static ON_ACK_REVOKED:std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None);
}

/// The exact words of a column's last admitted turn, from this profile.
pub fn recorded_question(store:&Store,id:&str)->Result<String,String>{
    crate::desk_actions::recorded(store,id).ok().and_then(|row|row["prompt"].as_str().map(str::to_owned))
        .filter(|prompt|!prompt.trim().is_empty()).ok_or_else(||"Its last ask could not be read, so it cannot be tried again.".into())
}

/// The receipt has already been admitted by the engine, even if its comparison is now gone.
pub fn admitted_receipt_problem(mission_id: &str) -> String {
    format!("Conversation {mission_id} started, but Locust could not record it in the comparison.")
}

fn record_turn_error(mission_id: &str, why: String) -> String {
    // Preserve the store's established validation errors for callers which did not admit a turn.
    // Actual admission callers use admitted_receipt_problem even for a vanished column.
    if matches!(why.as_str(), "That comparison has no such column." | "That comparison is no longer here.") {
        why
    } else {
        admitted_receipt_problem(mission_id)
    }
}

impl CompareStore {
    pub fn new(root_dir: PathBuf, copy_root: Option<PathBuf>) -> Result<Self, String> {
        if !root_dir.is_absolute() {
            return Err("Compare store directory is invalid".into());
        }
        Ok(Self { root_dir, copy_root, profile:None })
    }

    pub fn from_store(store: &Store) -> Result<Self, String> {
        let root_dir = store.root().to_path_buf();
        let copy_root = crate::compare_copies::compare_root(store);
        let mut own=Self::new(root_dir, Some(copy_root))?;
        own.profile=Some(store.clone());
        Ok(own)
    }

    /// Startup recovery owns the same gate as a press, but repairing a known
    /// receipt is not a second press or send. Re-read the row under that gate.
    pub fn recovery_operation(&self,id:&str)->Result<(CompareOperation,Compare,bool),String>{
        let store=self.profile.as_ref().ok_or(UNKNOWN_COMPARISON)?;
        if !valid_compare_id(id){return Err(UNKNOWN_COMPARISON.into());}
        let gate=crate::shared_write::try_lock_at(store,&store.root().join(OPERATIONS),id)
            .map_err(|_|OPERATION_BUSY.to_owned())?;
        let mut operation=CompareOperation::opened(gate,store,id)?;
        operation.reconcile(store,id)?;
        let child=self.get(id)?.ok_or(UNKNOWN_COMPARISON)?;
        let parent=self.get(child.rerun_of.as_deref().ok_or(UNKNOWN_COMPARISON)?)?.ok_or(UNKNOWN_COMPARISON)?;
        if child.settled||child.kept.is_some()||parent.rerun_of.is_some(){return Err(UNKNOWN_COMPARISON.into());}
        let linked=parent.reruns.iter().any(|r|r==id);
        Ok((operation,child,linked))
    }

    fn index_write(&self)->Result<Option<crate::shared_write::Locked>,String>{
        self.profile.as_ref().map(|store|crate::shared_write::lock(store,"compares-write")).transpose()
    }

    /// Reserve the ID and operation before the row can be read in another
    /// window or by a paired browser. No visible row exists without its gate.
    pub fn create_guarded(&self,input:CreateCompareInput)->Result<(Compare,CompareOperation),String>{
        let store=self.profile.as_ref().ok_or("No Locust profile for the comparison.")?;
        let id=new_compare_id();
        let gate=begin_operation(store,&id)?;
        let row=self.create_at(input,id)?;
        Ok((row,gate))
    }


    fn file_path(&self) -> PathBuf {
        self.root_dir.join("compares.json")
    }

    fn shown(&self, compare: Compare) -> Compare {
        match &self.copy_root {
            Some(root) => with_column_folders(compare, root),
            None => compare,
        }
    }

    fn read_all(&self) -> Result<Vec<Compare>, String> {
        let path = self.file_path();
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(UNREADABLE.into()),
        };
        if raw.len() > MAX_FILE_BYTES {
            return Err(UNREADABLE.into());
        }
        parsed_compare_file(&raw)
    }

    fn write_all(&self, compares: &[Compare]) -> Result<(), String> {
        fs::create_dir_all(&self.root_dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.root_dir, fs::Permissions::from_mode(0o700));
        }
        let body = json!({
            "schemaVersion": SCHEMA_VERSION,
            "compares": compares.iter().map(Compare::to_json).collect::<Vec<_>>(),
        });
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?
        );
        if text.len() > MAX_FILE_BYTES {
            return Err("The comparisons file would be too large to open again, so nothing was changed.".into());
        }
        let path = self.file_path();
        let tmp = self.root_dir.join(format!(
            "compares.json.{}.{}.tmp",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            }
            file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        Ok(())
    }

    fn change<F>(&self, compare_id: &str, edit: F) -> Result<Compare, String>
    where
        F: FnOnce(Compare) -> Result<Compare, String>,
    {
        let _profile_write = self.index_write()?;
        let writes = crate::invariants::gate(&COMPARE_WRITES);
        let mut compares = self.read_all()?;
        let pos = compares
            .iter()
            .position(|c| c.compare_id == compare_id)
            .ok_or_else(|| "That comparison is no longer here.".to_string())?;
        let updated = edit(compares[pos].clone())?;
        compares[pos] = updated.clone();
        self.write_all(&compares)?;
        drop(writes);
        Ok(self.shown(updated))
    }

    pub fn list(&self) -> Result<Vec<Compare>, String> {
        Ok(self.read_all()?.into_iter().map(|c| self.shown(c)).collect())
    }

    pub fn get(&self, compare_id: &str) -> Result<Option<Compare>, String> {
        Ok(self
            .read_all()?
            .into_iter()
            .find(|c| c.compare_id == compare_id)
            .map(|c| self.shown(c)))
    }

    pub fn create(&self, input: CreateCompareInput) -> Result<Compare, String> {
        self.create_at(input,new_compare_id())
    }

    fn create_at(&self,input:CreateCompareInput,compare_id:String)->Result<Compare,String>{
        let prompt = input.prompt.trim().to_owned();
        if let Some(msg) = compare_instructions_refusal(input.teammate_id.as_deref(), &input.routes) {
            return Err(msg);
        }
        if let Some(msg) = compare_skill_refusal(&input.routes) {
            return Err(msg);
        }
        if prompt.is_empty() || units(&prompt) > MAX_PROMPT {
            return Err("There is nothing to compare.".into());
        }
        if !(MIN_COMPARE_SLOTS..=MAX_COMPARE_SLOTS).contains(&input.routes.len()) {
            return Err(format!(
                "A comparison is {MIN_COMPARE_SLOTS} or {MAX_COMPARE_SLOTS} models."
            ));
        }
        let _profile_write = self.index_write()?;
        let writes = crate::invariants::gate(&COMPARE_WRITES);
        let mut compares = self.read_all()?;
        let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let slots = input
            .routes
            .into_iter()
            .enumerate()
            .map(|(i, mut route)| {
                // Special case (compare-store.ts:313): `mode: 'auto'` only when `input.changes === true`.
                if !(route.mode.as_deref() == Some("auto") && input.changes) {
                    route.mode = None;
                }
                route.label = route.label.map(|l| utf16_prefix(&l, 120));
                route.why = route.why.and_then(|w| {
                    let t = w.trim();
                    (!t.is_empty()).then(|| utf16_prefix(t, 400))
                });
                CompareSlot {
                    slot: COMPARE_SLOTS[i],
                    route,
                    mission_ids: Vec::new(),
                    refused: None,
                    retried: Vec::new(),
                    folder: None,
                }
            })
            .collect();
        let compare = Compare {
            compare_id,
            teammate_id: input.teammate_id,
            prompt,
            created_at,
            slots,
            changes: input.changes,
            changes_in: if input.changes { input.changes_in } else { None },
            blind: input.blind,
            kept: None,
            judge: None,
            base: input.base.filter(|b| is_commit_sha(b)),
            rerun_of: input.rerun_of,
            reruns: Vec::new(),
            settled: false,
            point_drafts: Vec::new(),
        };
        // Room is made from what is finished with, oldest first. Never the one being run again, nor changes nobody has
        // kept or discarded yet: those are somebody's only copy of them.
        while compares.len() >= MAX_COMPARES {
            let origin = compare.rerun_of.as_deref();
            let free = |c: &Compare| Some(c.compare_id.as_str()) != origin && (origin.is_none() || c.rerun_of.as_deref() != origin);
            let over = |c: &Compare| c.settled || c.kept.is_some();
            let going = compares.iter().position(|c| free(c) && over(c) && c.rerun_of.is_some())
                .or_else(|| compares.iter().position(|c| free(c) && over(c)))
                .or_else(|| compares.iter().position(|c| free(c) && !c.changes))
                .ok_or("Locust keeps 200 comparisons, and all of them still have changes waiting. Keep or discard some first.")?;
            compares.remove(going);
        }
        compares.push(compare.clone());
        self.write_all(&compares)?;
        #[cfg(test)]
        ON_COMPARE_VISIBLE.with(|hook|{if let Some(hook)=hook.borrow_mut().take(){hook(&compare);}});
        drop(writes);
        Ok(self.shown(compare))
    }

    pub fn add_turn(&self, compare_id: &str, slot: CompareSlotId, mission_id: &str) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            let col = c
                .slots
                .iter_mut()
                .find(|s| s.slot == slot)
                .ok_or_else(|| "That comparison has no such column.".to_string())?;
            // It started, so an earlier refusal is no longer how this column stands.
            col.refused = None;
            col.mission_ids.push(mission_id.to_owned());
            if col.mission_ids.len() > MAX_TURNS_PER_SLOT {
                col.mission_ids.drain(0..col.mission_ids.len() - MAX_TURNS_PER_SLOT);
            }
            Ok(c)
        }).map_err(|why| record_turn_error(mission_id, why))
    }

    pub fn retry(&self, compare_id: &str, slot: CompareSlotId, mission_id: &str) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            let col = c
                .slots
                .iter_mut()
                .find(|s| s.slot == slot)
                .ok_or_else(|| "That comparison has no such column.".to_string())?;
            col.refused = None;
            if let Some(replaced) = col.mission_ids.pop() {
                col.retried.push(replaced);
                if col.retried.len() > MAX_RETRIED_PER_SLOT {
                    col.retried.drain(0..col.retried.len() - MAX_RETRIED_PER_SLOT);
                }
            }
            col.mission_ids.push(mission_id.to_owned());
            Ok(c)
        }).map_err(|why| record_turn_error(mission_id, why))
    }

    pub fn refuse(&self, compare_id: &str, slot: CompareSlotId, why: &str) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            let col = c
                .slots
                .iter_mut()
                .find(|s| s.slot == slot)
                .ok_or_else(|| "That comparison has no such column.".to_string())?;
            col.refused = Some(utf16_prefix(why, 1_000));
            Ok(c)
        })
    }

    pub fn keep(
        &self,
        compare_id: &str,
        slot: CompareSlotId,
        brought: Option<Vec<String>>,
    ) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            let col = c
                .slots
                .iter()
                .find(|s| s.slot == slot)
                .ok_or_else(|| "That column has nothing to keep yet.".to_string())?;
            if col.mission_ids.is_empty() {
                return Err("That column has nothing to keep yet.".into());
            }
            c.kept = Some(CompareKept {
                slot,
                at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
                brought: brought.map(|b| b.into_iter().take(MAX_BROUGHT).collect()),
            });
            Ok(c)
        })
    }

    pub fn add_column(&self, compare_id: &str, mut route: CompareRoute) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            if c.slots.len() >= MAX_COMPARE_SLOTS {
                return Err(format!("A comparison is at most {MAX_COMPARE_SLOTS} models."));
            }
            if c.slots.iter().any(|col| {
                col.route.runtime == route.runtime
                    && col.route.model == route.model
                    && col.route.account == route.account
            }) {
                return Err("That model is already in this comparison.".into());
            }
            let slot = COMPARE_SLOTS
                .iter()
                .copied()
                .find(|letter| !c.slots.iter().any(|col| col.slot == *letter))
                .ok_or_else(|| format!("A comparison is at most {MAX_COMPARE_SLOTS} models."))?;
            route.mode = None;
            route.label = route.label.map(|l| utf16_prefix(&l, 120));
            c.slots.push(CompareSlot {
                slot,
                route,
                mission_ids: Vec::new(),
                refused: None,
                retried: Vec::new(),
                folder: None,
            });
            Ok(c)
        })
    }

    pub fn judge(
        &self,
        compare_id: &str,
        route: CompareRoute,
        mission_id: &str,
        criteria: Option<&str>,
        panel: Vec<JudgePanelMember>,
    ) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            let clean_route = |r: CompareRoute| CompareRoute {
                runtime: r.runtime,
                model: r.model,
                account: r.account,
                effort: r.effort,
                label: r.label.map(|l| utf16_prefix(&l, 120)),
                mode: None,
                instructions: None,
                why: None,
                skill: None,
            };
            let members: Vec<JudgePanelMember> = panel
                .into_iter()
                .take(PANEL_JUDGES)
                .map(|m| JudgePanelMember {
                    route: clean_route(m.route),
                    mission_id: m.mission_id,
                })
                .collect();
            let mut mission_ids = c.judge.as_ref().map(|j| j.mission_ids.clone()).unwrap_or_default();
            mission_ids.push(mission_id.to_owned());
            if mission_ids.len() > MAX_JUDGES {
                mission_ids.drain(0..mission_ids.len() - MAX_JUDGES);
            }
            let mut heard = c
                .judge
                .as_ref()
                .map(|j| j.panel_mission_ids.clone())
                .unwrap_or_default();
            for m in &members {
                heard.push(m.mission_id.clone());
            }
            if heard.len() > MAX_JUDGES * PANEL_JUDGES {
                heard.drain(0..heard.len() - MAX_JUDGES * PANEL_JUDGES);
            }
            let criteria = criteria
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| utf16_prefix(s, MAX_JUDGE_CRITERIA));
            c.judge = Some(CompareJudge {
                route: clean_route(route),
                mission_ids,
                criteria,
                panel: members,
                panel_mission_ids: heard,
            });
            Ok(c)
        })
    }

    pub fn add_point_draft(&self, compare_id: &str, mission_id: &str) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            c.point_drafts.push(mission_id.to_owned());
            if c.point_drafts.len() > MAX_JUDGES {
                c.point_drafts.drain(0..c.point_drafts.len() - MAX_JUDGES);
            }
            Ok(c)
        })
    }

    pub fn add_rerun(&self, origin_id: &str, rerun_id: &str) -> Result<Compare, String> {
        self.change(origin_id, |mut c| {
            if !c.reruns.iter().any(|id| id == rerun_id) {
                c.reruns.push(rerun_id.to_owned());
                if c.reruns.len() > MAX_RERUNS {
                    c.reruns.drain(0..c.reruns.len() - MAX_RERUNS);
                }
            }
            Ok(c)
        })
    }

    pub fn settle(&self, compare_id: &str) -> Result<Compare, String> {
        self.change(compare_id, |mut c| {
            c.settled = true;
            Ok(c)
        })
    }

    pub fn remove(&self, compare_id: &str) -> Result<(), String> {
        let _profile_write = self.index_write()?;
        let _writes = crate::invariants::gate(&COMPARE_WRITES);
        let mut compares = self.read_all()?;
        compares.retain(|c| c.compare_id != compare_id);
        self.write_all(&compares)
    }
}

pub fn parsed_compare_file(raw: &str) -> Result<Vec<Compare>, String> {
    let val: Value = serde_json::from_str(raw).map_err(|_| UNREADABLE.to_string())?;
    let obj = val.as_object().ok_or_else(|| UNREADABLE.to_string())?;
    if obj.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION) {
        return Err(UNREADABLE.into());
    }
    let arr = obj
        .get("compares")
        .and_then(Value::as_array)
        .ok_or_else(|| UNREADABLE.to_string())?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for entry in arr {
        if let Some(c) = Compare::from_json(entry)
            && seen.insert(c.compare_id.clone())
        {
            out.push(c);
        }
    }
    if out.len() > MAX_COMPARES {
        out.drain(0..out.len() - MAX_COMPARES);
    }
    Ok(out)
}

fn new_compare_id() -> String {
    let n = crate::invariants::unique_nanos();
    format!("cmp_{n:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "locust-compare-{name}-{}-{}",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    // Electron main/compare-store.ts:220–228,260–269: distinct comparisons still use
    #[test]
    fn an_admitted_compare_turn_whose_receipt_fails_names_its_conversation() {
        let root = temp_dir("missing-receipt");
        let store = CompareStore::new(root.clone(), None).unwrap();
        let compare = store.create(CreateCompareInput {
            teammate_id: None, prompt: "Read this".into(),
            routes: vec![CompareRoute::new("codex", "a"), CompareRoute::new("codex", "b")],
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap();
        // The engine has admitted mission_new; the store becomes unreadable before
        // its receipt. Electron index.ts:7988–7991 records only after admission.
        fs::write(store.file_path(), b"not JSON").unwrap();
        let error = store.add_turn(&compare.compare_id, CompareSlotId::A, "mission_new").unwrap_err();
        assert!(error.contains("mission_new") && error.contains("started") && error.contains("could not"), "{error}");
        assert_eq!(fs::read(store.file_path()).unwrap(), b"not JSON");
        fs::remove_dir_all(root).unwrap();
    }

    // the same write queue because they share one JSON file.
    #[test]
    fn overlapping_compare_writers_keep_both_receipts_in_the_shared_file() {
        let root = temp_dir("overlap");
        let store = CompareStore::new(root.clone(), None).unwrap();
        let create = |prompt: &str| store.create(CreateCompareInput {
            teammate_id: None, prompt: prompt.to_owned(),
            routes: vec![CompareRoute::new("codex", "a"), CompareRoute::new("codex", "b")],
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap().compare_id;
        let first = create("First");
        let second = create("Second");
        let (at_edit, edit_started) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        let deadline = std::time::Duration::from_secs(10);
        std::thread::scope(|scope| {
            let old = scope.spawn(|| store.change(&first, move |mut compare| {
                let proof = COMPARE_WRITES.try_lock();
                assert!(matches!(proof, Err(std::sync::TryLockError::WouldBlock)),
                    "the read/modify/write must still own the Compare writer lock while editing");
                at_edit.send(()).unwrap();
                released.recv_timeout(deadline).unwrap();
                compare.slots[0].mission_ids.push("old receipt".into());
                Ok(compare)
            }));
            match edit_started.recv_timeout(deadline) {
                Ok(()) => {},
                Err(why) => {
                    old.join().unwrap().unwrap();
                    panic!("the first writer never reached its edit: {why}");
                }
            }
            let (at_second, second_started) = std::sync::mpsc::channel();
            let store = &store;
            let second = &second;
            let new = scope.spawn(move || {
                at_second.send(()).unwrap();
                store.add_turn(second, CompareSlotId::A, "new receipt")
            });
            second_started.recv_timeout(deadline).unwrap();
            release.send(()).unwrap();
            old.join().unwrap().unwrap();
            new.join().unwrap().unwrap();
        });
        assert_eq!(store.get(&first).unwrap().unwrap().slots[0].mission_ids, ["old receipt"]);
        assert_eq!(store.get(&second).unwrap().unwrap().slots[0].mission_ids, ["new receipt"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_judges_pick_is_marked() {
        let slots = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C];
        let said = "Answer A is a working dodge loop.\n\nAnswer C puts you in a wheat field.\n\nI would keep Answer C, because it plays like a small arcade game.";
        assert_eq!(judge_pick_of(said, &slots), Some(CompareSlotId::C));
        assert_eq!(judge_pick_of("**Keep: Answer B**", &slots), Some(CompareSlotId::B));
        assert_eq!(judge_pick_of("I would **keep Answer A**.", &slots), Some(CompareSlotId::A));
        assert_eq!(
            judge_pick_of("At first I would keep Answer A. On reflection, I would keep Answer B.", &slots),
            Some(CompareSlotId::B)
        );
        assert_eq!(judge_pick_of("I would not keep Answer A.", &slots), None);
        assert_eq!(judge_pick_of("I wouldn't keep Answer B as it is.", &slots), None);
        assert_eq!(judge_pick_of("I wouldn’t keep Answer B as it is.", &slots), None);
        assert_eq!(judge_pick_of("I would not want to keep Answer A.", &slots), None);
        assert_eq!(judge_pick_of("I would never choose to keep Answer A.", &slots), None);
        assert_eq!(
            judge_pick_of("I would keep Answer C.", &[CompareSlotId::A, CompareSlotId::B]),
            None
        );
        assert_eq!(judge_pick_of("They are all fine.", &slots), None);
    }

    // apps/desktop/src/main/three-judges-are-kept.test.ts:23
    // case: keeps the panel of the newest ask, and every panel run as the comparison's, across a restart
    #[test]
    fn three_judges_are_kept() {
        let dir = temp_dir("three-judges");
        let store = CompareStore::new(dir.clone(), None).unwrap();
        let route = CompareRoute::new("opencode", "opencode/space-bunny-free");
        let route2 = CompareRoute::new("opencode", "opencode/muse-spark-1.3-contributor-free");
        let made = store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Which CRM?".into(),
                routes: vec![route, route2],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        let codex = CompareRoute::new("codex", "account-default");
        let ling = CompareRoute::new("opencode", "opencode/ling-3.1-flash-free");
        let nemo = CompareRoute::new("opencode", "opencode/nemotron-3-ultra-free");

        store
            .judge(
                &made.compare_id,
                codex.clone(),
                "m_j1",
                Some("Names a price"),
                vec![
                    JudgePanelMember { route: ling.clone(), mission_id: "m_p1".into() },
                    JudgePanelMember { route: nemo.clone(), mission_id: "m_p2".into() },
                ],
            )
            .unwrap();
        let judged = store
            .judge(
                &made.compare_id,
                codex.clone(),
                "m_j2",
                Some("Names a price"),
                vec![
                    JudgePanelMember { route: ling, mission_id: "m_p3".into() },
                    JudgePanelMember { route: nemo, mission_id: "m_p4".into() },
                ],
            )
            .unwrap();
        let panel_ids: Vec<&str> = judged
            .judge
            .as_ref()
            .unwrap()
            .panel
            .iter()
            .map(|m| m.mission_id.as_str())
            .collect();
        assert_eq!(panel_ids, vec!["m_p3", "m_p4"]);
        assert_eq!(
            newest_judge_mission_ids(judged.judge.as_ref()),
            vec!["m_j2", "m_p3", "m_p4"]
        );

        let reopened = CompareStore::new(dir.clone(), None)
            .unwrap()
            .get(&made.compare_id)
            .unwrap()
            .unwrap();
        assert_eq!(reopened.judge.as_ref().unwrap().panel, judged.judge.as_ref().unwrap().panel);
        let all_judge_ids = judge_mission_ids(&[reopened]);
        for id in ["m_j1", "m_j2", "m_p1", "m_p2", "m_p3", "m_p4"] {
            assert!(all_judge_ids.contains(id));
        }

        let alone = store
            .judge(&made.compare_id, codex, "m_j3", Some("Names a price"), Vec::new())
            .unwrap();
        assert!(alone.judge.as_ref().unwrap().panel.is_empty());
        assert!(judge_mission_ids(&[alone.clone()]).contains("m_p4"));
        let mut as_rerun = alone;
        as_rerun.rerun_of = Some("cmp_x".into());
        assert!(rerun_mission_ids(&[as_rerun]).contains("m_p1"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_mode_carries_over_only_when_changes_is_true() {
        let dir = temp_dir("auto-mode");
        let store = CompareStore::new(dir.clone(), None).unwrap();
        let mut r1 = CompareRoute::new("codex", "gpt-6");
        r1.mode = Some("auto".into());
        let r2 = CompareRoute::new("claude", "sonnet");

        // Answers-only: `auto` is stripped.
        let answers_only = store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Q".into(),
                routes: vec![r1.clone(), r2.clone()],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        assert_eq!(answers_only.slots[0].route.mode, None);

        // Changes: `auto` is kept.
        let with_changes = store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Q".into(),
                routes: vec![r1, r2],
                changes: true,
                changes_in: Some(ChangesIn::Copy),
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        assert_eq!(with_changes.slots[0].route.mode.as_deref(), Some("auto"));

        // Re-reading from disk: non-`auto` modes are dropped.
        let raw = serde_json::json!({
            "schemaVersion": 1,
            "compares": [{
                "compareId": "cmp_read1",
                "prompt": "Q",
                "createdAt": "2026-11-13T00:00:00.000Z",
                "changes": true,
                "slots": [
                    {"slot": "a", "route": {"runtime": "codex", "model": "gpt-6", "mode": "accept-edits"}, "missionIds": []},
                    {"slot": "b", "route": {"runtime": "claude", "model": "sonnet", "mode": "auto"}, "missionIds": []}
                ]
            }]
        });
        let parsed = parsed_compare_file(&raw.to_string()).unwrap();
        assert_eq!(parsed[0].slots[0].route.mode, None);
        assert_eq!(parsed[0].slots[1].route.mode.as_deref(), Some("auto"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compare_record_counts_decided_comparisons() {
        let mut c1 = Compare {
            compare_id: "cmp_1".into(),
            teammate_id: None,
            prompt: "x".into(),
            created_at: "2026-09-28T12:00:00.000Z".into(),
            slots: vec![
                CompareSlot {
                    slot: CompareSlotId::A,
                    route: CompareRoute::new("opencode", "opencode/mimo-v2.6-flash-free"),
                    mission_ids: vec!["cmp_1_a".into()],
                    refused: None,
                    retried: Vec::new(),
                    folder: None,
                },
                CompareSlot {
                    slot: CompareSlotId::B,
                    route: CompareRoute::new("claude", "sonnet"),
                    mission_ids: vec!["cmp_1_b".into()],
                    refused: None,
                    retried: Vec::new(),
                    folder: None,
                },
            ],
            changes: false,
            changes_in: None,
            blind: false,
            kept: Some(CompareKept {
                slot: CompareSlotId::B,
                at: "2026-09-28T12:05:00.000Z".into(),
                brought: None,
            }),
            judge: None,
            base: None,
            rerun_of: None,
            reruns: Vec::new(),
            settled: false,
            point_drafts: Vec::new(),
        };
        let mut c2 = c1.clone();
        c2.compare_id = "cmp_2".into();
        c2.kept = Some(CompareKept {
            slot: CompareSlotId::A,
            at: "2026-09-28T12:05:00.000Z".into(),
            brought: None,
        });
        let mut c3 = c1.clone();
        c3.compare_id = "cmp_3".into();
        // Undecided
        c1.kept = None;
        let rec = compare_record(&[c1, c2, c3]);
        assert_eq!(rec.get("claude:sonnet"), Some(&(1, 2)));
        assert_eq!(rec.get("opencode:opencode/mimo-v2.6-flash-free"), Some(&(1, 2)));
    }

    #[test]
    fn rerun_refusal_messages_match_electron() {
        // apps/desktop/src/main/a-comparison-runs-again.test.ts:225
        // case: refuses in words what cannot be run again as it is
        let dir = temp_dir("rerun-refusal");
        let store = CompareStore::new(dir.clone(), None).unwrap();
        let routes = vec![
            CompareRoute::new("opencode", "opencode/space-bunny-free"),
            CompareRoute::new("opencode", "opencode/ling-3.1-flash-free"),
        ];
        let unjudged = store
            .create(CreateCompareInput {
                teammate_id: Some("tm_wren".into()),
                prompt: "Which is faster?".into(),
                routes: routes.clone(),
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        assert!(rerun_refusal_of(&unjudged).unwrap().contains("Ask a judge first"));

        let mut judged = unjudged.clone();
        judged.judge = Some(CompareJudge {
            route: CompareRoute::new("opencode", "judge"),
            mission_ids: vec!["m_j".into()],
            criteria: None,
            panel: Vec::new(),
            panel_mission_ids: Vec::new(),
        });
        assert_eq!(rerun_refusal_of(&judged), None);

        let mut blind = judged.clone();
        blind.blind = true;
        assert!(rerun_refusal_of(&blind).unwrap().contains("Keep one first"));

        let mut changes_no_base = judged.clone();
        changes_no_base.changes = true;
        assert!(rerun_refusal_of(&changes_no_base).unwrap().contains("only in a git project"));

        let mut multi_turn = judged.clone();
        multi_turn.slots[0].mission_ids = vec!["m1".into(), "m2".into()];
        assert!(rerun_refusal_of(&multi_turn).unwrap().contains("went on past its first question"));

        let mut is_rerun = judged;
        is_rerun.rerun_of = Some("cmp_other".into());
        assert!(rerun_refusal_of(&is_rerun).unwrap().contains("a run of another comparison"));
    }

    #[test]
    fn keeps_column_instructions_through_restart_followup_and_retry() {
        // apps/desktop/src/main/a-comparison-keeps-each-columns-instructions.test.ts:63
        // case: keeps replacements through a restart, a follow-up and Try again
        let dir = temp_dir("col-instructions");
        let store = CompareStore::new(dir.clone(), None).unwrap();
        let mut r0 = CompareRoute::new("codex", "same");
        r0.instructions = Some("Saved.".into());
        let mut r1 = CompareRoute::new("codex", "same");
        r1.instructions = Some(String::new());
        let mut r2 = CompareRoute::new("codex", "same");
        r2.instructions = Some("Check twice.".into());
        let routes = vec![r0, r1, r2];

        let made = store
            .create(CreateCompareInput {
                teammate_id: Some("tm_wren".into()),
                prompt: "Explain the cause.".into(),
                routes: routes.clone(),
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        store.add_turn(&made.compare_id, CompareSlotId::B, "m_followup").unwrap();
        store.retry(&made.compare_id, CompareSlotId::B, "m_retry").unwrap();

        let read = CompareStore::new(dir.clone(), None)
            .unwrap()
            .get(&made.compare_id)
            .unwrap()
            .unwrap();
        let got: Vec<Option<&str>> = read.slots.iter().map(|s| s.route.instructions.as_deref()).collect();
        assert_eq!(got, vec![Some("Saved."), Some(""), Some("Check twice.")]);
        assert_eq!(read.slots[1].mission_ids, vec!["m_retry"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.slots[1].retried, vec!["m_followup"]);

        // Requires a teammate when instructions are present
        assert!(store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Explain the cause.".into(),
                routes,
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .is_err());

        // Rejects NUL byte in instructions when parsing JSON
        let bad = json!({
            "schemaVersion": 1,
            "compares": [{
                "compareId": "cmp_bad",
                "teammateId": "tm_wren",
                "prompt": "Hi",
                "createdAt": "2026-10-20T12:00:00.000Z",
                "slots": [
                    { "slot": "a", "route": { "runtime": "codex", "model": "same", "instructions": "a\0b" }, "missionIds": [] },
                    { "slot": "b", "route": { "runtime": "codex", "model": "same", "instructions": "ok" }, "missionIds": [] }
                ]
            }]
        });
        assert!(parsed_compare_file(&bad.to_string()).unwrap().is_empty());
    }

    #[test]
    fn column_instructions_and_skill_validation_rules() {
        // column_instructions: Some(text) replaces, Some("") leaves empty, None falls back to teammate's own.
        assert_eq!(column_instructions(Some("Always reply concisely."), Some("Be thorough.")), "Be thorough.");
        assert_eq!(column_instructions(Some("Always reply concisely."), Some("")), "");
        assert_eq!(column_instructions(Some("  Always reply concisely. "), None), "Always reply concisely.");

        let dir = temp_dir("inst-skill-valid");
        let store = CompareStore::new(dir.clone(), None).unwrap();

        // Over 4000 chars refused.
        let mut r_long = CompareRoute::new("codex", "m");
        r_long.instructions = Some("x".repeat(4001));
        assert!(store.create(CreateCompareInput {
            teammate_id: Some("tm_1".into()),
            prompt: "Review".into(),
            routes: vec![r_long, CompareRoute::new("codex", "m")],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        }).is_err());

        // Compare without instructions works without a teammate.
        assert!(store.create(CreateCompareInput {
            teammate_id: None,
            prompt: "Compare models".into(),
            routes: vec![CompareRoute::new("codex", "m1"), CompareRoute::new("claude", "m2")],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        }).is_ok());

        // Non-skill runtime carrying a skill is refused.
        let sk = crate::tune::TuneSkill {
            name: "concise-review".into(),
            description: "When reviewing".into(),
            body: "Check tests.".into(),
        };
        let mut bad_rt = CompareRoute::new("unknown-rt", "m");
        bad_rt.instructions = Some("Base".into());
        bad_rt.skill = Some(sk.clone());
        let err_rt = store.create(CreateCompareInput {
            teammate_id: Some("tm_1".into()),
            prompt: "Review".into(),
            routes: vec![bad_rt, { let mut r = CompareRoute::new("claude", "m"); r.instructions = Some("Base".into()); r }],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        }).unwrap_err();
        assert!(err_rt.contains("teammate for now. Nothing was started."));

        // Skill without instructions refused.
        let mut no_inst = CompareRoute::new("claude", "m");
        no_inst.skill = Some(sk.clone());
        let err_inst = store.create(CreateCompareInput {
            teammate_id: Some("tm_1".into()),
            prompt: "Review".into(),
            routes: vec![no_inst, CompareRoute::new("claude", "m")],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        }).unwrap_err();
        assert!(err_inst.contains("beside its instructions. Nothing was started."));

        // Invalid skill refused.
        let mut bad_sk = CompareRoute::new("claude", "m");
        bad_sk.instructions = Some("Base".into());
        bad_sk.skill = Some(crate::tune::TuneSkill {
            name: "Invalid Name".into(),
            description: "When".into(),
            body: "Body".into(),
        });
        let err_valid = store.create(CreateCompareInput {
            teammate_id: Some("tm_1".into()),
            prompt: "Review".into(),
            routes: vec![bad_sk, { let mut r = CompareRoute::new("claude", "m"); r.instructions = Some("Base".into()); r }],
            changes: false,
            changes_in: None,
            blind: false,
            base: None,
            rerun_of: None,
        }).unwrap_err();
        assert!(err_valid.contains("whole and valid. Nothing was started."));

        // Valid skill round-trips on create and reload.
        let mut good_sk = CompareRoute::new("codex", "m");
        good_sk.instructions = Some("Base".into());
        good_sk.skill = Some(sk);
        good_sk.label = Some("What it knows".into());
        let created = store.create(CreateCompareInput {
            teammate_id: Some("tm_1".into()),
            prompt: "Review".into(),
            routes: vec![good_sk, { let mut r = CompareRoute::new("codex", "m"); r.instructions = Some("Base".into()); r }],
            changes: false,
            changes_in: None,
            blind: true,
            base: None,
            rerun_of: None,
        }).unwrap();
        let reloaded = CompareStore::new(dir.clone(), None).unwrap().get(&created.compare_id).unwrap().unwrap();
        assert_eq!(reloaded.slots[0].route.skill.as_ref().unwrap().name, "concise-review");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_clears_refusal_rejects_unknown_slot_and_compares_gone_with_checks_all_runs() {
        let dir = temp_dir("retry-rules");
        let store = CompareStore::new(dir.clone(), None).unwrap();
        let cmp = store
            .create(CreateCompareInput {
                teammate_id: None,
                prompt: "Ask".into(),
                routes: vec![CompareRoute::new("codex", "m1"), CompareRoute::new("claude", "m2")],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        store.add_turn(&cmp.compare_id, CompareSlotId::A, "m_a").unwrap();
        store.refuse(&cmp.compare_id, CompareSlotId::B, "rate limited").unwrap();
        let retried = store.retry(&cmp.compare_id, CompareSlotId::B, "m_b").unwrap();
        assert_eq!(retried.slots[1].refused, None);
        assert_eq!(retried.slots[1].mission_ids, vec!["m_b"]);

        let err = store.retry(&cmp.compare_id, CompareSlotId::C, "m_c").unwrap_err();
        assert_eq!(err, "That comparison has no such column.");

        // Deleting only one column's mission does NOT remove the comparison; deleting all removes it.
        let one_gone: HashSet<String> = ["m_a".to_owned()].into_iter().collect();
        assert!(compares_gone_with(std::slice::from_ref(&retried), &one_gone).is_empty());
        let both_gone: HashSet<String> = ["m_a".to_owned(), "m_b".to_owned()].into_iter().collect();
        assert_eq!(compares_gone_with(&[retried], &both_gone).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `routeName.ts` `shownRouteLabel` (0.810, 0.811): a compared route's own name. A model added with its own id as its
/// name ("claude-haiku-5-5" on `own-0a1b2c3d/claude-haiku-5-5`) reads spelled, "Claude Haiku 5.5"; any other name stands
/// as the person wrote it; a label that is the route's whole id, or none, is no name, so the caller spells the model.
pub fn shown_route_label(model: &str, label: Option<&str>) -> Option<String> {
    let label = label.map(str::trim).filter(|l| !l.is_empty() && *l != model)?;
    let bare = model.strip_prefix("own-").and_then(|rest| {
        let (hex, name) = rest.split_once('/')?;
        (hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) && !name.is_empty())
            .then_some(name)
    });
    let spellable = |l: &str| {
        let parts: Vec<&str> = l.split('-').collect();
        parts.len() >= 2
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'))
    };
    if bare == Some(label) && spellable(label) {
        return Some(crate::teammate_tooltip::model_display_name("opencode", model));
    }
    Some(label.to_owned())
}

/// `App.tsx` `compareRouteName` (0.811): a compared model by name, the person's name for it, else the picker's spelling
/// of its id, never the raw id.
pub fn compare_route_name(route: &CompareRoute) -> String {
    shown_route_label(&route.model, route.label.as_deref())
        .unwrap_or_else(|| crate::teammate_tooltip::route_model_name(&route.runtime, &route.model))
}

#[cfg(test)]
#[path = "compare_remembered_tests.rs"]
mod compare_remembered_tests;

#[cfg(test)]
#[path = "compare_text_length_tests.rs"]
mod compare_text_length_tests;

#[cfg(test)]
#[path = "compare_route_label_tests.rs"]
mod compare_route_label_tests;

#[cfg(test)]
#[path = "compare_parity_named_tests.rs"]
mod compare_parity_named_tests;

#[cfg(test)]
#[path = "compare_store_125_cases.rs"]
mod judge_125_cases;

#[cfg(test)]
thread_local!{static ON_COMPARE_VISIBLE:std::cell::RefCell<Option<Box<dyn FnOnce(&Compare)>>> = std::cell::RefCell::new(None);}
#[cfg(test)]
#[path="compare_operation_tests.rs"]
mod compare_operation_tests;

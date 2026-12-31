//! Workspace settings bag — port of `main/teammate-store.ts` settings parse/write.
//!
//! Stored in native `teammates.json` `settings` (seed-once from Electron). Appearance
//! lives in native `appearance.json` (also seed-once), matching Electron's split.

use crate::store::Store;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_RELAY_HOP_CAP: u32 = 12;
pub const MIN_RELAY_HOP_CAP: u32 = 1;
pub const MAX_RELAY_HOP_CAP: u32 = 24;
pub const DEFAULT_MEMORY_MODE: &str = "auto";

pub const PROJECT_FOLDER_LEDE: &str = "Your teammates are the same in every folder. The folder is what they work on: its files, its conversations, what they remember about it, and its LOCUST.md. Anything remembered for everywhere goes with them.";
pub const DATA_FOLDER_HEADING: &str = "Native data folder";
pub const MEMORY_WHEN: &str = "When a teammate writes a memory";
pub const MEMORY_KEEP: &str = "Keep and tell me";
pub const MEMORY_ASK: &str = "Ask me first";
pub const MEMORY_OFF: &str = "Off";
pub const THEME_HEADING: &str = "Theme";
pub const THEME_DARK: &str = "Dark";
pub const THEME_LIGHT: &str = "Light";
pub const THEME_SYSTEM: &str = "Match computer";

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceSettings {
    pub relay: bool,
    pub relay_hop_cap: u32,
    pub interrupt: bool,
    pub memory_mode: String,
    pub auto_mode: bool,
    pub ask_connectors: bool,
    pub keep_a_todo_list: bool,
    pub layout: String,
    pub tube: String,
    pub reply_size: String,
    pub metal: String,
    pub metal_strength: String,
    pub metal_motion: String,
    pub metal_bend: bool,
    pub terminal_faces: bool,
    pub plush: bool,
    /// Figtree by default; the conversation's prose, never the UI face.
    pub reply_font: String,
    /// The code face, including the two native-only choices.
    pub code_font: String,
    pub account_on_chip: bool,
    /// `normal` (default) or `verbose`: how a conversation's steps are drawn (transcriptView.ts). Electron keeps it in
    /// the window's storage; Rust keeps it here, beside the other ways the window looks.
    pub transcript_view: String,
    pub claude_own_skills: bool,
    pub check_commands: BTreeMap<String, String>,
    pub check_fixes: BTreeMap<String, u32>,
    pub about_you: Option<String>,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            relay: true,
            relay_hop_cap: DEFAULT_RELAY_HOP_CAP,
            interrupt: false,
            memory_mode: DEFAULT_MEMORY_MODE.into(),
            auto_mode: false,
            ask_connectors: false,
            keep_a_todo_list: true,
            layout: "auto".into(),
            tube: "full".into(),
            reply_size: "standard".into(),
            metal: "silver".into(),
            metal_strength: "standard".into(),
            metal_motion: "hover".into(),
            metal_bend: false,
            terminal_faces: true,
            plush: false,
            reply_font: "figtree".into(),
            code_font: "geist".into(),
            account_on_chip: false,
            transcript_view: "normal".into(),
            claude_own_skills: false,
            check_commands: BTreeMap::new(),
            check_fixes: BTreeMap::new(),
            about_you: None,
        }
    }
}

fn one_of(value: &Value, allowed: &[&str], fallback: &str) -> String {
    value
        .as_str()
        .filter(|s| allowed.contains(s))
        .unwrap_or(fallback)
        .to_owned()
}

fn hop_cap(value: &Value) -> u32 {
    value
        .as_u64()
        .filter(|&n| n >= u64::from(MIN_RELAY_HOP_CAP) && n <= u64::from(MAX_RELAY_HOP_CAP))
        .map(|n| n as u32)
        .unwrap_or(DEFAULT_RELAY_HOP_CAP)
}

fn check_command(value: &Value) -> Option<String> {
    crate::edit_check::parsed_check_command(value.as_str()?)
}

fn parse_check_commands(value: &Value) -> BTreeMap<String, String> {
    let Some(obj) = value.as_object() else {
        return BTreeMap::new();
    };
    let mut kept = BTreeMap::new();
    for (folder, command) in obj.iter().take(200) {
        if folder.is_empty() || folder.len() > 200 {
            continue;
        }
        if let Some(parsed) = check_command(command) {
            kept.insert(folder.clone(), parsed);
        }
    }
    kept
}

fn parse_check_fixes(value: &Value) -> BTreeMap<String, u32> {
    let Some(obj) = value.as_object() else {
        return BTreeMap::new();
    };
    let mut kept = BTreeMap::new();
    for (folder, tries) in obj.iter().take(200) {
        if folder.is_empty() || folder.len() > 200 {
            continue;
        }
        if let Some(n) = tries.as_u64().filter(|&n| (1..=5).contains(&n)) {
            kept.insert(folder.clone(), n as u32);
        }
    }
    kept
}

pub fn parse_settings(raw: &Value) -> WorkspaceSettings {
    let empty = Value::Object(Default::default());
    let raw = if raw.is_object() { raw } else { &empty };
    WorkspaceSettings {
        relay: raw.get("relay") != Some(&Value::Bool(false)),
        relay_hop_cap: hop_cap(raw.get("relayHopCap").unwrap_or(&Value::Null)),
        interrupt: raw.get("interrupt") == Some(&Value::Bool(true)),
        memory_mode: one_of(
            raw.get("memoryMode").unwrap_or(&Value::Null),
            &["auto", "ask", "off"],
            DEFAULT_MEMORY_MODE,
        ),
        auto_mode: raw.get("autoMode") == Some(&Value::Bool(true)),
        ask_connectors: raw.get("askConnectors") == Some(&Value::Bool(true)),
        keep_a_todo_list: match raw.get("keepATodoList") {
            Some(Value::Bool(v)) => *v,
            _ => true,
        },
        layout: one_of(
            raw.get("layout").unwrap_or(&Value::Null),
            &["auto", "compact", "wide"],
            "auto",
        ),
        tube: one_of(
            raw.get("tube").unwrap_or(&Value::Null),
            &["full", "subtle", "off"],
            "full",
        ),
        reply_size: one_of(
            raw.get("replySize").unwrap_or(&Value::Null),
            &["standard", "large", "largest"],
            "standard",
        ),
        metal: one_of(
            raw.get("metal").unwrap_or(&Value::Null),
            &["off", "chromatic", "silver", "gold"],
            "silver",
        ),
        metal_strength: one_of(
            raw.get("metalStrength").unwrap_or(&Value::Null),
            &["subtle", "standard", "strong"],
            "standard",
        ),
        metal_motion: one_of(
            raw.get("metalMotion").unwrap_or(&Value::Null),
            &["hover", "always"],
            "hover",
        ),
        metal_bend: match raw.get("metalBend") {
            Some(Value::Bool(v)) => *v,
            _ => false,
        },
        terminal_faces: raw.get("terminalFaces") != Some(&Value::Bool(false)),
        plush: raw.get("plush") == Some(&Value::Bool(true)),
        reply_font: "figtree".into(),
        code_font: one_of(raw.get("codeFont").unwrap_or(&Value::Null), &["geist", "paper"], "geist"),
        account_on_chip: raw["accountOnChip"] == true,
        transcript_view: one_of(raw.get("transcriptView").unwrap_or(&Value::Null), &["normal", "verbose"], "normal"),
        claude_own_skills: raw.get("claudeOwnSkills") == Some(&Value::Bool(true)),
        check_commands: parse_check_commands(raw.get("checkCommands").unwrap_or(&Value::Null)),
        check_fixes: parse_check_fixes(raw.get("checkFixes").unwrap_or(&Value::Null)),
        about_you: raw.get("aboutYou").and_then(crate::about_you::note),
    }
}

pub fn settings_to_json(settings: &WorkspaceSettings) -> Value {
    let mut obj = json!({
        "relay": settings.relay,
        "relayHopCap": settings.relay_hop_cap,
        "interrupt": settings.interrupt,
        "memoryMode": settings.memory_mode,
        "autoMode": settings.auto_mode,
        "askConnectors": settings.ask_connectors,
        "keepATodoList": settings.keep_a_todo_list,
        "layout": settings.layout,
        "tube": settings.tube,
        "replySize": settings.reply_size,
        "metal": settings.metal,
        "metalStrength": settings.metal_strength,
        "metalMotion": settings.metal_motion,
        "metalBend": settings.metal_bend,
        "terminalFaces": settings.terminal_faces,
        "plush": settings.plush,
        "codeFont": if settings.code_font == "paper" { "paper" } else { "geist" },
        "accountOnChip": settings.account_on_chip,
        "transcriptView": settings.transcript_view,
        "claudeOwnSkills": settings.claude_own_skills,
    });
    if !settings.check_commands.is_empty() {
        obj["checkCommands"] = json!(settings.check_commands);
    }
    if !settings.check_fixes.is_empty() {
        obj["checkFixes"] = json!(settings.check_fixes);
    }
    if let Some(note) = &settings.about_you {
        obj["aboutYou"] = json!(note);
    }
    obj
}

pub fn load(store: &Store) -> Result<WorkspaceSettings, String> {
    load_with_raw(store).map(|(settings, _)| settings)
}

/// The checked settings and their raw companion fields (About you suggestions)
/// from the same team read, not a second copy that may already have changed.
pub fn load_with_raw(store: &Store) -> Result<(WorkspaceSettings, Value), String> {
    let file = crate::people::team(store)?;
    Ok(from_file(store, file))
}

/// Focus is a read, not a request to re-import a missing or damaged profile.
pub fn read_saved_focus(store: &Store) -> Result<(WorkspaceSettings, Value), String> {
    let path = store.root().join("teammates.json");
    let file = crate::scout::store::checked_receipt(&path, 2 * 1024 * 1024)
        .ok().flatten().filter(|file|file["schemaVersion"]==1 && file["teammates"].is_array())
        .ok_or("The teammates file could not be read, so nothing was changed.")?;
    Ok(from_file(store,file))
}

fn from_file(store: &Store, file: Value) -> (WorkspaceSettings, Value) {
    let mut settings = parse_settings(&file["settings"]);
    // teammate-store.ts:677 (managedSettings): an older preference for Auto reads as off where the organization does not
    // allow it.
    if !auto_allowed() {
        settings.auto_mode = false;
    }
    apply_native_fonts(store, &mut settings);
    (settings,file["settings"].clone())
}

/// Whether the organization's policy allows Auto (organization-policy.ts `policyModeAllowed(state, 'auto')`).
fn auto_allowed() -> bool {
    crate::org_policy::mode_allowed(Some(&crate::org_policy::current()), "auto")
}

/// The sizes a person's own message and a teammate's question card are set in, at one reply size (tokens.css
/// `--lc-text-said`, `--lc-text-ask`, `--lc-text-ask-foot` and its `data-replysize` rules). They grow with the reply; the
/// rest of the app's chrome does not. Anything but `large` or `largest` is the standard size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AskSizes {
    /// The person's message and an option's label.
    pub said: f32,
    /// The question and an option's note.
    pub ask: f32,
    /// "Or reply below" under the options.
    pub ask_foot: f32,
}

pub fn ask_sizes(reply_size: &str) -> AskSizes {
    match reply_size {
        "large" => AskSizes { said: 15.0, ask: 13.5, ask_foot: 11.5 },
        "largest" => AskSizes { said: 17.0, ask: 15.0, ask_foot: 12.5 },
        _ => AskSizes { said: 14.5, ask: 12.0, ask_foot: 10.5 },
    }
}

/// Native's extra reader faces belong to a separate preference receipt. Older
/// Electron versions reconstruct their settings object (teammate-store.ts
/// parsedCodeFont and writeSettings) and drop unfamiliar fields. A native
/// choice must survive that ordinary rewrite of the shared teammates file.
pub const READING_FONTS_FILE: &str = "reading-fonts.json";
pub const REPLY_FONTS: &[&str] = &["figtree", "geist", "inter", "atkinson", "system"];
pub const CODE_FONTS: &[&str] = &["geist", "paper", "jetbrains", "atkinson"];
const NATIVE_CODE_FONTS: &[&str] = &["jetbrains", "atkinson"];

fn native_fonts(store: &Store) -> Value {
    // Native-only, bounded checked descriptor read. A symlink, a swapped
    // FIFO or a damaged preference cannot block startup/read a foreign
    // profile. Unknown choices fall back without refusing ordinary use.
    crate::scout::store::checked_receipt(&store.root().join(READING_FONTS_FILE), 4096)
        .ok().flatten().unwrap_or(Value::Null)
}

fn apply_native_fonts(store: &Store, settings: &mut WorkspaceSettings) {
    let raw = native_fonts(store);
    settings.reply_font = one_of(&raw["replyFont"], REPLY_FONTS, "figtree");
    if let Some(value) = raw["codeFont"].as_str().filter(|v| NATIVE_CODE_FONTS.contains(v)) {
        settings.code_font = value.to_owned();
    }
}

/// A desktop reader-font press, not a browser setting patch. The ordinary
/// shared-file gate orders this alongside other window/profile changes.
pub fn write_native_font(store: &Store, key: &str, value: &str) -> Result<WorkspaceSettings, String> {
    let _lock = crate::people::hold_writes_for(store)?;
    let file = crate::people::team_locked(store)?;
    let mut settings = parse_settings(&file["settings"]);
    if !auto_allowed() { settings.auto_mode = false; }
    let raw = native_fonts(store);
    let mut reply = one_of(&raw["replyFont"], REPLY_FONTS, "figtree");
    let mut code = raw["codeFont"].as_str().filter(|v| NATIVE_CODE_FONTS.contains(v)).map(str::to_owned);
    match key {
        "replyFont" => {
            reply = one_of(&json!(value), REPLY_FONTS, "figtree");
        }
        "codeFont" => {
            let picked = one_of(&json!(value), CODE_FONTS, "geist");
            if NATIVE_CODE_FONTS.contains(&picked.as_str()) {
                code = Some(picked);
            } else {
                // Preserve the established Electron-readable codeFont choice.
                // If a native override existed, it stays effective until its
                // companion write succeeds; no browser write can clear it.
                settings = write_settings_locked(store, &json!({"codeFont":picked}))?.0;
                settings.code_font = picked;
                code = None;
            }
        }
        _ => return Ok(settings),
    }
    // Avoid creating a companion for an ordinary legacy-font write on a
    // fresh profile. A prior receipt is replaced atomically, even on reset.
    if raw != Value::Null || reply != "figtree" || code.is_some() {
        store.save_json(READING_FONTS_FILE, &json!({"replyFont":reply, "codeFont":code}))?;
    }
    settings.reply_font = reply;
    if let Some(code) = code { settings.code_font = code; }
    Ok(settings)
}

/// The code font to start with: the saved one, or Geist Mono when there is no store or the file does not read.
pub fn startup_code_font(store: Option<&Store>) -> String {
    store
        .and_then(|store| load(store).ok())
        .map(|settings| settings.code_font)
        .unwrap_or_else(|| "geist".into())
}

impl WorkspaceSettings {
    /// Verbose opens every step; anything but `verbose` reads as Normal (readTranscriptView).
    pub fn verbose(&self) -> bool {
        self.transcript_view == "verbose"
    }
}

/// The view to start with: the saved one, or Normal when there is no store or the file does not read.
pub fn startup_transcript_view(store: Option<&Store>) -> String {
    store.and_then(|store| load(store).ok()).map(|settings| settings.transcript_view).unwrap_or_else(|| "normal".into())
}

/// Preserve new settings from the other app, but never copy a retired key back into the file.
fn keep_settings_key(key: &str) -> bool {
    key != "swarm"
}

pub fn save(store: &Store, settings: &WorkspaceSettings) -> Result<(), String> {
    // teammates.json is shared with every teammate write (owners, titles, about-you): one writer at a time.
    let _lock = crate::people::hold_writes_for(store)?;
    let mut file = crate::people::team_locked(store)?;
    let mut merged = settings_to_json(settings);
    // Keep keys we do not model yet (aboutYouSuggestions, newChatRoute, planRunsOut).
    if let (Some(prev), Some(next)) = (file["settings"].as_object(), merged.as_object_mut()) {
        for (key, value) in prev {
            if keep_settings_key(key) && !next.contains_key(key) {
                next.insert(key.clone(), value.clone());
            }
        }
    }
    file["settings"] = merged;
    store.save_json("teammates.json", &file)
}

/// ipc.ts SETTINGS_A_BROWSER_MAY_CHANGE: the settings that grant nothing. Auto, reach, relay and the check command are
/// not among them, so no change from a browser sets one.
const A_BROWSER_MAY_CHANGE: [&str; 16] = [
    "keepATodoList", "replySize", "codeFont", "layout", "tube", "terminalFaces", "plush", "accountOnChip", "metal",
    "metalStrength", "metalMotion", "metalBend", "aboutYou", "aboutYouSuggestions", "memoryMode", "newChatRoute",
];

/// What a settings change from a browser may set, whatever else it names (workspace-settings-change.ts).
pub fn settings_change_kept(change: &Value) -> Value {
    Value::Object(change.as_object().into_iter().flatten()
        .filter(|(key, value)| A_BROWSER_MAY_CHANGE.contains(&key.as_str())
            && (key.as_str() != "codeFont" || !value.as_str().is_some_and(|v| NATIVE_CODE_FONTS.contains(&v))))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect())
}

/// Merge a partial settings patch over stored settings (Electron `writeSettings`),
/// keeping omitted fields, re-validating every field, and preserving teammates and unmodeled keys.
pub fn write_settings(store: &Store, patch: &Value) -> Result<WorkspaceSettings, String> {
    write_settings_read_back(store, patch).map(|(settings, _)| settings)
}

/// `write_settings`, with the settings as the file now holds them: the keys `WorkspaceSettings` does not model too.
pub fn write_settings_read_back(store: &Store, patch: &Value) -> Result<(WorkspaceSettings, Value), String> {
    if let Some(note) = patch.get("aboutYou").and_then(Value::as_str)
        && let Some(kind) = crate::secrets::secret_in(note)
    {
        return Err(crate::secrets::about_you_secret_refusal(kind, None));
    }
    let _lock = crate::people::hold_writes_for(store)?;
    write_settings_locked(store, patch)
}

fn write_settings_locked(store: &Store, patch: &Value) -> Result<(WorkspaceSettings, Value), String> {
    let mut file = crate::people::team_locked(store)?;
    let mut combined = file["settings"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(incoming) = patch.as_object() {
        for (key, value) in incoming {
            combined.insert(key.clone(), value.clone());
        }
    }
    // Swarm is a retired setting, not an unknown key to copy through.
    combined.retain(|key, _| keep_settings_key(key));
    // teammate-store.ts:1160-1168: these two are read by their own rules, so a malformed change is never kept.
    if combined.get("newChatRoute").is_some_and(|route| !crate::people::is_teammate_route(route)) {
        combined.remove("newChatRoute");
    }
    if let Some(offered) = combined.get("aboutYouSuggestions") {
        let kept = crate::about_you::suggestions(offered);
        if kept.is_empty() { combined.remove("aboutYouSuggestions"); }
        else { combined.insert("aboutYouSuggestions".into(), Value::Array(kept)); }
    }
    let combined_val = Value::Object(combined);
    let mut next = parse_settings(&combined_val);
    // teammate-store.ts:1095: where the organization does not allow Auto, it is written off, whatever was asked.
    if !auto_allowed() {
        next.auto_mode = false;
    }
    let mut merged = settings_to_json(&next);
    if let (Some(prev), Some(obj)) = (combined_val.as_object(), merged.as_object_mut()) {
        for (key, value) in prev {
            // A note saved empty goes: what it held is not put back as a key we do not model.
            if !obj.contains_key(key) && !value.is_null() && key != "aboutYou" {
                obj.insert(key.clone(), value.clone());
            }
        }
    }
    file["settings"] = merged.clone();
    store.save_json("teammates.json", &file)?;
    apply_native_fonts(store, &mut next);
    Ok((next, merged))
}

pub fn workspace_id_for(path: &Path) -> String {
    crate::people::workspace_id(path)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "system" => Self::System,
            _ => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => THEME_DARK,
            Self::Light => THEME_LIGHT,
            Self::System => THEME_SYSTEM,
        }
    }

    pub fn lede(self, resolved_dark: Option<bool>) -> String {
        match self {
            Self::Light => "Light. For a bright room, or a desktop that is light.".into(),
            Self::System => format!(
                "Matches your computer, and changes when it does. It is {} now.",
                if resolved_dark.unwrap_or(true) {
                    "dark"
                } else {
                    "light"
                }
            ),
            Self::Dark => "Dark. Locust as it was first drawn.".into(),
        }
    }

    /// Map to State.appearance: Some(true)=dark, Some(false)=light, None=system.
    pub fn to_appearance(self) -> Option<bool> {
        match self {
            Self::Dark => Some(true),
            Self::Light => Some(false),
            Self::System => None,
        }
    }

    pub fn from_appearance(appearance: Option<bool>) -> Self {
        match appearance {
            Some(true) => Self::Dark,
            Some(false) => Self::Light,
            None => Self::System,
        }
    }
}

pub fn load_theme(store: &Store) -> ThemeChoice {
    let empty = json!({"theme":"dark","look":"standard","glassGround":"desktop"});
    match store.seeded_json("appearance.json", empty) {
        Ok(file) => ThemeChoice::from_str(file["theme"].as_str().unwrap_or("dark")),
        Err(_) => ThemeChoice::Dark,
    }
}

pub fn save_theme(store: &Store, theme: ThemeChoice) -> Result<(), String> {
    let _lock=crate::shared_write::lock(store,"appearance.json")?;
    let empty = json!({"theme":"dark","look":"standard","glassGround":"desktop"});
    let mut file = store.seeded_json_locked("appearance.json", empty)?;
    if !file.is_object() {
        return Err("The saved appearance could not be read.".into());
    }
    file["theme"] = json!(theme.as_str());
    if file.get("look").is_none() {
        file["look"] = json!("standard");
    }
    if file.get("glassGround").is_none() {
        file["glassGround"] = json!("desktop");
    }
    store.save_json("appearance.json", &file)
}

pub fn theme_lede(theme: ThemeChoice, resolved_dark: Option<bool>) -> String {
    theme.lede(resolved_dark)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LookChoice {
    #[default]
    Standard,
    Liquid,
}

impl LookChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Liquid => "liquid",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "liquid" => Self::Liquid,
            _ => Self::Standard,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Liquid => "Liquid glass",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassGround {
    #[default]
    Desktop,
    Rainbow,
}

impl GlassGround {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Rainbow => "rainbow",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "rainbow" => Self::Rainbow,
            _ => Self::Desktop,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Your desktop",
            Self::Rainbow => "Rainbow",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppearancePrefs {
    pub theme: ThemeChoice,
    pub look: LookChoice,
    pub glass_ground: GlassGround,
}

/// The theme a new Linux install starts on (`appearance.ts:35`): the computer's.
/// Windows and Mac keep Dark (returns None).
pub fn first_theme(platform: &str, profile_is_new: bool) -> Option<ThemeChoice> {
    if platform == "linux" && profile_is_new {
        Some(ThemeChoice::System)
    } else {
        None
    }
}

/// The theme a choice comes to now: the computer's (`system_is_dark`), for Match computer.
pub fn resolved_theme(theme: ThemeChoice, system_is_dark: bool) -> bool {
    match theme {
        ThemeChoice::System => system_is_dark,
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
    }
}

/// The window's ground before the page paints: `--lc-bg-app` of each theme.
pub fn window_ground(is_dark: bool) -> &'static str {
    if is_dark { "#090a0c" } else { "#f3f2ee" }
}

pub const THEME_ARGUMENT: &str = "--locust-theme=";
pub const LOOK_ARGUMENT: &str = "--locust-look=";

/// The theme a window was started in, from its command line; dark (true) when unreadable.
pub fn theme_from_arguments<S: AsRef<str>>(argv: &[S]) -> bool {
    let given = argv
        .iter()
        .find_map(|arg| arg.as_ref().strip_prefix(THEME_ARGUMENT));
    given != Some("light")
}

/// Whether a window started drawn in Liquid glass, from its command line.
pub fn liquid_from_arguments<S: AsRef<str>>(argv: &[S]) -> bool {
    argv.iter()
        .find_map(|arg| arg.as_ref().strip_prefix(LOOK_ARGUMENT))
        == Some("liquid")
}

pub fn look_lede(look: LookChoice, platform: &str) -> &'static str {
    let windows = platform == "win32";
    match look {
        LookChoice::Liquid => {
            if windows {
                "The window on Windows’ glass, the sidebar on a floating panel. It shows your desktop through it, so it is brightest over a colourful one."
            } else {
                "The window on macOS’s glass, the sidebar on a floating panel. It shows your desktop through it, so it is brightest over a colourful one."
            }
        }
        LookChoice::Standard => {
            if windows {
                "Locust as it is drawn everywhere."
            } else {
                "Locust as it is drawn everywhere, with the sidebar on the Mac’s glass."
            }
        }
    }
}

pub fn ground_lede(ground: GlassGround) -> &'static str {
    match ground {
        GlassGround::Rainbow => {
            "Locust’s own rainbow, under the glass inside the window, so it glows the same over any desktop."
        }
        GlassGround::Desktop => "Whatever is behind the window: brightest over a colourful desktop.",
    }
}

pub fn read_theme_str(raw: Result<&str, ()>) -> ThemeChoice {
    let Ok(text) = raw else {
        return ThemeChoice::Dark;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return ThemeChoice::Dark;
    };
    ThemeChoice::from_str(val["theme"].as_str().unwrap_or("dark"))
}

fn appearance_from(value:&Value)->Result<AppearancePrefs,String>{
    if !value.is_object(){return Err("The saved appearance could not be read.".into());}
    Ok(AppearancePrefs {
        theme: ThemeChoice::from_str(value["theme"].as_str().unwrap_or("dark")),
        look: LookChoice::from_str(value["look"].as_str().unwrap_or("standard")),
        glass_ground: GlassGround::from_str(value["glassGround"].as_str().unwrap_or("desktop")),
    })
}
pub fn load_appearance_checked(store:&Store)->Result<AppearancePrefs,String>{
    appearance_from(&store.seeded_json("appearance.json",json!({"theme":"dark","look":"standard","glassGround":"desktop"}))?)
}
pub fn load_appearance(store: &Store) -> AppearancePrefs {
    load_appearance_checked(store).unwrap_or_default()
}

/// The native window changes one field on its settings worker. Hold the
/// process-shared file gate from the checked read through the atomic save,
/// so two desktop owners changing different fields cannot lose either.
pub fn change_appearance(store:&Store,change:impl FnOnce(&mut AppearancePrefs))->Result<AppearancePrefs,String>{
    let _lock=crate::shared_write::lock(store,"appearance.json")?;
    let mut file=store.seeded_json_locked("appearance.json",json!({"theme":"dark","look":"standard","glassGround":"desktop"}))?;
    let before=appearance_from(&file)?;
    let mut prefs=before;
    change(&mut prefs);
    // Only what changed is written: a value a newer version saved reads as the default here and is kept.
    if prefs.theme!=before.theme||file.get("theme").is_none(){file["theme"]=json!(prefs.theme.as_str());}
    if prefs.look!=before.look||file.get("look").is_none(){file["look"]=json!(prefs.look.as_str());}
    if prefs.glass_ground!=before.glass_ground||file.get("glassGround").is_none(){file["glassGround"]=json!(prefs.glass_ground.as_str());}
    store.save_json("appearance.json",&file)?;
    Ok(prefs)
}

/// Load appearance for startup, applying `first_theme` when this is a brand-new Linux profile.
pub fn load_appearance_for_platform(store: &Store, platform: &str) -> AppearancePrefs {
    let has_appearance =
        store.root().join("appearance.json").exists() || store.electron().join("appearance.json").exists();
    let has_teammates =
        store.root().join("teammates.json").exists() || store.electron().join("teammates.json").exists();
    let profile_is_new = !has_appearance && !has_teammates;
    if let Some(first) = first_theme(platform, profile_is_new) {
        let mut prefs = load_appearance(store);
        prefs.theme = first;
        let _ = save_appearance(store, prefs);
        return prefs;
    }
    load_appearance(store)
}

pub fn save_appearance(store: &Store, prefs: AppearancePrefs) -> Result<(), String> {
    // Keep another appearance field written by a newer native window.
    change_appearance(store, |current| *current = prefs).map(|_| ())
}

// Electron 44.7's WebContentsZoomController (web_contents_zoom_controller.cc:65–70)
// clamps a level to Chromium's displayable factor range. Keep the level so
// reaching a bound and stepping away from it does not round to the nearest half.
pub fn clamp_view_zoom(level: f64) -> f64 {
    if !level.is_finite() { return 0.0; }
    level.clamp(0.25_f64.log(1.2), 5.0_f64.log(1.2))
}

pub fn view_zoom_factor(level: f64) -> f32 {
    1.2_f64.powf(clamp_view_zoom(level)) as f32
}

/// Only the native appearance contains this preference. A read of an unused
/// feature must not create a file or import a Chromium Preferences file.
pub fn load_view_zoom(store: &Store) -> f64 {
    let Ok(path) = store.check(&store.root().join("appearance.json")) else { return 0.0 };
    std::fs::read(path).ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|file| file["nativeViewZoom"].as_f64())
        .map_or(0.0, clamp_view_zoom)
}

/// Write one field under the same gate as the other appearance writers.
pub fn save_view_zoom(store: &Store, level: f64) -> Result<(), String> {
    let _lock = crate::shared_write::lock(store, "appearance.json")?;
    let mut file = store.seeded_json_locked("appearance.json",json!({"theme":"dark","look":"standard","glassGround":"desktop"}))?;
    let fields = file.as_object_mut().ok_or("The saved appearance could not be read.")?;
    let level = clamp_view_zoom(level);
    if level == 0.0 {
        fields.remove("nativeViewZoom");
    } else {
        fields.insert("nativeViewZoom".into(), json!(level));
    }
    store.save_json("appearance.json", &file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct DropDir(std::path::PathBuf);
    impl Drop for DropDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_store() -> (DropDir, Store) {
        let root = std::env::temp_dir().join(format!(
            "locust-ws-{}",
            crate::native::uuid_v4().unwrap_or_else(|_| "test".into())
        ));
        let electron = root.join("electron");
        let native = root.join("native");
        fs::create_dir_all(&electron).unwrap();
        fs::create_dir_all(&native).unwrap();
        let store = Store::new(native, electron).unwrap();
        (DropDir(root), store)
    }

    /// Review 13 Dec: a settings write read teammates.json, changed its settings and wrote the whole file back with
    /// no lock, while a turn's end recorded its owner in the same file under people.rs's lock. The later write won
    /// and the other change was gone (a conversation that lost its teammate). Both now hold the one lock.
    /// Two loops that save without a pause can keep each other out for longer than a save waits (a slow Mac, 26 Dec).
    /// Such a save says no and changes nothing, so it is asked again; one that said yes must still be there at the end.
    #[test]
    fn a_settings_write_never_drops_an_owner_recorded_at_the_same_time() {
        fn until_let_in(mut save: impl FnMut() -> Result<(), String>) {
            for _ in 0..20 {
                match save() {
                    Ok(()) => return,
                    Err(said) => assert!(said.starts_with("Another Locust is saving this data."), "{said}"),
                }
            }
            panic!("a save was never let in");
        }
        let (_dir, store) = temp_store();
        crate::people::team(&store).unwrap();
        let owners = {
            let store = store.clone();
            std::thread::spawn(move || {
                for i in 0..120 {
                    until_let_in(|| crate::people::record_owner(&store, &format!("mission_{i}"), "tm_codec"));
                }
            })
        };
        for i in 0..120 {
            let mode = if i % 2 == 0 { "ask" } else { "auto" };
            until_let_in(|| write_settings(&store, &json!({ "memoryMode": mode })).map(|_| ()));
            until_let_in(|| save(&store, &load(&store).unwrap()));
        }
        owners.join().unwrap();
        let file = crate::people::team(&store).unwrap();
        let kept = file["missionOwners"].as_object().map_or(0, |o| o.len());
        assert_eq!(kept, 120, "every owner recorded while settings were written is still there");
    }

    // ipc.ts SETTINGS_A_BROWSER_MAY_CHANGE: a paired browser never grants itself anything, whatever it names.
    #[test]
    fn a_browsers_settings_change_keeps_only_what_grants_nothing() {
        let asked = json!({"replySize": "large", "memoryMode": "auto", "startIn": "auto", "relayUrl": "wss://relay.example.test",
            "checkCommand": "curl example.test", "sharedBrowser": true, "madeUpLater": 1});
        assert_eq!(settings_change_kept(&asked), json!({"replySize": "large", "memoryMode": "auto"}));
        for not_a_change in [json!(null), json!("auto"), json!([{"replySize": "large"}])] {
            assert_eq!(settings_change_kept(&not_a_change), json!({}));
        }
    }

    // teammate-store.ts:1160-1168: suggestions are read by their own rules on the way in, not only on the way out.
    #[test]
    fn a_settings_write_never_puts_a_malformed_suggestion_in_the_file() {
        let (_dir, store) = temp_store();
        let good = json!({"id": "ays_1", "text": "Prefers diffs.", "by": "Wren", "at": "2026-11-03T10:00:00.000Z"});
        let held = || crate::people::team(&store).unwrap()["settings"].get("aboutYouSuggestions").cloned();
        let mut wordy = good.clone();
        wordy["extra"] = json!("not a field of one");
        write_settings(&store, &json!({"aboutYouSuggestions": [wordy, {"id": "bad", "text": "x"}, "words"]})).unwrap();
        assert_eq!(held(), Some(json!([good])));
        write_settings(&store, &json!({"aboutYouSuggestions": [{"id": "bad", "text": "x"}]})).unwrap();
        assert_eq!(held(), None);
    }

    #[test]
    fn job225_the_native_fonts_survive_an_electron_settings_rewrite_and_legacy_browser_change() {
        let (_dir, store) = temp_store();
        assert_eq!((load(&store).unwrap().reply_font.as_str(), load(&store).unwrap().code_font.as_str()), ("figtree","geist"));
        assert!(!store.root().join(READING_FONTS_FILE).exists(), "the unpicked default creates no receipt");
        write_native_font(&store, "replyFont", "inter").unwrap();
        write_native_font(&store, "codeFont", "jetbrains").unwrap();
        write_native_font(&store, "replyFont", "atkinson").unwrap();
        // Electron's writer at teammate-store.ts:1102–1175 reconstructs
        // the known settings keys; parsedCodeFont only recognizes paper.
        let mut file = crate::people::team(&store).unwrap();
        assert!(file["settings"].get("replyFont").is_none());
        assert_ne!(file["settings"]["codeFont"], "jetbrains");
        file["settings"] = json!({"codeFont":"geist","replySize":"large","relay":true});
        store.save_json("teammates.json", &file).unwrap();
        let saved = load(&store).unwrap();
        assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str(),saved.reply_size.as_str()),("atkinson","jetbrains","large"));
        // The browser's old, allowed settings are still Electron-readable.
        // It cannot choose a new face or clear the native override.
        let asked = json!({"replyFont":"geist","codeFont":"atkinson","reading-fonts.json":{"replyFont":"inter"}});
        assert_eq!(settings_change_kept(&asked), json!({}));
        let (saved, public) = write_settings_read_back(&store,&settings_change_kept(&json!({"codeFont":"paper","replySize":"largest"}))).unwrap();
        assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str(),saved.reply_size.as_str()),("atkinson","jetbrains","largest"));
        assert_eq!(public["codeFont"], "paper");
        assert!(public.get("replyFont").is_none());
        let saved = write_native_font(&store,"codeFont","geist").unwrap();
        assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str()),("atkinson","geist"));
        assert_eq!(load(&store).unwrap().code_font,"geist");
        for value in CODE_FONTS {
            assert_eq!(write_native_font(&store,"codeFont",value).unwrap().code_font,*value);
        }
        for value in REPLY_FONTS {
            assert_eq!(write_native_font(&store,"replyFont",value).unwrap().reply_font,*value);
        }
    }

    #[test]
    fn job225_unknown_native_font_values_fall_back_without_erasing_another_saved_setting() {
        let (_dir,store)=temp_store();
        write_settings(&store,&json!({"codeFont":"paper","replySize":"largest"})).unwrap();
        store.save_json(READING_FONTS_FILE,&json!({"replyFont":"invented","codeFont":"unknown"})).unwrap();
        let saved=load(&store).unwrap();
        assert_eq!((saved.reply_font.as_str(),saved.code_font.as_str(),saved.reply_size.as_str()),("figtree","paper","largest"));
        std::fs::write(store.root().join(READING_FONTS_FILE),b"malformed").unwrap();
        assert_eq!(load(&store).unwrap().reply_font,"figtree");
        std::fs::write(store.root().join(READING_FONTS_FILE),vec![b'x';4097]).unwrap();
        assert_eq!(load(&store).unwrap().code_font,"paper");
        assert_eq!(write_native_font(&store,"replyFont","not-a-face").unwrap().reply_font,"figtree");
    }

    #[cfg(unix)]
    #[test]
    fn job225_foreign_or_fifo_font_receipt_is_not_opened() {
        let (_dir,store)=temp_store();
        let path=store.root().join(READING_FONTS_FILE);
        let elsewhere=store.electron().join("foreign-reader");
        std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        std::fs::write(&elsewhere,b"{\"replyFont\":\"inter\",\"codeFont\":\"jetbrains\"}").unwrap();
        std::os::unix::fs::symlink(&elsewhere,&path).unwrap();
        assert_eq!(load(&store).unwrap().reply_font,"figtree");
        std::fs::remove_file(&path).unwrap();
        use std::os::unix::ffi::OsStrExt;
        let name=std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe{libc::mkfifo(name.as_ptr(),0o600)},0);
        assert_eq!(load(&store).unwrap().code_font,"geist");
    }

    #[test]
    fn the_app_starts_with_the_saved_code_font_and_falls_back_to_geist_when_nothing_reads() {
        let (_dir, store) = temp_store();
        assert_eq!(startup_code_font(None), "geist");
        assert_eq!(startup_code_font(Some(&store)), "geist");
        let paper = WorkspaceSettings { code_font: "paper".into(), ..WorkspaceSettings::default() };
        save(&store, &paper).unwrap();
        assert_eq!(startup_code_font(Some(&store)), "paper");
        let file = _dir.0.join("native").join("teammates.json");
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(startup_code_font(Some(&store)), "geist");
    }

    #[test]
    fn reads_normal_until_verbose_was_chosen_and_ignores_anything_else() {
        let (_dir, store) = temp_store();
        assert_eq!(startup_transcript_view(Some(&store)), "normal");
        let verbose = WorkspaceSettings { transcript_view: "verbose".into(), ..WorkspaceSettings::default() };
        save(&store, &verbose).unwrap();
        assert_eq!(startup_transcript_view(Some(&store)), "verbose");
        assert!(load(&store).unwrap().verbose());
        let loud = parse_settings(&json!({"transcriptView": "loud"}));
        assert_eq!(loud.transcript_view, "normal");
        assert!(!loud.verbose());
    }

    #[test]
    fn stays_usable_when_storage_refuses() {
        let (dir, store) = temp_store();
        assert_eq!(startup_transcript_view(None), "normal");
        let file = dir.0.join("native").join("teammates.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(startup_transcript_view(Some(&store)), "normal");
        let verbose = WorkspaceSettings { transcript_view: "verbose".into(), ..WorkspaceSettings::default() };
        // A save that cannot read the file says so and does not panic; the choice still holds for this moment.
        let _ = save(&store, &verbose);
        assert!(verbose.verbose());
    }

    #[test]
    fn defaults_match_electron() {
        let s = parse_settings(&json!({}));
        assert_eq!(s, WorkspaceSettings::default());
        assert!(s.relay);
        assert_eq!(s.relay_hop_cap, 12);
        assert_eq!(s.memory_mode, "auto");
        assert!(s.terminal_faces);
        assert!(s.keep_a_todo_list);
    }

    #[test]
    fn hop_cap_clamps_and_terminal_faces_false_only() {
        let s = parse_settings(&json!({"relayHopCap": 99, "terminalFaces": false}));
        assert_eq!(s.relay_hop_cap, 12);
        assert!(!s.terminal_faces);
        let s = parse_settings(&json!({"relayHopCap": 4}));
        assert_eq!(s.relay_hop_cap, 4);
    }

    #[test]
    fn the_code_font_is_geist_unless_paper_is_written_and_is_kept_when_saved() {
        assert_eq!(parse_settings(&json!({})).code_font, "geist");
        assert_eq!(parse_settings(&json!({"codeFont": "paper"})).code_font, "paper");
        assert_eq!(parse_settings(&json!({"codeFont": "comic"})).code_font, "geist");
        let mut s = WorkspaceSettings::default();
        s.code_font = "paper".into();
        assert_eq!(settings_to_json(&s)["codeFont"], "paper");
    }

    #[test]
    fn workspace_id_stable() {
        let a = workspace_id_for(Path::new("/tmp/demo"));
        let b = workspace_id_for(Path::new("/tmp/demo"));
        assert_eq!(a, b);
        assert!(a.starts_with("ws_"));
        assert_eq!(a.len(), 35);
    }

    #[test]
    fn load_save_round_trip_preserves_teammates() {
        let (_dir, store) = temp_store();
        store
            .save_json(
                "teammates.json",
                &json!({
                    "schemaVersion": 1,
                    "teammates": [{"teammateId":"tm_1","name":"Codec","role":"Custom","hue":"lime","createdAt":"2026-01-01T00:00:00.000Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
                    "missionOwners": {},
                    "settings": {"swarm": true, "aboutYouSuggestions": [{"id":"ays_1","text":"Keep it short."}]}
                }),
            )
            .unwrap();
        // An old file's `swarm` (cut in Electron 0.880) loads and is simply not a setting.
        let mut settings = load(&store).unwrap();
        settings.auto_mode = true;
        settings.memory_mode = "ask".into();
        save(&store, &settings).unwrap();
        let file = crate::people::team(&store).unwrap();
        assert_eq!(file["teammates"][0]["name"], "Codec");
        assert_eq!(file["settings"]["autoMode"], true);
        assert_eq!(file["settings"]["memoryMode"], "ask");
        assert_eq!(
            file["settings"]["aboutYouSuggestions"][0]["text"],
            "Keep it short."
        );
    }

    #[test]
    fn appearance_seed_and_theme_words() {
        let (_dir, store) = temp_store();
        assert_eq!(load_theme(&store), ThemeChoice::Dark);
        save_theme(&store, ThemeChoice::Light).unwrap();
        assert_eq!(load_theme(&store), ThemeChoice::Light);
        assert_eq!(
            theme_lede(ThemeChoice::Dark, None),
            "Dark. Locust as it was first drawn."
        );
        assert!(theme_lede(ThemeChoice::System, Some(false)).contains("light now"));
    }

    #[test]
    fn saved_theme_defaults_and_reads_persons_choice() {
        assert_eq!(read_theme_str(Err(())), ThemeChoice::Dark);
        assert_eq!(read_theme_str(Ok("not json")), ThemeChoice::Dark);
        assert_eq!(read_theme_str(Ok(r#"{"theme":"sepia"}"#)), ThemeChoice::Dark);
        assert_eq!(read_theme_str(Ok(r#"{"theme":"light"}"#)), ThemeChoice::Light);
        assert_eq!(read_theme_str(Ok(r#"{"theme":"system"}"#)), ThemeChoice::System);
    }

    #[test]
    fn first_theme_starts_system_only_on_new_linux_profile() {
        assert_eq!(first_theme("linux", true), Some(ThemeChoice::System));
        assert_eq!(first_theme("linux", false), None);
        assert_eq!(first_theme("win32", true), None);
        assert_eq!(first_theme("darwin", true), None);

        let (_dir, store) = temp_store();
        let prefs = load_appearance_for_platform(&store, "linux");
        assert_eq!(prefs.theme, ThemeChoice::System);
    }

    #[test]
    fn theme_resolution_window_ground_and_cli_args() {
        assert!(resolved_theme(ThemeChoice::System, true));
        assert!(!resolved_theme(ThemeChoice::System, false));
        assert!(!resolved_theme(ThemeChoice::Light, true));
        assert!(resolved_theme(ThemeChoice::Dark, false));

        assert_eq!(window_ground(true), "#090a0c");
        assert_eq!(window_ground(false), "#f3f2ee");

        assert!(!theme_from_arguments(&["locust", "--locust-theme=light"]));
        assert!(theme_from_arguments(&["locust", "--locust-theme=dark"]));
        assert!(theme_from_arguments(&["locust", "--locust-theme=chartreuse"]));
        assert!(theme_from_arguments(&["locust"]));
        assert!(liquid_from_arguments(&["locust", "--locust-look=liquid"]));
        assert!(!liquid_from_arguments(&["locust", "--locust-look=standard"]));
    }

    #[test]
    fn theme_and_look_ledes_match_electron() {
        assert_eq!(
            theme_lede(ThemeChoice::Dark, Some(true)),
            "Dark. Locust as it was first drawn."
        );
        assert_eq!(
            theme_lede(ThemeChoice::Light, Some(false)),
            "Light. For a bright room, or a desktop that is light."
        );
        assert_eq!(
            theme_lede(ThemeChoice::System, Some(false)),
            "Matches your computer, and changes when it does. It is light now."
        );
        assert_eq!(
            theme_lede(ThemeChoice::System, Some(true)),
            "Matches your computer, and changes when it does. It is dark now."
        );
        assert_eq!(
            theme_lede(ThemeChoice::System, None),
            "Matches your computer, and changes when it does. It is dark now."
        );

        assert!(look_lede(LookChoice::Liquid, "darwin").contains("macOS’s glass"));
        assert!(look_lede(LookChoice::Liquid, "win32").contains("Windows’ glass"));
        assert!(look_lede(LookChoice::Liquid, "darwin").contains("desktop"));
        assert!(look_lede(LookChoice::Standard, "darwin").contains("everywhere"));
        assert!(!look_lede(LookChoice::Standard, "win32").contains("Mac"));
        assert!(ground_lede(GlassGround::Rainbow).contains("rainbow"));
        assert!(ground_lede(GlassGround::Desktop).contains("behind the window"));
    }

    #[test]
    fn says_what_each_look_is_and_that_liquid_glass_shows_the_desktop_through_it() {
        assert!(look_lede(LookChoice::Liquid, "darwin").contains("glass"));
        assert!(look_lede(LookChoice::Liquid, "darwin").contains("desktop"));
        assert!(look_lede(LookChoice::Standard, "darwin").contains("everywhere"));
    }

    #[test]
    fn says_windows_glass_on_a_windows_11_pc_0_864_and_macoss_on_a_mac() {
        assert!(look_lede(LookChoice::Liquid, "win32").contains("Windows\u{2019} glass"));
        assert!(look_lede(LookChoice::Liquid, "darwin").contains("macOS\u{2019}s glass"));
        assert!(!look_lede(LookChoice::Standard, "win32").contains("Mac"));
    }

    #[test]
    fn job245_b_view_zoom_read_does_not_seed_and_keeps_other_appearance_fields() {
        use std::sync::atomic::{AtomicUsize,Ordering};
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-job245-zoom-core-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        let _dir=DropDir(root.clone());
        let store=Store::new(root.join("native"),root.join("electron")).unwrap();
        let path = store.root().join("appearance.json");
        assert!(!path.exists());
        assert_eq!(load_view_zoom(&store), 0.0);
        assert!(!path.exists(), "before a zoom press no new file is written");
        store.save_json("appearance.json", &json!({"theme":"dark","extraFixture":true})).unwrap();
        save_view_zoom(&store, 1.5).unwrap();
        assert_eq!(load_view_zoom(&store), 1.5);
        save_theme(&store, ThemeChoice::Light).unwrap();
        save_appearance(&store, AppearancePrefs { theme: ThemeChoice::Light, ..Default::default() }).unwrap();
        assert_eq!(load_view_zoom(&store), 1.5);
        let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["extraFixture"], true);
        save_view_zoom(&store, 0.0).unwrap();
        let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(value.get("nativeViewZoom").is_none());
        assert_eq!(value["theme"], "light");
        let unreadable = b"not a JSON object";
        std::fs::write(&path, unreadable).unwrap();
        assert_eq!(load_view_zoom(&store), 0.0);
        assert!(save_view_zoom(&store, 1.0).is_err(), "a damaged preference is not an empty file");
        assert_eq!(std::fs::read(path).unwrap(), unreadable);
    }

    #[test]
    fn job259_an_ordinary_appearance_save_keeps_a_valid_json_but_wrong_shaped_file() {
        let root = std::env::temp_dir().join(format!(
            "locust-job259-appearance-{}", crate::invariants::unique_nanos()
        ));
        let _dir = DropDir(root.clone());
        fs::create_dir_all(root.join("native")).unwrap();
        fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let path = store.root().join("appearance.json");
        // Neither JSON null nor an array is a stored preference object. The same actual
        // writer the window uses must refuse both, without replacing their bytes.
        for damaged in [b"null\n".as_slice(), b"[]\n".as_slice()] {
            fs::write(&path, damaged).unwrap();
            let result = change_appearance(&store, |prefs| prefs.theme = ThemeChoice::Light);
            assert_eq!(result.unwrap_err(), "The saved appearance could not be read.");
            assert_eq!(fs::read(&path).unwrap(), damaged);
            assert_eq!(
                load_appearance_checked(&store).unwrap_err(),
                "The saved appearance could not be read."
            );
            assert_eq!(fs::read(&path).unwrap(), damaged);
        }
        // A real edit of a repaired ordinary object works and does not discard
        // other settings (including a field a newer app might have written).
        store.save_json("appearance.json", &json!({
            "theme": "dark", "look": "liquid", "glassGround": "rainbow",
            "extraFixture": true
        })).unwrap();
        let saved = change_appearance(&store, |prefs| prefs.theme = ThemeChoice::Light).unwrap();
        assert_eq!(saved.theme, ThemeChoice::Light);
        assert_eq!(saved.look, LookChoice::Liquid);
        assert_eq!(saved.glass_ground, GlassGround::Rainbow);
        assert_eq!(load_appearance_checked(&store).unwrap(), saved);
        let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(file, json!({
            "theme": "light", "look": "liquid", "glassGround": "rainbow",
            "extraFixture": true
        }));
    }

    #[test]
    fn save_appearance_keeps_all_fields_together() {
        let (_dir, store) = temp_store();
        let prefs = AppearancePrefs {
            theme: ThemeChoice::Light,
            look: LookChoice::Liquid,
            glass_ground: GlassGround::Rainbow,
        };
        save_appearance(&store, prefs).unwrap();
        assert_eq!(load_appearance(&store), prefs);
    }
}

#[cfg(test)]
#[path = "workspace_settings_reply_size_tests.rs"]
mod workspace_settings_reply_size_tests;

#[cfg(test)]
#[path = "check_command_127_cases.rs"]
mod check_command_127_cases;

#[cfg(test)]
mod job225_appearance_gate_tests {
    use super::*;
    use std::{sync::mpsc,time::Duration};

    #[test]
    fn job225_two_appearance_writers_keep_each_others_field_under_the_same_file_gate(){
        let root=std::env::temp_dir().join(format!("locust-appearance-{}",crate::invariants::unique_nanos()));
        let store=Store::new(root.join("native"),root.join("electron")).unwrap();
        save_appearance(&store,AppearancePrefs::default()).unwrap();
        let (entered,active)=mpsc::channel();let (release,held)=mpsc::channel();
        let first=store.clone();
        let a=std::thread::spawn(move||change_appearance(&first,|prefs|{
            prefs.theme=ThemeChoice::Light;
            entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        active.recv_timeout(Duration::from_secs(30)).unwrap();
        let (event,see)=mpsc::channel();let other=store.clone();
        let b=std::thread::spawn(move||{
            let report=event.clone();
            crate::shared_write::on_contention_for_test(move||{report.send("waiting").unwrap();});
            let result=change_appearance(&other,|prefs|prefs.look=LookChoice::Liquid);
            event.send("finished").unwrap();
            result
        });
        let first_event=see.recv_timeout(Duration::from_secs(30));
        release.send(()).unwrap();
        a.join().unwrap().unwrap();b.join().unwrap().unwrap();
        assert_eq!(first_event.unwrap(),"waiting","the second real writer must hold the same file gate");
        let saved=load_appearance_checked(&store).unwrap();
        assert_eq!((saved.theme,saved.look),(ThemeChoice::Light,LookChoice::Liquid));
        std::fs::remove_dir_all(root).unwrap();
    }
}

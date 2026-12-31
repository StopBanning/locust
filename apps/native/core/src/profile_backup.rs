//! BACK UP AND RESTORE (Electron `main/profile-backup.ts`; PARITY row 115).
//!
//! A backup is a new folder, `Locust backup YYYY-MM-DD HHMM`, holding a copy of
//! the profile's own files under `profile/` and a manifest (`locust-backup.json`)
//! written LAST, so a folder without one is a backup that did not finish. Every
//! copied file is named in the manifest with its size and SHA-256, read back
//! from the copy.
//!
//! What it carries is named, one file and one folder at a time, never
//! "everything but": a store added later is left out until it is classified
//! here, so nothing new is copied without a decision. Own-model keys and
//! anything in the keychain are never carried.
//!
//! A restore is read by the same reader as the preview, and refused when the
//! manifest is missing, a file does not match its hash, the backup came from a
//! newer Locust, or a run is going. It is not applied while the app holds its
//! stores in memory: the request is written to `pending-restore.json`, the app
//! restarts, and the restore is applied at the next start before any store is
//! read. What it replaces is moved aside inside the profile (`before-restore-...`),
//! never deleted.

use chrono::{DateTime, Local, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const BACKUP_SCHEMA: u32 = 1;
pub const BACKUP_MANIFEST: &str = "locust-backup.json";
/// The restore asked for, written by the request, applied and removed at the next start.
pub const PENDING_RESTORE_FILE: &str = "pending-restore.json";
/// What the last restore did, kept until the window has said so once.
pub const LAST_RESTORE_FILE: &str = "last-restore.json";
/// Where a restore that is being applied writes how far it is, so one that is cut off can be undone at the next start.
const RESTORING_FILE: &str = "restoring.json";
/// Where each conversation with a Kilo teammate keeps Kilo's own data.
pub const KILO_CONVERSATIONS_FOLDER: &str = "kilo-conversations";

/// The files a backup carries: the person's setup.
pub const BACKED_UP_FILES: &[&str] = &[
    "teammates.json",
    "routines.json",
    "memories.json",
    "approval-rules.json",
    "groups.json",
    "rooms.json",
    "compares.json",
    "folders.json",
    "pets-removed.json",
    "calls.json",
    "scout.json",
    "scout-looks.json",
    // Usage carried from another computer (usage-carried.ts, 0.849): numbers only, and carrying them is its purpose.
    // Electron backs it up nowhere and lists it nowhere; here every kept file is one or the other.
    "usage-carried.jsonl",
    "issue-origins.json",
    "panel-runs.json",
    "conversation-names.json",
    "conversation-names-told.json",
    "appearance.json",
    crate::workspace_settings::READING_FONTS_FILE,
    "folder-cautions.json",
    "tune-lessons.json",
];

/// The folders a backup carries: conversations, rooms, pets, and skills.
pub const BACKED_UP_FOLDERS: &[&str] = &[
    "mission-ledger",
    "workroom",
    "pets",
    "skill-library",
    "teammate-skills",
];

/// Never copied out of a folder a backup carries: the ledger's write probe (profile-backup.ts NEVER_COPIED).
const NEVER_COPIED: &[&str] = &[".writable"];
/// Undo copies an older native build kept inside the ledger folder: machine-local, and they can hold a `.env`. Only
/// that one folder is left out; a person's own folder of the same name elsewhere (a skill's) is carried.
const OLD_UNDO_COPIES: &str = "mission-ledger/checkpoints";

/// What a backup never carries, and why — in the manifest, so a backup says what it is not.
pub const LEFT_OUT: &[(&str, &str)] = &[
    ("routine-hooks.json", "private link passwords and collected webhook data: tied to this computer and never backed up"),
    ("brief-sessions.json", "what this computer's agent sessions were already told: tied to those sessions, and a missing record only means a full brief"),
    ("claude-context-launches.json", "machine-local flags for context inspection: recorded again by the next Claude turn"),
    ("conversation-references.json", "reference folders belong to this machine: choose them again after a restore"),
    ("reference-repositories", "shallow reference copies: downloaded again after choosing a repository"),
    ("reference-trash", "recoverable old reference copies on this machine, never permanently deleted by reference cleanup"),
    ("agent-accounts", "added agent homes and sign-ins: they stay on this machine and are never copied into a backup"),
    ("locust-mcp-connection.json", "the local MCP server token and address: they belong to this computer’s account and are minted again"),
    ("locust-mcp.json", "whether other AI apps can use Locust on this machine: enable again after a restore"),
    ("phone.json", "the key your phone on the home network was paired with: it belongs to this machine, so pair again after a restore"),
    ("phone-relay.json", "this computer's keys and the phones paired with it through Locust's relay: they belong to this machine, so pair again after a restore (0.826)"),
    ("voice-call-mcp", "a voice call's own token for handing work to teammates: minted again for every call (0.739)"),
    ("voice-call.json", "the voice Talk speaks in, and the keys that start it from any app: preferences, picked again in a moment after a restore (0.745, 0.755)"),
    ("voice-previews", "the greeting each voice gave the first time it was played: made again by playing it (0.751)"),
    ("reply-pages", "pages from replies, written from the reply again whenever it is opened"),
    ("claude-app.json", "when Locust last changed the Claude app's settings on this machine, to say whether Claude needs a restart (0.741)"),
    ("own-models.json", "your own model keys: this computer locks them to your account, so add them again after a restore"),
    ("voice-settings.json", "your voice API key and consent: this computer locks the key to your account, so choose voice typing again after a restore"),
    ("claude-cloud.json", "cloud sessions, which belong to this machine and its sign-in"),
    ("cloud-tasks.json", "cloud tasks, which belong to this machine and its sign-in"),
    ("codex-cloud-turns.json", "which Codex Cloud tasks Locust is following, which belong to this machine and its sign-in"),
    ("cloud-turns.json", "turns sent to your cloud computer, which name this machine's folders: their changes stay on the codespace, on GitHub (0.761)"),
    ("cloud-computers.json", "which of your codespaces Locust made, for which repository: the computers stay on GitHub, and a restore on another machine finds them again there (0.761)"),
    ("brief-sessions.json", "each agent's own session names, which do not carry to another machine"),
    (KILO_CONVERSATIONS_FOLDER, "Kilo's own record of each conversation with a Kilo teammate: it stays on this machine, and after a restore a reply starts a new Kilo session, told what was said before (0.845)"),
    ("runtime-commands.json", "where each AI agent is installed on this machine"),
    ("runtime-facts.json", "what was found out about the AI agents installed here"),
    ("runtime-updates.json", "the agent updates this machine installed"),
    ("cursor-connector-holds.json", "this machine's Cursor settings, held while Locust runs it"),
    ("cursor-default-model.json", "this machine's Cursor default model, kept to put back"),
    ("terminal-imports.json", "conversations already brought in from this machine's terminal"),
    ("usage-readings.json", "usage read from this machine's accounts"),
    ("memory-recall-cache.json", "a cache that rebuilds itself"),
    ("voice", "voice typing's engine and model, downloaded again when it is next used"),
    ("claude-background.json", "Claude turns running in the background on this computer, which Claude Code keeps"),
    ("claude-skills", "skills copied for runs in progress, made again for each run"),
    ("run-skills", "skills copied for Codex and OpenCode runs in progress, made again for each run"),
    ("checkpoints", "copies of your folders from before each turn, for Undo: they belong to the folders on this machine, and can hold files like .env"),
    ("routine-copies", "the copies routines work in, and what their last runs changed there: they belong to the folders on this machine, and can hold files like .env (Electron keeps them outside its profile)"),
    ("queued-messages.json", "messages waiting to send from here: a restore never sends anything"),
    ("away.json", "what happened while this machine was away"),
    ("seen-version.json", "which version this machine last showed"),
    ("keychain-opened.json", "which version last opened this machine's keychain"),
    ("update-lane.json", "this machine's update choice"),
    ("window.json", "this machine's window size and place"),
    ("workspace.json", "the folder this machine last had open"),
    ("background.json", "whether Locust keeps running on this machine"),
    ("locust-errors.log", "this machine's error log"),
    ("pets-cache", "a cache that rebuilds itself"),
    ("mac-updates", "a Mac update being downloaded"),
    ("dictionaries", "the spelling dictionary this machine downloaded"),
    ("discord.json", "your Discord bot and the account paired with it: this computer locks the bot token to your account, so set Discord up again after a restore"),
    ("slack.json", "your Slack app and the person paired with it: this computer locks its tokens to your account, so set Slack up again after a restore"),
    ("telegram.json", "your Telegram bot and the chat paired with it: this computer locks the bot token to your account, so set Telegram up again after a restore"),
    ("remote-mcp.json", "the apps let in from anywhere, and their keys: they belong to this computer's room on the relay, so turn Use from anywhere on and allow each app again"),
    ("acp-agents.json", "your own agents, which name programs installed on this computer: add them again after a restore"),
    ("teammate-keys.json", "each teammate's keys: this computer locks them to your account, so add them again after a restore"),
    ("awake.json", "whether Locust keeps this computer awake"),
    ("scout-away.json", "Scout's looks while this computer is off: its key belongs to this computer's room on the relay, so turn it on again"),
    (PENDING_RESTORE_FILE, "a restore's own note of what to restore when Locust next starts"),
    (LAST_RESTORE_FILE, "a restore's own note of how it went, read once"),
    (RESTORING_FILE, "a restore's own note of how far it is, gone when it has finished"),
    ("account-copies", "a copy brought from another computer, opened here before the restore applies it: brought again if needed"),
    ("account-sync.json", "whether this computer syncs, and the key its copy is sealed with, locked by this computer: sign in and turn sync on again after a restore"),
    ("profile-sync.json", "what this computer last sent to its sealed copy on Locust's relay: the next sync works it out again"),
    // Native-only files/folders in the native data directory:
    ("guard", "command guard hooks and settings generated for runs on this computer"),
    ("buddy-hook-header", "Locust Buddy's token for the hooks Claude Code runs on this computer: a new one is made when the buddy is set up again after a restore"),
    ("routine-arrivals.json", "machine-local settled file arrivals and consumed receipt identities"),
    ("routine-arrival-owner.lock", "the routine collector and runner lease on this computer"),
    ("routine-hooks-write.lock", "the routine link receipt writer lock on this computer"),
    ("engine.lock", "the shared engine process lock on this computer"),
    ("scout.json.lock", "the shared Scout receipt writer lock on this computer"),
    ("scout-looks.json.lock", "the shared Scout look-log writer lock on this computer"),
    ("scout-actions.lock", "the shared Scout card-action gate on this computer"),
    ("scout-look.lock", "the shared Scout look gate on this computer"),
    ("scout-preparing.lock", "the shared Scout fix-preparation gate on this computer"),
    ("compare-operations", "the worker locks of comparisons in progress on this computer"),
    ("compares-write.lock", "the shared comparison receipt writer lock on this computer"),
    ("own-models.json.lock", "the shared own-models writer lock on this computer"),
    ("folder-writes", "the locks of folders a kept copy's changes are going into on this computer"),
    ("queue-dispatch", "the live queued Send receipt leases on this computer"),
    ("folders.json.lock", "the shared folder registry writer lock on this computer"),
    ("restored-folder-plan.json", "the local receipt of a partially applied restored-folder move"),
    ("restored-folder-plan.json.lock", "the shared restored-folder plan writer lock on this computer"),
    ("routine-operations", "the locks of routines being started, kept or discarded on this computer"),
    ("restored-folder-operations", "the local folder admission leases for restore operations"),
    ("appearance.json.lock", "the shared native Appearance preference transaction lock on this computer"),
    ("queued-messages.json.lock", "the queue’s OS-held transaction lock: not part of saved messages"),
    ("phone-alert-recipient.lock", "this window’s temporary phone alert receipt: the next window takes its own lease"),
    ("engine.sock", "the shared engine process socket on this computer"),
    ("engine.log", "the shared engine process log on this computer"),
    (crate::window_run::DIRECTORY, "temporary records of Locust window processes on this computer"),
    (".locust", "pasted or attached files kept for conversations on this computer"),
    ("panel-runs", "internal store root for commit and walkthrough panel runs on this computer"),
    ("watched_pull_requests.json", "pull requests watched on this computer's GitHub CLI: watched again when opened"),
    ("skills.json", "native skill index rebuilt from the skill folders"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupCounts {
    pub teammates: usize,
    pub routines: usize,
    pub memories: usize,
    pub rules: usize,
    pub groups: usize,
    pub rooms: usize,
    pub compares: usize,
    pub folders: usize,
    pub conversations: usize,
}

impl BackupCounts {
    pub fn to_json(&self) -> Value {
        json!({
            "teammates": self.teammates,
            "routines": self.routines,
            "memories": self.memories,
            "rules": self.rules,
            "groups": self.groups,
            "rooms": self.rooms,
            "compares": self.compares,
            "folders": self.folders,
            "conversations": self.conversations,
        })
    }

    pub fn from_json(v: &Value) -> Self {
        let get = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
        Self {
            teammates: get("teammates"),
            routines: get("routines"),
            memories: get("memories"),
            rules: get("rules"),
            groups: get("groups"),
            rooms: get("rooms"),
            compares: get("compares"),
            folders: get("folders"),
            conversations: get("conversations"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupFileEntry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupManifest {
    pub schema: u32,
    pub app: String,
    pub app_version: String,
    pub created_at: String,
    pub counts: BackupCounts,
    pub files: Vec<BackupFileEntry>,
    pub left_out: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWritten {
    pub folder: PathBuf,
    pub counts: BackupCounts,
    pub bytes: u64,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupReading {
    pub folder: PathBuf,
    pub manifest: BackupManifest,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreOutcome {
    pub ok: bool,
    pub folder: String,
    pub at: String,
    pub aside: Option<String>,
    pub counts: Option<BackupCounts>,
    pub reason: Option<String>,
}

impl RestoreOutcome {
    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("ok".into(), Value::Bool(self.ok));
        obj.insert("folder".into(), Value::String(self.folder.clone()));
        obj.insert("at".into(), Value::String(self.at.clone()));
        if let Some(aside) = &self.aside {
            obj.insert("aside".into(), Value::String(aside.clone()));
        }
        if let Some(counts) = &self.counts {
            obj.insert("counts".into(), counts.to_json());
        }
        if let Some(reason) = &self.reason {
            obj.insert("reason".into(), Value::String(reason.clone()));
        }
        Value::Object(obj)
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        Some(Self {
            ok: obj.get("ok")?.as_bool()?,
            folder: obj.get("folder")?.as_str()?.to_owned(),
            at: obj.get("at")?.as_str()?.to_owned(),
            aside: obj.get("aside").and_then(Value::as_str).map(str::to_owned),
            counts: obj.get("counts").map(BackupCounts::from_json),
            reason: obj.get("reason").and_then(Value::as_str).map(str::to_owned),
        })
    }
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    let digest = Sha256::digest(&bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

fn list_length(path: &Path, key: &str) -> usize {
    let Ok(text) = fs::read_to_string(path) else {
        return 0;
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return 0;
    };
    val.get(key)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0)
}

/// What a profile holds, by the person's own nouns.
pub fn count_profile(root: &Path) -> BackupCounts {
    let conversations = fs::read_dir(root.join("mission-ledger"))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.file_name().to_str().is_some_and(|n| n.ends_with(".jsonl"))
        })
        .count();
    BackupCounts {
        teammates: list_length(&root.join("teammates.json"), "teammates"),
        routines: list_length(&root.join("routines.json"), "routines"),
        memories: list_length(&root.join("memories.json"), "memories"),
        rules: list_length(&root.join("approval-rules.json"), "rules"),
        groups: list_length(&root.join("groups.json"), "groups"),
        rooms: list_length(&root.join("rooms.json"), "rooms"),
        compares: list_length(&root.join("compares.json"), "compares"),
        folders: list_length(&root.join("folders.json"), "folders"),
        conversations,
    }
}

/// Every file under `folder/base`, relative to `folder`, with forward slashes; the never-copied left out. A folder that
/// is not there holds nothing; one that is there and cannot be read is an error, never an empty one.
pub fn files_under(folder: &Path, base: &str) -> io::Result<Vec<String>> {
    let dir = if base.is_empty() {
        folder.to_path_buf()
    } else {
        folder.join(base)
    };
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io::Error::new(e.kind(), format!("{base}: {e}"))),
    };
    let mut found = Vec::new();
    let mut sorted = entries.collect::<io::Result<Vec<_>>>()?;
    sorted.sort_by_key(|e| e.file_name());
    for entry in sorted {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if NEVER_COPIED.contains(&name.as_str()) {
            continue;
        }
        let rel = if base.is_empty() {
            name
        } else {
            format!("{base}/{name}")
        };
        if rel == OLD_UNDO_COPIES {
            continue;
        }
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            // Gone since the folder was read.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if ft.is_dir() {
            found.extend(files_under(folder, &rel)?);
        } else if ft.is_file() {
            found.push(rel);
        }
    }
    Ok(found)
}

/// The profile files a backup carries, relative to the profile, that exist.
pub fn carried_files(profile: &Path) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    for name in BACKED_UP_FILES {
        if profile.join(name).is_file() {
            files.push((*name).to_owned());
        }
    }
    for name in BACKED_UP_FOLDERS {
        files.extend(files_under(profile, name)?);
    }
    Ok(files)
}

/// `Locust backup 2026-10-04 2015`, the person's own clock: a folder name they will read.
pub fn backup_folder_name(at: DateTime<Local>) -> String {
    format!("Locust backup {}", at.format("%Y-%m-%d %H%M"))
}

/// A NEW backup folder in `parent`, the copy and its manifest. Never writes into
/// an existing folder: a name already taken is refused, not overwritten.
pub fn write_backup(
    profile: &Path,
    parent: &Path,
    app_version: &str,
    now: DateTime<Local>,
) -> Result<BackupWritten, String> {
    write_backup_with_copy(profile, parent, app_version, now, |from, to| fs::copy(from, to).map(|_| ()))
}

fn write_backup_with_copy(
    profile: &Path,
    parent: &Path,
    app_version: &str,
    now: DateTime<Local>,
    mut copy: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<BackupWritten, String> {
    if !parent.exists() {
        return Err("That folder could not be found.".into());
    }
    let name = backup_folder_name(now);
    let folder = parent.join(&name);
    // Made, not only looked for: of two backups begun in one minute, the one that fails takes its folder away again.
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!("A backup named \"{name}\" is already there. Try again in a minute."));
        }
        Err(e) => return Err(format!("The backup could not be written: {e}")),
    }

    let result: io::Result<BackupWritten> = (|| {
        let mut entries = Vec::new();
        let mut bytes = 0u64;
        for rel in carried_files(profile)? {
            let mut from = profile.to_path_buf();
            let mut to = folder.join("profile");
            for part in rel.split('/') {
                from.push(part);
                to.push(part);
            }
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir)?;
            }
            match copy(&from, &to) {
                Ok(()) => {}
                // A conversation deleted since the list was made is not in this backup, as it is not in a sync.
                Err(e) if e.kind() == io::ErrorKind::NotFound && !from.exists() => continue,
                Err(e) => return Err(e),
            }
            // Read back from the COPY: the manifest vouches for what is in the backup, not what was meant to be.
            let size = fs::metadata(&to)?.len();
            let digest = sha256_file(&to)?;
            entries.push(BackupFileEntry {
                path: rel,
                bytes: size,
                sha256: digest,
            });
            bytes += size;
        }
        let counts = count_profile(&folder.join("profile"));
        let left_out: Vec<String> = LEFT_OUT.iter().map(|(k, _)| (*k).to_owned()).collect();
        let manifest = json!({
            "schema": BACKUP_SCHEMA,
            "app": "Locust",
            "appVersion": app_version,
            "createdAt": now.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "counts": counts.to_json(),
            "files": entries.iter().map(|e| json!({
                "path": e.path,
                "bytes": e.bytes,
                "sha256": e.sha256,
            })).collect::<Vec<_>>(),
            "leftOut": left_out,
        });
        // Last: a folder with no manifest is a backup that did not finish, and the reader says so.
        let body = format!("{}\n", serde_json::to_string_pretty(&manifest).map_err(io::Error::other)?);
        fs::write(folder.join(BACKUP_MANIFEST), body)?;
        Ok(BackupWritten {
            folder: folder.clone(),
            counts,
            bytes,
            files: entries.len(),
        })
    })();

    result.map_err(|e| {
        // Ours alone: it was not there when this backup began. Left behind, it would refuse the next try by its name.
        let _ = fs::remove_dir_all(&folder);
        format!("The backup could not be written: {e}")
    })
}

/// Compare two `major.minor.patch` versions; a part that is not a number counts as 0.
pub fn compare_versions(left: &str, right: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|part| {
                let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse::<u64>().unwrap_or(0)
            })
            .collect()
    };
    let a = parse(left);
    let b = parse(right);
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        match av.cmp(&bv) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

/// Whether a path in a manifest leads out of the folder it is read into. On Windows `\` and `:` inside a name lead to
/// another place too; elsewhere they are letters in a file's own name.
pub(crate) fn leads_out(path: &str, windows: bool) -> bool {
    path.split('/').any(|part| part == ".." || part.is_empty() || (windows && part.contains(['\\', ':'])))
}

/// Whether a path in a manifest is one a backup carries: a named file, or under a named folder.
pub fn carries(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or("");
    BACKED_UP_FILES.contains(&path) || BACKED_UP_FOLDERS.contains(&first)
}

/// THE READER, for the preview and the restore alike: the manifest, then every
/// file it names, by size and hash. The first thing wrong is the reason.
pub fn read_backup(folder: &Path, app_version: &str) -> Result<BackupReading, String> {
    let raw = fs::read_to_string(folder.join(BACKUP_MANIFEST)).map_err(|_| {
        "This folder is not a Locust backup, or the backup did not finish: it has no locust-backup.json.".to_owned()
    })?;
    let val: Value = serde_json::from_str(&raw).map_err(|_| {
        "This folder is not a Locust backup, or the backup did not finish: it has no locust-backup.json.".to_owned()
    })?;
    let app = val.get("app").and_then(Value::as_str);
    let files_val = val.get("files").and_then(Value::as_array);
    let manifest_version = val.get("appVersion").and_then(Value::as_str);
    let (Some("Locust"), Some(files_arr), Some(manifest_version)) = (app, files_val, manifest_version) else {
        return Err("This folder's locust-backup.json is not one Locust wrote.".into());
    };
    let Some(schema) = val.get("schema").and_then(Value::as_u64) else {
        return Err(format!(
            "This backup was made by a newer Locust ({manifest_version}). Update Locust, then restore it."
        ));
    };
    if schema > u64::from(BACKUP_SCHEMA) {
        return Err(format!(
            "This backup was made by a newer Locust ({manifest_version}). Update Locust, then restore it."
        ));
    }
    if compare_versions(manifest_version, app_version) == Ordering::Greater {
        return Err(format!(
            "This backup was made by Locust {manifest_version}, newer than this one ({app_version}). Update Locust, then restore it."
        ));
    }

    let mut entries = Vec::with_capacity(files_arr.len());
    let mut total_bytes = 0u64;
    for item in files_arr {
        let named = item.get("path").and_then(Value::as_str);
        let Some(named) = named else {
            let shown = item.get("path").map(ToString::to_string).unwrap_or_else(|| "undefined".into());
            return Err(format!("The backup names a file it should not carry: {shown}."));
        };
        if leads_out(named, cfg!(windows)) || !carries(named) {
            return Err(format!("The backup names a file it should not carry: {named}."));
        }
        let mut path = folder.join("profile");
        for part in named.split('/') {
            path.push(part);
        }
        let Ok(meta) = fs::metadata(&path) else {
            return Err(format!("The backup is missing {named}."));
        };
        let expected_bytes = item.get("bytes").and_then(Value::as_u64);
        let expected_hash = item.get("sha256").and_then(Value::as_str);
        let actual_hash = sha256_file(&path).ok();
        if expected_bytes != Some(meta.len()) || expected_hash != actual_hash.as_deref() {
            return Err(format!(
                "{named} has changed since the backup was made, so the backup cannot be trusted."
            ));
        }
        total_bytes += meta.len();
        entries.push(BackupFileEntry {
            path: named.to_owned(),
            bytes: meta.len(),
            sha256: actual_hash.unwrap_or_default(),
        });
    }

    let counts = val
        .get("counts")
        .map(BackupCounts::from_json)
        .unwrap_or_default();
    let created_at = val
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let left_out = val
        .get("leftOut")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    Ok(BackupReading {
        folder: folder.to_path_buf(),
        manifest: BackupManifest {
            schema: schema as u32,
            app: "Locust".into(),
            app_version: manifest_version.to_owned(),
            created_at,
            counts,
            files: entries,
            left_out,
        },
        bytes: total_bytes,
    })
}

/// The restore asked for: read, refused for a live run, and written down for
/// the next start. The caller restarts the app.
pub fn request_restore(
    folder: &Path,
    profile: &Path,
    app_version: &str,
    live_runs: usize,
    now: DateTime<Utc>,
) -> Result<BackupCounts, String> {
    if live_runs > 0 {
        let prefix = if live_runs == 1 {
            "A run is".to_owned()
        } else {
            format!("{live_runs} runs are")
        };
        let pronoun = if live_runs == 1 { "it has" } else { "they have" };
        return Err(format!(
            "{prefix} going. Restore once {pronoun} finished or been stopped."
        ));
    }
    let reading = read_backup(folder, app_version)?;
    let pending = json!({
        "folder": folder.to_string_lossy(),
        "requestedAt": now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    fs::write(
        profile.join(PENDING_RESTORE_FILE),
        format!("{pending}\n"),
    )
    .map_err(|e| format!("Could not write pending restore: {e}"))?;
    Ok(reading.manifest.counts)
}

fn stamp(at: DateTime<Local>) -> String {
    at.format("%Y%m%d-%H%M%S").to_string()
}

/// Each successful restore protects the files it replaced. A second
/// restore in the same second must not reuse that directory, even if its
/// files would happen to replace those from the first restore.
fn reserve_restore_aside(profile: &Path, now: DateTime<Local>) -> io::Result<PathBuf> {
    let name = format!("before-restore-{}", stamp(now));
    for number in 1..=1000 {
        let aside = profile.join(if number == 1 { name.clone() } else { format!("{name}-{number}") });
        match fs::create_dir(&aside) {
            Ok(()) => return Ok(aside),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("A folder for the old profile could not be made."))
}

fn write_last_restore(profile: &Path, outcome: &RestoreOutcome) {
    let _ = fs::write(
        profile.join(LAST_RESTORE_FILE),
        format!("{}\n", outcome.to_json()),
    );
}

/// Written beside the file first, then put in its place: a power cut leaves the old one whole, never half of the new.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let beside = path.with_extension("json.tmp");
    let mut file = fs::File::create(&beside)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&beside, path)
}

fn note_restoring(profile: &Path, aside: &Path, copying: bool) -> io::Result<()> {
    let name = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    write_whole(&profile.join(RESTORING_FILE), json!({"aside": name, "copying": copying}).to_string().as_bytes())
}

/// Some of what was here is still set aside: the person is told where, since the app opens without it.
fn not_all_back(folder: String, at: String, aside: &Path) -> RestoreOutcome {
    RestoreOutcome { ok: false, folder, at, aside: Some(aside.to_string_lossy().into_owned()), counts: None, reason: None }
}

/// A restore that was cut off, by a crash or a force quit: everything goes back to how it was, and the person is told.
/// `None` when there is none, or when not all of it could go back; then the note stays and the next start tries again.
fn undo_cut_off_restore(profile: &Path, now: DateTime<Local>) -> Option<RestoreOutcome> {
    let note = profile.join(RESTORING_FILE);
    let Ok(val) = serde_json::from_str::<Value>(&fs::read_to_string(&note).ok()?) else {
        // Not one this wrote: it says nothing, and must not hold up the next restore.
        let _ = fs::remove_file(&note);
        return None;
    };
    let name = val["aside"].as_str().filter(|n| n.starts_with("before-restore-") && !n.contains(['/', '\\']))?;
    let aside = profile.join(name);
    if !aside.is_dir() {
        // Nothing to put back from, so nothing here may be taken for the unfinished copy's.
        let _ = fs::remove_file(&note);
        return None;
    }
    let at = now.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let say_not_all_back = || write_last_restore(profile, &not_all_back(String::new(), at.clone(), &aside));
    let names = || BACKED_UP_FILES.iter().chain(BACKED_UP_FOLDERS.iter()).copied();
    if val["copying"] == true {
        // Not set aside, so it was not here before the restore: the unfinished copy brought it.
        for name in names().filter(|name| !aside.join(name).exists()) {
            remove_any(&profile.join(name));
        }
        // From here on a file put back is no longer set aside. A second cut-off must not take it for the copy's.
        if note_restoring(profile, &aside, false).is_err() {
            say_not_all_back();
            return None;
        }
    }
    let mut left = false;
    for name in names().filter(|name| aside.join(name).exists()) {
        remove_any(&profile.join(name));
        left |= fs::rename(aside.join(name), profile.join(name)).is_err();
    }
    if left {
        say_not_all_back();
        return None;
    }
    let _ = fs::remove_dir(&aside);
    let _ = fs::remove_file(&note);
    let outcome = RestoreOutcome {
        ok: false,
        folder: String::new(),
        at,
        aside: None,
        counts: None,
        reason: Some("Locust closed before the restore finished. Restore it again.".into()),
    };
    write_last_restore(profile, &outcome);
    Some(outcome)
}

fn remove_any(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// AT THE NEXT START, before any store is read: the restore written down, read
/// again (the folder may have changed since), what it replaces moved aside, the
/// backup's files copied in. Anything that fails puts back what was moved.
/// A pending restore, applied only while no engine has the stores in memory. The engine holds `engine.lock` for as long
/// as it runs, and a store writing its old state back over the restored file is the failure that would look like
/// success (profile-backup.ts). So a window or Quick Ask applies it only if it can take the lock, waiting up to `wait`
/// for an engine that is still exiting; the engine itself applies it as it starts (`engine_process::Server`). Left
/// pending when the lock stays taken.
pub fn apply_pending_restore_alone(
    profile: &Path,
    app_version: &str,
    now: DateTime<Local>,
    wait: std::time::Duration,
) -> Option<RestoreOutcome> {
    if !profile.join(PENDING_RESTORE_FILE).is_file() && !profile.join(RESTORING_FILE).is_file() {
        return None;
    }
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(profile.join(crate::engine_process::LOCK))
        .ok()?;
    let end = std::time::Instant::now() + wait;
    loop {
        // flock(LOCK_EX | LOCK_NB) on Unix, LockFileEx on Windows.
        if lock.try_lock().is_ok() {
            break;
        }
        if std::time::Instant::now() >= end {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // Let go after the restore, even while a program starting now holds a copy of the descriptor.
    let lock = crate::shared_write::Locked::new(lock);
    let outcome = apply_pending_restore(profile, app_version, now);
    drop(lock);
    outcome
}

pub fn apply_pending_restore(
    profile: &Path,
    app_version: &str,
    now: DateTime<Local>,
) -> Option<RestoreOutcome> {
    let outcome = apply_pending_restore_with_copy(profile, app_version, now, |from, to| {
        fs::copy(from, to).map(|_| ())
    });
    if outcome.is_some() {
        // Copies brought from another computer are opened only for a restore, and none is waiting now. Each is a whole
        // profile, and not a backup the person made.
        let _ = fs::remove_dir_all(profile.join(crate::your_account::ACCOUNT_COPIES_FOLDER));
    }
    outcome
}

pub fn apply_pending_restore_with_copy<F>(
    profile: &Path,
    app_version: &str,
    now: DateTime<Local>,
    mut copy: F,
) -> Option<RestoreOutcome>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    let pending_path = profile.join(PENDING_RESTORE_FILE);
    let undone = undo_cut_off_restore(profile, now);
    if undone.is_none() && profile.join(RESTORING_FILE).is_file() {
        // Not all of it could go back. A restore over that would set half a profile aside.
        return None;
    }
    // One asked for since then is still wanted.
    if undone.is_some() && !pending_path.is_file() {
        return undone;
    }
    let raw = fs::read_to_string(&pending_path).ok()?;
    let pending: Value = serde_json::from_str(&raw).ok()?;
    // Taken off first: a restore that fails at every start must not be retried at every start.
    let _ = fs::remove_file(&pending_path);

    let folder_str = pending
        .get("folder")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let at_iso = now
        .with_timezone(&Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

    let reading = match read_backup(Path::new(&folder_str), app_version) {
        Ok(r) => r,
        Err(reason) => {
            let outcome = RestoreOutcome {
                ok: false,
                folder: folder_str,
                at: at_iso,
                aside: None,
                counts: None,
                reason: Some(reason),
            };
            write_last_restore(profile, &outcome);
            return Some(outcome);
        }
    };

    let aside = match reserve_restore_aside(profile, now) {
        Ok(aside) => aside,
        Err(err) => {
            let outcome = RestoreOutcome {
                ok: false,
                folder: folder_str,
                at: at_iso,
                aside: None,
                counts: None,
                reason: Some(format!("The restore could not be finished, and nothing was changed: {err}")),
            };
            write_last_restore(profile, &outcome);
            return Some(outcome);
        }
    };
    let mut moved: Vec<&str> = Vec::new();
    let mut copying = false;

    let work: io::Result<()> = (|| {
        note_restoring(profile, &aside, false)?;
        for &name in BACKED_UP_FILES.iter().chain(BACKED_UP_FOLDERS.iter()) {
            let src = profile.join(name);
            if !src.exists() {
                continue;
            }
            fs::rename(&src, aside.join(name))?;
            moved.push(name);
        }
        note_restoring(profile, &aside, true)?;
        copying = true;
        for entry in &reading.manifest.files {
            let mut from = PathBuf::from(&folder_str).join("profile");
            let mut to = profile.to_path_buf();
            for part in entry.path.split('/') {
                from.push(part);
                to.push(part);
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            copy(&from, &to)?;
        }
        Ok(())
    })();

    match work {
        Ok(()) => {
            let _ = fs::remove_file(profile.join(RESTORING_FILE));
            let outcome = RestoreOutcome {
                ok: true,
                folder: folder_str,
                at: at_iso,
                aside: Some(aside.to_string_lossy().into_owned()),
                counts: Some(reading.manifest.counts),
                reason: None,
            };
            write_last_restore(profile, &outcome);
            Some(outcome)
        }
        Err(err) => {
            if copying {
                for &name in BACKED_UP_FILES.iter().chain(BACKED_UP_FOLDERS.iter()) {
                    if !moved.contains(&name) {
                        remove_any(&profile.join(name));
                    }
                }
            }
            // As in `undo_cut_off_restore`: what is put back from here is not the copy's, and while the note cannot say so
            // nothing is. The next start would take it for the copy's and remove it; as it is, that start puts it all back.
            if copying && note_restoring(profile, &aside, false).is_err() {
                let outcome = not_all_back(folder_str, at_iso, &aside);
                write_last_restore(profile, &outcome);
                return Some(outcome);
            }
            let mut left = false;
            for &name in &moved {
                remove_any(&profile.join(name));
                left |= fs::rename(aside.join(name), profile.join(name)).is_err();
            }
            let _ = fs::remove_dir(&aside);
            if left {
                let outcome = not_all_back(folder_str, at_iso, &aside);
                write_last_restore(profile, &outcome);
                return Some(outcome);
            }
            let _ = fs::remove_file(profile.join(RESTORING_FILE));
            let outcome = RestoreOutcome {
                ok: false,
                folder: folder_str,
                at: at_iso,
                aside: None,
                counts: None,
                reason: Some(format!(
                    "The restore could not be finished, and nothing was changed: {err}"
                )),
            };
            write_last_restore(profile, &outcome);
            Some(outcome)
        }
    }
}

/// The last restore's outcome, once: read and taken away.
pub fn take_last_restore(profile: &Path) -> Option<RestoreOutcome> {
    let path = profile.join(LAST_RESTORE_FILE);
    let raw = fs::read_to_string(&path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let _ = fs::remove_file(&path);
    RestoreOutcome::from_json(&val)
}

/// WHAT A BACKUP HOLDS, IN WORDS (Electron `renderer/src/backupWords.ts`).
pub fn counts_line(counts: &BackupCounts) -> String {
    let parts: [(usize, &str, &str); 8] = [
        (counts.teammates, "teammate", "teammates"),
        (counts.routines, "routine", "routines"),
        (counts.memories, "memory", "memories"),
        (counts.rules, "saved approval", "saved approvals"),
        (counts.groups, "group", "groups"),
        (counts.rooms, "room", "rooms"),
        (counts.compares, "comparison", "comparisons"),
        (counts.conversations, "conversation", "conversations"),
    ];
    let said: Vec<String> = parts
        .iter()
        .filter(|(c, _, _)| *c > 0)
        .map(|(c, one, many)| format!("{c} {}", if *c == 1 { *one } else { *many }))
        .collect();
    match said.len() {
        0 => "nothing yet".into(),
        1 => said[0].clone(),
        n => format!("{}, and {}", said[..n - 1].join(", "), said[n - 1])
            .replace(", and ", " and "), // wait: Oxford comma? No! Electron does `${said.slice(0, -1).join(', ')} and ${said.at(-1)!}`
    }
}

/// The last part of a path, as a person reads a folder's name.
pub fn folder_name(path: &str) -> String {
    path.split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .next_back()
        .unwrap_or(path)
        .to_owned()
}

/// What a backup did, in one sentence.
pub fn backed_up_line(folder: &str, counts: &BackupCounts, size: &str) -> String {
    format!(
        "Backed up {} ({size}) to \"{}\".",
        counts_line(counts),
        folder_name(folder)
    )
}

/// What the last restore did, said once after the restart it needed.
pub fn restore_notice_line(outcome: &RestoreOutcome) -> String {
    if let (false, Some(aside)) = (outcome.ok, outcome.aside.as_deref()) {
        return format!(
            "The restore was cut off, and not all of your files could be put back yet. They are safe in \"{}\", in Locust's profile folder. Quit Locust and open it again before you go on.",
            folder_name(aside)
        );
    }
    if !outcome.ok {
        return format!(
            "The restore was not applied, and nothing here changed. {}",
            outcome.reason.as_deref().unwrap_or("")
        )
        .trim()
        .to_owned();
    }
    let what = outcome
        .counts
        .as_ref()
        .map(counts_line)
        .unwrap_or_else(|| "the backup".into());
    let aside = outcome
        .aside
        .as_deref()
        .map(|a| {
            format!(
                " What was here before is kept in \"{}\", in Locust's profile folder.",
                folder_name(a)
            )
        })
        .unwrap_or_default();
    format!(
        "Restored {what} from \"{}\".{aside}",
        folder_name(&outcome.folder)
    )
}

/// Human-readable byte size (matching Electron's `formatBytes`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{mb:.1} MB");
    }
    let gb = mb / 1024.0;
    format!("{gb:.1} GB")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, 4, 20, 15, 0).unwrap()
    }

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            crate::native::uuid_v4().unwrap_or_else(|_| "0".into())
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_profile(teammates: &[&str]) -> PathBuf {
        let root = temp_dir("locust-backup-profile");
        let tms: Vec<Value> = teammates.iter().map(|n| json!({"name": n})).collect();
        fs::write(root.join("teammates.json"), format!("{}\n", json!({"schemaVersion": 15, "teammates": tms, "missionOwners": {}, "settings": {}}))).unwrap();
        fs::write(root.join("routines.json"), format!("{}\n", json!({"schemaVersion": 3, "routines": [{"name": "Morning brief"}]}))).unwrap();
        fs::write(root.join("memories.json"), format!("{}\n", json!({"schemaVersion": 2, "memories": [{"text": "a"}, {"text": "b"}, {"text": "c"}], "forgotten": []}))).unwrap();
        fs::write(root.join("approval-rules.json"), format!("{}\n", json!({"schemaVersion": 1, "rules": [{"id": "r1"}]}))).unwrap();
        fs::write(root.join("groups.json"), format!("{}\n", json!({"schemaVersion": 1, "groups": [], "members": {}}))).unwrap();
        fs::write(root.join("rooms.json"), format!("{}\n", json!({"schemaVersion": 1, "rooms": [{"id": "room"}]}))).unwrap();
        fs::write(root.join("compares.json"), format!("{}\n", json!({"schemaVersion": 1, "compares": []}))).unwrap();
        fs::write(root.join("folders.json"), format!("{}\n", json!({"schemaVersion": 1, "folders": [{"path": "C:/work"}]}))).unwrap();
        // The machine's and the account's: never carried.
        fs::write(root.join("own-models.json"), format!("{}\n", json!({"keys": {"openai": "sk-live-THIS-MUST-NEVER-LEAVE"}}))).unwrap(); // public-guard: allow
        fs::write(root.join("claude-cloud.json"), format!("{}\n", json!({"sessions": ["s1"]}))).unwrap();
        fs::write(root.join("window.json"), format!("{}\n", json!({"width": 1440}))).unwrap();
        fs::create_dir_all(root.join("mission-ledger/.trash")).unwrap();
        fs::create_dir_all(root.join("mission-ledger/checkpoints/ws_1")).unwrap();
        fs::write(root.join("mission-ledger/checkpoints/ws_1/secret.env"), "SECRET=1\n").unwrap();
        fs::write(root.join("mission-ledger/mission_a.jsonl"), "{\"recordType\":\"mission.created\"}\n").unwrap();
        fs::write(root.join("mission-ledger/mission_b.jsonl"), "{\"recordType\":\"mission.created\"}\n").unwrap();
        fs::write(root.join("mission-ledger/.trash/mission_c.jsonl"), "{\"recordType\":\"mission.created\"}\n").unwrap();
        fs::write(root.join("mission-ledger/.writable"), "").unwrap();
        fs::create_dir_all(root.join("workroom")).unwrap();
        fs::write(root.join("workroom/workroom.jsonl"), "{\"message\":\"hi\"}\n").unwrap();
        root
    }

    fn do_backup(root: &Path) -> PathBuf {
        let parent = temp_dir("locust-backup-to");
        write_backup(root, &parent, "0.614.0", at()).unwrap().folder
    }

    #[test]
    fn backup_creates_folder_with_manifest_and_hashes() {
        // a-profile-backs-up-and-restores.test.ts:81
        // case: is a new folder holding the person's stores and conversations, each named in its manifest with its hash
        let root = make_profile(&["Wren", "Atlas"]);
        let parent = temp_dir("locust-backup-to");
        let written = write_backup(&root, &parent, "0.614.0", at()).unwrap();
        assert_eq!(written.folder, parent.join("Locust backup 2026-10-04 2015"));
        assert_eq!(
            written.counts,
            BackupCounts {
                teammates: 2,
                routines: 1,
                memories: 3,
                rules: 1,
                groups: 0,
                rooms: 1,
                compares: 0,
                folders: 1,
                conversations: 2,
            }
        );
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(written.folder.join(BACKUP_MANIFEST)).unwrap())
                .unwrap();
        let mut paths: Vec<String> = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap().to_owned())
            .collect();
        paths.sort();
        for entry in manifest["files"].as_array().unwrap() {
            let relative = entry["path"].as_str().unwrap();
            let copy = fs::read(written.folder.join("profile").join(relative)).unwrap();
            assert_eq!(copy, fs::read(root.join(relative)).unwrap(), "copied {relative}");
            assert_eq!(entry["bytes"].as_u64(), Some(copy.len() as u64), "bytes for {relative}");
            assert_eq!(entry["sha256"], format!("{:x}", Sha256::digest(&copy)), "hash for {relative}");
        }
        assert_eq!(
            paths,
            vec![
                "approval-rules.json",
                "compares.json",
                "folders.json",
                "groups.json",
                "memories.json",
                "mission-ledger/.trash/mission_c.jsonl",
                "mission-ledger/mission_a.jsonl",
                "mission-ledger/mission_b.jsonl",
                "rooms.json",
                "routines.json",
                "teammates.json",
                "workroom/workroom.jsonl",
            ]
        );
        assert_eq!(manifest["appVersion"], "0.614.0");
        assert_eq!(manifest["schema"], 1);
        assert!(manifest["leftOut"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "own-models.json"));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn job259_backup_vouches_for_the_copy_when_an_ordinary_roster_edit_lands_during_it() {
        // A small local profile with only a roster: a user edits the roster just
        // after its bytes have been copied, before the manifest is made.
        struct RemoveDirs(PathBuf);
        impl Drop for RemoveDirs {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let top = std::env::temp_dir().join(format!(
            "locust-job259-copy-receipt-{}", crate::invariants::unique_nanos()
        ));
        let _cleanup = RemoveDirs(top.clone());
        let root = top.join("profile");
        let parent = top.join("backups");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&parent).unwrap();
        let roster = root.join("teammates.json");
        let initial = json!({
            "schemaVersion": 15, "teammates": [{"name": "Wren"}],
            "missionOwners": {}, "settings": {}
        });
        let mut changed = initial.clone();
        changed["teammates"][0]["name"] = json!("Wren with a longer name");
        let initial = format!("{initial}\n").into_bytes();
        let changed = format!("{changed}\n").into_bytes();
        assert_ne!(initial.len(), changed.len());
        assert_ne!(Sha256::digest(&initial), Sha256::digest(&changed));
        fs::write(&roster, &initial).unwrap();

        let mut edits = 0;
        let written = write_backup_with_copy(&root, &parent, "0.614.0", at(), |from, to| {
            fs::copy(from, to)?;
            if from == roster.as_path() {
                edits += 1;
                fs::write(from, &changed)?;
            }
            Ok(())
        }).unwrap();
        assert_eq!(edits, 1, "the normal source edit happened inside the actual backup copy");
        assert_eq!(fs::read(&roster).unwrap(), changed);
        assert_eq!(fs::read(written.folder.join("profile/teammates.json")).unwrap(), initial);

        // The actual fresh backup preview must accept its own manifest. Both
        // byte count and digest are promises about the copy, not the newer source.
        let preview = read_backup(&written.folder, "0.614.0").unwrap();
        let file = preview.manifest.files.iter().find(|row| row.path == "teammates.json").unwrap();
        assert_eq!(file.bytes, initial.len() as u64);
        assert_eq!(file.sha256, format!("{:x}", Sha256::digest(&initial)));
        assert_eq!(written.bytes, initial.len() as u64);
        assert_eq!(preview.bytes, written.bytes);
        assert_eq!(preview.manifest.counts.teammates, 1);
    }

    #[test]
    fn a_skill_folder_named_checkpoints_is_backed_up() {
        // profile-backup.ts NEVER_COPIED holds only the write probe: a person's own folder of that name is carried.
        let root = make_profile(&["Wren"]);
        fs::create_dir_all(root.join("skill-library/skills/checkpoints")).unwrap();
        fs::write(root.join("skill-library/skills/checkpoints/SKILL.md"), "# Checkpoints\n").unwrap();
        fs::create_dir_all(root.join("teammate-skills/tm_1/review/checkpoints")).unwrap();
        fs::write(root.join("teammate-skills/tm_1/review/checkpoints/notes.md"), "notes\n").unwrap();
        let parent = temp_dir("locust-backup-to");
        let written = write_backup(&root, &parent, "0.614.0", at()).unwrap();
        let reading = read_backup(&written.folder, "0.614.0").unwrap();
        let paths: Vec<&str> = reading.manifest.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"skill-library/skills/checkpoints/SKILL.md"), "{paths:?}");
        assert!(paths.contains(&"teammate-skills/tm_1/review/checkpoints/notes.md"), "{paths:?}");
        // The undo copies that once lived in the ledger folder still stay out.
        assert!(!paths.iter().any(|p| p.starts_with("mission-ledger/checkpoints")), "{paths:?}");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&parent);
    }

    #[cfg(unix)]
    #[test]
    fn conversations_that_cannot_be_read_stop_a_backup_and_leave_nothing_behind() {
        use std::os::unix::fs::PermissionsExt;
        let root = make_profile(&["Wren"]);
        let parent = temp_dir("locust-backup-to");
        let shut = root.join("mission-ledger");
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        let refused = write_backup(&root, &parent, "0.614.0", at());
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(refused.unwrap_err().starts_with("The backup could not be written: mission-ledger"));
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
        // The same minute's name is free again.
        assert_eq!(write_backup(&root, &parent, "0.614.0", at()).unwrap().counts.conversations, 2);
        for dir in [&root, &parent] {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_conversation_deleted_while_a_backup_runs_is_left_out_of_it() {
        let root = make_profile(&["Wren"]);
        let parent = temp_dir("locust-backup-to");
        let gone = root.join("mission-ledger/mission_b.jsonl");
        let written = write_backup_with_copy(&root, &parent, "0.614.0", at(), |from, to| {
            let _ = fs::remove_file(&gone);
            fs::copy(from, to).map(|_| ())
        })
        .unwrap();
        assert_eq!(written.counts.conversations, 1);
        assert!(read_backup(&written.folder, "0.614.0").unwrap().manifest.files.iter().all(|f| !f.path.contains("mission_b")));
        // Any other failure is still one, and its half a backup goes.
        let other = temp_dir("locust-backup-to");
        assert!(write_backup_with_copy(&root, &other, "0.614.0", at(), |_, _| Err(io::Error::other("the disk is full"))).is_err());
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
        for dir in [&root, &parent, &other] {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_name_that_leads_out_of_the_folder_on_windows_is_refused_there() {
        for path in ["mission-ledger/..\\..\\x.cmd", "mission-ledger/C:\\x.cmd", "skill-library/a:b"] {
            assert!(leads_out(path, true), "{path}");
            assert!(!leads_out(path, false), "{path} is only a name elsewhere");
        }
        assert!(leads_out("mission-ledger/../x", false) && leads_out("mission-ledger//x", false));
        assert!(!leads_out("mission-ledger/mission_a.jsonl", true));
    }

    #[test]
    fn backup_never_carries_keys_signin_or_machine_files() {
        // a-profile-backs-up-and-restores.test.ts:101
        // case: never carries a key, a sign-in or the machine's own files: not in the manifest, not in the folder
        let root = make_profile(&["Wren", "Atlas"]);
        let folder = do_backup(&root);
        let mut everything = String::new();
        fn walk(dir: &Path, out: &mut String) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), out);
                } else if let Ok(s) = fs::read_to_string(e.path()) {
                    out.push_str(&s);
                    out.push('\n');
                }
            }
        }
        walk(&folder, &mut everything);
        assert!(!everything.contains("sk-live-THIS-MUST-NEVER-LEAVE")); // public-guard: allow
        assert!(!everything.contains("SECRET=1"));
        for name in [
            "own-models.json",
            "claude-cloud.json",
            "window.json",
            "mission-ledger/.writable",
            "mission-ledger/checkpoints",
        ] {
            let mut p = folder.join("profile");
            for part in name.split('/') {
                p.push(part);
            }
            assert!(!p.exists(), "{name} should not exist in backup");
        }
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn backup_refuses_existing_folder_for_same_minute() {
        // a-profile-backs-up-and-restores.test.ts:118
        // case: is never written into a folder already there: the same minute twice is refused, not overwritten
        let root = make_profile(&["Wren", "Atlas"]);
        let parent = temp_dir("locust-backup-to");
        assert!(write_backup(&root, &parent, "0.614.0", at()).is_ok());
        assert!(write_backup(&root, &parent, "0.614.0", at()).is_err());
        let manifest = parent.join(backup_folder_name(at())).join(BACKUP_MANIFEST);
        let before = fs::read(&manifest).unwrap();
        let again = write_backup(&root, &parent, "0.615.0", at()).unwrap_err();
        assert_eq!(again, "A backup named \"Locust backup 2026-10-04 2015\" is already there. Try again in a minute.", "the collision is named without overwriting the backup");
        assert_eq!(fs::read(manifest).unwrap(), before, "the existing backup was not overwritten");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&parent);
    }

    /// Cutover 1, row 2: this app keeps Electron's numbering, so a backup Electron 0.882.0 made is read, and one from a
    /// newer Locust than this is refused with Electron's words (profile-backup.ts `readBackup`).
    #[test]
    fn a_backup_from_electron_0_882_0_is_read_and_one_from_0_884_0_is_refused_with_electrons_words() {
        let this = env!("CARGO_PKG_VERSION");
        let root = make_profile(&["Wren", "Atlas"]);
        let electrons = write_backup(&root, &temp_dir("locust-backup-0882"), "0.882.0", at()).unwrap().folder;
        let reading = read_backup(&electrons, this).unwrap();
        assert_eq!(reading.manifest.counts.teammates, 2);

        let newer = write_backup(&root, &temp_dir("locust-backup-0884"), "0.884.0", at()).unwrap().folder;
        assert_eq!(
            read_backup(&newer, this).unwrap_err(),
            format!("This backup was made by Locust 0.884.0, newer than this one ({this}). Update Locust, then restore it.")
        );
        for dir in [root, electrons.parent().unwrap().to_owned(), newer.parent().unwrap().to_owned()] {
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// Cutover 1, row 2: the Rust app numbers its versions after Electron's (0.882.0 was Electron's last), so a backup
    /// Electron made is never "newer than this one". Later releases only go up.
    #[test]
    fn this_app_is_numbered_after_electrons_0_882_0() {
        let parts: Vec<u64> = env!("CARGO_PKG_VERSION").split('.').map(|p| p.parse().unwrap()).collect();
        assert_eq!(parts.len(), 3);
        assert!(parts >= vec![0, 883, 0], "{}", env!("CARGO_PKG_VERSION"));
    }

    struct ReaderFixture {
        root: PathBuf,
        folder: PathBuf,
    }

    impl ReaderFixture {
        fn new() -> Self {
            let root = make_profile(&["Wren", "Atlas"]);
            let folder = do_backup(&root);
            Self { root, folder }
        }

        fn edit_manifest(&self, edit: impl FnOnce(&mut Value)) {
            let path = self.folder.join(BACKUP_MANIFEST);
            let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            edit(&mut manifest);
            fs::write(path, manifest.to_string()).unwrap();
        }
    }

    impl Drop for ReaderFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
            let _ = fs::remove_dir_all(self.folder.parent().unwrap());
        }
    }

    #[test]
    fn reads_a_whole_backup_for_preview() {
        // a-profile-backs-up-and-restores.test.ts:128
        // case: reads a whole backup
        let fixture = ReaderFixture::new();
        let reading = read_backup(&fixture.folder, "0.614.0").unwrap();
        assert_eq!(reading.manifest.counts.teammates, 2);
        assert_eq!(reading.manifest.counts.conversations, 2);
        assert_eq!(reading.folder, fixture.folder);
    }

    #[test]
    fn refuses_a_folder_with_no_manifest() {
        // a-profile-backs-up-and-restores.test.ts:133
        // case: refuses a folder with no manifest: not a backup, or one that did not finish
        let fixture = ReaderFixture::new();
        fs::remove_file(fixture.folder.join(BACKUP_MANIFEST)).unwrap();
        assert_eq!(
            read_backup(&fixture.folder, "0.614.0").unwrap_err(),
            "This folder is not a Locust backup, or the backup did not finish: it has no locust-backup.json."
        );
    }

    #[test]
    fn refuses_a_file_changed_without_changing_its_length() {
        // a-profile-backs-up-and-restores.test.ts:139
        // case: refuses a backup with a file changed since it was made
        let fixture = ReaderFixture::new();
        let path = fixture.folder.join("profile/teammates.json");
        let original = fs::read_to_string(&path).unwrap();
        let changed = original.replace("Wren", "Juno");
        assert_ne!(original, changed);
        assert_eq!(original.len(), changed.len());
        fs::write(path, changed).unwrap();
        assert_eq!(
            read_backup(&fixture.folder, "0.614.0").unwrap_err(),
            "teammates.json has changed since the backup was made, so the backup cannot be trusted."
        );
    }

    #[test]
    fn refuses_newer_locust_or_newer_schema_with_update_words() {
        // a-profile-backs-up-and-restores.test.ts:146
        // case: refuses a backup from a newer Locust, and a newer schema, and says to update
        let fixture = ReaderFixture::new();
        assert_eq!(
            read_backup(&fixture.folder, "0.613.0").unwrap_err(),
            "This backup was made by Locust 0.614.0, newer than this one (0.613.0). Update Locust, then restore it."
        );
        fixture.edit_manifest(|m| m["schema"] = json!(2));
        assert_eq!(
            read_backup(&fixture.folder, "0.614.0").unwrap_err(),
            "This backup was made by a newer Locust (0.614.0). Update Locust, then restore it."
        );
    }

    #[test]
    fn refuses_a_manifest_path_the_backup_must_not_carry() {
        // a-profile-backs-up-and-restores.test.ts:154
        // case: refuses a manifest that names a file a backup never carries, or one outside the profile
        let fixture = ReaderFixture::new();
        for bad in ["own-models.json", "../teammates.json", "mission-ledger/../../x"] {
            fixture.edit_manifest(|m| m["files"][0]["path"] = json!(bad));
            assert_eq!(
                read_backup(&fixture.folder, "0.614.0").unwrap_err(),
                format!("The backup names a file it should not carry: {bad}.")
            );
        }
    }

    #[test]
    fn reader_validates_manifest_hashes_versions_and_paths() {
        let root = make_profile(&["Wren", "Atlas"]);
        let folder = do_backup(&root);

        let reading = read_backup(&folder, "0.614.0").unwrap();
        assert_eq!(reading.manifest.counts.teammates, 2);

        let empty = temp_dir("locust-not-a-backup");
        let err = read_backup(&empty, "0.614.0").unwrap_err();
        assert!(err.contains("no locust-backup.json"), "{err}");

        let err = read_backup(&folder, "0.613.0").unwrap_err();
        assert!(err.contains("newer than this one") && err.contains("Update Locust"), "{err}");

        // Tamper schema
        let manifest_path = folder.join(BACKUP_MANIFEST);
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        manifest["schema"] = json!(2);
        fs::write(&manifest_path, manifest.to_string()).unwrap();
        let err = read_backup(&folder, "0.614.0").unwrap_err();
        assert!(err.contains("newer Locust"), "{err}");
        manifest["schema"] = json!(1);

        // Tamper disallowed paths
        for bad in ["own-models.json", "../teammates.json", "mission-ledger/../../x"] {
            let mut m = manifest.clone();
            m["files"][0]["path"] = json!(bad);
            fs::write(&manifest_path, m.to_string()).unwrap();
            let err = read_backup(&folder, "0.614.0").unwrap_err();
            assert!(err.contains("should not carry"), "{bad}: {err}");
        }
        fs::write(&manifest_path, manifest.to_string()).unwrap();

        // Tamper file content
        fs::write(
            folder.join("profile/teammates.json"),
            format!("{}\n", json!({"schemaVersion": 15, "teammates": [{"name": "Mallory"}]})),
        )
        .unwrap();
        let err = read_backup(&folder, "0.614.0").unwrap_err();
        assert!(err.contains("teammates.json has changed"), "{err}");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&empty);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn compare_versions_and_folder_name() {
        // a-profile-backs-up-and-restores.test.ts:164
        // case: orders versions as numbers, part by part
        assert_eq!(compare_versions("0.614.0", "0.99.0"), Ordering::Greater);
        assert_eq!(compare_versions("0.614.0", "0.614.0"), Ordering::Equal, "identical versions compare equal");
        assert_eq!(compare_versions("0.613.9", "0.614.0"), Ordering::Less);
        assert_eq!(backup_folder_name(at()), "Locust backup 2026-10-04 2015");
    }

    #[test]
    fn restore_refused_while_run_is_going() {
        // a-profile-backs-up-and-restores.test.ts:173
        // case: is refused while a run is going, and nothing is written down
        let root = make_profile(&["Wren", "Atlas"]);
        let folder = do_backup(&root);
        let err = request_restore(&folder, &root, "0.614.0", 1, Utc::now()).unwrap_err();
        assert!(err.contains("A run is going"), "{err}");
        assert!(!root.join(PENDING_RESTORE_FILE).exists());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn restore_applies_at_next_start_moves_aside_and_leaves_keys_untouched() {
        // a-profile-backs-up-and-restores.test.ts:180
        // case: is written down when asked, and applied at the next start: the backup in, what it replaced moved aside, the keys untouched
        let source = make_profile(&["Wren", "Atlas"]);
        let folder = do_backup(&source);
        let here = make_profile(&["Juno"]);
        fs::write(
            here.join("mission-ledger/mission_z.jsonl"),
            "{\"recordType\":\"mission.created\"}\n",
        )
        .unwrap();

        assert!(request_restore(&folder, &here, "0.614.0", 0, at().with_timezone(&Utc)).is_ok());
        assert!(here.join(PENDING_RESTORE_FILE).is_file(), "the restore request is persisted before startup");
        assert!(fs::read_to_string(here.join("teammates.json")).unwrap().contains("Juno"), "asking does not apply the restore");
        // The same locked startup path used by the window and Quick Ask (main.rs).
        let outcome = apply_pending_restore_alone(&here, "0.614.0", at(), std::time::Duration::ZERO).unwrap();
        assert!(outcome.ok, "the queued restore applies at startup: {outcome:?}");
        assert_eq!(outcome.counts.as_ref().unwrap().teammates, 2);
        assert_eq!(outcome.counts.as_ref().unwrap().conversations, 2);

        let tms: Value =
            serde_json::from_str(&fs::read_to_string(here.join("teammates.json")).unwrap()).unwrap();
        assert_eq!(tms["teammates"], json!([{"name": "Wren"}, {"name": "Atlas"}]));

        let mut ledger_names: Vec<String> = fs::read_dir(here.join("mission-ledger"))
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != "checkpoints")
            .collect();
        ledger_names.sort();
        assert_eq!(ledger_names, vec![".trash", "mission_a.jsonl", "mission_b.jsonl"]);

        let aside = PathBuf::from(outcome.aside.as_deref().unwrap());
        let old_tms: Value =
            serde_json::from_str(&fs::read_to_string(aside.join("teammates.json")).unwrap())
                .unwrap();
        assert_eq!(old_tms["teammates"], json!([{"name": "Juno"}]));
        assert!(aside.join("mission-ledger/mission_z.jsonl").exists());

        assert!(fs::read_to_string(here.join("own-models.json"))
            .unwrap()
            .contains("sk-live-THIS-MUST-NEVER-LEAVE")); // public-guard: allow
        assert!(here.join("window.json").exists());

        assert!(!here.join(PENDING_RESTORE_FILE).exists());
        assert!(apply_pending_restore(&here, "0.614.0", at()).is_none());
        assert!(take_last_restore(&here).is_some_and(|o| o.ok));
        assert!(take_last_restore(&here).is_none());

        let _ = fs::remove_dir_all(&source);
        let _ = fs::remove_dir_all(&here);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn a_restore_waits_while_an_engine_holds_the_stores_and_the_engine_applies_it_as_it_starts() {
        let source = make_profile(&["Wren", "Atlas"]);
        let this = env!("CARGO_PKG_VERSION");
        let backup = |root: &Path| write_backup(root, &temp_dir("locust-backup-to"), this, at()).unwrap().folder;
        let folder = backup(&source);
        // The engine's socket path must stay short (a Unix socket name has a small limit).
        let here = std::env::temp_dir().join(format!("lb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&here);
        fs::rename(make_profile(&["Juno"]), &here).unwrap();
        assert!(request_restore(&folder, &here, this, 0, Utc::now()).is_ok());
        let teammates = || fs::read_to_string(here.join("teammates.json")).unwrap();

        // Windows has no separate engine: startup's local owner holds the
        // same Store-checked lifetime lease and applies a pending restore
        // directly under it, exactly as the main window now does.
        #[cfg(windows)]
        let start_owner = || {
            let store=crate::store::Store::new(here.clone(),here.with_extension("electron-fixture")).unwrap();
            let gate=crate::engine_process::LocalOwnerGate::default();
            gate.claim(&store).unwrap();
            let _=apply_pending_restore(store.root(),this,at());
            gate
        };
        #[cfg(unix)]
        let start_owner = || crate::engine_process::Server::start(&here).unwrap();

        // An engine runs here: a window's start leaves the restore pending rather than restoring under it.
        let engine = start_owner();
        assert!(teammates().contains("Wren"), "the engine applied the pending restore as it took the lock");
        drop(engine);

        // Asked again with the engine gone and nothing pending: nothing happens.
        assert!(apply_pending_restore_alone(&here, this, at(), std::time::Duration::ZERO).is_none());

        // A second restore, requested while an engine holds the lock: the window does not apply it.
        let other = make_profile(&["Mira"]);
        let second = backup(&other);
        let engine = start_owner();
        assert!(request_restore(&second, &here, this, 0, Utc::now()).is_ok());
        assert!(apply_pending_restore_alone(&here, this, at(), std::time::Duration::from_millis(200)).is_none());
        assert!(here.join(PENDING_RESTORE_FILE).is_file(), "left pending");
        assert!(!teammates().contains("Mira"), "nothing restored under a running engine");
        drop(engine);
        // With the lock free, the next start applies it.
        // As a window's start does: a moment for the lock to be let go (the full suite runs many tests at once).
        let outcome = apply_pending_restore_alone(&here, this, at(), std::time::Duration::from_secs(5))
            .unwrap_or_else(|| panic!("not applied; still pending: {}", here.join(PENDING_RESTORE_FILE).is_file()));
        assert!(outcome.ok);
        assert!(teammates().contains("Mira"));
        let _ = fs::remove_dir_all(&here);
    }

    #[test]
    fn job252_two_restores_in_the_same_second_preserve_both_old_profiles() {
        let this = env!("CARGO_PKG_VERSION");
        let here = make_profile(&["Juno"]);
        let before = fs::read(here.join("teammates.json")).unwrap();
        let backup = |name: &str| {
            let source = make_profile(&[name]);
            let result = write_backup(&source, &temp_dir("locust-backup-to"), this, at()).unwrap().folder;
            fs::remove_dir_all(source).unwrap();
            result
        };
        let first = backup("Wren");
        let second = backup("Mira");
        let restore = |source: &Path| {
            request_restore(source, &here, this, 0, at().with_timezone(&Utc)).unwrap();
            let result = apply_pending_restore_alone(&here, this, at(), std::time::Duration::ZERO).unwrap();
            assert!(result.ok, "{result:?}");
            PathBuf::from(result.aside.unwrap())
        };
        let first_aside = restore(&first);
        assert_eq!(first_aside, here.join(format!("before-restore-{}", stamp(at()))));
        let after_first = fs::read(here.join("teammates.json")).unwrap();
        assert!(String::from_utf8_lossy(&after_first).contains("Wren"));
        let second_aside = restore(&second);
        assert_ne!(first_aside, second_aside);
        assert_eq!(fs::read(first_aside.join("teammates.json")).unwrap(), before);
        assert_eq!(fs::read(second_aside.join("teammates.json")).unwrap(), after_first);
        assert!(fs::read_to_string(here.join("teammates.json")).unwrap().contains("Mira"));
        assert!(first_aside.join("mission-ledger/mission_a.jsonl").is_file());
        assert!(second_aside.join("mission-ledger/mission_a.jsonl").is_file());
        fs::remove_dir_all(&here).unwrap();
        fs::remove_dir_all(first.parent().unwrap()).unwrap();
        fs::remove_dir_all(second.parent().unwrap()).unwrap();
    }

    #[test]
    fn reads_again_at_start_and_refuses_a_changed_backup_before_moving_anything() {
        // a-profile-backs-up-and-restores.test.ts:204
        // case: read again at the start: a backup changed since it was asked for is refused, and nothing here moves
        let fixture = ReaderFixture::new();
        let here = make_profile(&["Juno"]);
        let before = fs::read(here.join("teammates.json")).unwrap();
        request_restore(&fixture.folder, &here, "0.614.0", 0, at().with_timezone(&Utc)).unwrap();
        assert!(here.join(PENDING_RESTORE_FILE).is_file());
        fs::write(fixture.folder.join("profile/routines.json"), b"{\"routines\":[]}\n").unwrap();

        let outcome = apply_pending_restore(&here, "0.614.0", at()).unwrap();
        assert!(!outcome.ok);
        assert_eq!(outcome.reason.as_deref(), Some("routines.json has changed since the backup was made, so the backup cannot be trusted."));
        assert_eq!(fs::read(here.join("teammates.json")).unwrap(), before);
        assert!(!fs::read_dir(&here).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("before-restore-")));
        assert!(here.join(LAST_RESTORE_FILE).is_file());
        let _ = fs::remove_dir_all(&here);
    }

    #[test]
    fn failed_fourth_copy_restores_the_original_ledger_and_profile() {
        // a-profile-backs-up-and-restores.test.ts:216
        // case: that fails part-way puts everything back as it was
        let fixture = ReaderFixture::new();
        let here = make_profile(&["Juno"]);
        let before = fs::read(here.join("teammates.json")).unwrap();
        request_restore(&fixture.folder, &here, "0.614.0", 0, at().with_timezone(&Utc)).unwrap();
        let mut copies = 0;
        let outcome = apply_pending_restore_with_copy(&here, "0.614.0", at(), |from, to| {
            copies += 1;
            if copies == 4 {
                return Err(io::Error::other("the disk is full"));
            }
            fs::copy(from, to).map(|_| ())
        }).unwrap();
        assert_eq!(copies, 4);
        assert!(!outcome.ok);
        assert_eq!(outcome.reason.as_deref(), Some("The restore could not be finished, and nothing was changed: the disk is full"));
        assert_eq!(fs::read(here.join("teammates.json")).unwrap(), before);
        let mut names: Vec<_> = fs::read_dir(here.join("mission-ledger")).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, [".trash", ".writable", "checkpoints", "mission_a.jsonl", "mission_b.jsonl"].map(std::ffi::OsString::from));
        assert!(!fs::read_dir(&here).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("before-restore-")));
        let _ = fs::remove_dir_all(&here);
    }

    #[test]
    fn a_restore_cut_off_part_way_is_undone_at_the_next_start_and_said() {
        let fixture = ReaderFixture::new();
        let here = make_profile(&["Juno"]);
        fs::remove_file(here.join("routines.json")).unwrap();
        let read = |name: &str| fs::read(here.join(name)).unwrap();
        let (before, ledger) = (read("teammates.json"), read("mission-ledger/mission_a.jsonl"));
        request_restore(&fixture.folder, &here, "0.614.0", 0, at().with_timezone(&Utc)).unwrap();
        let mut copies = 0;
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            apply_pending_restore_with_copy(&here, "0.614.0", at(), |from, to| {
                copies += 1;
                assert!(copies < 3, "Locust is closed here");
                fs::copy(from, to).map(|_| ())
            })
        }));
        assert!(cut.is_err());
        assert!(!here.join("mission-ledger").exists() && here.join(RESTORING_FILE).is_file());

        // The window's own way in: there is no pending restore any more, only the note.
        let outcome = apply_pending_restore_alone(&here, "0.614.0", at(), std::time::Duration::ZERO).unwrap();
        assert!(!outcome.ok);
        assert_eq!(restore_notice_line(&outcome), "The restore was not applied, and nothing here changed. Locust closed before the restore finished. Restore it again.");
        assert_eq!(read("teammates.json"), before);
        assert_eq!(read("mission-ledger/mission_a.jsonl"), ledger);
        assert!(!here.join("routines.json").exists(), "what only the copy brought is gone");
        assert!(!here.join(RESTORING_FILE).exists());
        assert!(!fs::read_dir(&here).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("before-restore-")));
        assert_eq!(take_last_restore(&here), Some(outcome));
        // Said once, and nothing is undone twice.
        assert!(apply_pending_restore_alone(&here, "0.614.0", at(), std::time::Duration::ZERO).is_none());

        // An undo that was cut off itself: one file is back, the other is still set aside.
        let aside = here.join("before-restore-20261004-201500");
        fs::create_dir(&aside).unwrap();
        fs::rename(here.join("mission-ledger"), aside.join("mission-ledger")).unwrap();
        note_restoring(&here, &aside, false).unwrap();
        assert!(!apply_pending_restore(&here, "0.614.0", at()).unwrap().ok);
        assert_eq!(read("teammates.json"), before);
        assert_eq!(read("mission-ledger/mission_a.jsonl"), ledger);

        // A note whose folder is gone takes nothing with it.
        note_restoring(&here, &aside, true).unwrap();
        assert!(apply_pending_restore(&here, "0.614.0", at()).is_none());
        assert_eq!(read("teammates.json"), before);
        let _ = fs::remove_dir_all(&here);
    }

    #[cfg(unix)]
    #[test]
    fn files_a_cut_off_restore_could_not_put_back_are_named_and_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let here = make_profile(&["Juno"]);
        let before = fs::read(here.join("teammates.json")).unwrap();
        let aside = here.join("before-restore-20261004-201500");
        fs::create_dir(&aside).unwrap();
        fs::rename(here.join("teammates.json"), aside.join("teammates.json")).unwrap();
        note_restoring(&here, &aside, false).unwrap();
        let allow = |mode: u32| fs::set_permissions(&aside, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o555);
        let first = apply_pending_restore(&here, "0.614.0", at());
        let said = take_last_restore(&here);
        allow(0o755);
        assert!(first.is_none());
        assert_eq!(
            restore_notice_line(&said.expect("the person is told")),
            "The restore was cut off, and not all of your files could be put back yet. They are safe in \"before-restore-20261004-201500\", in Locust's profile folder. Quit Locust and open it again before you go on."
        );
        assert_eq!(fs::read(aside.join("teammates.json")).unwrap(), before);

        assert!(!apply_pending_restore(&here, "0.614.0", at()).unwrap().ok);
        assert_eq!(fs::read(here.join("teammates.json")).unwrap(), before);
        assert!(!here.join(RESTORING_FILE).exists() && !aside.exists());
        let _ = fs::remove_dir_all(&here);
    }

    #[test]
    fn restore_revalidates_at_start_and_rolls_back_on_partial_copy_failure() {
        let source = make_profile(&["Wren"]);
        let folder = do_backup(&source);
        let here = make_profile(&["Juno"]);

        request_restore(&folder, &here, "0.614.0", 0, Utc::now()).unwrap();
        fs::write(
            folder.join("profile/routines.json"),
            format!("{}\n", json!({"schemaVersion": 3, "routines": []})),
        )
        .unwrap();
        let outcome = apply_pending_restore(&here, "0.614.0", at()).unwrap();
        assert!(!outcome.ok);
        assert!(outcome
            .reason
            .as_deref()
            .unwrap()
            .contains("routines.json has changed"));
        let tms: Value =
            serde_json::from_str(&fs::read_to_string(here.join("teammates.json")).unwrap()).unwrap();
        assert_eq!(tms["teammates"], json!([{"name": "Juno"}]));
        assert!(here.join(LAST_RESTORE_FILE).exists());
        assert!(!fs::read_dir(&here)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("before-restore-")));

        // Partial copy failure rollback
        let folder2 = do_backup(&make_profile(&["Wren", "Atlas"]));
        let before = fs::read_to_string(here.join("teammates.json")).unwrap();
        request_restore(&folder2, &here, "0.614.0", 0, Utc::now()).unwrap();
        let mut copies = 0usize;
        let outcome = apply_pending_restore_with_copy(&here, "0.614.0", at(), |from, to| {
            copies += 1;
            if copies == 4 {
                return Err(io::Error::other("the disk is full"));
            }
            fs::copy(from, to).map(|_| ())
        })
        .unwrap();
        assert!(!outcome.ok);
        assert!(outcome
            .reason
            .as_deref()
            .unwrap()
            .contains("nothing was changed: the disk is full"));
        assert_eq!(fs::read_to_string(here.join("teammates.json")).unwrap(), before);
        assert!(!fs::read_dir(&here)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("before-restore-")));

        let _ = fs::remove_dir_all(&source);
        let _ = fs::remove_dir_all(&here);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
        let _ = fs::remove_dir_all(folder2.parent().unwrap());
    }

    #[test]
    fn a_failed_restore_whose_note_cannot_be_written_waits_for_the_next_start() {
        let folder = do_backup(&make_profile(&["Wren", "Atlas"]));
        let here = make_profile(&["Juno"]);
        let before = fs::read_to_string(here.join("teammates.json")).unwrap();
        request_restore(&folder, &here, "0.614.0", 0, Utc::now()).unwrap();
        let in_the_way = here.join(RESTORING_FILE).with_extension("json.tmp");
        let outcome = apply_pending_restore_with_copy(&here, "0.614.0", at(), |_, _| {
            fs::create_dir(&in_the_way)?;
            Err(io::Error::other("the disk is full"))
        })
        .unwrap();
        let aside = PathBuf::from(outcome.aside.as_deref().expect("said where it is"));
        assert!(!outcome.ok);
        assert_eq!(fs::read_to_string(aside.join("teammates.json")).unwrap(), before, "still set aside, all of it");
        fs::remove_dir(&in_the_way).unwrap();
        let next = apply_pending_restore(&here, "0.614.0", at()).unwrap();
        assert!(!next.ok && next.aside.is_none());
        assert_eq!(fs::read_to_string(here.join("teammates.json")).unwrap(), before);
        assert!(!aside.exists() && !here.join(RESTORING_FILE).exists());
        let _ = fs::remove_dir_all(&here);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    /// Two that both looked and found no folder wrote into one, and the one that then failed took the other's away.
    #[test]
    fn of_backups_begun_together_in_one_minute_one_is_written_and_stays() {
        let root = make_profile(&["Wren", "Atlas"]);
        for _ in 0..10 {
            let parent = temp_dir("locust-backup-together");
            let together = std::sync::Barrier::new(8);
            let made: Vec<_> = std::thread::scope(|scope| {
                let each: Vec<_> = (0..8).map(|_| scope.spawn(|| {
                    together.wait();
                    write_backup(&root, &parent, "0.614.0", at())
                })).collect();
                each.into_iter().map(|one| one.join().unwrap()).collect()
            });
            assert_eq!(made.iter().filter(|one| one.is_ok()).count(), 1);
            assert!(made.iter().filter_map(|one| one.as_ref().err()).all(|why| why.contains("is already there")));
            assert!(read_backup(&parent.join(backup_folder_name(at())), "0.614.0").is_ok());
            let _ = fs::remove_dir_all(&parent);
        }
        let _ = fs::remove_dir_all(&root);
    }

    // case: says what a restore did after the restart, or that it changed nothing
    // Electron: apps/desktop/src/renderer/src/backupWords.test.ts:21
    #[test]
    fn restore_says_what_happened_or_that_nothing_changed() {
        let none = BackupCounts::default();
        assert_eq!(
            restore_notice_line(&RestoreOutcome {
                ok: true,
                folder: "C:\\b\\Locust backup 2026-10-04 2015".into(),
                at: String::new(),
                aside: Some("C:\\p\\before-restore-20261004-201500".into()),
                counts: Some(BackupCounts {
                    teammates: 2,
                    ..none
                }),
                reason: None,
            }),
            "Restored 2 teammates from \"Locust backup 2026-10-04 2015\". What was here before is kept in \"before-restore-20261004-201500\", in Locust's profile folder."
        );
        assert_eq!(
            restore_notice_line(&RestoreOutcome {
                ok: false,
                folder: "C:\\b".into(),
                at: String::new(),
                aside: None,
                counts: None,
                reason: Some("The backup is missing teammates.json.".into()),
            }),
            "The restore was not applied, and nothing here changed. The backup is missing teammates.json."
        );
    }

    // case: says what a backup did and where, by the folder's own name
    // Electron: apps/desktop/src/renderer/src/backupWords.test.ts:15
    #[test]
    fn backup_says_what_and_where_by_the_folders_own_name() {
        let none = BackupCounts::default();
        assert_eq!(
            backed_up_line(
                "C:\\Users\\me\\Backups\\Locust backup 2026-10-04 2015",
                &BackupCounts {
                    teammates: 2,
                    conversations: 3,
                    ..none.clone()
                },
                "1.2 MB"
            ),
            "Backed up 2 teammates and 3 conversations (1.2 MB) to \"Locust backup 2026-10-04 2015\"."
        );
        assert_eq!(folder_name("D:/x/y/"), "y");
    }

    // case: names what has something in it, in the person's own nouns, one and many
    // Electron: apps/desktop/src/renderer/src/backupWords.test.ts:8
    #[test]
    fn backup_names_only_what_is_there_in_the_persons_nouns() {
        let none = BackupCounts::default();
        assert_eq!(
            counts_line(&BackupCounts {
                teammates: 6,
                routines: 1,
                memories: 106,
                conversations: 186,
                ..none.clone()
            }),
            "6 teammates, 1 routine, 106 memories and 186 conversations"
        );
        assert_eq!(
            counts_line(&BackupCounts {
                rules: 1,
                conversations: 1,
                ..none.clone()
            }),
            "1 saved approval and 1 conversation"
        );
        assert_eq!(
            counts_line(&BackupCounts {
                teammates: 1,
                ..none.clone()
            }),
            "1 teammate"
        );
        assert_eq!(counts_line(&none), "nothing yet");
    }

    #[test]
    fn backup_words_match_electron() {
        let none = BackupCounts::default();
        assert_eq!(
            counts_line(&BackupCounts {
                teammates: 6,
                routines: 1,
                memories: 106,
                conversations: 186,
                ..none.clone()
            }),
            "6 teammates, 1 routine, 106 memories and 186 conversations"
        );
        assert_eq!(
            counts_line(&BackupCounts {
                rules: 1,
                conversations: 1,
                ..none.clone()
            }),
            "1 saved approval and 1 conversation"
        );
        assert_eq!(
            counts_line(&BackupCounts {
                teammates: 1,
                ..none.clone()
            }),
            "1 teammate"
        );
        assert_eq!(counts_line(&none), "nothing yet");
        assert_eq!(
            backed_up_line(
                "C:\\Users\\me\\Backups\\Locust backup 2026-10-04 2015",
                &BackupCounts {
                    teammates: 2,
                    conversations: 3,
                    ..none.clone()
                },
                "1.2 MB"
            ),
            "Backed up 2 teammates and 3 conversations (1.2 MB) to \"Locust backup 2026-10-04 2015\"."
        );
        assert_eq!(folder_name("D:/x/y/"), "y");
        assert_eq!(
            restore_notice_line(&RestoreOutcome {
                ok: true,
                folder: "C:\\b\\Locust backup 2026-10-04 2015".into(),
                at: String::new(),
                aside: Some("C:\\p\\before-restore-20261004-201500".into()),
                counts: Some(BackupCounts {
                    teammates: 2,
                    ..none
                }),
                reason: None,
            }),
            "Restored 2 teammates from \"Locust backup 2026-10-04 2015\". What was here before is kept in \"before-restore-20261004-201500\", in Locust's profile folder."
        );
        assert_eq!(
            restore_notice_line(&RestoreOutcome {
                ok: false,
                folder: "C:\\b".into(),
                at: String::new(),
                aside: None,
                counts: None,
                reason: Some("The backup is missing teammates.json.".into()),
            }),
            "The restore was not applied, and nothing here changed. The backup is missing teammates.json."
        );
    }

    #[test]
    fn every_file_the_native_app_keeps_in_its_profile_is_classified() {
        // a-profile-backs-up-and-restores.test.ts:244
        // case: backed up, or left out with a reason
        let core_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let ui_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src");
        let re_join = regex::Regex::new(r#"(?:store|s)\.root\(\)\.join\("([^"]+)"\)"#).unwrap();
        let re_store = regex::Regex::new(r#"(?:seeded_json|save_json)\(\s*"([^"]+)""#).unwrap();
        let re_const = regex::Regex::new(r#"pub const [A-Z0-9_]+_FILE:\s*&str\s*=\s*"([^"]+)""#).unwrap();

        let mut named = std::collections::BTreeSet::new();
        let mut stack = vec![core_src, ui_src];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if p.file_name().is_some_and(|n| n != "tests") {
                        stack.push(p);
                    }
                } else if p.extension().is_some_and(|e| e == "rs") {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.ends_with("_tests.rs") || name == "tests.rs" {
                        continue;
                    }
                    // This mounted-window fixture is compiled ONLY with
                    // test-hooks, not in the shipped profile. Keep the
                    // exception exact and fail if it becomes a product module.
                    if p.ends_with("cloud_service/window_fixture.rs") {
                        let module = include_str!("cloud_service.rs");
                        assert!(regex::Regex::new(r#"(?m)#\[cfg\(all\(unix,\s*feature\s*=\s*"test-hooks"\)\)\]\s*#\[path\s*=\s*"cloud_service/window_fixture.rs"\]\s*pub mod window_fixture;"#).unwrap().is_match(module),
                            "the cloud window fixture must remain test-hooks only");
                        continue;
                    }
                    let text = fs::read_to_string(&p).unwrap();
                    let prod = text.split("#[cfg(test)]").next().unwrap_or(&text);
                    for cap in re_join.captures_iter(prod) {
                        named.insert(cap[1].to_owned());
                    }
                    for cap in re_store.captures_iter(prod) {
                        named.insert(cap[1].to_owned());
                    }
                    for cap in re_const.captures_iter(prod) {
                        named.insert(cap[1].to_owned());
                    }
                }
            }
        }
        named.insert(crate::away::AWAY_FILE.to_owned());
        named.insert(crate::folders::FOLDERS_FILE.to_owned());
        named.insert(crate::references::FILE.to_owned());
        named.insert(crate::door::CONNECTION_FILE.to_owned());
        named.insert(crate::door::SETTINGS_FILE.to_owned());
        named.insert(crate::window_run::DIRECTORY.to_owned());

        let mut classified = std::collections::BTreeSet::new();
        for &f in BACKED_UP_FILES {
            classified.insert(f);
        }
        for &f in BACKED_UP_FOLDERS {
            classified.insert(f);
        }
        for &(f, _) in LEFT_OUT {
            classified.insert(f);
        }

        let unclassified: Vec<String> = named
            .into_iter()
            .filter(|n| !classified.contains(n.as_str()))
            .collect();
        assert_eq!(unclassified, Vec::<String>::new(), "Unclassified files in native data folder");
    }
}

#[cfg(test)]
#[path = "other_app_origin_sweep_tests.rs"]
mod other_app_origin_sweep_tests;

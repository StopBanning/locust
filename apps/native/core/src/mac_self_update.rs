//! A Mac Locust updates itself (Electron `main/mac-self-update.ts`).
//!
//! `MacUpdater` does every outside thing through `MacUpdaterOptions` seams: the releases list, the download, the commands
//! that open the disk image, ask its app what it is and copy it, the swap script's launch and the quit. It takes only
//! the Rust app's own images (`RUST_APP`), never Electron's, which are signed with the same key. Unit tests provide stand-ins;
//! `this_mac` fills them with the real ones (`download_release`, `run_command`, `start_swap`), and it is itself reached
//! only once the self-update switch is on with a feed set (`updates::this_copys_update_service`). The end-to-end test
//! is `mac_self_update_live_tests.rs`: a file server on this machine, a temp app, nothing from the network or in
//! `/Applications`.

use crate::updates::{
    CheckForUpdatesResult, EventListener, EventPayload, NO_FEED_MESSAGE, RUST_APP, UpdateCheck, UpdateInfo, UpdaterLike,
    newer_mac_release,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The swap, as the shell runs it once Locust has gone (`SWAP_SCRIPT` in `main/mac-self-update.ts`).
pub const SWAP_SCRIPT: &str = "\
#!/bin/sh
# Locust, updating itself on a Mac (mac-self-update.ts). Waits for the old app to exit,
# puts the new one in its place, puts the old one back if that fails, and opens it.
PID=\"$1\"; APP=\"$2\"; NEW=\"$3\"; OLD=\"$APP.replaced\"
i=0
while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 600 ]; do sleep 0.2; i=$((i+1)); done
# A timeout is a refusal, not proof the process went away.
if kill -0 \"$PID\" 2>/dev/null; then exit 1; fi
# A previous interrupted swap may have left the only old app in OLD.
# Never delete it before restoring the app's name.
if [ ! -e \"$APP\" ] && [ -d \"$OLD\" ]; then mv \"$OLD\" \"$APP\" || exit 1; fi
if [ ! -d \"$APP\" ]; then exit 1; fi
rm -rf \"$OLD\"
if mv \"$APP\" \"$OLD\"; then
  if mv \"$NEW\" \"$APP\"; then rm -rf \"$OLD\"; else mv \"$OLD\" \"$APP\"; fi
fi
# Only the Mac CI check passes more: its copy reopens on its own profile, behind the windows in front.
shift 3
if [ \"$#\" -gt 0 ]; then open -g \"$APP\" --args \"$@\"; else open \"$APP\"; fi
";

fn posix_dirname(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/",
        Some(idx) => &trimmed[..idx],
        None => ".",
    }
}

/// The `Locust.app` this process runs from, when it can replace itself there (`macSelfUpdateTarget` in
/// `main/mac-self-update.ts`).
pub fn mac_self_update_target<F>(exec_path: &str, can_write: F) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    let bundle = posix_dirname(posix_dirname(posix_dirname(exec_path)));
    if !bundle.ends_with(".app") {
        return None;
    }
    if bundle.starts_with("/Volumes/") || bundle.contains("/AppTranslocation/") {
        return None;
    }
    if can_write(posix_dirname(bundle)) {
        Some(bundle.to_owned())
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    pub code: Option<i32>,
    pub output: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestImage {
    pub path: PathBuf,
    pub version: String,
}

pub type FetchReleasesFn = Arc<dyn Fn() -> Result<serde_json::Value, String> + Send + Sync>;
pub type DownloadFn =
    Arc<dyn Fn(&str, &Path, &dyn Fn(u8)) -> Result<(), String> + Send + Sync>;
pub type RunCommandFn = Arc<dyn Fn(&str, &[&str]) -> CommandOutput + Send + Sync>;
pub type StartSwapFn = Arc<dyn Fn(&Path, &[String]) + Send + Sync>;
pub type QuitFn = Arc<dyn Fn() + Send + Sync>;

pub struct MacUpdaterOptions {
    pub current_version: String,
    pub arch: String,
    pub bundle: PathBuf,
    pub cache_folder: PathBuf,
    pub quit: QuitFn,
    pub pid: Option<u32>,
    pub fetch_releases: Option<FetchReleasesFn>,
    pub download: Option<DownloadFn>,
    pub run: Option<RunCommandFn>,
    pub start_swap: Option<StartSwapFn>,
    pub test_image: Option<TestImage>,
    pub relaunch: Vec<String>,
    /// The public key an update's signature is checked with: Locust's own (`update_signature::UPDATE_SIGNING_KEY`)
    /// unless a test gives its own.
    pub update_key: Option<[u8; 32]>,
}

fn parse_strict_triple(version: &str) -> Option<[u128; 3]> {
    let mut parts = version.split('.');
    let major = parts.next()?;
    let minor = parts.next()?;
    let patch = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    for part in [major, minor, patch] {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    Some([
        major.parse().ok()?,
        minor.parse().ok()?,
        patch.parse().ok()?,
    ])
}

fn parse_mac_dmg_version(file_name: &str) -> Option<[u128; 3]> {
    let rest = file_name.strip_prefix("Locust-")?;
    let version = rest
        .strip_suffix("-mac-arm64.dmg")
        .or_else(|| rest.strip_suffix("-mac-x64.dmg"))?;
    parse_strict_triple(version)
}

/// Only at startup, before an update can be downloaded or installed (`removeInstalledImages` in
/// `main/mac-self-update.ts`).
pub fn remove_installed_images(folder: &Path, current_version: &str) {
    let Some(current) = parse_strict_triple(current_version) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Some(version) = parse_mac_dmg_version(name_str) else {
            continue;
        };
        if version > current {
            continue;
        }
        let _ = std::fs::remove_file(entry.path());
    }
}

/// Why a release not signed with Locust's own key is refused (Electron mac-self-update.ts:204, a `NotLocustsOwn`).
const NOT_SIGNED: &str = "The release is not signed with Locust's own key, so it was not downloaded or installed.";

/// Why a release that does not say it is the Rust app is refused before it is downloaded, and why an image whose app does
/// not say so is refused before anything of it is copied. Electron has no such check: its images are the ones refused.
const ENTRY_NOT_RUST: &str = "The release does not say it is the Rust Locust, so it was not downloaded or installed.";
const IMAGE_NOT_RUST: &str = "The disk image does not hold the Rust Locust, so it was not installed.";
/// The Info.plist key scripts/bundle-mac.sh gives the Rust app's release, holding `RUST_APP`.
const APP_KEY: &str = "LocustApp";

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn unique_temp_path(prefix: &str, suffix: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{prefix}{}-{nanos}-{n}{suffix}", std::process::id()))
}

struct MacUpdaterInner {
    auto_download: bool,
    allow_prerelease: bool,
    channel: Option<String>,
    allow_downgrade: Option<bool>,
    auto_install_on_app_quit: bool,
    listeners: HashMap<String, Vec<EventListener>>,
    found: Option<crate::updates::MacRelease>,
    ready: Option<crate::updates::MacRelease>,
    // The stage name is fixed beside the bundle, even for separate data
    // folders. Keep the OS lease while this updater can offer the stage.
    stage_owner: Option<crate::shared_write::Locked>,
    #[cfg(any(target_os="macos",target_os="linux"))]
    prepared: Option<crate::update_exchange::PreparedIdentity>,
    /// The version and SHA-256 of each image opened in this launch and refused as not the Rust app: an hourly look
    /// says so again without downloading it again, and a look the person asks for starts afresh.
    refused: HashSet<(String, String)>,
}

#[derive(Clone)]
pub struct MacUpdater {
    options: Arc<MacUpdaterOptions>,
    staged: PathBuf,
    inner: Arc<Mutex<MacUpdaterInner>>,
    /// In-process serialization of prepare and the final handoff. The OS
    /// lease is separate and shared by other updaters in this bundle folder.
    serial: Arc<Mutex<()>>,
    #[cfg(any(target_os="macos",target_os="linux"))]
    native_exchange: bool,
}

pub fn create_mac_updater(options: MacUpdaterOptions) -> MacUpdater {
    remove_installed_images(&options.cache_folder, &options.current_version);
    let staged = options
        .bundle
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".Locust-update.app");
    MacUpdater {
        options: Arc::new(options),
        staged,
        serial: Arc::new(Mutex::new(())),
        #[cfg(any(target_os="macos",target_os="linux"))]
        native_exchange: false,
        inner: Arc::new(Mutex::new(MacUpdaterInner {
            auto_download: false,
            allow_prerelease: false,
            channel: None,
            allow_downgrade: None,
            auto_install_on_app_quit: false,
            listeners: HashMap::new(),
            found: None,
            ready: None,
            stage_owner: None,
            #[cfg(any(target_os="macos",target_os="linux"))]
            prepared: None,
            refused: HashSet::new(),
        })),
    }
}

impl MacUpdater {
    fn emit(&self, event: &str, payload: Option<EventPayload>) {
        let listeners = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listeners
            .get(event)
            .cloned()
            .unwrap_or_default();
        for listener in listeners {
            listener(payload.clone());
        }
    }

    fn run_cmd(&self, command: &str, args: &[&str]) -> CommandOutput {
        match &self.options.run {
            Some(run) => run(command, args),
            None => CommandOutput {
                code: None,
                output: NO_FEED_MESSAGE.to_owned(),
            },
        }
    }

    fn download_release(&self, release: &crate::updates::MacRelease) -> Result<(), String> {
        if let Err(err) = self.prepare(release) {
            if err == IMAGE_NOT_RUST
                && let Some(sha256) = &release.sha256
            {
                let refused = (release.version.clone(), sha256.clone());
                self.inner.lock().unwrap_or_else(|e| e.into_inner()).refused.insert(refused);
            }
            // Refused for its signature: the window says so in its own words (Electron `NotLocustsOwn`, 1e1b39a78).
            let payload = match err.as_str() {
                NOT_SIGNED => EventPayload::not_locusts_own(err.clone()),
                ENTRY_NOT_RUST | IMAGE_NOT_RUST => EventPayload::not_the_rust_app(err.clone()),
                _ => EventPayload::error(err.clone()),
            };
            self.emit("error", Some(payload));
            return Err(err);
        }
        Ok(())
    }

    fn claim_stage(&self) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.stage_owner.is_some() { return Ok(()); }
        let path = self.staged.with_extension("lock");
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).map_err(|_| "The update folder could not be opened. Locust was not changed.")?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("The update folder could not be opened. Locust was not changed.".into());
        }
        file.try_lock().map_err(|_| "Another Locust is preparing an update in this folder. Locust was not changed.")?;
        inner.stage_owner = Some(crate::shared_write::Locked::new(file));
        Ok(())
    }

    fn prepare(&self, release: &crate::updates::MacRelease) -> Result<(), String> {
        let _preparing = match self.serial.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err("An update is already being prepared.".into()),
        };
        // A superseding attempt cannot offer the earlier stage after losing
        // or partially replacing it. The running app is never touched here.
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ready = None;

        let image = if let Some(test_image) = &self.options.test_image {
            self.claim_stage()?;
            test_image.path.clone()
        } else {
            // No digest, no update (0.543, the 0.536 review SEC-06): its absence is a release that cannot be checked.
            let Some(expected_sha256) = &release.sha256 else {
                return Err(
                    "The release does not say what the download should be, so it was not installed."
                        .into(),
                );
            };
            // Not signed with Locust's own key, no update (13 Dec 2026, update_signature.rs): the digest comes from the
            // same place as the image, so only the signature says the image is Locust's. Checked before downloading.
            let key = self.options.update_key.or_else(|| {
                crate::update_signature::ed25519_public_key(crate::update_signature::UPDATE_SIGNING_KEY)
            });
            let signed = match (&release.name, key) {
                (Some(name), Some(key)) => crate::update_signature::update_signature_holds(
                    &crate::update_signature::update_manifest(&release.version, name, expected_sha256),
                    release.signature.as_deref(),
                    &key,
                ),
                _ => false,
            };
            if !signed {
                return Err(NOT_SIGNED.into());
            }
            // Signed, but maybe Electron's: both apps' images carry the same name and key. The entry's word is not under
            // the signature, so it only saves a download; the image's own word, below, is what is relied on.
            if release.app.as_deref() != Some(RUST_APP) {
                return Err(ENTRY_NOT_RUST.into());
            }
            let image = (release.version.clone(), expected_sha256.clone());
            if self.inner.lock().unwrap_or_else(|e| e.into_inner()).refused.contains(&image) {
                return Err(IMAGE_NOT_RUST.into());
            }
            self.claim_stage()?;
            std::fs::create_dir_all(&self.options.cache_folder).map_err(|e| e.to_string())?;
            let img = self.options.cache_folder.join(format!(
                "Locust-{}-mac-{}.dmg",
                release.version, self.options.arch
            ));
            let download = self
                .options
                .download
                .as_ref()
                .ok_or_else(|| NO_FEED_MESSAGE.to_owned())?;
            download(&release.url, &img, &|percent| {
                self.emit(
                    "download-progress",
                    Some(EventPayload::percent(f64::from(percent))),
                );
            })?;
            let facts = std::fs::metadata(&img).map_err(|e| e.to_string())?;
            if let Some(expected_size) = release.size
                && facts.len() != expected_size
            {
                return Err("The download is not the size the release states.".into());
            }
            let bytes = std::fs::read(&img).map_err(|e| e.to_string())?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            if &digest != expected_sha256 {
                return Err("The download does not match the release it came from.".into());
            }
            img
        };

        let mount = unique_temp_path("locust-update-mount-", "");
        std::fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
        let image_str = image.to_string_lossy().into_owned();
        let mount_str = mount.to_string_lossy().into_owned();
        let attached = self.run_cmd(
            "hdiutil",
            &[
                "attach",
                &image_str,
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
                &mount_str,
            ],
        );
        if attached.code != Some(0) {
            let _ = std::fs::remove_dir_all(&mount);
            let detail: String = attached.output.trim().chars().take(200).collect();
            return Err(format!("The disk image would not open: {detail}"));
        }

        let stage_result = (|| -> Result<(), String> {
            let source = mount.join("Locust.app");
            if !source.exists() {
                return Err("The disk image holds no Locust.app.".into());
            }
            // The image is the one Locust's key signed (its SHA-256 is in what was signed), so its Info.plist is as the
            // release step wrote it. Asked before the copy: an app that is not the Rust one never lands beside this one.
            let plist = source.join("Contents/Info.plist").to_string_lossy().into_owned();
            let says = self.run_cmd("plutil", &["-extract", APP_KEY, "raw", "-o", "-", &plist]);
            if says.code != Some(0) || says.output.trim() != RUST_APP {
                return Err(IMAGE_NOT_RUST.into());
            }
            match std::fs::remove_dir_all(&self.staged) {
                Ok(()) => {},
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
                Err(_) => return Err("The old staged update could not be removed. Locust was not changed.".into()),
            }
            let source_str = source.to_string_lossy().into_owned();
            let staged_str = self.staged.to_string_lossy().into_owned();
            let copied = self.run_cmd("ditto", &[&source_str, &staged_str]);
            if copied.code != Some(0) {
                // ditto may have created only part of the app, e.g. a full disk.
                let _ = std::fs::remove_dir_all(&self.staged);
                let detail: String = copied.output.trim().chars().take(200).collect();
                return Err(format!("The new Locust could not be copied: {detail}"));
            }
            let _ = self.run_cmd("xattr", &["-dr", "com.apple.quarantine", &staged_str]);
            Ok(())
        })();

        // Asked again when macOS says the disk is busy: an image left attached holds memory until the Mac restarts.
        for tries_left in (0..3).rev() {
            if self.run_cmd("hdiutil", &["detach", &mount_str, "-force"]).code == Some(0) || tries_left == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let _ = std::fs::remove_dir_all(&mount);

        stage_result?;
        #[cfg(any(target_os="macos",target_os="linux"))]
        if self.native_exchange {
            let checked=crate::update_exchange::prepared(&self.options.bundle).map_err(|e|e.to_string())?;
            self.inner.lock().unwrap_or_else(|e|e.into_inner()).prepared=Some(checked);
        }
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ready = Some(release.clone());
        self.emit(
            "update-downloaded",
            Some(EventPayload::version(release.version.clone())),
        );
        Ok(())
    }
}

impl UpdaterLike for MacUpdater {
    // The signed release-list reader chooses newer_mac_release from one
    // feed; its stored Electron-like channel does not select another list.
    fn supports_update_lanes(&self) -> bool { false }
    fn auto_download(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_download
    }
    fn set_auto_download(&mut self, value: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_download = value;
    }
    fn allow_prerelease(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow_prerelease
    }
    fn set_allow_prerelease(&mut self, value: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow_prerelease = value;
    }
    fn channel(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .channel
            .clone()
    }
    fn set_channel(&mut self, value: Option<&str>) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).channel = value.map(str::to_owned);
    }
    fn allow_downgrade(&self) -> Option<bool> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow_downgrade
    }
    fn set_allow_downgrade(&mut self, value: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow_downgrade = Some(value);
    }
    fn auto_install_on_app_quit(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_install_on_app_quit
    }
    fn set_auto_install_on_app_quit(&mut self, value: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_install_on_app_quit = value;
    }

    fn check_for_updates(&mut self) -> Result<Option<CheckForUpdatesResult>, String> {
        // Standalone updater callers can still complete the download themselves; the service
        // takes the check and download separately so its receipts appear in order.
        let UpdateCheck { mut result, download } = self.check_for_updates_deferred()?;
        if let Some(answer) = &mut result {
            answer.download_result = download.map(|run| run());
        }
        Ok(result)
    }

    fn forget_refused_images(&mut self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).refused.clear();
    }

    fn check_for_updates_deferred(&mut self) -> Result<UpdateCheck, String> {
        let release = if let Some(test_image) = &self.options.test_image {
            Some(crate::updates::MacRelease {
                version: test_image.version.clone(),
                url: String::new(),
                size: None,
                sha256: None,
                name: None,
                signature: None,
                app: None,
            })
        } else {
            let fetch = self
                .options
                .fetch_releases
                .as_ref()
                .ok_or_else(|| NO_FEED_MESSAGE.to_owned())?;
            let list = fetch()?;
            newer_mac_release(&list, &self.options.current_version, &self.options.arch)
        };
        let Some(release) = release else {
            return Ok(UpdateCheck {
                result: Some(CheckForUpdatesResult {
                    update_info: UpdateInfo {
                        version: self.options.current_version.clone(),
                        files: None,
                    },
                    is_update_available: Some(false),
                    download_result: None,
                }),
                download: None,
            });
        };
        let (already_ready, auto_download) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.found = Some(release.clone());
            (
                guard.ready.as_ref() == Some(&release) && self.staged.is_dir() && guard.stage_owner.is_some(),
                guard.auto_download,
            )
        };
        if already_ready {
            self.emit(
                "update-downloaded",
                Some(EventPayload::version(release.version.clone())),
            );
        }
        let result = CheckForUpdatesResult {
            update_info: UpdateInfo { version: release.version.clone(), files: None },
            is_update_available: Some(true),
            download_result: None,
        };
        let download = (auto_download && !already_ready).then(|| {
            let updater = self.clone();
            Box::new(move || updater.download_release(&release))
                as Box<dyn FnOnce() -> Result<(), String> + Send>
        });
        Ok(UpdateCheck { result: Some(result), download })
    }

    fn download_update(&mut self) -> Result<(), String> {
        let found = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .found
            .clone();
        let Some(release) = found else {
            return Err("There is nothing to download.".into());
        };
        self.download_release(&release)
    }

    fn quit_and_install(&mut self, _is_silent: Option<bool>, _is_force_run_after: Option<bool>) {
        // The service has reserved the Ready receipt and excluded future
        // checks; the downloaded event may have happened just before the
        // staging worker returned. Let that last worker leave the gate.
        let _preparing = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.ready.is_none() || !self.staged.is_dir() || guard.stage_owner.is_none() {
                return;
            }
        }
        #[cfg(any(target_os="macos",target_os="linux"))]
        if self.native_exchange {
            let mut guard=self.inner.lock().unwrap_or_else(|e| e.into_inner());
            // The already verified staging receipt and the held lease above
            // authorize exactly this handoff. Nothing is renamed in this process.
            let Some(checked)=guard.prepared else{return;};
            match crate::update_exchange::handoff(&self.options.bundle,guard.stage_owner.as_ref().unwrap(),checked){
                Ok(mut child)=>{
                    guard.ready=None;
                    guard.stage_owner.take().unwrap().handoff();
                    drop(guard);
                    // A real parent exits now. If a stand-in returns, reap.
                    std::thread::spawn(move||{let _=child.wait();});
                    (self.options.quit)();
                }
                Err(_)=>{
                    // The durable Pending/Failed receipt belongs to the next
                    // launch. No helper started, so do not pretend it did.
                    let _=crate::update_exchange::note_handoff_failure(&self.options.cache_folder);
                    eprintln!("{}",crate::update_exchange::INTERRUPTED);
                    #[cfg(all(target_os="macos",not(any(test,feature="test-hooks"))))]
                    reopen_once_closed(&self.options.bundle);
                }
            }
            return;
        }
        let Some(start_swap) = &self.options.start_swap else { return };
        let script = unique_temp_path("locust-swap-", ".sh");
        if std::fs::write(&script, SWAP_SCRIPT).is_err() {
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        }
        let mut args = vec![
            self.options.pid.unwrap_or_else(std::process::id).to_string(),
            self.options.bundle.to_string_lossy().into_owned(),
            self.staged.to_string_lossy().into_owned(),
        ];
        if self.options.test_image.is_some() {
            args.extend(self.options.relaunch.iter().cloned());
        }
        // Install is one-shot for the verified stage, even if this caller
        // remains alive (a stand-in or a failed shutdown).
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ready = None;
        start_swap(&script, &args);
        (self.options.quit)();
    }

    fn on(&mut self, event: &str, listener: EventListener) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listeners
            .entry(event.to_owned())
            .or_default()
            .push(listener);
    }
}

/// Set only in test builds: where Locust's downloads address (`updates::DOWNLOADS`) is served from instead, so a test can
/// serve a release's disk image from this machine. A release build has no such seam and fetches only what the release
/// says.
#[cfg(test)]
const TEST_DOWNLOADS: &str = "LOCUST_TEST_SELF_UPDATE_DOWNLOADS";
#[cfg(test)]
const TEST_UPDATE_KEY: &str = "LOCUST_TEST_SELF_UPDATE_KEY";

/// The key an update's signature is checked with: Locust's own (None), except in a test build with `TEST_UPDATE_KEY`
/// set, where the end-to-end test signs its release with a key of its own, as `TEST_DOWNLOADS` points it at its server.
fn this_copys_update_key() -> Option<[u8; 32]> {
    #[cfg(test)]
    if let Ok(key) = std::env::var(TEST_UPDATE_KEY) {
        return crate::update_signature::ed25519_public_key(&key);
    }
    None
}

/// The address to fetch for a release's disk image: the release's own, except in a test build with `TEST_DOWNLOADS` set.
fn fetch_address(url: &str) -> String {
    #[cfg(test)]
    if let (Ok(base), Some(rest)) = (std::env::var(TEST_DOWNLOADS), url.strip_prefix(crate::updates::DOWNLOADS)) {
        return format!("{}/{rest}", base.trim_end_matches('/'));
    }
    url.to_owned()
}

/// Downloads `url` to `to`, saying the percent each time it changes (`download` in `createMacUpdater`): not through a
/// browser, so macOS does not mark the file quarantined. A refusal says what answered; a download that stops half way
/// leaves no file. The check against the release's size and digest is `MacUpdater::prepare`'s.
fn download_release(url: &str, to: &Path, on_percent: &dyn Fn(u8)) -> Result<(), String> {
    use std::io::{Read, Write};
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(30 * 60)).build();
    let response = match agent.get(&fetch_address(url)).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => return Err(format!("The download answered {code}.")),
        Err(other) => return Err(other.to_string()),
    };
    let total: u64 = response.header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut reader = response.into_reader();
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let copied = (|| -> Result<(), String> {
        let (mut received, mut said, mut chunk) = (0u64, None, vec![0u8; 64 * 1024]);
        loop {
            let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                return out.flush().map_err(|e| e.to_string());
            }
            out.write_all(&chunk[..n]).map_err(|e| e.to_string())?;
            received += n as u64;
            let percent = if total > 0 { (received.saturating_mul(100) / total).min(100) as u8 } else { 0 };
            if said != Some(percent) {
                said = Some(percent);
                on_percent(percent);
            }
        }
    })();
    if copied.is_err() {
        drop(out);
        let _ = std::fs::remove_file(to);
    }
    copied
}

/// Runs a command and says how it ended and what it printed (`runCommand` in `main/mac-self-update.ts`): the disk image
/// attached and detached, its app copied, the quarantine mark removed. A command that cannot start has no code.
fn run_command(command: &str, args: &[&str]) -> CommandOutput {
    use std::process::{Command, Stdio};
    match Command::new(command).args(args).stdin(Stdio::null()).output() {
        Ok(done) => CommandOutput {
            code: done.status.code(),
            output: format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)),
        },
        Err(error) => CommandOutput { code: None, output: error.to_string() },
    }
}

/// Starts the swap script apart from the app: its own process group, no terminal, so the app quitting does not take it
/// down (`spawn('/bin/sh', [script, ...args], { detached: true, stdio: 'ignore' })` in `main/mac-self-update.ts`).
fn start_swap(script: &Path, args: &[String]) {
    use std::process::{Command, Stdio};
    let mut swap = Command::new("/bin/sh");
    swap.arg(script).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut swap, 0);
    let started = swap.spawn();
    if let Ok(mut child) = started {
        // Reaped once it ends, so a copy that is still running does not keep a finished swap as a zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

const THIS_ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };

/// Whether this person may put a file in `folder`: on a Mac or Linux not whether anyone may, which is all its
/// permissions say, so one who is not an administrator is offered the download to install by hand.
fn can_write(folder: &str) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: a NUL-terminated path that lives through the call.
        std::ffi::CString::new(folder).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(folder).is_ok_and(|facts| !facts.permissions().readonly())
    }
}

/// The update could not be handed over and Locust is closing: open it again once it has closed, as the person asked.
/// `open` on one that is still closing would only bring it forward.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-hooks"))))]
fn reopen_once_closed(bundle: &Path) {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    const WAIT: &str = "n=0; while kill -0 \"$1\" 2>/dev/null; do [ $n -lt 600 ] || exit 1; sleep 0.2; n=$((n+1)); done; exec /usr/bin/open \"$2\"";
    let _ = Command::new("/bin/sh")
        .args(["-c", WAIT, "sh", &std::process::id().to_string()])
        .arg(bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

fn fetch_releases(feed: &str, within: std::time::Duration) -> Result<serde_json::Value, String> {
    let agent = ureq::AgentBuilder::new().timeout(within).build();
    agent.get(feed).call().map_err(|e| e.to_string())?.into_json::<serde_json::Value>().map_err(|e| e.to_string())
}

/// A newer Locust for a copy that cannot replace itself, such as one opened from its disk image, to be installed by hand
/// (`MAC_RELEASE_CHANNEL`, main/index.ts:6424-6436): nothing for a copy that updates itself, which says so in its own
/// banner, and nothing when the list cannot be read. Nothing is downloaded here.
pub fn by_hand(feed: &str, current_version: &str) -> Option<crate::updates::MacRelease> {
    let exec = std::env::current_exe().ok()?;
    by_hand_for(&exec.to_string_lossy(), can_write, current_version, THIS_ARCH, || {
        fetch_releases(feed, std::time::Duration::from_secs(10))
    })
}

fn by_hand_for(
    exec_path: &str,
    can_write: impl Fn(&str) -> bool,
    current_version: &str,
    arch: &str,
    fetch: impl FnOnce() -> Result<serde_json::Value, String>,
) -> Option<crate::updates::MacRelease> {
    // `app.isPackaged`: a build run from its folder has no release to be replaced by.
    if !posix_dirname(posix_dirname(posix_dirname(exec_path))).ends_with(".app") {
        return None;
    }
    if mac_self_update_target(exec_path, can_write).is_some() {
        return None;
    }
    // Electron's images carry the same file name, so a release that does not say it is the Rust app is not offered.
    newer_mac_release(&fetch().ok()?, current_version, arch).filter(|release| release.app.as_deref() == Some(RUST_APP))
}

/// The self-updater for this copy, reading `feed`, when it runs from a `Locust.app` it can replace; None otherwise.
/// Only `updates::app_updater` asks for it (via `updates::this_copys_update_service`), and only once the self-update
/// switch is on with a feed set. Every seam is the real one: the releases list from `feed`, the disk image from the
/// release's own address, `hdiutil`/`ditto`/`xattr` for the image, the swap script started apart from the app, and the
/// quit, which ends this process once the swap is handed over: the window runs the install as the last step of its own
/// quit (src/ui/quit_to_install.rs), with every turn's ending written.
pub fn this_mac(feed: &str, current_version: &str) -> Option<MacUpdater> {
    let exec = std::env::current_exe().ok()?;
    let bundle = mac_self_update_target(&exec.to_string_lossy(), can_write)?;
    let cache_folder = crate::store::Store::local().ok()?.root().join("mac-updates");
    let feed = feed.to_owned();
    let fetch: FetchReleasesFn = Arc::new(move || fetch_releases(&feed, std::time::Duration::from_secs(30)));
    let updater=create_mac_updater(MacUpdaterOptions {
        current_version: current_version.to_owned(),
        arch: THIS_ARCH.to_owned(),
        bundle: PathBuf::from(bundle),
        cache_folder,
        quit: Arc::new(|| std::process::exit(0)),
        pid: Some(std::process::id()),
        fetch_releases: Some(fetch),
        download: Some(Arc::new(|url, to, on_percent| download_release(url, to, on_percent))),
        run: Some(Arc::new(|command, args| run_command(command, args))),
        start_swap: Some(Arc::new(|script, args| start_swap(script, args))),
        test_image: None,
        relaunch: Vec::new(),
        update_key: this_copys_update_key(),
    });
    // The existing Mac core live fixture executes a copy of the *test
    // harness*, whose main cannot dispatch the CLI helper. Keep that
    // fixture's legacy injected shell; actual app builds use exchange.
    #[cfg(all(not(test),any(target_os="macos",target_os="linux")))]
    let updater={let mut updater=updater;updater.native_exchange=true;updater};
    Some(updater)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_signature::test_signing::{new_key, public, sign};
    use ring::signature::Ed25519KeyPair;
    use serde_json::json;
    use std::sync::OnceLock;
    use std::sync::atomic::AtomicUsize;

    const BASE: &str = "https://dl.locust.lol";
    const IMAGE: &[u8] = b"a disk image, for the test";
    const NAME: &str = "Locust-0.517.0-mac-arm64.dmg";

    fn image_sha() -> String {
        format!("{:x}", Sha256::digest(IMAGE))
    }

    /// The key these tests' releases are signed with, as the release step signs (`update_signature::test_signing`).
    fn test_key() -> &'static Ed25519KeyPair {
        static KEY: OnceLock<Ed25519KeyPair> = OnceLock::new();
        KEY.get_or_init(new_key)
    }

    fn releases_signed(sha256: &str, signature: Option<String>) -> serde_json::Value {
        let mut list = json!([{
            "tag_name": "0.517.0",
            "assets": [{
                "name": NAME,
                "browser_download_url": format!("{BASE}/{NAME}"),
                "size": IMAGE.len(),
                "digest": format!("sha256:{sha256}"),
                "locust_app": RUST_APP,
            }]
        }]);
        if let Some(signature) = signature {
            list[0]["assets"][0]["locust_signature"] = json!(signature);
        }
        list
    }

    fn releases(sha256: &str) -> serde_json::Value {
        releases_signed(sha256, Some(sign(test_key(), "0.517.0", NAME, sha256)))
    }

    struct Harness {
        root: PathBuf,
        updater: MacUpdater,
        commands: Arc<Mutex<Vec<String>>>,
        swaps: Arc<Mutex<Vec<(PathBuf, Vec<String>)>>>,
        events: Arc<Mutex<Vec<String>>>,
        quits: Arc<AtomicUsize>,
        downloads: Arc<AtomicUsize>,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn setup(digest: &str, test_image: Option<TestImage>, relaunch: Vec<String>) -> Harness {
        setup_with(releases(digest), test_image, relaunch)
    }

    fn setup_with(list: serde_json::Value, test_image: Option<TestImage>, relaunch: Vec<String>) -> Harness {
        let root = unique_temp_path("locust-mac-update-", "");
        std::fs::create_dir_all(&root).unwrap();
        let commands: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let swaps: Arc<Mutex<Vec<(PathBuf, Vec<String>)>>> = Arc::new(Mutex::new(Vec::new()));
        let events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let quits = Arc::new(AtomicUsize::new(0));
        let downloads = Arc::new(AtomicUsize::new(0));

        let commands_run = Arc::clone(&commands);
        let swaps_cb = Arc::clone(&swaps);
        let quits_cb = Arc::clone(&quits);
        let downloads_cb = Arc::clone(&downloads);

        let mut updater = create_mac_updater(MacUpdaterOptions {
            current_version: "0.516.0".into(),
            arch: "arm64".into(),
            bundle: root.join("Locust.app"),
            cache_folder: root.join("cache"),
            quit: Arc::new(move || {
                quits_cb.fetch_add(1, Ordering::SeqCst);
            }),
            pid: Some(4242),
            fetch_releases: Some(Arc::new(move || Ok(list.clone()))),
            download: Some(Arc::new(move |_url, to, on_percent| {
                downloads_cb.fetch_add(1, Ordering::SeqCst);
                on_percent(100);
                std::fs::write(to, IMAGE).map_err(|e| e.to_string())
            })),
            run: Some(Arc::new(move |command, args| {
                let mut line = command.to_owned();
                for a in args {
                    line.push(' ');
                    line.push_str(a);
                }
                commands_run.lock().unwrap().push(line);
                if command == "ditto"
                    && let Some(dest) = args.get(1)
                {
                    let _ = std::fs::create_dir_all(dest);
                }
                if command == "hdiutil"
                    && args.first() == Some(&"attach")
                    && let Some(mount) = args.last()
                {
                    let _ = std::fs::create_dir_all(Path::new(mount).join("Locust.app"));
                }
                CommandOutput {
                    code: Some(0),
                    output: if command == "plutil" { format!("{RUST_APP}\n") } else { String::new() },
                }
            })),
            start_swap: Some(Arc::new(move |script, args| {
                swaps_cb
                    .lock()
                    .unwrap()
                    .push((script.to_path_buf(), args.to_vec()));
            })),
            test_image,
            relaunch,
            update_key: Some(public(test_key())),
        });

        for event in ["download-progress", "update-downloaded", "error"] {
            let events_cb = Arc::clone(&events);
            let name = event.to_owned();
            updater.on(
                event,
                Arc::new(move |_| {
                    events_cb.lock().unwrap().push(name.clone());
                }),
            );
        }
        updater.set_auto_download(true);

        Harness {
            root,
            updater,
            commands,
            swaps,
            events,
            quits,
            downloads,
        }
    }

    /// `/usr` is writable to someone, and not to the person: only the second says whether Locust can replace itself.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_only_an_administrator_may_change_is_not_one_it_can_write() {
        assert!(can_write(&std::env::temp_dir().to_string_lossy()));
        // SAFETY: no arguments, and it cannot fail.
        if unsafe { libc::geteuid() } != 0 {
            assert!(!can_write("/usr"));
        }
        assert!(!can_write("/no-such-folder"));
    }

    // case: a Locust.app in a folder it can write
    #[test]
    fn a_locust_app_in_a_folder_it_can_write() {
        assert_eq!(
            mac_self_update_target("/Applications/Locust.app/Contents/MacOS/Locust", |_| true),
            Some("/Applications/Locust.app".into())
        );
        assert_eq!(
            mac_self_update_target("/Applications/Locust.app/Contents/MacOS/Locust", |_| false),
            None
        );
    }

    // case: not from the disk image, nor macOS's translocated copy of a download, nor a bare binary
    #[test]
    fn not_from_the_disk_image_nor_macoss_translocated_copy_of_a_download_nor_a_bare_binary() {
        assert_eq!(
            mac_self_update_target(
                "/Volumes/Locust 0.516.0/Locust.app/Contents/MacOS/Locust",
                |_| true
            ),
            None
        );
        assert_eq!(
            mac_self_update_target(
                "/private/var/folders/x/AppTranslocation/ABC/d/Locust.app/Contents/MacOS/Locust",
                |_| true
            ),
            None
        );
        assert_eq!(
            mac_self_update_target("/usr/local/bin/locust", |_| true),
            None
        );
    }

    // case: finds the newer release, downloads it, checks it, and stages its app beside the running one
    #[test]
    fn finds_the_newer_release_downloads_it_checks_it_and_stages_its_app_beside_the_running_one() {
        let mut h = setup(&image_sha(), None, Vec::new());
        let result = h.updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.update_info.version, "0.517.0");
        assert_eq!(result.is_update_available, Some(true));
        assert_eq!(result.download_result, Some(Ok(())));
        assert!(
            h.events
                .lock()
                .unwrap()
                .contains(&"update-downloaded".to_owned())
        );
        let cmds = h.commands.lock().unwrap().clone();
        assert!(cmds.iter().any(|l| {
            l.starts_with("hdiutil attach") && l.contains("-nobrowse") && l.contains("-readonly")
        }));
        assert!(
            cmds.iter()
                .any(|l| l.starts_with("ditto ") && l.ends_with(".Locust-update.app"))
        );
        assert!(
            cmds.iter()
                .any(|l| l.starts_with("xattr -dr com.apple.quarantine"))
        );
        assert!(cmds.iter().any(|l| l.starts_with("hdiutil detach")));
    }

    // case: refuses a download that does not match the release, and installs nothing
    #[test]
    fn refuses_a_download_that_does_not_match_the_release_and_installs_nothing() {
        let mut h = setup(&"0".repeat(64), None, Vec::new());
        let result = h.updater.check_for_updates().unwrap().unwrap();
        let err = result
            .download_result
            .expect("download attempted")
            .expect_err("digest mismatch must fail");
        assert!(err.contains("does not match"), "{err}");
        let evs = h.events.lock().unwrap().clone();
        assert!(evs.contains(&"error".to_owned()));
        assert!(!evs.contains(&"update-downloaded".to_owned()));
        assert!(
            !h.commands
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.starts_with("ditto"))
        );
    }

    // A MAC UPDATE IS LOCUST'S OWN (13 Dec 2026, the code review's S3; Colin: "our own key"). The digest comes from the
    // same list that gives the image's address, so only the signature says the image is Locust's.

    // case: installs nothing not signed with Locust's own key, and downloads nothing first
    #[test]
    fn installs_nothing_not_signed_with_locusts_own_key_and_downloads_nothing_first() {
        let mut h = setup_with(releases_signed(&image_sha(), None), None, Vec::new());
        let result = h.updater.check_for_updates().unwrap().unwrap();
        let err = result
            .download_result
            .expect("download attempted")
            .expect_err("an unsigned release must fail");
        assert!(err.contains("not signed with Locust's own key"), "{err}");
        assert_eq!(h.downloads.load(Ordering::SeqCst), 0);
        let evs = h.events.lock().unwrap().clone();
        assert!(evs.contains(&"error".to_owned()));
        assert!(!evs.contains(&"update-downloaded".to_owned()));
        assert!(h.commands.lock().unwrap().is_empty());
    }

    // case: refuses a signature made with any other key
    #[test]
    fn refuses_a_signature_made_with_any_other_key() {
        let sha = image_sha();
        let other = sign(&new_key(), "0.517.0", NAME, &sha);
        let mut h = setup_with(releases_signed(&sha, Some(other)), None, Vec::new());
        let result = h.updater.check_for_updates().unwrap().unwrap();
        let err = result
            .download_result
            .expect("download attempted")
            .expect_err("another key's signature must fail");
        assert!(err.contains("not signed with Locust's own key"), "{err}");
        assert_eq!(h.downloads.load(Ordering::SeqCst), 0);
    }

    // case: refuses a signature carried over from another version, chip or image, or one that is not a signature
    #[test]
    fn refuses_a_signature_carried_over_from_another_version_chip_or_image_or_one_that_is_not_a_signature() {
        let sha = image_sha();
        for signature in [
            sign(test_key(), "0.516.0", "Locust-0.516.0-mac-arm64.dmg", &sha),
            sign(test_key(), "0.517.0", "Locust-0.517.0-mac-x64.dmg", &sha),
            sign(test_key(), "0.517.0", NAME, &"1".repeat(64)),
            "ed25519:not a signature".to_owned(),
        ] {
            let mut h = setup_with(releases_signed(&sha, Some(signature.clone())), None, Vec::new());
            let result = h.updater.check_for_updates().unwrap().unwrap();
            let err = result
                .download_result
                .expect("download attempted")
                .expect_err(&signature);
            assert!(err.contains("not signed with Locust's own key"), "{signature}: {err}");
            assert_eq!(h.downloads.load(Ordering::SeqCst), 0, "{signature}");
        }
    }

    // case: on Restart and install, hands the swap to the shell and quits
    #[test]
    fn on_restart_and_install_hands_the_swap_to_the_shell_and_quits() {
        let mut h = setup(&image_sha(), None, Vec::new());
        let result = h.updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.download_result, Some(Ok(())));
        h.updater.quit_and_install(Some(true), Some(true));
        assert_eq!(h.quits.load(Ordering::SeqCst), 1);
        let swaps = h.swaps.lock().unwrap().clone();
        assert_eq!(swaps.len(), 1);
        assert_eq!(
            swaps[0].1,
            vec![
                "4242".to_owned(),
                h.root.join("Locust.app").to_string_lossy().into_owned(),
                h.root
                    .join(".Locust-update.app")
                    .to_string_lossy()
                    .into_owned(),
            ]
        );
        assert_eq!(std::fs::read_to_string(&swaps[0].0).unwrap(), SWAP_SCRIPT);
        let _ = std::fs::remove_file(&swaps[0].0);
    }

    #[test]
    fn job246_update_one_ready_stage_hands_the_swap_over_once_even_if_the_caller_remains_alive() {
        let mut h = setup(&image_sha(), None, Vec::new());
        assert_eq!(h.updater.check_for_updates().unwrap().unwrap().download_result,Some(Ok(())));
        h.updater.quit_and_install(Some(true),Some(true));
        h.updater.quit_and_install(Some(true),Some(true));
        assert_eq!(h.quits.load(Ordering::SeqCst),1);
        let swaps=h.swaps.lock().unwrap();
        assert_eq!(swaps.len(),1);
        let _=std::fs::remove_file(&swaps[0].0);
    }

    // case: a person's update reopens Locust as it always has: the check's relaunch arguments are never passed
    #[test]
    fn a_persons_update_reopens_locust_as_it_always_has_the_checks_relaunch_arguments_are_never_passed()
    {
        let mut h = setup(
            &image_sha(),
            None,
            vec!["--user-data-dir=/elsewhere".into()],
        );
        let result = h.updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.download_result, Some(Ok(())));
        h.updater.quit_and_install(Some(true), Some(true));
        assert_eq!(h.quits.load(Ordering::SeqCst), 1);
        let swaps = h.swaps.lock().unwrap().clone();
        assert_eq!(swaps[0].1.len(), 3);
        let _ = std::fs::remove_file(&swaps[0].0);
    }

    // case: the Mac CI's check reopens its copy on its own profile, so on Colin's Mac it never opens his
    #[test]
    fn the_mac_cis_check_reopens_its_copy_on_its_own_profile_so_on_colins_mac_it_never_opens_his() {
        let mut h = setup(
            &image_sha(),
            Some(TestImage {
                path: PathBuf::from("/tmp/Locust-9.9.9-mac-arm64.dmg"),
                version: "9.9.9".into(),
            }),
            vec![
                "--user-data-dir=/tmp/check-profile".into(),
                "--use-mock-keychain".into(),
            ],
        );
        let result = h.updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.download_result, Some(Ok(())));
        h.updater.quit_and_install(Some(true), Some(true));
        assert_eq!(h.quits.load(Ordering::SeqCst), 1);
        let swaps = h.swaps.lock().unwrap().clone();
        assert_eq!(
            &swaps[0].1[3..],
            &[
                "--user-data-dir=/tmp/check-profile".to_owned(),
                "--use-mock-keychain".to_owned()
            ]
        );
        let _ = std::fs::remove_file(&swaps[0].0);
    }

    // case: offers nothing when this is already the newest
    #[test]
    fn offers_nothing_when_this_is_already_the_newest() {
        let root = unique_temp_path("locust-mac-update-", "");
        std::fs::create_dir_all(&root).unwrap();
        let sha = image_sha();
        let mut updater = create_mac_updater(MacUpdaterOptions {
            current_version: "0.517.0".into(),
            arch: "arm64".into(),
            bundle: root.join("Locust.app"),
            cache_folder: root.clone(),
            quit: Arc::new(|| {}),
            pid: None,
            fetch_releases: Some(Arc::new(move || Ok(releases(&sha)))),
            download: None,
            run: None,
            start_swap: None,
            test_image: None,
            relaunch: Vec::new(),
            update_key: None,
        });
        let result = updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.is_update_available, Some(false));
        let _ = std::fs::remove_dir_all(&root);
    }

    // case: puts the new app in the old one's place and leaves nothing behind
    #[test]
    fn puts_the_new_app_in_the_old_ones_place_and_leaves_nothing_behind() {
        let root = unique_temp_path("locust-swap-", "");
        std::fs::create_dir_all(&root).unwrap();
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake_open = bin.join("open");
        std::fs::write(&fake_open, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake_open, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let app = root.join("Locust.app");
        let next = root.join(".Locust-update.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("version"), "old").unwrap();
        std::fs::create_dir_all(&next).unwrap();
        std::fs::write(next.join("version"), "new").unwrap();
        let script = root.join("swap.sh");
        std::fs::write(&script, SWAP_SCRIPT).unwrap();
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let _ = std::process::Command::new("sh")
            .arg(&script)
            .arg("999999")
            .arg(&app)
            .arg(&next)
            .env("PATH", path_env)
            .status();
        assert_eq!(std::fs::read_to_string(app.join("version")).unwrap(), "new");
        assert!(!next.exists());
        assert!(!root.join("Locust.app.replaced").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    // case: opens the app as a person expects, and only with more arguments, behind the windows in front, with them
    #[test]
    fn opens_the_app_as_a_person_expects_and_only_with_more_arguments_behind_the_windows_in_front_with_them()
    {
        let root = unique_temp_path("locust-swap-", "");
        std::fs::create_dir_all(&root).unwrap();
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let opened_file = root.join("opened");
        let fake_open = bin.join("open");
        std::fs::write(
            &fake_open,
            format!("#!/bin/sh\necho \"$@\" >> \"{}\"\n", opened_file.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake_open, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = root.join("swap.sh");
        std::fs::write(&script, SWAP_SCRIPT).unwrap();
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        for extra in [
            Vec::<&str>::new(),
            vec!["--user-data-dir=/tmp/check profile", "--use-mock-keychain"],
        ] {
            let app = root.join("Locust.app");
            std::fs::create_dir_all(&app).unwrap();
            let _ = std::process::Command::new("sh")
                .arg(&script)
                .arg("999999")
                .arg(&app)
                .arg(root.join("missing.app"))
                .args(&extra)
                .env("PATH", &path_env)
                .status();
        }
        let opened: Vec<String> = std::fs::read_to_string(&opened_file)
            .unwrap()
            .trim()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(opened.len(), 2);
        assert!(opened[0].ends_with("Locust.app"), "{}", opened[0]);
        assert!(!opened[0].starts_with("-g "), "{}", opened[0]);
        assert!(
            opened[1].starts_with("-g ")
                && opened[1].ends_with(
                    "Locust.app --args --user-data-dir=/tmp/check profile --use-mock-keychain"
                ),
            "{}",
            opened[1]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    // case: and when the new one cannot be moved in, puts the old one back
    #[test]
    fn and_when_the_new_one_cannot_be_moved_in_puts_the_old_one_back() {
        let root = unique_temp_path("locust-swap-", "");
        std::fs::create_dir_all(&root).unwrap();
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake_open = bin.join("open");
        std::fs::write(&fake_open, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake_open, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let app = root.join("Locust.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("version"), "old").unwrap();
        let script = root.join("swap.sh");
        std::fs::write(&script, SWAP_SCRIPT).unwrap();
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let _ = std::process::Command::new("sh")
            .arg(&script)
            .arg("999999")
            .arg(&app)
            .arg(root.join("missing.app"))
            .env("PATH", path_env)
            .status();
        assert_eq!(std::fs::read_to_string(app.join("version")).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&root);
    }
    /// macOS can still hold the image a moment after the update was taken from it: it is let go of on a later try.
    #[test]
    fn an_image_macos_does_not_let_go_of_at_once_is_let_go_on_a_later_try() {
        let mut h = setup(&image_sha(), None, Vec::new());
        let options = Arc::get_mut(&mut h.updater.options).expect("the harness holds the only options");
        let inner = options.run.clone().unwrap();
        let tries = Arc::new(AtomicUsize::new(0));
        let tries_cb = Arc::clone(&tries);
        options.run = Some(Arc::new(move |command, args| {
            if command == "hdiutil" && args.first() == Some(&"detach") && tries_cb.fetch_add(1, Ordering::SeqCst) == 0 {
                return CommandOutput { code: Some(16), output: "hdiutil: couldn't unmount: Resource busy".into() };
            }
            inner(command, args)
        }));
        let result = h.updater.check_for_updates().unwrap().unwrap();
        assert_eq!(result.download_result, Some(Ok(())));
        assert_eq!(tries.load(Ordering::SeqCst), 2, "the image was let go of once it could be");
    }
}

#[cfg(test)]
mod discard_installed_images_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn setup_cache() -> (PathBuf, PathBuf) {
        let root = unique_temp_path("locust-image-cleanup-", "");
        let cache = root.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        (root, cache)
    }

    // case: removes installed images at startup and preserves newer images and everything outside its exact file names
    #[test]
    fn removes_installed_images_at_startup_and_preserves_newer_images_and_everything_outside_its_exact_file_names()
    {
        let (root, cache_folder) = setup_cache();
        let removed = [
            "Locust-0.842.0-mac-arm64.dmg",
            "Locust-0.843.0-mac-arm64.dmg",
            "Locust-0.9.0-mac-x64.dmg",
        ];
        let kept = [
            "Locust-0.844.0-mac-arm64.dmg",
            "Locust-1.0.0-mac-x64.dmg",
            "Other-0.842.0-mac-arm64.dmg",
            "Locust-0.842.0-mac-arm64.dmg.part",
            "Locust-0.842.0-beta-mac-arm64.dmg",
            "Locust-0.842.0-mac-unknown.dmg",
        ];
        for name in removed.iter().chain(kept.iter()) {
            std::fs::write(cache_folder.join(name), "image").unwrap();
        }
        let directory = "Locust-0.840.0-mac-arm64.dmg";
        std::fs::create_dir(cache_folder.join(directory)).unwrap();
        let outside = root.join(removed[0]);
        std::fs::write(&outside, "outside").unwrap();
        let link = "Locust-0.841.0-mac-arm64.dmg";
        let mut linked = false;
        #[cfg(unix)]
        {
            if std::os::unix::fs::symlink(&outside, cache_folder.join(link)).is_ok() {
                linked = true;
            }
        }
        let run_calls = Arc::new(AtomicUsize::new(0));
        let run_calls_in = Arc::clone(&run_calls);
        let mut updater = create_mac_updater(MacUpdaterOptions {
            current_version: "0.843.0".into(),
            arch: "arm64".into(),
            bundle: root.join("Locust.app"),
            cache_folder: cache_folder.clone(),
            quit: Arc::new(|| {}),
            pid: None,
            fetch_releases: Some(Arc::new(|| Ok(serde_json::json!([])))),
            download: None,
            run: Some(Arc::new(move |_, _| {
                run_calls_in.fetch_add(1, Ordering::SeqCst);
                CommandOutput {
                    code: Some(0),
                    output: String::new(),
                }
            })),
            start_swap: None,
            test_image: None,
            relaunch: Vec::new(),
            update_key: None,
        });

        let mut remaining: Vec<String> = std::fs::read_dir(&cache_folder)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        remaining.sort();
        let mut expected: Vec<String> = kept
            .iter()
            .map(|s| (*s).to_owned())
            .chain(std::iter::once(directory.to_owned()))
            .collect();
        if linked {
            expected.push(link.to_owned());
        }
        expected.sort();
        assert_eq!(remaining, expected);
        assert!(outside.exists());

        std::fs::write(cache_folder.join(removed[0]), "later").unwrap();
        let _ = updater.check_for_updates();
        updater.quit_and_install(None, None);
        assert!(cache_folder.join(removed[0]).exists());
        assert_eq!(run_calls.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    // case: leaves ambiguous running versions alone and tolerates a cache that cannot be listed
    #[test]
    fn leaves_ambiguous_running_versions_alone_and_tolerates_a_cache_that_cannot_be_listed() {
        let (root, cache_folder) = setup_cache();
        let image = cache_folder.join("Locust-0.843.0-mac-arm64.dmg");
        std::fs::write(&image, "image").unwrap();
        for current_version in ["0.843.0-beta", "invalid"] {
            let _ = create_mac_updater(MacUpdaterOptions {
                current_version: current_version.into(),
                arch: "arm64".into(),
                bundle: root.join("Locust.app"),
                cache_folder: cache_folder.clone(),
                quit: Arc::new(|| {}),
                pid: None,
                fetch_releases: None,
                download: None,
                run: None,
                start_swap: None,
                test_image: None,
                relaunch: Vec::new(),
                update_key: None,
            });
            assert!(image.exists());
        }
        let _ = create_mac_updater(MacUpdaterOptions {
            current_version: "0.843.0".into(),
            arch: "arm64".into(),
            bundle: root.join("Locust.app"),
            cache_folder: image.clone(),
            quit: Arc::new(|| {}),
            pid: None,
            fetch_releases: None,
            download: None,
            run: None,
            start_swap: None,
            test_image: None,
            relaunch: Vec::new(),
            update_key: None,
        });
        let _ = create_mac_updater(MacUpdaterOptions {
            current_version: "0.843.0".into(),
            arch: "arm64".into(),
            bundle: root.join("Locust.app"),
            cache_folder: root.join("missing"),
            quit: Arc::new(|| {}),
            pid: None,
            fetch_releases: None,
            download: None,
            run: None,
            start_swap: None,
            test_image: None,
            relaunch: Vec::new(),
            update_key: None,
        });
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "mac_self_update_live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "mac_by_hand_tests.rs"]
mod by_hand_tests;

#[cfg(all(test, unix))]
#[path = "mac_self_update_job246_tests.rs"]
mod job246_tests;

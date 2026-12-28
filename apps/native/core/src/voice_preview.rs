//! A short greeting recorded for a voice, and the synthetic question that prompts it.

use crate::{
    invariants::{gate, unique_nanos},
    store::Store,
    voice_call_rules::is_voice,
};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::Command,
    sync::Mutex,
};

#[cfg(any(not(windows),test))]
use std::{fs, path::PathBuf};

const DIRECTORY: &str = "voice-previews";
const MAX_BYTES: usize = 1_500_000;
static TRIGGER: Mutex<()> = Mutex::new(());

pub fn valid_greeting(bytes: &[u8]) -> bool {
    (1_000..=MAX_BYTES).contains(&bytes.len()) && bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
}

fn valid_wave(bytes: &[u8]) -> bool {
    (45..=MAX_BYTES).contains(&bytes.len())
        && bytes.starts_with(b"RIFF")
        && &bytes[8..12] == b"WAVE"
}

fn read(store: &Store, path: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        // The cache is inside this exact profile. Never resolve a requested
        // leaf via a Windows reparse point before checking its authority.
        let relative=path.strip_prefix(store.root()).ok()?;
        let root=crate::store_windows::open_preview_root(store.root()).ok()?;
        bounded(crate::page_preview::open_beneath(&root,relative).ok()?)
    }
    #[cfg(not(windows))]
    {
        let path = store.check(path).ok()?;
        bounded(File::open(path).ok()?)
    }
}

fn bounded(mut file: File) -> Option<Vec<u8>> {
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

pub fn saved(store: &Store, voice: &str) -> Option<Vec<u8>> {
    if !is_voice(voice) {
        return None;
    }
    let bytes = read(
        store,
        &store.root().join(DIRECTORY).join(format!("{voice}.webm")),
    )?;
    valid_greeting(&bytes).then_some(bytes)
}

/// A kept greeting can play with no call (voicePreview.ts:35–72). Native's
/// own saved greeting wins. The Electron companion profile is read-only:
/// fixed allowlisted name, no symlinks from the profile root down, and the
/// same bounded WebM check.
pub fn saved_for_desktop(store: &Store, voice: &str) -> Option<Vec<u8>> {
    if !is_voice(voice) {
        return None;
    }
    saved(store, voice).or_else(|| {
        let profile = store.electron();
        // Anchor at the configured parent, then walk the companion profile
        // itself, cache directory and file without following links. On
        // Windows ordinary File::open cannot open a directory.
        #[cfg(windows)]
        let parent = crate::store_windows::open_preview_root(profile.parent()?).ok()?;
        #[cfg(not(windows))]
        let parent = File::open(profile.parent()?).ok()?;
        let relative = Path::new(profile.file_name()?).join(DIRECTORY).join(format!("{voice}.webm"));
        let file = crate::page_preview::open_beneath(&parent, &relative).ok()?;
        let bytes = bounded(file)?;
        valid_greeting(&bytes).then_some(bytes)
    })
}

pub fn save(store: &Store, voice: &str, bytes: &[u8]) -> io::Result<()> {
    if !is_voice(voice) || !valid_greeting(bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "A greeting needs a short WebM for one of the nine voices.",
        ));
    }
    #[cfg(windows)]
    {
        // The checked writer creates any missing directories from the
        // held parent. Do not resolve a redirected cache name before it.
        let dir = store.root().join(DIRECTORY);
        let name = format!("{voice}.webm");
        let temporary = format!("preview-{}-{}.webm", std::process::id(), unique_nanos());
        store.write_checked_replacement(&dir, &name, &temporary, true, |file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
    }
    #[cfg(not(windows))]
    {
        let dir = store.check(&store.root().join(DIRECTORY))?;
        fs::create_dir_all(&dir)?;
        let path = store.check(&dir.join(format!("{voice}.webm")))?;
        let (mut file, temporary) = temp(store, &dir, "webm")?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary.0, path)
    }
}

/// A greeting request is made once per profile. A failed attempt is tried again, and readers only see whole WAVs.
pub fn trigger(store: &Store, speak: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<Vec<u8>> {
    let _serial = gate(&TRIGGER);
    #[cfg(windows)]
    let dir = store.root().join(DIRECTORY);
    #[cfg(not(windows))]
    let dir = store.check(&store.root().join(DIRECTORY))?;
    #[cfg(windows)]
    let path = dir.join("hello.wav");
    #[cfg(not(windows))]
    let path = store.check(&dir.join("hello.wav"))?;
    if let Some(bytes) = read(store, &path).filter(|bytes| valid_wave(bytes)) {
        return Ok(bytes);
    }
    #[cfg(windows)]
    { make_windows_trigger(store,&dir,speak) }
    #[cfg(not(windows))]
    {
        fs::create_dir_all(&dir)?;
        let (file, temporary) = temp(store, &dir, "wav")?;
        drop(file);
        speak(&temporary.0)?;
        let bytes = read(store, &temporary.0)
            .filter(|bytes| valid_wave(bytes))
            .ok_or_else(|| io::Error::other("The computer could not make a preview greeting."))?;
        fs::rename(&temporary.0, path)?;
        Ok(bytes)
    }
}

#[cfg(windows)]
fn make_windows_trigger(store:&Store,dir:&Path,speak:impl FnOnce(&Path)->io::Result<()>)->io::Result<Vec<u8>> {
    use std::os::windows::fs::OpenOptionsExt;
    let name = format!("preview-{}-{}.wav", std::process::id(), unique_nanos());
    // The external writer needs a path, but not permission to substitute
    // another file. Take Store's checked, exclusively-created private leaf
    // and retain every held directory/protected ancestor until cleanup.
    let held = crate::store_windows::create(store,dir,&name,false)?;
    let original = crate::store_windows::file_cache_identity(&held)?.0;
    let (writer,_parents,_protected) = held.into_parts();
    let temporary = WindowsTemporary { store, dir, name: name.clone(), original };
    // Move writer into a nested scope so it and the read-only handle
    // close before WindowsTemporary reopens the same scratch for checked
    // cleanup, including on errors.
    let bytes = (move || {
        // Hold actual data-read access, not merely attributes: Windows
        // share accounting ignores a metadata-only open. The speech writer
        // can truncate/write with FILE_SHARE_READ even if it shares no
        // writers. No FILE_SHARE_DELETE, so the leaf cannot be replaced.
        let guard=File::options().access_mode(1|0x80|0x20000) // FILE_READ_DATA | FILE_READ_ATTRIBUTES | READ_CONTROL
            .share_mode(1|2).custom_flags(0x0020_0000) // OPEN_REPARSE_POINT
            .open(dir.join(&name))?;
        // The original exclusive creator still holds the leaf while the
        // guard is opened. Confirm that exact named file before handing it off.
        store.check_open_file(&guard)?;
        drop(writer);
        let scratch=dir.join(&name);
        speak(&crate::child_paths::ordinary(&scratch)?)?;
        store.check_open_file(&guard)?;
        read(store,&scratch).filter(|bytes|valid_wave(bytes))
            .ok_or_else(||io::Error::other("The computer could not make a preview greeting."))
    })()?;
    // Publish validated bytes, not the path written by an external program.
    // The Store writer syncs and renames its own checked handle only.
    let publication=format!("preview-{}-{}.wav",std::process::id(),unique_nanos());
    store.write_checked_replacement(dir,"hello.wav",&publication,true,|file| {
        file.write_all(&bytes)?;
        file.sync_all()
    })?;
    drop(temporary);
    Ok(bytes)
}

// A pathname alone is no longer authority after the speech guard closes.
// Keep the original file identity, then reopen with delete authority and
// only clean that exact file by handle. A replaced name is left alone.
#[cfg(windows)]
struct WindowsTemporary<'a> {
    store: &'a Store,
    dir: &'a Path,
    name: String,
    original: crate::store_windows_rules::Identity,
}

#[cfg(all(windows,test))]
thread_local! {
    static BEFORE_SCRATCH_CLEANUP: std::cell::RefCell<Option<Box<dyn FnOnce(&Path)>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
impl Drop for WindowsTemporary<'_> {
    fn drop(&mut self) {
        #[cfg(test)]
        if let Some(hook)=BEFORE_SCRATCH_CLEANUP.with(|slot|slot.borrow_mut().take()) {
            hook(&self.dir.join(&self.name));
        }
        let Ok(held)=crate::store_windows::open_import_source(self.store,self.dir,&self.name,true) else{return;};
        if crate::store_windows::file_cache_identity(&held).ok().map(|(id,_)|id)!=Some(self.original){return;}
        crate::store_windows::cleanup(&held);
    }
}

#[cfg(not(windows))]
struct Temporary(PathBuf);
#[cfg(not(windows))]
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(not(windows))]
fn temp(store: &Store, dir: &Path, extension: &str) -> io::Result<(File, Temporary)> {
    let filename = format!(
        "preview-{}-{}.{extension}",
        std::process::id(),
        unique_nanos()
    );
    let file = store.create_new_file_in(dir, &filename)?;
    Ok((file, Temporary(dir.join(filename))))
}

fn windows_script(path: &Path) -> Option<String> {
    let quoted = path.to_str()?.replace('\'', "''");
    Some(format!(
        "Add-Type -AssemblyName System.Speech; \
        $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(24000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono); \
        $s.SetOutputToWaveFile('{quoted}', $f); $s.Speak('Hello?'); $s.Dispose()"
    ))
}

pub fn speak_command(platform: &str, path: &Path) -> Option<Command> {
    if platform == "darwin" {
        let mut command = Command::new("/usr/bin/say");
        command.arg("-o").arg(path).args([
            "--file-format=WAVE",
            "--data-format=LEI16@24000",
            "Hello?",
        ]);
        return Some(command);
    }
    if platform != "win32" {
        return None;
    }
    let source = windows_script(path)?;
    let wide: Vec<_> = source.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut encoded = crate::routine_hooks::base64url_encode(&wide)
        .replace('-', "+")
        .replace('_', "/");
    while encoded.len() % 4 != 0 {
        encoded.push('=');
    }
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
        .arg(encoded);
    Some(command)
}

#[cfg(test)]
#[path = "voice_preview_tests.rs"]
mod tests;

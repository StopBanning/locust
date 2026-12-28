use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Profile(PathBuf, Store);
impl Profile {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("locust-voice-preview-{}", unique_nanos()));
        let store =
            Store::with_codex(path.join("native"), path.join("electron"), Vec::new()).unwrap();
        fs::create_dir_all(store.root()).unwrap();
        Self(path, store)
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn webm(size: usize) -> Vec<u8> {
    let mut bytes = vec![7; size];
    bytes[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
    bytes
}

fn wave() -> Vec<u8> {
    let mut bytes = vec![0; 200];
    bytes[..4].copy_from_slice(b"RIFF");
    bytes[8..12].copy_from_slice(b"WAVE");
    bytes
}

// case: keeps a short recording for one of the nine and gives it back whole
#[test]
fn a_voice_preview_reopens_whole() {
    let p = Profile::new();
    assert_eq!(saved(&p.1, "sol"), None);
    let expected = webm(2_000);
    save(&p.1, "sol", &expected).unwrap();
    assert_eq!(saved(&p.1, "sol"), Some(expected));
    assert_eq!(saved(&p.1, "cove"), None);
}

// case: refuses any other voice, and anything that is not a short WebM recording
#[test]
fn a_greeting_requires_a_known_voice_and_bounded_webm() {
    let p = Profile::new();
    for (voice, bytes) in [
        ("alloy", webm(2000)),
        ("../sol", webm(2000)),
        ("sol", webm(500)),
        ("sol", webm(1_600_000)),
        ("sol", vec![1; 2000]),
        ("sol", b"not audio".to_vec()),
    ] {
        assert!(save(&p.1, voice, &bytes).is_err());
    }
    assert_eq!(saved(&p.1, "../sol"), None);
    assert!(!p.1.root().join(DIRECTORY).exists());
    save(&p.1, "sol", &webm(2_000)).unwrap();
    fs::write(p.1.root().join(DIRECTORY).join("sol.webm"), b"wrong WebM").unwrap();
    assert_eq!(saved(&p.1, "sol"), None);
}

// case: makes the hello once, by one caller at a time, and again only after a failure
#[test]
fn the_first_successful_trigger_is_reused_even_by_concurrent_callers() {
    let p = Arc::new(Profile::new());
    let attempts = Arc::new(AtomicUsize::new(0));
    assert!(
        trigger(&p.1, |_| {
            attempts.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("no speech here"))
        })
        .is_err()
    );
    let callers: Vec<_> = (0..2)
        .map(|_| {
            let p = p.clone();
            let attempts = attempts.clone();
            std::thread::spawn(move || {
                trigger(&p.1, |where_| {
                    attempts.fetch_add(1, Ordering::SeqCst);
                    fs::write(where_, wave())
                })
                .unwrap()
            })
        })
        .collect();
    for caller in callers {
        assert_eq!(caller.join().unwrap(), wave());
    }
    assert_eq!(trigger(&p.1, |_| panic!("already cached")).unwrap(), wave());
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

// case: hands PowerShell its script encoded, so no quote in the path is ever parsed
#[test]
fn windows_receives_the_script_as_one_encoded_argument() {
    let target = Path::new("C:\\Users\\O'Brien\\AppData\\Locust\\hello.wav");
    let script = windows_script(target).unwrap();
    assert!(
        script
            .contains("SetOutputToWaveFile('C:\\Users\\O''Brien\\AppData\\Locust\\hello.wav', $f)")
    );
    assert!(script.contains("Speak('Hello?')"));
    let command = speak_command("win32", target).unwrap();
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args[..3],
        ["-NoProfile", "-NonInteractive", "-EncodedCommand"]
    );
    assert_eq!(args.len(), 4);
    assert!(!args[3].to_str().unwrap().contains("O'Brien"));
}

// case: asks the Mac's own say for the preview's hello, and PowerShell on Windows
#[test]
fn the_hello_is_spoken_by_say_on_a_mac_and_powershell_on_windows() {
    let mac = speak_command("darwin", Path::new("/tmp/a b/hello.wav")).unwrap();
    assert_eq!(mac.get_program(), "/usr/bin/say");
    let args: Vec<_> = mac.get_args().collect();
    assert_eq!(
        args,
        [
            "-o",
            "/tmp/a b/hello.wav",
            "--file-format=WAVE",
            "--data-format=LEI16@24000",
            "Hello?"
        ]
    );
    let windows = speak_command("win32", Path::new("C:\\x\\hello.wav")).unwrap();
    assert_eq!(windows.get_program(), "powershell.exe");
    assert!(speak_command("linux", Path::new("/tmp/hello.wav")).is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn the_macs_say_produces_the_preview_wave() {
    // Electron main: apps/desktop/src/main/talk-runs-on-a-mac.test.ts:41–56.
    // case: gets a WAV from the Mac's say, as the preview checks it
    let profile = Profile::new();
    let bytes = trigger(&profile.1, |path| {
        let mut command = speak_command("darwin", path).expect("a Mac preview command");
        let result = crate::github_account::run_bounded(&mut command, std::time::Duration::from_secs(20));
        if result.exit == crate::github_account::Exit::Code(0) {
            Ok(())
        } else {
            Err(io::Error::other(format!("Mac preview: {:?}", result)))
        }
    })
    .expect("the Mac's own say returns a WAV");
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1);
    assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 24_000);
    assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 16);
}

// case: voicePreview.ts:64–69 — a kept recording is offered only if it passes the audio check.
#[test]
fn job183b_an_invalid_companion_greeting_is_not_offered() {
    let p = Profile::new();
    let dir = p.1.electron().join(DIRECTORY);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("maple.webm");
    let valid = webm(2_000);
    fs::write(&file, &valid).unwrap();
    assert_eq!(saved_for_desktop(&p.1, "maple"), Some(valid));
    for invalid in [webm(999), vec![1; 2_000]] {
        fs::write(&file, invalid).unwrap();
        assert!(
            saved_for_desktop(&p.1, "maple").is_none(),
            "an invalid WebM in the companion cache must not be offered"
        );
    }
}

#[test]
fn job251_a_saved_greeting_is_replaced_whole_and_a_refusal_keeps_the_previous_recording() {
    let p = Profile::new();
    let first = webm(2_000);
    let mut second = webm(3_000);
    second[9] = 19;
    save(&p.1, "sol", &first).unwrap();
    save(&p.1, "sol", &second).unwrap();
    assert!(save(&p.1, "sol", &webm(999)).is_err());
    assert_eq!(saved(&p.1, "sol"), Some(second));
    let names: Vec<_> = fs::read_dir(p.1.root().join(DIRECTORY)).unwrap()
        .map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(names, [std::ffi::OsString::from("sol.webm")]);
}

#[test]
fn job252_bad_trigger_bytes_are_never_published_and_the_next_success_is_kept() {
    let p = Profile::new();
    let dir = p.1.root().join(DIRECTORY);
    let invalid = vec![1; 200];
    assert!(trigger(&p.1, |scratch| fs::write(scratch, &invalid)).is_err());
    assert!(!dir.join("hello.wav").exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "the failed scratch file is gone");
    let bytes = trigger(&p.1, |scratch| fs::write(scratch, wave())).unwrap();
    assert_eq!(bytes, wave());
    assert_eq!(fs::read(dir.join("hello.wav")).unwrap(), wave());
    assert_eq!(trigger(&p.1, |_| panic!("the successful greeting is already cached")).unwrap(),wave());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn job252_the_native_greeting_wins_and_invalid_companion_bytes_never_play() {
    let p = Profile::new();
    let other = p.1.electron().join(DIRECTORY);
    fs::create_dir_all(&other).unwrap();
    let file = other.join("maple.webm");
    let companion = webm(2_000);
    let own = webm(2_100);
    fs::write(&file, &companion).unwrap();
    assert_eq!(saved_for_desktop(&p.1, "maple"), Some(companion.clone()));
    save(&p.1, "maple", &own).unwrap();
    assert_eq!(saved_for_desktop(&p.1, "maple"), Some(own));
    assert_eq!(fs::read(&file).unwrap(), companion, "native save did not touch the companion");
    fs::write(p.1.root().join(DIRECTORY).join("maple.webm"), b"bad own").unwrap();
    let invalid = webm(999);
    fs::write(&file, &invalid).unwrap();
    assert_eq!(saved_for_desktop(&p.1, "maple"), None);
    assert_eq!(fs::read(&file).unwrap(), invalid);
}

#[cfg(windows)]
#[test]
fn job252_the_windows_speech_writer_can_write_but_not_replace_the_checked_scratch() {
    let p = Profile::new();
    let bytes = trigger(&p.1, |scratch| {
        // A stand-in with a stricter sharing policy than File::create:
        // it needs only data write access and shares readers, not writers.
        use std::os::windows::fs::OpenOptionsExt;
        let moved = scratch.with_extension("moved");
        assert!(fs::rename(scratch, &moved).is_err(), "the actual retained leaf cannot be replaced");
        assert!(!moved.exists());
        let mut out = File::options().write(true).truncate(true).share_mode(1).open(scratch)?;
        out.write_all(&wave())?;
        Ok(())
    }).unwrap();
    assert_eq!(bytes,wave());
    assert_eq!(fs::read(p.1.root().join(DIRECTORY).join("hello.wav")).unwrap(),wave());
    assert_eq!(trigger(&p.1, |_| panic!("cache miss after the successful publication")).unwrap(),wave());
}

#[cfg(windows)]
#[test]
fn job252_windows_refuses_redirected_greeting_cache_before_a_write_or_read() {
    let p = Profile::new();
    let outside = p.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("maple.webm"),webm(2_000)).unwrap();
    fs::write(outside.join("hello.wav"),wave()).unwrap();
    fs::create_dir_all(p.1.electron()).unwrap();
    let native_link=p.1.root().join(DIRECTORY);
    let companion_link=p.1.electron().join(DIRECTORY);
    crate::store_windows_tests::junction(&native_link,&outside);
    crate::store_windows_tests::junction(&companion_link,&outside);
    assert_eq!(saved(&p.1,"maple"),None);
    assert_eq!(saved_for_desktop(&p.1,"maple"),None);
    assert!(save(&p.1,"maple",&webm(2_100)).is_err());
    assert!(trigger(&p.1,|_|panic!("the redirected scratch must not reach a writer")).is_err());
    assert_eq!(fs::read(outside.join("maple.webm")).unwrap(),webm(2_000));
    assert_eq!(fs::read(outside.join("hello.wav")).unwrap(),wave());
    assert_eq!(fs::read_dir(&outside).unwrap().count(),2);
    fs::remove_dir(native_link).unwrap();
    fs::remove_dir(companion_link).unwrap();
}

#[cfg(windows)]
#[test]
fn job252_windows_trigger_refused_publication_does_not_return_an_unkept_success() {
    let p=Profile::new();
    let dir=p.1.root().join(DIRECTORY);
    let target=dir.join("hello.wav");
    let obstruct=target.clone();
    crate::store_windows::before_publish_for_test(move||fs::create_dir(obstruct).unwrap());
    assert!(trigger(&p.1,|scratch|fs::write(scratch,wave())).is_err());
    assert!(target.is_dir(),"the obstructing fixture was not removed");
    fs::remove_dir(&target).unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(),0,"failed publication did not leave either scratch file");
    let mut fresh=wave();
    fresh[40]=42;
    assert_eq!(trigger(&p.1,|scratch|fs::write(scratch,&fresh)).unwrap(),fresh);
    assert_eq!(fs::read(target).unwrap(),fresh);
}

#[cfg(windows)]
#[test]
fn job252_windows_cleanup_never_removes_a_replacement_scratch() {
    let p=Profile::new();
    let kept=p.1.root().join(DIRECTORY).join("held-original.wav");
    let moved=kept.clone();
    let replacement=Arc::new(std::sync::Mutex::new(None));
    let at_cleanup=replacement.clone();
    BEFORE_SCRATCH_CLEANUP.with(|slot|*slot.borrow_mut()=Some(Box::new(move |scratch| {
        // The speaker and read guard are gone. Keep the actual original
        // alive at a different name so its file identity cannot be reused.
        fs::rename(scratch,&moved).unwrap();
        fs::write(scratch,b"another file").unwrap();
        *at_cleanup.lock().unwrap()=Some(scratch.to_owned());
    })));
    assert_eq!(trigger(&p.1,|scratch|fs::write(scratch,wave())).unwrap(),wave());
    let replacement=replacement.lock().unwrap().take().expect("actual cleanup boundary");
    assert_eq!(fs::read(replacement).unwrap(),b"another file");
    assert_eq!(fs::read(kept).unwrap(),wave());
    assert_eq!(fs::read(p.1.root().join(DIRECTORY).join("hello.wav")).unwrap(),wave());
}

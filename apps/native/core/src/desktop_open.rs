//! Open an already-authorized target in the person's own desktop. No command
//! strings, no shell, no interpreting a filename as a URL or an option.
//! Authority (which conversation/folder/URL the caller may name) stays with
//! the caller. These separate entry points enforce the kind of target too.
use std::{ffi::{OsStr, OsString}, io, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Wait for the OS opener's answer (call from the existing worker).
    Answer,
    /// Report successful submission and reap its child without waiting.
    Started,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Folder, Document, Reveal, External }

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Program { program: OsString, args: Vec<OsString> },
    WindowsAssociation { verb: &'static str, target: OsString },
    WindowsReveal { target: OsString },
}

fn refusal() -> io::Error { io::Error::other("The system could not open that item.") }

fn plan(platform: &str, kind: Kind, target: &OsStr, linux_opener: impl FnOnce() -> io::Result<PathBuf>) -> io::Result<Plan> {
    let target = target.to_owned();
    match platform {
        "macos" => Ok(Plan::Program {
            program: "/usr/bin/open".into(),
            args: if kind == Kind::Reveal { vec!["-R".into(), target] } else { vec![target] },
        }),
        "linux" => {
            let target = if kind == Kind::Reveal {
                Path::new(&target).parent().unwrap_or(Path::new(&target)).as_os_str().to_owned()
            } else { target };
            Ok(Plan::Program { program: linux_opener()?.into_os_string(), args: vec![target] })
        }
        "windows" if kind == Kind::Reveal => Ok(Plan::WindowsReveal { target }),
        "windows" => Ok(Plan::WindowsAssociation {
            verb: if kind == Kind::Folder { "explore" } else { "open" }, target,
        }),
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "This computer cannot open that item.")),
    }
}

// Preserve the desktop's configured PATH order, but never let an empty or
// relative entry implicitly select a planted executable in a project folder.
fn linux_program(paths: &OsStr, executable: impl Fn(&Path) -> bool) -> io::Result<PathBuf> {
    std::env::split_paths(paths).filter(|p| p.is_absolute())
        .map(|p| p.join("xdg-open")).find(|p| executable(p))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "xdg-open was not found on PATH"))
}
fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    { path.is_file() }
}

fn path_target(kind: Kind, path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "That path is not absolute."));
    }
    // Resolve only after the caller's scope/authority check. Never turn a
    // file into a folder action, nor a runnable symlink into a document.
    let real = path.canonicalize()?;
    let valid = match kind {
        Kind::Folder => real.is_dir(),
        Kind::Document => real.is_file()
            && default_app_may_open(&path.to_string_lossy())
            && default_app_may_open(&real.to_string_lossy()),
        Kind::Reveal => real.is_file() || real.is_dir(),
        Kind::External => false,
    };
    if !valid { return Err(io::Error::new(io::ErrorKind::InvalidInput, "That item is not the expected kind.")); }
    Ok(real)
}

/// The Electron default-app allowlist (shared/file-menu.ts); the window's
/// existing menu and action both use this instead of inventing a file type.
pub fn default_app_may_open(path: &str) -> bool {
    const VIEWABLE: &[&str] = &[
        "txt", "md", "markdown", "log", "csv", "tsv", "json", "yaml", "yml", "pdf", "rtf", "docx",
        "xlsx", "pptx", "odt", "ods", "odp", "html", "htm", "png", "jpg", "jpeg", "gif", "webp", "bmp",
        "ico", "svg", "avif", "mp3", "wav", "ogg", "flac", "m4a", "mp4", "mov", "webm", "mkv",
    ];
    let base = path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path);
    let extension = base.rfind('.').filter(|&dot| dot > 0)
        .map(|dot| base[dot+1..].to_ascii_lowercase()).unwrap_or_default();
    VIEWABLE.iter().any(|e| *e == extension)
}

fn external_target(link: &str) -> io::Result<&str> {
    // Feedback has a separately bounded longer URL; the reply and fixed-key
    // allowlists remain the callers' own authorization. Never let a generic
    // OS association turn a model's file: or custom scheme into a launch.
    if link.is_empty() || link.len() > 8192
        || link.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Locust does not open that address.")); }
    let url = url::Url::parse(link).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Locust does not open that address."))?;
    let valid = match url.scheme() {
        "http" | "https" => url.host().is_some() && link.split_once(':').is_some_and(|(_, tail)| tail.starts_with("//")),
        "mailto" => !url.path().is_empty() && link.split_once(':').is_some_and(|(_, tail)| !tail.starts_with("//")),
        _ => false,
    };
    if valid { Ok(link) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "Locust does not open that address.")) }
}

fn command(plan: &Plan) -> Option<std::process::Command> {
    let Plan::Program { program, args } = plan else { return None; };
    let mut c = std::process::Command::new(program);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::runtime::process::own_group(&mut c);
    Some(c)
}

fn invoke(plan: Plan, completion: Completion) -> io::Result<()> {
    if let Some(mut c) = command(&plan) {
        let mut child = c.spawn()?;
        return match completion {
            Completion::Answer => if child.wait()?.success() { Ok(()) } else { Err(refusal()) },
            Completion::Started => {
                // The opener is the only child we own, not the application
                // the person chose. Reap it, never kill the person's app.
                std::thread::spawn(move || { let _ = child.wait(); });
                Ok(())
            }
        };
    }
    #[cfg(windows)]
    { return windows::invoke(plan); }
    #[cfg(not(windows))]
    { Err(refusal()) }
}

fn dispatch(kind: Kind, target: &OsStr, completion: Completion) -> io::Result<()> {
    let planned = plan(std::env::consts::OS, kind, target, || {
        linux_program(&std::env::var_os("PATH").unwrap_or_default(), executable)
    })?;
    invoke(planned, completion)
}

pub fn folder(path: &Path, completion: Completion) -> io::Result<()> {
    let target = path_target(Kind::Folder, path)?;
    dispatch(Kind::Folder, target.as_os_str(), completion)
}

pub fn reveal(path: &Path, completion: Completion) -> io::Result<()> {
    let target = path_target(Kind::Reveal, path)?;
    dispatch(Kind::Reveal, target.as_os_str(), completion)
}

// A worker that already checked the conversation's file/folder authority must
// not turn that resolved name into a different canonical target while preparing
// the OS launch. This is a pathname recheck, not a hostile ancestor CAS.
fn checked_target(kind: Kind, path: &Path) -> io::Result<PathBuf> {
    // This name has already been authorized and resolved by its caller.
    // A second full-path canonicalize could follow a replacement link
    // before refusing, including one pointing to a Windows network share.
    #[cfg(windows)]
    let local=crate::store_windows::preview_local_spelling(path)?;
    #[cfg(not(windows))]
    let local=path.to_path_buf();
    let changed=||io::Error::other("That item changed before it could be opened.");
    let root=local.ancestors().last().filter(|root|root.is_absolute()).ok_or_else(changed)?;
    let held=crate::file_authority::rooted_file(&local,&[root.to_path_buf()]).map_err(|_|changed())?;
    #[cfg(windows)]
    let actual=crate::store_windows::preview_local_spelling(&held.path)?;
    #[cfg(not(windows))]
    let actual=&held.path;
    if actual.as_path()!=local.as_path() { return Err(changed()); }
    let meta=held.file.metadata()?;
    let valid=match kind {
        Kind::Folder=>meta.is_dir(),
        Kind::Document=>meta.is_file() && default_app_may_open(&local.to_string_lossy()),
        Kind::Reveal=>meta.is_file()||meta.is_dir(),
        Kind::External=>false,
    };
    if !valid{return Err(io::Error::new(io::ErrorKind::InvalidInput,"That item is not the expected kind."));}
    Ok(path.to_path_buf())
}
pub fn folder_checked(path: &Path, completion: Completion) -> io::Result<()> {
    let target = checked_target(Kind::Folder, path)?;
    dispatch(Kind::Folder, target.as_os_str(), completion)
}
pub fn document_checked(path: &Path, completion: Completion) -> io::Result<()> {
    let target = checked_target(Kind::Document, path)?;
    dispatch(Kind::Document, target.as_os_str(), completion)
}
pub fn reveal_checked(path: &Path, completion: Completion) -> io::Result<()> {
    let target = checked_target(Kind::Reveal, path)?;
    dispatch(Kind::Reveal, target.as_os_str(), completion)
}

/// The caller already authorized this exact web or mail link. No generic
/// file/custom protocol escape, and no cmd /c start or rundll32.
pub fn external(link: &str, completion: Completion) -> io::Result<()> {
    let target = external_target(link)?;
    dispatch(Kind::External, OsStr::new(target), completion)
}

// Canonicalization yields extended drive/UNC paths on Windows. Shell APIs
// take their ordinary filesystem spelling. Refuse an unrelated device
// namespace or a component whose DOS spelling could mean another object.
#[cfg(any(windows, test))]
fn windows_words(mut out: Vec<u16>) -> io::Result<Vec<u16>> {
    if out.contains(&0) { return Err(refusal()); }
    let extended: Vec<u16> = r"\\?\".encode_utf16().collect();
    let device: Vec<u16> = r"\\.\".encode_utf16().collect();
    if out.starts_with(&device) { return Err(refusal()); }
    if out.starts_with(&extended) {
        let unc: Vec<u16> = r"UNC\".encode_utf16().collect();
        let tail = if out[4..].starts_with(&unc) {
            &out[8..]
        } else if out.len() >= 7 && matches!(out[4], 65..=90 | 97..=122)
            && out[5] == u16::from(b':') && out[6] == u16::from(b'\\') {
            &out[7..]
        } else { return Err(refusal()); };
        let components: Vec<_> = tail.split(|c| *c == u16::from(b'\\')).filter(|c| !c.is_empty()).collect();
        let is_unc = out[4..].starts_with(&unc);
        if is_unc && components.len() < 2 { return Err(refusal()); }
        for component in components {
            if component.last().is_some_and(|c| *c == u16::from(b'.') || *c == u16::from(b' '))
                || component.contains(&u16::from(b':')) { return Err(refusal()); }
            let stem = String::from_utf16_lossy(component).split('.').next().unwrap_or("").to_ascii_uppercase();
            if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|n| matches!(n, "1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")) {
                return Err(refusal());
            }
        }
        if is_unc { drop(out.drain(..8)); drop(out.splice(..0, [u16::from(b'\\'), u16::from(b'\\')])); }
        else { drop(out.drain(..4)); }
    }
    out.push(0);
    Ok(out)
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(hwnd: *mut c_void, verb: *const u16, file: *const u16,
            parameters: *const u16, directory: *const u16, show: i32) -> isize;
        fn SHParseDisplayName(name: *const u16, bind: *mut c_void, id: *mut *mut c_void, mask: u32, attributes: *mut u32) -> i32;
        fn SHOpenFolderAndSelectItems(folder: *const c_void, count: u32, items: *const *const c_void, flags: u32) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(memory: *mut c_void);
    }
    struct Com;
    impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }
    struct Item(*mut c_void);
    impl Drop for Item { fn drop(&mut self) { unsafe { CoTaskMemFree(self.0) } } }
    fn terminated(s: &OsStr) -> io::Result<Vec<u16>> { windows_words(s.encode_wide().collect()) }

    pub(super) fn invoke(plan: Plan) -> io::Result<()> {
        // COM initialization is scoped to the actual shell call. S_OK and
        // S_FALSE are both paired; a changed apartment model is a refusal.
        let status = unsafe { CoInitializeEx(ptr::null_mut(), 0x2 | 0x4) };
        if status < 0 { return Err(refusal()); }
        let _com = Com;
        match plan {
            Plan::WindowsAssociation { verb, target } => {
                let verb = terminated(OsStr::new(verb))?;
                let target = terminated(&target)?;
                let result = unsafe { ShellExecuteW(ptr::null_mut(), verb.as_ptr(), target.as_ptr(),
                    ptr::null(), ptr::null(), 1) };
                if result > 32 { Ok(()) } else { Err(refusal()) }
            }
            Plan::WindowsReveal { target } => {
                let name = terminated(&target)?;
                let mut item = ptr::null_mut();
                let status = unsafe { SHParseDisplayName(name.as_ptr(), ptr::null_mut(), &mut item, 0, ptr::null_mut()) };
                let item = Item(item);
                if status < 0 || item.0.is_null() { return Err(refusal()); }
                // A full PIDL with zero children selects the item in its
                // containing folder. This is reveal, never execute/open.
                let status = unsafe { SHOpenFolderAndSelectItems(item.0, 0, ptr::null(), 0) };
                if status < 0 { Err(refusal()) } else { Ok(()) }
            }
            Plan::Program { .. } => Err(refusal()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn linux_bin() -> io::Result<PathBuf> { Ok(PathBuf::from("/trusted/bin/xdg-open")) }

    #[test]
    fn desktop_open_plans_keep_a_folder_with_metacharacters_one_argument() {
        // The planning seam accepts a checked target, so these three platform
        // plans can be compared without running each host's desktop.
        let target = OsStr::new("/made-up/Team & notes [1]; $(not a command)");
        let mac = plan("macos", Kind::Folder, target, || panic!("no Linux lookup")).unwrap();
        let cmd = command(&mac).unwrap();
        assert_eq!(cmd.get_program(), OsStr::new("/usr/bin/open"));
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [target]);
        let linux = plan("linux", Kind::Folder, target, linux_bin).unwrap();
        let cmd = command(&linux).unwrap();
        assert_eq!(cmd.get_program(), OsStr::new("/trusted/bin/xdg-open"));
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [target]);
        assert_eq!(plan("windows", Kind::Folder, target, || panic!("no child lookup")).unwrap(),
            Plan::WindowsAssociation { verb: "explore", target: target.to_owned() });
        assert!(plan("other", Kind::Folder, target, linux_bin).is_err());
    }

    #[test]
    fn desktop_open_linux_path_uses_absolute_entries_only_in_the_people_order() {
        let entries = std::env::join_paths([PathBuf::new(), PathBuf::from("relative"),
            std::env::temp_dir().join("first"), std::env::temp_dir().join("second")]).unwrap();
        let found = linux_program(&entries, |p| {
            assert!(p.is_absolute());
            p.parent().unwrap().ends_with("second")
        }).unwrap();
        assert_eq!(found, std::env::temp_dir().join("second").join("xdg-open"));
        assert!(linux_program(&std::env::join_paths(["", "relative"]).unwrap(), |_| true).is_err());
    }

    #[test]
    fn desktop_open_reveals_a_file_never_through_its_default_association() {
        let target = OsStr::new("/made-up/Team files/script.ps1");
        let mac = plan("macos", Kind::Reveal, target, linux_bin).unwrap();
        assert_eq!(command(&mac).unwrap().get_args().collect::<Vec<_>>(), [OsStr::new("-R"), target]);
        let linux = plan("linux", Kind::Reveal, target, linux_bin).unwrap();
        assert_eq!(command(&linux).unwrap().get_args().collect::<Vec<_>>(), [OsStr::new("/made-up/Team files")]);
        assert_eq!(plan("windows", Kind::Reveal, target, linux_bin).unwrap(),
            Plan::WindowsReveal { target: target.to_owned() });
    }

    #[test]
    fn desktop_open_url_is_not_a_shell_string_or_a_custom_protocol() {
        for url in ["https://example.invalid/read?a=1&b=2", "http://127.0.0.1:8100/a", "mailto:fixture@example.invalid?subject=a%20b&body=c"] { // public-guard: allow
            let url = external_target(url).unwrap();
            let target = OsStr::new(url);
            for platform in ["macos", "linux"] {
                let n = plan(platform, Kind::External, target, linux_bin).unwrap();
                assert_eq!(command(&n).unwrap().get_args().collect::<Vec<_>>(), [target]);
            }
            assert_eq!(plan("windows", Kind::External, target, linux_bin).unwrap(),
                Plan::WindowsAssociation { verb: "open", target: target.to_owned() });
        }
        for bad in ["", "file:///tmp/script.sh", "claude://open", "javascript:alert(1)", "https://", "https:example.invalid",
            "https://example.invalid/a\nmore", "https://example.invalid/a b", "https://example.invalid/\\bad", "mailto:", "mailto://example.invalid", "mailto://example.invalid/a"] {
            assert!(external_target(bad).is_err(), "must refuse {bad:?}");
        }
        assert!(external_target(&format!("https://example.invalid/{}", "x".repeat(8192))).is_err());
        assert!(external_target("https://example.invalid/\0bad").is_err());
    }

    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("desktop-open-fixture-{}-{}", std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[test]
    fn desktop_open_checks_kind_and_the_actual_document_extension() {
        let f = Fixture::new();
        let doc = f.0.join("read me.md");
        let script = f.0.join("not a document.ps1");
        std::fs::write(&doc, "made-up").unwrap();
        std::fs::write(&script, "made-up").unwrap();
        assert_eq!(path_target(Kind::Folder, &f.0).unwrap(), f.0.canonicalize().unwrap());
        assert_eq!(path_target(Kind::Document, &doc).unwrap(), doc.canonicalize().unwrap());
        assert!(path_target(Kind::Folder, &doc).is_err());
        assert!(path_target(Kind::Document, &f.0).is_err());
        let doc_named_dir = f.0.join("folder.md");
        std::fs::create_dir(&doc_named_dir).unwrap();
        assert!(path_target(Kind::Document, &doc_named_dir).is_err());
        assert!(path_target(Kind::Document, &script).is_err());
        assert!(path_target(Kind::Document, Path::new("-file.txt")).is_err());
        assert!(path_target(Kind::Folder, Path::new(".")).is_err(), "an existing relative folder is not an authorized absolute path");
        assert!(path_target(Kind::Folder, &f.0.join("absent")).is_err());
        // Reveal a script without opening its default app.
        assert_eq!(path_target(Kind::Reveal, &script).unwrap(), script.canonicalize().unwrap());
        #[cfg(unix)]
        {
            let alias = f.0.join("document.md");
            std::os::unix::fs::symlink(&script, &alias).unwrap();
            assert!(path_target(Kind::Document, &alias).is_err(), "a document spelling cannot run a script");
            let script_named_alias = f.0.join("script spelling.ps1");
            std::os::unix::fs::symlink(&doc, &script_named_alias).unwrap();
            assert!(path_target(Kind::Document, &script_named_alias).is_err());
            let safe_alias = f.0.join("read alias.md");
            std::os::unix::fs::symlink(&doc, &safe_alias).unwrap();
            let checked = path_target(Kind::Document, &safe_alias).unwrap();
            let planned = plan("linux", Kind::Document, checked.as_os_str(), linux_bin).unwrap();
            // The original symlink can be retargeted after planning. Its
            // spelling must not be the name the opener gets.
            std::fs::remove_file(&safe_alias).unwrap();
            std::os::unix::fs::symlink(&script, &safe_alias).unwrap();
            let real = doc.canonicalize().unwrap();
            assert_eq!(command(&planned).unwrap().get_args().collect::<Vec<_>>(), [real.as_os_str()]);
            assert_eq!(checked_target(Kind::Document, &real).unwrap(), real);
            let another_doc = f.0.join("other.md");
            std::fs::write(&another_doc, "made-up").unwrap();
            std::fs::remove_file(&real).unwrap();
            std::os::unix::fs::symlink(&another_doc, &real).unwrap();
            assert!(checked_target(Kind::Document, &real).is_err(), "no second resolution to another document");

        }
    }
    #[cfg(unix)]
    #[test]
    fn desktop_open_fake_executable_receives_exactly_one_literal_target() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new();
        let helper = f.0.join("fake opener");
        std::fs::write(&helper, "#!/bin/sh\nprintf '%s\\n' \"$#\" \"$1\" > \"$0.args\"\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let target = f.0.join("A folder & one; $(not-a-command)");
        std::fs::create_dir(&target).unwrap();
        let planned = plan("linux", Kind::Folder, target.as_os_str(), || Ok(helper.clone())).unwrap();
        invoke(planned, Completion::Answer).unwrap();
        let receipt = std::fs::read_to_string(f.0.join("fake opener.args")).unwrap();
        assert_eq!(receipt, format!("1\n{}\n", target.display()));
    }

    #[test]
    fn desktop_open_windows_shell_path_converts_only_unambiguous_filesystem_prefixes() {
        let words = |s: &str| windows_words(s.encode_utf16().collect());
        let decoded = |mut v: Vec<u16>| { assert_eq!(v.pop(), Some(0)); String::from_utf16(&v).unwrap() };
        assert_eq!(decoded(words(r"\\?\C:\Work space\one.md").unwrap()), r"C:\Work space\one.md");
        assert_eq!(decoded(words(r"\\?\UNC\server\share\one.md").unwrap()), r"\\server\share\one.md");
        for bad in [r"\\?\GLOBALROOT\Device\volume", r"\\.\device", r"\\?\C:\one.md.", r"\\?\C:\one.md:stream", r"\\?\C:\CON.txt", r"\\?\UNC\server"] {
            assert!(words(bad).is_err(), "{bad}");
        }
        assert!(words("https://example.invalid/\0bad").is_err());
    }

}

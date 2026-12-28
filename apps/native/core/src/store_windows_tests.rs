//! Real Windows-only first-save witnesses. Every file is disposable; no provider, actual profile or network.
use crate::{ledger_write::LedgerWriter, store::Store};
use serde_json::json;
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
const SHARE_READ: u32 = 1;
const SHARE_WRITE: u32 = 2;
const SHARE_DELETE: u32 = 4;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00a4;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xa000_0003;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(handle: *mut c_void, code: u32, input: *const c_void, input_size: u32,
        output: *mut c_void, output_size: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
    fn GetShortPathNameW(long: *const u16, short: *mut u16, length: u32) -> u32;
    fn GetVolumePathNameW(file: *const u16, volume: *mut u16, length: u32) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_size: u32, serial: *mut u32,
        max_component: *mut u32, flags: *mut u32, filesystem: *mut u16, filesystem_size: u32) -> i32;
}
fn wide(path: &Path) -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() }
fn local_ntfs(path: &Path) {
    let mut volume = [0u16; 1024];
    assert_ne!(unsafe { GetVolumePathNameW(wide(path).as_ptr(), volume.as_mut_ptr(), volume.len() as u32) }, 0, "{}", io::Error::last_os_error());
    let mut filesystem = [0u16; 64];
    assert_ne!(unsafe {
        GetVolumeInformationW(volume.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(),
            std::ptr::null_mut(), std::ptr::null_mut(), filesystem.as_mut_ptr(), filesystem.len() as u32)
    }, 0, "{}", io::Error::last_os_error());
    let len = filesystem.iter().position(|c| *c == 0).unwrap();
    assert_eq!(String::from_utf16_lossy(&filesystem[..len]), "NTFS",
        "Run these Windows safety tests on a real disposable local NTFS volume.");
}
struct Fixture { root: PathBuf, electron: PathBuf, codex: PathBuf }
impl Fixture {
    fn new() -> Self {
        let test_root = PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").expect("isolated runner")).canonicalize().unwrap();
        let path = test_root.join(format!("windows-store-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        local_ntfs(&path);
        let electron = path.join("Electron protected folder");
        let codex = path.join("Codex protected folder");
        fs::create_dir(&electron).unwrap();
        fs::create_dir(&codex).unwrap();
        fs::write(electron.join("kept"), b"Electron stays").unwrap();
        fs::write(codex.join("kept"), b"Codex stays").unwrap();
        Self { root: path, electron, codex }
    }
    fn store(&self) -> Store {
        Store::with_codex(self.root.join("native"), self.electron.clone(), vec![self.codex.clone()]).unwrap()
    }
    fn protected_unchanged(&self) {
        for (path, expected) in [(&self.electron, b"Electron stays".as_slice()), (&self.codex, b"Codex stays".as_slice())] {
            assert_eq!(fs::read(path.join("kept")).unwrap(), expected);
            assert_eq!(fs::read_dir(path).unwrap().count(), 1);
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

// A junction is an ordinary local NTFS reparse point and does not need Developer
// Mode or the symbolic-link privilege. Use a real DeviceIoControl, no command shell.
fn set_junction(dir: &Path, target: &Path) -> io::Result<()> {
    let target = target.canonicalize()?;
    let text = target.to_str().ok_or_else(|| io::Error::other("fixture target is not Unicode"))?;
    let normal = text.strip_prefix(r"\\?\").ok_or_else(|| io::Error::other("fixture target is not absolute NTFS"))?;
    let substitute: Vec<u16> = format!(r"\??\{normal}").encode_utf16().collect();
    let print: Vec<u16> = normal.encode_utf16().collect();
    let print_offset = (substitute.len() + 1) * 2;
    let path_bytes = (substitute.len() + 1 + print.len() + 1) * 2;
    let mut data = Vec::<u8>::new();
    data.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    data.extend(u16::try_from(8 + path_bytes).unwrap().to_le_bytes());
    data.extend(0u16.to_le_bytes());
    for value in [0, substitute.len() * 2, print_offset, print.len() * 2] {
        data.extend(u16::try_from(value).unwrap().to_le_bytes());
    }
    for unit in substitute.into_iter().chain([0]).chain(print).chain([0]) {
        data.extend(unit.to_le_bytes());
    }
    let handle = OpenOptions::new().write(true).share_mode(SHARE_READ | SHARE_WRITE | SHARE_DELETE)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS).open(dir)?;
    let mut returned = 0;
    if unsafe { DeviceIoControl(handle.as_raw_handle(), FSCTL_SET_REPARSE_POINT,
        data.as_ptr().cast(), data.len() as u32, std::ptr::null_mut(), 0, &mut returned,
        std::ptr::null_mut()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
pub(crate) fn junction(dir: &Path, target: &Path) {
    fs::create_dir(dir).unwrap();
    set_junction(dir, target).expect("actual NTFS junction creation, no privilege skip");
    assert_eq!(dir.canonicalize().unwrap(), target.canonicalize().unwrap());
}
fn deny_without_effect<T>(result: io::Result<T>) {
    assert!(result.is_err(), "the untrusted directory/file could not be opened for creation");
}

#[test]
fn job249_windows_new_profile_first_ledger_and_exclusive_leaf() {
    let f = Fixture::new();
    let store = f.store();
    assert!(!store.root().exists());
    let mut w = LedgerWriter::create_runtime(&store, "mission_first", "A made-up turn.", "account-default",
        "codex", "codex", &[], None).unwrap();
    w.append("run.started", json!({"runtimeThreadId":"fixture"}), Some("fixture")).unwrap();
    w.append("run.completed", json!({"runtimeThreadId":"fixture"}), Some("fixture")).unwrap();
    let path = w.path.clone();
    drop(w);
    let body = fs::read(&path).unwrap();
    let records: Vec<_> = String::from_utf8(body.clone()).unwrap().lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).collect();
    assert_eq!(records[0]["recordType"], "mission.created");
    assert_eq!(records[0]["metadata"]["missionId"], "mission_first");
    assert_eq!(records.len(), 3);
    deny_without_effect(crate::store_windows::create(&store, path.parent().unwrap(), path.file_name().unwrap().to_str().unwrap(), false));
    assert!(LedgerWriter::create_runtime(&store, "mission_first", "Another made-up turn.", "account-default",
        "codex", "codex", &[], None).is_err(), "second ordinary ledger admission must refuse");
    assert_eq!(fs::read(&path).unwrap(), body);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    f.protected_unchanged();
}

#[test]
fn job249_windows_checked_protected_identity_case_and_short_alias() {
    let f = Fixture::new();
    let store = f.store();
    for path in [&f.electron, &f.codex] {
        let folded = path.with_file_name(path.file_name().unwrap().to_str().unwrap().to_ascii_uppercase());
        assert!(folded.exists(), "fixture must be case-insensitive on ordinary NTFS");
        assert!(store.check(&folded.join("never")).is_err());
        deny_without_effect(crate::store_windows::create(&store, &folded, "never", false));
        let mut short = [0u16; 32768];
        let len = unsafe { GetShortPathNameW(wide(path).as_ptr(), short.as_mut_ptr(), short.len() as u32) };
        assert!(len > 0 && (len as usize) < short.len(), "GetShortPathNameW: {}", io::Error::last_os_error());
        use std::os::windows::ffi::OsStringExt;
        let alias = PathBuf::from(std::ffi::OsString::from_wide(&short[..len as usize]));
        if alias.file_name() != path.file_name() {
            assert!(alias.exists());
            assert!(store.check(&alias.join("never")).is_err());
            deny_without_effect(crate::store_windows::create(&store, &alias, "never", false));
        } else {
            eprintln!("NTFS 8.3 alias not assigned for this fixture; case alias exercised, short-name subcase not run.");
        }
    }
    f.protected_unchanged();
}

#[test]
fn job249_windows_checked_ancestor_and_final_junction_refuse_before_create() {
    let f = Fixture::new();
    let store = f.store();
    fs::create_dir_all(store.root().join("ancestor").join("leaf")).unwrap();
    let dir = store.check(&store.root().join("ancestor").join("leaf")).unwrap();
    fs::rename(store.root().join("ancestor"), store.root().join("old")).unwrap();
    junction(&store.root().join("ancestor"), &f.electron);
    deny_without_effect(crate::store_windows::create(&store, &dir, "never", false));
    fs::remove_dir(store.root().join("ancestor")).unwrap();
    // Final directory, including a name checked before the junction existed.
    let dir = store.check(&store.root().join("final")).unwrap();
    junction(&dir, &f.codex);
    deny_without_effect(crate::store_windows::create(&store, &dir, "never", false));
    fs::remove_dir(&dir).unwrap();
    // Final name as a junction. Exclusive create must not follow or replace it.
    let dir = store.root();
    junction(&dir.join("final"), &f.electron);
    deny_without_effect(crate::store_windows::create(&store, dir, "final", false));
    assert_eq!(dir.join("final").canonicalize().unwrap(), f.electron.canonicalize().unwrap());
    fs::remove_dir(dir.join("final")).unwrap();
    f.protected_unchanged();
}

#[test]
fn job249_windows_held_temp_and_plain_lock_cannot_name_a_protected_file() {
    let f = Fixture::new();
    let store = f.store();
    fs::create_dir_all(store.root()).unwrap();
    let protected = f.electron.join("kept");
    let opened = File::open(&protected).unwrap();
    assert!(store.check_open_file(&opened).is_err());
    drop(opened);
    let lock = store.root().join("index.json.lock");
    fs::hard_link(&protected, &lock).unwrap();
    let opened_alias = File::open(&lock).unwrap();
    assert!(store.check_open_file(&opened_alias).is_err(), "opened hardlink must not acquire authority over the protected object");
    drop(opened_alias);
    assert!(crate::shared_write::try_lock(&store, "index.json").is_err(), "existing lock hardlink must refuse");
    deny_without_effect(crate::store_windows::create(&store, store.root(), "index.json.lock", false));
    fs::remove_file(&lock).unwrap();
    junction(&lock, &f.codex);
    assert!(crate::shared_write::try_lock(&store, "index.json").is_err(), "existing lock junction must refuse");
    fs::remove_dir(&lock).unwrap();
    let file = crate::store_windows::create(&store, store.root(), "genuine", false).unwrap();
    store.check_open_file(&file).unwrap();
    drop(file);
    f.protected_unchanged();
}

#[test]
fn job249_windows_replacement_held_without_share_delete_preserves_then_saves() {
    let f = Fixture::new();
    let store = f.store();
    let old = json!({"fixture":"old"});
    store.save_json("index.json", &old).unwrap();
    let path = store.root().join("index.json");
    let before = fs::read(&path).unwrap();
    let held = OpenOptions::new().read(true).share_mode(SHARE_READ | SHARE_WRITE).open(&path).unwrap();
    let next = json!({"fixture":"new"});
    assert!(store.save_json("index.json", &next).is_err(), "an actual held target that denies delete must refuse");
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1, "only owned temporary file may be cleaned");
    drop(held);
    store.save_json("index.json", &next).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(), next);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1);
    f.protected_unchanged();
}

#[test]
fn job249_windows_first_seed_keeps_existing_and_never_writes_electron() {
    let f = Fixture::new();
    let store = f.store();
    let source = f.electron.join("seed.json");
    let first = json!({"fixture":"first"});
    let later = json!({"fixture":"later"});
    fs::write(&source, first.to_string()).unwrap();
    assert_eq!(store.seeded_json("seed.json", json!({})).unwrap(), first);
    fs::write(&source, later.to_string()).unwrap();
    assert_eq!(store.seeded_json("seed.json", json!({})).unwrap(), first);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(source).unwrap()).unwrap(), later);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1);
    // Genuine first write owns its handle and keeps the proper file.
    let mut plain = crate::store_windows::create(&store, store.root(), "plain", false).unwrap();
    plain.write_all(b"kept").unwrap();
    drop(plain);
    deny_without_effect(crate::store_windows::create(&store, store.root(), "plain", false));
    assert_eq!(fs::read(store.root().join("plain")).unwrap(), b"kept");
}

#[test]
fn job249_windows_parent_conversion_at_the_actual_create_boundary_is_refused_or_blocked() {
    let f = Fixture::new();
    let store = f.store();
    fs::create_dir_all(store.root().join("empty")).unwrap();
    let dir = store.check(&store.root().join("empty")).unwrap();
    let attempt = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = attempt.clone();
    let parent = dir.clone();
    let target = f.electron.clone();
    crate::store_windows::before_create_for_test(move || {
        seen.set(Some(set_junction(&parent, &target).is_ok()));
    });
    let result = crate::store_windows::create(&store, &dir, "new", false);
    let succeeded = attempt.get().expect("actual final create reached the race witness");
    if succeeded {
        deny_without_effect(result);
        assert_eq!(dir.canonicalize().unwrap(), f.electron.canonicalize().unwrap());
        fs::remove_dir(&dir).unwrap();
    } else {
        // A sharing/access denial by the kernel is a successful prevention. If
        // creation also refuses, that is safe; if it succeeds it must stay local.
        if let Ok(mut file) = result {
            file.write_all(b"local").unwrap();
            drop(file);
            assert_eq!(fs::read(dir.join("new")).unwrap(), b"local");
        }
    }
    f.protected_unchanged();
}

#[test]
fn job249_windows_target_substitution_at_actual_publish_boundary_never_replaces_the_other_object() {
    let f = Fixture::new();
    let store = f.store();
    let old = json!({"fixture":"old"});
    let new = json!({"fixture":"new"});
    store.save_json("index.json", &old).unwrap();
    let path = store.root().join("index.json");
    let old_path = store.root().join("old.json");
    let before = fs::read(&path).unwrap();
    let protected = f.electron.join("kept");
    let attempt = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = attempt.clone();
    let dest = path.clone();
    let displaced = old_path.clone();
    crate::store_windows::before_publish_for_test(move || {
        if fs::rename(&dest, &displaced).is_err() {
            seen.set(Some(false));
        } else {
            // Existing protected object under the same destination spelling.
            fs::hard_link(&protected, &dest).expect("fixture substitution");
            seen.set(Some(true));
        }
    });
    let result = store.save_json("index.json", &new);
    if attempt.get().expect("actual final publish reached the race witness") {
        assert!(result.is_err(), "a different target identity must refuse replacement");
        assert_eq!(fs::read(&old_path).unwrap(), before);
        assert_eq!(fs::read(&path).unwrap(), b"Electron stays");
        fs::remove_file(&path).unwrap();
    } else if result.is_ok() {
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(), new);
    } else {
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    f.protected_unchanged();
}

#[test]
fn job249_windows_seed_publication_cannot_replace_the_first_winner() {
    let f = Fixture::new();
    let store = f.store();
    let first = json!({"fixture":"source"});
    let winner = json!({"fixture":"first writer"});
    fs::write(f.electron.join("seed.json"), first.to_string()).unwrap();
    let target = store.root().join("seed.json");
    let attempt = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = attempt.clone();
    let expected = winner.clone();
    let dest = target.clone();
    crate::store_windows::before_publish_for_test(move || {
        let mut file = OpenOptions::new().create_new(true).write(true).open(dest).unwrap();
        file.write_all(expected.to_string().as_bytes()).unwrap();
        file.sync_all().unwrap();
        seen.set(true);
    });
    let received = store.seeded_json("seed.json", json!({})).unwrap();
    assert!(attempt.get(), "the other writer won at the final publication boundary");
    assert_eq!(received, winner);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(target).unwrap()).unwrap(), winner);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1);
}

#[repr(C)]
struct Acl { revision: u8, reserved: u8, size: u16, ace_count: u16, reserved2: u16 }
#[repr(C)]
struct AceHeader { kind: u8, flags: u8, size: u16 }
#[repr(C)]
struct AllowAce { header: AceHeader, mask: u32, sid_start: u32 }
#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetSecurityInfo(handle: *mut c_void, object_type: i32, information: u32, owner: *mut *mut c_void,
        group: *mut *mut c_void, dacl: *mut *mut Acl, sacl: *mut *mut Acl, descriptor: *mut *mut c_void) -> u32;
    fn GetAce(acl: *const Acl, index: u32, ace: *mut *mut c_void) -> i32;
    fn EqualSid(a: *const c_void, b: *const c_void) -> i32;
    fn IsWellKnownSid(sid: *const c_void, kind: i32) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl: *const u16, revision: u32,
        descriptor: *mut *mut c_void, size: *mut u32) -> i32;
    fn SetFileSecurityW(path: *const u16, information: u32, descriptor: *const c_void) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}
struct SecurityDescriptor(*mut c_void);
impl Drop for SecurityDescriptor { fn drop(&mut self) { unsafe { LocalFree(self.0); } } }

// Only the disposable fixture's parent, with no secrets in it. A removed
// private-descriptor guard must inherit this deliberately broad ACL, even
// when the environment's ordinary temporary directory happens to be private.
pub(crate) fn broad_fixture_parent(path: &Path) {
    const DACL_SECURITY_INFORMATION: u32 = 4;
    const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
    let sddl: Vec<u16> = "D:P(A;OICI;FA;;;WD)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)".encode_utf16().chain([0]).collect();
    let mut descriptor = std::ptr::null_mut();
    assert_ne!(unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl.as_ptr(), 1, &mut descriptor, std::ptr::null_mut()) }, 0);
    let descriptor = SecurityDescriptor(descriptor);
    assert_ne!(unsafe { SetFileSecurityW(wide(path).as_ptr(),
        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, descriptor.0) }, 0,
        "the disposable fixture's deliberately broad inherited ACL: {}", io::Error::last_os_error());
}

pub(crate) fn private_acl(path: &Path) {
    const READ_CONTROL: u32 = 0x0002_0000;
    let handle = OpenOptions::new().access_mode(READ_CONTROL)
        .share_mode(SHARE_READ | SHARE_WRITE | SHARE_DELETE)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS).open(path).unwrap();
    let mut owner = std::ptr::null_mut();
    let mut dacl: *mut Acl = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    let result = unsafe { GetSecurityInfo(handle.as_raw_handle(), 1, 0x1 | 0x4, &mut owner,
        std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut descriptor) };
    assert_eq!(result, 0, "GetSecurityInfo Windows error code");
    let _descriptor = SecurityDescriptor(descriptor);
    assert!(!owner.is_null() && !dacl.is_null(), "missing ACL grants broad access");
    let count = unsafe { (*dacl).ace_count };
    assert!(count > 0);
    let mut owner_allow = false;
    for i in 0..count {
        let mut ace = std::ptr::null_mut();
        assert_ne!(unsafe { GetAce(dacl, u32::from(i), &mut ace) }, 0);
        let header = unsafe { &*ace.cast::<AceHeader>() };
        if header.kind == 1 { continue; } // ACCESS_DENIED_ACE_TYPE
        assert_eq!(header.kind, 0, "unexpected ACL entry on newly private native-created object");
        assert!(usize::from(header.size) >= std::mem::size_of::<AllowAce>());
        let allowed = unsafe { &*ace.cast::<AllowAce>() };
        let sid = std::ptr::addr_of!(allowed.sid_start).cast::<c_void>();
        let is_owner = unsafe { EqualSid(sid, owner) } != 0;
        // System and builtin administrators are OS-managed principals. The
        // Creator Owner inherited template is not an effective ACE here.
        let trusted = is_owner || unsafe { IsWellKnownSid(sid, 22) } != 0 // LocalSystem
            || unsafe { IsWellKnownSid(sid, 26) } != 0; // Builtin Administrators
        let inherit_only = header.flags & 0x08 != 0;
        assert!(trusted || inherit_only, "new object allows an unexpected principal");
        if is_owner && !inherit_only { owner_allow = true; }
    }
    assert!(owner_allow, "actual file owner must have an effective allow entry");
}

#[test]
fn job249_windows_new_native_directory_and_leaf_have_private_security_descriptors() {
    let f = Fixture::new();
    broad_fixture_parent(&f.root);
    let store = f.store();
    let dir = store.root().join("secured");
    let file = crate::store_windows::create(&store, &dir, "plain", false).unwrap();
    drop(file);
    private_acl(store.root());
    private_acl(&dir);
    private_acl(&dir.join("plain"));
    f.protected_unchanged();
}

#[test]
fn job249_windows_dangling_file_symlink_never_creates_its_protected_target() {
    let f = Fixture::new();
    let store = f.store();
    fs::create_dir_all(store.root()).unwrap();
    let link = store.root().join("dangling.jsonl");
    let target = f.electron.join("never_created.jsonl");
    match std::os::windows::fs::symlink_file(&target, &link) {
        Ok(()) => {}
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!("Windows symbolic-link privilege unavailable (1314). This subcase was not run; mandatory junction tests are separate.");
            return;
        }
        Err(e) => panic!("actual dangling symbolic-link fixture: {e}"),
    }
    deny_without_effect(crate::store_windows::create(&store, store.root(), "dangling.jsonl", false));
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert!(!target.exists());
    f.protected_unchanged();
}

#[test]
fn job249_windows_another_plain_target_at_publication_does_not_get_overwritten() {
    let f = Fixture::new();
    let store = f.store();
    let old = json!({"fixture":"old"});
    let wanted = json!({"fixture":"wanted"});
    let another = json!({"fixture":"another"});
    store.save_json("index.json", &old).unwrap();
    let path = store.root().join("index.json");
    let old_path = store.root().join("displaced.json");
    let before = fs::read(&path).unwrap();
    let attempt = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = attempt.clone();
    let dest = path.clone();
    let displaced = old_path.clone();
    let substitution = another.to_string();
    crate::store_windows::before_publish_for_test(move || {
        if fs::rename(&dest, &displaced).is_err() {
            seen.set(Some(false));
        } else {
            let mut replacement = OpenOptions::new().write(true).create_new(true).open(dest).unwrap();
            replacement.write_all(substitution.as_bytes()).unwrap();
            replacement.sync_all().unwrap();
            seen.set(Some(true));
        }
    });
    let result = store.save_json("index.json", &wanted);
    if attempt.get().expect("actual final publish reached the plain-target race witness") {
        assert!(result.is_err(), "the ordinary target's original identity changed");
        assert_eq!(fs::read(&old_path).unwrap(), before);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(), another);
    } else if result.is_ok() {
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(), wanted);
    } else {
        assert_eq!(fs::read(path).unwrap(), before);
    }
    f.protected_unchanged();
}

#[test]
fn job249_windows_missing_nested_electron_reserves_only_that_subtree_and_allows_sibling_saves() {
    let f = Fixture::new();
    let native = f.root.join("whole profile");
    let electron = native.join("electron");
    assert!(!native.exists() && !electron.exists());
    let store = Store::with_codex(native.clone(), electron.clone(), vec![f.codex.clone()]).unwrap();
    let value = json!({"fixture":"first sibling"});
    store.save_json("index.json", &value).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(native.join("index.json")).unwrap()).unwrap(), value);
    assert!(!electron.exists(), "creating the sibling must not create Electron");
    let writer = LedgerWriter::create_runtime(&store, "mission_sibling", "Made-up first turn.", "account-default",
        "codex", "codex", &[], None).unwrap();
    let path = writer.path.clone();
    drop(writer);
    assert!(fs::read(path).unwrap().starts_with(b"{"));
    assert!(!electron.exists());
    deny_without_effect(crate::store_windows::create(&store, &electron, "never", false));
    deny_without_effect(crate::store_windows::create(&store, &electron.join("nested"), "never", false));
    assert!(!electron.exists(), "refusing protected suffix must not even create its directories");
    f.protected_unchanged();
}

#[test]
fn job249_windows_legacy_generic_create_and_reseed_remain_refused_without_effect() {
    let f = Fixture::new();
    let store = f.store();
    // Legacy callers do pathname publication; they are not opened by the
    // supported held-handle save/seed/ledger routes.
    let source = f.electron.join("teammates.json");
    let value = json!({"schemaVersion":1,"teammates":[]});
    fs::write(&source, value.to_string()).unwrap();
    deny_without_effect(store.create_new_file_in(store.root(), "legacy"));
    assert!(store.reseed_from_electron("fixture").is_err());
    assert!(!store.root().exists());
    // Existing native profile also refuses without changing bytes or creating
    // lock/aside paths; checked normal save remains available.
    store.save_json("teammates.json", &json!({"fixture":"native"})).unwrap();
    let path = store.root().join("teammates.json");
    let before = fs::read(&path).unwrap();
    deny_without_effect(store.create_new_file_in(store.root(), "legacy"));
    assert!(store.reseed_from_electron("fixture").is_err());
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1);
    assert_eq!(fs::read(source).unwrap(), value.to_string().as_bytes());
}

#[test]
fn job250_direct_checked_write_cleans_only_its_failure_and_never_overwrites_a_name() {
    let f=Fixture::new();
    let store=f.store();
    let dir=store.root().join("direct");
    let failed=store.write_new_file_in(&dir,"prompt",|file|{
        file.write_all(b"incomplete fixture")?;
        Err(io::Error::other("fixture write failed"))
    });
    assert!(failed.is_err());
    assert!(!dir.join("prompt").exists(),"only the held incomplete source may be cleaned");
    store.write_new_file_in(&dir,"prompt",|file|file.write_all(b"complete fixture")).unwrap();
    assert!(store.write_new_file_in(&dir,"prompt",|_|panic!("exclusive create must refuse before write")).is_err());
    assert_eq!(fs::read(dir.join("prompt")).unwrap(),b"complete fixture");
    let wrong=store.root().join("wrong");
    junction(&wrong,&f.electron);
    assert!(store.write_new_file_in(&wrong,"prompt",|_|panic!("no protected write")).is_err());
    fs::remove_dir(&wrong).unwrap();
    f.protected_unchanged();
}

#[test]
fn job250_direct_checked_write_withdraws_its_own_incomplete_file_on_unwind() {
    let f=Fixture::new();
    let store=f.store();
    let dir=store.root().join("direct-panic");
    store.write_new_file_in(&dir,"other",|file|file.write_all(b"complete neighbor")).unwrap();
    let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        store.write_new_file_in(&dir,"prompt",|file|{
            file.write_all(b"incomplete fixture")?;
            panic!("fixture writer unwound");
        })
    }));
    assert!(result.is_err(),"the direct writer really unwound");
    assert!(!dir.join("prompt").exists(),"the failed writer left no partial file");
    assert_eq!(fs::read(dir.join("other")).unwrap(),b"complete neighbor");
    // A deliberate second attempt can acquire the same exclusive name.
    store.write_new_file_in(&dir,"prompt",|file|file.write_all(b"complete fixture")).unwrap();
    assert_eq!(fs::read(dir.join("prompt")).unwrap(),b"complete fixture");
    f.protected_unchanged();
}

#[test]
fn job250_opencode_guards_are_created_and_their_windows_urls_and_policy_name_the_actual_plugin() {
    use crate::{approval::Mode,runtime::opencode_config};
    let f=Fixture::new();
    let store=f.store();
    for v2 in [false,true] {
        // Configure the launch command but do not launch anything.
        let mut command=std::process::Command::new("fixture");
        let plugin=opencode_config::configure(&mut command,Mode::Ask,&store,v2).unwrap();
        let uri=opencode_config::file_url(&plugin);
        assert!(uri.starts_with("file:///"),"local drive file URL");
        assert!(!uri.contains("%5C"),"not a percent-encoded verbatim prefix");
        let decoded=url::Url::parse(&uri).unwrap().to_file_path().unwrap();
        assert_eq!(decoded.canonicalize().unwrap(),plugin.canonicalize().unwrap());
        assert!(decoded.canonicalize().unwrap().starts_with(store.root()));
        let dir=if v2 { plugin.as_path() } else { plugin.parent().unwrap() };
        assert!(fs::read_to_string(dir.join("guard.mjs")).unwrap().contains("stoppedBecause"));
        assert!(fs::read_to_string(dir.join("index.js")).unwrap().contains("./guard.mjs"));
        assert!(dir.join("config").join(".keep").is_file());
        if v2 { opencode_config::finish_v2(&mut command); }
        let raw=command.get_envs().find(|(k,_)|*k=="OPENCODE_CONFIG_CONTENT").unwrap().1.unwrap().to_str().unwrap();
        let conf:serde_json::Value=serde_json::from_str(raw).unwrap();
        if v2 {
            assert_eq!(conf["plugins"],json!([uri]));
            assert!(conf["policies"].as_array().unwrap().iter().any(|p|p["resource"]==format!("plugin:{}",decoded.display())&&p["effect"]=="allow"));
            let got=command.get_envs().find(|(k,_)|*k=="OPENCODE_CONFIG_DIR").unwrap().1.unwrap();
            assert_eq!(Path::new(got).canonicalize().unwrap(),dir.join("config").canonicalize().unwrap());
        } else {
            assert_eq!(conf["plugin"],json!([uri]));
        }
    }
    f.protected_unchanged();
}

/// Page preview has its own read capability, not Store's write authority.
/// Run on a real local NTFS volume with the same mandatory junction helper.
#[test]
fn job250_windows_page_reads_only_ordinary_members_of_its_held_folder() {
    let f=Fixture::new();
    let folder=f.root.join("sample-work");
    let site=folder.join("site");
    fs::create_dir_all(site.join("nested")).unwrap();
    fs::write(site.join("index.html"),b"<h1>Sample page</h1>").unwrap();
    fs::write(site.join("nested/index.html"),b"<h1>Nested</h1>").unwrap();
    fs::write(site.join("color.css"),b"body{}").unwrap();
    fs::write(folder.join("outside.txt"),b"outside the page").unwrap();
    fs::write(site.join(".env"),b"made up hidden material").unwrap();
    junction(&site.join("escape"),&f.electron);
    fs::hard_link(f.codex.join("kept"),site.join("ordinary.txt")).unwrap();
    fs::write(site.join("color.css:alternate"),b"not the ordinary stream").unwrap();
    let mut pages=crate::page_preview::Pages::default();
    let url=pages.url_for(&site.join("index.html"),Some(&folder)).expect("the chosen local NTFS folder can open its ordinary page");
    let read=|name:&str|pages.read(&url.replace("index.html",name),Some(&folder));
    assert_eq!(read("index.html").body,b"<h1>Sample page</h1>");
    assert_eq!(read("nested/").body,b"<h1>Nested</h1>");
    assert_eq!(read("COLOR.CSS").body,b"body{}");
    for name in ["../outside.txt","%2e%2e/outside.txt","escape/kept",".env","ordinary.txt","color.css%3Aalternate"] {
        let response=read(name);
        assert_ne!(response.status,200,"{name} would disclose a path other than the ordinary resource");
        assert!(response.body!=b"Electron stays" && response.body!=b"Codex stays" && response.body!=b"not the ordinary stream");
    }
    assert_ne!(pages.read(&url,Some(&f.electron)).status,200,"another workspace is no authority for this host");
    assert_eq!(pages.stamp(&url),fs::metadata(site.join("index.html")).ok().and_then(|m|m.modified().ok().map(|t|(m.len(),t))));
    assert!(pages.stamp(&url.replace("index.html","escape/kept")).is_none());
    drop(pages);
    fs::remove_file(site.join("ordinary.txt")).unwrap();
    fs::remove_dir(site.join("escape")).unwrap();
    f.protected_unchanged();
}


#[test]
fn job250_windows_undo_receipt_names_only_the_files_actually_restored() {
    use crate::checkpoints::{self,Turn};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("gone"),b"before fixture").unwrap();
    fs::write(work.join("edited"),b"before edit").unwrap();
    let turn=Turn::begin(&store,&work);
    fs::remove_file(work.join("gone")).unwrap();
    fs::write(work.join("edited"),b"after edit").unwrap();
    fs::write(work.join("made"),b"made by turn").unwrap();
    fs::write(work.join("changed"),b"made by turn").unwrap();
    fs::write(work.join("busy"),b"made by turn").unwrap();
    turn.finish(&store,"fixture_undo").unwrap();
    fs::write(work.join("changed"),b"changed later").unwrap();
    let held=OpenOptions::new().read(true).share_mode(0).open(work.join("busy")).unwrap();
    let receipt=checkpoints::undo_here(&store,&work,"fixture_undo").unwrap();
    assert_eq!(receipt["restored"],json!(["edited","gone","made"]));
    let left=receipt["leftAlone"].as_array().unwrap();
    assert_eq!(left.iter().map(|row|row["path"].as_str().unwrap()).collect::<Vec<_>>(),vec!["busy","changed"]);
    assert_eq!(left[1]["why"],"changed since the turn");
    drop(held);
    assert_eq!(fs::read(work.join("gone")).unwrap(),b"before fixture");
    assert!(!work.join("made").exists());
    assert_eq!(fs::read(work.join("edited")).unwrap(),b"before edit");
    assert_eq!(fs::read(work.join("changed")).unwrap(),b"changed later");
    assert_eq!(fs::read(work.join("busy")).unwrap(),b"made by turn");
    assert_eq!(checkpoints::undo_here(&store,&work,"fixture_undo").unwrap(),receipt);
    assert_eq!(fs::read(work.join("busy")).unwrap(),b"made by turn","a second call only reads the receipt");
    let remaining=checkpoints::plan_put_back(&store,&work,&["fixture_undo".into()]).unwrap();
    assert_eq!(remaining.cannot.iter().map(|(path,_)|path.as_str()).collect::<Vec<_>>(),vec!["busy","changed"]);
    let refused=checkpoints::put_back_here(&store,&work,&["fixture_undo".into()]).unwrap();
    assert_eq!(refused["putBack"],json!([]));
    assert_eq!(refused["leftAlone"].as_array().unwrap().len(),2,"partial Undo never counts as all files put back");
    f.protected_unchanged();
}

#[test]
fn job250_windows_undo_refuses_a_junction_replacing_its_recorded_parent() {
    use crate::checkpoints::{self,Turn};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    let outside=f.root.join("outside");
    fs::create_dir_all(work.join("sub")).unwrap();
    fs::create_dir(&outside).unwrap();
    let turn=Turn::begin(&store,&work);
    fs::write(work.join("sub").join("made"),b"fixture bytes").unwrap();
    turn.finish(&store,"fixture_junction").unwrap();
    fs::rename(work.join("sub"),work.join("kept")).unwrap();
    fs::write(outside.join("made"),b"fixture bytes").unwrap();
    junction(&work.join("sub"),&outside);
    let receipt=checkpoints::undo_here(&store,&work,"fixture_junction").unwrap();
    assert_eq!(receipt["restored"],json!([]));
    assert_eq!(Path::new(receipt["leftAlone"][0]["path"].as_str().unwrap()),Path::new("sub").join("made"));
    assert_eq!(fs::read(outside.join("made")).unwrap(),b"fixture bytes");
    assert_eq!(fs::read(work.join("kept").join("made")).unwrap(),b"fixture bytes");
    fs::remove_dir(work.join("sub")).unwrap();
    f.protected_unchanged();
}

#[test]
fn job250_windows_undo_never_replaces_a_file_that_arrives_at_missing_restore() {
    use crate::checkpoints::{self,Turn};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("gone"),b"fixture before").unwrap();
    let turn=Turn::begin(&store,&work);
    fs::remove_file(work.join("gone")).unwrap();
    turn.finish(&store,"fixture_arrived").unwrap();
    let name=work.join("gone");
    let planted=name.clone();
    crate::store_windows::before_undo_publish_for_test(move||fs::write(planted,b"arrived meanwhile").unwrap());
    let receipt=checkpoints::undo_here(&store,&work,"fixture_arrived").unwrap();
    assert_eq!(receipt["restored"],json!([]));
    assert_eq!(receipt["leftAlone"][0]["path"],"gone");
    assert_eq!(fs::read(name).unwrap(),b"arrived meanwhile");
    assert_eq!(fs::read_dir(&work).unwrap().count(),1,"no incomplete sibling left");
    f.protected_unchanged();
}

#[test]
fn job250_windows_undo_holds_the_checked_file_against_writing_until_delete() {
    use crate::checkpoints::{self,Turn};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir(&work).unwrap();
    let turn=Turn::begin(&store,&work);
    let made=work.join("made");
    fs::write(&made,b"fixture created").unwrap();
    turn.finish(&store,"fixture_held").unwrap();
    let writer=made.clone();
    crate::store_windows::before_undo_delete_for_test(move||{
        let attempt=fs::write(writer,b"writer during Undo");
        assert!(attempt.is_err(),"the checked file must deny a write until it is removed");
    });
    let receipt=checkpoints::undo_here(&store,&work,"fixture_held").unwrap();
    assert_eq!(receipt["restored"],json!(["made"]));
    assert!(!made.exists());
    assert_eq!(receipt["leftAlone"],json!([]));
    f.protected_unchanged();
}


#[test]
fn job250_windows_undo_keeps_claim_when_the_successful_move_cannot_be_confirmed() {
    use crate::checkpoints::{self,Turn,UndoState};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir(&work).unwrap();
    let gone=work.join("gone");
    fs::write(&gone,b"fixture before").unwrap();
    let turn=Turn::begin(&store,&work);
    fs::remove_file(&gone).unwrap();
    turn.finish(&store,"fixture_unknown").unwrap();
    crate::store_windows::after_published_for_test(||Err(io::Error::other("fixture confirmation unavailable")));
    let answer=checkpoints::undo_here(&store,&work,"fixture_unknown");
    assert!(answer.unwrap_err().to_string().contains("not confirmed"));
    assert_eq!(fs::read(&gone).unwrap(),b"fixture before","the rename really happened");
    assert!(matches!(checkpoints::undo_state(&store,&work,"fixture_unknown"),UndoState::Unknown(_)));
    fs::write(&gone,b"person's later bytes").unwrap();
    assert!(checkpoints::undo_here(&store,&work,"fixture_unknown").is_err());
    assert_eq!(fs::read(&gone).unwrap(),b"person's later bytes","unknown Undo cannot be repeated");
    f.protected_unchanged();
}

#[test]
fn job250_windows_put_back_previews_then_restores_the_exact_created_file(){
    use crate::checkpoints::{self,Turn,UndoState};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir(&work).unwrap();
    let turn=Turn::begin(&store,&work);
    fs::write(work.join("made"),b"fixture made").unwrap();
    turn.finish(&store,"fixture_edit").unwrap();
    let ids=vec!["fixture_edit".into()];
    let preview=checkpoints::plan_put_back(&store,&work,&ids).unwrap();
    assert_eq!(preview.files,vec!["made"]);
    assert!(preview.cannot.is_empty());
    assert_eq!(fs::read(work.join("made")).unwrap(),b"fixture made","the preview alone changes nothing");
    let result=checkpoints::put_back_here(&store,&work,&ids).unwrap();
    assert_eq!(result["putBack"],json!(["made"]));
    assert_eq!(result["heldBack"],json!([]));
    assert_eq!(result["leftAlone"],json!([]));
    assert!(!work.join("made").exists());
    assert!(matches!(checkpoints::undo_state(&store,&work,"fixture_edit"),UndoState::Undone{restored,left_alone} if restored==vec!["made"] && left_alone.is_empty()),"put-back saved its real receipt");
    f.protected_unchanged();
}

#[test]
fn job251_windows_undo_creates_missing_parents_only_for_a_saved_absent_file(){
    use crate::checkpoints::{self,Turn};
    let f=Fixture::new();
    let store=f.store();
    let work=f.root.join("work");
    fs::create_dir_all(work.join("deleted").join("inner")).unwrap();
    fs::write(work.join("deleted").join("inner").join("note"),b"fixture before").unwrap();
    let turn=Turn::begin(&store,&work);
    fs::remove_dir_all(work.join("deleted")).unwrap();
    fs::create_dir(work.join("made")).unwrap();
    fs::write(work.join("made").join("note"),b"created by turn").unwrap();
    turn.finish(&store,"fixture_nested").unwrap();
    fs::remove_dir_all(work.join("made")).unwrap();
    let receipt=checkpoints::undo_here(&store,&work,"fixture_nested").unwrap();
    let restored=receipt["restored"].as_array().unwrap();
    assert_eq!(restored.len(),1);
    assert_eq!(Path::new(restored[0].as_str().unwrap()),Path::new("deleted").join("inner").join("note"));
    assert_eq!(fs::read(work.join("deleted").join("inner").join("note")).unwrap(),b"fixture before");
    assert_eq!(receipt["leftAlone"].as_array().unwrap().len(),1);
    assert_eq!(Path::new(receipt["leftAlone"][0]["path"].as_str().unwrap()),Path::new("made").join("note"));
    assert!(!work.join("made").exists(),"refusing a removed-since file did not make its missing parent");
    f.protected_unchanged();
}

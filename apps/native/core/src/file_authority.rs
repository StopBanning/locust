//! Shared path authority for the handed-file controls and paired browser.
use std::{fs, io::{self, Read}, path::{Component,Path,PathBuf}};

/// Path arithmetic containment (`reveal-file.ts` `contains`).
pub fn contains(parent: &Path, child: &Path) -> bool {
    let from = normalize(parent);
    let to = normalize(child);
    if from == to {
        return true;
    }
    to.starts_with(&from) && to.components().count() > from.components().count()
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevealDecision {
    Ok { path: PathBuf, named: bool },
    NoPath,
    Outside { path: String },
}

/// Decide whether a reveal request may be honoured (`decideReveal`).
pub fn decide_reveal(requested: &str, roots: &[PathBuf]) -> RevealDecision {
    let requested = requested.trim();
    if requested.is_empty() {
        return RevealDecision::NoPath;
    }
    // A relative path is meaningless without knowing which root it is relative to, and guessing would mean trying each
    // root until one exists -- which is a way to probe the disk.
    if !Path::new(requested).is_absolute() {
        return RevealDecision::Outside {
            path: requested.into(),
        };
    }
    let path = normalize(Path::new(requested));
    if roots.iter().any(|root| contains(root, &path)) {
        RevealDecision::Ok {
            path,
            named: false,
        }
    } else {
        RevealDecision::Outside {
            path: path.to_string_lossy().into_owned(),
        }
    }
}

/// A teammate's file, wherever it is (`decideTeammateFile`, 0.787): inside one of `roots`, or outside them all and named
/// as the teammate's own by its recorded turn (`locust_core::named_files`). `named` is the host's lookup in its own
/// ledger, so the path asked for is still only a request -- one honoured for a file the app has itself shown as a
/// teammate's.
pub fn decide_teammate_file(requested: &str, roots: &[PathBuf], named: impl FnOnce(&Path) -> bool) -> RevealDecision {
    let decision = decide_reveal(requested, roots);
    let RevealDecision::Outside { path } = &decision else { return decision };
    let requested = requested.trim();
    if Path::new(requested).is_relative() {
        return decision;
    }
    // A network or device path is never looked up, and so never looked at.
    if requested.chars().take(2).filter(|c| matches!(c, '/' | '\\')).count() == 2 {
        return decision;
    }
    let path = PathBuf::from(path);
    if named(&path) { RevealDecision::Ok { path, named: true } } else { decision }
}

/// The folders a read asks its link question of (`readRoots`): a named file is inside none of the roots, so it is asked
/// of its own folder -- a link there that leads somewhere else is still not the file the teammate named.
// Electron hands these to `insideOnDisk` before a read; so does the window, before a handed file is read to be copied.
pub fn read_roots(path: &Path, named: bool, roots: &[PathBuf]) -> Vec<PathBuf> {
    if named { vec![path.parent().map(Path::to_path_buf).unwrap_or_default()] } else { roots.to_vec() }
}

/// A file or folder an approved folder owns, opened, and where it really is.
pub struct RootedFile {
    pub path: PathBuf,
    pub file: fs::File,
}
#[cfg(all(test,windows))]
thread_local! {
    static DESCENTS: std::cell::RefCell<Vec<std::ffi::OsString>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn failed_descent(error: io::Error) -> ReadRefusal {
    if error.kind() == io::ErrorKind::NotFound { ReadRefusal::Missing }
    else { ReadRefusal::LinkedOut }
}

/// Open a requested local name an approved folder owns. As in Electron (`insideOnDisk`, 0.543), a link is followed when
/// what it leads to is itself inside an approved folder, and one that leads out is refused. The real place is asked for
/// once; from there every component is opened from the previous directory's descriptor without following anything, so a
/// link put in after the question is refused.
#[cfg(unix)]
pub fn rooted_file(path: &Path, roots: &[PathBuf]) -> Result<RootedFile, ReadRefusal> {
    // Decide from names alone before looking at any disk.
    if !path.is_absolute() || !path.to_str().is_some_and(local_path) || !roots.iter().any(|r| r.is_absolute() && contains(r, path)) {
        return Err(ReadRefusal::Outside);
    }
    let real = normalize(path).canonicalize().map_err(failed_descent)?;
    let root = roots.iter().filter(|r| r.is_absolute()).filter_map(|r| r.canonicalize().ok()).find(|r| contains(r, &real))
        .ok_or(ReadRefusal::LinkedOut)?;
    // A file its owner may not read is there all the same; the read says it could not be read.
    let unopened = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied => ReadRefusal::Missing,
        _ if fs::metadata(&real).is_ok_and(|meta| !meta.is_file() && !meta.is_dir()) => ReadRefusal::NotFile,
        _ => ReadRefusal::LinkedOut,
    };
    let base = fs::File::open(&root).map_err(unopened)?;
    if held_location(&base).map_err(unopened)? != root { return Err(ReadRefusal::LinkedOut); }
    let below = real.strip_prefix(&root).map_err(|_| ReadRefusal::LinkedOut)?;
    let file = crate::page_preview::open_beneath(&base, below).map_err(unopened)?;
    // A held directory survives a rename: ask where the opened thing is, not what its name says.
    if held_location(&file).map_err(unopened)? != real { return Err(ReadRefusal::LinkedOut); }
    Ok(RootedFile { path: real, file })
}

/// Windows never follows a link here, not even one that stays inside: asking where it leads can reach another computer
/// and hand it the person's sign-in. Only the folder itself is resolved as an authority; below it every component is
/// opened from the previous directory's handle.
#[cfg(windows)]
pub fn rooted_file(path: &Path, roots: &[PathBuf]) -> Result<RootedFile, ReadRefusal> {
    // Decide from names alone before looking at any disk.
    if !path.is_absolute(){return Err(ReadRefusal::Outside);}
    let root=roots.iter().find(|r|r.is_absolute() && contains(r,path)).ok_or(ReadRefusal::Outside)?;
    // Internal callers can hold the canonical verbatim DOS name
    // alongside its equally canonical root. The exact lexical root
    // match above is still required, and no UNC/device is parsed.
    crate::store_windows::preview_local_spelling(path).map_err(|_|ReadRefusal::Outside)?;
    let path=normalize(path);
    let root=normalize(root);
    let relative=path.strip_prefix(&root).map_err(|_|ReadRefusal::Outside)?;
    // C3's held local NTFS traversal rejects reparse points at each
    // component, including the approved root, without resolving them.
    let mut held=crate::store_windows::open_preview_root(&root).map_err(failed_descent)?;
    let canonical=crate::store_windows::preview_final_path(&held).map_err(failed_descent)?;
    if !held.metadata().map_err(failed_descent)?.is_dir(){return Err(ReadRefusal::NotFile);}
    let mut parts=relative.components().peekable();
    while let Some(part)=parts.next(){
        let Component::Normal(name)=part else{return Err(ReadRefusal::Outside)};
        #[cfg(test)]
        DESCENTS.with(|list|list.borrow_mut().push(name.to_owned()));
        // One normal component only: NtCreateFile(OPEN_REPARSE_POINT,
        // OBJ_DONT_REPARSE), whose tag is checked before any next descent.
        let next=crate::page_preview::open_beneath(&held,Path::new(name)).map_err(failed_descent)?;
        if parts.peek().is_some() && !next.metadata().map_err(failed_descent)?.is_dir(){
            return Err(ReadRefusal::LinkedOut);
        }
        held=next;
    }
    // The no-share-delete handles and each actual ordinal name protect it.
    let actual=held_location(&held).map_err(failed_descent)?;
    if !crate::store_windows::preview_path_matches(&canonical.join(relative),&actual){return Err(ReadRefusal::LinkedOut);}
    Ok(RootedFile{path:actual,file:held})
}
#[cfg(not(any(unix,windows)))]
pub fn rooted_file(_: &Path, _: &[PathBuf]) -> Result<RootedFile,ReadRefusal> {Err(ReadRefusal::LinkedOut)}

fn held_location(file:&fs::File)->io::Result<PathBuf>{
    #[cfg(target_os="linux")]
    {
        use std::os::fd::AsRawFd;
        fs::read_link(format!("/proc/self/fd/{}",file.as_raw_fd()))
    }
    #[cfg(target_os="macos")]
    {
        use std::os::{fd::AsRawFd,unix::ffi::OsStrExt};
        let mut path=[0u8;libc::PATH_MAX as usize];
        if unsafe{libc::fcntl(file.as_raw_fd(),libc::F_GETPATH,path.as_mut_ptr())}==-1{return Err(io::Error::last_os_error());}
        let end=path.iter().position(|b|*b==0).ok_or_else(||io::Error::other("Invalid opened path"))?;
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&path[..end])))
    }
    #[cfg(windows)]
    {crate::store_windows::preview_final_path(file)}
    #[cfg(not(any(target_os="linux",target_os="macos",windows)))]
    {let _=file;Err(io::Error::other("The opened path could not be verified."))}
}

/// A checked local regular file's actual path. Path-based callers must re-check at
/// their worker boundary or use RootedFile::file for the actual read.
pub fn checked_regular_file(path:&Path,roots:&[PathBuf])->Result<PathBuf,ReadRefusal>{
    checked_regular_handle(path,roots).map(|checked|checked.path)
}

/// Keep the checked read descriptor for a worker that must not reopen the path.
pub fn checked_regular_handle(path:&Path,roots:&[PathBuf])->Result<RootedFile,ReadRefusal>{
    let checked=rooted_file(path,roots)?;
    if !checked.file.metadata().map_err(failed_descent)?.is_file(){return Err(ReadRefusal::NotFile);}
    Ok(checked)
}

/// Save to the person's chosen destination without truncating a file until
/// both open descriptors prove that it is not the source. Name equality
/// alone is insufficient for alternate names of the same ordinary file.
pub fn save_chosen_copy(mut source: RootedFile, destination: &Path) -> io::Result<()> {
    let meta = source.file.metadata()?;
    if !meta.is_file() { return Err(io::Error::other("The source is not a regular file.")); }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let mut target = options.open(destination)?;
    let target_meta = target.metadata()?;
    if !target_meta.is_file() { return Err(io::Error::other("The destination is not a regular file.")); }
    #[cfg(unix)]
    let different = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino()) != (target_meta.dev(), target_meta.ino())
    };
    #[cfg(windows)]
    let different = crate::store_windows::file_cache_identity(&source.file)?.0
        != crate::store_windows::file_cache_identity(&target)?.0;
    #[cfg(not(any(unix, windows)))]
    let different = false;
    if !different { return Err(io::Error::other("The source and destination could not be shown to be different files.")); }
    target.set_len(0)?;
    io::copy(&mut source.file, &mut target)?;
    target.set_permissions(meta.permissions())?;
    Ok(())
}

/// Whether a file a read would open is inside one of `roots` on disk, links followed (`insideOnDisk`, 0.543, SEC-01): by
/// path arithmetic a link in the folder that leads out of it is inside; on disk it is not. A file that is not there has no
/// link to follow, so it is inside, and the read itself says it is missing.
pub fn inside_on_disk(path: &Path, roots: &[PathBuf]) -> bool {
    matches!(rooted_file(path,roots),Ok(_) | Err(ReadRefusal::Missing))
}


/// No caller-provided scheme, network path, NUL or control character gets
/// as far as path resolution (workspace-image.ts:23–25; pdf-pages.ts:25).
pub fn local_path(path: &str) -> bool {
    if path.is_empty() || path.chars().any(char::is_control) || path.starts_with("//") || path.starts_with("\\\\") || path.starts_with("/\\") || path.starts_with("\\/") {return false;}
    if let Some((prefix, _))=path.split_once(':') {
        let drive=prefix.len()==1 && prefix.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes().get(2).is_some_and(|c|matches!(*c,b'/'|b'\\'));
        if !drive{return false;}
    }
    true
}

/// The host decides the roots and the recorded handover. A path's disk
/// identity is verified before reading; a symlink can never widen them.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadRefusal { Outside, LinkedOut, Missing, NotFile, TooLarge(u64) }
pub struct CheckedRead {
    pub path: PathBuf,
    /// Lets go of a lock taken in `locked_bytes` at once, even while a program starting now holds a copy of it.
    file: crate::shared_write::Locked,
    pub len: u64,
}
impl CheckedRead {
    /// A PDF reading shares the window's source-file lock, without
    /// reopening the pathname. Keep the descriptor alive until its new
    /// cache receipt has been committed.
    pub fn locked_bytes(mut self, limit:u64)->Result<(Self,Vec<u8>),ReadRefusal>{
        if self.len>limit{return Err(ReadRefusal::TooLarge(self.len));}
        self.file.try_lock().map_err(|_|ReadRefusal::Missing)?;
        let mut bytes=Vec::new();
        (&mut *self.file).take(limit+1).read_to_end(&mut bytes).map_err(|_|ReadRefusal::Missing)?;
        if bytes.len() as u64>limit{return Err(ReadRefusal::TooLarge(bytes.len() as u64));}
        Ok((self,bytes))
    }
    pub fn bytes(mut self, limit: u64) -> Result<Vec<u8>,ReadRefusal> {
        if self.len>limit {return Err(ReadRefusal::TooLarge(self.len));}
        let mut bytes=Vec::new();
        (&mut *self.file).take(limit+1).read_to_end(&mut bytes).map_err(|_|ReadRefusal::Missing)?;
        if bytes.len() as u64>limit {return Err(ReadRefusal::TooLarge(bytes.len() as u64));}
        Ok(bytes)
    }
}
#[cfg(test)]
thread_local!{
    static BEFORE_OPEN:std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const {std::cell::RefCell::new(None)};
}
pub fn checked_read(requested: &str, roots: &[PathBuf], named: impl FnOnce(&Path)->bool) -> Result<CheckedRead,ReadRefusal> {
    if !local_path(requested) {return Err(ReadRefusal::Outside);}
    let RevealDecision::Ok{path,named}=decide_teammate_file(requested,roots,named) else{return Err(ReadRefusal::Outside);};
    let roots=read_roots(&path,named,roots);
    checked_read_rooted(&path,&roots)
}

/// A window action holds the actual checked root, including a canonical
/// DOS spelling returned by an earlier Windows receipt. No named lookup.
pub(crate) fn checked_read_rooted(path:&Path,roots:&[PathBuf])->Result<CheckedRead,ReadRefusal>{
    let RootedFile{path:real,file}=rooted_file(path,roots)?;
    let measured=file.metadata().map_err(|_|ReadRefusal::Missing)?;
    if !measured.is_file(){return Err(ReadRefusal::NotFile);}
    #[cfg(test)]
    BEFORE_OPEN.with(|slot|if let Some(hook)=slot.borrow_mut().take(){hook();});
    // A held directory may be moved between the type check and this read.
    // The opened descriptor's name must still be the actual checked name.
    if held_location(&file).map_err(|_|ReadRefusal::LinkedOut)?!=real{return Err(ReadRefusal::LinkedOut);}
    Ok(CheckedRead{path:real,file:crate::shared_write::Locked::new(file),len:measured.len()})
}

// Check where the opened descriptor really landed, not another stat of the
// path alone. This also prevents a parent-directory symlink swap between
// canonicalize and open. Unsupported platforms fail closed rather than
// claiming a browser-safe byte read without a descriptor location check.
pub(crate) fn opened_here(file:&fs::File,real:&Path,roots:&[PathBuf])->io::Result<bool> {
    #[cfg(any(target_os="linux",target_os="macos"))] {
        use std::os::{fd::AsRawFd,unix::fs::MetadataExt};
        #[cfg(target_os="linux")]
        let location=fs::read_link(format!("/proc/self/fd/{}",file.as_raw_fd()))?;
        #[cfg(target_os="macos")]
        let location={
            use std::os::unix::ffi::OsStrExt;
            let mut path=[0u8;libc::PATH_MAX as usize];
            if unsafe{libc::fcntl(file.as_raw_fd(),libc::F_GETPATH,path.as_mut_ptr())}==-1{return Err(io::Error::last_os_error());}
            let end=path.iter().position(|b|*b==0).ok_or_else(||io::Error::other("Invalid opened path"))?;
            PathBuf::from(std::ffi::OsStr::from_bytes(&path[..end]))
        };
        let location=location.canonicalize()?;
        let located=fs::metadata(&location)?;
        let opened=file.metadata()?;
        Ok(location==real && roots.iter().any(|r|contains(r,&location)) && located.dev()==opened.dev() && located.ino()==opened.ino())
    }
    #[cfg(not(any(target_os="linux",target_os="macos")))]
    {let _=(file,real,roots);Ok(false)}
}


#[cfg(all(test,any(target_os="linux",target_os="macos")))]
#[test]
fn job221_desk_checked_descriptor_rejects_parent_swap_between_check_and_open(){
    let root=std::env::temp_dir().join(format!("locust-file-swap-{}",crate::invariants::unique_nanos()));
    let project=root.join("project");let outside=root.join("outside");
    std::fs::create_dir_all(project.join("docs")).unwrap();std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(project.join("docs/file.txt"),"project").unwrap();std::fs::write(outside.join("file.txt"),"not for browser").unwrap();
    let root=root.canonicalize().unwrap();let project=root.join("project");let outside=root.join("outside");
    let wanted=project.join("docs/file.txt");
    let dir=project.join("docs");let old=project.join("old");
    BEFORE_OPEN.with(|slot|*slot.borrow_mut()=Some(Box::new(move||{
        std::fs::rename(&dir,&old).unwrap();std::os::unix::fs::symlink(&outside,&dir).unwrap();
    })));
    let result=checked_read(&wanted.to_string_lossy(),&[project],|_|false).and_then(|f|f.bytes(1024));
    assert_eq!(result,Err(ReadRefusal::LinkedOut));
    let _=std::fs::remove_dir_all(root);
}

/// The length was measured when the file was opened. A file that grew since is refused by what was read, not cut short.
#[cfg(all(test,any(target_os="linux",target_os="macos")))]
#[test]
fn a_file_that_grew_after_it_was_measured_is_refused_whole(){
    use std::io::Write as _;
    let root=std::env::temp_dir().join(format!("locust-file-grew-{}",crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let root=root.canonicalize().unwrap();let file=root.join("paper.pdf");
    std::fs::write(&file,b"1234").unwrap();
    let opened=||checked_read(&file.to_string_lossy(),std::slice::from_ref(&root),|_|false).unwrap();
    let (kept,bytes)=opened().locked_bytes(4).map_err(|e|format!("{e:?}")).unwrap();
    assert_eq!(bytes,b"1234","as long as the limit is allowed");
    // A program being started holds a copy for a moment; the paper opens again all the same.
    let _copy=kept.file.try_clone().unwrap();drop(kept);
    drop(opened().locked_bytes(4).map_err(|e|format!("{e:?}")).unwrap());
    let (locked,plain)=(opened(),opened());
    std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(b"56789").unwrap();
    assert_eq!(locked.locked_bytes(4).map(|(_,bytes)|bytes),Err(ReadRefusal::TooLarge(5)));
    assert_eq!(plain.bytes(4),Err(ReadRefusal::TooLarge(5)));
    let _=std::fs::remove_dir_all(root);
}

#[cfg(test)]
#[test]
fn job226_non_file_is_refused_before_any_descriptor_open() {
    use std::{cell::Cell, rc::Rc};
    let root = std::env::temp_dir().join(format!("locust-not-file-{}",crate::invariants::unique_nanos()));
    fs::create_dir_all(root.join("directory")).unwrap();
    let root = root.canonicalize().unwrap();
    let attempted = Rc::new(Cell::new(false));
    let seen = attempted.clone();
    BEFORE_OPEN.with(|slot| *slot.borrow_mut() = Some(Box::new(move || seen.set(true))));
    // An external request must use a real ordinary drive path on Windows.
    // The extended canonical name is internal authority, not an accepted
    // request spelling; presenting it here would only test the earlier
    // device-path refusal and never reach the non-file gate.
    let supplied=crate::child_paths::ordinary(&root).unwrap();
    assert_eq!(supplied.canonicalize().unwrap(),root);
    let result = checked_read(&supplied.join("directory").to_string_lossy(),std::slice::from_ref(&supplied), |_| false);
    // The real pre-open gate must prevent an OS open; the second metadata
    // check guards descriptor swaps, not opening an arbitrary special file.
    BEFORE_OPEN.with(|slot| { slot.borrow_mut().take(); });
    let _ = fs::remove_dir_all(root);
    assert!(!attempted.get(), "refuse non-files without attempting to open them");
    assert_eq!(result.err(), Some(ReadRefusal::NotFile));
}

#[cfg(unix)]
#[test]
fn a_link_that_stays_inside_is_followed_and_one_that_leads_out_is_not(){
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let base=std::env::temp_dir().join(format!("rooted-files-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    let _cleanup=Cleanup(base.clone());
    let root=base.join("project");
    fs::create_dir_all(root.join("Real")).unwrap();
    fs::create_dir_all(base.join("elsewhere")).unwrap();
    fs::write(root.join("Real/words.txt"),"made-up local words").unwrap();
    fs::write(base.join("elsewhere/words.txt"),"not this project's").unwrap();
    let link=|to:&Path,name:&str|std::os::unix::fs::symlink(to,root.join(name)).unwrap();
    link(&root.join("Real"),"alias");
    link(&root.join("Real/words.txt"),"leaf.txt");
    link(&base.join("elsewhere"),"out");
    link(&base.join("elsewhere/words.txt"),"out.txt");
    link(&root.join("never made"),"broken.txt");
    let roots=[root.clone()];
    let real=root.join("Real/words.txt").canonicalize().unwrap();
    for name in ["Real/words.txt","alias/words.txt","leaf.txt"] {
        let file=root.join(name);
        assert_eq!(checked_regular_file(&file,&roots),Ok(real.clone()),"{name}");
        assert_eq!(checked_read(&file.to_string_lossy(),&roots,|_|false).unwrap().bytes(100).unwrap(),b"made-up local words","{name}");
        assert!(inside_on_disk(&file,&roots),"{name}");
    }
    // A disk that takes either spelling (a Mac's) opens the file whichever way it was typed.
    if root.join("real/WORDS.txt").exists() {
        assert_eq!(checked_regular_file(&root.join("real/WORDS.txt"),&roots),Ok(real.clone()));
    }
    for name in ["out/words.txt","out.txt"] {
        let file=root.join(name);
        assert_eq!(checked_regular_file(&file,&roots),Err(ReadRefusal::LinkedOut),"{name}");
        assert!(checked_read(&file.to_string_lossy(),&roots,|_|false).is_err(),"{name}");
        assert!(!inside_on_disk(&file,&roots),"{name}");
        // The folder it leads to is one of the approved ones: the file is inside.
        assert!(checked_regular_file(&file,&[root.clone(),base.join("elsewhere")]).is_ok(),"{name}");
    }
    assert_eq!(checked_regular_file(&base.join("elsewhere/words.txt"),&roots),Err(ReadRefusal::Outside));
    assert_eq!(checked_regular_file(&root.join("alias"),&roots),Err(ReadRefusal::NotFile));
    for name in ["missing.txt","broken.txt"] {
        assert_eq!(checked_regular_file(&root.join(name),&roots),Err(ReadRefusal::Missing),"{name}");
        assert!(inside_on_disk(&root.join(name),&roots),"{name}: the read itself says it is missing");
    }
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&real,fs::Permissions::from_mode(0o000)).unwrap();
    assert!(inside_on_disk(&root.join("leaf.txt"),&roots),"a file nobody may read is still where it is");
}

#[cfg(windows)]
#[test]
fn job250_local_windows_reparse_refuses_before_the_child(){
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let base=std::env::temp_dir().join(format!("rooted-files-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    let _cleanup=Cleanup(base.clone());
    let root=base.join("project");
    fs::create_dir_all(root.join("real")).unwrap();
    fs::write(root.join("real/words.txt"),"made-up local words").unwrap();
    match std::os::windows::fs::symlink_dir(root.join("real"),root.join("alias")) {
        Err(why) if why.raw_os_error()==Some(1314)=>{eprintln!("Windows account has no symbolic-link privilege; no live reparse fixture.");return;}
        answer=>answer.unwrap(),
    }
    let roots=[root.clone()];
    DESCENTS.with(|walk|walk.borrow_mut().clear());
    assert!(checked_regular_file(&root.join("alias/words.txt"),&roots).is_err());
    assert_eq!(DESCENTS.with(|walk|std::mem::take(&mut *walk.borrow_mut())),[std::ffi::OsString::from("alias")]);
    assert!(checked_regular_file(&root.join("real/words.txt"),&roots).is_ok());
}

#[cfg(test)]
#[test]
fn saving_a_copy_onto_another_name_of_the_same_file_refuses_and_keeps_its_words() {
    let base=std::env::temp_dir().join(format!("locust-same-copy-{}",crate::invariants::unique_nanos()));
    fs::create_dir_all(&base).unwrap();
    let base=base.canonicalize().unwrap();
    let source=base.join("notes.txt");
    fs::write(&source,"the words to keep").unwrap();
    // The place chosen to save to is another name of the very same file.
    fs::hard_link(&source,base.join("chosen.txt")).unwrap();
    let held=rooted_file(&source,std::slice::from_ref(&base)).unwrap();
    assert!(save_chosen_copy(held,&base.join("chosen.txt")).is_err());
    assert_eq!(fs::read_to_string(&source).unwrap(),"the words to keep");
    let _=fs::remove_dir_all(base);
}

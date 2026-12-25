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

/// Whether a file a read would open is inside one of `roots` on disk, links followed (`insideOnDisk`, 0.543, SEC-01): by
/// path arithmetic a link in the folder that leads out of it is inside; on disk it is not. A file that is not there has no
/// link to follow, so it is inside, and the read itself says it is missing.
pub fn inside_on_disk(path: &Path, roots: &[PathBuf]) -> bool {
    let Ok(real) = path.canonicalize() else { return true };
    roots.iter().filter_map(|root| root.canonicalize().ok()).any(|root| contains(&root, &real))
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
    let real=path.canonicalize().map_err(|_|ReadRefusal::Missing)?;
    let roots=roots.iter().filter_map(|r|r.canonicalize().ok()).collect::<Vec<_>>();
    if !roots.iter().any(|r|contains(r,&real)){return Err(ReadRefusal::LinkedOut);}
    let meta=fs::metadata(&real).map_err(|_|ReadRefusal::Missing)?;
    if !meta.is_file(){return Err(ReadRefusal::NotFile);}
    let mut options=fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(test)]
    BEFORE_OPEN.with(|slot|if let Some(hook)=slot.borrow_mut().take(){hook();});
    let file=options.open(&real).map_err(|_|ReadRefusal::Missing)?;
    let measured=file.metadata().map_err(|_|ReadRefusal::Missing)?;
    if !measured.is_file(){return Err(ReadRefusal::NotFile);}
    if !opened_here(&file,&real,&roots).map_err(|_|ReadRefusal::LinkedOut)? {return Err(ReadRefusal::LinkedOut);}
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
    let result = checked_read(&root.join("directory").to_string_lossy(),std::slice::from_ref(&root), |_| false);
    // The real pre-open gate must prevent an OS open; the second metadata
    // check guards descriptor swaps, not opening an arbitrary special file.
    BEFORE_OPEN.with(|slot| { slot.borrow_mut().take(); });
    let _ = fs::remove_dir_all(root);
    assert!(!attempted.get(), "refuse non-files without attempting to open them");
    assert_eq!(result.err(), Some(ReadRefusal::NotFile));
}

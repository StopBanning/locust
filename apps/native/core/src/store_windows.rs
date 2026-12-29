//! Windows half of Store's checked writer. Only fixed local NTFS; one
//! relative component at a time, no path-based write fallback. The Win32
//! and native contracts are recorded in Job249's C1 design.
//!
//! In particular FILE_DIRECTORY_FILE and FILE_OPEN_REPARSE_POINT are not
//! a documented combination. Existing directories are opened type-neutral
//! with OPEN_REPARSE_POINT and then checked; missing directories use
//! FILE_CREATE with OBJ_DONT_REPARSE. A system rejecting that attribute
//! refuses the operation rather than falling back to a path-based mkdir.
use std::{ffi::{c_void, OsStr, OsString}, fs::File, io, mem::{size_of, MaybeUninit}, os::windows::{ffi::{OsStrExt, OsStringExt}, io::{AsRawHandle, FromRawHandle, RawHandle, OwnedHandle}}, path::{Component, Path, PathBuf, Prefix}, ptr};
use crate::store::Store;
use crate::store_windows_rules::{Identity,known_id,allowed_kind,valid_leaf,ordinary_volume_root,reserved_parent,reservation_step,Reservation,same_target,confirm_publication,retry_publish};

#[cfg(test)]
#[path="store_windows_receipt_tests.rs"]
mod receipt_tests;

#[path="store_windows/routine_links.rs"]
pub(crate) mod routine_links;

type Handle = *mut c_void;
const READ_ATTR:u32=0x80;
const TRAVERSE:u32=0x20;
const READ_DATA:u32=1;
const WRITE_DATA:u32=2;
const APPEND_DATA:u32=4;
const WRITE_ATTR:u32=0x100;
const WRITE_EA:u32=0x10;
const READ_CONTROL:u32=0x20000;
const DELETE:u32=0x10000;
const SYNCHRONIZE:u32=0x100000;
const SHARE_READ:u32=1;
const SHARE_WRITE:u32=2;
const SHARE_DELETE:u32=4;
const FILE_OPEN:u32=1;
const FILE_CREATE:u32=2;
const DIRECTORY:u32=1;
const SYNC:u32=0x20;
const NON_DIRECTORY:u32=0x40;
const OPEN_REPARSE:u32=0x200000;
const OBJ_CASE_INSENSITIVE:u32=0x40;
const OBJ_DONT_REPARSE:u32=0x1000;
const DISK:u32=1;
const FILE_ATTRIBUTE_TAG_INFO:i32=9;
const FILE_BASIC_INFO:i32=0;
const FILE_STANDARD_INFO:i32=1;
const FILE_ID_INFO:i32=18;
const NT_FILE_RENAME_INFORMATION:i32=10;
const FILE_DISPOSITION_INFO:i32=4;

#[repr(C)]
struct UnicodeString { length:u16, maximum_length:u16, buffer:*mut u16 }
#[repr(C)]
struct ObjectAttributes { length:u32, root:Handle, name:*mut UnicodeString, attributes:u32, security:*mut c_void, qos:*mut c_void }
#[repr(C)]
struct IoStatus { status:usize, information:usize }
#[repr(C)]
struct Tag { attributes:u32, tag:u32 }
#[repr(C)]
struct Basic { created:i64, accessed:i64, written:i64, changed:i64, attributes:u32 }
#[repr(C)]
struct Standard { allocation:i64, end:i64, links:u32, delete_pending:u8, directory:u8 }
#[repr(C)]
struct RenameInfo { replace:u32, root:Handle, bytes:u32, name:[u16;1] }

#[link(name="ntdll")]
unsafe extern "system" {
    fn NtCreateFile(out:*mut Handle, access:u32, attrs:*mut ObjectAttributes, status:*mut IoStatus,
        size:*mut i64, attributes:u32, share:u32, disposition:u32, options:u32, ea:*mut c_void, ea_len:u32)->i32;
    fn NtSetInformationFile(file:Handle, status:*mut IoStatus, buffer:*const c_void, len:u32, class:i32)->i32;
    fn RtlNtStatusToDosError(status:i32)->u32;
}
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(file:Handle, class:i32, buffer:*mut c_void, len:u32)->i32;
    fn GetFileType(file:Handle)->u32;
    fn GetFinalPathNameByHandleW(file:Handle, name:*mut u16, len:u32, flags:u32)->u32;
    fn GetVolumeInformationByHandleW(file:Handle, volume:*mut u16, volume_len:u32, serial:*mut u32,
        component:*mut u32, flags:*mut u32, filesystem:*mut u16, fs_len:u32)->i32;
    fn GetDriveTypeW(root:*const u16)->u32;
    fn SetFileInformationByHandle(file:Handle, class:i32, buffer:*const c_void, len:u32)->i32;
    fn GetCurrentProcess()->Handle;
    fn CompareStringOrdinal(a:*const u16,na:i32,b:*const u16,nb:i32,ignore_case:i32)->i32;
    fn LocalFree(memory:*mut c_void)->*mut c_void;
}
#[link(name="advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process:Handle, access:u32, token:*mut Handle)->i32;
    fn GetTokenInformation(token:Handle, class:i32, buffer:*mut c_void, len:u32, needed:*mut u32)->i32;
    fn ConvertSidToStringSidW(sid:*const c_void, text:*mut *mut u16)->i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text:*const u16, rev:u32, descriptor:*mut *mut c_void, size:*mut u32)->i32;
}

fn refused()->io::Error { io::Error::other("The checked Windows data path could not be established. Nothing was changed.") }
fn handle(file:&File)->Handle {file.as_raw_handle().cast()}
fn os(ok:i32)->io::Result<()> {if ok==0{Err(io::Error::last_os_error())}else{Ok(())}}
fn wide(s:&OsStr)->Vec<u16>{s.encode_wide().collect()}
// CompareStringOrdinal is the system's case-insensitive ordinal comparison,
// not Rust's locale-independent Unicode lowercase expansion. An unavailable
// comparison is an unknown reservation, never permission to create.
fn ordinal_same(a:&str,b:&str)->Option<bool>{
    let a:Vec<u16>=a.encode_utf16().collect();
    let b:Vec<u16>=b.encode_utf16().collect();
    let na=i32::try_from(a.len()).ok()?;
    let nb=i32::try_from(b.len()).ok()?;
    match unsafe{CompareStringOrdinal(a.as_ptr(),na,b.as_ptr(),nb,1)}{
        1|3=>Some(false),2=>Some(true),_=>None,
    }
}
fn terminated(s:&OsStr)->Vec<u16>{let mut v=wide(s);v.push(0);v}
fn info<T>(file:&File,class:i32)->io::Result<T>{
    let mut value=MaybeUninit::<T>::uninit();
    // SAFETY: each caller supplies the matching repr(C) structure; success initializes it.
    os(unsafe{GetFileInformationByHandleEx(handle(file),class,value.as_mut_ptr().cast(),size_of::<T>() as u32)})?;
    Ok(unsafe{value.assume_init()})
}
fn identity(file:&File)->io::Result<Identity>{
    let got:Identity=info(file,FILE_ID_INFO)?;
    if !known_id(got) {return Err(refused());} Ok(got)
}
/// The same handle's volume/file identity and NTFS change time. Last
/// write time alone can be restored by another writer; change time
/// additionally records metadata operations. Missing evidence is not a
/// usable cache key.
pub(crate) fn file_cache_identity(file:&File)->io::Result<(Identity,i64)>{
    let id=identity(file)?;
    let basic:Basic=info(file,FILE_BASIC_INFO)?;
    if basic.changed<=0{return Err(refused());}
    Ok((id,basic.changed))
}
fn checked_kind(file:&File,dir:bool)->io::Result<Identity>{
    let tag:Tag=info(file,FILE_ATTRIBUTE_TAG_INFO)?;
    let size:Standard=info(file,FILE_STANDARD_INFO)?;
    if !allowed_kind(unsafe{GetFileType(handle(file))}==DISK,tag.attributes,tag.tag,
        size.delete_pending!=0,size.directory!=0,dir,size.links) {
        return Err(refused());
    }
    identity(file)
}
fn ntfs(file:&File)->io::Result<()>{
    let mut name=[0u16;32];
    os(unsafe{GetVolumeInformationByHandleW(handle(file),ptr::null_mut(),0,ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),name.as_mut_ptr(),name.len() as u32)})?;
    let end=name.iter().position(|x|*x==0).ok_or_else(refused)?;
    if String::from_utf16(&name[..end]).ok().as_deref()!=Some("NTFS"){return Err(refused());}
    Ok(())
}
fn final_name_for(file:&File,flags:u32)->io::Result<PathBuf>{
    // VOLUME_NAME_DOS, FILE_NAME_NORMALIZED; no path reconstructed from a caller's string.
    let need=unsafe{GetFinalPathNameByHandleW(handle(file),ptr::null_mut(),0,flags)};
    if need==0||need>32768{return Err(refused());}
    let mut text=vec![0u16;need as usize+1];
    let len=unsafe{GetFinalPathNameByHandleW(handle(file),text.as_mut_ptr(),text.len() as u32,flags)};
    if len==0||len as usize>=text.len(){return Err(refused());}
    Ok(PathBuf::from(OsString::from_wide(&text[..len as usize])))
}
fn final_name(file:&File)->io::Result<PathBuf>{final_name_for(file,0)}
/// Actual held name, never a pathname canonicalization of a reply request.
pub(crate) fn preview_final_path(file:&File)->io::Result<PathBuf>{
    final_name(file)
}
pub(crate) fn preview_path_matches(expected:&Path,actual:&Path)->bool{
    let same=preview_local_spelling(expected).ok().zip(preview_local_spelling(actual).ok());
    same.as_ref().and_then(|(a,b)|ordinal_same(a.to_str()?,b.to_str()?))==Some(true)
}
/// A name already held by a checked caller may have the DOS verbatim
/// spelling. Convert only the local drive form; never resolve a UNC/device.
pub(crate) fn preview_local_spelling(actual:&Path)->io::Result<PathBuf>{
    let (drive,parts)=parse(actual)?;
    let mut path=PathBuf::from(format!("{}:\\",drive as char));
    for name in parts{path.push(name);}
    Ok(path)
}

fn real_volume_root(file:&File)->io::Result<()> {
    // A drive letter can be SUBST to a protected subdirectory. The GUID
    // spelling of an actual volume root has no additional components.
    let path=final_name_for(file,1)?;
    let text=path.to_str().ok_or_else(refused)?;
    if !ordinary_volume_root(text){return Err(refused());}
    Ok(())
}
fn parse(path:&Path)->io::Result<(u8,Vec<OsString>)>{
    let mut parts=path.components();
    let drive=match parts.next(){
        Some(Component::Prefix(p))=>match p.kind(){Prefix::Disk(d)|Prefix::VerbatimDisk(d)=>d,_=>return Err(refused())},
        _=>return Err(refused()),
    };
    if !matches!(parts.next(),Some(Component::RootDir)){return Err(refused());}
    let mut names=vec![];
    for part in parts{
        match part {Component::Normal(v) if valid_leaf(v)=>names.push(v.to_os_string()),_=>return Err(refused())}
    }
    Ok((drive.to_ascii_uppercase(),names))
}
pub(crate) struct LocalMemory(*mut c_void);
impl LocalMemory { pub(crate) fn as_ptr(&self)->*mut c_void { self.0 } }
impl Drop for LocalMemory{fn drop(&mut self){if !self.0.is_null(){unsafe{LocalFree(self.0);}}}}
fn private_descriptor()->io::Result<LocalMemory>{
    private_descriptor_for("", "FA")
}
// For a pipe, a client may read/write bytes, never create additional pipe
// instances. For the random config directory, inherit the owner's file ACE.
pub(crate) fn permission_pipe_descriptor()->io::Result<LocalMemory>{
    // CreateFileW asks for FILE_READ_ATTRIBUTES (0x80) beside whatever it is given: without it here, only an
    // administrator's program could open the pipe.
    private_descriptor_for("", "0x00120083")
}
pub(crate) fn permission_directory_descriptor()->io::Result<LocalMemory>{
    private_descriptor_for("OICI", "FA")
}
fn private_descriptor_for(inherit:&str, owner_rights:&str)->io::Result<LocalMemory>{
    // Current process user SID, never an account name or inherited public DACL.
    let mut token=ptr::null_mut();
    os(unsafe{OpenProcessToken(GetCurrentProcess(),8,&mut token)})?;
    let token=unsafe{OwnedHandle::from_raw_handle(token as RawHandle)};
    let mut needed=0;
    unsafe{GetTokenInformation(token.as_raw_handle().cast(),1,ptr::null_mut(),0,&mut needed);}
    if needed==0||needed>65536{return Err(refused());}
    let mut data=vec![0usize;(needed as usize).div_ceil(size_of::<usize>())];
    os(unsafe{GetTokenInformation(token.as_raw_handle().cast(),1,data.as_mut_ptr().cast(),needed,&mut needed)})?;
    // TOKEN_USER begins with SID_AND_ATTRIBUTES, whose first member is PSID.
    let sid=data[0] as *const c_void;
    if sid.is_null(){return Err(refused());}
    let mut sid_text=ptr::null_mut();
    os(unsafe{ConvertSidToStringSidW(sid,&mut sid_text)})?;
    let _sid=LocalMemory(sid_text.cast());
    let mut len=0;
    while len<256 && unsafe{*sid_text.add(len)}!=0{len+=1;}
    if len==256{return Err(refused());}
    let sid=String::from_utf16(unsafe{std::slice::from_raw_parts(sid_text,len)}).map_err(|_|refused())?;
    if !sid.starts_with("S-1-")||!sid.chars().all(|c|c=='S'||c=='-'||c.is_ascii_digit()){return Err(refused());}
    let sddl=terminated(OsStr::new(&format!("O:{sid}D:P(A;{inherit};FA;;;SY)(A;{inherit};FA;;;BA)(A;{inherit};{owner_rights};;;{sid})")));
    let mut descriptor=ptr::null_mut();
    os(unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(),1,&mut descriptor,ptr::null_mut())})?;
    Ok(LocalMemory(descriptor))
}
fn open_relative(parent:Option<&File>,name:&OsStr,access:u32,share:u32,disposition:u32,options:u32,private:bool)->io::Result<File>{
    let mut name=wide(name);
    let length=u16::try_from(name.len()*2).map_err(|_|refused())?;
    if length==0||name.contains(&0){return Err(refused());}
    let mut name=UnicodeString{length,maximum_length:length,buffer:name.as_mut_ptr()};
    let security=if private{Some(private_descriptor()?)}else{None};
    let mut attrs=ObjectAttributes{
        length:size_of::<ObjectAttributes>() as u32,root:parent.map_or(ptr::null_mut(),handle),
        name:&mut name,attributes:OBJ_CASE_INSENSITIVE|if parent.is_some(){OBJ_DONT_REPARSE}else{0},
        security:security.as_ref().map_or(ptr::null_mut(),|s|s.0),qos:ptr::null_mut()
    };
    let mut status=IoStatus{status:0,information:0};
    let mut result=ptr::null_mut();
    // SAFETY: buffers/descriptor and parent handle live across this synchronous call.
    // On success the returned non-inheritable handle has one owner.
    let answer=unsafe{NtCreateFile(&mut result,access|SYNCHRONIZE,&mut attrs,&mut status,ptr::null_mut(),
        0,share,disposition,options|SYNC,ptr::null_mut(),0)};
    if answer<0{return Err(io::Error::from_raw_os_error(unsafe{RtlNtStatusToDosError(answer)} as i32));}
    if answer!=0||result.is_null(){if !result.is_null(){drop(unsafe{File::from_raw_handle(result as RawHandle)});}return Err(refused());}
    let file=unsafe{File::from_raw_handle(result as RawHandle)};
    if (disposition==FILE_CREATE && status.information!=2)||
        (disposition==FILE_OPEN && status.information!=1){return Err(refused());}
    Ok(file)
}
#[derive(Debug)]
pub(crate) struct Chain{held:Vec<(File,Identity)>,reserved:Vec<Reservation>}
impl Chain{
    fn top(&self)->&File{&self.held.last().unwrap().0}
    fn check_leaf(&self,name:&OsStr)->io::Result<()>{
        let name=name.to_str().ok_or_else(refused)?;
        if reserved_parent(&self.reserved,self.held.last().ok_or_else(refused)?.1,name,ordinal_same){return Err(refused());}
        Ok(())
    }
    fn verify(&self)->io::Result<()>{
        for (file,id) in &self.held {if checked_kind(file,true)?!=*id{return Err(refused());}}
        Ok(())
    }
}
fn walk(path:&Path,create:bool,forbidden:&[Identity],reserved:&[Reservation])->io::Result<Chain>{
    let (drive,names)=parse(path)?;
    let root=format!("{}:\\",drive as char);
    if unsafe{GetDriveTypeW(terminated(OsStr::new(&root)).as_ptr())}!=3{return Err(refused());}
    let nt=format!("\\??\\{root}");
    // Open the filesystem root directory (not a volume device), then hold every child.
    let file=open_relative(None,OsStr::new(&nt),READ_ATTR|TRAVERSE,SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false)?;
    ntfs(&file)?;
    real_volume_root(&file)?;
    let id=checked_kind(&file,true)?;
    if forbidden.contains(&id){return Err(refused());}
    let mut chain=Chain{held:vec![(file,id)],reserved:reserved.to_vec()};
    for name in &names{descend(&mut chain,name,create,true,forbidden)?;}
    chain.verify()?;
    Ok(chain)
}
// Shared held one-component walk. Profile creation retains its private
// DACL; working-folder creation explicitly inherits the ordinary parent.
fn descend(chain:&mut Chain,name:&OsStr,create:bool,private:bool,forbidden:&[Identity])->io::Result<()>{
        chain.verify()?;
        let parent=chain.held.last().ok_or_else(refused)?.1;
        chain.check_leaf(name)?;
        // RootDirectory relative open asks the filesystem to authorize the
        // new child. Do not request write access to every ancestor.
        let access=READ_ATTR|TRAVERSE;
        let opened=open_relative(Some(chain.top()),name,access,SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false);
        let file=match opened{
            Ok(file)=>file,
            Err(e) if create && e.kind()==io::ErrorKind::NotFound=>{
                match open_relative(Some(chain.top()),name,access,SHARE_READ|SHARE_WRITE,FILE_CREATE,DIRECTORY,private){
                    Ok(file)=>file,
                    Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>open_relative(Some(chain.top()),name,access,SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false)?,
                    Err(e)=>return Err(e),
                }
            }
            Err(e)=>return Err(e),
        };
        let found=checked_kind(&file,true)?;
        if found.volume!=chain.held[0].1.volume||forbidden.contains(&found){return Err(refused());}
        // If a formerly absent common ancestor is now present, follow
        // the still-reserved suffix by the opened identities, not spelling.
        // The terminal match is refused before any child can be created there.
        let mut advanced=vec![];
        for (base,names) in &chain.reserved {
            if *base!=parent{continue;}
            let expected=match open_relative(Some(chain.top()),OsStr::new(&names[0]),READ_ATTR|TRAVERSE,SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false){
                Ok(expected)=>Some(checked_kind(&expected,true)?),
                Err(e) if e.kind()==io::ErrorKind::NotFound=>None,
                Err(e)=>return Err(e),
            };
            if let Some(rest)=reservation_step(names,expected,found){
                if rest.is_empty(){return Err(refused());}
                advanced.push((found,rest));
            }
        }
        chain.reserved.extend(advanced);
        chain.held.push((file,found));
    Ok(())
}
// Read-only filesystem primitives for a page's separately authorized
// folder. This is not Store's profile authority: it never takes a Store,
// never creates, never follows a reparse point, and accepts only a held
// root or one normal child component. The page layer retains its own
// capability and verifies its chosen root on every read.
/// Admission may name an ordinary directory that its owner has yet to
/// create. Validate every existing component with the same checked
/// no-reparse authority as preview, and return false ONLY for an actual
/// missing child open below a verified parent. The remaining components
/// were validated by parse; no lookup or mkdir beneath a missing one.
pub(crate) fn preview_directory_prefix(path:&Path)->io::Result<bool>{
    let (drive,names)=parse(path)?;
    let mut expected=PathBuf::from(format!("{}:\\",drive as char));
    let mut chain=walk(&expected,false,&[],&[])?;
    if !preview_path_matches(&expected,&final_name(chain.top())?){return Err(refused());}
    for name in names{
        chain.verify()?;
        let file=match open_relative(Some(chain.top()),&name,READ_ATTR|TRAVERSE,
            SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false){
            Ok(file)=>file,
            Err(e) if crate::store_windows_rules::known_missing_preview_child(e.raw_os_error())=>return Ok(false),
            Err(e)=>return Err(e),
        };
        let id=checked_kind(&file,true)?;
        if id.volume!=chain.held[0].1.volume{return Err(refused());}
        expected.push(name);
        if !preview_path_matches(&expected,&final_name(&file)?){return Err(refused());}
        chain.held.push((file,id));
    }
    chain.verify()?;
    Ok(true)
}

pub(crate) fn open_preview_root(path: &Path) -> io::Result<File> {
    let held = walk(path, false, &[], &[])?;
    held.top().try_clone()
}

pub(crate) fn open_preview_beneath(root: &File, path: &Path) -> io::Result<File> {
    let root_id = checked_kind(root, true)?;
    let mut held = root.try_clone()?;
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else { return Err(refused()); };
        if !valid_leaf(name) { return Err(refused()); }
        let file = open_relative(Some(&held), name, READ_ATTR|READ_DATA|TRAVERSE,
            SHARE_READ|SHARE_WRITE, FILE_OPEN, OPEN_REPARSE, false)?;
        let dir = file.metadata()?.is_dir();
        if parts.peek().is_some() && !dir { return Err(refused()); }
        let found = checked_kind(&file, dir)?;
        if found.volume != root_id.volume { return Err(refused()); }
        // NTFS short aliases can otherwise spell a hidden or secret
        // resource without naming it. Require the actual opened name;
        // ordinary case variations remain valid. Never reopen this path.
        let actual = final_name(&file)?;
        let actual_name = actual.file_name().and_then(OsStr::to_str).ok_or_else(refused)?;
        let requested = name.to_str().ok_or_else(refused)?;
        if ordinal_same(actual_name, requested) != Some(true) { return Err(refused()); }
        held = file;
    }
    Ok(held)
}

/// A checked local profile owner already holds this root. Open or create
/// only its one lease leaf by handle, without following a reparse point,
/// allowing another holder to contend but never delete/replace the file.
pub(crate) fn open_owner_lease_at(root:&File,name:&str)->io::Result<File>{
    if !valid_leaf(OsStr::new(name)){return Err(refused());}
    let owner=checked_kind(root,true)?;
    let open=||open_relative(Some(root),OsStr::new(name),READ_ATTR|READ_DATA|WRITE_DATA,
        SHARE_READ|SHARE_WRITE,FILE_OPEN,NON_DIRECTORY|OPEN_REPARSE,false);
    let file=match open(){
        Ok(file)=>file,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{
            match open_relative(Some(root),OsStr::new(name),READ_ATTR|READ_DATA|WRITE_DATA,
                SHARE_READ|SHARE_WRITE,FILE_CREATE,NON_DIRECTORY|OPEN_REPARSE,true){
                Ok(file)=>file,Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>open()?,Err(e)=>return Err(e),
            }
        }
        Err(e)=>return Err(e),
    };
    if checked_kind(&file,false)?.volume!=owner.volume{return Err(refused());}
    let actual=final_name(&file)?;
    if actual.file_name().and_then(OsStr::to_str).and_then(|leaf|ordinal_same(name,leaf))!=Some(true){return Err(refused());}
    Ok(file)
}

pub(crate) fn preview_root_matches(path: &Path, root: &File) -> bool {
    let Ok(current) = open_preview_root(path).and_then(|file| checked_kind(&file, true)) else { return false; };
    checked_kind(root, true).is_ok_and(|held| held == current)
}

fn path_key(path:&Path)->io::Result<String>{
    let (d,parts)=parse(path)?;
    Ok(format!("{}:/{}",d as char,parts.iter().map(|p|p.to_string_lossy().to_lowercase()).collect::<Vec<_>>().join("/")))
}
fn inside(candidate:&str,other:&str)->bool{
    candidate==other||candidate.starts_with(&format!("{}/",other.trim_end_matches('/')))
}
fn protected(store:&Store,path:&Path)->io::Result<(Vec<Identity>,Vec<Reservation>,Vec<Chain>)>{
    let candidate=path_key(path)?;
    let mut ids=vec![];
    let mut reserved=vec![];
    let mut kept=vec![];
    for other in store.protected_folders(){
        let resolved=crate::store::resolved(other)?;
        if inside(&candidate,&path_key(&resolved)?){return Err(refused());}
        match std::fs::canonicalize(other){
            Ok(actual)=>{
                let held=walk(&actual,false,&[],&[])?;
                let id=checked_kind(held.top(),true)?;
                ids.push(id);kept.push(held);
            }
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{
                // A dangling reparse or unreadable root is not a genuinely missing directory.
                if !matches!(std::fs::symlink_metadata(other),Err(e) if e.kind()==io::ErrorKind::NotFound){return Err(refused());}
                // Hold the nearest existing parent and reserve the whole
                // missing suffix, advancing through real identities as needed.
                let mut missing=resolved.as_path();
                let mut tail=vec![];
                loop{
                    let parent=missing.parent().ok_or_else(refused)?;
                    let leaf=missing.file_name().filter(|n|valid_leaf(n)).ok_or_else(refused)?;
                    tail.push(leaf.to_str().ok_or_else(refused)?.to_owned());
                    match parent.canonicalize(){
                        Ok(actual)=>{
                            let held=walk(&actual,false,&[],&[])?;
                            let parent_id=checked_kind(held.top(),true)?;
                            tail.reverse();
                            reserved.push((parent_id,tail));
                            kept.push(held);
                            break;
                        }
                        Err(e) if e.kind()==io::ErrorKind::NotFound=>{
                            if !matches!(parent.symlink_metadata(),Err(e) if e.kind()==io::ErrorKind::NotFound){return Err(refused());}
                            missing=parent;
                        }
                        Err(e)=>return Err(e),
                    }
                }
            }
            Err(e)=>return Err(e),
        }
    }
    Ok((ids,reserved,kept))
}
#[derive(Debug)]
pub(crate) struct Held{file:File,chain:Option<Chain>,protected:Vec<Chain>,id:Option<Identity>,temporary:Option<OsString>,published:std::sync::atomic::AtomicBool}
impl From<File> for Held{fn from(file:File)->Self{Self{file,chain:None,protected:vec![],id:None,temporary:None,published:std::sync::atomic::AtomicBool::new(false)}}}
impl std::ops::Deref for Held{type Target=File;fn deref(&self)->&File{&self.file}}
impl std::ops::DerefMut for Held{fn deref_mut(&mut self)->&mut File{&mut self.file}}
impl Held{
    pub(crate) fn into_parts(self)->(File,Option<Chain>,Vec<Chain>){(self.file,self.chain,self.protected)}
    pub(crate) fn publication_succeeded(&self)->bool{self.published.load(std::sync::atomic::Ordering::Acquire)}
    fn verify(&self)->io::Result<&Chain>{
        let chain=self.chain.as_ref().ok_or_else(refused)?;
        chain.verify()?;
        for p in &self.protected {p.verify()?;}
        if Some(checked_kind(&self.file,false)?)!=self.id{return Err(refused());}
        Ok(chain)
    }
}
#[cfg(test)]
thread_local!{
    static BEFORE_CREATE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    static AFTER_PUBLISHED:std::cell::RefCell<Option<Box<dyn FnOnce()->io::Result<()>>>>=const{std::cell::RefCell::new(None)};
    static BEFORE_RETRY:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    static BEFORE_IMPORT_SOURCE:std::cell::RefCell<Option<(String,Box<dyn FnOnce()>)>>=const{std::cell::RefCell::new(None)};
    static BEFORE_PUBLISH:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
}
#[cfg(test)]
pub(crate) fn before_create_for_test(f:impl FnOnce()+'static){BEFORE_CREATE.with(|v|*v.borrow_mut()=Some(Box::new(f)));}
#[cfg(test)]
pub(crate) fn after_published_for_test(f:impl FnOnce()->io::Result<()>+'static){AFTER_PUBLISHED.with(|v|*v.borrow_mut()=Some(Box::new(f)));}
#[cfg(test)]
pub(crate) fn before_retry_for_test(f:impl FnOnce()+'static){BEFORE_RETRY.with(|v|*v.borrow_mut()=Some(Box::new(f)));}
#[cfg(test)]
pub(crate) fn before_publish_for_test(f:impl FnOnce()+'static){BEFORE_PUBLISH.with(|v|*v.borrow_mut()=Some(Box::new(f)));}

pub(crate) fn create(store:&Store,dir:&Path,name:&str,publish:bool)->io::Result<Held>{
    if !valid_leaf(OsStr::new(name)){return Err(refused());}
    let (ids,reserved,protected)=protected(store,dir)?;
    let chain=walk(dir,true,&ids,&reserved)?;
    chain.check_leaf(OsStr::new(name))?;
    #[cfg(test)]
    BEFORE_CREATE.with(|v|if let Some(f)=v.borrow_mut().take(){f();});
    chain.verify()?;
    for p in &protected{p.verify()?;}
    // For append only callers FILE_APPEND_DATA is the only mutation right.
    // Publisher must have DELETE to rename this exact newly written source.
    let access=READ_ATTR|READ_CONTROL|WRITE_ATTR|WRITE_EA|APPEND_DATA|if publish{WRITE_DATA|DELETE}else{0};
    let file=open_relative(Some(chain.top()),OsStr::new(name),access,SHARE_READ|if publish{0}else{SHARE_WRITE},FILE_CREATE,NON_DIRECTORY|OPEN_REPARSE,true)?;
    let id=checked_kind(&file,false)?;
    if id.volume!=chain.held[0].1.volume{return Err(refused());}
    Ok(Held{file,chain:Some(chain),protected,id:Some(id),temporary:publish.then(||OsString::from(name)),published:std::sync::atomic::AtomicBool::new(false)})
}

/// `written` in `old`'s place, with `old`'s access rules and attributes (ReplaceFileW). False when this kind of disk
/// cannot do it, and then a plain rename still can: it is right whatever a failed try left behind.
pub(crate) fn take_the_place_of(old:&Path,written:&Path)->bool{
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]
    unsafe extern "system"{
        fn ReplaceFileW(replaced:*const u16,replacement:*const u16,backup:*const u16,flags:u32,exclude:*mut std::ffi::c_void,reserved:*mut std::ffi::c_void)->i32;
    }
    let wide=|path:&Path|path.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (old,written)=(wide(old),wide(written));
    // SAFETY: both names are ended with a zero and outlive the call; the other pointers may be null.
    unsafe{ReplaceFileW(old.as_ptr(),written.as_ptr(),std::ptr::null(),0,std::ptr::null_mut(),std::ptr::null_mut())!=0}
}

/// Direct, exclusively created file. Retain the same checked source and
/// ancestor handles as a publisher. DELETE permits cleaning only this
/// actual incomplete file if the callback fails; no pathname removal.
pub(crate) fn write_new(
    store:&Store, dir:&Path, name:&str, write:impl FnOnce(&mut File)->io::Result<()>,
)->io::Result<()>{
    // This direct write has no recoverable pending journal. On every
    // unsuccessful exit, including unwinding the writer, withdraw only
    // the exact file held here. Held itself must not have this behavior:
    // interrupted imports deliberately keep their staged source.
    struct DirectWrite{held:Held,complete:bool}
    impl Drop for DirectWrite{
        fn drop(&mut self){
            if !self.complete{cleanup(&self.held);}
        }
    }
    let mut pending=DirectWrite{held:create(store,dir,name,true)?,complete:false};
    write(&mut pending.held)?;
    pending.held.verify()?;
    pending.complete=true;
    Ok(())
}

#[cfg(test)]
pub(crate) fn before_import_source_for_test(name:String,f:impl FnOnce()+'static){BEFORE_IMPORT_SOURCE.with(|v|*v.borrow_mut()=Some((name,Box::new(f))));}

/// Reopen a staged import through the same no-reparse directory authority
/// after restart. No write/delete sharing; it is the exact held source
/// whose digest is read and, if requested, whose name may be moved. Never
/// reopen a journal's staged path with an unchecked pathname rename.
pub(crate) fn open_import_source(store:&Store,dir:&Path,name:&str,publish:bool)->io::Result<Held>{
    #[cfg(test)]
    if publish{BEFORE_IMPORT_SOURCE.with(|v|{
        if v.borrow().as_ref().is_some_and(|(wanted,_)|wanted==name){
            if let Some((_,f))=v.borrow_mut().take(){f();}
        }
    });}
    if !valid_leaf(OsStr::new(name)){return Err(refused());}
    let (ids,reserved,protected)=protected(store,dir)?;
    let chain=walk(dir,false,&ids,&reserved)?;
    chain.check_leaf(OsStr::new(name))?;
    chain.verify()?;
    for p in &protected{p.verify()?;}
    let access=READ_DATA|READ_ATTR|READ_CONTROL|if publish{DELETE}else{0};
    let file=open_relative(Some(chain.top()),OsStr::new(name),access,SHARE_READ,FILE_OPEN,NON_DIRECTORY|OPEN_REPARSE,false)?;
    let id=checked_kind(&file,false)?;
    if id.volume!=chain.held[0].1.volume{return Err(refused());}
    Ok(Held{file,chain:Some(chain),protected,id:Some(id),temporary:publish.then(||OsString::from(name)),published:std::sync::atomic::AtomicBool::new(false)})
}

#[cfg(test)]
thread_local!{
    static BEFORE_UNDO_PUBLISH:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    static BEFORE_UNDO_DELETE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
}
#[cfg(test)]
pub(crate) fn before_undo_publish_for_test(f:impl FnOnce()+'static){
    BEFORE_UNDO_PUBLISH.with(|slot|*slot.borrow_mut()=Some(Box::new(f)));
}
#[cfg(test)]
pub(crate) fn before_undo_delete_for_test(f:impl FnOnce()+'static){
    BEFORE_UNDO_DELETE.with(|slot|*slot.borrow_mut()=Some(Box::new(f)));
}

/// A workspace selected by the checked checkpoint owner, not a grant
/// to write Store's profile. Hold the original ordinary directory chain
/// throughout Undo; every file's parent must still descend from it.
pub(crate) struct WorkspaceUndo {
    root:PathBuf,
    chain:Chain,
    forbidden:Vec<Identity>,
    protected:Vec<Chain>,
}

#[derive(Debug)]
pub(crate) struct WorkspaceUndoUncertain;
impl std::fmt::Display for WorkspaceUndoUncertain{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        f.write_str("Undo was started but its answer was not confirmed. Check the files before asking again.")
    }
}
impl std::error::Error for WorkspaceUndoUncertain{}
fn undo_uncertain()->io::Error{io::Error::other(WorkspaceUndoUncertain)}

/// Only a checked, definite mismatch may close an interrupted file as
/// left alone. A sharing/read error says nothing about its current bytes.
#[derive(Debug)]
pub(crate) struct WorkspaceUndoResumeRefused(&'static str);
impl std::fmt::Display for WorkspaceUndoResumeRefused{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str(self.0)}
}
impl std::error::Error for WorkspaceUndoResumeRefused{}


impl WorkspaceUndo {
    pub(crate) fn open(store:&Store,workspace:&Path)->io::Result<Self>{
        // Keep protected app data out even when the selected workspace is
        // an ancestor of a profile. A pre-open canonicalize of workspace
        // would hide a junction; walk the original spelling first.
        let (mut forbidden,reserved,mut protected)=protected(store,workspace)?;
        let profile=walk(store.root(),false,&[],&[])?;
        forbidden.push(checked_kind(profile.top(),true)?);
        protected.push(profile);
        let chain=walk(workspace,false,&forbidden,&reserved)?;
        let root=final_name(chain.top())?;
        Ok(Self{root,chain,forbidden,protected})
    }
    pub(crate) fn root(&self)->&Path{&self.root}
    fn parent(&self,relative:&str,create_absent:bool)->io::Result<(Chain,OsString)>{
        let path=Path::new(relative);
        if relative.is_empty()||path.components().any(|c|!matches!(c,Component::Normal(n) if valid_leaf(n))){
            return Err(io::Error::other("outside this folder"));
        }
        self.chain.verify()?;
        for p in &self.protected{p.verify()?;}
        let leaf=path.file_name().ok_or_else(refused)?.to_os_string();
        // Start below the exact already held workspace, not from a drive
        // pathname that might require creating or following a new ancestor
        // before its identity has been checked.
        let mut chain=Chain{
            held:self.chain.held.iter().map(|(file,id)|Ok((file.try_clone()?,*id))).collect::<io::Result<Vec<_>>>()?,
            reserved:self.chain.reserved.clone(),
        };
        for part in path.parent().ok_or_else(refused)?.components(){
            let Component::Normal(name)=part else{return Err(refused());};
            descend(&mut chain,name,create_absent,false,&self.forbidden)?;
        }
        chain.check_leaf(&leaf)?;
        Ok((chain,leaf))
    }

    pub(crate) fn read(&self,relative:&str)->io::Result<Option<Vec<u8>>>{
        use std::io::Read;
        let (chain,name)=match self.parent(relative,false){
            Ok(found)=>found,
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
            Err(e)=>return Err(e),
        };
        let mut file=match open_relative(Some(chain.top()),&name,READ_ATTR|READ_DATA|READ_CONTROL,
            SHARE_READ,FILE_OPEN,NON_DIRECTORY|OPEN_REPARSE,false){
            Ok(file)=>file,
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
            Err(e)=>return Err(e),
        };
        let id=checked_kind(&file,false)?;
        if id.volume!=chain.held[0].1.volume{return Err(refused());}
        let actual=final_name(&file)?;
        if ordinal_same(actual.file_name().and_then(OsStr::to_str).ok_or_else(refused)?,name.to_str().ok_or_else(refused)?)!=Some(true){return Err(refused());}
        let mut bytes=Vec::new();
        (&mut file).take(crate::checkpoints::MAX_FILE+1).read_to_end(&mut bytes)?;
        if bytes.len() as u64>crate::checkpoints::MAX_FILE{return Err(io::Error::other("file too large"));}
        Ok(Some(bytes))
    }

    /// Missing destinations use an exclusive, synced ordinary sibling and
    /// a handle-relative NO-REPLACE publication. Deletion is by the exact
    /// unchanged held file. For an existing edited file, preserve that
    /// exact handle and journal the in-place overwrite before touching bytes.
    pub(crate) fn restore(&self,relative:&str,expected:Option<&String>,content:Option<&[u8]>,
        resume:Option<(Identity,&[u8])>,before_write:impl FnOnce(Identity)->io::Result<()>)->io::Result<()>{
        use std::io::{Read,Write,Seek,SeekFrom};
        let create_absent=expected.is_none() && content.is_some() && resume.is_none();
        let (chain,name)=self.parent(relative,create_absent)?;
        let access=READ_ATTR|READ_DATA|READ_CONTROL|if content.is_some(){WRITE_DATA}else{DELETE};
        let current=match open_relative(Some(chain.top()),&name,access,
            SHARE_READ,FILE_OPEN,NON_DIRECTORY|OPEN_REPARSE,false){
            Ok(mut file)=>{
                let id=checked_kind(&file,false)?;
                if id.volume!=chain.held[0].1.volume{return Err(refused());}
                let actual=final_name(&file)?;
                if ordinal_same(actual.file_name().and_then(OsStr::to_str).ok_or_else(refused)?,name.to_str().ok_or_else(refused)?)!=Some(true){return Err(refused());}
                let mut bytes=Vec::new();
                (&mut file).take(crate::checkpoints::MAX_FILE+1).read_to_end(&mut bytes)?;
                if bytes.len() as u64>crate::checkpoints::MAX_FILE{return Err(io::Error::other("file too large"));}
                if let Some((recorded,old))=resume{
                    let wanted=content.ok_or_else(refused)?;
                    if id!=recorded || !crate::store_windows_rules::possible_interrupted_overwrite(&bytes,old,wanted){
                        return Err(io::Error::other(WorkspaceUndoResumeRefused("changed since Undo was interrupted")));
                    }
                }else if expected!=Some(&crate::checkpoints::hash(&bytes)){
                    return Err(io::Error::other("changed since the turn"));
                }
                Some((file,id))
            }
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{
                if resume.is_some(){return Err(io::Error::other(WorkspaceUndoResumeRefused("removed since the turn")));}
                if expected.is_some(){return Err(io::Error::other("removed since the turn"));}
                None
            }
            Err(e)=>return Err(e),
        };
        if let Some((mut file,id))=current{
            // A checked parent does not alone establish the identity of a
            // leaf. Recheck the named file while still denying ordinary
            // write/delete opens, and remove by the original file handle.
            chain.verify()?;
            let named=open_relative(Some(chain.top()),&name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,
                FILE_OPEN,OPEN_REPARSE,false)?;
            if checked_kind(&named,false)?!=id{return Err(refused());}
            drop(named);
            if let Some(wanted)=content{
                before_write(id)?;
                #[cfg(test)]
                crate::checkpoints::pause_undo_write("job251-undo-journal");
                // The previous comparison and this write use the same held
                // file. Seek to offset zero; truncating first would expose
                // arbitrary missing bytes, so cut only AFTER writing.
                let write=(||->io::Result<()>{
                    file.seek(SeekFrom::Start(0))?;
                    #[cfg(test)]
                    {
                        let half=(wanted.len()+1)/2;
                        file.write_all(&wanted[..half])?;
                        crate::checkpoints::pause_undo_write("job251-undo-mid-write");
                        file.write_all(&wanted[half..])?;
                    }
                    #[cfg(not(test))]
                    file.write_all(wanted)?;
                    file.set_len(wanted.len() as u64)?;
                    file.sync_all()?;
                    Ok(())
                })();
                if write.is_err(){return Err(undo_uncertain());}
                // The source handle is still held. The directory name
                // must identify the same object before confirming.
                let named=open_relative(Some(chain.top()),&name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,
                    FILE_OPEN,OPEN_REPARSE,false);
                return match named.and_then(|named|checked_kind(&named,false)){
                    Ok(found) if found==id=>Ok(()),
                    _=>Err(undo_uncertain()),
                };
            }
            #[cfg(test)]
            BEFORE_UNDO_DELETE.with(|slot|if let Some(f)=slot.borrow_mut().take(){f();});
            let delete:u8=1;
            os(unsafe{SetFileInformationByHandle(handle(&file),FILE_DISPOSITION_INFO,(&delete as *const u8).cast(),1)})?;
            drop(file);
            // An unconfirmed postcondition is not a refused deletion.
            // Preserve the turn claim rather than write a false receipt.
            return match open_relative(Some(chain.top()),&name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,
                FILE_OPEN,OPEN_REPARSE,false){
                Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
                _=>Err(undo_uncertain()),
            };
        }
        let Some(content)=content else{return Ok(());};
        let temp=OsString::from(format!(".locust-undo-{}.part",crate::native::uuid_v4()?));
        chain.check_leaf(&temp)?;
        chain.verify()?;
        // Unlike profile files, ordinary workspace files inherit the
        // folder's permissions. No private-data ACL is imposed on them.
        let file=open_relative(Some(chain.top()),&temp,READ_ATTR|READ_CONTROL|WRITE_DATA|APPEND_DATA|DELETE,
            SHARE_READ,FILE_CREATE,NON_DIRECTORY|OPEN_REPARSE,false)?;
        let id=checked_kind(&file,false)?;
        if id.volume!=chain.held[0].1.volume{return Err(refused());}
        let mut staged=Held{file,chain:Some(chain),protected:vec![],id:Some(id),temporary:Some(temp),published:std::sync::atomic::AtomicBool::new(false)};
        let result=staged.write_all(content).and_then(|()|staged.sync_all()).and_then(|()|{
            #[cfg(test)]
            BEFORE_UNDO_PUBLISH.with(|slot|if let Some(f)=slot.borrow_mut().take(){f();});
            publish(&staged,&name,false)
        });
        if result.is_err(){
            if staged.published.load(std::sync::atomic::Ordering::Acquire){return Err(undo_uncertain());}
            cleanup(&staged);
        }
        result
    }
}

pub(crate) fn open_lock(store:&Store,dir:&Path,name:&str)->io::Result<Held>{
    if !valid_leaf(OsStr::new(name)){return Err(refused());}
    let (ids,reserved,protected)=protected(store,dir)?;
    let chain=walk(dir,true,&ids,&reserved)?;
    chain.check_leaf(OsStr::new(name))?;
    let open=||open_relative(Some(chain.top()),OsStr::new(name),READ_ATTR|READ_DATA|WRITE_DATA,SHARE_READ|SHARE_WRITE,FILE_OPEN,OPEN_REPARSE,false);
    let file=match open(){
        Ok(file)=>file,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{
            chain.verify()?;
            match open_relative(Some(chain.top()),OsStr::new(name),READ_ATTR|READ_DATA|WRITE_DATA,SHARE_READ|SHARE_WRITE,FILE_CREATE,NON_DIRECTORY|OPEN_REPARSE,true){
                Ok(file)=>file,Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>open()?,Err(e)=>return Err(e),
            }
        }
        Err(e)=>return Err(e),
    };
    let id=checked_kind(&file,false)?;
    if id.volume!=chain.held[0].1.volume{return Err(refused());}
    Ok(Held{file,chain:Some(chain),protected,id:Some(id),temporary:None,published:std::sync::atomic::AtomicBool::new(false)})
}

pub(crate) fn check_open(store:&Store,file:&File)->io::Result<()>{
    let measured=checked_kind(file,false)?;
    let path=final_name(file)?;
    let dir=path.parent().ok_or_else(refused)?;
    let leaf=path.file_name().filter(|s|valid_leaf(s)).ok_or_else(refused)?;
    let (ids,reserved,_kept)=protected(store,dir)?;
    let chain=walk(dir,false,&ids,&reserved)?;
    chain.check_leaf(leaf)?;
    // READ_ATTRIBUTES only does not conflict with a file's access sharing.
    let named=open_relative(Some(chain.top()),leaf,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,FILE_OPEN,OPEN_REPARSE,false)?;
    if checked_kind(&named,false)?!=measured{return Err(refused());}
    Ok(())
}

pub(crate) fn publish(held:&Held,name:&OsStr,replace:bool)->io::Result<()>{
    if !valid_leaf(name){return Err(refused());}
    let chain=held.verify()?;
    chain.check_leaf(name)?;
    let name_bytes=wide(name);
    // Verify existing target before the handle-relative move; never open a reparse
    // or multiply linked target under a write grant. Races after validation rely
    // on replacement of this single directory entry, not opening its referent.
    let check_target=||->io::Result<Option<Identity>>{
        match open_relative(Some(chain.top()),name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,FILE_OPEN,OPEN_REPARSE,false){
            Ok(current)=>{
                let id=checked_kind(&current,false)?;
                if !replace{return Err(io::ErrorKind::AlreadyExists.into());}
                Ok(Some(id))
            }
            Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),
            Err(e)=>Err(e),
        }
    };
    let before=check_target()?;
    #[cfg(test)]
    BEFORE_PUBLISH.with(|v|if let Some(f)=v.borrow_mut().take(){f();});
    // FILE_RENAME_INFORMATION: aligned flexible buffer, non-null held destination
    // parent and a single relative name; source is the handle that was written.
    // The native call, not SetFileInformationByHandle: on Windows Server 2025 that
    // one answered ERROR_INVALID_PARAMETER to every move with a destination handle.
    let offset=std::mem::offset_of!(RenameInfo,name);
    let total=(offset+name_bytes.len()*2).max(size_of::<RenameInfo>());
    let mut buffer=vec![0usize;total.div_ceil(size_of::<usize>())];
    let info=buffer.as_mut_ptr().cast::<RenameInfo>();
    unsafe{
        (*info).replace=u32::from(replace);(*info).root=handle(chain.top());(*info).bytes=(name_bytes.len()*2) as u32;
        ptr::copy_nonoverlapping(name_bytes.as_ptr(),buffer.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),name_bytes.len());
    }
    let source=held.temporary.as_deref().ok_or_else(refused)?;
    retry_publish(||{
        held.verify()?;
        chain.check_leaf(name)?;
        // The same written source must still occupy its original name.
        // If the outcome was uncertain, never infer permission to repeat.
        let named=open_relative(Some(chain.top()),source,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,FILE_OPEN,OPEN_REPARSE,false)?;
        if Some(checked_kind(&named,false)?)!=held.id{return Err(refused());}
        if !same_target(before,check_target()?){return Err(refused());}
        Ok(())
    },||{
        let mut status=IoStatus{status:0,information:0};
        // SAFETY: the buffer, the source and the destination parent live across this synchronous call.
        let answer=unsafe{NtSetInformationFile(handle(&held.file),&mut status,buffer.as_ptr().cast(),total as u32,NT_FILE_RENAME_INFORMATION)};
        // Only a reported negative native status enters the retry decision.
        // Nonnegative results proceed once to publication confirmation.
        if answer<0{Err(io::Error::from_raw_os_error(unsafe{RtlNtStatusToDosError(answer)} as i32))}else{Ok(())}
    },|delay|{
        #[cfg(test)]
        BEFORE_RETRY.with(|v|if let Some(f)=v.borrow_mut().take(){f();});
        std::thread::sleep(delay);
    })?;
    held.published.store(true,std::sync::atomic::Ordering::Release);
    // A successful rename is not replayed. All errors in its receipt
    // inspection must now say unknown, never that nothing changed.
    confirm_publication(||{
        #[cfg(test)]
        if let Some(inspect)=AFTER_PUBLISHED.with(|v|v.borrow_mut().take()){inspect()?;}
        held.verify()?;
        let named=open_relative(Some(chain.top()),name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,FILE_OPEN,OPEN_REPARSE,false)?;
        Ok(Some(checked_kind(&named,false)?)==held.id)
    })
}
pub(crate) fn cleanup(held:&Held){
    if held.published.load(std::sync::atomic::Ordering::Acquire){return;}
    let Ok(chain)=held.verify()else{return;};
    let Some(name)=held.temporary.as_deref()else{return;};
    let Ok(named)=open_relative(Some(chain.top()),name,READ_ATTR,SHARE_READ|SHARE_WRITE|SHARE_DELETE,FILE_OPEN,OPEN_REPARSE,false)else{return;};
    if checked_kind(&named,false).ok()!=held.id{return;}
    drop(named);
    // Only on a known un-published temp. Delete by verified source handle.
    let delete:u8=1;
    let _=unsafe{SetFileInformationByHandle(handle(&held.file),FILE_DISPOSITION_INFO,(&delete as *const u8).cast(),1)};
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use std::{fs,os::windows::fs::OpenOptionsExt,sync::atomic::{AtomicU64,Ordering}};
    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self{
            let root=PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").expect("isolated runner"));
            let path=root.join(format!("windows-rename-retry-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn store(&self)->Store{Store::with_codex(self.0.join("native"),self.0.join("electron"),vec![]).unwrap()}
    }
    impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test]
    fn job249_windows_actual_save_retries_the_same_complete_file_after_sharing_refusal(){
        let f=Fixture::new();let store=f.store();
        let old=serde_json::json!({"fixture":"previous"});
        let new=serde_json::json!({"fixture":"next"});
        store.save_json("index.json",&old).unwrap();
        let path=store.root().join("index.json");
        let before=fs::read(&path).unwrap();
        let held=fs::OpenOptions::new().read(true).share_mode(SHARE_READ|SHARE_WRITE).open(&path).unwrap();
        let retries=std::rc::Rc::new(std::cell::Cell::new(0));
        let seen=retries.clone();let dir=store.root().to_owned();let expected=new.clone();
        before_retry_for_test(move||{
            assert_eq!(fs::read(&path).unwrap(),before);
            let entries=fs::read_dir(&dir).unwrap().map(|e|e.unwrap().path()).collect::<Vec<_>>();
            assert_eq!(entries.len(),2);
            let temporary=entries.iter().find(|p|p.as_path()!=path.as_path()).unwrap();
            // The publisher still holds the ordinary source handle; reading
            // it via an attribute-only open cannot supply the bytes here.
            // Its size must already be the completed content, not zero.
            assert_eq!(fs::metadata(temporary).unwrap().len(),expected.to_string().len() as u64);
            seen.set(seen.get()+1);
            drop(held);
        });
        store.save_json("index.json",&new).unwrap();
        assert_eq!(retries.get(),1);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(store.root().join("index.json")).unwrap()).unwrap(),new);
        assert_eq!(fs::read_dir(store.root()).unwrap().count(),1);
    }
    #[test]
    fn job249_windows_busy_save_refuses_a_different_target_on_the_next_attempt(){
        let f=Fixture::new();let store=f.store();
        let old=serde_json::json!({"fixture":"previous"});
        store.save_json("index.json",&old).unwrap();
        let path=store.root().join("index.json");
        let kept=store.root().join("kept.json");
        let held=fs::OpenOptions::new().read(true).share_mode(SHARE_READ|SHARE_WRITE).open(&path).unwrap();
        let seen=std::rc::Rc::new(std::cell::Cell::new(false));let ran=seen.clone();
        let target=path.clone();let saved=kept.clone();
        before_retry_for_test(move||{
            drop(held);
            fs::rename(&target,&saved).unwrap();
            fs::write(&target,b"new target").unwrap();
            ran.set(true);
        });
        assert!(store.save_json("index.json",&serde_json::json!({"fixture":"not published"})).is_err());
        assert!(seen.get());
        assert_eq!(fs::read(path).unwrap(),b"new target");
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(kept).unwrap()).unwrap(),old);
        assert_eq!(fs::read_dir(store.root()).unwrap().count(),2);
    }
}

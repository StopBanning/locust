//! A private local byte pipe for one registered caller. One instance remains
//! owned until Drop, including between connections; no public network port.
//! Every overlapped operation is drained before its buffers or event die.
use std::{
    ffi::{OsStr, c_void}, fs::File, io, os::windows::{
        ffi::OsStrExt, io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    }, path::{Path, PathBuf}, ptr, sync::Arc, time::{Duration, Instant},
};

type Handle = *mut c_void;
const INVALID: Handle = -1isize as Handle;
const INFINITE: u32 = u32::MAX;
const PIPE_PREFIX: &str = r"\\.\pipe\locust-permission-";
const ACCESS: u32 = 0x0012_0083; // SYNCHRONIZE | READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_READ_DATA | FILE_WRITE_DATA
const CLAIMED_PIPE: u32 = 0x0008_0000; // FILE_FLAG_FIRST_PIPE_INSTANCE
const OVERLAPPED: u32 = 0x4000_0000;
const REMOTE_REJECT: u32 = 8; // PIPE_REJECT_REMOTE_CLIENTS, byte/read-byte/wait
const IDENTIFICATION: u32 = 0x0011_0000; // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION
const ERROR_PENDING: i32 = 997;
const ERROR_CONNECTED: i32 = 535;
const ERROR_BUSY: i32 = 231;

#[repr(C)]
struct Security { length: u32, descriptor: *mut c_void, inherit: i32 }
#[repr(C)]
struct Overlap { internal: usize, high: usize, offset: u32, offset_high: u32, event: Handle }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(name: *const u16, open_mode: u32, pipe_mode: u32, instances: u32,
        out_size: u32, in_size: u32, timeout: u32, security: *mut Security) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlap: *mut Overlap) -> i32;
    fn DisconnectNamedPipe(pipe: Handle) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *mut Security,
        disposition: u32, flags: u32, template: Handle) -> Handle;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn CreateEventW(security: *mut Security, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn WaitForSingleObject(event: Handle, timeout: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, timeout: u32) -> u32;
    fn ReadFile(file: Handle, buffer: *mut c_void, size: u32, read: *mut u32, overlap: *mut Overlap) -> i32;
    fn WriteFile(file: Handle, buffer: *const c_void, size: u32, written: *mut u32, overlap: *mut Overlap) -> i32;
    fn GetOverlappedResult(file: Handle, overlap: *mut Overlap, transferred: *mut u32, wait: i32) -> i32;
    fn CancelIoEx(file: Handle, overlap: *mut Overlap) -> i32;
    fn PeekNamedPipe(pipe: Handle, buffer: *mut c_void, size: u32, read: *mut u32,
        available: *mut u32, left: *mut u32) -> i32;
    fn CreateDirectoryW(name: *const u16, security: *mut Security) -> i32;
}

fn wide(value: &OsStr) -> Vec<u16> { value.encode_wide().chain(Some(0)).collect() }
fn owned(raw: Handle) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID { return Err(io::Error::last_os_error()); }
    // SAFETY: fresh successful Win32 handle, non-inheritable, transferred once.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) })
}
fn shared(h: &OwnedHandle) -> Handle { h.as_raw_handle().cast() }
fn cancelled() -> io::Error { io::Error::new(io::ErrorKind::Interrupted, "Permission pipe was closed.") }
fn timed_out() -> io::Error { io::Error::new(io::ErrorKind::TimedOut, "Permission pipe did not answer in time.") }
fn millis(remaining: Duration) -> u32 {
    remaining.as_millis().saturating_add(1).min(u128::from(INFINITE - 1)) as u32
}

/// The pipe name is local and generated with OS entropy. A caller cannot
/// give the helper a UNC address or an arbitrary IPC destination.
pub(super) fn name() -> io::Result<String> {
    let mut bytes = [0; 24];
    crate::secure_random::fill(&mut bytes)?;
    Ok(format!("{PIPE_PREFIX}{}", hex(&bytes)))
}
pub(super) fn token() -> io::Result<String> {
    let mut bytes = [0; 32];
    crate::secure_random::fill(&mut bytes)?;
    Ok(hex(&bytes))
}
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn valid_name(name: &str) -> bool {
    name.strip_prefix(PIPE_PREFIX).is_some_and(|tail| tail.len() == 48 && tail.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))
}

#[derive(Clone)]
pub(super) struct Stop(Arc<OwnedHandle>);
impl Stop {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self(Arc::new(owned(unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) })?)))
    }
    pub(super) fn signal(&self) { unsafe { SetEvent(shared(&self.0)); } }
    pub(super) fn stopped(&self) -> bool { unsafe { WaitForSingleObject(shared(&self.0), 0) != 258 } }
}

#[cfg(test)]
thread_local! {
    static PENDING_IO: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

pub(super) struct Pipe(OwnedHandle);
impl Pipe {
    pub(super) fn listen(name: &str) -> io::Result<Self> {
        if !valid_name(name) { return Err(io::Error::other("Invalid permission pipe name.")); }
        // Protected owner SID DACL with explicitly limited client access. One
        // instance, no remote clients, no connection before the host creates it.
        let descriptor = crate::store_windows::permission_pipe_descriptor()?;
        let mut security = Security { length: size_of::<Security>() as u32, descriptor: descriptor.as_ptr(), inherit: 0 };
        let name = wide(OsStr::new(name));
        Ok(Self(owned(unsafe {
            CreateNamedPipeW(name.as_ptr(), 3 | OVERLAPPED | CLAIMED_PIPE, REMOTE_REJECT, 1,
                65536, 65536, 0, &mut security)
        })?))
    }

    pub(super) fn connect(name: &str, deadline: Instant) -> io::Result<Self> {
        if !valid_name(name) { return Err(io::Error::other("Invalid permission pipe name.")); }
        let name = wide(OsStr::new(name));
        loop {
            if Instant::now() >= deadline { return Err(timed_out()); }
            // Exact rights: no FILE_CREATE_PIPE_INSTANCE, no impersonation of
            // this client. Connect retries are before any request is written.
            let handle = unsafe { CreateFileW(name.as_ptr(), ACCESS, 0, ptr::null_mut(), 3,
                OVERLAPPED | IDENTIFICATION, ptr::null_mut()) };
            match owned(handle) {
                Ok(handle) => return Ok(Self(handle)),
                Err(error) if error.raw_os_error() == Some(ERROR_BUSY) => {
                    let remaining = deadline.checked_duration_since(Instant::now()).filter(|time| !time.is_zero()).ok_or_else(timed_out)?;
                    if unsafe { WaitNamedPipeW(name.as_ptr(), millis(remaining)) } == 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Closure and its buffer remain in scope until a pending call has
    /// completed or CancelIoEx + GetOverlappedResult has drained it.
    fn operation(&self, stop: &Stop, deadline: Option<Instant>, connected: bool,
        start: impl FnOnce(Handle, *mut Overlap) -> i32) -> io::Result<u32> {
        if stop.stopped() { return Err(cancelled()); }
        if deadline.is_some_and(|end| Instant::now() >= end) { return Err(timed_out()); }
        let event = owned(unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) })?;
        let mut overlap = Overlap { internal: 0, high: 0, offset: 0, offset_high: 0, event: shared(&event) };
        let handle = shared(&self.0);
        let waiting = if start(handle, &mut overlap) != 0 { false } else {
            let error = io::Error::last_os_error();
            if connected && error.raw_os_error() == Some(ERROR_CONNECTED) { return Ok(0); }
            if error.raw_os_error() != Some(ERROR_PENDING) { return Err(error); }
            true
        };
        let mut transferred = 0;
        if waiting {
            #[cfg(test)]
            PENDING_IO.with(|hook| if let Some(tell) = hook.borrow_mut().take() { tell(); });
            let handles = [shared(&event), shared(&stop.0)];
            let timeout = deadline.map_or(INFINITE, |end| end.checked_duration_since(Instant::now()).map_or(0, millis));
            let event = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
            if event != 0 {
                // Even ERROR_NOT_FOUND from CancelIoEx can mean it completed
                // concurrently. Always drain before letting the stack go.
                let failure = match event { 1 => cancelled(), 258 => timed_out(), _ => io::Error::last_os_error() };
                unsafe {
                    CancelIoEx(handle, &mut overlap);
                    GetOverlappedResult(handle, &mut overlap, &mut transferred, 1);
                }
                return Err(failure);
            }
        }
        if unsafe { GetOverlappedResult(handle, &mut overlap, &mut transferred, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(transferred)
    }
    pub(super) fn accept(&self, stop: &Stop) -> io::Result<()> {
        self.operation(stop, None, true, |h, o| unsafe { ConnectNamedPipe(h, o) }).map(|_| ())
    }

    pub(super) fn disconnect(&self) { unsafe { DisconnectNamedPipe(shared(&self.0)); } }
    pub(super) fn peer_closed(&self) -> bool {
        unsafe { PeekNamedPipe(shared(&self.0), ptr::null_mut(), 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) == 0 }
    }
    pub(super) fn read_frame(&self, stop: &Stop, deadline: Instant, max: usize) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        loop {
            let mut chunk = [0u8; 4096];
            let n = self.operation(stop, Some(deadline), false, |h, o| unsafe {
                ReadFile(h, chunk.as_mut_ptr().cast(), chunk.len() as u32, ptr::null_mut(), o)
            })? as usize;
            if n == 0 { return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Permission pipe closed.")); }
            if bytes.len().saturating_add(n) > max { return Err(io::Error::other("Permission request was too large.")); }
            bytes.extend_from_slice(&chunk[..n]);
            if let Some(at) = chunk[..n].iter().position(|b| *b == b'\n') {
                if at + 1 != n { return Err(io::Error::other("Permission pipe carried more than one request.")); }
                return Ok(bytes);
            }
        }
    }
    pub(super) fn write_frame(&self, stop: &Stop, deadline: Instant, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let size = bytes.len().min(65536);
            let n = self.operation(stop, Some(deadline), false, |h,o| unsafe {
                WriteFile(h, bytes.as_ptr().cast(), size as u32, ptr::null_mut(), o)
            })? as usize;
            if n == 0 { return Err(io::Error::new(io::ErrorKind::WriteZero, "Permission pipe closed.")); }
            bytes = &bytes[n..];
        }
        Ok(())
    }
}

/// An exclusive, protected directory for the one-run MCP configuration.
/// Its children inherit only the current owner's (and system/admin's) ACEs.
pub(super) struct Config { dir: PathBuf, path: PathBuf }
impl Config {
    pub(super) fn new(base: &Path, name: &str, body: &[u8]) -> io::Result<Self> {
        if !valid_name(name) { return Err(io::Error::other("Invalid permission pipe name.")); }
        let tail = name.strip_prefix(PIPE_PREFIX).unwrap();
        let dir = base.canonicalize()?.join(format!("locust-permission-{tail}"));
        let descriptor = crate::store_windows::permission_directory_descriptor()?;
        let mut security = Security { length: size_of::<Security>() as u32, descriptor: descriptor.as_ptr(), inherit: 0 };
        let wide_dir = wide(dir.as_os_str());
        if unsafe { CreateDirectoryW(wide_dir.as_ptr(), &mut security) } == 0 { return Err(io::Error::last_os_error()); }
        let config = Self { path: dir.join("mcp.json"), dir };
        use std::io::Write;
        let mut file = File::options().write(true).create_new(true).open(&config.path)?;
        file.write_all(body)?;
        file.sync_all()?;
        Ok(config)
    }
    pub(super) fn path(&self) -> &Path { &self.path }
}
impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct Acl { revision: u8, reserved: u8, size: u16, ace_count: u16, reserved2: u16 }
    #[repr(C)]
    struct Ace { kind:u8, flags:u8, size:u16, mask:u32, sid:u32 }
    #[link(name="advapi32")]
    unsafe extern "system" {
        fn GetSecurityInfo(handle: Handle, object_type:i32, information:u32, owner:*mut *mut c_void,
            group:*mut *mut c_void,dacl:*mut *mut Acl,sacl:*mut *mut Acl,descriptor:*mut *mut c_void)->u32;
        fn GetSecurityDescriptorControl(descriptor:*const c_void,control:*mut u16,revision:*mut u32)->i32;
        fn GetAce(acl:*const Acl,index:u32,ace:*mut *mut c_void)->i32;
        fn EqualSid(a:*const c_void,b:*const c_void)->i32;
        fn IsWellKnownSid(sid:*const c_void,kind:i32)->i32;
    }
    #[link(name="kernel32")]
    unsafe extern "system" { fn LocalFree(memory:*mut c_void)->*mut c_void; }
    struct Descriptor(*mut c_void);
    impl Drop for Descriptor {
        fn drop(&mut self){unsafe{LocalFree(self.0);}}
    }

    #[test]
    fn job250_windows_permission_pipe_and_config_have_private_os_security_descriptors() {
        let name = name().unwrap();
        let pipe = Pipe::listen(&name).unwrap();
        let mut owner = ptr::null_mut();
        let mut acl: *mut Acl = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        // Named pipes are file-system kernel objects, queried by their real handle.
        let result = unsafe { GetSecurityInfo(pipe.0.as_raw_handle(),1,1|4,&mut owner,ptr::null_mut(),
            &mut acl,ptr::null_mut(),&mut descriptor) };
        assert_eq!(result,0,"Windows pipe security descriptor could not be read");
        let _descriptor = Descriptor(descriptor);
        assert!(!owner.is_null()&&!acl.is_null());
        let mut control=0;
        let mut version=0;
        assert_ne!(unsafe{GetSecurityDescriptorControl(descriptor,&mut control,&mut version)},0);
        assert_ne!(control&0x1000,0,"a pipe's ACL must not inherit a public allow");
        let mut restricted_owner=false;
        for i in 0..unsafe{(*acl).ace_count} {
            let mut address=ptr::null_mut();
            assert_ne!(unsafe{GetAce(acl,u32::from(i),&mut address)},0);
            let ace=unsafe{&*address.cast::<Ace>()};
            assert_eq!(ace.kind,0);
            assert!(usize::from(ace.size)>=size_of::<Ace>());
            let sid=ptr::addr_of!(ace.sid).cast::<c_void>();
            let own=unsafe{EqualSid(sid,owner)}!=0;
            let system=unsafe{IsWellKnownSid(sid,22)}!=0;
            let admin=unsafe{IsWellKnownSid(sid,26)}!=0;
            assert!(own||system||admin,"unexpected principal can open the permission pipe");
            if own && ace.mask==ACCESS {restricted_owner=true;}
            if own&&!system&&!admin { assert_eq!(ace.mask&4,0,"client may create another pipe instance"); }
        }
        assert!(restricted_owner,"no exact client ACE");
        let root=std::env::temp_dir().join(format!("locust-permission-security-{}", name.strip_prefix(PIPE_PREFIX).unwrap()));
        std::fs::create_dir(&root).unwrap();
        crate::store_windows_tests::broad_fixture_parent(&root);
        let config=Config::new(&root,&name,b"{}").unwrap();
        crate::store_windows_tests::private_acl(config.path().parent().unwrap());
        crate::store_windows_tests::private_acl(config.path());
        drop(config);
        std::fs::remove_dir(root).unwrap();
    }

    // The runner's own account is an administrator, whom the pipe lets in whatever its list says about its owner. An
    // ordinary person is not: ask as the same account without that group.
    #[test]
    fn a_person_who_is_no_administrator_can_open_their_own_pipe() {
        #[link(name="advapi32")]
        unsafe extern "system" {
            fn OpenProcessToken(process:Handle,access:u32,token:*mut Handle)->i32;
            fn CreateRestrictedToken(token:Handle,flags:u32,disabled:u32,sids:*const c_void,removed:u32,
                privileges:*const c_void,restricted:u32,limits:*const c_void,answer:*mut Handle)->i32;
            fn ImpersonateLoggedOnUser(token:Handle)->i32;
            fn RevertToSelf()->i32;
        }
        #[link(name="kernel32")]
        unsafe extern "system" { fn GetCurrentProcess()->Handle; }
        const DUPLICATE_AND_QUERY:u32=0x000b;
        const LUA_TOKEN:u32=4;
        let endpoint=name().unwrap();
        let pipe=Pipe::listen(&endpoint).unwrap();
        let mut own=ptr::null_mut();
        assert_ne!(unsafe{OpenProcessToken(GetCurrentProcess(),DUPLICATE_AND_QUERY,&mut own)},0);
        let own=owned(own).unwrap();
        let mut plain=ptr::null_mut();
        assert_ne!(unsafe{CreateRestrictedToken(shared(&own),LUA_TOKEN,0,ptr::null(),0,ptr::null(),0,ptr::null(),&mut plain)},0);
        let plain=owned(plain).unwrap();
        assert_ne!(unsafe{ImpersonateLoggedOnUser(shared(&plain))},0,"{}",io::Error::last_os_error());
        let opened=Pipe::connect(&endpoint,Instant::now()+Duration::from_secs(5)).map(|_|());
        assert_ne!(unsafe{RevertToSelf()},0);
        assert!(opened.is_ok(),"{opened:?}");
        drop(pipe);
    }

    #[test]
    fn job250_windows_permission_pending_accept_is_cancelled_and_a_frame_read_is_bounded() {
        let endpoint=name().unwrap();
        let pipe=Pipe::listen(&endpoint).unwrap();
        let stop=Stop::new().unwrap();
        let cancel=stop.clone();
        let (pending, arrived)=std::sync::mpsc::sync_channel(1);
        let task=std::thread::spawn(move||{
            PENDING_IO.with(|hook| *hook.borrow_mut()=Some(Box::new(move||pending.send(()).unwrap())));
            pipe.accept(&stop)
        });
        arrived.recv_timeout(Duration::from_secs(5)).unwrap();
        cancel.signal();
        assert!(task.join().unwrap().is_err());

        let endpoint=name().unwrap();
        let pipe=Pipe::listen(&endpoint).unwrap();
        let stop=Stop::new().unwrap();
        let host=std::thread::spawn(move||{
            pipe.accept(&stop).unwrap();
            let result=pipe.read_frame(&stop,Instant::now()+Duration::from_secs(5),4);
            assert!(result.is_err());
        });
        let client=Pipe::connect(&endpoint,Instant::now()+Duration::from_secs(5)).unwrap();
        client.write_frame(&Stop::new().unwrap(),Instant::now()+Duration::from_secs(5),b"12345\n").unwrap();
        host.join().unwrap();
    }
}

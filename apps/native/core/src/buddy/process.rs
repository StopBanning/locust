//! Two small questions about a process id: is it still running, and who is its parent.

/// Whether `pid` is a running process. A process we may not signal still counts as running.
#[cfg(unix)]
pub fn alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks that the process exists; nothing is sent and no memory is touched.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Elsewhere the buddy cannot ask, so a session is never dropped for its process: it falls away by its other signs.
#[cfg(not(unix))]
pub fn alive(pid: i32) -> bool {
    pid > 0
}

/// The parent of `pid`; `None` for pid 1 and below, on error, and where it is not supported.
#[cfg(target_os = "macos")]
pub fn parent(pid: i32) -> Option<i32> {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    if pid <= 1 {
        return None;
    }
    // SAFETY: `info` is a zeroed plain-data struct of exactly the size we pass; the call writes at most that many bytes.
    let (written, info) = unsafe {
        let mut info: libc::proc_bsdinfo = zeroed();
        let written = libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut c_void, size_of::<libc::proc_bsdinfo>() as i32);
        (written, info)
    };
    if written != size_of::<libc::proc_bsdinfo>() as i32 {
        return None;
    }
    let ppid = info.pbi_ppid as i32;
    (ppid > 0).then_some(ppid)
}

#[cfg(not(target_os = "macos"))]
pub fn parent(_pid: i32) -> Option<i32> {
    None
}

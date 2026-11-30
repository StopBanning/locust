//! Finding the app that owns a Claude Code session, and bringing it forward. A session's pid is `claude`, which runs
//! inside a terminal or inside the Claude app's Code tab; the app to bring forward is the first ordinary application
//! up that process chain. Everything but the last two functions is plain logic that tests drive with closures.

/// How many parents the walk climbs before it gives up.
const MAX_PARENTS: usize = 12;

/// The first pid at or above `pid` (at most [`MAX_PARENTS`] parents up) for which `is_app` is true.
pub fn owner_app(pid: i32, parent: &dyn Fn(i32) -> Option<i32>, is_app: &dyn Fn(i32) -> bool) -> Option<i32> {
    let mut at = pid;
    for _ in 0..=MAX_PARENTS {
        if is_app(at) {
            return Some(at);
        }
        match parent(at) {
            Some(up) if up != at => at = up,
            _ => return None,
        }
    }
    None
}

/// [`owner_app`] with the real process table and the real list of running applications.
pub fn owner_of(pid: i32) -> Option<i32> {
    owner_app(pid, &locust_core::buddy::process::parent, &is_app)
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// `NSApplicationActivationPolicyRegular`: an ordinary app with a Dock icon and windows. A helper, an inner
    /// bundle or a background agent is not one, so the walk goes on to the app that holds them.
    const POLICY_REGULAR: isize = 0;
    /// `NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps`.
    const ACTIVATE: usize = 1 | 2;

    fn running(pid: i32) -> Option<Retained<AnyObject>> {
        if pid <= 0 {
            return None;
        }
        // SAFETY: a class method taking a pid and returning an NSRunningApplication or nil; `Option<Retained<_>>`
        // takes the nil.
        unsafe { msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid] }
    }

    pub fn is_app(pid: i32) -> bool {
        let Some(app) = running(pid) else { return false };
        // SAFETY: `activationPolicy` is an NSInteger property of NSRunningApplication.
        let policy: isize = unsafe { msg_send![&*app, activationPolicy] };
        policy == POLICY_REGULAR
    }

    pub fn bring_forward(pid: i32) -> bool {
        let Some(app) = running(pid) else { return false };
        // SAFETY: `activateWithOptions:` takes an NSUInteger option set and answers whether it was asked to activate.
        unsafe { msg_send![&*app, activateWithOptions: ACTIVATE] }
    }

    pub fn front_app() -> Option<i32> {
        // SAFETY: `sharedWorkspace` and `frontmostApplication` are plain getters; the latter may be nil.
        let workspace: Retained<AnyObject> = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        let front: Option<Retained<AnyObject>> = unsafe { msg_send![&*workspace, frontmostApplication] };
        let front = front?;
        // SAFETY: `processIdentifier` is a pid_t property of NSRunningApplication.
        let pid: i32 = unsafe { msg_send![&*front, processIdentifier] };
        (pid > 0).then_some(pid)
    }
}

/// Whether `pid` is an ordinary application (not a helper or an inner bundle).
#[cfg(target_os = "macos")]
pub fn is_app(pid: i32) -> bool {
    mac::is_app(pid)
}

/// Brings the application with `pid` forward; false when there is no such application.
#[cfg(target_os = "macos")]
pub fn bring_forward(pid: i32) -> bool {
    mac::bring_forward(pid)
}

/// The pid of the frontmost application.
#[cfg(target_os = "macos")]
pub fn front_app() -> Option<i32> {
    mac::front_app()
}

#[cfg(not(target_os = "macos"))]
pub fn is_app(_pid: i32) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn bring_forward(_pid: i32) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn front_app() -> Option<i32> {
    None
}

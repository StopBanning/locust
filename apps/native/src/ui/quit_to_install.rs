//! Restart and install, through the window's ordinary quit. An installer can only be started once the ledger is safely on
//! disk, so Electron holds it for its shutdown handler (`quitFinaliser`, main/index.ts:9611-9616): the app quits as it
//! always does, waits for its turns' endings to be written, and only then does the install, last of all
//! (main/index.ts:11590-11598).
use super::*;
use std::sync::Mutex;

type Finaliser = Box<dyn FnOnce() + Send>;

/// What the quit does last, when something asked for the quit in order to do it (`quitFinaliser`).
pub(super) struct LastStep(Mutex<Option<Finaliser>>);

/// This process's own, held by the update service (settings_panel.rs) and run by `main` once the window has gone.
pub(super) static LAST_STEP: LastStep = LastStep::new();

impl LastStep {
    const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub(super) fn hold(&self, then: Option<Finaliser>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = then;
    }

    /// The end of the quit: waits for the turns' endings, then does what was held, once. A quit that could not write them
    /// says why and does nothing more (main/index.ts:11610-11613).
    pub(super) fn end(&self, wait: impl FnOnce(), failed: impl FnOnce() -> Option<String>) -> Result<(), String> {
        wait();
        if let Some(why) = failed() {
            self.hold(None);
            return Err(why);
        }
        let held = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(finalise) = held {
            finalise();
        }
        Ok(())
    }
}

/// A failed final flush still exits the app without running the installer.
/// Preserve that failed intent for the next launch, including the earlier
/// on_quit receipt failure that can exit before main reaches LastStep::end.
pub(super) fn record_failed_quit() {
    #[cfg(any(target_os="macos",target_os="linux"))]
    if LAST_STEP.0.lock().unwrap_or_else(|e|e.into_inner()).is_some() {
        if locust_core::update_exchange::note_abandoned_install().is_err() {
            eprintln!("{}",locust_core::update_exchange::INTERRUPTED);
        }
    }
}

/// A press of Restart and install, in the banner or in Settings: `install` asks the service, and when the service agreed,
/// the app quits as from Quit (`app.quit()`, main/index.ts:9615). A quit under way is not asked about again
/// (quit_guard_dialog.rs `request_close`).
pub(super) fn press(s: &mut State, _tx: &mut Tx, install: fn(&mut State)) {
    install(s);
}

/// Only the worker's accepted answer requests the ordinary app quit.
pub(super) fn accepted(s:&mut State,tx:&mut Tx){
    s.quit_guard.quit_requested=true;
    tx.quit();
}

/// The app did not quit (a later frame after the OS cancelled or ignored
/// its request). Withdraw the held install rather than silently using it
/// for some future ordinary quit.
pub(super) fn cancelled(s:&mut State){
    LAST_STEP.hold(None);
    if let Some(service)=&s.settings_panel.update_service {service.cancel_install();}
    s.settings_panel.update_installing=false;
    s.quit_guard.quit_requested=false;
}

#[cfg(test)]
#[path = "quit_to_install_tests.rs"]
mod tests;

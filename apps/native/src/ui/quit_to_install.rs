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
            return Err(why);
        }
        let held = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(finalise) = held {
            finalise();
        }
        Ok(())
    }
}

/// A press of Restart and install, in the banner or in Settings: `install` asks the service, and when the service agreed,
/// the app quits as from Quit (`app.quit()`, main/index.ts:9615). A quit under way is not asked about again
/// (quit_guard_dialog.rs `request_close`).
pub(super) fn press(s: &mut State, tx: &mut Tx, install: fn(&mut State)) {
    let already = s.settings_panel.update_installing;
    install(s);
    if s.settings_panel.update_installing && !already {
        s.quit_guard.quit_requested = true;
        tx.quit();
    }
}

#[cfg(test)]
#[path = "quit_to_install_tests.rs"]
mod tests;

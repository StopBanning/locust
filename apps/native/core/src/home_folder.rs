//! The person's home folder, as Node's `homedir()` finds it for Electron: `USERPROFILE` on Windows, where `HOME` is
//! normally unset, and `HOME` everywhere else. Every place that looks in it asks here
//! (`nothing_else_looks_the_home_folder_up`): asked for `HOME` alone, a Windows machine had no home, and no agent's
//! sign-in, skills or settings were found.
use std::ffi::OsString;
use std::path::PathBuf;

/// The home folder, or None on a machine that names none.
pub fn path() -> Option<PathBuf> {
    path_for(cfg!(windows), &|name| std::env::var_os(name))
}

/// The same as text; None when it is not Unicode.
pub fn text() -> Option<String> {
    path()?.into_os_string().into_string().ok()
}

fn path_for(windows: bool, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let named = |name| env(name).filter(|home| !home.is_empty());
    // A Git Bash or MSYS shell sets HOME on Windows, sometimes to a folder of its own: the profile comes first.
    let home = if windows { named("USERPROFILE").or_else(|| named("HOME")) } else { named("HOME") };
    home.map(PathBuf::from)
}

#[cfg(test)]
#[path = "home_folder_tests.rs"]
mod tests;

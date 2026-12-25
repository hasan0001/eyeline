//! What the eye has to know of this computer: its apps, which one is in front, and where its folders are.

use std::path::PathBuf;

#[cfg_attr(target_os = "macos", path = "computer/mac.rs")]
#[cfg_attr(windows, path = "computer/windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "computer/linux.rs")]
mod os;
#[cfg(any(not(any(target_os = "macos", windows)), test))]
pub(crate) mod xdg;

pub use os::{Front, is_elsewhere, is_hidden, open, places, search, usual, watch_front};

pub fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|home| home.is_absolute())
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct App {
    /// Under this name the engine can open it.
    pub name: String,
    /// So `open` calls it while it runs. Empty when that is not known.
    pub program: String,
}

pub fn apps() -> Vec<App> {
    let mut apps = os::apps();
    apps.retain(|app| !app.name.trim().is_empty() && !app.name.to_lowercase().contains("uninstall"));
    apps.sort();
    apps.dedup_by(|a, b| a.name == b.name);
    apps
}

/// The names of all apps, first those of the programs that are open now.
pub fn open_first(apps: &[App], open: &[String]) -> Vec<String> {
    let place = |app: &App| {
        let is_it = |program: &String| !app.program.is_empty() && program.eq_ignore_ascii_case(&app.program);
        open.iter().position(is_it).unwrap_or(open.len())
    };
    let mut apps: Vec<&App> = apps.iter().collect();
    apps.sort_by_key(|app| place(app));
    apps.into_iter().map(|app| app.name.clone()).collect()
}

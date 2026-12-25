//! What the owner decided, kept in `~/.eyeline/settings.json`: whether everything is paused, and whether AIs may
//! act. Edits made by hand while eyeline runs are picked up, except one that would let AIs act: that is only read
//! at a start.

use crate::hub::lock;
use crate::token::{state_file, write_private_file};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Keys this version does not know are ignored, so files from older versions still load.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// While true, no screen is captured and no action runs.
    pub paused: bool,
    /// AIs may use the mouse and keyboard.
    pub allow_input: bool,
}

struct Loaded {
    settings: Arc<Settings>,
    modified: Option<SystemTime>,
}

pub struct Store {
    path: PathBuf,
    loaded: Mutex<Loaded>,
    version: AtomicU64,
}

impl Store {
    pub fn open_default() -> io::Result<Arc<Store>> {
        Store::open(state_file("settings.json")?)
    }

    /// Defaults when the file does not exist. A file that cannot be read is an error, never a
    /// silent return to defaults: that could show a screen the owner paused.
    pub fn open(path: PathBuf) -> io::Result<Arc<Store>> {
        let loaded = read(&path)?;
        Ok(Arc::new(Store { path, loaded: Mutex::new(loaded), version: AtomicU64::new(1) }))
    }

    /// The settings in force. An edited file that no longer parses pauses everything until it is fixed.
    pub fn get(&self) -> Arc<Settings> {
        let mut now = lock(&self.loaded);
        // A file that went away says nothing new. Going back to the defaults would lift a pause.
        if modified(&self.path).is_some_and(|at| Some(at) != now.modified) {
            let mut next = read(&self.path).unwrap_or_else(|e| {
                eprintln!("eyeline: {}: {e}; paused until it is fixed", self.path.display());
                Loaded {
                    settings: Arc::new(Settings { paused: true, ..(*now.settings).clone() }),
                    modified: modified(&self.path),
                }
            });
            // Only the owner's button lets AIs act: a tool that can write files must not do it in a running engine.
            Arc::make_mut(&mut next.settings).allow_input &= now.settings.allow_input;
            if next.settings != now.settings {
                self.version.fetch_add(1, SeqCst);
            }
            *now = next;
        }
        now.settings.clone()
    }

    /// Grows by one with every change, so a reader can tell cheaply that something is new.
    pub fn version(&self) -> u64 {
        self.get();
        self.version.load(SeqCst)
    }

    /// Change the settings and keep them. What takes something away from AIs holds in this run even with an error,
    /// which means that it could not be kept.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> io::Result<Arc<Settings>> {
        self.get();
        let mut now = lock(&self.loaded);
        let mut next = (*now.settings).clone();
        change(&mut next);
        let saved = write_private_file(&self.path, &serde_json::to_string_pretty(&next)?);
        if saved.is_err() {
            next.paused |= now.settings.paused;
            next.allow_input &= now.settings.allow_input;
        }
        *now = Loaded { settings: Arc::new(next), modified: modified(&self.path) };
        self.version.fetch_add(1, SeqCst);
        saved.map(|()| now.settings.clone())
    }
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read(path: &PathBuf) -> io::Result<Loaded> {
    let at = modified(path);
    let settings = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
        Err(e) => return Err(e),
    };
    Ok(Loaded { settings: Arc::new(settings), modified: at })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A settings path in a directory of its own. The test removes the directory.
    pub(crate) fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("eyeline-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn without_a_file_nothing_is_paused() {
        assert!(!Store::open(temp("defaults")).unwrap().get().paused);
    }

    #[test]
    fn a_file_from_an_older_version_still_loads() {
        let path = temp("older");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"blocked_apps": ["WhatsApp"], "input_apps": [], "paused": true}"#).unwrap();
        assert!(Store::open(path.clone()).unwrap().get().paused);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_update_is_kept_and_seen_by_the_next_start() {
        let path = temp("update");
        let store = Store::open(path.clone()).unwrap();
        let before = store.version();
        store.update(|s| s.paused = true).unwrap();
        assert!(store.version() > before);
        assert!(Store::open(path.clone()).unwrap().get().paused);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_pause_holds_while_the_file_is_saved_or_missing() {
        let path = temp("race");
        let writer = Store::open(path.clone()).unwrap();
        writer.update(|s| s.paused = true).unwrap();
        let reader = Store::open(path.clone()).unwrap();
        let saving =
            std::thread::spawn(move || (0..500).for_each(|_| drop(writer.update(|s| s.paused = true).unwrap())));
        while !saving.is_finished() {
            assert!(reader.get().paused);
            assert!(Store::open(path.clone()).unwrap().get().paused, "a start in the middle of a save");
        }
        saving.join().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(reader.get().paused);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_broken_file_stops_a_start_and_pauses_a_running_engine() {
        let path = temp("broken");
        let store = Store::open(path.clone()).unwrap();
        store.update(|s| s.paused = false).unwrap();
        edit(&path, "{ \"paused\": ", 5);
        assert!(Store::open(path.clone()).is_err());
        assert!(store.get().paused);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Some filesystems keep whole seconds only, so the time of each edit is moved on for it to be always seen.
    fn edit(path: &PathBuf, text: &str, seconds: u64) {
        std::fs::write(path, text).unwrap();
        let later = SystemTime::now() + std::time::Duration::from_secs(seconds);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(later).unwrap();
    }

    #[test]
    fn an_edited_file_takes_the_mouse_away_from_ais_at_once_but_gives_it_only_at_a_start() {
        let (path, on, off) = (temp("allow"), r#"{"allow_input": true}"#, r#"{"allow_input": false}"#);
        let store = Store::open(path.clone()).unwrap();
        store.update(|s| s.paused = true).unwrap();
        edit(&path, on, 5);
        let now = store.get();
        assert_eq!((now.allow_input, now.paused), (false, false), "the rest of an edit counts");
        store.update(|s| s.paused = false).unwrap();
        assert!(!Store::open(path.clone()).unwrap().get().allow_input, "and it is not kept");

        edit(&path, on, 10);
        let next_start = Store::open(path.clone()).unwrap();
        assert!(next_start.get().allow_input);
        edit(&path, "{", 15);
        assert!(next_start.get().paused);
        edit(&path, on, 20);
        assert!(next_start.get().allow_input, "it was on before the mistake in the file");
        edit(&path, off, 25);
        assert!(!next_start.get().allow_input);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_takes_something_away_from_ais_holds_even_when_it_cannot_be_saved() {
        let path = temp("unsaved");
        let folder = path.parent().unwrap();
        let store = Store::open(path.clone()).unwrap();
        store.update(|s| s.allow_input = true).unwrap();
        let before = store.version();
        std::fs::remove_dir_all(folder).unwrap();
        // A file where the folder was, so that nothing can be saved there.
        std::fs::write(folder, "").unwrap();
        store.update(|s| s.paused = true).unwrap_err();
        store.update(|s| s.allow_input = false).unwrap_err();
        let now = store.get();
        assert_eq!((now.paused, now.allow_input), (true, false));
        assert!(store.version() > before, "whoever waits for a change has to hear of it");
        store.update(|s| (s.paused, s.allow_input) = (false, true)).unwrap_err();
        let now = store.get();
        assert_eq!((now.paused, now.allow_input), (true, false), "what gives something back does not");
        std::fs::remove_file(folder).unwrap();
    }
}

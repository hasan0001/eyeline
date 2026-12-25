//! Where the folders of this computer are, for systems that keep no list of them. It is read in the background when the eye
//! starts, and again only when somebody asks for a folder and it has become old.

use crate::computer;
use crate::folders::{Usual, fitting, is_hidden, likeliest_first, ranked};
use crate::hands::Folder;
use crate::likeness::plain;
use crate::system::System;
use std::collections::VecDeque;
use std::fs::{self, read_dir};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The highest ones are read first, so what is left out lies deep.
const MOST_IN_A_PLACE: usize = 10_000;
const READING_TAKES: Duration = Duration::from_secs(10);
const LASTS: Duration = Duration::from_secs(300);
/// A folder that is not in the list may have been made since.
const LASTS_WHEN_MISSING: Duration = Duration::from_secs(30);
/// Nobody waits longer than that for a folder. The AI finds it, too.
const PATIENCE: Duration = Duration::from_secs(3);

/// The folders on this computer that somebody could call so, the likeliest first. It takes its time.
pub fn find(index: Arc<Index>, name: &str, system: System) -> Vec<Folder> {
    if let Some(usual) = Usual::called(name, system) {
        let path = computer::usual(usual).and_then(|path| path.into_os_string().into_string().ok());
        return path.into_iter().map(|path| Folder { path, used: 0 }).collect();
    }
    let said = plain(name);
    if said.is_empty() {
        return Vec::new();
    }
    match computer::search(&said) {
        Some(all) => ranked(all, name, system),
        None => index.find(name, system),
    }
}

pub struct Index {
    /// Where people keep their folders.
    places: fn() -> Vec<PathBuf>,
    /// So many folders are read in each of them.
    most: usize,
    lasts_when_missing: Duration,
    known: Mutex<Known>,
    changed: Condvar,
}

#[derive(Default)]
struct Known {
    /// The folders in each of the places.
    folders: Vec<Arc<Vec<String>>>,
    /// Counts up when something has been read.
    changes: u64,
    read: Option<Instant>,
    is_reading: bool,
}

impl Default for Index {
    fn default() -> Index {
        Index::of(computer::places, MOST_IN_A_PLACE, LASTS_WHEN_MISSING)
    }
}

impl Index {
    pub(crate) fn of(places: fn() -> Vec<PathBuf>, most: usize, lasts_when_missing: Duration) -> Index {
        Index { places, most, lasts_when_missing, known: Mutex::default(), changed: Condvar::new() }
    }

    /// Reads it for the first time, or again.
    pub fn get_ready(self: Arc<Index>, system: System) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.is_reading {
            return;
        }
        known.is_reading = true;
        drop(known);
        let index = self.clone();
        let reading = move || {
            let places = (index.places)();
            for (which, place) in places.iter().enumerate() {
                let folders = Arc::new(walk(place, &places, index.most, system));
                index.change(|known| {
                    known.folders.resize_with(known.folders.len().max(which + 1), Arc::default);
                    known.folders[which] = folders;
                });
            }
            index.change(|known| (known.is_reading, known.read) = (false, Some(Instant::now())));
        };
        if thread::Builder::new().name("eyeline folders".into()).spawn(reading).is_err() {
            self.change(|known| known.is_reading = false);
        }
    }

    fn change(&self, what: impl FnOnce(&mut Known)) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        what(&mut known);
        known.changes += 1;
        self.changed.notify_all();
    }

    /// The likeliest first. It may wait until enough has been read.
    pub fn find(self: Arc<Index>, name: &str, system: System) -> Vec<Folder> {
        let ends = Instant::now() + PATIENCE;
        let mut has_asked_again = false;
        loop {
            let (folders, changes, age, is_reading) = {
                let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
                (known.folders.clone(), known.changes, known.read.map(|read| read.elapsed()), known.is_reading)
            };
            let found = among(&folders, name);
            let lasts = if found.is_empty() { self.lasts_when_missing } else { LASTS };
            if !is_reading && !has_asked_again && age.is_none_or(|age| age > lasts) {
                has_asked_again = true;
                self.clone().get_ready(system);
            }
            if !found.is_empty() {
                return found;
            }
            let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
            let left = ends.saturating_duration_since(Instant::now());
            let nothing_new = |known: &mut Known| known.is_reading && known.changes == changes;
            let waited = self.changed.wait_timeout_while(known, left, nothing_new);
            let (known, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if known.changes == changes {
                return Vec::new();
            }
        }
    }
}

fn among(folders: &[Arc<Vec<String>>], name: &str) -> Vec<Folder> {
    let all = folders.iter().flat_map(|place| place.iter()).map(|path| Folder { path: path.clone(), used: 0 });
    let mut best = fitting(all, name);
    // When something in it was last made or taken away. No system keeps when a folder was opened.
    best.retain_mut(|folder| {
        let Ok(about) = fs::metadata(&folder.path) else { return false };
        let since = about.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        folder.used = since.map_or(0, |since| since.as_secs());
        about.is_dir()
    });
    likeliest_first(&mut best);
    best
}

/// The folders in this place that somebody could mean, the highest first. The other places are read by themselves.
fn walk(place: &Path, others: &[PathBuf], most: usize, system: System) -> Vec<String> {
    let ends = Instant::now() + READING_TAKES;
    let (mut waiting, mut found) = (VecDeque::from([place.to_path_buf()]), Vec::new());
    while let Some(folder) = waiting.pop_front() {
        for entry in read_dir(folder).into_iter().flatten().flatten() {
            if found.len() == most || Instant::now() > ends {
                return found;
            }
            // A link is not followed: it can lead back to where it lies.
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let path = entry.path();
            if !is_folder || computer::is_hidden(&entry) || others.contains(&path) {
                continue;
            }
            let inside = path.strip_prefix(place).unwrap_or(&path).to_string_lossy();
            if is_hidden(&format!("/{inside}/"), system) {
                continue;
            }
            found.extend(path.to_str().map(String::from));
            if !computer::is_elsewhere(&entry) {
                waiting.push_back(path);
            }
        }
    }
    found
}

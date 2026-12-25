//! Which folder somebody means.

use crate::hands::Folder;
use crate::likeness::{is_same, plain, sounds_same};
use crate::system::System;
use std::cmp::Reverse;

impl Folder {
    pub fn name(&self) -> &str {
        self.path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default()
    }

    /// The name of the folder that it lies in.
    pub fn above(&self) -> &str {
        self.path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).nth(1).unwrap_or_default()
    }

    fn depth(&self) -> usize {
        self.path.matches(['/', '\\']).count()
    }
}

/// A folder that every person has, wherever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usual {
    Home,
    Downloads,
    Desktop,
    Documents,
    Pictures,
    Videos,
    Music,
}

impl Usual {
    pub fn called(name: &str, system: System) -> Option<Usual> {
        Some(match plain(name).concat().as_str() {
            "home" => Usual::Home,
            "downloads" | "download" => Usual::Downloads,
            "desktop" => Usual::Desktop,
            "documents" => Usual::Documents,
            "pictures" => Usual::Pictures,
            "music" => Usual::Music,
            "movies" if system == System::Mac => Usual::Videos,
            "videos" if system != System::Mac => Usual::Videos,
            _ => return None,
        })
    }
}

/// The likeliest first: the exact name, then what was used last, then what lies highest. Those that fit less well are left
/// out.
pub fn ranked(all: Vec<Folder>, name: &str, system: System) -> Vec<Folder> {
    let mut best = fitting(all.into_iter().filter(|folder| !is_hidden(&folder.path, system)), name);
    likeliest_first(&mut best);
    best
}

pub(crate) fn likeliest_first(folders: &mut [Folder]) {
    folders.sort_by_key(|folder| (Reverse(folder.used), folder.depth()));
}

/// Those that fit best, in the order in which they came.
pub(crate) fn fitting(all: impl IntoIterator<Item = Folder>, name: &str) -> Vec<Folder> {
    let said = plain(name);
    let (mut best, mut rank) = (Vec::new(), u8::MAX);
    for folder in all {
        if let Some(its) = fit(&said, folder.name())
            && its <= rank
        {
            if its < rank {
                best.clear();
            }
            rank = its;
            best.push(folder);
        }
    }
    best
}

/// 0 is the best.
fn fit(said: &[String], name: &str) -> Option<u8> {
    let its = plain(name);
    if is_same(said, &its) {
        Some(0)
    } else if sounds_same(said, &its) {
        Some(1)
    } else {
        // "Invoices 2026" for "invoices", but nothing that merely has the word in it.
        let is_part = !said.is_empty() && said.iter().all(|word| its.contains(word)) && its.len() <= said.len() + 1;
        is_part.then_some(2)
    }
}

/// The parts of apps, caches and code that nobody means when they speak of a folder.
pub(crate) fn is_hidden(path: &str, system: System) -> bool {
    let mut path = path.replace('\\', "/");
    if system == System::Mac {
        path = path.replace("/Library/CloudStorage/", "/").replace("/Library/Mobile Documents/", "/");
    }
    EVERYWHERE.iter().chain(system.hidden_folders()).any(|part| path.contains(part))
}

const EVERYWHERE: &[&str] = &["/node_modules/", "/.", "/Temp/", "/tmp/", "/CacheClip/", "/target/"];

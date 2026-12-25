//! A Mac, on which this eye only runs to be tried. The one for people is `../bar`.

use super::App;
use crate::folders::Usual;
use crate::hands::Folder;
use objc2_app_kit::NSWorkspace;
use std::fs::{DirEntry, read_dir};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Looks into the usual folders, and one folder deeper: some apps come in a folder of their own.
pub fn apps() -> Vec<App> {
    let places = [
        "/Applications",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices/Applications",
    ];
    let own = super::home().map(|home| home.join("Applications"));
    let mut names = vec!["Finder".to_string()];
    for place in places.into_iter().map(PathBuf::from).chain(own) {
        for file in read_dir(place).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if let Some(name) = name.strip_suffix(".app") {
                names.push(name.into());
            } else if !name.contains('.') {
                let inside = read_dir(file.path()).into_iter().flatten().flatten();
                let inside = inside.map(|file| file.file_name().to_string_lossy().into_owned());
                names.extend(inside.filter_map(|name| name.strip_suffix(".app").map(String::from)));
            }
        }
    }
    names.into_iter().map(|name| App { program: name.clone(), name }).collect()
}

/// The programs that are open now.
pub fn open() -> Vec<String> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let all = (0..running.count()).map(|i| running.objectAtIndex(i));
    all.filter_map(|app| Some(app.localizedName()?.to_string())).collect()
}

pub struct Front;

impl Front {
    pub fn new() -> Front {
        Front
    }

    pub fn name(&mut self) -> Option<String> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(app.bundleIdentifier().or_else(|| app.localizedName())?.to_string())
    }
}

/// Not needed to try it: the app in front is woken when somebody begins to speak.
pub fn watch_front(_changed: impl Fn() + Send + Sync + 'static) {}

pub fn usual(which: Usual) -> Option<PathBuf> {
    let name = match which {
        Usual::Home => return super::home(),
        Usual::Downloads => "Downloads",
        Usual::Desktop => "Desktop",
        Usual::Documents => "Documents",
        Usual::Pictures => "Pictures",
        Usual::Videos => "Movies",
        Usual::Music => "Music",
    };
    Some(super::home()?.join(name))
}

/// Spotlight knows every folder, so none has to be read.
pub fn places() -> Vec<PathBuf> {
    Vec::new()
}

pub fn is_hidden(_: &DirEntry) -> bool {
    false
}

pub fn is_elsewhere(_: &DirEntry) -> bool {
    false
}

/// The folders with all of these words in their name. Only letters and numbers are in the words, so nothing in them can
/// change the question.
pub fn search(words: &[String]) -> Option<Vec<Folder>> {
    const USED: &str = "kMDItemLastUsedDate";
    let names = words.iter().map(|word| {
        let spellings = spellings(word).into_iter().map(|word| format!("kMDItemFSName == \"*{word}*\"cd"));
        format!(" && ({})", spellings.collect::<Vec<_>>().join(" || "))
    });
    let question = format!("kMDItemContentType == \"public.folder\"{}", names.collect::<String>());
    let asked = Command::new("/usr/bin/mdfind").args(["-attr", USED, &question]).stdin(Stdio::null()).output().ok();
    let answer = asked.map(|asked| String::from_utf8_lossy(&asked.stdout).into_owned()).unwrap_or_default();
    let folder = |line: &str| {
        let (path, used) = line.rsplit_once(&format!("{USED} = "))?;
        // "2026-12-20 09:11:02 +0000", which grows with the time also as one number.
        let used: String = used.split('+').next()?.chars().filter(char::is_ascii_digit).collect();
        Some(Folder { path: path.trim_end().into(), used: used.parse().unwrap_or(0) })
    };
    Some(answer.lines().filter_map(folder).take(1000).collect())
}

/// The word, and how it could be written instead: "carla" for "Karla".
fn spellings(word: &str) -> Vec<String> {
    let same = [
        ("c", "k"),
        ("k", "c"),
        ("ck", "k"),
        ("y", "i"),
        ("i", "y"),
        ("s", "z"),
        ("z", "s"),
        ("ph", "f"),
        ("f", "ph"),
        ("x", "ks"),
    ];
    let others = same.iter().filter(|(heard, _)| word.contains(heard)).map(|(heard, meant)| word.replace(heard, meant));
    std::iter::once(word.to_string()).chain(others).collect()
}

//! Finds a file or folder by what the user calls it, so that nobody has to know where it lies.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// So long the search may take, and so many places are named when several could be meant.
const PATIENCE: Duration = Duration::from_secs(3);
const NAMED: usize = 8;
/// What programs put away for themselves. Nobody means that by a name.
const THEIRS: [&str; 6] = ["node_modules", "__pycache__", "Caches", "AppData", "$RECYCLE.BIN", "site-packages"];
/// Where the system itself lies, and folders that are shown as one file.
const SYSTEMS: [&str; 10] = ["System", "Library", "private", "usr", "opt", "bin", "sbin", "Windows", "proc", "sys"];
const PACKAGES: [&str; 3] = ["app", "bundle", "photoslibrary"];

/// The one that is called so. An error names those that could be meant, if there are several.
pub fn called(name: &str, go_on: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let words = words(name);
    if words.is_empty() {
        return Err("name says nothing to look for".into());
    }
    let ranks = ranked(name, search(&words, Anywhere, PATIENCE, go_on).0);
    let mut fitting = ranks.into_iter().find(|paths| !paths.is_empty()).unwrap_or_default();
    match fitting.len() {
        0 => Err(format!("no file or folder called {name:?} was found; ask the user where it is")),
        1 => Ok(fitting.remove(0)),
        many => {
            let places: Vec<_> = fitting.iter().take(NAMED).map(|path| path.display().to_string()).collect();
            let more = if many > NAMED { format!(" and {} more", many - NAMED) } else { String::new() };
            Err(format!("several are called so. Open the one that is meant by its path: {}{more}", places.join(" | ")))
        }
    }
}

/// Where in the words of a name those that are looked for may stand. With an index the second takes a fifth of the time.
#[derive(Clone, Copy)]
enum Part {
    Anywhere,
    AtTheBeginning,
}
use Part::{Anywhere, AtTheBeginning};

/// Everything that could be meant by a name.
#[derive(Default)]
pub struct Found {
    /// Called exactly so, called so but for the signs between the words, and only with these words in their name.
    pub ranks: [Vec<PathBuf>; 3],
    /// The search came to its end, so there are no others.
    pub is_all: bool,
}

/// Look for no longer than this.
pub fn find(name: &str, time: Duration) -> Found {
    let words = words(name);
    if words.is_empty() {
        return Found::default();
    }
    let (found, is_all) = search(&words, AtTheBeginning, time, &|| true);
    Found { ranks: ranked(name, found), is_all }
}

fn words(name: &str) -> Vec<String> {
    let is_part = |c: char| !c.is_alphanumeric();
    name.to_lowercase().split(is_part).filter(|word| !word.is_empty()).map(String::from).collect()
}

/// Those that are called exactly so, those but for the signs between the words, and those with these words in their name.
fn ranked(name: &str, found: Vec<PathBuf>) -> [Vec<PathBuf>; 3] {
    let wanted = name.trim().to_lowercase();
    let last = |part: Option<&std::ffi::OsStr>| part.map(|part| part.to_string_lossy().to_lowercase());
    let names =
        |path: &Path| [last(path.file_name()), last(path.file_stem())].into_iter().flatten().collect::<Vec<_>>();
    let mut ranks: [Vec<PathBuf>; 3] = Default::default();
    for path in found.into_iter().filter(|path| is_the_users(path)) {
        let names = names(&path);
        let which = match () {
            () if names.contains(&wanted) => 0,
            () if names.iter().any(|name| words(name) == words(&wanted)) => 1,
            () => 2,
        };
        if !ranks[which].contains(&path) {
            ranks[which].push(path);
        }
    }
    ranks
}

/// Whether it lies where people keep things: not hidden, not inside of a program and not among what programs put away.
fn is_the_users(path: &Path) -> bool {
    let parts: Vec<_> = path
        .components()
        .filter_map(|part| if let Component::Normal(name) = part { name.to_str() } else { None })
        .collect();
    let is_theirs = |part: &&str| part.starts_with('.') || THEIRS.contains(part);
    let is_system = parts.first().is_none_or(|first| SYSTEMS.contains(first));
    // The folders of Google Drive, iCloud and their like lie in the library of a user, where the rest is for programs.
    let is_cloud = parts.get(3).is_some_and(|folder| ["CloudStorage", "Mobile Documents"].contains(folder));
    let is_in_library = parts.first() == Some(&"Users") && parts.get(2) == Some(&"Library") && !is_cloud;
    let is_part =
        |inside: &Path| inside.extension().is_some_and(|kind| PACKAGES.iter().any(|package| kind == *package));
    !is_system && !is_in_library && !parts.iter().any(is_theirs) && !path.ancestors().skip(1).any(is_part)
}

/// What the index of Spotlight has with all of these words in its name, and whether that is all.
#[cfg(all(target_os = "macos", not(test)))]
fn search(words: &[String], part: Part, time: Duration, go_on: &dyn Fn() -> bool) -> (Vec<PathBuf>, bool) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    // Words are letters and digits alone, so none of them can end the text that it stands in.
    let one = |word: &String| match part {
        Anywhere => format!("kMDItemFSName == \"*{word}*\"cd"),
        AtTheBeginning => format!("kMDItemFSName == \"{word}*\"cdw"),
    };
    let asked: Vec<_> = words.iter().map(one).collect();
    let mut command = Command::new("/usr/bin/mdfind");
    command.arg("-0").arg(asked.join(" && ")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return (Vec::new(), false) };
    let Some(mut out) = child.stdout.take() else { return (Vec::new(), false) };
    let reader = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = out.read_to_end(&mut all);
        all
    });
    let (began, mut is_all) = (std::time::Instant::now(), true);
    while matches!(child.try_wait(), Ok(None)) {
        if began.elapsed() > time || !go_on() {
            let _ = child.kill();
            is_all = false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let all = reader.join().unwrap_or_default();
    let paths = all.split(|byte| *byte == 0).filter_map(|path| std::str::from_utf8(path).ok());
    (paths.filter(|path| !path.is_empty()).map(PathBuf::from).collect(), is_all)
}

/// Without an index: the folders of the user, the nearest ones first, for as long as it may take.
#[cfg(all(not(target_os = "macos"), not(test)))]
fn search(words: &[String], _part: Part, time: Duration, go_on: &dyn Fn() -> bool) -> (Vec<PathBuf>, bool) {
    walk(places(), words, time, go_on)
}

#[cfg(all(not(target_os = "macos"), not(test)))]
fn places() -> Vec<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut all: Vec<_> = home.into_iter().collect();
    if cfg!(windows) {
        all.extend(('D'..='Z').map(|drive| PathBuf::from(format!("{drive}:\\"))).filter(|drive| drive.is_dir()));
    } else {
        all.extend(["/media", "/mnt", "/run/media"].map(PathBuf::from).into_iter().filter(|place| place.is_dir()));
    }
    all
}

/// All with these words in their names below these folders, and whether it got to the end.
#[cfg(any(test, not(target_os = "macos")))]
fn walk(from: Vec<PathBuf>, words: &[String], time: Duration, go_on: &dyn Fn() -> bool) -> (Vec<PathBuf>, bool) {
    let began = std::time::Instant::now();
    let mut open = std::collections::VecDeque::from(from);
    let mut found = Vec::new();
    while let Some(folder) = open.pop_front() {
        if began.elapsed() > time || !go_on() {
            return (found, false);
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') || THEIRS.iter().any(|theirs| theirs.to_lowercase() == name) {
                continue;
            }
            if words.iter().all(|word| name.contains(word)) {
                found.push(entry.path());
            }
            // A link is not followed, because it can lead around in a circle.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                open.push_back(entry.path());
            }
        }
    }
    (found, true)
}

/// What the tests say is on the disk.
#[cfg(test)]
fn search(words: &[String], _part: Part, _time: Duration, _go_on: &dyn Fn() -> bool) -> (Vec<PathBuf>, bool) {
    let has = |path: &&&str| words.iter().all(|word| path.to_lowercase().contains(word));
    (tests::DISK.iter().filter(has).map(PathBuf::from).collect(), true)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const DISK: [&str; 13] = [
        "/Volumes/Big/Video/Garden Plans",
        "/Volumes/Big/Code/garden-plans",
        "/Volumes/Big/Notes/Garden Plans Draft.md",
        "/Users/ann/Documents/Invoice March.pdf",
        "/Users/ann/Library/Caches/Invoice March.pdf",
        "/Users/ann/Library/CloudStorage/Drive/Budget.xlsx",
        "/Users/ann/Old/Budget.xlsx",
        "/Users/ann/.Trash/Diary.txt",
        "/Applications/Diary.app/Contents/Diary.txt",
        "/System/Library/Diary",
        "/Users/ann/Code/node_modules/diary",
        "/Users/ann/Photos/Trip to Rome",
        "/Users/ann/Photos/Trip to Oslo",
    ];

    fn asks(name: &str) -> Result<String, String> {
        called(name, &|| true).map(|path| path.display().to_string())
    }

    #[test]
    fn the_one_that_is_called_exactly_so_comes_before_those_that_are_called_nearly_so() {
        assert_eq!(asks("garden plans").unwrap(), DISK[0]);
        assert_eq!(asks("Garden-Plans").unwrap(), DISK[1]);
        assert_eq!(asks("garden_plans").unwrap_err().matches(" | ").count(), 1, "both but for the signs");
        assert_eq!(asks("Draft").unwrap(), DISK[2], "a part of its name is enough if nothing else has it");
        assert_eq!(asks("invoice march").unwrap(), DISK[3], "without its ending, and not the one in a cache");
    }

    #[test]
    fn nobody_guesses_which_of_several_is_meant() {
        let several = asks("Budget").unwrap_err();
        assert!(several.contains(DISK[5]) && several.contains(DISK[6]), "{several}");
        assert!(asks("trip").unwrap_err().contains(DISK[12]));
    }

    #[test]
    fn what_programs_put_away_and_what_was_thrown_away_is_not_meant() {
        assert!(asks("diary").unwrap_err().contains("no file or folder"));
        assert!(asks(" ?! ").is_err());
    }

    #[test]
    fn a_walk_finds_what_lies_deep_and_leaves_out_what_is_hidden() {
        let top = std::env::temp_dir().join(format!("eyeline-files-{}", std::process::id()));
        for folder in ["a/b/Holiday Plan", ".hidden/Holiday Plan", "node_modules/Holiday Plan"] {
            std::fs::create_dir_all(top.join(folder)).unwrap();
        }
        let found = walk(vec![top.clone()], &words("holiday plan"), PATIENCE, &|| true);
        let nobody_waits = walk(vec![top.clone()], &words("holiday plan"), PATIENCE, &|| false);
        std::fs::remove_dir_all(&top).unwrap();
        assert_eq!(found, (vec![top.join("a/b/Holiday Plan")], true));
        assert_eq!(nobody_waits, (Vec::new(), false));
    }
}

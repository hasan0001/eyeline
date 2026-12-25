//! Whether a program shows its windows with Chromium or as Firefox does, by the files that lie beside it.

use super::Kind;
use crate::hub::lock;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// What only the program of a browser has beside it, on Windows and on Linux.
const BROWSERS: [&str; 5] = ["chrome.dll", "msedge.dll", "xul.dll", "libxul.so", "chrome_sandbox"];
/// What every app with Chromium in it has.
const CHROMIUM: &str = "chrome_100_percent.pak";

pub fn of(program: &Path) -> Kind {
    static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Kind>>> = LazyLock::new(Mutex::default);
    if let Some(kind) = lock(&KNOWN).get(program) {
        return *kind;
    }
    let kind = look(program);
    lock(&KNOWN).insert(program.to_path_buf(), kind);
    kind
}

fn look(program: &Path) -> Kind {
    let beside = program.parent().and_then(|dir| std::fs::read_dir(dir).ok());
    let mut names = HashSet::new();
    let mut versions = Vec::new();
    for entry in beside.into_iter().flatten().flatten().take(2000) {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        // Chrome keeps its files in a folder with the name of its version.
        if name.split('.').count() == 4 && name.split('.').all(|part| part.parse::<u32>().is_ok()) {
            versions.push(entry.path());
        }
        names.insert(name.replace('-', "_"));
    }
    let has = |name: &str| names.contains(name) || versions.iter().any(|dir| dir.join(name).exists());
    if BROWSERS.into_iter().any(has) {
        Kind::Chromium { takes_clicks: false, electron: false }
    } else if has(CHROMIUM) {
        Kind::Chromium { takes_clicks: false, electron: true }
    } else {
        Kind::Native
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_what_lies_beside_it() {
        let dir = std::env::temp_dir().join(format!("eyeline-engine-{}", std::process::id()));
        let kind = |app: &str, files: &[&str]| {
            let dir = dir.join(app);
            for file in files {
                let file = dir.join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "").unwrap();
            }
            look(&dir.join("program"))
        };
        let web = |electron| Kind::Chromium { takes_clicks: false, electron };
        assert_eq!(kind("brave", &["program", "126.0.6478.56/chrome.dll"]), web(false));
        assert_eq!(kind("chrome", &["program", "chrome-sandbox", "chrome_100_percent.pak"]), web(false));
        assert_eq!(kind("firefox", &["program", "libxul.so"]), web(false));
        assert_eq!(kind("slack", &["program", "chrome_100_percent.pak"]), web(true));
        assert_eq!(kind("notes", &["program", "1.2.3/readme"]), Kind::Native);
        assert_eq!(look(Path::new("/nowhere/at/all")), Kind::Native);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

//! What the files of a Linux desktop say about its apps and folders, so that it is tested on any system.

use crate::folders::Usual;
use std::path::{Path, PathBuf};

/// The name of an app from its `.desktop` file, if people see it in the menu of this desktop ("ubuntu:GNOME").
pub fn app(file: &str, desktop: &str) -> Option<String> {
    let entry = file.lines().map(str::trim).skip_while(|line| *line != "[Desktop Entry]").skip(1);
    let (mut name, mut is_app) = (None, false);
    for line in entry.take_while(|line| !line.starts_with('[')) {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let is_here = || value.split(';').any(|one| desktop.split(':').any(|here| here.eq_ignore_ascii_case(one)));
        match key.trim() {
            "Name" => name = Some(value.to_string()),
            "Type" => is_app = value == "Application",
            "NoDisplay" | "Hidden" if value == "true" => return None,
            "OnlyShowIn" if !is_here() => return None,
            "NotShowIn" if is_here() => return None,
            _ => {}
        }
    }
    name.filter(|_| is_app)
}

/// The program that its `.desktop` file starts: "firefox" for "/usr/bin/firefox %u".
pub fn program(file: &str) -> Option<String> {
    let line = file.lines().find_map(|line| line.trim().strip_prefix("Exec"))?;
    let line = line.trim_start().strip_prefix('=')?.trim_start();
    let program = match line.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => line.split_whitespace().find(|word| *word != "env" && !word.contains('='))?,
    };
    let program = file_name(program);
    // These start many others.
    let is_known = !["flatpak", "snap", "sh", "bash", "python3"].contains(&program.as_str());
    (is_known && !program.is_empty()).then_some(program)
}

pub fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or_default().to_owned()
}

/// Where this folder is, by `user-dirs.dirs`, which has the names in the person's language.
pub fn folder(file: &str, which: Usual, home: &Path) -> PathBuf {
    let (key, usual) = match which {
        Usual::Home => return home.into(),
        Usual::Downloads => ("XDG_DOWNLOAD_DIR", "Downloads"),
        Usual::Desktop => ("XDG_DESKTOP_DIR", "Desktop"),
        Usual::Documents => ("XDG_DOCUMENTS_DIR", "Documents"),
        Usual::Pictures => ("XDG_PICTURES_DIR", "Pictures"),
        Usual::Videos => ("XDG_VIDEOS_DIR", "Videos"),
        Usual::Music => ("XDG_MUSIC_DIR", "Music"),
    };
    let line = file.lines().filter_map(|line| line.trim().split_once('=')).find(|(name, _)| *name == key);
    let named = line.map(|(_, path)| path.trim().trim_matches('"').replace('\\', ""));
    let named = named.map(|path| match path.strip_prefix("$HOME") {
        Some(inside) => home.join(inside.trim_start_matches('/')),
        None => PathBuf::from(path),
    });
    named.filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(usual))
}

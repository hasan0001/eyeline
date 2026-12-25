//! The apps on this computer, and what people call them.

use crate::likeness::{is_same, plain, sounds_same};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Apps {
    /// What people call an app, as plain words, and the app.
    names: Vec<(Vec<String>, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    /// This app, called with so many words. `goes_on` when more words could make it another one.
    App {
        name: String,
        words: usize,
        goes_on: bool,
    },
    /// The beginning of a name: "Google".
    Begins,
    None,
}

impl Apps {
    pub fn new(installed: &[String]) -> Apps {
        let full = installed.iter().map(|app| (plain(app), app.clone()));
        let mut names: Vec<(Vec<String>, String)> = full.collect();
        for i in 0..names.len() {
            let app = names[i].1.clone();
            names.extend(short_names(&names[i].0).into_iter().map(|short| (short, app.clone())));
        }
        // A short name that means two apps means neither.
        let mut meanings: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (said, app) in &names {
            meanings.entry(said.concat()).or_default().insert(app.clone());
        }
        let is_clear = |said: &Vec<String>| meanings.get(&said.concat()).is_some_and(|apps| apps.len() == 1);
        names.retain(|(said, app)| !said.is_empty() && (plain(app) == *said || is_clear(said)));
        Apps { names }
    }

    /// The app that these words begin with.
    pub fn find(&self, said: &[&str]) -> Match {
        let longest = said.len().min(5);
        let best = (1..=longest).rev().find_map(|count| Some((self.only_one(&said[..count])?, count)));
        let goes_on = |heard: &[&str]| {
            self.names.iter().any(|(name, app)| {
                name.len() > heard.len()
                    && name.iter().zip(heard).all(|(a, b)| a == b)
                    && best.is_none_or(|(best, _)| best != app)
            })
        };
        match best {
            Some((app, words)) => {
                Match::App { name: app.to_string(), words, goes_on: words == said.len() && goes_on(said) }
            }
            None if !said.is_empty() && said.len() < 4 && goes_on(said) => Match::Begins,
            None => Match::None,
        }
    }

    /// The app with just the name that these words begin with, and how many of them it takes.
    pub fn called(&self, said: &[&str]) -> Option<(&str, usize)> {
        (1..=said.len().min(5)).rev().find_map(|count| {
            let mut called = self.names.iter().filter(|(name, _)| is_same(&said[..count], name)).map(|(_, app)| app);
            let first = called.next()?;
            called.all(|app| app == first).then_some((first.as_str(), count))
        })
    }

    fn only_one(&self, heard: &[&str]) -> Option<&str> {
        let called = |is: &dyn Fn(&[String]) -> bool| -> Vec<&str> {
            self.names.iter().filter(|(name, _)| is(name)).map(|(_, app)| app.as_str()).collect()
        };
        let mut found = called(&|name| is_same(heard, name));
        if found.is_empty() {
            found = called(&|name| sounds_same(heard, name));
        }
        let first = *found.first()?;
        found.iter().all(|app| *app == first).then_some(first)
    }
}

const MAKERS: &[&str] = &["adobe", "google", "microsoft", "davinci", "apple", "blackmagic", "libreoffice", "mozilla"];

/// An app by its plain name, and what else people say.
const NICKNAMES: &[(&str, &[&str])] = &[
    ("visual studio code", &["vs code", "vscode"]),
    ("system settings", &["settings", "system preferences"]),
    ("zoom us", &["zoom"]),
    ("adobe premiere pro", &["premiere"]),
    ("google chrome", &["chrome"]),
    ("iterm", &["iterm 2"]),
    ("whatsapp", &["whats app"]),
    // Windows.
    ("file explorer", &["explorer", "files", "windows explorer"]),
    ("settings", &["system settings", "windows settings"]),
    ("zoom workplace", &["zoom"]),
    ("outlook new", &["outlook"]),
    ("command prompt", &["cmd"]),
    ("windows powershell", &["powershell"]),
    // Linux.
    ("files", &["file manager", "nautilus"]),
    ("dolphin", &["files", "file manager"]),
    ("firefox web browser", &["firefox"]),
    ("chromium web browser", &["chromium"]),
    ("gnu image manipulation program", &["gimp"]),
];

/// What an app is, behind its name: "Thunar File Manager". Nobody says it.
const KINDS: &[&[&str]] = &[
    &["file", "manager"],
    &["web", "browser"],
    &["text", "editor"],
    &["image", "viewer"],
    &["image", "editor"],
    &["document", "viewer"],
    &["pdf", "viewer"],
    &["media", "player"],
    &["music", "player"],
    &["video", "editor"],
    &["terminal", "emulator"],
    &["mail", "client"],
];

/// What people say of its name, written the same way: "Thunar" for "Thunar File Manager", "Adobe Photoshop" for "Adobe Photoshop
/// 2026". The maker stays, since without it a name can be any word: "Writer".
pub fn spoken(app: &str) -> String {
    let mut words: Vec<&str> = app.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|last| is_version(&plain(last).concat())) {
        words.pop();
    }
    let ends_with = |kind: &&&[&str]| {
        words.len() > kind.len() && words.iter().rev().zip(kind.iter().rev()).all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    let kind = KINDS.iter().find(ends_with).map_or(0, |kind| kind.len());
    words[..words.len() - kind].join(" ")
}

fn is_version(word: &str) -> bool {
    word == "cc" || word.chars().all(char::is_numeric)
}

/// "Adobe After Effects 2026" is After Effects, "DaVinci Resolve" is Resolve.
fn short_names(name: &[String]) -> Vec<Vec<String>> {
    let mut short = name;
    while let [before @ .., last] = short
        && !before.is_empty()
        && is_version(last)
    {
        short = before;
    }
    let mut all = Vec::new();
    if short != name {
        all.push(short.to_vec());
    }
    if let [maker, rest @ ..] = short
        && !rest.is_empty()
        && MAKERS.contains(&maker.as_str())
    {
        all.push(rest.to_vec());
    }
    let is_kind =
        |kind: &&&[&str]| short.len() > kind.len() && short.iter().rev().zip(kind.iter().rev()).all(|(a, b)| a == b);
    if let Some(kind) = KINDS.iter().find(is_kind) {
        all.push(short[..short.len() - kind.len()].to_vec());
    }
    let called = short.join(" ");
    let nicknames = NICKNAMES.iter().filter(|(name, _)| *name == called).flat_map(|(_, nicknames)| *nicknames);
    all.extend(nicknames.map(|nickname| nickname.split(' ').map(String::from).collect()));
    all
}

//! What is not the same on every system, as tables. They can all be tested on any of them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

/// What a key press is for. Which keys do it depends on the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    NewTab,
    NextTab,
    PreviousTab,
    CloseTab,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    Copy,
    Undo,
    SelectAll,
    PlayOrPause,
}

impl System {
    pub fn here() -> System {
        if cfg!(target_os = "macos") {
            System::Mac
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        }
    }

    /// The key and what is held down with it, by the names that the engine takes.
    pub fn keys(self, command: Command) -> (&'static str, &'static [&'static str]) {
        const META: &[&str] = &["meta"];
        const CTRL: &[&str] = &["ctrl"];
        const ALT: &[&str] = &["alt"];
        let main = if self == System::Mac { META } else { CTRL };
        match command {
            Command::NewTab => ("t", main),
            Command::NextTab => ("tab", CTRL),
            Command::PreviousTab => ("tab", &["ctrl", "shift"]),
            Command::CloseTab => ("w", main),
            Command::Back if self == System::Mac => ("[", META),
            Command::Back => ("left", ALT),
            Command::Forward if self == System::Mac => ("]", META),
            Command::Forward => ("right", ALT),
            Command::ZoomIn => ("=", main),
            Command::ZoomOut => ("-", main),
            Command::Copy => ("c", main),
            Command::Undo => ("z", main),
            Command::SelectAll => ("a", main),
            Command::PlayOrPause => ("playpause", &[]),
        }
    }

    /// In a terminal, Ctrl with a letter ends or stops the program that runs there, and an app without a name could be one.
    /// A Mac has Command for its shortcuts.
    pub fn is_harmful(self, key: &str, held: &[String], front: &str) -> bool {
        let is_shortcut = key.chars().count() == 1 && held.iter().any(|held| held == "ctrl");
        let is_terminal = front.is_empty() || contains_any(&front.to_lowercase(), TERMINALS);
        self != System::Mac && is_shortcut && is_terminal
    }

    /// Folders with this in their path are the parts of apps, caches and code that nobody means when they speak of a folder.
    pub(crate) fn hidden_folders(self) -> &'static [&'static str] {
        match self {
            System::Mac => &["/Library/", ".app/", "/System/", "/private/", "/usr/"],
            System::Windows => &[
                "/AppData/",
                "/Windows/",
                "/Program Files/",
                "/Program Files (x86)/",
                "/ProgramData/",
                "/$",
                "/System Volume Information/",
                "/Recovery/",
                "/MSOCache/",
            ],
            System::Linux => &["/snap/", "/lost+found/", "/usr/", "/var/"],
        }
    }
}

/// An app in which the eye does nothing by itself.
pub fn is_for_passwords(front: &str) -> bool {
    contains_any(&front.to_lowercase(), PASSWORD_APPS)
}

fn contains_any(name: &str, all: &[&str]) -> bool {
    all.iter().any(|one| name.contains(one))
}

/// By the name that `Hands::front` has for them: on a Mac the id of the app, on Windows its id or the file of its program.
const PASSWORD_APPS: &[&str] = &[
    "1password",
    "agilebits",
    "com.apple.passwords",
    "com.apple.keychainaccess",
    "bitwarden",
    "lastpass",
    "dashlane",
    "keepass",
    "enpass",
    "nordpass",
    "proton pass",
    "protonpass",
    "roboform",
    "seahorse",
    "kwallet",
];
const TERMINALS: &[&str] = &[
    "terminal",
    "console",
    "konsole",
    "cmd",
    "conhost",
    "bash",
    "wsl",
    "putty",
    "powershell",
    "pwsh",
    "mintty",
    "xterm",
    "alacritty",
    "kitty",
    "wezterm",
    "tilix",
    "terminator",
    "ghostty",
    "warp",
];

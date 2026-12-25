//! What is different on Windows and Linux. The tables hold on every system, so these run everywhere.

use super::fakes::{Bar, key, open_app};
use super::reflexes::apps;
use crate::apps::{Match, spoken};
use crate::computer::{App, open_first};
use crate::folders::ranked;
use crate::{Deed, Folder, News, System};

fn does(system: System, said: &str) -> Vec<Deed> {
    let mut bar = Bar::on(system);
    bar.tell(News::Send(said.into()));
    bar.rest();
    bar.outside().did.clone()
}

#[test]
fn the_keys_are_those_of_the_system() {
    for system in [System::Windows, System::Linux] {
        for (said, name, held) in [
            ("New tab", "t", &["ctrl"][..]),
            ("Close this tab", "w", &["ctrl"]),
            ("Next tab", "tab", &["ctrl"]),
            ("Previous tab", "tab", &["ctrl", "shift"]),
            ("Go back", "left", &["alt"]),
            ("Go forward", "right", &["alt"]),
            ("Zoom in", "=", &["ctrl"]),
            ("Zoom out", "-", &["ctrl"]),
            ("Copy that", "c", &["ctrl"]),
            ("Undo", "z", &["ctrl"]),
            ("Select all", "a", &["ctrl"]),
            ("Pause the video", "playpause", &[]),
        ] {
            assert_eq!(does(system, said), [key(name, held)], "{system:?}: {said}");
        }
    }
}

/// Ctrl+C there ends the program that runs.
#[test]
fn in_a_terminal_the_ai_presses_the_keys() {
    for (system, front) in [
        (System::Windows, Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")),
        (System::Windows, Some("powershell")),
        (System::Windows, Some("cmd")),
        (System::Linux, Some("Gnome-terminal")),
        (System::Linux, Some("org.wezfurlong.wezterm")),
        // Wayland does not say who is in front.
        (System::Linux, None),
    ] {
        let mut bar = Bar::on(system);
        bar.set().front = front.map(String::from);
        for said in ["Copy that.", "Undo.", "Close this tab."] {
            bar.said(said);
        }
        assert!(bar.outside().did.is_empty(), "{front:?}");
        assert_eq!(bar.outside().told.len(), 3);
        bar.said("Next tab.");
        assert_eq!(bar.outside().did, [key("tab", &["ctrl"])]);
    }
    let mut bar = Bar::on(System::Mac);
    bar.set().front = Some("com.apple.Terminal".into());
    bar.said("Copy that.");
    assert_eq!(bar.outside().did, [key("c", &["meta"])]);
}

#[test]
fn password_apps_are_known_by_their_names_too() {
    for front in ["1Password", "KeePassXC", "Bitwarden"] {
        let mut bar = Bar::on(System::Windows);
        bar.set().front = Some(front.into());
        bar.said("Copy that.");
        assert!(bar.outside().did.is_empty(), "{front}");
    }
}

#[test]
fn people_call_the_apps_there_by_their_usual_names() {
    let windows = apps(&[
        "File Explorer",
        "Settings",
        "Google Chrome",
        "Zoom Workplace",
        "Outlook (new)",
        "Command Prompt",
        "Word",
    ]);
    let linux =
        apps(&["Files", "Settings", "Firefox Web Browser", "LibreOffice Writer", "Terminal", "Thunar File Manager"]);
    for (apps, said, name) in [
        (&windows, "explorer", "File Explorer"),
        (&windows, "files", "File Explorer"),
        (&windows, "system settings", "Settings"),
        (&windows, "chrome", "Google Chrome"),
        (&windows, "zoom", "Zoom Workplace"),
        (&windows, "outlook", "Outlook (new)"),
        (&linux, "files", "Files"),
        (&linux, "file manager", "Files"),
        (&linux, "firefox", "Firefox Web Browser"),
        (&linux, "thunar", "Thunar File Manager"),
        (&linux, "writer", "LibreOffice Writer"),
    ] {
        let said: Vec<&str> = said.split(' ').collect();
        let app = Match::App { name: name.into(), words: said.len(), goes_on: false };
        assert_eq!(apps.find(&said), app, "{said:?}");
    }
}

#[test]
fn the_apps_that_are_open_come_first() {
    let app = |name: &str, program: &str| App { name: name.into(), program: program.into() };
    let apps = [
        app("Calculator", ""),
        app("Firefox Web Browser", "firefox"),
        app("Google Chrome", "chrome"),
        app("Slack", "slack"),
        app("Zoom", "Zoom"),
    ];
    let open = ["zoom", "explorer", "", "firefox"].map(String::from);
    let names = open_first(&apps, &open);
    assert_eq!(names, ["Zoom", "Firefox Web Browser", "Calculator", "Google Chrome", "Slack"]);
}

#[test]
fn nobody_says_what_an_app_is() {
    for (name, said) in [
        ("Thunar File Manager", "Thunar"),
        ("Firefox Web Browser", "Firefox"),
        ("Adobe After Effects 2026", "Adobe After Effects"),
        ("Terminal Emulator", "Terminal Emulator"),
        ("LibreOffice Writer", "LibreOffice Writer"),
        ("Files", "Files"),
        ("2048", "2048"),
    ] {
        assert_eq!(spoken(name), said);
    }
}

#[test]
fn an_app_that_is_new_can_be_opened() {
    let mut bar = Bar::on(System::Windows);
    bar.set().apps = std::sync::Arc::new(vec!["File Explorer".into()]);
    bar.said("Open Explorer.");
    assert_eq!(bar.outside().did, [open_app("File Explorer")]);
}

#[test]
fn folders_that_nobody_means_are_left_out() {
    let left = |system, paths: &[&str]| -> Vec<String> {
        let all = paths.iter().map(|path| Folder { path: path.to_string(), used: 0 }).collect();
        ranked(all, "ads", system).into_iter().map(|folder| folder.path).collect()
    };
    let windows = [
        r"C:\Users\me\AppData\Roaming\ads",
        r"C:\Program Files\ads",
        r"C:\$Recycle.Bin\ads",
        r"C:\Users\me\code\node_modules\ads",
        r"C:\Users\me\.cache\ads",
        r"D:\Work\2026\Ads",
        r"D:\Work\Ads",
        r"C:\Users\me\Library\Ads",
    ];
    let kept = [r"D:\Work\Ads", r"D:\Work\2026\Ads", r"C:\Users\me\Library\Ads"];
    assert_eq!(left(System::Windows, &windows), kept);
    let linux = ["/home/me/snap/app/ads", "/home/me/.local/share/ads", "/home/me/Work/ads"];
    assert_eq!(left(System::Linux, &linux), ["/home/me/Work/ads"]);
}

#[test]
fn a_folder_of_windows_is_said_by_its_name() {
    let mut bar = Bar::on(System::Windows);
    let ads = |path: &str| Folder { path: path.into(), used: 0 };
    bar.set().folders = vec![ads(r"D:\Work\Karla\Ads"), ads(r"D:\Old\Ads")];
    bar.said("Open the ads folder.");
    assert_eq!(bar.outside().did, [Deed::OpenFolder(r"D:\Work\Karla\Ads".into())]);
    assert_eq!(bar.outside().said, ["I opened the Ads folder in Karla."]);
}

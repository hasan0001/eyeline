//! How folders and apps are found on this computer.

use super::fakes::ms;
use crate::System;
use crate::computer::xdg::{app, folder, program};
use crate::folders::Usual;
use crate::index::Index;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Two places in a folder that goes with the test.
struct Disks(&'static str);

impl Disks {
    fn new(name: &'static str) -> Disks {
        let _ = fs::remove_dir_all(root(name));
        let disks = Disks(name);
        disks.make("home");
        disks.make("disk");
        disks
    }

    fn make(&self, path: &str) {
        fs::create_dir_all(root(self.0).join(path)).unwrap();
    }

    fn find(&self, index: &Arc<Index>, name: &str) -> Vec<String> {
        let root = root(self.0);
        let inside = |path: &str| Path::new(path).strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        index.clone().find(name, System::Linux).iter().map(|folder| inside(&folder.path)).collect()
    }
}

impl Drop for Disks {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(root(self.0));
    }
}

fn root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("eye-core-{name}-{}", std::process::id()))
}

fn places(name: &str) -> Vec<PathBuf> {
    vec![root(name).join("home"), root(name).join("disk")]
}

#[test]
fn a_folder_is_found_by_what_somebody_calls_it() {
    let disks = Disks::new("found");
    for path in [
        "home/Work/2026/Invoices",
        "home/.cache/Invoices",
        "home/code/node_modules/Invoices",
        "disk/Papers/Karla Ads",
        "disk/Papers/Karla Ads/Invoices old and new",
    ] {
        disks.make(path);
    }
    let index = Arc::new(Index::of(|| places("found"), 1000, Duration::from_secs(60)));
    assert_eq!(disks.find(&index, "invoices"), ["home/Work/2026/Invoices"]);
    assert_eq!(disks.find(&index, "carla ads"), ["disk/Papers/Karla Ads"]);
    fs::remove_dir(root("found").join("home/Work/2026/Invoices")).unwrap();
    assert!(disks.find(&index, "invoices").is_empty(), "it is gone, and nobody opens it");
}

#[test]
fn a_new_folder_is_found_too() {
    let disks = Disks::new("new");
    let index = Arc::new(Index::of(|| places("new"), 1000, Duration::ZERO));
    let began = Instant::now();
    assert!(disks.find(&index, "taxes").is_empty());
    assert!(began.elapsed() < Duration::from_secs(2), "it waits only while something is read");
    disks.make("disk/Taxes");
    std::thread::sleep(ms(5));
    assert_eq!(disks.find(&index, "taxes"), ["disk/Taxes"]);
}

/// The person's own folder lies on a disk that is read, too.
#[test]
fn a_place_inside_another_one_is_read_once() {
    let disks = Disks::new("inside");
    disks.make("disk/me/Work/Ads");
    disks.make("disk/Ads");
    let places = || vec![root("inside").join("disk/me"), root("inside").join("disk")];
    let index = Arc::new(Index::of(places, 1000, Duration::from_secs(60)));
    let mut found = Vec::new();
    // The first place may be known before the second one.
    for _ in 0..100 {
        found = disks.find(&index, "ads");
        if found.len() > 1 {
            break;
        }
        std::thread::sleep(ms(5));
    }
    found.sort();
    assert_eq!(found, ["disk/Ads", "disk/me/Work/Ads"]);
}

#[test]
fn of_a_very_large_disk_the_highest_folders_are_known() {
    let disks = Disks::new("large");
    for number in 0..5 {
        disks.make(&format!("disk/Client {number}/Invoices {number}/Paid {number}"));
    }
    let index = Arc::new(Index::of(|| places("large"), 10, Duration::from_secs(60)));
    assert_eq!(disks.find(&index, "client 4"), ["disk/Client 4"]);
    assert_eq!(disks.find(&index, "invoices 3").len(), 1);
    assert!(disks.find(&index, "paid 2").is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_leads_nowhere() {
    let disks = Disks::new("links");
    disks.make("home/Work/Ads");
    std::os::unix::fs::symlink(root("links").join("home"), root("links").join("home/Work/loop")).unwrap();
    let index = Arc::new(Index::of(|| places("links"), 1000, Duration::from_secs(60)));
    assert_eq!(disks.find(&index, "ads"), ["home/Work/Ads"]);
}

#[cfg(target_os = "macos")]
#[test]
fn finds_the_apps_of_this_mac() {
    let apps = crate::computer::apps();
    for app in ["Finder", "Mail", "Safari", "Terminal"] {
        assert!(apps.iter().any(|known| known.name == app), "{app}");
    }
    assert!(!apps.iter().any(|app| app.name.ends_with(".app")));
}

#[test]
fn an_app_of_a_linux_desktop_has_the_name_in_its_menu() {
    let files = "[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nExec=nautilus\n\n\
                 [Desktop Action new-window]\nName=New Window\n";
    assert_eq!(app(files, "ubuntu:GNOME").as_deref(), Some("Files"));
    let with =
        |line: &str| app(&format!("# About it\n[Desktop Entry]\nName=X\nType=Application\n{line}\n"), "ubuntu:GNOME");
    assert_eq!(with("OnlyShowIn=GNOME;Unity;").as_deref(), Some("X"));
    for hidden in ["NoDisplay=true", "Hidden=true", "OnlyShowIn=KDE;", "NotShowIn=GNOME;", "Type=Link"] {
        assert_eq!(with(hidden), None, "{hidden}");
    }
    assert_eq!(app("", ""), None);
}

#[test]
fn a_linux_desktop_calls_its_folders_in_the_persons_language() {
    let file = "# written by xdg-user-dirs-update\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\nXDG_MUSIC_DIR=\"/data/Music\"\n";
    let folder = |which| folder(file, which, Path::new("/home/ana"));
    assert_eq!(folder(Usual::Home), Path::new("/home/ana"));
    if cfg!(unix) {
        assert_eq!(folder(Usual::Downloads), Path::new("/home/ana/Téléchargements"));
        assert_eq!(folder(Usual::Music), Path::new("/data/Music"));
    }
    assert_eq!(folder(Usual::Videos), Path::new("/home/ana").join("Videos"));
}

#[test]
fn the_program_of_an_app_on_linux() {
    let started = |exec: &str| program(&format!("[Desktop Entry]\nName=It\n{exec}\n"));
    for (exec, name) in [
        ("Exec=firefox %u", Some("firefox")),
        ("Exec=/usr/bin/nautilus --new-window %U", Some("nautilus")),
        ("Exec = \"/opt/My App/slack\" %U", Some("slack")),
        ("Exec=env GTK_THEME=Dark /snap/bin/krita", Some("krita")),
        ("Exec=/usr/bin/flatpak run org.gimp.GIMP", None),
        ("TryExec=firefox", None),
    ] {
        assert_eq!(started(exec).as_deref(), name, "{exec}");
    }
}

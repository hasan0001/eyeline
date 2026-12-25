//! Linux: the menu of the desktop, X11 for the app in front, and the person's folders.

use super::{App, xdg};
use crate::folders::Usual;
use crate::hands::Folder;
use std::collections::HashMap;
use std::fs::{DirEntry, read_dir, read_to_string};
use std::path::{Path, PathBuf};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

pub fn apps() -> Vec<App> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // What lies in a place that comes earlier stands for the same file in all later ones.
    let mut files: HashMap<String, PathBuf> = HashMap::new();
    for place in data() {
        find_entries(&place.join("applications"), "", &mut files);
    }
    let app = |file: &PathBuf| {
        let file = read_to_string(file).ok()?;
        Some(App { name: xdg::app(&file, &desktop)?, program: xdg::program(&file).unwrap_or_default() })
    };
    files.values().filter_map(app).collect()
}

/// The programs that run now, also those of the system. Unlike the windows, Wayland lets everybody see them.
pub fn open() -> Vec<String> {
    let started = |process: DirEntry| {
        let line = std::fs::read(process.path().join("cmdline")).ok()?;
        Some(xdg::file_name(String::from_utf8_lossy(&line).split('\0').next()?))
    };
    let all = read_dir("/proc").into_iter().flatten().flatten().filter_map(started);
    all.filter(|name| !name.is_empty()).collect()
}

/// Where programs put what belongs to them, the person's own place first.
fn data() -> Vec<PathBuf> {
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.or_else(|| Some(super::home()?.join(".local/share")));
    let shared = std::env::var_os("XDG_DATA_DIRS").filter(|places| !places.is_empty());
    let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let more = ["/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from);
    let own_flatpaks = own.as_ref().map(|own| own.join("flatpak/exports/share"));
    own.iter().cloned().chain(own_flatpaks).chain(std::env::split_paths(&shared)).chain(more).collect()
}

fn find_entries(folder: &Path, before: &str, files: &mut HashMap<String, PathBuf>) {
    for entry in read_dir(folder).into_iter().flatten().flatten() {
        let name = format!("{before}{}", entry.file_name().to_string_lossy());
        if name.ends_with(".desktop") {
            files.entry(name).or_insert_with(|| entry.path());
        } else if before.is_empty() && entry.path().is_dir() {
            find_entries(&entry.path(), &format!("{name}-"), files);
        }
    }
}

/// Wayland tells nobody which app is in front. There this knows only the apps that still use X11.
pub struct Front(Option<Display>);

struct Display {
    connection: RustConnection,
    root: Window,
    active: Atom,
    /// All windows of the apps, from the lowest to the highest.
    all: Atom,
}

/// The class of the eye's own windows.
const OURS: &str = "Eyeline";

impl Front {
    pub fn new() -> Front {
        Front(None)
    }

    pub fn name(&mut self) -> Option<String> {
        if self.0.is_none() {
            self.0 = Display::open();
        }
        let name = self.0.as_ref()?.front();
        if name.is_none() {
            // The connection may have broken.
            self.0 = None;
        }
        name
    }
}

impl Display {
    fn open() -> Option<Display> {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let atom = |name| Some(connection.intern_atom(true, name).ok()?.reply().ok()?.atom);
        let (active, all) = (atom(b"_NET_ACTIVE_WINDOW")?, atom(b"_NET_CLIENT_LIST_STACKING")?);
        Some(Display { connection, root, active, all })
    }

    /// While the person types to the eye, the app behind it is still the one that they mean.
    fn front(&self) -> Option<String> {
        let window = self.read(self.root, self.active, AtomEnum::WINDOW)?.value32()?.next()?;
        self.class(window).filter(|class| class != OURS).or_else(|| {
            let all: Vec<u32> = self.read(self.root, self.all, AtomEnum::WINDOW)?.value32()?.collect();
            all.into_iter().rev().filter_map(|window| self.class(window)).find(|class| class != OURS)
        })
    }

    /// As the engine knows the app of this window.
    fn class(&self, window: Window) -> Option<String> {
        let class = self.read(window, AtomEnum::WM_CLASS.into(), AtomEnum::STRING)?.value;
        let class = String::from_utf8_lossy(&class).into_owned();
        class.split('\0').rfind(|name| !name.is_empty()).map(String::from)
    }

    fn read(&self, of: Window, what: Atom, kind: AtomEnum) -> Option<x11rb::protocol::xproto::GetPropertyReply> {
        self.connection.get_property(false, of, what, kind, 0, 1024).ok()?.reply().ok()
    }
}

/// The engine cannot look into an app here yet, so none has to get ready.
pub fn watch_front(_changed: impl Fn() + Send + Sync + 'static) {}

pub fn usual(which: Usual) -> Option<PathBuf> {
    let home = super::home()?;
    let settings = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let file = read_to_string(settings.join("user-dirs.dirs")).unwrap_or_default();
    Some(xdg::folder(&file, which, &home))
}

/// The person's own folder, and other disks.
pub fn places() -> Vec<PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    let disks = ["/mnt".into(), format!("/media/{user}"), format!("/run/media/{user}")];
    super::home().into_iter().chain(disks.map(PathBuf::from).into_iter().filter(|place| place.is_dir())).collect()
}

/// Their names begin with a dot, which is known already.
pub fn is_hidden(_: &DirEntry) -> bool {
    false
}

pub fn is_elsewhere(_: &DirEntry) -> bool {
    false
}

/// There is no list of all folders to be asked.
pub fn search(_: &[String]) -> Option<Vec<Folder>> {
    None
}

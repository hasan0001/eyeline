//! Linux: who has the keyboard and what lies where, from the X server or, in a Wayland session, from the apps themselves;
//! and the apps that are installed, from the files that the menus are made of.

use super::documents::runs;
use super::entries::{Entry, chosen, for_kind, kind_of, languages, of_window, read, wider};
use super::{App, Hit};
use crate::hub::lock;
use crate::quiet::linux as desk;
use crate::x11::{self, Window, x};
use std::ffi::OsString;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub use super::hands_linux::{hands_off, presses, sending};

/// How long the list of what is installed stays good.
const FRESH: Duration = Duration::from_secs(30);
/// How long a started app may take until it shows a window.
const SHOWS: Duration = Duration::from_secs(10);

/// The file of the program that runs in a process.
pub fn executable(pid: u32) -> Option<PathBuf> {
    let program = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    // An update has put another file in its place.
    let name = program.to_string_lossy();
    Some(name.strip_suffix(" (deleted)").map_or(program.clone(), PathBuf::from))
}

/// How long ago a process began.
pub fn age(pid: u32) -> Option<Duration> {
    let about = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the program stands in brackets and can have spaces in it. What follows it is the third entry.
    let began: f64 = about.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
    let up: f64 = std::fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()?;
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    Duration::try_from_secs_f64((up - began / ticks.max(1.0)).max(0.0)).ok()
}

/// Whether a program belongs to Eyeline. No AI may use its windows, so in doubt it does.
fn is_ours(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    let Some(program) = executable(pid) else { return false };
    let named = program.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("eyeline"));
    let here = std::env::current_exe().ok().and_then(|me| me.canonicalize().ok()?.parent().map(Path::to_path_buf));
    // In a folder with all programs of the system everything lies beside everything.
    let own_folder =
        here.filter(|here| !["/usr/bin", "/usr/local/bin", "/bin"].iter().any(|dir| here == Path::new(dir)));
    named || own_folder.is_some_and(|here| program.parent() == Some(&here))
}

/// The app that a program with these names in the class of its window is.
fn named(pid: u32, class: Option<(String, String)>) -> App {
    let told = || std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|name| name.trim().to_string());
    let entry = class.as_ref().and_then(|class| of_window(&installed(), class).cloned());
    let id = match (is_ours(pid), &entry, &class) {
        (true, ..) => Some(crate::bar::BUNDLE_ID.to_string()),
        (_, Some(entry), _) => Some(entry.id.clone()),
        (_, None, Some((own, _))) => Some(own.to_lowercase()),
        _ => None,
    };
    let name = class.map(|(_, name)| name).filter(|name| !name.trim().is_empty()).or_else(told);
    App { name: name.unwrap_or_else(|| format!("process {pid}")), bundle_id: id, pid }
}

fn app_of(window: &Window) -> App {
    named(window.pid, x().ok().and_then(|x| x.class(window.number)))
}

/// Applications with a window, front to back, each once.
fn open_apps() -> Result<Vec<App>, String> {
    if x11::is_wayland() {
        return Ok(desk::apps_told()
            .into_iter()
            .map(|(pid, name, _)| named(pid, Some((name.clone(), name))))
            .collect());
    }
    let mut apps: Vec<App> = Vec::new();
    for window in x()?.windows().iter().filter(|window| !window.is_shell) {
        if !apps.iter().any(|known| known.pid == window.pid) {
            apps.push(app_of(window));
        }
    }
    Ok(apps)
}

/// The app with this name, which may be the one that its windows have or the one in the menu.
pub fn running(name: &str) -> Result<Option<App>, String> {
    let apps = open_apps()?;
    let meant = |app: &&App| {
        let of_menu = |entry: &Entry| app.bundle_id.as_deref() == Some(&entry.id) && entry.is(name);
        app.is(name) || installed().iter().any(of_menu)
    };
    Ok(apps.iter().find(meant).cloned())
}

/// The application that receives typed keys right now.
pub fn keyboard_target() -> Result<App, String> {
    let nobody = "the system names no active window";
    if x11::is_wayland() {
        let front = desk::apps_told().into_iter().find(|(_, _, is_active)| *is_active);
        return front.map(|(pid, name, _)| named(pid, Some((name.clone(), name)))).ok_or(nobody.into());
    }
    let x = x()?;
    let pid = x.keyboard().ok_or(nobody)?;
    let window = x.active().filter(|window| x.pid(*window) == Some(pid));
    let window = window.or_else(|| Some(x.windows().into_iter().find(|w| w.pid == pid)?.number));
    Ok(named(pid, window.and_then(|window| x.class(window))))
}

/// What a mouse press at a point of the screen would land on.
pub fn at(x: f64, y: f64) -> Result<Hit, String> {
    if x11::is_wayland() {
        return Err(x11::WAYLAND.into());
    }
    let server = self::x()?;
    let (window, pid) = server.at(x.round() as i32, y.round() as i32).ok_or("the system names no window there")?;
    Ok(Hit { app: named(pid, server.class(window)), needs_front: false })
}

pub fn bring_forward(app: &App, point: Option<(f64, f64)>) -> Result<(), String> {
    if x11::is_wayland() {
        return Err(x11::WAYLAND.into());
    }
    let x = x()?;
    let of_app: Vec<_> = x.windows().into_iter().filter(|w| w.pid == app.pid && !w.is_shell).collect();
    let there = point.and_then(|at| of_app.iter().find(|window| window.frame.has(at)));
    let window = there.or(of_app.first()).ok_or(format!("{} has no window to bring forward", app.name))?;
    x.activate(window.number)
}

pub type Way = (&'static str, fn(&App));
pub const WAYS_FORWARD: [Way; 0] = [];

pub fn says_front(_app: &App) -> Option<bool> {
    None
}

pub fn says_it_is_front() -> Option<App> {
    None
}

pub fn is_uppermost(app: &App) -> bool {
    let Ok(x) = x() else { return true };
    let top = x.windows().into_iter().find(|window| !window.is_shell && !window.is_hidden);
    top.is_none_or(|window| window.pid == app.pid)
}

/// Before real keys: whether they could reach a password field.
pub fn may_be_secret() -> bool {
    desk::may_be_secret()
}

pub fn secure_input() -> bool {
    desk::is_secret_focused()
}

pub fn has_window(app: &App) -> bool {
    if x11::is_wayland() {
        return desk::apps_told().iter().any(|(pid, ..)| *pid == app.pid);
    }
    x().is_ok_and(|x| x.windows().iter().any(|window| window.pid == app.pid && !window.is_shell))
}

/// Where the files of the apps lie, the person's own first.
fn folders() -> Vec<PathBuf> {
    let set =
        |name: &str, usual: &str| std::env::var_os(name).filter(|v| !v.is_empty()).unwrap_or(OsString::from(usual));
    let home = std::env::home_dir().unwrap_or_default();
    let own = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
    let mut all = vec![own, home.join(".local/share/flatpak/exports/share")];
    all.extend(std::env::split_paths(&set("XDG_DATA_DIRS", "/usr/local/share:/usr/share")));
    // Not every session names these.
    all.extend(["/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from));
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in all.into_iter().map(|dir| dir.join("applications")) {
        if !found.contains(&dir) {
            found.push(dir);
        }
    }
    found
}

/// Every app that is installed. Where two files have one name, that of the person counts.
fn installed() -> Arc<Vec<Entry>> {
    static KNOWN: Mutex<Option<(Instant, Arc<Vec<Entry>>)>> = Mutex::new(None);
    if let Some((read, known)) = &*lock(&KNOWN)
        && read.elapsed() < FRESH
    {
        return known.clone();
    }
    let languages = languages(
        &["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|n| std::env::var(n).unwrap_or_default()).join(":"),
    );
    let (mut found, mut seen) = (Vec::new(), Vec::new());
    for dir in folders() {
        let mut open = vec![(dir, String::new())];
        while let Some((dir, before)) = open.pop() {
            for file in std::fs::read_dir(dir).into_iter().flatten().flatten().take(5000) {
                let name = file.file_name().to_string_lossy().into_owned();
                if file.path().is_dir() {
                    open.push((file.path(), format!("{before}{name}-")));
                } else if let Some(id) = name.strip_suffix(".desktop").map(|id| format!("{before}{id}"))
                    && !seen.contains(&id)
                {
                    let text = std::fs::read_to_string(file.path()).unwrap_or_default();
                    found.extend(read(&id, &text, &languages));
                    seen.push(id);
                }
            }
        }
    }
    let found = Arc::new(found);
    *lock(&KNOWN) = Some((Instant::now(), found.clone()));
    found
}

/// The app that somebody means by a name. One that the menus show goes before one that they do not.
fn meant(name: &str) -> Option<Entry> {
    let all = installed();
    let mut fits: Vec<_> = all.iter().filter(|entry| entry.is(name)).collect();
    fits.sort_by_key(|entry| entry.is_hidden);
    fits.first().map(|entry| (*entry).clone())
}

pub fn is_installed(name: &str) -> bool {
    meant(name).is_some()
}

pub fn launch(name: &str, front: bool) -> Result<Option<App>, String> {
    let entry = meant(name).ok_or_else(|| format!("no app called {name:?} is installed"))?;
    let app = start(&entry, None, front)?;
    // With `front`, whoever asked brings it forward by its name.
    Ok((!front).then_some(app))
}

/// Start an app, and wait until it shows a window.
fn start(entry: &Entry, file: Option<&Path>, front: bool) -> Result<App, String> {
    let name = entry.names.first().cloned().unwrap_or_else(|| entry.id.clone());
    if entry.in_terminal {
        return Err(format!("{name} runs in a terminal, and Eyeline does not start programs there"));
    }
    if entry.program().is_some_and(|program| program.to_lowercase().starts_with("eyeline")) {
        return Err(crate::input::BAR.into());
    }
    let words = entry.command(file.map(|file| file.to_string_lossy().into_owned()).as_deref());
    let words = words.ok_or_else(|| format!("the menu file of {name} has no command that can be read"))?;
    let before = windows_of(entry);
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // An app shows the folder that it begins in, or saves there, and that is not ours.
    if let Some(dir) = entry.path.as_ref().map(PathBuf::from).or_else(std::env::home_dir).filter(|dir| dir.is_dir()) {
        command.current_dir(dir);
    }
    // A window manager gives the keyboard to a new window by the time at which it was asked for. Zero says that nobody did.
    if !front {
        command.env("DESKTOP_STARTUP_ID", format!("eyeline-{}_TIME0", std::process::id()));
    }
    crate::launch::outlive_us(&mut command);
    let mut child = command.spawn().map_err(|e| format!("{name} could not be started ({e})"))?;
    let pid = child.id();
    // Somebody has to take note when it ends.
    let _ = std::thread::Builder::new().name("child".into()).spawn(move || child.wait());
    let began = Instant::now();
    while began.elapsed() < SHOWS {
        let now = windows_of(entry);
        let new = now.iter().find(|(number, _)| !before.iter().any(|(known, _)| known == number));
        // One that was open already may show the file in the window that it has.
        let known = now.first().filter(|_| began.elapsed() > SHOWS / 8);
        if let Some((_, app)) = new.or(known) {
            return Ok(app.clone());
        }
        sleep(Duration::from_millis(50));
    }
    Ok(App { name, bundle_id: Some(entry.id.clone()), pid })
}

/// The windows of an app, by their numbers.
fn windows_of(entry: &Entry) -> Vec<(u32, App)> {
    if x11::is_wayland() {
        let told = desk::apps_told().into_iter().map(|(pid, name, _)| (pid, (name.clone(), name)));
        let mine = told.filter(|(_, class)| entry.owns(class).is_some());
        return mine.map(|(pid, class)| (pid, named(pid, Some(class)))).collect();
    }
    let Ok(x) = x() else { return Vec::new() };
    let all = x.windows().into_iter().filter_map(|window| Some((x.class(window.number)?, window)));
    let mine = all.filter(|(class, _)| entry.owns(class).is_some());
    mine.map(|(class, window)| (window.number, named(window.pid, Some(class)))).collect()
}

/// The path of a folder or document that may be opened, where it really is.
pub fn openable(path: &Path) -> Result<PathBuf, String> {
    let shown = path.display();
    if !path.is_absolute() {
        return Err(format!("{shown} is no absolute path, which starts with /"));
    }
    let real = path.canonicalize().map_err(|e| format!("{shown} cannot be opened ({e})"))?;
    let about = real.metadata().map_err(|e| format!("{shown} cannot be opened ({e})"))?;
    if about.is_dir() {
        return Ok(real);
    }
    if !about.is_file() {
        return Err(format!("{shown} is no folder and no document"));
    }
    let named = |path: &Path| runs(&path.file_name().unwrap_or_default().to_string_lossy(), "");
    // On disks from other systems every file may be run, so what is in it counts too.
    let may_run = about.permissions().mode() & 0o111 != 0;
    if named(path) || named(&real) || may_run && begins_as_program(&real) {
        return Err(format!(
            "{shown} is a program or a script, and only folders and documents are opened; open_app starts an app"
        ));
    }
    Ok(real)
}

fn begins_as_program(file: &Path) -> bool {
    let mut first = [0u8; 4];
    let read = std::fs::File::open(file).and_then(|mut file| file.read(&mut first));
    // What cannot be read is not opened either.
    read.is_err() || first.starts_with(b"#!") || first == *b"\x7fELF"
}

/// The app that the person has chosen for this kind of file, else one that opens it.
fn opener(file: &Path) -> Option<Entry> {
    let of_system = |name: &str| {
        let beside = |dir: &PathBuf| std::fs::read_to_string(dir.with_file_name("mime").join(name)).ok();
        folders().iter().filter_map(beside).collect::<Vec<_>>().join("\n")
    };
    let kinds = if file.is_dir() {
        vec!["inode/directory".to_string()]
    } else {
        let kind = kind_of(&file.file_name()?.to_string_lossy(), &of_system("globs2"));
        // Most files without a known name are read as texts, if they are any.
        let kind = kind.or_else(|| std::fs::read_to_string(file).ok().map(|_| "text/plain".to_string()))?;
        wider(&kind, &of_system("subclasses"))
    };
    chosen_for(&kinds)
}

/// The app that the person has chosen for one of these kinds, the first ones first.
fn chosen_for(kinds: &[String]) -> Option<Entry> {
    let home = std::env::home_dir().unwrap_or_default();
    let own = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let mut lists = vec![own, PathBuf::from("/etc/xdg")];
    lists.extend(folders());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    // Each desktop can have choices of its own, which go before those for all.
    let mut names: Vec<_> =
        desktop.split(':').filter(|name| !name.is_empty()).map(|n| format!("{n}-mimeapps.list")).collect();
    names.push("mimeapps.list".into());
    let lists: Vec<String> = lists
        .iter()
        .flat_map(|dir| names.iter().map(|name| dir.join(name)))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    let all = installed();
    kinds.iter().find_map(|kind| {
        let of_person =
            lists.iter().filter_map(|list| chosen(kind, list)).find_map(|id| all.iter().find(|e| e.id == id));
        of_person.or_else(|| for_kind(&all, kind)).cloned()
    })
}

/// Open a folder or document that `openable` has let pass, in the app that is named or the one that the person has chosen.
pub fn open(path: &Path, with: Option<&str>, front: bool) -> Result<App, String> {
    let entry = match with {
        Some(name) => meant(name).ok_or_else(|| format!("no app called {name:?} is installed"))?,
        None => opener(path).ok_or_else(|| format!("no app is chosen for {}", path.display()))?,
    };
    start(&entry, Some(path), front)
}

/// Show a page of the web, in this app or the browser that the person has chosen.
pub fn open_url(url: &str, with: Option<&str>, front: bool) -> Result<App, String> {
    let kinds = ["x-scheme-handler/https", "x-scheme-handler/http", "text/html"].map(String::from);
    let entry = match with {
        Some(name) => meant(name).ok_or_else(|| format!("no app called {name:?} is installed"))?,
        None => chosen_for(&kinds).ok_or("no browser is chosen on this computer")?,
    };
    start(&entry, Some(Path::new(url)), front)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_that_has_just_begun_is_new_and_the_first_one_is_not() {
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        let (new, old) = (age(child.id()).unwrap(), age(1).unwrap());
        let _ = child.kill();
        let _ = child.wait();
        assert!(new < Duration::from_secs(2) && old > Duration::from_secs(60), "{new:?} {old:?}");
        assert_eq!(age(u32::MAX), None);
    }

    #[test]
    fn programs_and_scripts_are_not_opened_whatever_they_are_called() {
        let dir = std::env::temp_dir().join(format!("eyeline-open-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.sh")).unwrap();
        let file = |name: &str, text: &str, mode: u32| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        };
        let paper = file("paper.txt", "text", 0o755);
        assert_eq!(openable(&paper).unwrap(), paper.canonicalize().unwrap(), "from a disk where every file may run");
        assert!(openable(&dir.join("folder.sh")).is_ok());
        let script = file("paper", "#!/bin/sh\ntrue\n", 0o755);
        std::os::unix::fs::symlink(&script, dir.join("link.txt")).unwrap();
        for path in [script, file("a.desktop", "x", 0o644), file("b.AppImage", "x", 0o644), dir.join("link.txt")] {
            assert!(openable(&path).unwrap_err().contains("program or a script"), "{path:?}");
        }
        assert!(openable(Path::new("paper.txt")).unwrap_err().contains("absolute"));
        assert!(openable(Path::new("/dev/null")).unwrap_err().contains("no document"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

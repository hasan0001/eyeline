//! macOS: the window server's list for who owns which window, Accessibility for who has the keyboard.
//!
//! `NSWorkspace.frontmostApplication` is used for neither. It goes stale in a process without a main run
//! loop, and it keeps naming the previous app while Spotlight or another floating panel takes the keys.

use super::{App, Hit};
use crate::quiet::Rect;
use crate::quiet::ax::{Element, NO_VALUE, PERMISSION, Value, explain, trusted};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::{
    CFArray, CFBundle, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGEventSource, CGEventSourceStateID, CGEventType, CGMainDisplayID,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds,
    kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID,
};
use std::ffi::OsStr;
use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSApplicationLoad() -> objc2::runtime::Bool;
}

pub struct Window {
    pub number: i64,
    pub layer: i64,
    pub pid: u32,
    owner: Option<String>,
    pub bounds: Rect,
}

/// Take the events that macOS sends to every app, on the main thread and for good. It calls an app that does not
/// "Not Responding", and cannot ask it to quit. `end` is called when it does.
pub fn take_events(end: impl Fn() + 'static) -> ! {
    /// Work that the user waits for, while the Mac may still go to sleep. Without it App Nap slows down an app that
    /// has no window. NSActivityUserInitiatedAllowingIdleSystemSleep.
    const NO_NAP: u64 = 0x00EF_FFFF;
    let end = RcBlock::new(move |_: *mut AnyObject| end());
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let reason = CFString::from_static_str("answers the programs that see and use the screen");
        let busy: *mut AnyObject = msg_send![process, beginActivityWithOptions: NO_NAP, reason: as_object(&reason)];
        let _: *mut AnyObject = msg_send![busy, retain];
        let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let ending = CFString::from_static_str("NSApplicationWillTerminateNotification");
        let none = std::ptr::null_mut::<AnyObject>();
        let _: *mut AnyObject =
            msg_send![center, addObserverForName: as_object(&ending), object: none, queue: none, usingBlock: &*end];
        let _: () = msg_send![app, run];
    }
    // It comes back only when the app is told to stop, which nothing here does.
    std::process::exit(0)
}

/// The window server's list. With `OptionOnScreenOnly` it runs front to back.
pub fn windows(option: CGWindowListOption, relative_to: u32) -> Result<Vec<Window>, String> {
    let list = CGWindowListCopyWindowInfo(option, relative_to).ok_or("macOS did not list the open windows")?;
    // SAFETY: documented to be an array of dictionaries with CFString keys.
    let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(list) };
    let read = |w: CFRetained<CFDictionary<CFString, CFType>>| {
        let number = |key| w.get(key)?.downcast_ref::<CFNumber>()?.as_i64();
        let (n, layer, pid) =
            unsafe { (number(kCGWindowNumber)?, number(kCGWindowLayer)?, number(kCGWindowOwnerPID)?) };
        let owner = w.get(unsafe { kCGWindowOwnerName }).and_then(|v| Some(v.downcast_ref::<CFString>()?.to_string()));
        let mut bounds = CGRect::default();
        let written = w.get(unsafe { kCGWindowBounds })?;
        // SAFETY: made by the window server for exactly this call.
        unsafe { CGRectMakeWithDictionaryRepresentation(Some(written.downcast_ref()?), &mut bounds) };
        let bounds = Rect { x: bounds.origin.x, y: bounds.origin.y, w: bounds.size.width, h: bounds.size.height };
        Some(Window { number: n, layer, pid: pid as u32, owner, bounds })
    };
    Ok(list.to_vec().into_iter().filter_map(read).collect())
}

pub fn executable(pid: u32) -> Option<PathBuf> {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = unsafe { libc::proc_pidpath(pid as i32, path.as_mut_ptr().cast(), path.len() as u32) };
    (len > 0).then(|| OsStr::from_bytes(&path[..len as usize]).into())
}

fn bundle_id(bundle: &Path) -> Option<String> {
    let bundle = CFBundle::new(None, Some(&*CFURL::from_directory_path(bundle)?))?;
    Some(bundle.identifier()?.to_string())
}

/// Read from the running program's own bundle, so it is right for an app that started after eyeline.
fn app(pid: u32, name: Option<String>) -> Result<App, String> {
    let program = executable(pid);
    let bundle = program.as_deref().and_then(|p| p.ancestors().find(|p| p.extension() == Some("app".as_ref())));
    let bundle_id = bundle.and_then(bundle_id);
    let name = name
        .or_else(|| Some(bundle?.file_stem()?.to_str()?.to_string()))
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| format!("the app with process id {pid} has no name"))?;
    Ok(App { name, bundle_id, pid })
}

/// The app with this process id, named as the window server names it.
fn app_with_pid(pid: u32) -> Result<App, String> {
    let window = windows(CGWindowListOption::OptionAll, 0)?.into_iter().find(|w| w.pid == pid);
    app(pid, window.and_then(|w| w.owner))
}

fn owners(windows: impl Iterator<Item = Window>) -> impl Iterator<Item = App> {
    let mut seen = Vec::new();
    windows.filter_map(move |w| {
        let new = !seen.contains(&w.pid);
        seen.push(w.pid);
        new.then(|| app(w.pid, w.owner).ok())?
    })
}

/// A running app by name or bundle id, one with a visible window first.
pub fn running(name: &str) -> Result<Option<App>, String> {
    let visible = windows(CGWindowListOption::OptionOnScreenOnly, 0)?;
    let all = windows(CGWindowListOption::OptionAll, 0)?;
    let apps: Vec<App> = owners(visible.into_iter().chain(all)).collect();
    if let Some(app) = apps.iter().find(|app| app.is(name)) {
        return Ok(Some(app.clone()));
    }
    // Visual Studio Code, for one, calls itself Code once it runs.
    let id = installed(name).and_then(|path| bundle_id(&path));
    Ok(id.and_then(|id| apps.into_iter().find(|app| app.is(&id))))
}

/// Whether the app with this bundle id has a window on the screen.
pub fn on_screen(bundle_id: &str) -> bool {
    let id = CFString::from_str(bundle_id);
    // Asked of LaunchServices each time, so it is right without a main run loop too.
    let pids: Vec<i32> = autoreleasepool(|_| unsafe {
        let apps: *mut AnyObject =
            msg_send![class!(NSRunningApplication), runningApplicationsWithBundleIdentifier: as_object(&id)];
        let count: usize = msg_send![apps, count];
        let pid = |i| {
            let app: *mut AnyObject = msg_send![apps, objectAtIndex: i];
            msg_send![app, processIdentifier]
        };
        (0..count).map(pid).collect()
    });
    // Listing the windows costs a thousand times more, and mostly the app does not run.
    !pids.is_empty()
        && windows(CGWindowListOption::OptionOnScreenOnly, 0)
            .is_ok_and(|all| all.iter().any(|w| pids.contains(&(w.pid as i32))))
}

/// Where the app with this name is installed.
fn installed(name: &str) -> Option<PathBuf> {
    autoreleasepool(|_| {
        let workspace: *mut AnyObject = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        let name = CFString::from_str(name);
        // CFString is NSString. The answer is an autoreleased NSString or nil.
        let path: *mut AnyObject = unsafe { msg_send![workspace, fullPathForApplication: as_object(&name)] };
        Some(unsafe { path.cast::<CFString>().as_ref() }?.to_string().into())
    })
}

pub fn is_installed(name: &str) -> bool {
    installed(name).is_some()
}

pub fn as_object(string: &CFString) -> &AnyObject {
    // SAFETY: CFString is toll-free bridged to NSString.
    unsafe { &*(string as *const CFString).cast() }
}

/// Where the app with this name or bundle id is installed.
pub fn place_of(name: &str) -> Result<PathBuf, String> {
    let by_id = || {
        autoreleasepool(|_| {
            let workspace: *mut AnyObject = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
            let id = CFString::from_str(name);
            let url: *mut AnyObject =
                unsafe { msg_send![workspace, URLForApplicationWithBundleIdentifier: as_object(&id)] };
            // CFURL is NSURL. The answer is autoreleased or nil.
            unsafe { url.cast::<CFURL>().as_ref() }?.to_file_path()
        })
    };
    installed(name).or_else(by_id).ok_or_else(|| format!("no app called {name:?} is installed"))
}

/// How long LaunchServices may take to say what came of a request.
const LAUNCH: Duration = Duration::from_secs(10);

/// Start the app at `with`, or show `what` in it, or in the app that is meant for `what`. Only with `front` does
/// the app come forward.
pub fn open(what: Option<&Path>, with: Option<&Path>, front: bool) -> Result<App, String> {
    show(what.map(url).transpose()?, with, front)
}

/// Show a page of the web, in this app or the default browser.
pub fn open_url(page: &str, with: Option<&Path>, front: bool) -> Result<App, String> {
    let page = CFURL::from_string(None, &CFString::from_str(page), None).ok_or("macOS does not take this url")?;
    show(Some(page), with, front)
}

fn show(what: Option<CFRetained<CFURL>>, with: Option<&Path>, front: bool) -> Result<App, String> {
    let (answer, answered) = mpsc::channel::<Result<i32, String>>();
    let told = RcBlock::new(move |app: *mut AnyObject, error: *mut AnyObject| {
        let result = if app.is_null() {
            let text: *mut AnyObject = unsafe { msg_send![error, localizedDescription] };
            // SAFETY: an NSString or nil, which is a CFString or null.
            Err(unsafe { text.cast::<CFString>().as_ref() }.map_or("macOS refused".into(), CFString::to_string))
        } else {
            Ok(unsafe { msg_send![app, processIdentifier] })
        };
        let _ = answer.send(result);
    });
    autoreleasepool(|_| unsafe {
        let how: *mut AnyObject = msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
        let _: () = msg_send![how, setActivates: Bool::new(front)];
        let _: () = msg_send![how, setAddsToRecentItems: Bool::NO];
        let _: () = msg_send![how, setPromptsUserIfNeeded: Bool::NO];
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let with = with.map(url).transpose()?;
        match (&what, &with) {
            (Some(what), Some(with)) => {
                let all = CFArray::from_objects(&[&**what]);
                let all: &AnyObject = &*(&*all as *const CFArray<CFURL>).cast();
                let _: () = msg_send![workspace, openURLs: all, withApplicationAtURL: as_url(with), configuration: how, completionHandler: &*told];
            }
            (Some(what), None) => {
                let _: () = msg_send![workspace, openURL: as_url(what), configuration: how, completionHandler: &*told];
            }
            (None, Some(with)) => {
                let _: () = msg_send![workspace, openApplicationAtURL: as_url(with), configuration: how, completionHandler: &*told];
            }
            (None, None) => return Err("nothing to open".into()),
        }
        Ok::<_, String>(())
    })?;
    let pid = answered.recv_timeout(LAUNCH).map_err(|_| "macOS did not say whether it opened".to_string())??;
    app_with_pid(pid as u32)
}

fn url(path: &Path) -> Result<CFRetained<CFURL>, String> {
    let url = if path.is_dir() { CFURL::from_directory_path(path) } else { CFURL::from_file_path(path) };
    url.ok_or_else(|| format!("{} is no path", path.display()))
}

fn as_url(url: &CFURL) -> &AnyObject {
    // SAFETY: CFURL is toll-free bridged to NSURL.
    unsafe { &*(url as *const CFURL).cast() }
}

/// Start an app, or ask one that is running for a window.
pub fn launch(name: &str, front: bool) -> Result<Option<App>, String> {
    open(None, Some(&place_of(name)?), front).map(Some).map_err(|e| format!("{name} could not be started ({e})"))
}

/// Endings of files that run something when they are opened.
const PROGRAMS: [&str; 21] = [
    "app",
    "command",
    "tool",
    "sh",
    "bash",
    "zsh",
    "csh",
    "fish",
    "py",
    "rb",
    "pl",
    "js",
    "jar",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "terminal",
    "pkg",
    "mpkg",
    "shortcut",
];

/// The folder or document at an absolute path. Programs and scripts are refused, because opening one runs it.
pub fn openable(path: &Path) -> Result<PathBuf, String> {
    let shown = path.display();
    if !path.is_absolute() {
        return Err(format!("{shown} is no absolute path, which starts with /"));
    }
    let real = path.canonicalize().map_err(|e| format!("{shown} cannot be opened ({e})"))?;
    let is_program =
        |path: &Path| path.extension().is_some_and(|end| PROGRAMS.iter().any(|known| end.eq_ignore_ascii_case(known)));
    let runs = real.metadata().is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0);
    if is_program(path) || is_program(&real) || runs {
        return Err(format!(
            "{shown} is a program or a script, and only folders and documents are opened; open_app starts an app"
        ));
    }
    Ok(real)
}

/// Whether an app shows a window, also one that others cover.
pub fn has_window(app: &App) -> bool {
    windows(CGWindowListOption::OptionOnScreenOnly, 0)
        .is_ok_and(|all| all.iter().any(|w| w.pid == app.pid && w.layer == 0))
}

/// Whether no window of another app lies over those of this one. Without any window it is as far up as it can be.
pub fn is_uppermost(app: &App) -> bool {
    let visible = windows(CGWindowListOption::OptionOnScreenOnly, 0).unwrap_or_default();
    let mut apps = visible.iter().filter(|w| w.layer == 0).map(|w| w.pid);
    apps.next().is_none_or(|first| first == app.pid || !apps.any(|pid| pid == app.pid))
}

/// The application that receives typed keys right now.
pub fn keyboard_target() -> Result<App, String> {
    match Element::system().element("AXFocusedApplication") {
        Ok(focused) => focused.pid().map_or_else(|code| Err(explain(code)), app_with_pid),
        // Electron and Chromium apps may leave this empty while they have the keyboard.
        Err(NO_VALUE) => {
            let on_screen = windows(CGWindowListOption::OptionOnScreenOnly, 0)?;
            let front = front_window(&on_screen, |w| Element::app(w.pid).is("AXFrontmost"), is_focused)?;
            app(front.pid, front.owner.clone())
        }
        Err(code) => Err(explain(code)),
    }
}

/// The app's keyboard focus is on this very window, as far as the app knows.
fn is_focused(window: &Window) -> bool {
    let focused = Element::app(window.pid).element("AXFocusedWindow");
    focused.is_ok_and(|w| w.frame().is_none_or(|frame| frame.is_near(&window.bounds)))
}

/// The window of the app in front, unless a window above it could have taken the keyboard: a floating panel
/// may do that while its app stays in the background.
fn front_window(
    front_to_back: &[Window],
    in_front: impl Fn(&Window) -> bool,
    focused: impl Fn(&Window) -> bool,
) -> Result<&Window, String> {
    let front = front_to_back.iter().position(|w| w.layer == 0 && in_front(w));
    let front = front.ok_or("macOS does not say which app has the keyboard")?;
    let (above, front) = (&front_to_back[..front], &front_to_back[front]);
    match above.iter().find(|w| w.pid != front.pid && focused(w)) {
        Some(panel) => {
            let name = |w: &Window| w.owner.clone().unwrap_or("an unnamed app".into());
            Err(format!("macOS does not say whether {} or {} has the keyboard", name(panel), name(front)))
        }
        None => Ok(front),
    }
}

/// `kCGMainMenuWindowLevel`, where the window server draws the menu bar of the app in front.
const MENU_BAR: i64 = 24;

/// AppKit counts from the bottom of the main display.
pub fn from_bottom(x: f64, y: f64) -> CGPoint {
    CGPoint { x, y: CGDisplayBounds(CGMainDisplayID()).size.height - y }
}

/// What a mouse press at a screen point would land on. The topmost window in the list is no answer: the Dock
/// keeps a clear window over the whole screen. AppKit asks the window server which one takes the press.
pub fn at(x: f64, y: f64) -> Result<Hit, String> {
    let number: isize = autoreleasepool(|_| unsafe {
        // Without this the answer is always 0. Repeated calls do nothing.
        NSApplicationLoad();
        msg_send![class!(NSWindow), windowNumberAtPoint: from_bottom(x, y), belowWindowWithWindowNumber: 0isize]
    });
    let window = windows(CGWindowListOption::OptionIncludingWindow, number as u32)?
        .into_iter()
        .find(|w| w.number == number as i64)
        .ok_or("macOS does not say which window is there")?;
    if window.layer == MENU_BAR && window.owner.as_deref() == Some("Window Server") {
        return Ok(Hit { app: keyboard_target()?, needs_front: false });
    }
    // The Dock, menus and floating panels take a press from the background. A helper that draws a window for
    // another app, such as the one behind Open and Save panels, can never be the app in front.
    let helper = executable(window.pid).is_some_and(|p| in_xpc_service(&p));
    Ok(Hit { app: app(window.pid, window.owner)?, needs_front: window.layer == 0 && !helper })
}

fn in_xpc_service(program: &Path) -> bool {
    program.ancestors().any(|p| p.extension() == Some("xpc".as_ref()))
}

/// Ask for the app to come forward. `activateWithOptions:` no longer works from a background process, so this
/// goes through Accessibility.
pub fn bring_forward(app: &App, point: Option<(f64, f64)>) -> Result<(), String> {
    if !trusted() {
        return Err(PERMISSION.into());
    }
    let element = Element::app(app.pid);
    let _ = element.set("AXHidden", Value::Yes(false));
    if let Err(code) = element.try_set("AXFrontmost", &Value::Yes(true)) {
        return Err(format!("{} cannot be brought forward ({})", app.name, explain(code)));
    }
    let main = || element.element("AXMainWindow").ok().or_else(|| element.elements("AXWindows").into_iter().next());
    // A window has no window of its own.
    let there = |p| element.at(p).map(|found| found.window().unwrap_or(found));
    // An app without a window still comes forward, with its menus.
    if let Some(window) = point.and_then(there).or_else(main) {
        let _ = window.set("AXMinimized", Value::Yes(false));
        let _ = window.set("AXMain", Value::Yes(true));
        let _ = window.perform("AXRaise");
    }
    Ok(())
}

/// A way to ask an app to come forward, and what it is called.
pub type Way = (&'static str, fn(&App));

/// Other ways to ask for that, for an app that did not follow. Which one macOS grants changes with its versions.
pub const WAYS_FORWARD: [Way; 2] = [("activation", activate), ("LaunchServices", open_again)];

fn activate(app: &App) {
    autoreleasepool(|_| unsafe {
        let pid = app.pid as i32;
        let running: *mut AnyObject =
            msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
        let _: Bool = msg_send![running, activateWithOptions: 0usize];
    });
}

fn open_again(app: &App) {
    let program = executable(app.pid);
    let bundle = program.as_deref().and_then(|p| p.ancestors().find(|p| p.extension() == Some("app".as_ref())));
    if let Some(bundle) = bundle {
        let _ = open(None, Some(bundle), true);
    }
}

/// What the app itself says about being in front, if it says anything.
pub fn says_front(app: &App) -> Option<bool> {
    Element::app(app.pid).says("AXFrontmost")
}

/// The app of the uppermost window that says so.
pub fn says_it_is_front() -> Option<App> {
    let visible = windows(CGWindowListOption::OptionOnScreenOnly, 0).ok()?;
    owners(visible.into_iter().filter(|w| w.layer == 0)).find(|app| says_front(app) == Some(true))
}

/// How long ago somebody last used the mouse or keyboard.
pub fn hands_off() -> Duration {
    // kCGAnyInputEventType
    let any = CGEventType(u32::MAX);
    let seconds = CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, any);
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX)
}

/// How often a key and a mouse button went down since the Mac started, as its input devices report it. Keys that are
/// only held with others, such as Shift, do not count.
pub fn presses() -> [u32; 2] {
    let count = |kind| CGEventSource::counter_for_event_type(CGEventSourceStateID::HIDSystemState, kind);
    let buttons = [CGEventType::LeftMouseDown, CGEventType::RightMouseDown, CGEventType::OtherMouseDown];
    [count(CGEventType::KeyDown), buttons.map(count).into_iter().fold(0, u32::wrapping_add)]
}

/// Before real keys: whether they could reach a password field. macOS always knows.
pub fn may_be_secret() -> bool {
    secure_input()
}

/// A password field somewhere has the keyboard.
pub fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_is_only_held_with_others_makes_no_key_press() {
        use objc2_core_graphics::CGEvent;
        // Made, not sent.
        let kind = |key| CGEvent::r#type(CGEvent::new_keyboard_event(None, key, true).as_deref());
        let (a, shift, command, option, control) = (0, 56, 55, 58, 59);
        assert_eq!(kind(a), CGEventType::KeyDown);
        assert_eq!([shift, command, option, control].map(kind), [CGEventType::FlagsChanged; 4]);
    }

    #[test]
    fn an_installed_app_is_found_by_name_and_a_path_is_not_a_name() {
        let id = |name| installed(name).and_then(|path| bundle_id(&path));
        assert_eq!(id("textedit").as_deref(), Some("com.apple.TextEdit"));
        assert!(installed("No Such App").is_none() && installed("../../tmp/x").is_none());
    }

    #[test]
    fn only_folders_and_documents_that_are_there_are_opened() {
        let here = std::env::temp_dir().join(format!("eyeline-openable-{}", std::process::id()));
        std::fs::create_dir_all(here.join("Some.app")).unwrap();
        let file = |name: &str| {
            std::fs::write(here.join(name), "x").unwrap();
            here.join(name)
        };
        let (note, script, tool) = (file("note.txt"), file("run.command"), file("tool"));
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink(&script, here.join("innocent.txt")).unwrap();
        assert!(openable(&here).is_ok() && openable(&note).is_ok());
        for bad in
            [script, tool, here.join("Some.app"), here.join("innocent.txt"), here.join("gone"), "note.txt".into()]
        {
            assert!(openable(&bad).is_err(), "{}", bad.display());
        }
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn a_silent_front_app_has_the_keyboard_unless_a_panel_above_it_may_have_taken_it() {
        let window = |pid, layer, owner: &str| Window {
            number: 0,
            layer,
            pid,
            owner: Some(owner.into()),
            bounds: Rect::default(),
        };
        let screen = [window(5, 3, "Palette"), window(6, 0, "Notes"), window(7, 0, "Editor"), window(8, 0, "Mail")];
        let keys = |in_front: u32, focused: &[u32]| {
            front_window(&screen, |w| w.pid == in_front, |w| focused.contains(&w.pid)).map(|w| w.pid)
        };
        assert_eq!(keys(7, &[]), Ok(7));
        let doubt = keys(7, &[5]).unwrap_err();
        assert!(doubt.contains("Palette") && doubt.contains("Editor"), "{doubt}");
        // The front app's own windows and what lies behind them take nothing from it.
        assert_eq!(keys(7, &[7, 8]), Ok(7));
        // A panel is no ordinary window, and somebody has to be in front.
        assert!(keys(5, &[]).is_err() && keys(9, &[]).is_err());
    }
}

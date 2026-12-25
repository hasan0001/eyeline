//! Which application is where on this desktop: who has the keyboard, who owns the window at a point,
//! and how to bring a running one to the front. Whatever the system cannot say is an error, never a guess.

// The input tests use a fake desktop, and a build without input asks for less.
#![cfg_attr(any(test, not(feature = "input")), allow(dead_code, unused_imports))]

use serde::Serialize;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[cfg(any(not(target_os = "macos"), test))]
mod documents;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod entries;
#[cfg(windows)]
mod hands;
#[cfg(target_os = "linux")]
mod hands_linux;
#[cfg_attr(target_os = "macos", path = "apps/macos.rs")]
#[cfg_attr(windows, path = "apps/windows.rs")]
#[cfg_attr(target_os = "linux", path = "apps/linux.rs")]
mod os;

#[cfg(all(windows, test))]
pub use os::app_of;
#[cfg(windows)]
pub use os::{
    Window, class, executable, frame, handle, is_out_of_reach, move_pointer, open, open_page, open_url, openable,
    out_of_reach, pid_of, pointer, popups, rect, sending, use_objects, wide, window_at, windows,
};
#[cfg(target_os = "linux")]
pub use os::{age, executable, open, open_url, openable, sending};
#[cfg(target_os = "macos")]
pub use os::{as_object, executable, from_bottom, on_screen, open, open_url, openable, place_of, take_events, windows};
pub use os::{at, hands_off, has_window, is_installed, keyboard_target, may_be_secret, presses, running, secure_input};

/// Where `presses` has the keys and where the mouse buttons.
pub const KEYS: usize = 0;
pub const BUTTONS: usize = 1;
/// Whether `presses` has the agent's own presses in it. Only macOS does not tell them apart.
pub const COUNTS_OURS: bool = cfg!(target_os = "macos");

/// Right before the agent uses the mouse or keyboard.
#[cfg(target_os = "macos")]
pub fn sending() {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct App {
    pub name: String,
    /// macOS bundle identifier, for example `com.apple.Notes`. On Windows the name of an app from the store, or else the
    /// file name of the program without its ending. Everything that belongs to Eyeline has the one of its bar.
    pub bundle_id: Option<String>,
    pub pid: u32,
}

impl App {
    /// Whether `name` is this app's name or bundle id, ignoring case.
    pub fn is(&self, name: &str) -> bool {
        let same = |known: &str| known.trim().to_lowercase() == name.trim().to_lowercase();
        same(&self.name) || self.bundle_id.as_deref().is_some_and(same)
    }
}

/// What a mouse press at a point would land on.
#[derive(Clone, Debug)]
pub struct Hit {
    pub app: App,
    /// The press reaches the app but does not bring it forward, so it has to be in front first.
    pub needs_front: bool,
}

/// How long an app may take to come forward; switching to another Space takes most of a second.
pub const RAISE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long one way to bring an app forward may take before the next is tried.
const NEXT_WAY: Duration = Duration::from_millis(200);
/// How long the window order may lag behind the keyboard focus.
const ORDER_SETTLE: Duration = Duration::from_millis(300);

/// Bring a running app to the front, with its window at `point` if it has one there, and return once it has
/// the keyboard. An error means that it does not.
pub fn raise(app: &App, point: Option<(f64, f64)>, go_on: &dyn Fn() -> bool) -> Result<(), String> {
    let stopped = || Err(format!("{} was not brought to the front, because nobody wants it any more", app.name));
    if !go_on() {
        return stopped();
    }
    os::bring_forward(app, point)?;
    let (began, mut asked, mut way) = (Instant::now(), Instant::now(), "Accessibility");
    let mut ways = os::WAYS_FORWARD.iter();
    let mut in_front_since = None;
    loop {
        match keyboard_target() {
            // An app can have the keyboard on its way forward, and lose it again.
            Ok(now) if now.pid == app.pid && os::says_front(app) != Some(false) => {
                let since = *in_front_since.get_or_insert_with(Instant::now);
                let on_top = match point {
                    Some((x, y)) => at(x, y).is_ok_and(|hit| hit.app.pid == app.pid),
                    None => os::is_uppermost(app),
                };
                if on_top || since.elapsed() >= ORDER_SETTLE {
                    crate::trace(|| format!("{} came forward by {way} after {:?}", app.name, began.elapsed()));
                    return Ok(());
                }
            }
            other => {
                in_front_since = None;
                if began.elapsed() >= RAISE_TIMEOUT {
                    let why = other.map_or_else(|e| e, |now| format!("{} still has the keyboard", now.name));
                    crate::trace(|| format!("{} did not come forward ({why})", app.name));
                    return Err(format!("{} did not come to the front ({why})", app.name));
                }
                if asked.elapsed() >= NEXT_WAY
                    && let Some((name, ask)) = ways.next()
                {
                    crate::trace(|| format!("{} did not come forward by {way}: {other:?} has the keyboard", app.name));
                    ask(app);
                    (asked, way) = (Instant::now(), name);
                }
            }
        }
        sleep(Duration::from_millis(10));
        if !go_on() {
            return stopped();
        }
    }
}

/// The app that is in front, also while a floating panel of another one has the keyboard.
pub fn front() -> Option<App> {
    let keyboard = keyboard_target().ok();
    match keyboard.as_ref().map(os::says_front) {
        Some(Some(false)) => os::says_it_is_front().or(keyboard),
        _ => keyboard,
    }
}

/// How long a started app may take until it shows a window.
const WINDOW_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a started app may take until it is in front.
pub const START_TIMEOUT: Duration = Duration::from_secs(15);

/// Start an app that is not running, or give one that is a window. It is left alone as soon as `go_on` says no.
/// With `front` it has the keyboard afterwards, without it stays behind the others.
pub fn start(name: &str, front: bool, go_on: &dyn Fn() -> bool) -> Result<App, String> {
    let begun = os::launch(name, front)?;
    let Some(begun) = begun.filter(|_| !front) else { return in_front(name, go_on) };
    let began = Instant::now();
    while go_on() {
        // Some apps start without a window, such as those that live in the menu bar.
        if has_window(&begun) || began.elapsed() >= WINDOW_TIMEOUT {
            return Ok(begun);
        }
        sleep(Duration::from_millis(50));
    }
    Err(format!("{name} was started, and nobody waited for it"))
}

fn in_front(name: &str, go_on: &dyn Fn() -> bool) -> Result<App, String> {
    let began = Instant::now();
    while go_on() {
        let problem = match running(name)? {
            Some(app) => match raise(&app, None, go_on) {
                Ok(()) => return Ok(app),
                Err(e) => e,
            },
            None => "it has no window so far".into(),
        };
        if began.elapsed() >= START_TIMEOUT {
            return Err(format!("{name} was started but is not in front yet ({problem}); look at a new frame"));
        }
        sleep(Duration::from_millis(100));
    }
    Err(format!("{name} was started, but not brought to the front"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_named_by_name_or_bundle_id_in_any_case_but_never_by_part_of_a_name() {
        let notes = App { name: "Notes".into(), bundle_id: Some("com.apple.Notes".into()), pid: 1 };
        assert!(notes.is("notes") && notes.is(" Notes ") && notes.is("COM.APPLE.NOTES"));
        assert!(!notes.is("Note") && !notes.is("Notes Helper") && !notes.is(""));
    }

    #[test]
    fn an_app_that_nobody_wants_any_more_is_not_brought_forward() {
        let app = App { name: "Notes".into(), bundle_id: None, pid: u32::MAX };
        assert!(raise(&app, None, &|| false).unwrap_err().contains("nobody wants it any more"));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_started_app_is_left_alone_as_soon_as_nobody_wants_it_any_more() {
        let asked = std::cell::Cell::new(0);
        let left = in_front("An App That Nobody Has", &|| {
            asked.set(asked.get() + 1);
            asked.get() < 3
        });
        assert!(left.unwrap_err().contains("not brought to the front"));
        assert_eq!(asked.get(), 3);
    }
}

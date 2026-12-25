//! The real apps of this Mac: which window is meant, what is at a place in it, and events for one app alone.

use super::menu::Shortcut;
use super::{Fault, Kind, Point, Rect, Target};
use crate::apps::{self, App, as_object, executable, windows};
use crate::input::{Button, How, Modifier, SCROLL_STEP, flag, keys, turned};
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::{CFBundle, CFRetained, CFString, CFURL};
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventType, CGWindowListOption};
use std::collections::VecDeque;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::thread::sleep;
use std::time::Duration;

pub use super::ax::{Element as Node, Value};

/// The first version of Chromium that takes a click sent to a window in the background, and of Electron with it.
const CLICKS_SINCE: u32 = 157;
const ELECTRON_CLICKS_SINCE: u32 = 46;
/// Apps that draw their own controls. Everything they do not tell is found out at the place itself.
const CANVAS: [&str; 3] = ["com.adobe.", "com.blackmagic-design.", "org.blenderfoundation."];
/// `kCGPopUpMenuWindowLevel`: where macOS puts the windows of open menus.
const OPEN_MENU: i64 = 101;
/// Between the press and the release of a click, as with the real mouse. A game that looks once in every picture it draws
/// has to see the button down.
const PRESS: Duration = Duration::from_millis(20);

/// Whether an event can be sent to one app alone, wherever the keyboard and the pointer are.
pub fn posts() -> bool {
    true
}

/// The key that goes with letters for commands such as Copy.
pub fn command() -> Modifier {
    Modifier::Meta
}

/// The app that shows folders.
pub fn files() -> &'static str {
    "Finder"
}

/// How many menus of an app come before its own. The first is the system's, with commands such as Shut Down.
pub fn system_menus() -> usize {
    1
}

/// Whether a control with this role can have a scroll bar.
pub fn may_scroll(role: &str) -> bool {
    role == "AXScrollArea"
}

/// How far one step of a scroll goes in this area.
pub fn step(_area: Rect) -> f64 {
    f64::from(SCROLL_STEP)
}

/// An app keeps the field that an action gave its keyboard to, so there is nothing to do before real keys.
pub fn settle(_pid: u32) -> bool {
    true
}

pub fn forget() {}

/// Whether this is a box that is open, with its list inside. On a Mac the list is a menu that is found by itself.
pub fn is_open_box(_node: &Node) -> bool {
    false
}

/// What one can choose in a box without opening it. On a Mac a click shows its menu, and that is quick enough.
pub fn choices(_node: &Node) -> Vec<String> {
    Vec::new()
}

pub fn choose(_node: &Node, _which: usize) -> Result<(), Fault> {
    Err(Fault::No("it has to be opened first".into()))
}

/// macOS keeps no app to itself.
pub fn may_use(_app: &App) -> Result<(), String> {
    Ok(())
}

pub fn may_look() -> Result<(), String> {
    if super::ax::trusted() { Ok(()) } else { Err(super::ax::PERMISSION.into()) }
}

/// The window of `app` that lies uppermost at a place, or without a place the one it works in.
pub fn target(app: &App, at: Option<Point>, kind: Kind) -> Result<Target, String> {
    let of_app = |which| Ok::<_, String>(windows(which, 0)?.into_iter().filter(|w| w.pid == app.pid && w.layer < 20));
    let of = |window: i64, frame| Target { app: app.clone(), window, frame, kind };
    if let Some(at) = at {
        let there = of_app(CGWindowListOption::OptionOnScreenOnly)?.find(|w| w.bounds.has(at));
        let there = there.ok_or_else(|| format!("{} has no window at that point", app.name))?;
        return Ok(of(there.number, there.bounds));
    }
    let Some(frame) = key_window(app.pid) else {
        // Its menus work all the same.
        let first = of_app(CGWindowListOption::OptionOnScreenOnly)?.find(|w| w.layer == 0);
        return Ok(first.map_or(of(0, Rect::default()), |w| of(w.number, w.bounds)));
    };
    let number = of_app(CGWindowListOption::OptionAll)?.find(|w| w.bounds.is_near(&frame)).map_or(0, |w| w.number);
    Ok(of(number, frame))
}

/// The window that this control lies in now, or for the item of an open menu the one from which it was opened.
pub fn target_of(node: &Node, listed: &Target) -> Option<Target> {
    let Some(window) = node.window() else { return Some(listed.clone()) };
    let (app, kind, frame) = (&listed.app, listed.kind, window.frame()?);
    let all = windows(CGWindowListOption::OptionAll, 0).ok()?;
    let window = all.into_iter().find(|w| w.pid == app.pid && w.bounds.is_near(&frame))?;
    Some(Target { app: app.clone(), window: window.number, frame, kind })
}

/// Where the window is that an app has the keyboard in, or would have if it were in front.
pub fn key_window(pid: u32) -> Option<Rect> {
    window(pid)?.frame()
}

/// The same window, as the app describes it.
pub fn window(pid: u32) -> Option<Node> {
    let app = Node::app(pid);
    let known = app.element("AXFocusedWindow").or_else(|_| app.element("AXMainWindow"));
    known.ok().or_else(|| app.elements("AXWindows").into_iter().next())
}

pub fn window_of(target: &Target) -> Option<Node> {
    let is_it = |window: &Node| window.frame().is_some_and(|frame| frame.is_near(&target.frame));
    window(target.app.pid)
        .filter(is_it)
        .or_else(|| Node::app(target.app.pid).elements("AXWindows").into_iter().find(is_it))
}

/// How a window was put away, if it was. macOS then keeps no picture of it that is still true.
pub fn put_away(target: &Target) -> Option<&'static str> {
    let minimised = || window_of(target).and_then(|window| window.says("AXMinimized")) == Some(true);
    if Node::app(target.app.pid).says("AXHidden") == Some(true) {
        Some("hidden")
    } else {
        minimised().then_some("minimised")
    }
}

pub fn window_frame(number: i64) -> Option<Rect> {
    let all = windows(CGWindowListOption::OptionIncludingWindow, number as u32).ok()?;
    all.into_iter().find(|w| w.number == number).map(|w| w.bounds)
}

/// Where the owner's pointer is.
pub fn pointer() -> Option<Point> {
    let at = CGEvent::location(Some(&*CGEvent::new(None)?));
    Some((at.x, at.y))
}

/// The control at a place in this very window, whatever covers it.
pub fn hit(target: &Target, at: Point) -> Option<Node> {
    let found = Node::app(target.app.pid).at(at)?;
    let window = found.window();
    let frame = window.as_ref().unwrap_or(&found).frame()?;
    frame.is_near(&target.frame).then_some(found)
}

/// Have a browser or an Electron app tell what its pages hold, or no longer. False if it does so already, or never.
pub fn switch_tree(pid: u32, kind: Kind, on: bool) -> bool {
    let electron = matches!(kind, Kind::Chromium { electron: true, .. });
    let name = if electron { "AXManualAccessibility" } else { "AXEnhancedUserInterface" };
    let app = Node::app(pid);
    app.is(name) != on && app.try_set(name, &Value::Yes(on)).is_ok()
}

/// Whether the page in this window has something in it by now.
pub fn has_page(target: &Target) -> bool {
    let mut open: VecDeque<_> = window_of(target).into_iter().collect();
    for _ in 0..200 {
        let Some(node) = open.pop_front() else { return false };
        let inside = node.elements("AXChildren");
        if node.text("AXRole").as_deref() != Some("AXWebArea") {
            open.extend(inside);
        } else if !inside.is_empty() {
            return true;
        }
    }
    false
}

pub fn focused(pid: u32) -> Option<Node> {
    Node::app(pid).element("AXFocusedUIElement").ok()
}

/// A menu that this app has open, for one that hangs on nothing in its window.
pub fn open_menu(pid: u32) -> Option<Node> {
    let is_menu = |node: &Node| node.text("AXRole").as_deref() == Some("AXMenu");
    let focused = || focused(pid).and_then(|node| if is_menu(&node) { Some(node) } else { node.parent() });
    let hangs = || Node::app(pid).elements("AXChildren").into_iter().find(is_menu);
    // Nothing in the app tells of the menu of a right click, but it lies in a window of its own.
    let lies = || {
        let on_top = windows(CGWindowListOption::OptionOnScreenOnly, 0).ok()?;
        let window = on_top.into_iter().find(|w| w.pid == pid && w.layer == OPEN_MENU)?;
        let item = Node::app(pid).at(window.bounds.middle())?;
        if is_menu(&item) { Some(item) } else { item.parent().filter(is_menu) }
    };
    let by_focus = focused().filter(is_menu).map(|menu| ("focus", menu));
    let (way, menu) = by_focus.or_else(|| Some(("app", hangs()?))).or_else(|| Some(("window", lies()?)))?;
    crate::trace(|| format!("an open menu was found by the {way}"));
    Some(menu)
}

pub fn menu_bar(pid: u32) -> Option<Node> {
    Node::app(pid).element("AXMenuBar").ok()
}

pub fn kind(app: &App) -> Kind {
    let id = app.bundle_id.as_deref().unwrap_or_default();
    if id.starts_with("com.apple.Safari") {
        return Kind::Safari;
    }
    if CANVAS.iter().any(|maker| id.starts_with(maker)) {
        return Kind::Canvas;
    }
    let program = executable(app.pid);
    let bundle = program.as_deref().and_then(|p| p.ancestors().find(|p| p.extension() == Some("app".as_ref())));
    bundle.and_then(|bundle| engine(&bundle.join("Contents/Frameworks"))).unwrap_or(Kind::Native)
}

/// Whether an app shows its windows with Chromium, and which one.
fn engine(frameworks: &Path) -> Option<Kind> {
    let first = |version: &str| version.split('.').next()?.parse::<u32>().ok();
    let electron = frameworks.join("Electron Framework.framework");
    if electron.exists() {
        let version = CFURL::from_directory_path(electron).and_then(|url| CFBundle::new(None, Some(&url)));
        let version =
            version.and_then(|b| b.value_for_info_dictionary_key(Some(&CFString::from_str("CFBundleVersion"))));
        let version = version.and_then(|v| first(&v.downcast_ref::<CFString>()?.to_string()));
        let takes_clicks = version.is_some_and(|v| v >= ELECTRON_CLICKS_SINCE);
        return Some(Kind::Chromium { takes_clicks, electron: true });
    }
    let all = std::fs::read_dir(frameworks).ok()?.filter_map(Result::ok).map(|entry| entry.path());
    let mut ours = all.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(" Framework.framework")));
    ours.find_map(|framework| {
        let versions = std::fs::read_dir(framework.join("Versions")).ok()?.filter_map(Result::ok);
        let newest = versions
            .filter_map(|v| v.file_name().into_string().ok())
            .filter(|v| v.split('.').count() == 4)
            .filter_map(|v| first(&v))
            .max()?;
        Some(Kind::Chromium { takes_clicks: newest >= CLICKS_SINCE, electron: false })
    })
}

/// A click for this window alone, wherever the pointer is and whatever covers the place.
pub fn click(target: &Target, at: Point, button: Button, nth: u32, modifiers: &[Modifier]) -> Result<(), String> {
    static NUMBER: AtomicI64 = AtomicI64::new(1);
    let number = NUMBER.fetch_add(1, Relaxed);
    let (down, up) = match button {
        Button::Left => (CGEventType::LeftMouseDown, CGEventType::LeftMouseUp),
        Button::Right => (CGEventType::RightMouseDown, CGEventType::RightMouseUp),
        Button::Middle => (CGEventType::OtherMouseDown, CGEventType::OtherMouseUp),
    };
    let flags = modifiers.iter().fold(CGEventFlags::empty(), |all, m| all | flag(*m));
    let send = |kind, nth: u32| {
        let event = window_event(kind, target, at, nth, number).ok_or("macOS made no mouse event")?;
        name_window(&event, target.window);
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post_to_pid(target.app.pid as i32, Some(&event));
        Ok::<_, String>(())
    };
    send(CGEventType::MouseMoved, 0)?;
    send(down, nth)?;
    sleep(PRESS);
    send(up, nth)
}

fn name_window(event: &CGEvent, window: i64) {
    let set = |field| CGEvent::set_integer_value_field(Some(event), field, window);
    set(CGEventField::MouseEventWindowUnderMousePointer);
    set(CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent);
}

/// An event that names its window and the place in it, which AppKit reads instead of looking for the window itself.
/// Its location must stay as it is: setting that writes the place on the screen over the one in the window.
fn window_event(kind: CGEventType, target: &Target, at: Point, nth: u32, number: i64) -> Option<CFRetained<CGEvent>> {
    // A window of another app has no height here, so AppKit turns the place over on the main display instead. The app
    // turns it back on its window.
    let inside = apps::from_bottom(at.0 - target.frame.x, at.1 - target.frame.y);
    let (kind, window) = (kind.0 as usize, target.window as isize);
    let pressure = if kind == CGEventType::MouseMoved.0 as usize { 0f32 } else { 1f32 };
    autoreleasepool(|_| {
        let event: *mut AnyObject = unsafe {
            msg_send![
                class!(NSEvent),
                mouseEventWithType: kind,
                location: inside,
                modifierFlags: 0usize,
                timestamp: uptime(),
                windowNumber: window,
                context: null_mut::<AnyObject>(),
                eventNumber: number as isize,
                clickCount: nth as isize,
                pressure: pressure
            ]
        };
        let event: *const CGEvent = unsafe { msg_send![event, CGEvent] };
        // SAFETY: the event belongs to the NSEvent, which the pool keeps until the copy is made.
        CGEvent::new_copy(unsafe { event.as_ref() })
    })
}

/// Seconds since the Mac started, as every event counts them.
fn uptime() -> f64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut now) };
    now.tv_sec as f64 + now.tv_nsec as f64 / 1e9
}

/// Put text where the owner's next paste takes it from.
pub fn copy(text: &str) {
    // `NSPasteboardTypeString`
    let (text, kind) = (CFString::from_str(text), CFString::from_static_str("public.utf8-plain-text"));
    autoreleasepool(|_| unsafe {
        let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![board, clearContents];
        let _: Bool = msg_send![board, setString: as_object(&text), forType: as_object(&kind)];
    });
}

/// Whether some key of this keyboard gives `c`.
pub fn has_key(c: char) -> bool {
    keys::press_for(c, false, false).is_some()
}

pub fn character(pid: u32, c: char) -> Result<(), String> {
    let press = keys::press_for(c, false, false).ok_or_else(|| format!("no key on this keyboard gives {c:?}"))?;
    send_key(pid, press.code, if press.shift { CGEventFlags::MaskShift } else { CGEventFlags::empty() })
}

/// A key for this app alone, whatever has the keyboard.
pub fn key(pid: u32, name: &str, modifiers: &[Modifier]) -> Result<(), String> {
    let mut flags = modifiers.iter().fold(CGEventFlags::empty(), |all, m| all | flag(*m));
    if let Some(code) = keys::code(name) {
        return send_key(pid, code, flags);
    }
    let mut chars = name.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return Err(format!("unknown key {name:?}")) };
    let shortcut = modifiers.iter().any(|m| *m != Modifier::Shift);
    let press = keys::press_for(c, shortcut, modifiers.contains(&Modifier::Meta));
    let press = press.ok_or_else(|| format!("no key on this keyboard gives {c:?}, so nothing was pressed"))?;
    if press.shift {
        flags |= CGEventFlags::MaskShift;
    }
    send_key(pid, press.code, flags)
}

fn send_key(pid: u32, code: u16, flags: CGEventFlags) -> Result<(), String> {
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, code, down).ok_or("macOS did not make a key event")?;
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post_to_pid(pid as i32, Some(&event));
    }
    Ok(())
}

pub fn wheel(target: &Target, at: Point, dx: i32, dy: i32) -> Result<(), String> {
    CGEvent::post_to_pid(target.app.pid as i32, Some(&*wheel_event(target, at, dx, dy)?));
    Ok(())
}

/// Only a mouse event can be made for a window, so one becomes the turn of a wheel.
fn wheel_event(target: &Target, at: Point, dx: i32, dy: i32) -> Result<CFRetained<CGEvent>, String> {
    let event = window_event(CGEventType::MouseMoved, target, at, 0, 0).ok_or("macOS made no scroll event")?;
    let turn = turned(dx, dy, &[])?;
    CGEvent::set_type(Some(&event), CGEventType::ScrollWheel);
    for field in [
        CGEventField::ScrollWheelEventIsContinuous,
        CGEventField::ScrollWheelEventDeltaAxis1,
        CGEventField::ScrollWheelEventDeltaAxis2,
        CGEventField::ScrollWheelEventPointDeltaAxis1,
        CGEventField::ScrollWheelEventPointDeltaAxis2,
    ] {
        CGEvent::set_integer_value_field(Some(&event), field, CGEvent::integer_value_field(Some(&turn), field));
    }
    for field in [CGEventField::ScrollWheelEventFixedPtDeltaAxis1, CGEventField::ScrollWheelEventFixedPtDeltaAxis2] {
        CGEvent::set_double_value_field(Some(&event), field, CGEvent::double_value_field(Some(&turn), field));
    }
    name_window(&event, target.window);
    Ok(event)
}

/// Open a folder or a document without a window of its own coming forward, unless `front` asks for that.
pub fn open(path: &Path, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    let path = apps::openable(path)?;
    let with = match app {
        Some(name) => Some(apps::place_of(name)?),
        None if path.is_dir() => Some(apps::place_of("com.apple.finder")?),
        None => None,
    };
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let app = apps::open(Some(&path), with.as_deref(), front)?;
    Ok((app, How::Done))
}

/// Open a page of the web in a new tab of this app, or of the default browser.
pub fn open_url(url: &str, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    let with = app.map(apps::place_of).transpose()?;
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    Ok((apps::open_url(url, with.as_deref(), front)?, How::Done))
}

impl Node {
    /// The keys of a menu item, if it has any.
    pub fn shortcut(&self) -> Option<Shortcut> {
        let names = ["AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXMenuItemCmdVirtualKey"];
        let found = self.many(&names).ok()?;
        let held = found[1].number().unwrap_or_default() as u32;
        let key = match found[0].text().filter(|c| !c.is_empty()) {
            Some(c) => super::menu::key_name(&c),
            None => keys::name(found[2].number()? as u16)?.to_string(),
        };
        Some(Shortcut { key, shift: held & 1 != 0, alt: held & 2 != 0, ctrl: held & 4 != 0, meta: held & 8 == 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            app: App { name: "Editor".into(), bundle_id: None, pid: 1 },
            window: 77,
            frame: Rect { x: 100.0, y: 50.0, w: 400.0, h: 300.0 },
            kind: Kind::Native,
        }
    }

    #[test]
    fn a_step_of_the_wheel_moves_as_far_in_a_window_as_under_the_real_mouse() {
        // Made, not sent.
        for event in [wheel_event(&target(), (150.0, 80.0), 1, 3), turned(1, 3, &[])] {
            let event = event.unwrap();
            let (precise, down, right) = autoreleasepool(|_| unsafe {
                let read: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: &*event];
                let precise: Bool = msg_send![read, hasPreciseScrollingDeltas];
                let (down, right): (f64, f64) = (msg_send![read, scrollingDeltaY], msg_send![read, scrollingDeltaX]);
                (precise.as_bool(), -down, -right)
            });
            assert_eq!((precise, down, right), (true, 120.0, 40.0));
        }
        let at = CGEvent::location(Some(&*wheel_event(&target(), (150.0, 80.0), 0, 1).unwrap()));
        assert_eq!((at.x, at.y), (50.0, 30.0));
    }

    #[test]
    fn an_event_for_a_window_names_it_and_the_place_in_it() {
        // Made, not sent.
        let event = window_event(CGEventType::LeftMouseDown, &target(), (150.0, 80.0), 2, 5).unwrap();
        assert_eq!(CGEvent::r#type(Some(&event)), CGEventType::LeftMouseDown);
        let read = |field| CGEvent::integer_value_field(Some(&event), field);
        assert_eq!(read(CGEventField::MouseEventClickState), 2);
        let window: isize = autoreleasepool(|_| unsafe {
            let read: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: &*event];
            msg_send![read, windowNumber]
        });
        // The app counts from the top of its window, however high the screen is.
        let at = CGEvent::location(Some(&event));
        assert_eq!((window, at.x, at.y), (77, 50.0, 30.0));
    }

    #[test]
    fn a_browser_and_an_electron_app_are_told_apart_and_dated() {
        let here = std::env::temp_dir().join(format!("eyeline-engine-mac-{}", std::process::id()));
        let make = |path: &str| std::fs::create_dir_all(here.join(path)).unwrap();
        assert_eq!(engine(&here), None);
        make("Browser Framework.framework/Versions/159.0.1.2");
        assert_eq!(engine(&here), Some(Kind::Chromium { takes_clicks: true, electron: false }));
        make("Electron Framework.framework");
        assert_eq!(engine(&here), Some(Kind::Chromium { takes_clicks: false, electron: true }));
        std::fs::remove_dir_all(here).unwrap();
    }
}

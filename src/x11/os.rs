//! What an X server tells and does. Every question goes through one connection.

use super::layout::Layout;
use crate::quiet::Rect;
use std::os::fd::{AsFd, AsRawFd};
use std::sync::LazyLock;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::shape::{ConnectionExt as _, SK};
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, InputFocus, KeyButMask, MapState, Window as Id,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

/// How a client is asked to come forward: by a program that acts for the person, such as a task bar.
const FOR_THE_PERSON: u32 = 2;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST_STACKING,
        _NET_ACTIVE_WINDOW,
        _NET_WM_PID,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_FRAME_EXTENTS,
        _GTK_FRAME_EXTENTS,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        UTF8_STRING,
    }
}

pub struct X {
    pub to: RustConnection,
    pub root: Id,
    atoms: Atoms,
}

/// A window as its owner knows it, with its title bar.
#[derive(Clone, Debug)]
pub struct Window {
    pub number: Id,
    pub pid: u32,
    pub frame: Rect,
    pub is_hidden: bool,
    /// A panel or the desktop itself, and no window of an app.
    pub is_shell: bool,
}

/// The one connection for questions. On Wayland there may be an X server too, but it knows of a few windows only.
pub fn x() -> Result<&'static X, String> {
    static X: LazyLock<Result<X, String>> = LazyLock::new(open);
    X.as_ref().map_err(Clone::clone)
}

/// Another connection, for a thread that waits for events.
pub fn open() -> Result<X, String> {
    let connect = || -> Result<X, Box<dyn std::error::Error>> {
        let (to, screen) = x11rb::connect(None)?;
        let root = to.setup().roots[screen].root;
        let atoms = Atoms::new(&to)?.reply()?;
        to.xkb_use_extension(1, 0)?.reply()?;
        Ok(X { root, atoms, to })
    };
    connect().map_err(|e| format!("the X server does not answer ({e})"))
}

/// What the person hears when something needs the real mouse or keyboard there.
pub const WAYLAND: &str = "on a Wayland desktop Eyeline cannot use the real mouse and keyboard; it can only use what an \
                           app offers by itself, such as its buttons and fields";

/// Whether this session runs on Wayland, where no program is told of the windows of the others.
pub fn is_wayland() -> bool {
    static WAYLAND: LazyLock<bool> = LazyLock::new(|| {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        set("WAYLAND_DISPLAY") || std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland")
    });
    *WAYLAND
}

/// Wait until something can be read there, but no longer than that.
pub fn wait_for(from: &impl AsFd, time: Duration) {
    let mut ask = libc::pollfd { fd: from.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // Rounded up, so that the last part of a millisecond is not spent asking again and again.
    unsafe { libc::poll(&mut ask, 1, time.as_millis() as i32 + 1) };
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("the X server refused ({e})")
}

impl X {
    /// Comes back when the server has gone, as it does when the person logs out.
    pub fn wait_until_gone(&self) {
        while self.to.wait_for_event().is_ok() {}
    }

    fn numbers(&self, window: Id, what: Atom) -> Vec<u32> {
        let asked = self.to.get_property(false, window, what, AtomEnum::ANY, 0, 4096);
        let answer = asked.ok().and_then(|asked| asked.reply().ok());
        answer.and_then(|answer| answer.value32().map(Iterator::collect)).unwrap_or_default()
    }

    fn bytes(&self, window: Id, what: Atom) -> Option<Vec<u8>> {
        let answer = self.to.get_property(false, window, what, AtomEnum::ANY, 0, 1024).ok()?.reply().ok()?;
        (!answer.value.is_empty()).then_some(answer.value)
    }

    /// The number that the server has for a name.
    pub fn atom(&self, name: &str) -> Result<Atom, x11rb::errors::ReplyError> {
        Ok(self.to.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    /// Whether something draws all windows together, for which the server keeps each of them whole.
    pub fn is_composited(&self) -> bool {
        let owner = || Some(self.to.get_selection_owner(self.atom("_NET_WM_CM_S0").ok()?).ok()?.reply().ok()?.owner);
        owner().is_some_and(|owner| owner != 0)
    }

    /// The two names in WM_CLASS: that of this window, and that of its program.
    pub fn class(&self, window: Id) -> Option<(String, String)> {
        let both = self.bytes(window, AtomEnum::WM_CLASS.into())?;
        let mut names = both.split(|b| *b == 0).map(|name| String::from_utf8_lossy(name).into_owned());
        Some((names.next()?, names.next()?))
    }

    pub fn title(&self, window: Id) -> Option<String> {
        let title =
            self.bytes(window, self.atoms._NET_WM_NAME).or_else(|| self.bytes(window, AtomEnum::WM_NAME.into()));
        title.map(|title| String::from_utf8_lossy(&title).into_owned())
    }

    /// The program that a window is of. The server knows that itself. What a window says of its program is asked only
    /// where the server is too old for it.
    pub fn pid(&self, window: Id) -> Option<u32> {
        let ask = [ClientIdSpec { client: window, mask: ClientIdMask::LOCAL_CLIENT_PID }];
        let known = self.to.res_query_client_ids(&ask).ok().and_then(|asked| asked.reply().ok());
        let known = known.and_then(|known| known.ids.first()?.value.first().copied()).filter(|pid| *pid != 0);
        known.or_else(|| self.numbers(window, self.atoms._NET_WM_PID).first().copied())
    }

    /// Where a window lies, without what its app draws around it.
    fn inner(&self, window: Id) -> Option<Rect> {
        let size = self.to.get_geometry(window).ok()?.reply().ok()?;
        let at = self.to.translate_coordinates(window, self.root, 0, 0).ok()?.reply().ok()?;
        let (x, y) = (f64::from(at.dst_x), f64::from(at.dst_y));
        Some(Rect { x, y, w: size.width.into(), h: size.height.into() })
    }

    /// The part of the screen that a person sees as this window.
    pub fn frame(&self, window: Id) -> Option<Rect> {
        let inner = self.inner(window)?;
        let sides = |what| match self.numbers(window, what)[..] {
            [left, right, top, bottom, ..] => Some([left, right, top, bottom].map(f64::from)),
            _ => None,
        };
        // An app that draws its own title bar has a shadow around it, and any other one a frame.
        let grown = |[left, right, top, bottom]: [f64; 4]| Rect {
            x: inner.x - left,
            y: inner.y - top,
            w: inner.w + left + right,
            h: inner.h + top + bottom,
        };
        let shadow = sides(self.atoms._GTK_FRAME_EXTENTS).map(|sides| sides.map(|side| -side));
        Some(shadow.or_else(|| sides(self.atoms._NET_FRAME_EXTENTS)).map_or(inner, grown))
    }

    /// The window right on the screen that this one lies in, and where its corner is.
    pub fn outermost(&self, window: Id) -> Option<(Id, (f64, f64))> {
        let mut here = window;
        for _ in 0..20 {
            let above = self.to.query_tree(here).ok()?.reply().ok()?.parent;
            if above == self.root || above == 0 {
                let inner = self.inner(here)?;
                return Some((here, (inner.x, inner.y)));
            }
            here = above;
        }
        None
    }

    /// Every window of an app, front to back.
    pub fn windows(&self) -> Vec<Window> {
        let mut all = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        all.reverse();
        all.into_iter().filter_map(|number| self.window(number)).collect()
    }

    fn window(&self, number: Id) -> Option<Window> {
        let kinds = self.numbers(number, self.atoms._NET_WM_WINDOW_TYPE);
        let shell = [self.atoms._NET_WM_WINDOW_TYPE_DESKTOP, self.atoms._NET_WM_WINDOW_TYPE_DOCK];
        Some(Window {
            number,
            pid: self.pid(number)?,
            frame: self.frame(number)?,
            is_hidden: self.numbers(number, self.atoms._NET_WM_STATE).contains(&self.atoms._NET_WM_STATE_HIDDEN),
            is_shell: kinds.iter().any(|kind| shell.contains(kind)),
        })
    }

    /// The program that would get a click at a place of the screen, whatever kind of window it has there, and the window.
    pub fn at(&self, x: i32, y: i32) -> Option<(Id, u32)> {
        let all = self.to.query_tree(self.root).ok()?.reply().ok()?.children;
        let clients = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        let there = |window: &Id| {
            let shown = self.to.get_window_attributes(*window).ok()?.reply().ok()?;
            let lies = self.to.get_geometry(*window).ok()?.reply().ok()?;
            let (left, top) = (x - i32::from(lies.x), y - i32::from(lies.y));
            // Some windows let clicks through, in parts or whole.
            let takes = self.to.shape_get_rectangles(*window, SK::INPUT).ok()?.reply().ok()?;
            let hits = takes.rectangles.iter().any(|r| {
                let (from_x, from_y) = (i32::from(r.x), i32::from(r.y));
                (from_x..from_x + i32::from(r.width)).contains(&left)
                    && (from_y..from_y + i32::from(r.height)).contains(&top)
            });
            (shown.map_state == MapState::VIEWABLE && hits).then_some(())
        };
        let top = all.into_iter().rev().find(|window| there(window).is_some())?;
        // The window manager puts the windows of apps into frames of its own.
        let mut open = vec![top];
        for _ in 0..60 {
            let Some(window) = open.pop() else { break };
            if clients.contains(&window) {
                return Some((window, self.pid(window)?));
            }
            let inside = self.to.query_tree(window).ok().and_then(|asked| asked.reply().ok());
            open.extend(inside.into_iter().flat_map(|inside| inside.children));
        }
        Some((top, self.pid(top)?))
    }

    /// The program that gets the keys, and its window if it has one.
    pub fn keyboard(&self) -> Option<u32> {
        let focus = self.to.get_input_focus().ok()?.reply().ok()?.focus;
        let nobody = [u32::from(InputFocus::NONE), InputFocus::POINTER_ROOT.into(), self.root];
        let active = || self.active();
        let window = if nobody.contains(&focus) { active()? } else { focus };
        self.pid(window)
    }

    /// The window in front.
    pub fn active(&self) -> Option<Id> {
        self.numbers(self.root, self.atoms._NET_ACTIVE_WINDOW).first().copied().filter(|window| *window != 0)
    }

    /// Ask the window manager to bring a window to the front, also one that was put away.
    pub fn activate(&self, window: Id) -> Result<(), String> {
        let now = x11rb::CURRENT_TIME;
        let data = [FOR_THE_PERSON, now, self.active().unwrap_or_default(), 0, 0];
        let ask = ClientMessageEvent::new(32, window, self.atoms._NET_ACTIVE_WINDOW, data);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.to.send_event(false, self.root, to, ask).map_err(failed)?;
        self.to.flush().map_err(failed)
    }

    pub fn pointer(&self) -> Option<(i32, i32)> {
        let at = self.to.query_pointer(self.root).ok()?.reply().ok()?;
        Some((at.root_x.into(), at.root_y.into()))
    }

    /// Where the displays lie, the main one first.
    pub fn monitors(&self) -> Result<Vec<(i32, i32, u32, u32)>, String> {
        let asked = self.to.randr_get_monitors(self.root, true).map_err(failed)?;
        let mut all = asked.reply().map_err(failed)?.monitors;
        all.sort_by_key(|monitor| !monitor.primary);
        Ok(all.iter().map(|m| (m.x.into(), m.y.into(), m.width.into(), m.height.into())).collect())
    }

    pub fn layout(&self) -> Result<Layout, String> {
        let about = self.to.setup();
        let (first, last) = (about.min_keycode, about.max_keycode);
        let keys = self.to.get_keyboard_mapping(first, last - first + 1).map_err(failed)?;
        let state = self.to.xkb_get_state(xkb::ID::USE_CORE_KBD.into()).map_err(failed)?;
        let (keys, state) = (keys.reply().map_err(failed)?, state.reply().map_err(failed)?);
        let caps_lock = u16::from(state.mods) & u16::from(KeyButMask::LOCK) != 0;
        let (each, gives) = (keys.keysyms_per_keycode.into(), keys.keysyms);
        Ok(Layout { first, each, gives, group: u8::from(state.group).into(), caps_lock })
    }

    /// Have a key that the keyboard does not have give this, in every layout and with or without Shift.
    pub fn lend(&self, key: u8, number: u32) -> Result<(), String> {
        self.to.change_keyboard_mapping(1, key, 2, &[number; 2]).map_err(failed)?.check().map_err(failed)
    }

    /// Do something with the real mouse or keyboard. `what` is the number of the event, `which` the key or button.
    pub fn send(&self, what: u8, which: u8, (x, y): (i16, i16)) -> Result<(), String> {
        crate::apps::sending();
        let sent = self.to.xtest_fake_input(what, which, x11rb::CURRENT_TIME, self.root, x, y, 0);
        // Whether it arrived is known only from the answer.
        sent.map_err(failed)?.check().map_err(failed)
    }
}

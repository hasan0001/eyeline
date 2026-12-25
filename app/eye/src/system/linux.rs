//! Linux, through X11. On a Wayland desktop that is XWayland, which GNOME, KDE, Sway and the others start by themselves.
//!
//! Wayland itself does not let a program place its windows or keep them above others. The extension that does, layer-shell, is
//! missing on GNOME, which most people have. X11 works on all of them, so there is only one way here instead of two.
//!
//! What only shows something is not managed by the window manager, as menus and tooltips are not: it lies above all others,
//! takes no keyboard, and is where it has been put. Whatever takes the keyboard is an ordinary window without a frame,
//! because only the window manager can give the keyboard to it.

use super::{area_of, attributes, blue_first, is_page, lines, solid, theme};
use crate::look::Taste;
use crate::panel::{Piece, Shown};
use crate::place::{Rect, Screen};
use parts::Tell;
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tiny_skia::{Pixmap, PremultipliedColorU8};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::platform::x11::{EventLoopBuilderExtX11, WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyError;
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, EventMask,
    GrabMode, ImageFormat, InputFocus, ModMask, PropMode, Rectangle, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CARDINAL,
        _GTK_WORKAREAS_D0,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST_STACKING,
        _NET_CURRENT_DESKTOP,
        _NET_WM_CM_S0,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WORKAREA,
        RESOURCE_MANAGER,
    }
}

/// A connection of our own beside winit's, which does not show the way to its one.
struct Link {
    server: RustConnection,
    root: u32,
    atoms: Atoms,
    /// The device through which programs click, and the one that clicked last.
    robot: Option<u16>,
    clicked: Mutex<Option<u16>>,
}

static LINK: LazyLock<Option<Link>> = LazyLock::new(|| {
    Link::new().inspect_err(|problem| eprintln!("The X server does not answer as it should: {problem}")).ok()
});

/// Whether somebody mixes the windows. Without that nothing can shine through, and nothing can have soft edges.
static MIXES: AtomicBool = AtomicBool::new(false);

fn look_who_mixes(server: &RustConnection, atoms: &Atoms) -> Outcome<()> {
    let owner = server.get_selection_owner(atoms._NET_WM_CM_S0)?.reply()?.owner;
    MIXES.store(owner != x11rb::NONE, Ordering::Relaxed);
    Ok(())
}

/// What lies above all others now, from the lowest to the highest.
static ABOVE: Mutex<BTreeMap<Piece, u32>> = Mutex::new(BTreeMap::new());

fn above() -> MutexGuard<'static, BTreeMap<Piece, u32>> {
    ABOVE.lock().unwrap_or_else(PoisonError::into_inner)
}

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

impl Link {
    fn new() -> Outcome<Link> {
        let (server, number) = x11rb::connect(None)?;
        let root = server.setup().roots[number].root;
        let atoms = Atoms::new(&server)?.reply()?;
        shape::query_version(&server)?.reply()?;
        look_who_mixes(&server, &atoms)?;
        let mut link = Link { server, root, atoms, robot: None, clicked: Mutex::new(None) };
        // Without it the eye works too, but cannot tell who clicks.
        if let Err(problem) = link.know_the_robot() {
            eprintln!("Clicks of the engine look like those of the person: {problem}");
        }
        link.server.flush()?;
        Ok(link)
    }

    fn know_the_robot(&mut self) -> Outcome<()> {
        self.server.xinput_xi_query_version(2, 2)?.reply()?;
        const ALL: u16 = 0;
        let devices = self.server.xinput_xi_query_device(ALL)?.reply()?;
        let is_robot = |info: &&xinput::XIDeviceInfo| {
            info.type_ == xinput::DeviceType::SLAVE_POINTER && String::from_utf8_lossy(&info.name).contains("XTEST")
        };
        self.robot = devices.infos.iter().find(is_robot).map(|info| info.deviceid);
        const MASTERS: u16 = 1;
        let mask = vec![xinput::XIEventMask::RAW_BUTTON_PRESS];
        self.server.xinput_xi_select_events(self.root, &[xinput::EventMask { deviceid: MASTERS, mask }])?.check()?;
        Ok(())
    }

    /// Reads what the server has told until now, so that nothing piles up.
    fn listen(&self) {
        while let Ok(Some(event)) = self.server.poll_for_event() {
            match event {
                Event::XinputRawButtonPress(press) => {
                    *self.clicked.lock().unwrap_or_else(PoisonError::into_inner) = Some(press.sourceid);
                }
                Event::Error(error) => eprintln!("The X server refuses something: {error:?}"),
                _ => {}
            }
        }
    }

    fn numbers(&self, window: u32, name: u32) -> Vec<u32> {
        let ask = || -> Outcome<Vec<u32>> {
            let answer = self.server.get_property(false, window, name, AtomEnum::ANY, 0, 1024)?.reply()?;
            Ok(answer.value32().map(Iterator::collect).unwrap_or_default())
        };
        ask().unwrap_or_default()
    }

    /// The server keeps the picture as the ground of the window and paints it again itself whenever it has to.
    fn put(&self, window: u32, picture: &Pixmap, depth: u8, piece: Piece, mixes: bool) -> Outcome<()> {
        let (width, height) = (picture.width() as u16, picture.height() as u16);
        let (pixmap, tool) = (self.server.generate_id()?, self.server.generate_id()?);
        self.server.create_pixmap(depth, pixmap, window, width, height)?;
        self.server.create_gc(tool, pixmap, &CreateGCAux::new())?;
        let mut bytes = if mixes { blue_first(picture) } else { hard(picture) };
        if self.server.setup().image_byte_order == xproto::ImageOrder::MSB_FIRST {
            bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot.reverse());
        }
        // A request has a largest size.
        let row = usize::from(width) * 4;
        let rows = ((self.server.maximum_request_bytes() - 64) / row).clamp(1, usize::from(u16::MAX));
        for (at, part) in bytes.chunks(rows * row).enumerate() {
            let (y, high) = ((at * rows) as i16, (part.len() / row) as u16);
            self.server.put_image(ImageFormat::Z_PIXMAP, pixmap, tool, width, high, 0, y, 0, depth, part)?;
        }
        self.server.change_window_attributes(window, &ChangeWindowAttributesAux::new().background_pixmap(pixmap))?;
        self.server.free_gc(tool)?;
        self.server.free_pixmap(pixmap)?;
        if !piece.is_plain() {
            // Clicks go to what one sees, and not to its shadow. The mark is only a line, and what is inside of it is seen too.
            let seen = rectangles(if piece == Piece::Mark { lines(picture) } else { solid(picture) });
            let solid = if piece.is_only_seen() { &[][..] } else { &seen };
            let (set, order) = (shape::SO::SET, xproto::ClipOrdering::YX_BANDED);
            self.server.shape_rectangles(set, shape::SK::INPUT, order, window, 0, 0, solid)?;
            if mixes {
                self.server.shape_mask(set, shape::SK::BOUNDING, window, 0, 0, x11rb::NONE)?;
            } else {
                self.server.shape_rectangles(set, shape::SK::BOUNDING, order, window, 0, 0, &seen)?;
            }
        }
        Ok(())
    }
}

fn rectangles(parts: Vec<[u16; 4]>) -> Vec<Rectangle> {
    let rectangle = |[x, y, width, height]: [u16; 4]| Rectangle { x: x as i16, y: y as i16, width, height };
    parts.into_iter().map(rectangle).collect()
}

/// The window manager keeps its windows, and so the menu, below those that it does not manage.
pub const MENU_IS_BELOW: bool = true;

pub fn prepare<T>(builder: &mut EventLoopBuilder<T>) {
    builder.with_x11();
}

pub struct Pane {
    window: Window,
    number: u32,
    depth: u8,
    piece: Piece,
    picture: Option<Pixmap>,
    is_there: bool,
    /// It was not fully there when it was shown last.
    is_faint: bool,
    /// How `MIXES` was then.
    is_mixed: bool,
}

/// These get the keyboard from the window manager. The menu too: then a click elsewhere takes it away, and so closes it. The dark
/// screen does not, since no panel may lie above it. It takes the keyboard itself.
fn is_managed(piece: Piece) -> bool {
    (piece.takes_keys() && piece != Piece::Lesson) || piece == Piece::Menu
}

impl Pane {
    pub fn new(events: &ActiveEventLoop, piece: Piece, taste: Taste) -> Result<Pane, String> {
        let link = LINK.as_ref().ok_or("the X server does not answer")?;
        let attributes =
            attributes(piece, taste).with_name("Eyeline", "eyeline").with_override_redirect(!is_managed(piece));
        let kind = match piece {
            Piece::Start | Piece::Intro => WindowType::Normal,
            // Window managers that lay windows side by side leave these alone.
            Piece::Field | Piece::Menu => WindowType::Dialog,
            Piece::Submenu => WindowType::PopupMenu,
            _ => WindowType::Notification,
        };
        let window = events
            .create_window(attributes.with_x11_window_type(vec![kind]))
            .map_err(|error| format!("the X server gives no window: {error}"))?;
        let number = match window.window_handle().map_err(|error| error.to_string())?.as_raw() {
            RawWindowHandle::Xlib(handle) => handle.window as u32,
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            _ => return Err("not a window of X11".into()),
        };
        // The window comes over winit's connection and may not have arrived when we ask for it over ours.
        let asks = || link.server.get_geometry(number).ok()?.reply().ok();
        let shape = (0..50).find_map(|_| {
            asks().or_else(|| {
                std::thread::sleep(Duration::from_millis(2));
                None
            })
        });
        let depth = shape.ok_or("the X server does not know the window")?.depth;
        let pane =
            Pane { window, number, depth, piece, picture: None, is_there: false, is_faint: false, is_mixed: false };
        if is_managed(piece) && !piece.is_plain() {
            let atoms = &link.atoms;
            let state = [atoms._NET_WM_STATE_ABOVE, atoms._NET_WM_STATE_SKIP_TASKBAR, atoms._NET_WM_STATE_SKIP_PAGER];
            let _ =
                link.server.change_property32(PropMode::REPLACE, number, atoms._NET_WM_STATE, AtomEnum::ATOM, &state);
        }
        Ok(pane)
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    /// The pixels of a point there. The window of the first start can be moved to another screen by its title.
    pub fn dots(&self, screen: &Screen) -> f64 {
        if self.piece.is_plain() && self.is_there { self.window.scale_factor() } else { screen.dots }
    }

    /// It has to be drawn again although it has not changed.
    pub fn is_stale(&self) -> bool {
        self.is_mixed != MIXES.load(Ordering::Relaxed)
    }

    pub fn show(&mut self, picture: Option<Pixmap>, shown: &Shown) {
        let Some(link) = LINK.as_ref() else { return };
        let is_new = picture.is_some();
        if picture.is_some() {
            self.picture = picture;
        }
        if let Err(problem) = self.send(link, is_new, shown) {
            eprintln!("The X server did not take a picture: {problem}");
        }
        link.listen();
    }

    fn send(&mut self, link: &Link, is_new: bool, shown: &Shown) -> Outcome<()> {
        let Some(picture) = &self.picture else { return Ok(()) };
        self.is_mixed = MIXES.load(Ordering::Relaxed);
        // Not every desktop knows how to show a whole window fainter, so its picture is made fainter. Where nobody mixes, it
        // would only become darker.
        let paler = (shown.opacity < 1.0 && self.is_mixed).then(|| faint(picture, shown.opacity));
        if is_new || paler.is_some() || self.is_faint {
            link.put(self.number, paler.as_ref().unwrap_or(picture), self.depth, self.piece, self.is_mixed)?;
        }
        self.is_faint = paler.is_some();
        let (x, y) = shown.screen.far((shown.rect.x, shown.rect.y));
        let (x, y) = (x.round() as i32, y.round() as i32);
        let (width, height) = (picture.width(), picture.height());
        let mut place = ConfigureWindowAux::new().width(width).height(height);
        // The person can move the first window. It stays where they put it.
        if !(self.piece.is_plain() && self.is_there) {
            place = place.x(x).y(y);
        }
        if is_managed(self.piece) {
            // Otherwise the window manager looks for a place of its own.
            let mut hints = WmSizeHints::new();
            hints.position = Some((WmSizeHintsSpecification::UserSpecified, x, y));
            hints.size = Some((WmSizeHintsSpecification::ProgramSpecified, width as i32, height as i32));
            (hints.min_size, hints.max_size) =
                (Some((width as i32, height as i32)), Some((width as i32, height as i32)));
            hints.set_normal_hints(&link.server, self.number)?;
        }
        link.server.configure_window(self.number, &place)?;
        link.server.clear_area(false, self.number, 0, 0, 0, 0)?;
        if !self.is_there {
            self.is_there = true;
            if !is_managed(self.piece) {
                above().insert(self.piece, self.number);
                raise(&link.server)?;
            }
            // All that has been said about the window has to be there before it is seen. winit has to show it: whatever it has
            // not shown itself, it hides again as soon as it hears of it.
            link.server.sync()?;
            self.window.set_visible(true);
        }
        link.server.flush()?;
        Ok(())
    }

    /// Above all others again.
    pub fn forward(&mut self) {
        if is_managed(self.piece) {
            return self.window.focus_window();
        }
        if let Some(link) = LINK.as_ref() {
            let _ = raise(&link.server);
        }
    }

    pub fn hide(&mut self) {
        if self.piece == Piece::Lesson
            && let Some(link) = LINK.as_ref()
            && self.window.has_focus()
        {
            // Back to the window in which they were.
            let front = link.numbers(link.root, link.atoms._NET_ACTIVE_WINDOW).first().copied();
            let to = front.filter(|window| *window != x11rb::NONE).unwrap_or(InputFocus::POINTER_ROOT.into());
            let _ = link.server.set_input_focus(InputFocus::POINTER_ROOT, to, x11rb::CURRENT_TIME);
            let _ = link.server.flush();
        }
        (self.is_there, self.picture) = (false, None);
        above().remove(&self.piece);
        self.window.set_visible(false);
    }

    /// False when it has to be tried again: the window manager may not have seen the window yet.
    pub fn take_keys(&mut self) -> bool {
        self.window.set_ime_allowed(self.piece.takes_keys());
        if is_managed(self.piece) {
            self.window.focus_window();
        } else if let Some(link) = LINK.as_ref() {
            let _ = link.server.set_input_focus(InputFocus::POINTER_ROOT, self.number, x11rb::CURRENT_TIME);
            let _ = link.server.flush();
        }
        self.window.has_focus()
    }

    /// The server has the picture.
    pub fn paint(&mut self) {}

    pub fn suit(&mut self, taste: Taste) {
        if self.piece.is_plain() {
            self.window.set_theme(Some(theme(taste)));
        }
    }
}

/// The pixels in full colour, without any that is half there.
fn hard(picture: &Pixmap) -> Vec<u8> {
    let full = |dot: &PremultipliedColorU8| {
        let dot = dot.demultiply();
        [dot.blue(), dot.green(), dot.red(), 255]
    };
    picture.pixels().iter().flat_map(full).collect()
}

fn faint(picture: &Pixmap, part: f32) -> Pixmap {
    let mut paler = picture.clone();
    let part = (part.clamp(0.0, 1.0) * 256.0) as u32;
    for byte in paler.data_mut() {
        *byte = ((u32::from(*byte) * part) >> 8) as u8;
    }
    paler
}

/// Puts ours above all others again, each above the one before it.
fn raise(server: &RustConnection) -> Result<(), ReplyError> {
    for window in above().values() {
        server.configure_window(*window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
    }
    Ok(server.flush()?)
}

pub fn screens(events: &ActiveEventLoop) -> Vec<Screen> {
    let first = events.primary_monitor();
    let areas = LINK.as_ref().map(areas).unwrap_or_default();
    let mut screens: Vec<(bool, Screen)> = Vec::new();
    for monitor in events.available_monitors() {
        let (place, size, scale) = (monitor.position(), monitor.size(), monitor.scale_factor());
        let whole = Rect::new(place.x.into(), place.y.into(), size.width.into(), size.height.into());
        let screen = Screen { whole, area: area_of(whole, &areas), unit: scale, dots: scale };
        screens.push((first.as_ref() != Some(&monitor), screen));
    }
    screens.sort_by_key(|(is_other, _)| *is_other);
    screens.into_iter().map(|(_, screen)| screen).collect()
}

/// What the panels leave free: with luck for each screen, otherwise one for all of them together.
fn areas(link: &Link) -> Vec<Rect> {
    let desktop = link.numbers(link.root, link.atoms._NET_CURRENT_DESKTOP).first().copied().unwrap_or(0) as usize;
    let rects = |numbers: Vec<u32>| -> Vec<Rect> {
        let rect = |&[x, y, width, height]: &[u32; 4]| {
            Rect::new((x as i32).into(), (y as i32).into(), width.into(), height.into())
        };
        numbers.as_chunks().0.iter().map(rect).collect()
    };
    let each = rects(link.numbers(link.root, link.atoms._GTK_WORKAREAS_D0));
    if !each.is_empty() {
        return each;
    }
    // One for each desktop.
    let all = rects(link.numbers(link.root, link.atoms._NET_WORKAREA));
    all.get(desktop).or(all.first()).copied().into_iter().collect()
}

/// Where the pointer is in the desktop.
pub fn pointer() -> Option<(f64, f64)> {
    let link = LINK.as_ref()?;
    let place = link.server.query_pointer(link.root).ok()?.reply().ok()?;
    Some((place.root_x.into(), place.root_y.into()))
}

/// Whether the click that has just been told comes from the engine and not from the person. The server tells everybody in the
/// same order, so after one more question to it the click is known here too.
pub fn is_own_click() -> bool {
    let Some(link) = LINK.as_ref() else { return false };
    let _ = link.server.get_input_focus().map(|cookie| cookie.reply());
    link.listen();
    let clicked = *link.clicked.lock().unwrap_or_else(PoisonError::into_inner);
    clicked.is_some() && clicked == link.robot
}

/// GNOME and the desktops made from it keep it there. KDE has a file of its own.
pub fn taste() -> Taste {
    let ask = |folder: &str, name: &str| -> String {
        let answer = Command::new("gsettings").args(["get", folder, name]).output();
        answer.map(|answer| String::from_utf8_lossy(&answer.stdout).trim().to_string()).unwrap_or_default()
    };
    let look = "org.gnome.desktop.interface";
    let is_kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|name| name.contains("KDE"));
    let dark = if is_kde {
        let folder = std::env::home_dir().unwrap_or_default().join(".config/kdeglobals");
        std::fs::read_to_string(folder).is_ok_and(|text| has_dark_colours(&text))
    } else {
        ask(look, "color-scheme").contains("dark") || ask(look, "gtk-theme").to_lowercase().contains("dark")
    };
    Taste {
        dark,
        contrast: ask("org.gnome.desktop.a11y.interface", "high-contrast") == "true",
        opaque: false,
        calm: ask(look, "enable-animations") == "false",
    }
}

fn has_dark_colours(settings: &str) -> bool {
    let name = settings.lines().find_map(|line| line.strip_prefix("ColorScheme="));
    name.is_some_and(|name| name.to_lowercase().contains("dark"))
}

/// X11 leaves it to each program. This is what GTK takes.
pub fn double_click() -> Duration {
    Duration::from_millis(400)
}

/// The program that is open already may come to the front, although the person has started this one.
pub fn let_the_other_forward() {}

/// Tells when a screen has come, gone or changed, and keeps ours above all others.
pub fn watch(tell: Tell<()>) {
    let _ = std::thread::Builder::new().name("screens".into()).spawn(move || {
        if let Err(problem) = listen(&tell) {
            eprintln!("Changes of the screens are not seen any more: {problem}");
        }
    });
}

fn listen(tell: &Tell<()>) -> Outcome<()> {
    let (server, number) = x11rb::connect(None)?;
    let root = server.setup().roots[number].root;
    let atoms = Atoms::new(&server)?.reply()?;
    let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    server.change_window_attributes(root, &mask)?.check()?;
    server.randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE)?;
    server.xfixes_query_version(5, 0)?.reply()?;
    let owners = xfixes::SelectionEventMask::SET_SELECTION_OWNER
        | xfixes::SelectionEventMask::SELECTION_WINDOW_DESTROY
        | xfixes::SelectionEventMask::SELECTION_CLIENT_CLOSE;
    server.xfixes_select_selection_input(root, atoms._NET_WM_CM_S0, owners)?;
    server.flush()?;
    loop {
        match server.wait_for_event()? {
            Event::PropertyNotify(change)
                if [atoms._NET_WORKAREA, atoms._GTK_WORKAREAS_D0, atoms.RESOURCE_MANAGER].contains(&change.atom) =>
            {
                tell(());
            }
            // Another window has come to the front.
            Event::PropertyNotify(change)
                if [atoms._NET_ACTIVE_WINDOW, atoms._NET_CLIENT_LIST_STACKING].contains(&change.atom) =>
            {
                raise(&server)?;
            }
            // Whoever mixes the windows has come or gone: they are drawn in another way now.
            Event::XfixesSelectionNotify(_) => {
                look_who_mixes(&server, &atoms)?;
                tell(());
            }
            Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => tell(()),
            _ => {}
        }
    }
}

/// How high the main screen is, in centimetres, as it says itself.
pub fn height() -> Option<f64> {
    let link = LINK.as_ref()?;
    let monitors = link.server.randr_get_monitors(link.root, true).ok()?.reply().ok()?.monitors;
    let main = monitors.iter().find(|monitor| monitor.primary).or(monitors.first())?;
    Some(f64::from(main.height_in_millimeters) / 10.0)
}

/// As the engine finds out. An X server is there on Wayland too, but it knows of a few windows only.
pub fn is_wayland() -> bool {
    let is_set = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
    is_set || std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland")
}

/// Tells of Esc wherever the keyboard is, until this is called with None.
pub fn hold_escape(tell: Option<Tell<()>>) {
    static HOLDS: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(is_over) = holds.take() {
        is_over.store(true, Ordering::Relaxed);
    }
    let Some(tell) = tell else { return };
    let is_over = Arc::new(AtomicBool::new(false));
    *holds = Some(is_over.clone());
    let _ = std::thread::Builder::new().name("escape".into()).spawn(move || {
        if let Err(problem) = wait_for_escape(&tell, &is_over) {
            eprintln!("Esc only works while the dark screen has the keyboard: {problem}");
        }
    });
}

fn wait_for_escape(tell: &Tell<()>, is_over: &AtomicBool) -> Outcome<()> {
    const ESCAPE: u32 = 0xff1b;
    // The key goes back when this connection ends.
    let (server, number) = x11rb::connect(None)?;
    let (setup, root) = (server.setup(), server.setup().roots[number].root);
    let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
    let keys = server.get_keyboard_mapping(first, count)?.reply()?;
    let is_escape = |signs: &[u32]| signs.contains(&ESCAPE);
    let signs = keys.keysyms.chunks_exact(usize::from(keys.keysyms_per_keycode).max(1));
    let codes: Vec<u8> = (first..=setup.max_keycode).zip(signs).filter(|(_, s)| is_escape(s)).map(|(c, _)| c).collect();
    // Not with Alt and the like: window managers hold those, and then the server refuses all of them together. Caps lock and num
    // lock count as held too.
    let is_held = |held: ModMask, code: u8| -> Outcome<()> {
        Ok(server.grab_key(false, root, held, code, GrabMode::ASYNC, GrabMode::ASYNC)?.check()?)
    };
    for code in codes {
        is_held(ModMask::default(), code)?;
        for lock in [ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            let _ = is_held(lock, code);
        }
    }
    while !is_over.load(Ordering::Relaxed) {
        if let Some(Event::KeyPress(_)) = server.poll_for_event()? {
            tell(());
        }
        // The dark screen is there for less than a minute.
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

/// Linux has no such place. The small window says what to do.
pub fn camera_settings() {}

pub fn visit(site: &str) {
    if is_page(site) {
        // It ends when the browser has taken the page. Somebody has to wait for that, or it stays as a dead program.
        if let Ok(mut opener) = Command::new("xdg-open").arg(site).spawn() {
            std::thread::spawn(move || opener.wait());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_colours_of_kde_are_known() {
        assert!(has_dark_colours("[General]\nColorScheme=BreezeDark\n"));
        assert!(!has_dark_colours("[General]\nColorScheme=BreezeLight\n"));
    }
}

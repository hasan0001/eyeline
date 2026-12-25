//! Linux. An X server says when something on the screen changes, and so does a Wayland desktop that shares its screen.
//! Nothing is copied while it stands still.

use super::Exit;
use super::shots::{Frame, FrameBufferPool, draw_pointer, to_rgba};
use crate::cast::{self, Cast};
use crate::encode::resize_rgba;
use crate::hub::ScreenGeom;
use crate::x11::{self, X, wait_for, x};
use std::cell::Cell;
use std::ops::ControlFlow::{self, Break, Continue};
use std::os::fd::{AsRawFd, OwnedFd};
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::NONE;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xfixes::{ConnectionExt as _, CursorNotifyMask};
use x11rb::protocol::xinput::{ConnectionExt as _, Device, EventMask, XIEventMask};
use x11rb::protocol::xproto::{ConnectionExt as _, Drawable, ImageFormat};

/// Every bit of every pixel.
const ALL: u32 = !0;

/// A display, by its place in the list of them.
pub struct Monitor {
    at: (i32, i32),
    size: (u32, u32),
}

/// Monitor `n` and where it is now.
pub fn display(n: usize) -> Result<(Monitor, ScreenGeom), String> {
    if x11::is_wayland() {
        // The person has chosen which display it is, and nobody tells where that lies.
        let (width, height) = cast::last_size().ok_or("nobody has looked at the screen yet")?;
        return Ok((Monitor { at: (0, 0), size: (width, height) }, ScreenGeom { x: 0, y: 0, width, height }));
    }
    let (x, y, width, height) = x()?.monitors()?.into_iter().nth(n).ok_or_else(|| format!("no monitor {n}"))?;
    Ok((Monitor { at: (x, y), size: (width, height) }, ScreenGeom { x, y, width, height }))
}

/// Have the screen of a Wayland session shared, which its person may have to allow first.
pub fn prepare() -> Result<(), String> {
    if x11::is_wayland() { cast::screen().map(|_| ()) } else { Ok(()) }
}

pub enum Recorder {
    Told(Box<Server>),
    Shared(Desktop),
}

impl Recorder {
    pub fn start(m: &Monitor, _size: (u32, u32), fps: u32, pool: &FrameBufferPool) -> Result<Recorder, String> {
        if x11::is_wayland() {
            let (cast, every) = (cast::screen()?, Duration::from_secs(1) / fps.max(1));
            return Ok(Recorder::Shared(Desktop { cast, every, next: Cell::new(Instant::now()), pool: pool.clone() }));
        }
        Server::start(m, fps, pool).map(|server| Recorder::Told(Box::new(server)))
    }

    pub fn next(&self, wait: Duration) -> ControlFlow<Result<Exit, String>, Option<Frame>> {
        let until = Instant::now() + wait;
        let looked = match self {
            Recorder::Told(server) => server.look(until),
            Recorder::Shared(desktop) => desktop.look(until),
        };
        looked.map_or_else(|e| Break(Err(e)), Continue)
    }
}

/// The screen that a desktop shares through its portal.
pub struct Desktop {
    cast: Arc<Cast>,
    every: Duration,
    next: Cell<Instant>,
    pool: FrameBufferPool,
}

impl Desktop {
    fn look(&self, until: Instant) -> Result<Option<Frame>, String> {
        let now = Instant::now();
        // Newer pictures take the place of older ones until the next one is wanted.
        if self.next.get() > now {
            std::thread::sleep(self.next.get().min(until).saturating_duration_since(now));
            if self.next.get() > Instant::now() {
                return Ok(None);
            }
        }
        let read = || {
            if !self.cast.pictures.wait(until.saturating_duration_since(Instant::now()))? {
                return Ok(None);
            }
            self.next.set(Instant::now() + self.every);
            let mut raw = self.pool.take(self.cast.size.0 as usize * self.cast.size.1 as usize * 4);
            Ok(self.cast.pictures.read(&mut raw)?.map(|(width, height)| Frame::new(width, height, raw)))
        };
        read().inspect_err(|_| cast::forget(&self.cast))
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        cast::let_go(self.cast.clone());
    }
}

/// The screen of an X server.
pub struct Server {
    x: X,
    shared: Option<Shared>,
    damage: u32,
    at: (i32, i32),
    size: (u32, u32),
    every: Duration,
    /// Something has changed since the last picture.
    changed: Cell<bool>,
    next: Cell<Instant>,
    pool: FrameBufferPool,
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("the X server stopped showing the screen ({e})")
}

impl Server {
    fn start(m: &Monitor, fps: u32, pool: &FrameBufferPool) -> Result<Server, String> {
        let x = x11::open()?;
        let damage = x.to.generate_id().map_err(failed)?;
        let begin = || -> Result<(), Box<dyn std::error::Error>> {
            x.to.damage_query_version(1, 1)?.reply()?;
            x.to.xfixes_query_version(5, 0)?.reply()?;
            x.to.damage_create(damage, x.root, ReportLevel::NON_EMPTY)?.check()?;
            x.to.xfixes_select_cursor_input(x.root, CursorNotifyMask::DISPLAY_CURSOR)?.check()?;
            // The pointer is no part of the screen, so its moves are told apart.
            x.to.xinput_xi_query_version(2, 2)?.reply()?;
            let moves = EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![XIEventMask::RAW_MOTION] };
            x.to.xinput_xi_select_events(x.root, &[moves])?.check()?;
            Ok(())
        };
        begin().map_err(failed)?;
        let shared = Shared::new(&x, m.size.0 as usize * m.size.1 as usize * 4);
        Ok(Server {
            x,
            shared,
            damage,
            at: m.at,
            size: m.size,
            every: Duration::from_secs(1) / fps.max(1),
            changed: Cell::new(true),
            next: Cell::new(Instant::now()),
            pool: pool.clone(),
        })
    }

    fn look(&self, until: Instant) -> Result<Option<Frame>, String> {
        loop {
            let now = Instant::now();
            // Changes gather until the next picture is wanted, so nobody has to hear of each of them.
            if self.next.get() > now {
                std::thread::sleep(self.next.get().min(until).saturating_duration_since(now));
            }
            while let Some(event) = self.x.to.poll_for_event().map_err(failed)? {
                if let Event::DamageNotify(_) = event {
                    self.x.to.damage_subtract(self.damage, NONE, NONE).map_err(failed)?;
                }
                self.changed.set(true);
            }
            self.x.to.flush().map_err(failed)?;
            let now = Instant::now();
            if self.changed.get() && self.next.get() <= now {
                self.changed.set(false);
                self.next.set(now + self.every);
                return self.take().map(Some);
            }
            if now >= until {
                return Ok(None);
            }
            if !self.changed.get() {
                wait_for(self.x.to.stream(), until - now);
            }
        }
    }

    fn take(&self) -> Result<Frame, String> {
        let (w, h) = self.size;
        let mut raw = self.pool.take(w as usize * h as usize * 4);
        pixels(&self.x, self.x.root, self.at, self.size, self.shared.as_ref(), &mut raw)?;
        let pointer = self.x.to.xfixes_get_cursor_image().map_err(failed)?.reply();
        if let Ok(p) = pointer {
            let x = i32::from(p.x) - i32::from(p.xhot) - self.at.0;
            let y = i32::from(p.y) - i32::from(p.yhot) - self.at.1;
            draw_pointer(&mut raw, self.size, &p.cursor_image, u32::from(p.width).max(1), (x, y));
        }
        Ok(Frame::new(w, h, raw))
    }
}

/// Copy a part of the screen or of a window, in RGBA.
fn pixels(
    x: &X,
    of: Drawable,
    at: (i32, i32),
    (w, h): (u32, u32),
    through: Option<&Shared>,
    raw: &mut Vec<u8>,
) -> Result<(), String> {
    let (left, top, width, height) = (at.0 as i16, at.1 as i16, w as u16, h as u16);
    let depth = if let Some(shared) = through {
        let kind = ImageFormat::Z_PIXMAP.into();
        let asked = x.to.shm_get_image(of, left, top, width, height, ALL, kind, shared.number, 0);
        let depth = asked.map_err(failed)?.reply().map_err(failed)?.depth;
        four_bytes(x, depth)?;
        to_rgba(shared.bytes(), w as usize * 4, (w, h), raw);
        depth
    } else {
        let asked = x.to.get_image(ImageFormat::Z_PIXMAP, of, left, top, width, height, ALL);
        let image = asked.map_err(failed)?.reply().map_err(failed)?;
        to_rgba(&image.data, w as usize * 4, (w, h), raw);
        image.depth
    };
    four_bytes(x, depth)
}

/// Whether a pixel takes four bytes, as on every screen of the last twenty years.
fn four_bytes(x: &X, depth: u8) -> Result<(), String> {
    let formats = &x.to.setup().pixmap_formats;
    let fits = formats.iter().any(|format| format.depth == depth && format.bits_per_pixel == 32);
    if fits { Ok(()) } else { Err(format!("this screen has {depth} bits of colour, which Eyeline cannot read")) }
}

/// Memory that the X server writes a picture into, so that it does not travel through the connection.
struct Shared {
    number: u32,
    at: NonNull<u8>,
    length: usize,
    _file: OwnedFd,
}

// SAFETY: the memory belongs to this alone, and is read only after the server has said that it has written.
unsafe impl Send for Shared {}

impl Shared {
    fn new(x: &X, length: usize) -> Option<Shared> {
        let number = x.to.generate_id().ok()?;
        x.to.shm_query_version().ok()?.reply().ok()?;
        let made = x.to.shm_create_segment(number, u32::try_from(length).ok()?, false).ok()?.reply().ok()?;
        let file: OwnedFd = made.shm_fd;
        let (may, how) = (libc::PROT_READ, libc::MAP_SHARED);
        let at = unsafe { libc::mmap(null_mut(), length, may, how, file.as_raw_fd(), 0) };
        let at = NonNull::new(at.cast::<u8>()).filter(|_| at != libc::MAP_FAILED)?;
        Some(Shared { number, at, length, _file: file })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping is this long and lives as long as this.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.length) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.at.as_ptr().cast(), self.length) };
    }
}

/// How long an app may take to draw the part of its window that was covered.
const DRAWS: Duration = Duration::from_millis(150);

/// The pixels of one window alone, whatever covers it.
pub fn window(number: i64, size: (u32, u32)) -> Result<(u32, u32, Vec<u8>), String> {
    if x11::is_wayland() {
        return Err("a Wayland session gives no picture of one window".into());
    }
    let (x, number) = (x()?, number as u32);
    let gone = "that window is gone";
    let frame = x.frame(number).ok_or(gone)?;
    let (outer, corner) = x.outermost(number).ok_or(gone)?;
    let picture = x.to.generate_id().map_err(failed)?;
    // From here on the server keeps the whole window, as a desktop that draws its windows together has it do always.
    let keep = || -> Result<(), Box<dyn std::error::Error>> {
        x.to.composite_query_version(0, 4)?.reply()?;
        x.to.composite_redirect_window(outer, Redirect::AUTOMATIC)?.check()?;
        Ok(())
    };
    keep().map_err(|e| format!("there is no picture of a window that is covered ({e})"))?;
    if !x.is_composited() {
        // What was covered until now is drawn only when the app is told, which has just happened.
        std::thread::sleep(DRAWS);
    }
    let at = ((frame.x - corner.0) as i32, (frame.y - corner.1) as i32);
    let (w, h) = (frame.w as u32, frame.h as u32);
    let mut raw = Vec::new();
    let named = x.to.composite_name_window_pixmap(outer, picture).map_err(failed)?.check();
    let taken = named.map_err(failed).and_then(|()| pixels(x, picture, at, (w, h), None, &mut raw));
    if let Ok(freed) = x.to.free_pixmap(picture) {
        freed.ignore_error();
    }
    if let Ok(done) = x.to.composite_unredirect_window(outer, Redirect::AUTOMATIC) {
        done.ignore_error();
    }
    let _ = x.to.flush();
    taken?;
    let mut small = Vec::new();
    resize_rgba(&mut fast_image_resize::Resizer::new(), (w, h, &raw), size, &mut small)?;
    Ok((size.0, size.1, small))
}

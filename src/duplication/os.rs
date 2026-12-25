//! One thread for each display that somebody watches. It sleeps until Windows has something new.

use super::pace::{Pace, Plan, plan};
use super::picture::{self, Pointer, Turn};
use crate::hub::lock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_ACCESSDENIED, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180,
    DXGI_MODE_ROTATION_ROTATE270, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    DXGI_OUTDUPL_POINTER_SHAPE_INFO, IDXGIAdapter, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::{Interface, Result as Asked};

/// The longest wait for something new, so that nobody who comes or goes waits longer than that.
const LONGEST: Duration = Duration::from_millis(100);
/// How long a display that cannot be watched at this moment is tried again.
const TRIES: Duration = Duration::from_secs(1);
/// How long the start may take.
const STARTS: Duration = Duration::from_secs(8);

/// Why the screen cannot be watched.
pub enum No {
    /// At this moment, for instance because Windows asks for the password of an administrator.
    Now(String),
    /// This display adapter does not do it.
    Ever(String),
}

/// The newest picture of the screen, on the graphics card and with the pointer drawn in.
pub struct Picture<'a> {
    pub device: &'a ID3D11Device,
    pub context: &'a ID3D11DeviceContext,
    pub pixels: &'a ID3D11Texture2D,
    /// As it lies there, before it is turned.
    pub size: (u32, u32),
    pub turn: Turn,
}

/// A place in the memory of the graphics card, or one that the processor can read.
pub fn texture(device: &ID3D11Device, (w, h): (u32, u32), readable: bool) -> Asked<ID3D11Texture2D> {
    let about = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if readable { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        // The video processor reads only from a place that could be drawn on.
        BindFlags: if readable { 0 } else { D3D11_BIND_RENDER_TARGET.0 as u32 },
        CPUAccessFlags: if readable { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut made = None;
    unsafe { device.CreateTexture2D(&about, None, Some(&mut made)) }?;
    made.ok_or_else(windows::core::Error::empty)
}

/// Read the pixels of a readable place, whose rows are `h` in number and lie as many bytes apart as `f` is told.
fn read<T>(
    context: &ID3D11DeviceContext,
    from: &ID3D11Texture2D,
    h: u32,
    f: impl FnOnce(&[u8], usize) -> T,
) -> Asked<T> {
    let mut there = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        context.Map(from, 0, D3D11_MAP_READ, 0, Some(&mut there))?;
        let stride = there.RowPitch as usize;
        // SAFETY: until it is given back, the place holds this many rows.
        let bytes = std::slice::from_raw_parts(there.pData.cast::<u8>().cast_const(), stride * h as usize);
        let done = f(bytes, stride);
        context.Unmap(from, 0);
        Ok(done)
    }
}

impl Picture<'_> {
    /// Copy the pixels out as a person sees them, in RGBA, and say how wide and high that is. `kept` is where they go
    /// through, and is used again the next time.
    pub fn read(&self, kept: &mut Option<ID3D11Texture2D>, raw: &mut Vec<u8>) -> Result<(u32, u32), String> {
        let size_of = |texture: &ID3D11Texture2D| {
            let mut about = D3D11_TEXTURE2D_DESC::default();
            unsafe { texture.GetDesc(&mut about) };
            (about.Width, about.Height)
        };
        let mut copy = || {
            if kept.as_ref().is_none_or(|kept| size_of(kept) != self.size) {
                *kept = Some(texture(self.device, self.size, true)?);
            }
            let Some(kept) = kept else { return Ok(()) };
            unsafe { self.context.CopyResource(&*kept, self.pixels) };
            read(self.context, kept, self.size.1, |bytes, stride| {
                picture::upright(self.turn, self.size, stride, bytes, raw);
            })
        };
        copy().map_err(|e: windows::core::Error| format!("the picture could not be read ({})", e.message()))?;
        Ok(self.turn.size(self.size))
    }
}

type Take = Box<dyn FnMut(&Picture) -> Result<(), String> + Send>;

/// What somebody who takes pictures and the thread tell each other.
#[derive(Default)]
struct Word {
    again: AtomicBool,
    end: Mutex<Option<Result<(), String>>>,
}

struct Taker {
    id: u64,
    pace: Pace,
    take: Take,
    word: Arc<Word>,
}

/// A display that is being watched.
struct Screen {
    monitor: u32,
    takers: Mutex<Vec<Taker>>,
}

static SCREENS: Mutex<Vec<Arc<Screen>>> = Mutex::new(Vec::new());

/// The pictures of a display for one who wants them. Dropping it ends them.
pub struct Stream {
    screen: Arc<Screen>,
    id: u64,
    word: Arc<Word>,
}

impl Stream {
    /// Hand every new picture of this display to `take`, at most `fps` in a second, and the first one at once.
    pub fn open(
        monitor: u32,
        fps: u32,
        take: impl FnMut(&Picture) -> Result<(), String> + Send + 'static,
    ) -> Result<Stream, No> {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let (id, word) = (LAST.fetch_add(1, SeqCst), Arc::<Word>::default());
        let taker = Taker { id, pace: Pace::new(fps), take: Box::new(take), word: word.clone() };
        let mut screens = lock(&SCREENS);
        let screen = match screens.iter().find(|screen| screen.monitor == monitor) {
            Some(watched) => {
                lock(&watched.takers).push(taker);
                watched.clone()
            }
            None => {
                let screen = Arc::new(Screen { monitor, takers: Mutex::new(vec![taker]) });
                let (tell, told) = sync_channel(1);
                let watched = screen.clone();
                let started = thread::Builder::new().name("screen".into()).spawn(move || watch(&watched, &tell));
                started.map_err(|e| No::Now(e.to_string()))?;
                told.recv_timeout(STARTS)
                    .unwrap_or_else(|_| Err(No::Now("Windows does not show the screen".into())))?;
                screens.push(screen.clone());
                screen
            }
        };
        Ok(Stream { screen, id, word })
    }

    /// Hand over the newest picture once more.
    pub fn again(&self) {
        self.word.again.store(true, SeqCst);
    }

    /// Set once no more pictures come: `Ok` when opening it again helps, because the display is another one by now.
    pub fn end(&self) -> Option<Result<(), String>> {
        lock(&self.word.end).clone()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        lock(&self.screen.takers).retain(|taker| taker.id != self.id);
    }
}

/// Watch a display until nobody wants its pictures any more, or until it is another one.
fn watch(screen: &Arc<Screen>, tell: &SyncSender<Result<(), No>>) {
    let mut desktop = match Desktop::open(screen.monitor) {
        Ok(desktop) => desktop,
        Err(no) => {
            let _ = tell.send(Err(no));
            return;
        }
    };
    // Only what has been asked for is still wanted.
    if tell.send(Ok(())).is_err() {
        return;
    }
    loop {
        match hand_out(screen, &desktop) {
            Plan::Rest(rest) => sleep(rest),
            Plan::Look(wait) => match desktop.next(wait) {
                Ok(true) => lock(&screen.takers).iter_mut().for_each(|taker| taker.pace.change()),
                Ok(false) => {}
                Err(end) => {
                    for taker in lock(&screen.takers).drain(..) {
                        lock(&taker.word.end).get_or_insert(end.clone());
                    }
                }
            },
            Plan::End => {
                let mut screens = lock(&SCREENS);
                if lock(&screen.takers).is_empty() {
                    // Before the next one may begin: Windows allows only one of them at a time.
                    drop(desktop);
                    screens.retain(|other| !Arc::ptr_eq(other, screen));
                    return;
                }
            }
        }
    }
}

/// Give the newest picture to everyone whose turn it is, and say what to do then.
fn hand_out(screen: &Screen, desktop: &Desktop) -> Plan {
    let (mut takers, now) = (lock(&screen.takers), Instant::now());
    takers.retain_mut(|taker| {
        if taker.word.again.swap(false, SeqCst) {
            taker.pace.again();
        }
        let Some(picture) = desktop.picture().filter(|_| taker.pace.take(now)) else { return true };
        match (taker.take)(&picture) {
            Ok(()) => true,
            Err(e) => {
                lock(&taker.word.end).get_or_insert(Err(e));
                false
            }
        }
    });
    plan(takers.iter().map(|taker| &taker.pace), now, LONGEST)
}

/// A display and what it shows.
struct Desktop {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    copies: IDXGIOutputDuplication,
    turn: Turn,
    /// The newest picture and its size.
    newest: Option<(ID3D11Texture2D, (u32, u32))>,
    pointer: Option<Pointer>,
    /// Where it is, if it can be seen.
    at: Option<(i32, i32)>,
    /// What lies under the pointer that was drawn into the newest picture.
    under: Option<(D3D11_BOX, Vec<u8>)>,
}

/// The display with this number, and the graphics card that it hangs on.
fn output(monitor: u32) -> Asked<Option<(IDXGIAdapter, IDXGIOutput1)>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
    for card in (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok()) {
        for output in (0..).map_while(|i| unsafe { card.EnumOutputs(i) }.ok()) {
            if unsafe { output.GetDesc() }?.Monitor.0 as usize as u32 == monitor {
                return Ok(Some((card.cast()?, output.cast()?)));
            }
        }
    }
    Ok(None)
}

fn device(card: &IDXGIAdapter) -> Asked<(ID3D11Device, ID3D11DeviceContext)> {
    let open = |flags| {
        let (mut device, mut context) = (None, None);
        let version = D3D11_SDK_VERSION;
        let kind = D3D_DRIVER_TYPE_UNKNOWN;
        let (to, with) = (Some(&raw mut device), Some(&raw mut context));
        unsafe { D3D11CreateDevice(card, kind, HMODULE::default(), flags, None, version, to, None, with) }?;
        device.zip(context).ok_or_else(windows::core::Error::empty)
    };
    // Without a real graphics card there is no video on it, but there are pictures.
    let made = open(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
        .or_else(|_| open(D3D11_CREATE_DEVICE_BGRA_SUPPORT))?;
    // The video encoder works with it on threads of its own.
    let _ = unsafe { made.1.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
    Ok(made)
}

fn turned(how: DXGI_MODE_ROTATION) -> Turn {
    match how {
        DXGI_MODE_ROTATION_ROTATE90 => Turn::Quarter,
        DXGI_MODE_ROTATION_ROTATE180 => Turn::Half,
        DXGI_MODE_ROTATION_ROTATE270 => Turn::ThreeQuarters,
        _ => Turn::None,
    }
}

impl Desktop {
    fn open(monitor: u32) -> Result<Desktop, No> {
        let never = |e: windows::core::Error| No::Ever(format!("Windows does not show the screen ({})", e.message()));
        let (card, output) =
            output(monitor).map_err(never)?.ok_or_else(|| No::Now("this display is no longer there".into()))?;
        let (device, context) = device(&card).map_err(never)?;
        let began = Instant::now();
        let copies = loop {
            match unsafe { output.DuplicateOutput(&device) } {
                Ok(copies) => break copies,
                // The screen that asks for a password is shown to nobody, and Windows needs a moment after it.
                Err(e) if matches!(e.code(), E_ACCESSDENIED | DXGI_ERROR_ACCESS_LOST) => {
                    if began.elapsed() >= TRIES {
                        let why = "Windows shows a screen of its own now, such as the one that asks for a password";
                        return Err(No::Now(why.into()));
                    }
                    sleep(LONGEST);
                }
                Err(e) => return Err(never(e)),
            }
        };
        let turn = turned(unsafe { copies.GetDesc() }.Rotation);
        let (newest, pointer, at, under) = (None, None, None, None);
        let mut desktop = Desktop { device, context, copies, turn, newest, pointer, at, under };
        // While the screen stands still, some computers have no picture to begin with.
        let _ = desktop.next(LONGEST);
        if desktop.newest.is_none() {
            desktop.begin(monitor).unwrap_or_else(|e| crate::trace(|| format!("no first picture ({e})")));
        }
        Ok(desktop)
    }

    /// Take the first picture the slow way.
    fn begin(&mut self, monitor: u32) -> Result<(), String> {
        let all = xcap::Monitor::all().map_err(|e| e.to_string())?;
        let shown = all.iter().find(|m| m.id().is_ok_and(|id| id == monitor)).ok_or("the display is gone")?;
        let shot = shown.capture_image().map_err(|e| e.to_string())?;
        let seen = (shot.width(), shot.height());
        let size = self.turn.size(seen);
        let pixels = picture::as_handed_out(self.turn, seen, shot.as_raw());
        let to = texture(&self.device, size, false).map_err(|e| e.message())?;
        unsafe { self.context.UpdateSubresource(&to, 0, None, pixels.as_ptr().cast(), size.0 * 4, 0) };
        self.newest = Some((to, size));
        self.under = None;
        self.draw_pointer().map_err(|e| e.message())
    }

    fn picture(&self) -> Option<Picture<'_>> {
        let (pixels, size) = self.newest.as_ref()?;
        Some(Picture { device: &self.device, context: &self.context, pixels, size: *size, turn: self.turn })
    }

    /// Wait for the screen or the pointer to change, and say whether one did. An error is the end of this display as it
    /// was: `Ok` in it means that it can be opened again.
    fn next(&mut self, wait: Duration) -> Result<bool, Result<(), String>> {
        let (mut about, mut got) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        let wait = wait.as_millis().max(1) as u32;
        match unsafe { self.copies.AcquireNextFrame(wait, &mut about, &mut got) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            // Another size, another display, a game that fills the screen, or the question for a password.
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => return Err(Ok(())),
            Err(e) => return Err(Err(format!("Windows stopped showing the screen ({})", e.message()))),
        }
        let changed = self.receive(&about, got);
        let _ = unsafe { self.copies.ReleaseFrame() };
        changed.map_err(|e| Err(format!("the picture of the screen got lost ({})", e.message())))
    }

    fn receive(&mut self, about: &DXGI_OUTDUPL_FRAME_INFO, got: Option<IDXGIResource>) -> Asked<bool> {
        let new = got.filter(|_| about.LastPresentTime != 0);
        let shape = self.shape(about.PointerShapeBufferSize);
        let points = about.LastMouseUpdateTime != 0;
        if new.is_none() && !points && shape.is_none() {
            return Ok(false);
        }
        if new.is_none() {
            self.lift_pointer();
        }
        if let Some(new) = new {
            let new: ID3D11Texture2D = new.cast()?;
            let mut like = D3D11_TEXTURE2D_DESC::default();
            unsafe { new.GetDesc(&mut like) };
            let size = (like.Width, like.Height);
            if self.newest.as_ref().is_none_or(|(_, known)| *known != size) {
                self.newest = Some((texture(&self.device, size, false)?, size));
            }
            if let Some((newest, _)) = &self.newest {
                unsafe { self.context.CopyResource(newest, &new) };
            }
            self.under = None;
        }
        if points {
            let there = about.PointerPosition;
            self.at = there.Visible.as_bool().then_some((there.Position.x, there.Position.y));
        }
        self.pointer = shape.or(self.pointer.take());
        self.draw_pointer()?;
        Ok(true)
    }

    /// The new look of the pointer, if it has one.
    fn shape(&self, size: u32) -> Option<Pointer> {
        let mut bytes = vec![0u8; size as usize];
        let (mut need, mut about) = (0, DXGI_OUTDUPL_POINTER_SHAPE_INFO::default());
        if size == 0 {
            return None;
        }
        unsafe { self.copies.GetFramePointerShape(size, bytes.as_mut_ptr().cast(), &mut need, &mut about) }.ok()?;
        Pointer::read(about.Type as i32, (about.Width, about.Height), about.Pitch as usize, &bytes)
    }

    fn draw_pointer(&mut self) -> Asked<()> {
        let (Some((newest, size)), Some(pointer), Some(at)) = (&self.newest, &self.pointer, self.at) else {
            return Ok(());
        };
        let Some(area) = pointer.covers(at, self.turn, *size) else { return Ok(()) };
        let (x, y, w, h) = area;
        let place = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
        let part = texture(&self.device, (w, h), true)?;
        unsafe { self.context.CopySubresourceRegion(&part, 0, 0, 0, 0, newest, 0, Some(&raw const place)) };
        let row = w as usize * 4;
        let under = read(&self.context, &part, h, |bytes, stride| {
            bytes.chunks(stride).flat_map(|line| &line[..row]).copied().collect::<Vec<u8>>()
        })?;
        let mut drawn = under.clone();
        pointer.draw(at, self.turn, *size, area, &mut drawn);
        self.put(place, &drawn);
        self.under = Some((place, under));
        Ok(())
    }

    /// The picture without the pointer again, because only the pointer moves.
    fn lift_pointer(&mut self) {
        if let Some((place, under)) = self.under.take() {
            self.put(place, &under);
        }
    }

    fn put(&self, place: D3D11_BOX, pixels: &[u8]) {
        let Some((newest, _)) = &self.newest else { return };
        let row = (place.right - place.left) * 4;
        unsafe {
            self.context.UpdateSubresource(newest, 0, Some(&raw const place), pixels.as_ptr().cast(), row, 0);
        }
    }
}

//! Linux: every camera is a file `/dev/video…`, and `/sys` tells which there are without waking them.

mod kernel;

use super::modes::{HEIGHT, Mode, RATE, WIDTH, best};
use super::pixels::{Kind, Shape};
use super::running::{Each, Tray, run};
use super::{Camera, Cameras, Open, Trouble};
use kernel::{
    BEGIN, Buffer, CAN_CAPTURE, CAN_STREAM, CAPTURE, Capability, DISCRETE, Description, END, FORMATS, Format,
    GET_FORMAT, GIVE_BUFFER, HAS_OWN, INTERVALS, IS_BROKEN, Interval, Intervals, MAPPED, Plain, Request, SET_FORMAT,
    SET_SPEED, SIZES, Sizes, Speed, TAKE_BUFFER, WANT_BUFFERS, WHERE_BUFFER, WHO, ask, words,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Error, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Duration;

const ALL: &str = "/sys/class/video4linux";

#[derive(Default)]
pub struct Files {
    known: Vec<Known>,
}

struct Known {
    node: Node,
    /// None: it is none, or one whose pictures cannot be read here.
    camera: Option<Camera>,
}

#[derive(Clone, PartialEq, Eq)]
struct Node {
    file: PathBuf,
    /// Where it lies in `/sys`, which says to what it is plugged in.
    home: PathBuf,
    /// Another number when it was plugged in again, or when others may use it.
    age: (u64, i64, i64),
}

impl Node {
    /// It has no hardware.
    fn is_virtual(&self) -> bool {
        self.home.starts_with("/sys/devices/virtual")
    }
}

impl Files {
    fn look(&mut self) {
        let nodes = nodes();
        let mut old = std::mem::take(&mut self.known);
        old.retain(|known| nodes.contains(&known.node));
        for node in nodes {
            // To open a webcam would keep it awake, so that is done once. What a program shows can begin and end at any time.
            let before = old.iter().find(|known| known.node == node);
            let camera = match before.filter(|_| !node.is_virtual()) {
                Some(before) => before.camera.clone(),
                None => {
                    // One that gives no answer, as in the moment after it was plugged in, is asked again the next time.
                    let Ok(mut camera) = meet(&node) else { continue };
                    let others = old.iter().filter(|known| known.node != node).chain(&self.known);
                    let mut others = others.filter_map(|known| known.camera.as_ref());
                    if let Some(camera) = &mut camera
                        && others.any(|other| other.id == camera.id)
                    {
                        // Two of the same make. The place where it is plugged in tells them apart.
                        camera.id = format!("{}@{}", camera.id, place(&node));
                    }
                    camera
                }
            };
            self.known.push(Known { node, camera });
        }
    }
}

/// None: it is no camera, and never will be.
fn meet(node: &Node) -> Result<Option<Camera>, Error> {
    let name = match device(&node.file) {
        Ok(file) => offers_pictures(&file)?,
        // It is told as a camera, so that they learn that they may not use it. The first node is the one with the pictures.
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            let is_first = attribute(&node.home, "index").is_none_or(|index| index == "0");
            attribute(&node.home, "name").filter(|_| is_first)
        }
        Err(error) => return Err(error),
    };
    let camera = |name: String| Camera { id: identity(node, &name), name: tidy(&name), is_virtual: node.is_virtual() };
    Ok(name.map(camera))
}

impl Cameras for Files {
    fn list(&mut self) -> Vec<Camera> {
        self.look();
        self.known.iter().filter_map(|known| known.camera.clone()).collect()
    }

    fn open(&mut self, id: &str, each: Each) -> Result<Box<dyn Open>, Trouble> {
        self.look();
        let is_it = |known: &&Known| known.camera.as_ref().is_some_and(|camera| camera.id == id);
        let file = self.known.iter().find(is_it).ok_or(Trouble::Missing)?.node.file.clone();
        run(move |tray, runs| drive(&file, tray, runs), each)
    }
}

/// In the order of their numbers, which is that in which they came.
fn nodes() -> Vec<Node> {
    let mut all: Vec<(u32, Node)> = fs::read_dir(ALL)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("video")?.parse().ok()?;
            let file = Path::new("/dev").join(&name);
            let about = fs::metadata(&file).ok()?;
            let age = (about.ino(), about.ctime(), about.ctime_nsec());
            Some((number, Node { file, home: entry.path().canonicalize().ok()?, age }))
        })
        .collect();
    all.sort_by_key(|(number, _)| *number);
    all.into_iter().map(|(_, node)| node).collect()
}

fn attribute(folder: &Path, name: &str) -> Option<String> {
    fs::read_to_string(folder.join(name)).ok().map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The same after a restart, and for a webcam by USB also in another socket if it has a number of its own.
fn identity(node: &Node, name: &str) -> String {
    let index = attribute(&node.home, "index").unwrap_or_default();
    if node.is_virtual() {
        return format!("program:{name}");
    }
    let Some(part) = node.home.ancestors().nth(2) else { return format!("file:{}", node.file.display()) };
    let of = |folder: &Path| Some((attribute(folder, "idVendor")?, attribute(folder, "idProduct")?));
    let Some((vendor, product)) = part.parent().and_then(of) else {
        return format!("{}:{index}", part.strip_prefix("/sys/devices").unwrap_or(part).display());
    };
    let number = part.parent().and_then(|folder| attribute(folder, "serial")).unwrap_or_default();
    let interface = attribute(part, "bInterfaceNumber").unwrap_or_default();
    format!("usb:{vendor}:{product}:{number}:{interface}:{index}")
}

/// The socket of a webcam by USB, or else the name of its file.
fn place(node: &Node) -> String {
    let part = node.home.ancestors().nth(2).filter(|part| part.join("bInterfaceNumber").exists());
    part.unwrap_or(&node.home).file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Many call themselves "Integrated Camera: Integrated C", their name twice and cut off.
fn tidy(name: &str) -> String {
    match name.split_once(": ") {
        Some((first, second)) if first.starts_with(second.trim_end()) => first.to_owned(),
        _ => name.to_owned(),
    }
}

fn device(file: &Path) -> Result<File, Error> {
    OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(file)
}

/// Its name, if it gives pictures that can be read. Many laptops have files that only give numbers about pictures, or raw ones.
fn offers_pictures(device: &File) -> Result<Option<String>, Error> {
    let mut who = Capability::new();
    ask(device, WHO, &mut who)?;
    let can = if who.capabilities & HAS_OWN != 0 { who.device_caps } else { who.capabilities };
    let is_camera = can & CAN_CAPTURE != 0 && can & CAN_STREAM != 0 && formats(device).next().is_some();
    Ok(is_camera.then(|| words(&who.card)))
}

/// Those that can be read.
fn formats(device: &File) -> impl Iterator<Item = (u32, Kind)> {
    let nth = |index| {
        let mut one = Description { index, kind: CAPTURE, ..Description::new() };
        ask(device, FORMATS, &mut one).ok().map(|()| one.code)
    };
    (0..64).map_while(nth).filter_map(|code| Some((code, kind(code)?)))
}

fn kind(code: u32) -> Option<Kind> {
    Some(match &code.to_le_bytes() {
        b"YUYV" => Kind::Yuyv,
        b"UYVY" => Kind::Uyvy,
        b"NV12" => Kind::Nv12,
        b"NV21" => Kind::Nv21,
        b"YU12" => Kind::I420,
        b"YV12" => Kind::Yv12,
        b"RGB3" => Kind::Rgb,
        b"BGR3" => Kind::Bgr,
        b"XB24" | b"AB24" => Kind::Rgbx,
        b"BGR4" | b"XR24" | b"AR24" => Kind::Bgrx,
        b"MJPG" | b"JPEG" => Kind::Jpeg,
        _ => return None,
    })
}

/// One way to get pictures, and how to order it.
#[derive(Clone, Copy)]
struct Offer {
    code: u32,
    mode: Mode,
    /// None: the camera does not say how quick it is.
    interval: Option<Interval>,
}

fn offers(device: &File) -> Vec<Offer> {
    let mut all = Vec::new();
    for (code, kind) in formats(device) {
        for (width, height) in sizes(device, code) {
            for interval in intervals(device, code, width, height) {
                let rate = interval.map_or(RATE, |time| f64::from(time.of) / f64::from(time.part));
                let mode = Mode { kind, width: width as usize, height: height as usize, rate };
                all.push(Offer { code, mode, interval });
            }
        }
    }
    all
}

fn sizes(device: &File, code: u32) -> Vec<(u32, u32)> {
    let mut all = Vec::new();
    for index in 0..256 {
        let mut one = Sizes { index, code, ..Sizes::new() };
        if ask(device, SIZES, &mut one).is_err() {
            break;
        }
        let [a, b, c, d, e, f] = one.numbers;
        if one.kind == DISCRETE {
            all.push((a, b));
        } else {
            let wanted = [(WIDTH as u32, HEIGHT as u32), (640, 480), (b, e)];
            all.extend(wanted.map(|(width, height)| (within(width, a, b, c), within(height, d, e, f))));
            break;
        }
    }
    all
}

/// The nearest that there is below it, or the least.
fn within(wanted: u32, least: u32, most: u32, step: u32) -> u32 {
    let above = wanted.min(most).saturating_sub(least);
    least + above - above % step.max(1)
}

fn intervals(device: &File, code: u32, width: u32, height: u32) -> Vec<Option<Interval>> {
    let mut all = Vec::new();
    for index in 0..256 {
        let mut one = Intervals { index, code, width, height, ..Intervals::new() };
        if ask(device, INTERVALS, &mut one).is_err() {
            break;
        }
        let [first, longest, _] = one.times;
        if one.kind == DISCRETE {
            all.push(first);
        } else {
            let usual = Interval { part: 1, of: RATE as u32 };
            let seconds = |time: Interval| f64::from(time.part) / f64::from(time.of.max(1));
            let is_too_short = seconds(usual) < seconds(first);
            let is_too_long = seconds(usual) > seconds(longest);
            all.push(if is_too_short {
                first
            } else if is_too_long {
                longest
            } else {
                usual
            });
            break;
        }
    }
    all.retain(|time| time.part > 0 && time.of > 0);
    if all.is_empty() { vec![None] } else { all.into_iter().map(Some).collect() }
}

/// Orders the best that it has. What it then gives can be something else.
fn order(device: &File, offers: &[Offer]) -> Option<Shape> {
    let modes: Vec<Mode> = offers.iter().map(|offer| offer.mode).collect();
    let mut format = Format { kind: CAPTURE, ..Format::new() };
    let offer = best(&modes).map(|at| offers[at]);
    let is_set = offer.is_some_and(|Offer { code, mode, .. }| {
        (format.width, format.height, format.code) = (mode.width as u32, mode.height as u32, code);
        ask(device, SET_FORMAT, &mut format).is_ok()
    });
    if !is_set {
        // What another program shows has one format, and it is that one's to choose.
        format = Format { kind: CAPTURE, ..Format::new() };
        ask(device, GET_FORMAT, &mut format).ok()?;
    }
    if let Some(interval) = offer.and_then(|offer| offer.interval) {
        // One that cannot be told runs as it likes.
        let _ = ask(device, SET_SPEED, &mut Speed { kind: CAPTURE, interval, ..Speed::new() });
    }
    let (kind, width) = (kind(format.code)?, format.width as usize);
    let least = match kind {
        Kind::Yuyv | Kind::Uyvy => width * 2,
        Kind::Rgb | Kind::Bgr => width * 3,
        Kind::Rgbx | Kind::Bgrx => width * 4,
        _ => width,
    };
    Some(Shape {
        kind,
        width,
        height: format.height as usize,
        stride: least.max(format.stride as usize),
        is_bottom_up: false,
    })
}

fn drive(file: &Path, tray: &Arc<Tray>, runs: &dyn Fn()) -> Result<(), Trouble> {
    let device = device(file).map_err(|error| match error.kind() {
        ErrorKind::PermissionDenied => Trouble::Refused,
        _ => Trouble::Missing,
    })?;
    let shape = order(&device, &offers(&device)).ok_or(Trouble::Missing)?;
    let film = Film::begin(&device).map_err(|_| Trouble::Missing)?;
    runs();
    while !tray.is_closed() {
        match film.next(|data| tray.put(shape, data)) {
            Ok(()) => {}
            // It has been pulled out.
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENODEV | libc::ENXIO | libc::EBADF)) => break,
            // It may be better in a moment, as when the program behind it begins again.
            Err(_) => _ = tray.wait(Duration::from_millis(100)),
        }
    }
    Ok(())
}

/// Pictures that come one after the other, until it is dropped.
struct Film<'a> {
    device: &'a File,
    buffers: Vec<Mapped>,
}

struct Mapped {
    at: NonNull<libc::c_void>,
    length: usize,
}

impl<'a> Film<'a> {
    fn begin(device: &'a File) -> Result<Film<'a>, Error> {
        let mut film = Film { device, buffers: Vec::new() };
        let mut request = Request { count: 4, kind: CAPTURE, memory: MAPPED, ..Request::new() };
        ask(device, WANT_BUFFERS, &mut request)?;
        for index in 0..request.count {
            let mut buffer = Buffer { index, kind: CAPTURE, memory: MAPPED, ..Buffer::new() };
            ask(device, WHERE_BUFFER, &mut buffer)?;
            film.buffers.push(Mapped::new(device, &buffer)?);
            ask(device, GIVE_BUFFER, &mut buffer)?;
        }
        ask(device, BEGIN, &mut (CAPTURE as i32))?;
        Ok(film)
    }

    /// Waits for a picture, but not for long.
    fn next(&self, each: impl FnOnce(&[u8])) -> Result<(), Error> {
        let mut wait = libc::pollfd { fd: self.device.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: it is one, as said.
        if unsafe { libc::poll(&raw mut wait, 1, 200) } <= 0 {
            return Ok(());
        }
        let mut buffer = Buffer { kind: CAPTURE, memory: MAPPED, ..Buffer::new() };
        match ask(self.device, TAKE_BUFFER, &mut buffer) {
            // Without a picture it must not be asked again at once, or it would go round and round.
            Err(error) if error.kind() == ErrorKind::WouldBlock && wait.revents & libc::POLLERR == 0 => return Ok(()),
            taken => taken?,
        }
        if let Some(mapped) = self.buffers.get(buffer.index as usize).filter(|_| buffer.flags & IS_BROKEN == 0) {
            each(&mapped.bytes()[..(buffer.used as usize).min(mapped.length)]);
        }
        ask(self.device, GIVE_BUFFER, &mut buffer)
    }
}

impl Drop for Film<'_> {
    fn drop(&mut self) {
        let _ = ask(self.device, END, &mut (CAPTURE as i32));
        self.buffers.clear();
        let _ = ask(self.device, WANT_BUFFERS, &mut Request { kind: CAPTURE, memory: MAPPED, ..Request::new() });
    }
}

impl Mapped {
    fn new(device: &File, buffer: &Buffer) -> Result<Mapped, Error> {
        let (length, all) = (buffer.length as usize, libc::PROT_READ | libc::PROT_WRITE);
        let offset = i64::from(buffer.offset);
        // SAFETY: a new place in memory, which only this owns.
        let at = unsafe {
            libc::mmap(std::ptr::null_mut(), length, all, libc::MAP_SHARED, device.as_raw_fd(), offset as libc::off_t)
        };
        if at == libc::MAP_FAILED {
            return Err(Error::last_os_error());
        }
        Ok(Mapped { at: NonNull::new(at).ok_or(ErrorKind::OutOfMemory)?, length })
    }

    /// Only while the camera has taken it back for reading: it does not write into it then.
    fn bytes(&self) -> &[u8] {
        // SAFETY: it is mapped as long as `self` is there.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr().cast(), self.length) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: nobody else has it.
        unsafe { libc::munmap(self.at.as_ptr(), self.length) };
    }
}

#[cfg(test)]
mod tests;

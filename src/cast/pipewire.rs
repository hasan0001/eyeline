//! The pictures of a screen that a desktop shares, through PipeWire. Its library is opened only when somebody looks, so
//! that eyeline starts without it.

use super::pod::{self, Format};
use crate::capture::shots::to_rgba;
use crate::hub::lock;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::Duration;

type Any = *mut c_void;

/// The functions of the library that are used here, by the types under which it documents them.
macro_rules! library {
    ($($name:ident: $symbol:literal ($($given:ty),*) $(-> $back:ty)?;)*) => {
        struct Library { $($name: unsafe extern "C" fn($($given),*) $(-> $back)?,)* }

        fn load() -> Result<Library, String> {
            let missing = "PipeWire is not installed, and without it a Wayland desktop shows its screen to no program";
            // SAFETY: the name ends with a zero, and the library stays open until the program ends.
            let library = unsafe { libc::dlopen(c"libpipewire-0.3.so.0".as_ptr(), libc::RTLD_NOW) };
            if library.is_null() {
                return Err(missing.into());
            }
            $(
                let $name = unsafe { libc::dlsym(library, concat!($symbol, "\0").as_ptr().cast()) };
                if $name.is_null() {
                    return Err(format!("PipeWire is too old: it has no {}", $symbol));
                }
            )*
            // SAFETY: each has the type that the library documents for it.
            Ok(unsafe { Library { $($name: std::mem::transmute::<Any, unsafe extern "C" fn($($given),*) $(-> $back)?>($name),)* } })
        }
    };
}

library! {
    init: "pw_init"(*mut c_int, Any);
    loop_new: "pw_thread_loop_new"(*const c_char, Any) -> Any;
    loop_inside: "pw_thread_loop_get_loop"(Any) -> Any;
    loop_start: "pw_thread_loop_start"(Any) -> c_int;
    loop_stop: "pw_thread_loop_stop"(Any);
    loop_destroy: "pw_thread_loop_destroy"(Any);
    loop_lock: "pw_thread_loop_lock"(Any);
    loop_unlock: "pw_thread_loop_unlock"(Any);
    context_new: "pw_context_new"(Any, Any, usize) -> Any;
    context_destroy: "pw_context_destroy"(Any);
    connect: "pw_context_connect_fd"(Any, c_int, Any, usize) -> Any;
    properties: "pw_properties_new_string"(*const c_char) -> Any;
    stream_new: "pw_stream_new"(Any, *const c_char, Any) -> Any;
    stream_listen: "pw_stream_add_listener"(Any, Any, *const Events, Any);
    stream_connect: "pw_stream_connect"(Any, c_int, u32, c_int, *const *const c_void, u32) -> c_int;
    stream_destroy: "pw_stream_destroy"(Any);
    take: "pw_stream_dequeue_buffer"(Any) -> *mut Buffer;
    give_back: "pw_stream_queue_buffer"(Any, *mut Buffer) -> c_int;
}

static LIBRARY: LazyLock<Result<Library, String>> = LazyLock::new(|| {
    let library = load()?;
    unsafe { (library.init)(null_mut(), null_mut()) };
    Ok(library)
});

/// What PipeWire calls when something happens to a stream. The order is that of its header.
#[repr(C)]
struct Events {
    version: u32,
    destroy: Option<unsafe extern "C" fn(Any)>,
    state: Option<unsafe extern "C" fn(Any, c_int, c_int, *const c_char)>,
    control: Option<unsafe extern "C" fn()>,
    io: Option<unsafe extern "C" fn()>,
    param: Option<unsafe extern "C" fn(Any, u32, *const c_void)>,
    add: Option<unsafe extern "C" fn(Any, *mut Buffer)>,
    remove: Option<unsafe extern "C" fn(Any, *mut Buffer)>,
    process: Option<unsafe extern "C" fn(Any)>,
    drained: Option<unsafe extern "C" fn(Any)>,
    command: Option<unsafe extern "C" fn()>,
    triggered: Option<unsafe extern "C" fn(Any)>,
}

static EVENTS: Events = Events {
    version: 2,
    destroy: None,
    state: Some(on_state),
    control: None,
    io: None,
    param: Some(on_param),
    add: None,
    remove: Some(on_remove),
    process: Some(on_process),
    drained: None,
    command: None,
    triggered: None,
};

#[repr(C)]
struct Buffer {
    parts: *mut Parts,
}

#[repr(C)]
struct Parts {
    extras: u32,
    count: u32,
    extra: Any,
    data: *mut Data,
}

#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    offset: u32,
    room: u32,
    at: *mut u8,
    chunk: *mut Chunk,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// The number of the parameter that says what the pictures are like.
const FORMAT: u32 = 4;
/// Pictures come in.
const IN: c_int = 0;
/// The stream finds its own way.
const FLAGS: c_int = 1;
/// Where a picture can lie: in the memory of this program, or in a file that only lives in memory.
const MEMORY: u32 = 1;
const FILE: u32 = 2;
/// The picture is damaged.
const CORRUPTED: i32 = 1;

/// What the thread of PipeWire knows. It is touched only by that thread or with its lock held.
struct Inside {
    stream: Any,
    /// The newest picture, which is given back when there is a newer one.
    held: *mut Buffer,
    format: Option<Format>,
    news: Arc<News>,
}

/// What it tells the others.
#[derive(Default)]
pub struct News {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// A picture that nobody has read.
    is_new: bool,
    size: Option<(u32, u32)>,
    end: Option<String>,
}

impl News {
    fn tell(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        self.changed.notify_all();
    }

    /// Wait until this is so, but no longer than that.
    fn wait(&self, time: Duration, so: impl Fn(&State) -> bool) -> std::sync::MutexGuard<'_, State> {
        let waited = self.changed.wait_timeout_while(lock(&self.state), time, |state| !so(state));
        waited.unwrap_or_else(|e| e.into_inner()).0
    }
}

unsafe fn inside<'a>(data: Any) -> &'a mut Inside {
    // SAFETY: it is what was given with the listener, and lives until the stream is gone.
    unsafe { &mut *data.cast::<Inside>() }
}

unsafe extern "C" fn on_state(data: Any, before: c_int, now: c_int, error: *const c_char) {
    let why =
        if error.is_null() { None } else { Some(unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned()) };
    // Minus one is an error, and zero a stream that is connected no more.
    if now < 0 || now == 0 && before > 0 {
        let why = why.unwrap_or_else(|| "the desktop stopped showing its screen".into());
        unsafe { inside(data) }.news.tell(|state| state.end = Some(why));
    }
}

unsafe extern "C" fn on_param(data: Any, which: u32, param: *const c_void) {
    if which != FORMAT || param.is_null() {
        return;
    }
    // SAFETY: its length stands in front of it, without the eight bytes that say so.
    let answer = unsafe { std::slice::from_raw_parts(param.cast::<u8>(), param.cast::<u32>().read() as usize + 8) };
    let this = unsafe { inside(data) };
    this.format = pod::read(answer);
    let size = this.format.map(|format| format.size);
    this.news.tell(|state| state.size = size);
}

unsafe extern "C" fn on_remove(data: Any, buffer: *mut Buffer) {
    let this = unsafe { inside(data) };
    if this.held == buffer {
        this.held = null_mut();
    }
}

/// Newer pictures take the place of older ones, which go back at once.
unsafe extern "C" fn on_process(data: Any) {
    let (this, Ok(library)) = (unsafe { inside(data) }, &*LIBRARY) else { return };
    let mut is_new = false;
    loop {
        let next = unsafe { (library.take)(this.stream) };
        if next.is_null() {
            break;
        }
        let has_picture = unsafe { picture(next) }.is_some();
        let old = if has_picture { std::mem::replace(&mut this.held, next) } else { next };
        is_new |= has_picture;
        if !old.is_null() {
            unsafe { (library.give_back)(this.stream, old) };
        }
    }
    if is_new {
        this.news.tell(|state| state.is_new = true);
    }
}

/// Where the bytes of a picture are, if a buffer has one.
unsafe fn picture<'a>(buffer: *mut Buffer) -> Option<(&'a Data, &'a Chunk)> {
    // SAFETY: PipeWire fills these in before it hands out a buffer, and they stay until it is given back.
    let (parts, data) = unsafe {
        let parts = buffer.as_ref()?.parts.as_ref()?;
        (parts, parts.data.as_ref()?)
    };
    let chunk = unsafe { data.chunk.as_ref() }?;
    let is_whole = chunk.size > 0 && chunk.flags & CORRUPTED == 0 && chunk.stride > 0;
    let fits = chunk.offset.checked_add(chunk.size)? <= data.room;
    (parts.count > 0 && is_whole && fits).then_some((data, chunk))
}

/// Look at the bytes of a picture. Some desktops do not say that it may be read, and PipeWire then gives it to nobody.
/// The memory behind it is shared with this program all the same, so it is opened here, for reading only.
unsafe fn look<T>(data: &Data, chunk: &Chunk, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let (from, length) = (chunk.offset as usize, chunk.size as usize);
    if data.kind == MEMORY {
        // SAFETY: the other side has put this many bytes there.
        return (!data.at.is_null()).then(|| f(unsafe { std::slice::from_raw_parts(data.at.add(from), length) }));
    }
    if data.kind != FILE {
        return None;
    }
    // A mapping begins at a whole page.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as usize;
    let begin = data.offset as usize + from;
    let before = begin % page;
    let (room, file, at) = (before + length, data.fd as c_int, (begin - before) as libc::off_t);
    unsafe {
        let mapped = libc::mmap(null_mut(), room, libc::PROT_READ, libc::MAP_SHARED, file, at);
        if mapped == libc::MAP_FAILED {
            return None;
        }
        // SAFETY: the mapping is this long, and is given back only after it was looked at.
        let done = f(std::slice::from_raw_parts(mapped.cast::<u8>().add(before), length));
        libc::munmap(mapped, room);
        Some(done)
    }
}

/// A shared screen. Dropping it ends the sharing on this side.
pub struct Pictures {
    main: Any,
    context: Any,
    stream: Any,
    inside: *mut Inside,
    news: Arc<News>,
    /// Room for what PipeWire keeps about its listener.
    _listener: Box<[usize; 8]>,
}

// SAFETY: everything behind these pointers is used only with the lock of the loop held.
unsafe impl Send for Pictures {}
unsafe impl Sync for Pictures {}

impl Pictures {
    /// Take the pictures of the stream `node` from the PipeWire at the other end of `fd`.
    pub fn open(fd: OwnedFd, node: u32, fps: u32) -> Result<Pictures, String> {
        let library = LIBRARY.as_ref().map_err(Clone::clone)?;
        let news = Arc::<News>::default();
        let words = CString::new("media.type=Video media.category=Capture media.role=Screen").unwrap_or_default();
        unsafe {
            let main = (library.loop_new)(c"eyeline".as_ptr(), null_mut());
            let context = (library.context_new)((library.loop_inside)(main), null_mut(), 0);
            let inside = Inside { stream: null_mut(), held: null_mut(), format: None, news: news.clone() };
            let inside = Box::into_raw(Box::new(inside));
            // From here on, dropping it cleans up whatever there is.
            let mut listener = Box::new([0usize; 8]);
            let heard = listener.as_mut_ptr();
            let mut this = Pictures { main, context, stream: null_mut(), inside, news, _listener: listener };
            if main.is_null() || context.is_null() || (library.loop_start)(main) < 0 {
                return Err("PipeWire did not start".into());
            }
            (library.loop_lock)(main);
            let connect = || {
                // It closes the file itself.
                let core = (library.connect)(context, fd.into_raw_fd(), null_mut(), 0);
                if core.is_null() {
                    return Err("PipeWire does not let this program in".to_string());
                }
                let stream = (library.stream_new)(core, c"eyeline".as_ptr(), (library.properties)(words.as_ptr()));
                if stream.is_null() {
                    return Err("PipeWire made no stream".into());
                }
                (*inside).stream = stream;
                (library.stream_listen)(stream, heard.cast(), &EVENTS, inside.cast());
                // In whole words of eight bytes, as the library expects them.
                let offer: Vec<u64> =
                    pod::offer(fps).as_chunks::<8>().0.iter().map(|word| u64::from_ne_bytes(*word)).collect();
                let offers = [offer.as_ptr().cast::<c_void>()];
                let done = (library.stream_connect)(stream, IN, node, FLAGS, offers.as_ptr(), 1);
                if done < 0 { Err(format!("PipeWire did not connect the stream ({done})")) } else { Ok(stream) }
            };
            let stream = connect();
            this.stream = (*inside).stream;
            (library.loop_unlock)(main);
            stream.map(|_| this)
        }
    }

    /// How large the pictures are, as soon as that is known.
    pub fn size(&self, wait: Duration) -> Result<(u32, u32), String> {
        let state = self.news.wait(wait, |state| state.size.is_some() || state.end.is_some());
        match (state.size, &state.end) {
            (_, Some(why)) => Err(why.clone()),
            (Some(size), None) => Ok(size),
            (None, None) => Err("the desktop has not shown its screen yet".into()),
        }
    }

    /// Wait for a picture that nobody has read, and say whether there is one.
    pub fn wait(&self, time: Duration) -> Result<bool, String> {
        let state = self.news.wait(time, |state| state.is_new || state.end.is_some());
        state.end.as_ref().map_or(Ok(state.is_new), |why| Err(why.clone()))
    }

    /// Read the newest picture, in RGBA.
    pub fn read(&self, raw: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String> {
        let library = LIBRARY.as_ref().map_err(Clone::clone)?;
        lock(&self.news.state).is_new = false;
        unsafe {
            (library.loop_lock)(self.main);
            let this = &*self.inside;
            let done = this.format.zip(picture(this.held)).map(|(format, (data, chunk))| {
                let is_blue_first =
                    format.is_blue_first().ok_or("the desktop shows its screen in a form that is not known")?;
                let stride = chunk.stride as usize;
                let read = look(data, chunk, |bytes| {
                    let is_whole = bytes.len() >= stride * (format.size.1 as usize - 1) + format.size.0 as usize * 4;
                    is_whole.then(|| to_rgba(bytes, stride, format.size, raw))
                });
                read.flatten().ok_or("the desktop shows its screen in a way that cannot be read")?;
                if !is_blue_first {
                    raw.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
                }
                Ok(format.size)
            });
            (library.loop_unlock)(self.main);
            done.transpose().map_err(str::to_string)
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let Ok(library) = &*LIBRARY else { return };
        unsafe {
            if !self.main.is_null() {
                (library.loop_lock)(self.main);
                if !self.stream.is_null() {
                    (library.stream_destroy)(self.stream);
                }
                (library.loop_unlock)(self.main);
                (library.loop_stop)(self.main);
            }
            // The connection goes with the context.
            if !self.context.is_null() {
                (library.context_destroy)(self.context);
            }
            if !self.main.is_null() {
                (library.loop_destroy)(self.main);
            }
            drop(Box::from_raw(self.inside));
        }
    }
}

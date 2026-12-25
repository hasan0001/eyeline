//! Windows: desktop duplication, and where a display adapter does not do that, a picture now and then.

use super::Exit;
use crate::duplication::{No, Picture, Stream};
use crate::encode::resize_rgba;
use crate::hub::lock;
use std::cell::Cell;
use std::ops::ControlFlow::{self, Break, Continue};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
use xcap::{Frame, FrameBufferPool, Monitor, Window};

/// The newest picture nobody has fetched yet.
type Newest = (Mutex<Option<Frame>>, Condvar);

pub enum Recorder {
    Told {
        stream: Stream,
        newest: Arc<Newest>,
    },
    /// Windows does not say when something changes, so it is looked at again and again.
    Asks {
        monitor: Monitor,
        every: Duration,
        next: Cell<Instant>,
    },
}

impl Recorder {
    pub fn start(m: &Monitor, _size: (u32, u32), fps: u32, pool: &FrameBufferPool) -> Result<Recorder, String> {
        let newest: Arc<Newest> = Arc::default();
        let (put, pool, mut kept) = (newest.clone(), pool.clone(), None);
        let take = move |picture: &Picture| {
            let (w, h) = picture.size;
            let mut raw = pool.take(w as usize * h as usize * 4);
            let (width, height) = picture.read(&mut kept, &mut raw)?;
            if let Some(old) = lock(&put.0).replace(Frame::new(width, height, raw)) {
                pool.recycle(old.raw);
            }
            put.1.notify_one();
            Ok(())
        };
        match Stream::open(m.id().map_err(|e| e.to_string())?, fps, take) {
            Ok(stream) => Ok(Recorder::Told { stream, newest }),
            Err(No::Now(why)) => Err(why),
            Err(No::Ever(why)) => {
                crate::trace(|| format!("{why}, so the screen is asked for again and again"));
                let every = Duration::from_secs(1) / fps.max(1);
                Ok(Recorder::Asks { monitor: m.clone(), every, next: Cell::new(Instant::now()) })
            }
        }
    }

    pub fn next(&self, wait: Duration) -> ControlFlow<Result<Exit, String>, Option<Frame>> {
        match self {
            Recorder::Told { stream, newest } => {
                let (slot, arrived) = &**newest;
                let waited = arrived.wait_timeout_while(lock(slot), wait, |frame| frame.is_none());
                let frame = waited.unwrap_or_else(|e| e.into_inner()).0.take();
                match (frame, stream.end()) {
                    (Some(frame), _) => Continue(Some(frame)),
                    (None, Some(end)) => Break(end.map(|()| Exit::Restart)),
                    (None, None) => Continue(None),
                }
            }
            Recorder::Asks { monitor, every, next } => {
                let rest = next.get().saturating_duration_since(Instant::now());
                std::thread::sleep(rest.min(wait));
                if rest > wait {
                    return Continue(None);
                }
                next.set(Instant::now() + *every);
                match monitor.capture_image() {
                    Ok(shot) => Continue(Some(Frame::new(shot.width(), shot.height(), shot.into_raw()))),
                    Err(e) => Break(Err(e.to_string())),
                }
            }
        }
    }
}

/// The pixels of one window alone, whatever covers it.
pub fn window(number: i64, size: (u32, u32)) -> Result<(u32, u32, Vec<u8>), String> {
    // A program that hangs would never draw itself.
    if unsafe { IsHungAppWindow(crate::apps::handle(number)) }.as_bool() {
        return Err("that app does not answer, so there is no picture of its window".into());
    }
    let all = Window::all().map_err(|e| e.to_string())?;
    let of = all.iter().find(|w| w.id().is_ok_and(|id| id == number as u32)).ok_or("that window is gone")?;
    let shot = of.capture_image().map_err(|e| e.to_string())?;
    if shot.as_raw().as_chunks::<4>().0.iter().all(|[r, g, b, _]| [*r, *g, *b] == [0; 3]) {
        return Err("that app gives no picture of a window that is covered; bring it to the front and look".into());
    }
    let from = (shot.width(), shot.height(), shot.as_raw().as_slice());
    let mut raw = Vec::new();
    resize_rgba(&mut fast_image_resize::Resizer::new(), from, size, &mut raw)?;
    Ok((size.0, size.1, raw))
}

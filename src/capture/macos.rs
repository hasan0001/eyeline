//! macOS: ScreenCaptureKit, because xcap can only leave out the windows of its own process.

use super::Exit;
use crate::hub::lock;
use crate::sck::{self, Shape, Shared, Stream};
use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVImageBuffer, CVPixelBufferGetHeight, CVPixelBufferGetWidth, kCVPixelFormatType_32BGRA};
use std::ops::ControlFlow::{self, Break, Continue};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use xcap::{Frame, FrameBufferPool, Monitor};

/// The newest picture nobody has fetched yet.
type Newest = (Mutex<Option<Shared<CFRetained<CVImageBuffer>>>>, Condvar);

pub struct Recorder {
    stream: Stream,
    newest: Arc<Newest>,
    pool: FrameBufferPool,
}

impl Recorder {
    pub fn start(m: &Monitor, size: (u32, u32), fps: u32, pool: &FrameBufferPool) -> Result<Recorder, String> {
        let newest: Arc<Newest> = Arc::default();
        let put = newest.clone();
        let shape = Shape { size, pixels: kCVPixelFormatType_32BGRA, fps, queue: 3 };
        let stream = Stream::open(m.id().map_err(|e| e.to_string())?, crate::bar::BUNDLE_ID, shape, move |image| {
            *lock(&put.0) = Some(Shared(image));
            put.1.notify_one();
            Ok(())
        })?;
        Ok(Recorder { stream, newest, pool: pool.clone() })
    }

    pub fn next(&self, wait: Duration) -> ControlFlow<Result<Exit, String>, Option<Frame>> {
        let (slot, arrived) = &*self.newest;
        let waited = arrived.wait_timeout_while(lock(slot), wait, |image| image.is_none());
        let image = waited.unwrap_or_else(|e| e.into_inner()).0.take();
        match (image, self.stream.end()) {
            (Some(image), _) => Continue(Some(self.read(&image.0))),
            (None, Some(end)) => Break(end.map(|()| Exit::Restart)),
            (None, None) => Continue(None),
        }
    }

    fn read(&self, image: &CVImageBuffer) -> Frame {
        let mut raw = self.pool.take(CVPixelBufferGetWidth(image) * CVPixelBufferGetHeight(image) * 4);
        let (width, height) = sck::copy(image, &mut raw);
        Frame::new(width, height, raw)
    }
}

/// The pixels of one window alone, whatever covers it.
pub fn window(number: i64, size: (u32, u32)) -> Result<(u32, u32, Vec<u8>), String> {
    let image = sck::window(number as u32, size)?;
    let mut raw = Vec::new();
    let (width, height) = sck::copy(&image, &mut raw);
    Ok((width, height, raw))
}

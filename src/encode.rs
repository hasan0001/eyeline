//! Lazy JPEG encoding. A frame is only resized and compressed when a consumer
//! takes it, and the last few results are cached.

use crate::hub::{Frame, lock};
use fast_image_resize as fr;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

const CACHE: usize = 4;
const MIN_QUALITY: u8 = 30;
const MIN_WIDTH: u32 = 320;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct View {
    pub max_w: u32,
    pub max_h: u32,
    pub quality: u8,
    pub max_bytes: Option<usize>,
}

#[derive(Clone)]
pub struct Encoded {
    pub jpeg: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

struct Work {
    resizer: fr::Resizer,
    buf: Vec<u8>,
}

pub struct Encoder {
    cache: Mutex<VecDeque<(u64, View, Encoded)>>,
    /// One set of scratch buffers, so concurrent consumers queue instead of multiplying RAM.
    work: Mutex<Work>,
    pub encodes: AtomicU64,
    pub cache_hits: AtomicU64,
}

/// Largest size inside `max_w` x `max_h` that keeps the aspect ratio. Never upscales.
pub fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let scale = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    ((w as f64 * scale).round().max(1.0) as u32, (h as f64 * scale).round().max(1.0) as u32)
}

pub fn resize_rgba(
    resizer: &mut fr::Resizer,
    (sw, sh, src): (u32, u32, &[u8]),
    (dw, dh): (u32, u32),
    dst: &mut Vec<u8>,
) -> Result<(), String> {
    dst.resize(dw as usize * dh as usize * 4, 0);
    let from = fr::images::ImageRef::new(sw, sh, src, fr::PixelType::U8x4).map_err(|e| e.to_string())?;
    let mut to = fr::images::Image::from_slice_u8(dw, dh, dst, fr::PixelType::U8x4).map_err(|e| e.to_string())?;
    // Screen pixels are opaque, so skip the premultiply and divide passes.
    let opts =
        fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Bilinear)).use_alpha(false);
    resizer.resize(&from, &mut to, &opts).map_err(|e| e.to_string())
}

impl Encoder {
    pub fn new() -> Encoder {
        Encoder {
            cache: Mutex::default(),
            work: Mutex::new(Work { resizer: fr::Resizer::new(), buf: Vec::new() }),
            encodes: AtomicU64::new(0),
            cache_hits: AtomicU64::new(0),
        }
    }

    pub fn encode(&self, frame: &Frame, view: &View) -> Result<Encoded, String> {
        if let Some(hit) = self.cached(frame.seq, view) {
            return Ok(hit);
        }
        let mut work = lock(&self.work);
        // Another consumer may have encoded this exact view while we waited.
        if let Some(hit) = self.cached(frame.seq, view) {
            return Ok(hit);
        }
        let out = work.run(frame, view)?;
        self.encodes.fetch_add(1, Relaxed);
        let mut cache = lock(&self.cache);
        if cache.len() == CACHE {
            cache.pop_front();
        }
        cache.push_back((frame.seq, *view, out.clone()));
        Ok(out)
    }

    /// The picture of a frame that nobody asks for again.
    pub fn encode_once(&self, frame: &Frame, view: &View) -> Result<Encoded, String> {
        lock(&self.work).run(frame, view)
    }

    fn cached(&self, seq: u64, view: &View) -> Option<Encoded> {
        let hit = lock(&self.cache).iter().find(|(s, v, _)| *s == seq && v == view).map(|(_, _, e)| e.clone());
        if hit.is_some() {
            self.cache_hits.fetch_add(1, Relaxed);
        }
        hit
    }

    /// Free scratch memory and cached JPEGs once nobody is taking frames.
    pub fn release(&self) {
        lock(&self.cache).clear();
        lock(&self.work).buf = Vec::new();
    }
}

impl Work {
    fn run(&mut self, frame: &Frame, view: &View) -> Result<Encoded, String> {
        let (mut w, mut h) = fit(frame.width, frame.height, view.max_w, view.max_h);
        let mut quality = view.quality.clamp(1, 100);
        loop {
            let rgba: &[u8] = if (w, h) == (frame.width, frame.height) {
                &frame.rgba
            } else {
                resize_rgba(&mut self.resizer, (frame.width, frame.height, &frame.rgba), (w, h), &mut self.buf)?;
                &self.buf
            };
            let mut jpeg = Vec::with_capacity(w as usize * h as usize / 8);
            jpeg_encoder::Encoder::new(&mut jpeg, quality)
                .encode(rgba, w as u16, h as u16, jpeg_encoder::ColorType::Rgba)
                .map_err(|e| e.to_string())?;
            let too_big = view.max_bytes.is_some_and(|max| jpeg.len() > max);
            if !too_big || (quality <= MIN_QUALITY && w <= MIN_WIDTH) {
                return Ok(Encoded { jpeg: Arc::new(jpeg), width: w, height: h });
            }
            if quality > MIN_QUALITY {
                quality = quality.saturating_sub(10).max(MIN_QUALITY);
            } else {
                (w, h) = ((w * 3 / 4).max(1), (h * 3 / 4).max(1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::ScreenGeom;

    fn gradient(w: u32, h: u32) -> Frame {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, ((x ^ y) & 255) as u8, 255]);
            }
        }
        Frame { seq: 1, width: w, height: h, rgba, tiles: Arc::from(vec![0u64; 4]), screen: ScreenGeom::default() }
    }

    #[test]
    fn fit_keeps_aspect_and_never_upscales() {
        assert_eq!(fit(1920, 1080, 1280, 800), (1280, 720));
        assert_eq!(fit(800, 600, 1280, 800), (800, 600));
        assert_eq!(fit(1000, 2000, 500, 500), (250, 500));
    }

    #[test]
    fn encodes_a_jpeg_of_the_requested_size_and_caches_it() {
        let enc = Encoder::new();
        let f = gradient(640, 360);
        let view = View { max_w: 320, max_h: 320, quality: 70, max_bytes: None };
        let a = enc.encode(&f, &view).unwrap();
        assert_eq!((a.width, a.height), (320, 180));
        assert_eq!(&a.jpeg[..2], &[0xFF, 0xD8]);
        let b = enc.encode(&f, &view).unwrap();
        assert!(Arc::ptr_eq(&a.jpeg, &b.jpeg));
        assert_eq!(enc.encodes.load(Relaxed), 1);
        assert_eq!(enc.cache_hits.load(Relaxed), 1);
    }

    #[test]
    fn byte_cap_lowers_quality_until_it_fits() {
        let enc = Encoder::new();
        let f = gradient(640, 360);
        let loose = View { max_w: 640, max_h: 640, quality: 90, max_bytes: None };
        let big = enc.encode(&f, &loose).unwrap().jpeg.len();
        let capped = View { max_bytes: Some(big / 2), ..loose };
        let small = enc.encode(&f, &capped).unwrap();
        assert!(small.jpeg.len() <= big / 2);
    }
}

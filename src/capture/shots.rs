//! What `xcap` gives on the other systems. On Linux it takes a full picture a thousand times a second, asks the person anew
//! at every start, and cannot be built without the C headers of PipeWire.

use crate::hub::lock;
use std::sync::{Arc, Mutex};

/// A picture as it was taken, in RGBA.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub raw: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32, raw: Vec<u8>) -> Frame {
        Frame { width, height, raw }
    }
}

/// Room for pictures that is used again.
#[derive(Clone)]
pub struct FrameBufferPool {
    free: Arc<Mutex<Vec<Vec<u8>>>>,
    most: usize,
}

impl FrameBufferPool {
    pub fn new(most: usize) -> FrameBufferPool {
        FrameBufferPool { free: Arc::default(), most }
    }

    pub fn take(&self, length: usize) -> Vec<u8> {
        lock(&self.free).pop().unwrap_or_else(|| Vec::with_capacity(length))
    }

    pub fn recycle(&self, room: Vec<u8>) {
        let mut free = lock(&self.free);
        if free.len() < self.most {
            free.push(room);
        }
    }
}

/// Draw the pointer into a picture in RGBA. Its pixels come with their thickness on top, and are already as faint as that.
pub fn draw_pointer(raw: &mut [u8], (w, h): (u32, u32), pointer: &[u32], width: u32, at: (i32, i32)) {
    for (i, ink) in pointer.iter().enumerate() {
        let [a, r, g, b] = ink.to_be_bytes();
        let i = i as u32;
        let (x, y) = (at.0 + (i % width) as i32, at.1 + (i / width) as i32);
        if a == 0 || x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            continue;
        }
        let place = (y as usize * w as usize + x as usize) * 4;
        let Some(under) = raw.get_mut(place..place + 3) else { continue };
        for (old, new) in under.iter_mut().zip([r, g, b]) {
            let left = (u32::from(*old) * (255 - u32::from(a)) + 127) / 255;
            *old = (left + u32::from(new)).min(255) as u8;
        }
    }
}

/// From the order blue, green, red, in rows that are `stride` bytes apart, to RGBA.
pub fn to_rgba(from: &[u8], stride: usize, (w, h): (u32, u32), raw: &mut Vec<u8>) {
    let row = w as usize * 4;
    raw.resize(row * h as usize, 0);
    for (to, from) in raw.chunks_exact_mut(row.max(1)).zip(from.chunks(stride.max(1))) {
        let pairs = to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0);
        pairs.for_each(|(to, [b, g, r, _])| *to = [*r, *g, *b, 255]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_lies_over_the_picture_as_thick_as_it_is_and_ends_at_the_edge() {
        let mut raw = vec![100u8; 3 * 2 * 4];
        // Red, half of it, and nothing, beside each other.
        draw_pointer(&mut raw, (3, 2), &[0xffff_0000, 0x8080_0000, 0], 3, (1, 1));
        let pixels: Vec<_> = raw.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let grey = [100; 3];
        assert_eq!(pixels, [grey, grey, grey, grey, [255, 0, 0], [178, 50, 50]]);
        draw_pointer(&mut raw, (3, 2), &[0xffff_ffff; 4], 2, (-1, -1));
        assert_eq!(raw[..8], [255, 255, 255, 100, 100, 100, 100, 100]);
    }

    #[test]
    fn rows_with_room_at_their_end_are_read_without_it() {
        let mut raw = Vec::new();
        to_rgba(&[3, 2, 1, 0, 9, 9, 9, 9, 6, 5, 4, 0, 9, 9, 9, 9], 8, (1, 2), &mut raw);
        assert_eq!(raw, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn room_is_used_again_but_never_more_than_was_said() {
        let pool = FrameBufferPool::new(1);
        let (a, b) = (pool.take(8), pool.take(8));
        assert!(a.capacity() >= 8 && a.is_empty());
        let first = a.as_ptr();
        pool.recycle(a);
        pool.recycle(b);
        let again = pool.take(8);
        assert_eq!(again.as_ptr(), first);
        assert_eq!(lock(&pool.free).len(), 0);
    }
}

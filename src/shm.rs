//! The newest working frame, raw RGBA, in POSIX shared memory for local readers.
//!
//! Little-endian layout:
//!
//! | offset | size | field |
//! |---|---|---|
//! | 0  | 4 | magic `EYLN` |
//! | 4  | 4 | version, 1 |
//! | 8  | 8 | seqlock counter: odd while a write is in progress, even and unchanged when a read is safe |
//! | 16 | 4 | width |
//! | 20 | 4 | height |
//! | 24 | 4 | stride, bytes per row |
//! | 28 | 4 | format, 1 = RGBA8 |
//! | 32 | 8 | seq of the frame, the same number as `X-Seq` |
//! | 64 | width * height * 4 | pixels |
//!
//! A reader copies the pixels, then re-reads the counter and keeps the copy only if
//! the counter was even and did not change. The segment is created once, big enough for
//! a frame whose long edge is the `--max-edge` limit, and never changes size, so a reader
//! that mapped it keeps seeing every later frame. While nothing is captured, because no client
//! wants frames or the owner paused, the segment is blank: width and height are 0.

use crate::hub::Frame;
use std::ffi::CString;
use std::io;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering, fence};

const HEADER: usize = 64;

/// The segment to remove when the process ends.
static EXIT_UNLINK: OnceLock<CString> = OnceLock::new();

/// Remove the segment, so that it does not outlive eyeline.
pub fn unlink() {
    if let Some(name) = EXIT_UNLINK.get() {
        unsafe { libc::shm_unlink(name.as_ptr()) };
    }
}

pub struct Shm {
    name: CString,
    fd: libc::c_int,
    ptr: *mut u8,
    cap: usize,
    /// Seqlock counter; the value stored at offset 8.
    counter: u64,
    /// Bytes of pixels any frame has written since the segment was last blank.
    used: usize,
}

// The mapping is private to the capture thread that owns the Shm.
unsafe impl Send for Shm {}

/// Room for any frame inside a `max_edge` x `max_edge` square, landscape or portrait.
fn capacity_for(max_edge: u32) -> usize {
    HEADER + max_edge as usize * max_edge as usize * 4
}

fn os_err(what: &str) -> io::Error {
    io::Error::other(format!("{what}: {}", io::Error::last_os_error()))
}

/// Create (replacing any old segment of that name) a segment of `size` bytes, mapped read-write.
fn create_segment(name: &CString, size: usize) -> io::Result<(libc::c_int, *mut u8)> {
    unsafe {
        libc::shm_unlink(name.as_ptr());
        let fd = libc::shm_open(name.as_ptr(), libc::O_CREAT | libc::O_EXCL | libc::O_RDWR, 0o600 as libc::c_uint);
        if fd < 0 {
            return Err(os_err("shm_open"));
        }
        if libc::ftruncate(fd, size as libc::off_t) != 0 {
            let e = os_err("ftruncate");
            libc::close(fd);
            return Err(e);
        }
        match map(fd, size) {
            Ok(ptr) => Ok((fd, ptr)),
            Err(e) => {
                libc::close(fd);
                Err(e)
            }
        }
    }
}

unsafe fn map(fd: libc::c_int, size: usize) -> io::Result<*mut u8> {
    let p =
        unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
    if p == libc::MAP_FAILED { Err(os_err("mmap")) } else { Ok(p.cast()) }
}

impl Shm {
    pub fn create(name: &str, max_edge: u32) -> io::Result<Shm> {
        let name = format!("/{}", name.trim_start_matches('/'));
        // macOS rejects POSIX shared memory names longer than 31 bytes.
        if name.len() > 31 || name.len() < 2 || name[1..].contains('/') {
            return Err(io::Error::other("--shm NAME must be 1 to 30 characters with no slash"));
        }
        let name = CString::new(name).map_err(io::Error::other)?;
        let cap = capacity_for(max_edge);
        let (fd, ptr) = create_segment(&name, cap)?;
        let mut shm = Shm { name, fd, ptr, cap, counter: 0, used: 0 };
        shm.put_header_constants();
        // The first Shm wins.
        let _ = EXIT_UNLINK.set(shm.name.clone());
        Ok(shm)
    }

    fn put_header_constants(&mut self) {
        unsafe {
            std::ptr::copy_nonoverlapping(b"EYLN".as_ptr(), self.ptr, 4);
            self.ptr.add(4).cast::<u32>().write_unaligned(1u32.to_le());
            self.ptr.add(28).cast::<u32>().write_unaligned(1u32.to_le());
            self.counter_cell().store(self.counter.to_le(), Ordering::Release);
        }
    }

    fn counter_cell(&self) -> &AtomicU64 {
        unsafe { &*self.ptr.add(8).cast::<AtomicU64>() }
    }

    pub fn write(&mut self, frame: &Frame) {
        if let Err(e) = self.try_write(frame) {
            eprintln!("eyeline: shm write failed: {e}");
        }
    }

    fn try_write(&mut self, frame: &Frame) -> io::Result<()> {
        let size = frame.rgba.len();
        if HEADER + size > self.cap {
            return Err(io::Error::other(format!(
                "a {}x{} frame does not fit the segment, which holds {} bytes of pixels",
                frame.width,
                frame.height,
                self.cap - HEADER
            )));
        }
        self.used = self.used.max(size);
        self.locked(|h| unsafe {
            h.add(16).cast::<u32>().write_unaligned(frame.width.to_le());
            h.add(20).cast::<u32>().write_unaligned(frame.height.to_le());
            h.add(24).cast::<u32>().write_unaligned((frame.width * 4).to_le());
            h.add(32).cast::<u64>().write_unaligned(frame.seq.to_le());
            std::ptr::copy_nonoverlapping(frame.rgba.as_ptr(), h.add(HEADER), size);
        });
        Ok(())
    }

    /// Blank the segment: size 0x0, seq 0 and no pixels of any earlier frame.
    pub fn clear(&mut self) {
        let used = std::mem::take(&mut self.used);
        if used == 0 {
            return;
        }
        self.locked(|h| unsafe {
            h.add(16).write_bytes(0, 12);
            h.add(32).write_bytes(0, 8);
            h.add(HEADER).write_bytes(0, used);
        });
    }

    /// Change the segment with the counter odd, so a reader never keeps half of a change.
    fn locked(&mut self, change: impl FnOnce(*mut u8)) {
        self.counter += 1;
        self.counter_cell().store(self.counter.to_le(), Ordering::Relaxed);
        fence(Ordering::Release);
        change(self.ptr);
        self.counter += 1;
        self.counter_cell().store(self.counter.to_le(), Ordering::Release);
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr.cast(), self.cap);
            libc::close(self.fd);
            libc::shm_unlink(self.name.as_ptr());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::hub::{ScreenGeom, TILES};
    use std::sync::Arc;

    fn frame(seq: u64, w: u32, h: u32, fill: u8) -> Frame {
        let tiles = Arc::from(vec![0u64; TILES]);
        Frame { seq, width: w, height: h, rgba: vec![fill; (w * h * 4) as usize], tiles, screen: ScreenGeom::default() }
    }

    /// A reader the way the docs describe: open by name, map read-only, copy.
    pub(crate) fn read(name: &str) -> (u64, u32, u32, u64, Vec<u8>) {
        let cname = CString::new(format!("/{name}")).unwrap();
        unsafe {
            let fd = libc::shm_open(cname.as_ptr(), libc::O_RDONLY, 0);
            assert!(fd >= 0, "{}", io::Error::last_os_error());
            let mut st: libc::stat = std::mem::zeroed();
            libc::fstat(fd, &mut st);
            let len = st.st_size as usize;
            let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd, 0).cast::<u8>();
            assert_eq!(std::slice::from_raw_parts(p, 4), b"EYLN");
            let u32_at = |o: usize| p.add(o).cast::<u32>().read_unaligned();
            let counter = p.add(8).cast::<u64>().read_unaligned();
            let (w, h) = (u32_at(16), u32_at(20));
            assert_eq!((u32_at(4), u32_at(24), u32_at(28)), (1, w * 4, 1));
            let seq = p.add(32).cast::<u64>().read_unaligned();
            let pixels = std::slice::from_raw_parts(p.add(HEADER), (w * h * 4) as usize).to_vec();
            libc::munmap(p.cast(), len);
            libc::close(fd);
            (counter, w, h, seq, pixels)
        }
    }

    fn segment_len(name: &str) -> usize {
        let cname = CString::new(format!("/{name}")).unwrap();
        unsafe {
            let fd = libc::shm_open(cname.as_ptr(), libc::O_RDONLY, 0);
            assert!(fd >= 0, "{}", io::Error::last_os_error());
            let mut st: libc::stat = std::mem::zeroed();
            libc::fstat(fd, &mut st);
            libc::close(fd);
            st.st_size as usize
        }
    }

    /// A reader that maps the segment once, early, and keeps that mapping.
    struct Early {
        ptr: *mut u8,
        len: usize,
    }

    impl Early {
        fn open(name: &str) -> Early {
            let len = segment_len(name);
            let cname = CString::new(format!("/{name}")).unwrap();
            unsafe {
                let fd = libc::shm_open(cname.as_ptr(), libc::O_RDONLY, 0);
                assert!(fd >= 0, "{}", io::Error::last_os_error());
                let ptr = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd, 0).cast::<u8>();
                libc::close(fd);
                Early { ptr, len }
            }
        }
        fn seq(&self) -> u64 {
            unsafe { self.ptr.add(32).cast::<u64>().read_unaligned() }
        }
    }

    impl Drop for Early {
        fn drop(&mut self) {
            unsafe { libc::munmap(self.ptr.cast(), self.len) };
        }
    }

    #[test]
    fn readers_see_whole_frames_in_a_segment_that_never_changes_size() {
        let name = format!("eyeline-t{}", std::process::id());
        // Max edge 8 gives room for any frame inside 8x8, landscape or portrait.
        let mut shm = Shm::create(&name, 8).unwrap();
        let len = segment_len(&name);
        let early = Early::open(&name);
        // macOS rounds a segment up to whole pages.
        assert!(len >= HEADER + 8 * 8 * 4);

        shm.write(&frame(41, 4, 2, 7));
        let (counter, w, h, seq, px) = read(&name);
        assert_eq!((counter % 2, w, h, seq), (0, 4, 2, 41));
        assert!(px.iter().all(|b| *b == 7));

        shm.write(&frame(42, 4, 2, 9));
        let (counter2, _, _, seq2, px2) = read(&name);
        assert!(counter2 > counter && counter2 % 2 == 0);
        assert_eq!((seq2, px2[0]), (42, 9));

        // The biggest landscape and portrait frames the limit allows both fit.
        shm.write(&frame(43, 8, 8, 5));
        let (_, w3, h3, seq3, _) = read(&name);
        assert_eq!((w3, h3, seq3), (8, 8, 43));
        shm.write(&frame(44, 2, 8, 6));
        let (counter4, w4, h4, seq4, px4) = read(&name);
        assert_eq!((counter4 % 2, w4, h4, seq4, px4.len()), (0, 2, 8, 44, 2 * 8 * 4));
        assert!(px4.iter().all(|b| *b == 6));

        // A frame past the limit is refused and the last whole frame stays readable.
        assert!(shm.try_write(&frame(45, 9, 8, 1)).is_err());
        let (counter5, w5, h5, seq5, _) = read(&name);
        assert_eq!((counter5, w5, h5, seq5), (counter4, 2, 8, 44));
        assert_eq!(segment_len(&name), len, "the segment must never be recreated or resized");
        assert_eq!(early.seq(), 44, "a reader that mapped the segment first must see the newest frame");
    }

    #[test]
    fn a_blanked_segment_holds_no_pixel_of_any_earlier_frame() {
        let name = format!("eyeline-b{}", std::process::id());
        let mut shm = Shm::create(&name, 8).unwrap();
        shm.write(&frame(1, 8, 8, 7));
        // Smaller than the first, so part of the first is still behind it.
        shm.write(&frame(2, 4, 2, 9));
        let before = read(&name).0;
        shm.clear();
        let (counter, w, h, seq, _) = read(&name);
        assert!(counter > before && counter % 2 == 0, "a reader copying the old frame must notice");
        assert_eq!((w, h, seq), (0, 0, 0));
        let early = Early::open(&name);
        let pixels = unsafe { std::slice::from_raw_parts(early.ptr.add(HEADER), 8 * 8 * 4) };
        assert!(pixels.iter().all(|b| *b == 0));

        shm.write(&frame(3, 4, 2, 5));
        assert_eq!(read(&name).3, 3);
    }

    #[test]
    fn bad_names_are_refused() {
        assert!(Shm::create("a/b", 8).is_err());
        assert!(Shm::create(&"x".repeat(40), 8).is_err());
    }
}

//! How one talks to a camera in Linux (V4L2): the shapes of `linux/videodev2.h` that are needed here, on computers of 64 bits.

use std::ffi::c_int;
use std::fs::File;
use std::io::{Error, Result};
use std::os::fd::AsRawFd;

pub const CAN_CAPTURE: u32 = 0x1;
pub const CAN_STREAM: u32 = 0x0400_0000;
/// `device_caps` is filled in: what this node can do, not the whole device.
pub const HAS_OWN: u32 = 0x8000_0000;

/// Pictures that a camera takes, as opposed to those that a screen shows.
pub const CAPTURE: u32 = 1;
/// The memory for the pictures is the camera's, and is shown to the program.
pub const MAPPED: u32 = 1;
/// A picture that is incomplete, as when the USB cable is too slow.
pub const IS_BROKEN: u32 = 0x40;
/// There is a list of sizes or speeds. Everything else is a range.
pub const DISCRETE: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Capability {
    pub driver: [u8; 16],
    pub card: [u8; 32],
    pub bus: [u8; 32],
    pub version: u32,
    pub capabilities: u32,
    pub device_caps: u32,
    pub reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Description {
    pub index: u32,
    pub kind: u32,
    pub flags: u32,
    pub text: [u8; 32],
    pub code: u32,
    pub bus_code: u32,
    pub reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sizes {
    pub index: u32,
    pub code: u32,
    pub kind: u32,
    /// Width and height, or the least, the largest and the step of the width and then of the height.
    pub numbers: [u32; 6],
    pub reserved: [u32; 2],
}

/// Seconds from one picture to the next.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub part: u32,
    pub of: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Intervals {
    pub index: u32,
    pub code: u32,
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    /// One, or the shortest, the longest and the step.
    pub times: [Interval; 3],
    pub reserved: [u32; 2],
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct Format {
    pub kind: u32,
    pub gap: u32,
    pub width: u32,
    pub height: u32,
    pub code: u32,
    pub field: u32,
    pub stride: u32,
    pub size: u32,
    pub rest: [u32; 44],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Speed {
    pub kind: u32,
    pub capability: u32,
    pub mode: u32,
    pub interval: Interval,
    pub rest: [u32; 46],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    pub count: u32,
    pub kind: u32,
    pub memory: u32,
    pub capabilities: u32,
    pub flags: u32,
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct Buffer {
    pub index: u32,
    pub kind: u32,
    pub used: u32,
    pub flags: u32,
    pub field: u32,
    pub gap: u32,
    pub time: [u64; 2],
    pub code: [u32; 4],
    pub sequence: u32,
    pub memory: u32,
    /// Where it begins, for `mmap`. Only the first half counts.
    pub offset: u32,
    pub offset_rest: u32,
    pub length: u32,
    pub reserved: [u32; 3],
}

/// Everything in it is a number, for which zero is right.
pub trait Plain: Copy {
    fn new() -> Self {
        // SAFETY: as said above. Only the shapes in this file are `Plain`.
        unsafe { std::mem::zeroed() }
    }
}
impl Plain for Capability {}
impl Plain for Description {}
impl Plain for Sizes {}
impl Plain for Intervals {}
impl Plain for Format {}
impl Plain for Speed {}
impl Plain for Request {}
impl Plain for Buffer {}
impl Plain for c_int {}

/// What can be asked, with the shape that belongs to it.
pub struct Question<T>(u32, std::marker::PhantomData<T>);

/// The number of a question holds the size of its shape and whether the program writes it (1), the kernel (2) or both (3).
const fn question<T>(ways: u32, number: u32) -> Question<T> {
    Question(ways << 30 | (size_of::<T>() as u32) << 16 | (b'V' as u32) << 8 | number, std::marker::PhantomData)
}

pub const WHO: Question<Capability> = question(2, 0);
pub const FORMATS: Question<Description> = question(3, 2);
pub const GET_FORMAT: Question<Format> = question(3, 4);
pub const SET_FORMAT: Question<Format> = question(3, 5);
pub const WANT_BUFFERS: Question<Request> = question(3, 8);
pub const WHERE_BUFFER: Question<Buffer> = question(3, 9);
pub const GIVE_BUFFER: Question<Buffer> = question(3, 15);
pub const TAKE_BUFFER: Question<Buffer> = question(3, 17);
pub const BEGIN: Question<c_int> = question(1, 18);
pub const END: Question<c_int> = question(1, 19);
pub const SET_SPEED: Question<Speed> = question(3, 22);
pub const SIZES: Question<Sizes> = question(3, 74);
pub const INTERVALS: Question<Intervals> = question(3, 75);

// The numbers that the kernel expects.
const _: () = assert!(WHO.0 == 0x8068_5600 && FORMATS.0 == 0xc040_5602 && SET_FORMAT.0 == 0xc0d0_5605);
const _: () = assert!(WANT_BUFFERS.0 == 0xc014_5608 && WHERE_BUFFER.0 == 0xc058_5609 && BEGIN.0 == 0x4004_5612);
const _: () = assert!(SET_SPEED.0 == 0xc0cc_5616 && SIZES.0 == 0xc02c_564a && INTERVALS.0 == 0xc034_564b);

pub fn ask<T: Plain>(device: &File, question: Question<T>, about: &mut T) -> Result<()> {
    loop {
        // SAFETY: the number says how large the shape is, and the kernel reads and writes no more than that.
        let answer = unsafe { libc::ioctl(device.as_raw_fd(), question.0 as _, std::ptr::from_mut(about)) };
        if answer >= 0 {
            return Ok(());
        }
        let error = Error::last_os_error();
        if error.raw_os_error() != Some(libc::EINTR) {
            return Err(error);
        }
    }
}

/// Words that end with a zero, or fill all of it.
pub fn words(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

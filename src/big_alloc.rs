//! Allocator that sends frame-sized buffers straight to mmap and munmap.
use std::alloc::{GlobalAlloc, Layout, System};

const BIG: usize = 512 * 1024;
pub struct BigAlloc;

fn is_big(l: Layout) -> bool {
    l.size() >= BIG && l.align() <= 4096
}

unsafe impl GlobalAlloc for BigAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !is_big(l) {
            return unsafe { System.alloc(l) };
        }
        let prot = libc::PROT_READ | libc::PROT_WRITE;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), l.size(), prot, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        if p == libc::MAP_FAILED { std::ptr::null_mut() } else { p.cast() }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        // Fresh mmap pages are already zero.
        if is_big(l) { unsafe { self.alloc(l) } } else { unsafe { System.alloc_zeroed(l) } }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if is_big(l) {
            unsafe { libc::munmap(p.cast(), l.size()) };
        } else {
            unsafe { System.dealloc(p, l) };
        }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { Layout::from_size_align_unchecked(new_size, l.align()) };
        if !is_big(l) && !is_big(new) {
            return unsafe { System.realloc(p, l, new_size) };
        }
        let q = unsafe { self.alloc(new) };
        if !q.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(p, q, l.size().min(new_size));
                self.dealloc(p, l);
            }
        }
        q
    }
}

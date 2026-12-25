/// From now on everything else on this computer goes first, and this thread works when there is time.
#[cfg(target_os = "linux")]
pub fn step_back() {
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, priority: i32) -> i32;
    }
    // SAFETY: it takes numbers only. On Linux a zero is this thread, not the whole program.
    unsafe { setpriority(0, 0, 5) };
}

/// From now on everything else on this computer goes first, and this thread works when there is time.
#[cfg(windows)]
pub fn step_back() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
    }
    // SAFETY: the first gives a handle that is always good for the thread that asks, and it is not to be closed.
    unsafe { SetThreadPriority(GetCurrentThread(), -1) };
}

/// A Mac has cores for that, and finds out by itself.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn step_back() {}

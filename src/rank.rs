//! How a thread stands against the other programs of the computer. On a Mac the whole engine stands back a little, and
//! still gets its turn. Windows gives a thread that stands back nothing at all while others fill the processor, so there
//! and on Linux each thread stands where its work belongs.

/// What a thread is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rank {
    /// Somebody waits for its answer, and it is done in a moment.
    Answers,
    /// It looks at the screen as long as somebody wants that. A heavy app goes first.
    Looks,
}

/// Said by a thread about itself, when it begins.
#[cfg(target_os = "macos")]
pub fn this_thread(_rank: Rank) {}

#[cfg(windows)]
pub fn this_thread(rank: Rank) {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_NORMAL,
    };
    // Even the one that looks must not stand back, or no picture would come while a video is rendered. What it may take
    // in all is limited by the governor.
    let priority = if rank == Rank::Answers { THREAD_PRIORITY_ABOVE_NORMAL } else { THREAD_PRIORITY_NORMAL };
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), priority) };
}

/// Linux has no rank above the usual one for a program of a person, and shares out the processor by weight.
#[cfg(target_os = "linux")]
pub fn this_thread(rank: Rank) {
    if rank == Rank::Looks {
        // There this counts for the thread that says it, and for those that it starts.
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn only_the_thread_that_looks_stands_back() {
        let nice = || unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        let of = |rank| std::thread::spawn(move || (this_thread(rank), nice()).1).join().unwrap();
        assert_eq!((of(Rank::Looks), of(Rank::Answers), nice()), (10, 0, 0));
    }
}

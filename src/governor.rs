//! Process measurements for /stats, and the loop that keeps capture inside its CPU budget.

use crate::hub::Hub;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MIN_FPS: f32 = 0.5;

/// Once a second, compare the process's CPU use with the budget and move the fps
/// ceiling. It sleeps while nobody wants capture.
pub fn spawn(hub: Arc<Hub>, budget_pct: f32) {
    let run = move || {
        loop {
            hub.wait_for_demand();
            let (mut at, mut used) = (Instant::now(), cpu_seconds());
            while let Some(demanded) = hub.demanded_fps() {
                thread::sleep(Duration::from_secs(1));
                let (now, cpu) = (Instant::now(), cpu_seconds());
                let pct = ((cpu - used) / now.duration_since(at).as_secs_f64() * 100.0) as f32;
                (at, used) = (now, cpu);
                hub.set_cpu_pct(pct);
                hub.set_limit(next_limit(pct, budget_pct, hub.limit(), demanded));
            }
            // The load that slowed capture is gone; the next consumer starts unthrottled.
            hub.set_cpu_pct(0.0);
            hub.set_limit(f32::MAX);
        }
    };
    thread::Builder::new().name("governor".into()).spawn(run).expect("spawn governor thread");
}

/// Over budget: 30% slower than what is running now, never below half a frame a second.
/// Under half the budget: 25% faster, no further than what consumers ask for.
fn next_limit(cpu_pct: f32, budget_pct: f32, limit: f32, demanded: f32) -> f32 {
    let running = limit.min(demanded);
    if cpu_pct > budget_pct {
        (running * 0.7).max(MIN_FPS)
    } else if cpu_pct < budget_pct / 2.0 {
        limit * 1.25
    } else {
        limit
    }
}

#[cfg(unix)]
pub fn cpu_seconds() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let secs = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    secs(u.ru_utime) + secs(u.ru_stime)
}

#[cfg(windows)]
pub fn cpu_seconds() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME::default();
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    ticks(kernel) + ticks(user)
}

#[cfg(target_os = "macos")]
pub fn rss_mb() -> f64 {
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    let got = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if got == size { info.pti_resident_size as f64 / 1048576.0 } else { 0.0 }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn rss_mb() -> f64 {
    let pages: f64 = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0.0);
    pages * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64 / 1048576.0
}

#[cfg(windows)]
pub fn rss_mb() -> f64 {
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) };
    if ok.as_bool() { c.WorkingSetSize as f64 / 1048576.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_budget_slows_down_and_never_stops() {
        assert_eq!(next_limit(9.0, 5.0, 10.0, 4.0), 4.0 * 0.7);
        assert_eq!(next_limit(9.0, 5.0, 0.6, 4.0), MIN_FPS);
    }

    #[test]
    fn well_under_budget_speeds_back_up_and_in_between_holds() {
        assert_eq!(next_limit(1.0, 5.0, 2.0, 4.0), 2.5);
        assert_eq!(next_limit(3.0, 5.0, 2.0, 4.0), 2.0);
    }
}

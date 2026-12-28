//! What differs between the three systems, but for how programs are found and ended.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub const THIS: System = if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux
    };

    /// What the person calls it: "on this Mac".
    pub fn computer(self) -> &'static str {
        match self {
            System::Mac => "Mac",
            System::Windows => "Windows PC",
            System::Linux => "Linux computer",
        }
    }

    pub fn how_to_allow_clicks(self) -> &'static str {
        match self {
            System::Mac => "press \"Let AIs use them\" in Eyeline's window, which a right click on Eyeline's eye opens",
            _ => "right click on Eyeline's eye and switch on \"May click and type\"",
        }
    }

    /// Where one types a command: "Open the Terminal app". Not PowerShell on Windows, which refuses the programs that come
    /// from npm until the person allows scripts there.
    pub fn terminal(self) -> &'static str {
        match self {
            System::Mac => "the Terminal app",
            System::Windows => "Command Prompt",
            System::Linux => "a terminal",
        }
    }

    /// Some of the apps on it, for the AI.
    pub fn apps(self) -> &'static str {
        match self {
            System::Mac => "the browser, Finder, Figma, After Effects, DaVinci Resolve",
            System::Windows => "the browser, File Explorer, Figma, After Effects, DaVinci Resolve",
            System::Linux => "the browser, the file manager, LibreOffice, Blender, DaVinci Resolve",
        }
    }
}

/// The person's home folder. A path that leads nowhere when the system does not say.
pub(crate) fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("no home folder"))
}

/// How much memory this computer has, if it says so.
#[cfg(target_os = "macos")]
pub(crate) fn memory() -> Option<u64> {
    let (mut bytes, mut size) = (0u64, size_of::<u64>());
    let done = unsafe {
        libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &raw mut size, std::ptr::null_mut(), 0)
    };
    (done == 0).then_some(bytes)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn memory() -> Option<u64> {
    let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
    u64::try_from(pages).ok()?.checked_mul(u64::try_from(size).ok()?)
}

#[cfg(windows)]
pub(crate) fn memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    (unsafe { GlobalMemoryStatusEx(&raw mut status) } != 0).then_some(status.ullTotalPhys)
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// "Wednesday, December 23, 2026", where the person is.
pub(crate) fn today() -> String {
    let (weekday, day, month, year) = date();
    let name = |all: &[&'static str], at: usize| all.get(at).copied().unwrap_or("");
    format!("{}, {} {day}, {year}", name(&DAYS, weekday), name(&MONTHS, month))
}

/// "2026-12-23", where the person is.
pub(crate) fn day() -> String {
    let (_, day, month, year) = date();
    format!("{year}-{:02}-{day:02}", month + 1)
}

/// "Europe/Lisbon", or as Windows calls it: "GMT Standard Time". None when the system does not say.
#[cfg(unix)]
pub(crate) fn time_zone() -> Option<String> {
    let linked = std::fs::read_link("/etc/localtime").ok();
    let linked = linked.and_then(|to| Some(to.to_str()?.split_once("zoneinfo/")?.1.to_owned()));
    // Some have a copy there and no link.
    let named = || std::fs::read_to_string("/etc/timezone").ok().map(|name| name.trim().to_owned());
    linked.or_else(named).filter(|name| !name.is_empty())
}

#[cfg(windows)]
pub(crate) fn time_zone() -> Option<String> {
    use windows_sys::Win32::System::Time::{GetDynamicTimeZoneInformation, TIME_ZONE_ID_INVALID};
    let zone = unsafe {
        let mut zone = std::mem::zeroed();
        (GetDynamicTimeZoneInformation(&mut zone) != TIME_ZONE_ID_INVALID).then_some(zone)
    }?;
    let name = String::from_utf16_lossy(&zone.TimeZoneKeyName);
    name.split('\0').next().filter(|name| !name.is_empty()).map(Into::into)
}

/// The weekday from Sunday and the month from January, both counted from 0.
#[cfg(unix)]
fn date() -> (usize, i32, usize, i32) {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut date: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut date);
        (date.tm_wday as usize, date.tm_mday, date.tm_mon as usize, date.tm_year + 1900)
    }
}

#[cfg(windows)]
fn date() -> (usize, i32, usize, i32) {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let date = unsafe {
        let mut date = std::mem::zeroed();
        GetLocalTime(&mut date);
        date
    };
    (date.wDayOfWeek.into(), date.wDay.into(), usize::from(date.wMonth).wrapping_sub(1), date.wYear.into())
}
